import asyncio
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import websockets
from tests.fakes.fake_llm_provider import MODEL_ID, FakeLLMServer, Text, ToolCall, write_hermes_home

TOKEN = "fixture-token"
PROFILE = "default"
TURN_TIMEOUT_SECONDS = 60

SCENARIOS = {
    "text": [Text("Hello from the fixture provider. This reply has **markdown** and two sentences.")],
    "reasoning": [Text("The answer is 4.", reasoning="Two plus two. Add them.")],
    "tool": [
        ToolCall("terminal", {"command": "echo fixture"}),
        Text("The command printed fixture."),
    ],
}


class Recorder:
    def __init__(self, socket, out):
        self.socket = socket
        self.out = out
        self.next_id = 0

    def write(self, direction, frame):
        self.out.write(json.dumps({"dir": direction, "frame": frame}, sort_keys=True) + "\n")

    async def read(self):
        frame = json.loads(await self.socket.recv())
        self.write("in", frame)
        return frame

    async def call(self, method, params):
        self.next_id += 1
        request = {"jsonrpc": "2.0", "id": f"r{self.next_id}", "method": method, "params": params}
        self.write("out", request)
        await self.socket.send(json.dumps(request))
        while True:
            frame = await self.read()
            if frame.get("id") == request["id"]:
                return frame

    async def until_turn_ends(self):
        started = False
        while True:
            frame = await asyncio.wait_for(self.read(), TURN_TIMEOUT_SECONDS)
            params = frame.get("params", {})
            if params.get("type") != "session.info":
                continue
            running = params["payload"].get("running")
            if started and running is False:
                return
            started = started or running is True


def ready_port(server):
    for line in server.stdout:
        if line.startswith("HERMES_BACKEND_READY port="):
            return int(line.strip().split("=")[1])
    raise SystemExit("hermes exited before it was ready")


async def record(port, out):
    async with websockets.connect(f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}", origin=None) as socket:
        recorder = Recorder(socket, out)
        await recorder.read()
        await recorder.call("client.capabilities", {"server_requests": True})
        await recorder.call("runtime.describe", {})
        await recorder.call("profiles.list", {})
        created = await recorder.call(
            "session.create",
            {"profile": PROFILE, "title": "Bot Chat", "hidden": True, "follow_profile_config": True},
        )
        if created["result"]["info"]["model"] != MODEL_ID:
            raise SystemExit("hermes is not using the fake provider")
        session_id = created["result"]["session_id"]
        await recorder.call(
            "prompt.submit",
            {"profile": PROFILE, "session_id": session_id, "text": "fixture prompt", "submission_id": "sub-1"},
        )
        await recorder.until_turn_ends()
        await recorder.call("session.transcript", {"profile": PROFILE, "session_id": session_id})


def main():
    scenario, out_path = sys.argv[1], Path(sys.argv[2])
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(SCENARIOS[scenario]) as provider:
        hermes_home = write_hermes_home(Path(home) / ".hermes", provider.base_url, extra_config="approvals:\n  mode: 'off'\n")
        managed = Path(home) / "managed"
        managed.mkdir()
        env = os.environ | {
            "HOME": home,
            "HERMES_HOME": str(hermes_home),
            "HERMES_MANAGED_DIR": str(managed),
            "HERMES_DASHBOARD_SESSION_TOKEN": TOKEN,
        }
        server = subprocess.Popen(
            [os.environ["HERMES_BIN"], "serve", "--host", "127.0.0.1", "--port", "0"],
            env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True,
        )
        try:
            with out_path.open("w") as out:
                asyncio.run(record(ready_port(server), out))
        finally:
            server.terminate()
            server.wait()


main()
