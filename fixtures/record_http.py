import asyncio
import base64
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request
from pathlib import Path

import websockets
from tests.fakes.fake_llm_provider import FakeLLMServer, Text, write_hermes_home

TOKEN = "fixture-token"
PROFILE = "default"
SKILL_NAME = "fixture-skill"
SEARCH_QUERY = "fixture"
TURN_TIMEOUT_SECONDS = 60
CRON_WAIT_SECONDS = 15
OVERSIZED_MEDIA_BYTES = 26 * 1024 * 1024
PNG_1X1 = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
)
SKILL_MD = (
    "---\n"
    f"name: {SKILL_NAME}\n"
    "description: Agent-made fixture skill.\n"
    "---\n\n"
    "# Fixture Skill\n\n"
    "Follow these fixture steps.\n"
)


def seed_hermes_home(home: str, base_url: str) -> tuple[Path, Path, Path]:
    hermes_home = write_hermes_home(
        Path(home) / ".hermes",
        base_url,
        extra_config="approvals:\n  mode: 'off'\n",
    )
    skill_dir = hermes_home / "skills" / SKILL_NAME
    skill_dir.mkdir(parents=True, exist_ok=True)
    (skill_dir / "SKILL.md").write_text(SKILL_MD, encoding="utf-8")

    images_dir = hermes_home / "images"
    images_dir.mkdir(parents=True, exist_ok=True)
    media_path = images_dir / "fixture.png"
    media_path.write_bytes(PNG_1X1)

    oversized_path = images_dir / "oversized.png"
    with oversized_path.open("wb") as handle:
        handle.truncate(OVERSIZED_MEDIA_BYTES)

    return hermes_home, media_path, oversized_path


def start_isolated_hermes(home: str, hermes_home: Path) -> subprocess.Popen:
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


def ready_port(server: subprocess.Popen) -> int:
    for line in server.stdout:
        if line.startswith("HERMES_BACKEND_READY port="):
            return int(line.strip().split("=")[1])
    raise SystemExit("hermes exited before it was ready")


def fetch_http(port: int, path: str, method="GET", body=None) -> bytes:
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        method=method,
        data=json.dumps(body).encode() if body else None,
        headers={"X-Hermes-Session-Token": TOKEN, "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=TURN_TIMEOUT_SECONDS) as response:
        return response.read()


async def rpc(ws, next_id: int, method: str, params: dict) -> tuple[int, dict]:
    req_id = f"r{next_id}"
    payload = {"jsonrpc": "2.0", "id": req_id, "method": method, "params": params}
    await ws.send(json.dumps(payload))
    while True:
        frame = json.loads(await asyncio.wait_for(ws.recv(), TURN_TIMEOUT_SECONDS))
        if frame.get("id") == req_id:
            return next_id + 1, frame


def session_running(frame: dict) -> bool | None:
    if frame.get("method") != "event":
        return None
    params = frame.get("params") or {}
    if params.get("type") != "session.info":
        return None
    return (params.get("payload") or {}).get("running")


async def wait_turn_done(ws) -> None:
    started = False
    while True:
        frame = json.loads(await asyncio.wait_for(ws.recv(), TURN_TIMEOUT_SECONDS))
        running = session_running(frame)
        if running is None:
            continue
        if started and not running:
            return
        started = started or running


def wait_for_cron_run(port: int, job_id: str) -> bytes:
    quoted = urllib.parse.quote(job_id, safe="")
    path = f"/api/cron/jobs/{quoted}/runs?profile={PROFILE}&limit=10"
    deadline = time.monotonic() + CRON_WAIT_SECONDS
    last_body = b'{"runs":[],"limit":10}'
    while time.monotonic() < deadline:
        last_body = fetch_http(port, path)
        runs = json.loads(last_body).get("runs") or []
        if runs and runs[0].get("ended_at") is not None:
            return last_body
        time.sleep(0.2)
    return last_body


async def populate_hermes(port: int) -> str:
    url = f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}"
    async with websockets.connect(url, origin=None) as ws:
        await asyncio.wait_for(ws.recv(), TURN_TIMEOUT_SECONDS)
        next_id = 1
        next_id, _ = await rpc(
            ws,
            next_id,
            "client.hello",
            {"capabilities": {"server_requests": True}, "watermarks": {}},
        )
        next_id, created = await rpc(
            ws,
            next_id,
            "session.create",
            {"profile": PROFILE, "source": "gui"},
        )
        session_id = created["result"]["session_id"]
        next_id, _ = await rpc(
            ws,
            next_id,
            "prompt.submit",
            {
                "profile": PROFILE,
                "session_id": session_id,
                "text": f"hello {SEARCH_QUERY} fox",
                "submission_id": "http-fixture-sub-1",
            },
        )
        await wait_turn_done(ws)
        next_id, added = await rpc(
            ws,
            next_id,
            "cron.manage",
            {
                "action": "add",
                "name": "morning brief",
                "schedule": "0 9 * * *",
                "prompt": "Write the morning brief.",
                "profile": PROFILE,
            },
        )
        job_id = added["result"]["job_id"]
        await rpc(
            ws,
            next_id,
            "cron.submit",
            {"job_id": job_id, "request_id": "http-fixture-cron-1", "extra_prompt": ""},
        )
    wait_for_cron_run(port, job_id)
    return job_id


