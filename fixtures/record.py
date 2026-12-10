import asyncio
import json
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

import websockets
from tests.fakes.fake_llm_provider import (
    MODEL_ID,
    Error,
    FakeLLMServer,
    Text,
    ToolCall,
    write_hermes_home,
)

TOKEN = "fixture-token"
PROFILE = "default"
TURN_TIMEOUT_SECONDS = 60


@dataclass(frozen=True)
class Submit:
    text: str
    submission_id: str


@dataclass(frozen=True)
class WaitEvent:
    event_type: str


@dataclass(frozen=True)
class WaitTurnEnd:
    turns: int = 1


@dataclass(frozen=True)
class AnswerApproval:
    choice: str


@dataclass(frozen=True)
class AnswerClarify:
    answer: str


@dataclass(frozen=True)
class Interrupt:
    pass


@dataclass(frozen=True)
class Reconnect:
    probe_stale_epoch: bool = False
    probe_pre_resume_ms: int = 300


@dataclass(frozen=True)
class Transcript:
    pass


@dataclass(frozen=True)
class Rpc:
    method: str
    params: dict
    recorded: bool = True


@dataclass(frozen=True)
class Scenario:
    provider: object
    steps: list
    extra_config: str = "approvals:\n  mode: 'off'\n"


DEFAULT_STEPS = [
    Submit("fixture prompt", "sub-1"),
    WaitTurnEnd(),
    Transcript(),
]