def write_recorded_responses(port: int, job_id: str, media_path: Path, out_dir: Path) -> None:
    targets = {
        "skills.json": f"/api/skills?profile={PROFILE}",
        "skill_content.json": f"/api/skills/content?name={SKILL_NAME}&profile={PROFILE}",
        "sessions_search.json": f"/api/sessions/search?q={SEARCH_QUERY}&profile={PROFILE}&limit=10",
        "cron_runs.json": f"/api/cron/jobs/{urllib.parse.quote(job_id, safe='')}/runs?profile={PROFILE}&limit=10",
        "media.json": f"/api/media?path={urllib.parse.quote(str(media_path), safe='')}&profile={PROFILE}",
    }
    for filename, path in targets.items():
        body = fetch_http(port, path)
        if TOKEN.encode("utf-8") in body:
            raise SystemExit(f"session token leaked into {filename}")
        (out_dir / filename).write_bytes(body)


def record_routine_editor(port: int, out_dir: Path) -> None:
    path = "/api/cron/jobs"
    frames = []
    create = {"name": "Digest", "schedule": "0 9 * * *", "prompt": "Write a digest.\nInclude links."}
    update = {"updates": {"name": "Evening digest", "schedule": "0 17 * * *", "prompt": "Summarize today."}}
    for method, body in (("POST", create), ("GET", None), ("PUT", update)):
        target = f"{path}?profile={PROFILE}"
        result = json.loads(fetch_http(port, target, method, body))
        frames.append(dict(method=method, target=target, body=body, result=result))
        if method == "POST":
            path += "/" + result["id"]
    data = json.dumps(frames, indent=2)
    if TOKEN in data:
        raise SystemExit("session token leaked into routine editor fixture")
    (out_dir / "cron_editor.json").write_text(data + "\n")


def record_all(out_dir: Path) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    responses = [
        Text("The quick fixture fox jumps over the lazy dog."),
        Text("Morning brief completed."),
    ]
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(responses) as provider:
        hermes_home, media_path, _ = seed_hermes_home(home, provider.base_url)
        server = start_isolated_hermes(home, hermes_home)
        try:
            port = ready_port(server)
            job_id = asyncio.run(populate_hermes(port))
            write_recorded_responses(port, job_id, media_path, out_dir)
            record_routine_editor(port, out_dir)
        finally:
            server.terminate()
            server.wait()


def serve() -> None:
    responses = [
        Text("The quick fixture fox jumps over the lazy dog."),
        Text("Morning brief completed."),
    ]
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(responses) as provider:
        hermes_home, media_path, oversized_path = seed_hermes_home(home, provider.base_url)
        server = start_isolated_hermes(home, hermes_home)
        try:
            port = ready_port(server)
            job_id = asyncio.run(populate_hermes(port))
            print(
                json.dumps(
                    {
                        "port": port,
                        "token": TOKEN,
                        "profile": PROFILE,
                        "skill_name": SKILL_NAME,
                        "search_query": SEARCH_QUERY,
                        "job_id": job_id,
                        "media_path": str(media_path),
                        "oversized_media_path": str(oversized_path),
                    }
                ),
                flush=True,
            )
            sys.stdin.read()
        finally:
            server.terminate()
            server.wait()


def main() -> None:
    if len(sys.argv) >= 2 and sys.argv[1] == "--serve":
        serve()
        return
    out_dir = Path(sys.argv[1]) if len(sys.argv) >= 2 else Path(__file__).resolve().parent / "http"
    record_all(out_dir)


if __name__ == "__main__":
    main()