SCENARIOS = {
    "text": Scenario(
        provider=[Text("Hello from the fixture provider. This reply has **markdown** and two sentences.")],
        steps=DEFAULT_STEPS,
    ),
    "reasoning": Scenario(
        provider=[Text("The answer is 4.", reasoning="Two plus two. Add them.")],
        steps=DEFAULT_STEPS,
    ),
    "tool": Scenario(
        provider=[
            ToolCall("terminal", {"command": "echo fixture"}),
            Text("The command printed fixture."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "approval": Scenario(
        provider=[
            ToolCall("terminal", {"command": "rm -rf /tmp/hermes-fixture-nonexistent"}),
            Text("The approved command finished."),
        ],
        steps=[
            Submit("run risky cleanup", "sub-1"),
            WaitEvent("approval.request"),
            AnswerApproval("once"),
            WaitTurnEnd(),
            Transcript(),
        ],
        extra_config="approvals:\n  mode: 'manual'\n",
    ),
    "clarify": Scenario(
        provider=[
            ToolCall(
                "clarify",
                {"questions": [{"question": "Which target?", "choices": ["macOS", "Linux"]}]},
            ),
            Text("Proceeding with macOS."),
        ],
        steps=[
            Submit("build the app", "sub-1"),
            WaitEvent("clarify.request"),
            AnswerClarify("macOS"),
            WaitTurnEnd(),
            Transcript(),
        ],
    ),
    "queue": Scenario(
        provider=[
            Text("First reply streaming slowly while a second prompt queues.", chunk_chars=4, delay_per_chunk=0.06),
            Text("Second reply after queued prompt."),
        ],
        steps=[
            Submit("first prompt", "sub-1"),
            WaitEvent("message.delta"),
            Submit("second queued prompt", "sub-2"),
            WaitTurnEnd(turns=2),
            Transcript(),
        ],
    ),
    "interrupt": Scenario(
        provider=[
            Text(
                "This slow stream will be interrupted before it can finish all of its tokens.",
                chunk_chars=2,
                delay_per_chunk=0.08,
            ),
        ],
        steps=[
            Submit("stream slowly", "sub-1"),
            WaitEvent("message.delta"),
            Interrupt(),
            WaitTurnEnd(),
            Transcript(),
        ],
    ),
    "reconnect": Scenario(
        provider=[
            Text(
                "Streaming across a socket disconnect and reconnect cleanly to the end.",
                chunk_chars=3,
                delay_per_chunk=0.08,
            ),
        ],
        steps=[
            Submit("stream across reconnect", "sub-1"),
            WaitEvent("message.delta"),
            Reconnect(probe_stale_epoch=True, probe_pre_resume_ms=300),
            WaitTurnEnd(),
            Transcript(),
        ],
    ),
    "parallel_tools": Scenario(
        provider=[
            ToolCall(
                "terminal",
                {"command": "echo one"},
                parallel=[("terminal", {"command": "echo two"})],
            ),
            Text("Both parallel commands finished."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "error": Scenario(
        provider=lambda _req: Error(status=400, message="scripted failure"),
        steps=DEFAULT_STEPS,
    ),
    "holdout_chain": Scenario(
        provider=[
            ToolCall("terminal", {"command": "echo one"}),
            ToolCall("terminal", {"command": "echo two"}),
            Text("Both commands ran in order.", reasoning="Run one, then two."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "holdout_failing_tool": Scenario(
        provider=[
            ToolCall("terminal", {"command": "exit 3"}),
            Text("The command failed with status 3."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "holdout_text_before_tool": Scenario(
        provider=[
            ToolCall("terminal", {"command": "echo checked"}, text="Let me check that first."),
            Text("It printed checked."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "holdout_two_turns": Scenario(
        provider=[
            Text("A long first answer. " * 40, chunk_chars=5),
            Text("A short second answer."),
        ],
        steps=[
            Submit("first question", "sub-1"),
            WaitTurnEnd(),
            Submit("second question", "sub-2"),
            WaitTurnEnd(turns=2),
            Transcript(),
        ],
    ),
    "admin": Scenario(
        provider=[],
        steps=[
            Rpc(
                "cron.manage",
                {
                    "action": "add",
                    "name": "morning brief",
                    "schedule": "0 9 * * *",
                    "prompt": "Write the morning brief.",
                    "profile": PROFILE,
                },
                recorded=False,
            ),
            Rpc(
                "cron.manage",
                {
                    "action": "add",
                    "name": "weekly review",
                    "schedule": "0 17 * * 5",
                    "prompt": "Review the week.",
                    "profile": PROFILE,
                },
                recorded=False,
            ),
            Rpc(
                "cron.manage",
                {"action": "pause", "name": "weekly review", "profile": PROFILE},
                recorded=False,
            ),
            Rpc("plugins.list", {}),
            Rpc("cron.manage", {"action": "list", "include_disabled": True, "profile": PROFILE}),
            Rpc(
                "profiles.create",
                {"name": "helper", "clone_from": PROFILE, "description": "Helps with fixtures"},
            ),
            Rpc("profiles.list", {}),
            Rpc("cron.manage", {"action": "list", "include_disabled": True, "profile": "helper"}),
        ],
    ),
    "admin_refused": Scenario(
        provider=[],
        steps=[
            Rpc(
                "profiles.create",
                {"name": "helper", "clone_from": PROFILE, "description": ""},
                recorded=False,
            ),
            Rpc("profiles.create", {"name": "helper", "clone_from": PROFILE, "description": ""}),
            Rpc("profiles.create", {"name": "sudo", "clone_from": PROFILE, "description": ""}),
        ],
    ),
    "e2e": Scenario(
        provider=[
            Text("Hello from the end to end test."),
            ToolCall("terminal", {"command": "echo e2e"}),
            Text("The command printed e2e."),
            ToolCall("terminal", {"command": "rm -rf /tmp/hermes-fixture-nonexistent"}),
            Text("The approved command finished."),
            Text(
                "This stream survives a dropped socket and still ends with every word in place.",
                chunk_chars=3,
                delay_per_chunk=0.08,
            ),
            Text(
                "This last stream is stopped by the stop button long before it can reach its final word.",
                chunk_chars=2,
                delay_per_chunk=0.1,
            ),
            Text("The new bot is ready."),
        ],
        steps=DEFAULT_STEPS,
        extra_config="approvals:\n  mode: 'manual'\n",
    ),
    "live_net": Scenario(
        provider=[
            Text("Hello over a real socket from the fake provider."),
            Text(
                "Second stream interrupted by a server-side socket drop and resumed cleanly.",
                chunk_chars=3,
                delay_per_chunk=0.06,
            ),
        ],
        steps=DEFAULT_STEPS,
    ),
}


class Recorder:
    def __init__(self, socket, out):
        self.socket = socket
        self.out = out
        self.next_id = 0
        self.session_id = None
        self.replay_epoch = None
        self.session_epoch = None
        self.last_seq = 0
        self.execution_generation = 0
        self.running = False
        self.turns_ended = 0
        self.last_event_by_type = {}
        self.pre_resume_events = 0
        self.muted = False

    def write(self, direction, frame):
        if self.muted:
            return
        self.out.write(json.dumps({"dir": direction, "frame": frame}, sort_keys=True) + "\n")

    def observe(self, frame):
        if frame.get("method") != "event":
            return
        params = frame.get("params", {})
        etype = params.get("type")
        payload = params.get("payload") or {}
        if etype == "gateway.ready":
            self.replay_epoch = payload.get("replay_epoch")
        if params.get("session_id") and params.get("session_id") == self.session_id:
            if isinstance(params.get("seq"), int):
                self.last_seq = max(self.last_seq, params["seq"])
            if params.get("replay_epoch"):
                self.session_epoch = params["replay_epoch"]
            if isinstance(params.get("execution_generation"), int):
                self.execution_generation = params["execution_generation"]
        if etype == "session.info":
            if isinstance(payload.get("execution_generation"), int):
                self.execution_generation = payload["execution_generation"]
            r = payload.get("running")
            if self.running and r is False:
                self.turns_ended += 1
            if isinstance(r, bool):
                self.running = r
        if etype:
            self.last_event_by_type[etype] = params

    async def read(self):
        frame = json.loads(await self.socket.recv())
        self.write("in", frame)
        self.observe(frame)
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

    async def handshake(self, watermarks=None, session_epochs=None, session_profiles=None):
        ready = await self.read()
        payload = ready.get("params", {}).get("payload", {})
        if payload.get("resumed_handshake") is True:
            params = {
                "capabilities": {"server_requests": True},
                "watermarks": watermarks or {},
            }
            if session_epochs:
                params["session_epochs"] = session_epochs
            if session_profiles:
                params["session_profiles"] = session_profiles
            return await self.call("client.hello", params)
        return await self.call("client.capabilities", {"server_requests": True})

    async def wait_event(self, event_type):
        if event_type in self.last_event_by_type:
            return self.last_event_by_type[event_type]
        while True:
            frame = await asyncio.wait_for(self.read(), TURN_TIMEOUT_SECONDS)
            params = frame.get("params", {})
            if frame.get("method") == "event" and params.get("type") == event_type:
                return params

    async def wait_turns(self, target_turns):
        while self.turns_ended < target_turns:
            await asyncio.wait_for(self.read(), TURN_TIMEOUT_SECONDS)


def ready_port(server):
    for line in server.stdout:
        if line.startswith("HERMES_BACKEND_READY port="):
            return int(line.strip().split("=")[1])
    raise SystemExit("hermes exited before it was ready")


async def run_step(step, recorder, port):
    if isinstance(step, Submit):
        await recorder.call(
            "prompt.submit",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "text": step.text,
                "submission_id": step.submission_id,
            },
        )
    elif isinstance(step, WaitEvent):
        await recorder.wait_event(step.event_type)
    elif isinstance(step, AnswerApproval):
        ev = recorder.last_event_by_type["approval.request"]
        payload = ev["payload"]
        gen = payload.get("execution_generation", recorder.execution_generation)
        await recorder.call(
            "approval.respond",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "execution_generation": gen,
                "prompt_id": payload["prompt_id"],
                "choice": step.choice,
            },
        )
    elif isinstance(step, AnswerClarify):
        ev = recorder.last_event_by_type["clarify.request"]
        payload = ev["payload"]
        gen = payload.get("execution_generation", recorder.execution_generation)
        await recorder.call(
            "clarify.respond",
            {
                "session_id": recorder.session_id,
                "execution_generation": gen,
                "prompt_id": payload["prompt_id"],
                "answer": step.answer,
            },
        )
    elif isinstance(step, Interrupt):
        await recorder.call(
            "session.interrupt",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "execution_generation": recorder.execution_generation,
            },
        )
    elif isinstance(step, Reconnect):
        await recorder.socket.close()
        new_socket = await websockets.connect(
            f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}", origin=None
        )
        recorder.socket = new_socket
        sid = recorder.session_id
        watermarks = {sid: recorder.last_seq}
        session_epochs = {sid: recorder.session_epoch} if recorder.session_epoch else None
        session_profiles = {sid: PROFILE}
        await recorder.handshake(watermarks, session_epochs, session_profiles)
        if step.probe_stale_epoch:
            await recorder.call(
                "session.events.since",
                {
                    "profile": PROFILE,
                    "session_id": sid,
                    "last_seen": recorder.last_seq,
                    "replay_epoch": "stale-epoch",
                },
            )
        if step.probe_pre_resume_ms > 0:
            try:
                while True:
                    await asyncio.wait_for(recorder.read(), step.probe_pre_resume_ms / 1000.0)
                    recorder.pre_resume_events += 1
            except TimeoutError:
                pass
        resumed = await recorder.call(
            "session.resume",
            {"profile": PROFILE, "session_id": sid, "display_projection": True},
        )
        res = resumed.get("result") or {}
        if isinstance(res.get("execution_generation"), int):
            recorder.execution_generation = res["execution_generation"]
        if res.get("running") is False and recorder.running:
            recorder.running = False
            recorder.turns_ended += 1
    elif isinstance(step, WaitTurnEnd):
        await recorder.wait_turns(step.turns)
    elif isinstance(step, Transcript):
        await recorder.call(
            "session.transcript",
            {"profile": PROFILE, "session_id": recorder.session_id},
        )
    elif isinstance(step, Rpc):
        recorder.muted = not step.recorded
        await recorder.call(step.method, step.params)
        recorder.muted = False


async def record(port, out, scenario):
    socket = await websockets.connect(f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}", origin=None)
    recorder = Recorder(socket, out)
    try:
        await recorder.handshake()
        await recorder.call("runtime.describe", {})
        await recorder.call("profiles.list", {})
        created = await recorder.call(
            "session.create",
            {"profile": PROFILE, "title": "Bot Chat", "hidden": True, "follow_profile_config": True},
        )
        if created["result"]["info"]["model"] != MODEL_ID:
            raise SystemExit("hermes is not using the fake provider")
        recorder.session_id = created["result"]["session_id"]
        recorder.session_epoch = created["result"].get("replay_epoch")
        recorder.execution_generation = created["result"].get("execution_generation", 0)
        for step in scenario.steps:
            await run_step(step, recorder, port)
    finally:
        await recorder.socket.close()
    return recorder


def start_isolated_hermes(home, provider, extra_config):
    hermes_home = write_hermes_home(
        Path(home) / ".hermes",
        provider.base_url,
        extra_config=extra_config,
    )
    managed = Path(home) / "managed"
    managed.mkdir()
    env = os.environ | {
        "HOME": home,
        "HERMES_HOME": str(hermes_home),
        "HERMES_MANAGED_DIR": str(managed),
        "HERMES_DASHBOARD_SESSION_TOKEN": TOKEN,
    }
    return subprocess.Popen(
        [os.environ["HERMES_BIN"], "serve", "--host", "127.0.0.1", "--port", "0"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )


def serve_scenario(scenario):
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(scenario.provider) as provider:
        server = start_isolated_hermes(home, provider, scenario.extra_config)
        try:
            port = ready_port(server)
            print(
                json.dumps({"port": port, "token": TOKEN, "model": MODEL_ID}),
                flush=True,
            )
            sys.stdin.read()
        finally:
            server.terminate()
            server.wait()


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "--serve":
        serve_scenario(SCENARIOS[sys.argv[2]])
        return
    name, out_path = sys.argv[1], Path(sys.argv[2])
    scenario = SCENARIOS[name]
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(scenario.provider) as provider:
        server = start_isolated_hermes(home, provider, scenario.extra_config)
        try:
            with out_path.open("w") as out:
                recorder = asyncio.run(record(ready_port(server), out, scenario))
            if name == "reconnect":
                print(f"reconnect pre_resume_events={recorder.pre_resume_events}")
        finally:
            server.terminate()
            server.wait()


main()
