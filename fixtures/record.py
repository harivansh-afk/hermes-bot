import asyncio
import base64
import json
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

import psutil
import websockets
from fixture_gateway import ready_gateway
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
TINY_PNG_BASE64 = base64.b64encode(
    bytes.fromhex(
        "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
        "0000000a49444154789c63000100000500010d0a2db40000000049454e44ae426082"
    )
).decode("ascii")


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

    async def run(self, recorder):
        params = dict(self.params)
        if self.method in (
            "complete.slash", "slash.exec", "session.steer", "session.stats", "session.context_breakdown",
            "session.info", "subagent.list", "subagent.tail", "session.transcript",
        ):
            params.update(profile=PROFILE, session_id=recorder.session_id)
        if self.method in ("subagent.tail", "session.transcript"):
            params["subagent_id"] = recorder.last_event_by_type["subagent.start"]["payload"]["subagent_id"]
        if self.method == "session.steer":
            params["execution_generation"] = recorder.execution_generation
        recorder.muted = not self.recorded
        await recorder.call(self.method, params)
        recorder.muted = False


@dataclass(frozen=True)
class CreateSideChat:
    pass


@dataclass(frozen=True)
class SubmitEx:
    text: str
    submission_id: str
    clarify_batch: bool = False
    use_last_image: bool = False


@dataclass(frozen=True)
class AnswerServerRequest:
    method: str
    result: dict | None = None
    clarify_answers: list[str] | None = None


@dataclass(frozen=True)
class ExportChat:
    pass


@dataclass(frozen=True)
class MutateSession:
    operation: str
    payload: dict
    request_id: str
    stale_generation: int | None = None
    include_generation: bool = False
    through_first_answer: bool = False

    async def run(self, recorder):
        payload = self.payload
        if self.through_first_answer:
            answer = next(row for row in recorder.display_messages if row["role"] == "assistant")
            payload = {"through_message_id": answer["row_id"]}
        params = {
            "profile": PROFILE,
            "session_id": recorder.session_id,
            "request_id": self.request_id,
            "expected_revision": recorder.revision,
            "operation": self.operation,
            "payload": payload,
        }
        if self.stale_generation is not None:
            params["expected_generation"] = self.stale_generation
        elif self.include_generation:
            params["expected_generation"] = recorder.execution_generation
        reply = await recorder.call("session.mutate", params)
        res = reply.get("result") or {}
        if isinstance(res.get("revision"), int):
            recorder.revision = res["revision"]
        if isinstance(res.get("execution_generation"), int):
            recorder.execution_generation = res["execution_generation"]
        if self.through_first_answer:
            await recorder.call(
                "session.transcript",
                {"profile": PROFILE, "session_id": res["branched_session_id"]},
            )


@dataclass(frozen=True)
class ModelOptions:
    pass


@dataclass(frozen=True)
class ListSessions:
    scope: str


@dataclass(frozen=True)
class AttachImage:
    filename: str


@dataclass(frozen=True)
class AttachFile:
    name: str
    content: str


@dataclass(frozen=True)
class CronManage:
    action: str
    name: str | None = None
    schedule: str | None = None
    prompt: str | None = None
    use_last_job: bool = False
    recorded: bool = True


@dataclass(frozen=True)
class CronSubmit:
    request_id: str


@dataclass(frozen=True)
class WaitWatchEvent:
    event_type: str
    timeout_s: float = 3.0


@dataclass(frozen=True)
class RestartHermes:
    pass


@dataclass(frozen=True)
class MessageReact:
    newest_role: str
    emoji: str


@dataclass(frozen=True)
class ResumeCurrent:
    pass


@dataclass(frozen=True)
class Scenario:
    provider: object
    steps: list
    extra_config: str = "approvals:\n  mode: 'off'\n"
    extra_files: dict = field(default_factory=dict)
    create_bot_chat: bool = True
    seed_on_serve: bool = False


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
    "slash": Scenario(
        provider=[],
        extra_files={"skills/example/SKILL.md": "---\nname: example\ndescription: Give an example.\n---\nGive a short example.\n"},
        steps=[
            Rpc("slash.exec", {"command": "/version", "ask_owner": "viewer-1"}),
            Rpc("slash.exec", {"command": "/plan a trip", "ask_owner": "viewer-2"}),
            Rpc("slash.exec", {"command": "/example rust", "ask_owner": "viewer-3"}),
            Rpc("slash.exec", {"command": "/palette", "ask_owner": "viewer-4"}),
        ],
    ),
    "composer": Scenario(
        provider=[Text("Streaming slowly while the user steers the turn.", chunk_chars=2, delay_per_chunk=0.08)],
        steps=[
            Rpc("complete.slash", {"text": "/verbos"}),
            Rpc("complete.slash", {"text": "/verbose d"}),
            Rpc("command.resolve", {"profile": PROFILE, "name": "help"}),
            Submit("stream slowly", "sub-1"),
            WaitEvent("message.delta"),
            Rpc("session.steer", {"text": "Include a short example"}),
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
    "branch_message": Scenario(
        provider=[Text("First answer."), Text("Later answer.")],
        create_bot_chat=False,
        steps=[
            CreateSideChat(),
            Submit("first question", "sub-1"),
            WaitTurnEnd(),
            Submit("later question", "sub-2"),
            WaitTurnEnd(2),
            ResumeCurrent(),
            MutateSession("branch", {}, "req-branch-at", include_generation=True, through_first_answer=True),
        ],
    ),
    "chat_copy": Scenario(
        provider=[Text("Hello from the original.")],
        create_bot_chat=False,
        steps=[
            CreateSideChat(),
            Submit("hello original", "sub-1"),
            WaitTurnEnd(),
            ResumeCurrent(),
            ExportChat(),
            MutateSession("branch", {}, "req-branch-1", include_generation=True),
        ],
    ),
    "chats": Scenario(
        provider=[
            Text("Hello from the side chat."),
            Text("Cron run finished."),
        ],
        steps=[
            CreateSideChat(),
            Submit("hello side chat", "sub-1"),
            WaitTurnEnd(),
            ListSessions("live"),
            ListSessions("stored"),
            ResumeCurrent(),
            MutateSession("rename", {"title": "Project Notes"}, "req-rename-1"),
            MutateSession("sidebar", {"pinned": True, "unread": True}, "req-sidebar-1"),
            CronManage("add", name="side cron", schedule="0 9 * * *", prompt="Run check.", recorded=False),
            CronSubmit("req-cron-run-1"),
            RestartHermes(),
            ListSessions("live"),
            ListSessions("stored"),
            ResumeCurrent(),
            MutateSession("delete", {}, "req-delete-1", include_generation=True),
        ],
    ),
    "models": Scenario(
        provider=[
            Text(
                "Streaming slowly while the model switches for the next turn.",
                chunk_chars=3,
                delay_per_chunk=0.06,
            ),
            Text("Reply on the newly picked model."),
        ],
        steps=[
            CreateSideChat(),
            ModelOptions(),
            MutateSession(
                "model",
                {"model": "alpha-1", "provider": "custom:agents-alpha"},
                "req-model-stale",
                stale_generation=99,
            ),
            MutateSession(
                "model",
                {"model": "alpha-1", "provider": "custom:agents-alpha"},
                "req-model-1",
                include_generation=True,
            ),
            Submit("slow turn before switch", "sub-1"),
            WaitEvent("message.delta"),
            MutateSession(
                "model",
                {"model": "alpha-2", "provider": "custom:agents-alpha"},
                "req-model-deferred",
                include_generation=True,
            ),
            WaitTurnEnd(),
            Submit("turn after deferred switch", "sub-2"),
            WaitTurnEnd(turns=2),
            Transcript(),
        ],
        extra_config=(
            "approvals:\n  mode: 'off'\n"
            "providers:\n"
            "  agents-alpha:\n"
            "    name: Agents Alpha\n"
            "    base_url: {base_url}\n"
            "    api_key: dummy-key\n"
            "    models:\n"
            "      - alpha-1\n"
            "      - alpha-2\n"
            "model_aliases:\n"
            "  a1:\n"
            "    provider: custom:agents-alpha\n"
            "    model: alpha-1\n"
        ),
    ),
    "profile_look": Scenario(
        provider=[],
        steps=[
            Rpc(
                "profiles.configure",
                {
                    "name": PROFILE,
                    "ui_meta": {
                        "hermes-bot": {
                            "shape": "star",
                            "color": "blue",
                            "pinned": True,
                            "pin_order": 0,
                            "section_id": "sec-work",
                            "section_name": "Work",
                            "hidden": False,
                            "display_name": "Scout",
                        },
                        "hermes-bots": {
                            "shape": "hexagon",
                            "color": "blue",
                            "pinned": True,
                            "hidden": False,
                            "sectionId": "sec-work",
                            "sectionName": "Work",
                            "title": "Scout",
                            "custom": True,
                        },
                    },
                    "ui_meta_expected_revisions": {"hermes-bot": 0, "hermes-bots": 0},
                },
            ),
            Rpc(
                "profiles.configure",
                {
                    "name": PROFILE,
                    "ui_meta": {"hermes-bot": {"shape": "cloud", "color": "red"}},
                    "ui_meta_expected_revisions": {"hermes-bot": 0},
                },
            ),
            Rpc("profiles.list", {}),
        ],
    ),
    "profile_model": Scenario(
        provider=[],
        steps=[
            Rpc(
                "profiles.configure",
                {"name": PROFILE, "model": "alpha-2", "provider": "custom:agents-alpha"},
            ),
            Rpc("profiles.list", {}),
            Rpc(
                "profiles.configure",
                {"name": PROFILE, "model": "openai/gpt-5.5-pro", "provider": "openrouter"},
            ),
            Rpc(
                "profiles.configure",
                {
                    "name": PROFILE,
                    "model": "alpha-1",
                    "provider": "custom:agents-alpha",
                    "confirm_expensive_model": True,
                },
            ),
            Rpc("profiles.list", {}),
        ],
        extra_config=(
            "providers:\n"
            "  agents-alpha:\n"
            "    name: Agents Alpha\n"
            "    base_url: {base_url}\n"
            "    api_key: dummy-key\n"
            "    models:\n"
            "      - alpha-1\n"
            "      - alpha-2\n"
        ),
    ),
    "clarify_batch": Scenario(
        provider=[
            ToolCall(
                "clarify",
                {
                    "questions": [
                        {"question": "Pick a color?", "choices": ["Blue", "Red"]},
                        {"question": "Pick a size?", "choices": ["Small", "Large"]},
                    ]
                },
            ),
            Text("Using Blue and Large."),
        ],
        steps=[
            CreateSideChat(),
            SubmitEx("configure options", "sub-1", clarify_batch=True),
            AnswerServerRequest("clarify", clarify_answers=["Blue", "Large"]),
            WaitTurnEnd(),
            Transcript(),
        ],
    ),
    "masked_prompts": Scenario(
        provider=[
            ToolCall("terminal", {"command": "sudo -k && sudo echo fixture_sudo"}),
            Text("Sudo prompt handled."),
            ToolCall("skill_view", {"name": "needs-secret"}),
            Text("Secret prompt handled."),
        ],
        steps=[
            CreateSideChat(),
            Submit("run sudo command", "sub-1"),
            AnswerServerRequest("sudo", result={"value": ""}),
            WaitTurnEnd(),
            Submit("load secret skill", "sub-2"),
            AnswerServerRequest("secret", result={"value": "fixture-secret-value"}),
            WaitTurnEnd(turns=2),
            Transcript(),
        ],
        extra_files={
            "skills/needs-secret/SKILL.md": (
                "---\n"
                "name: needs-secret\n"
                "description: Fixture skill requiring a secret\n"
                "required_environment_variables:\n"
                "  - name: FIXTURE_SECRET_KEY\n"
                "    prompt: Enter fixture secret key\n"
                "---\n"
                "# Needs Secret\nUses FIXTURE_SECRET_KEY.\n"
            ),
        },
    ),
    "routines": Scenario(
        provider=[
            Text("Routine ran cleanly."),
        ],
        steps=[
            CronManage("add", name="daily digest", schedule="0 9 * * *", prompt="Write daily digest.", recorded=False),
            CronManage("list"),
            CronManage("pause", use_last_job=True),
            CronManage("list"),
            CronManage("resume", use_last_job=True),
            CronSubmit("req-routine-run-1"),
            WaitWatchEvent("cron.changed"),
            CronManage("remove", use_last_job=True),
            CronManage("list"),
        ],
    ),
    "inspector": Scenario(
        provider=[
            ToolCall("delegate_task", {"goal": "Check build status", "context": "Fixture check", "background": False}),
            Text("Subagent verified the build.", chunk_chars=2, delay_per_chunk=0.04),
            Text("Parent received the subagent summary."),
        ],
        steps=[
            Submit("delegate verification", "sub-1"),
            WaitEvent("subagent.start"),
            Rpc("subagent.list", {}),
            Rpc("subagent.tail", {}),
            WaitTurnEnd(),
            Rpc("session.transcript", {"limit": 40, "order": "latest"}),
            Rpc("session.stats", {}),
            Rpc("session.context_breakdown", {}),
            Rpc("session.info", {}),
            Rpc("profiles.describe", {"name": PROFILE}),
        ],
    ),
    "subagent_todo_react": Scenario(
        provider=[
            ToolCall(
                "todo_list",
                {
                    "todos": [
                        {"id": "1", "content": "Inspect workspace", "status": "completed"},
                        {"id": "2", "content": "Run checks", "status": "in_progress"},
                    ]
                },
            ),
            ToolCall("react_to_message", {"emoji": "👍"}),
            Text("Checklist updated and reacted."),
            ToolCall(
                "delegate_task",
                {"goal": "Check build status", "context": "Fixture check", "background": False},
            ),
            Text("Subagent verified the build."),
            Text("Parent received the subagent summary."),
        ],
        steps=[
            CreateSideChat(),
            Submit("plan and react", "sub-1"),
            WaitTurnEnd(),
            MessageReact("assistant", "🔥"),
            Submit("delegate verification", "sub-2"),
            WaitTurnEnd(turns=2),
            Transcript(),
        ],
        extra_config="approvals:\n  mode: 'off'\ndisplay:\n  message_reactions: true\n",
    ),
    "attachments": Scenario(
        provider=[
            Text("I received the image and file."),
        ],
        steps=[
            CreateSideChat(),
            AttachImage("dot.png"),
            AttachFile("notes.txt", "hello attachment"),
            SubmitEx("check these attachments", "sub-1", use_last_image=True),
            WaitTurnEnd(),
            Transcript(),
        ],
    ),
    "e2e_chrome": Scenario(
        provider=[
            ToolCall("terminal", {"command": "sleep 1.2 && echo chrome-ok"}),
            Text("Done running the command:\n\n```rust\nfn greet() {\n    println!(\"chrome\");\n}\n```"),
            Text("\n\n".join(f"Paragraph {n} of the long reply." for n in range(1, 81))),
        ],
        steps=DEFAULT_STEPS,
    ),
    "e2e_busy": Scenario(
        provider=[
            Text(
                "The first slow answer keeps talking for a long while so a new message can cut it short.",
                chunk_chars=2,
                delay_per_chunk=0.1,
            ),
            Text("Answer to the message that cut in."),
            Text(
                "The second slow answer runs to its last word before the waiting message starts.",
                chunk_chars=2,
                delay_per_chunk=0.06,
            ),
            Text("Answer to the message that waited."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "details_rpc": Scenario(
        provider=[],
        steps=[
            Rpc("mcp.servers.status", {"profile": PROFILE}),
            Rpc("commands.catalog", {"profile": PROFILE}),
        ],
        extra_config=(
            "approvals:\n  mode: 'off'\n"
            "mcp_servers:\n"
            "  docs:\n"
            "    command: /bin/true\n"
            "    lazy: true\n"
            "  archived:\n"
            "    command: /bin/true\n"
            "    enabled: false\n"
        ),
    ),
    "e2e_details": Scenario(
        provider=[
            Text("Reply on the picked model."),
            Text(
                "This slow stream will be stopped before it finishes talking.",
                chunk_chars=2,
                delay_per_chunk=0.1,
            ),
            Text("Routine run finished."),
            Text("Received your attached image."),
        ],
        steps=[
            CronManage(
                "add",
                name="morning brief",
                schedule="0 9 * * *",
                prompt="Write the morning brief.",
                recorded=False,
            ),
        ],
        extra_config=(
            "approvals:\n  mode: 'off'\n"
            "providers:\n"
            "  agents-alpha:\n"
            "    name: Agents Alpha\n"
            "    base_url: {base_url}\n"
            "    api_key: dummy-key\n"
            "    discover_models: false\n"
            "    models:\n"
            "      - alpha-1\n"
            "      - alpha-2\n"
            "model_aliases:\n"
            "  a1:\n"
            "    provider: custom:agents-alpha\n"
            "    model: alpha-1\n"
            "mcp_servers:\n"
            "  docs:\n"
            "    command: /bin/true\n"
            "    lazy: true\n"
        ),
        extra_files={
            "skills/e2e-agent-skill/SKILL.md": (
                "---\n"
                "name: e2e-agent-skill\n"
                "description: Skill created by the bot for e2e verification.\n"
                "---\n\n"
                "# E2E Agent Skill\n\n"
                "Always check the isolated fixture.\n"
            ),
        },
        seed_on_serve=True,
    ),
    "cards_checklist": Scenario(
        provider=[
            ToolCall(
                "todo_list",
                {
                    "todos": [
                        {"id": "1", "content": "Inspect workspace", "status": "completed"},
                        {"id": "2", "content": "Run checks", "status": "in_progress"},
                    ]
                },
            ),
            ToolCall(
                "todo_list",
                {
                    "todos": [
                        {"id": "1", "content": "Inspect workspace", "status": "completed"},
                        {"id": "2", "content": "Run checks", "status": "completed"},
                    ]
                },
            ),
            Text("All checklist tasks finished."),
        ],
        steps=DEFAULT_STEPS,
    ),
    "demo": Scenario(
        provider=[
            Text(
                "Here is the plan for today.\n\n"
                "1. Review the **open pull requests**.\n"
                "2. Run the benchmark and compare it with last week.\n"
                "3. Write up the result.\n\n"
                "| Task | Owner | Due | Status | Notes |\n"
                "| --- | --- | --- | --- | --- |\n"
                "| Review pull requests | Scout | Monday | In progress | Two are waiting on a second reviewer before they can merge |\n"
                "| Benchmark | Scout | Tuesday | Not started | Needs the new dataset to finish uploading first |\n\n"
                "```rust\nfn main() {\n    let greeting = \"hello from the fixture provider, on one long line that should scroll\";\n    println!(\"{greeting}\");\n}\n```\n\n"
                "Tell me which one to start with."
            ),
        ]
        + [
            step
            for _ in range(8)
            for step in (
                ToolCall("terminal", {"command": "sleep 6; echo fixture"}),
                Text(
                    "Done. The command printed `fixture`. "
                    + "This reply is long enough to stream for a few seconds so the typing state stays visible. " * 6,
                    reasoning="Run the command, read the output, then answer.",
                    delay_per_chunk=0.03,
                ),
            )
        ],
        steps=[
            Rpc(
                "profiles.configure",
                {
                    "name": PROFILE,
                    "ui_meta": {
                        "hermes-bot": {
                            "shape": "blob",
                            "color": "black",
                            "pinned": True,
                            "pin_order": 0,
                            "hidden": False,
                            "display_name": "Spark",
                        }
                    },
                    "ui_meta_expected_revisions": {"hermes-bot": 0},
                },
                recorded=False,
            ),
        ]
        + [
            step
            for name, shape, color in (
                ("dev", "star", "lemon"),
                ("shopper", "clover", "magenta"),
                ("school", "square", "violet"),
                ("work", "wedge", "cyan"),
                ("career", "teardrop", "red"),
                ("socials", "teardrop", "blue"),
            )
            for step in (
                Rpc("profiles.create", {"name": name, "clone_from": PROFILE, "description": ""}, recorded=False),
                Rpc(
                    "profiles.configure",
                    {
                        "name": name,
                        "ui_meta": {
                            "hermes-bot": {
                                "shape": shape,
                                "color": color,
                                "pinned": False,
                                "hidden": False,
                                "display_name": name.capitalize(),
                            }
                        },
                        "ui_meta_expected_revisions": {"hermes-bot": 0},
                    },
                    recorded=False,
                ),
            )
        ]
        + [
            Submit("What is the plan for today?", "demo-1"),
            WaitTurnEnd(),
        ],
        seed_on_serve=True,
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
        self.revision = 0
        self.execution_generation = 0
        self.running = False
        self.turns_ended = 0
        self.last_event_by_type = {}
        self.server_requests = []
        self.last_image = None
        self.last_file_ref = None
        self.last_job_id = None
        self.pre_resume_events = 0
        self.muted = False

    def write(self, direction, frame):
        if self.muted:
            return
        self.out.write(json.dumps({"dir": direction, "frame": frame}, sort_keys=True) + "\n")

    def observe(self, frame):
        if "method" in frame and "id" in frame:
            self.server_requests.append(frame)
            return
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
        if etype == "session.info" and params.get("session_id") == self.session_id:
            if isinstance(payload.get("execution_generation"), int):
                self.execution_generation = payload["execution_generation"]
            if isinstance(payload.get("revision"), int):
                self.revision = payload["revision"]
            r = payload.get("running")
            if self.running and r is False:
                self.turns_ended += 1
            if isinstance(r, bool):
                self.running = r
        if etype:
            self.last_event_by_type[etype] = params

    async def read(self):
        return self.receive(await self.socket.recv())

    def receive(self, raw):
        frame = json.loads(raw)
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
            if frame.get("id") == request["id"] and "method" not in frame:
                return frame

    async def reply_server_request(self, request_id, result):
        response = {"jsonrpc": "2.0", "id": request_id, "result": result}
        self.write("out", response)
        await self.socket.send(json.dumps(response))

    async def wait_server_request(self, method):
        for index, req in enumerate(self.server_requests):
            if req.get("method") == method:
                return self.server_requests.pop(index)
        while True:
            frame = await asyncio.wait_for(self.read(), TURN_TIMEOUT_SECONDS)
            if frame.get("method") == method and "id" in frame:
                self.server_requests.pop()
                return frame

    async def handshake(self, watermarks=None, session_epochs=None, session_profiles=None, ready=None):
        if ready is None:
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


async def run_step(step, recorder, port, restart_fn=None):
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
    elif isinstance(step, SubmitEx):
        text = step.text
        if recorder.last_file_ref:
            text = f"{text}\n{recorder.last_file_ref}"
        params = {
            "profile": PROFILE,
            "session_id": recorder.session_id,
            "text": text,
            "submission_id": step.submission_id,
        }
        if step.clarify_batch:
            params["clarify_batch"] = True
        if step.use_last_image and recorder.last_image:
            params["attachments"] = [recorder.last_image]
        await recorder.call("prompt.submit", params)
    elif isinstance(step, CreateSideChat):
        created = await recorder.call(
            "session.create",
            {"profile": PROFILE, "source": "gui"},
        )
        res = created["result"]
        recorder.session_id = res["session_id"]
        recorder.session_epoch = res.get("replay_epoch")
        recorder.last_seq = res.get("last_sequence", 0)
        recorder.revision = res.get("revision", 0)
        recorder.execution_generation = res.get("execution_generation", 0)
    elif isinstance(step, AnswerServerRequest):
        req = await recorder.wait_server_request(step.method)
        if step.clarify_answers is not None:
            qs = req["params"]["questions"]
            answers = {q["qid"]: ans for q, ans in zip(qs, step.clarify_answers)}
            for q in qs[:-1]:
                lock = await recorder.call("clarify.lock", {
                    "profile": PROFILE,
                    "request_id": req["id"],
                    "question_id": q["qid"],
                    "answer": answers[q["qid"]],
                })
                if lock.get("result", {}).get("status") != "ok":
                    raise RuntimeError(f"clarify.lock: {lock}")
            result = {"answers": answers, "outcome": "submitted"}
        else:
            result = step.result or {}
        await recorder.reply_server_request(req["id"], result)
    elif isinstance(step, ExportChat):
        await recorder.call(
            "session.export",
            {"profile": PROFILE, "session_id": recorder.session_id, "format": "md", "redact": True},
        )
    elif isinstance(step, (MutateSession, Rpc)):
        await step.run(recorder)
    elif isinstance(step, ModelOptions):
        await recorder.call(
            "model.options",
            {"profile": PROFILE, "session_id": recorder.session_id, "explicit_only": True},
        )
    elif isinstance(step, ListSessions):
        await recorder.call(
            "session.list",
            {"profile": PROFILE, "scope": step.scope, "picker": True, "include_hidden": True},
        )
    elif isinstance(step, AttachImage):
        reply = await recorder.call(
            "image.attach_bytes",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "content_base64": TINY_PNG_BASE64,
                "filename": step.filename,
            },
        )
        res = reply["result"]
        recorder.last_image = {"path": res["path"], "mime": res["mime"]}
    elif isinstance(step, AttachFile):
        data_url = "data:text/plain;base64," + base64.b64encode(step.content.encode("utf-8")).decode("ascii")
        reply = await recorder.call(
            "file.attach",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "data_url": data_url,
                "name": step.name,
            },
        )
        recorder.last_file_ref = reply["result"]["ref_text"]
    elif isinstance(step, CronManage):
        params = {"action": step.action, "profile": PROFILE}
        if step.action == "list":
            params["include_disabled"] = True
        if step.use_last_job:
            params["name"] = recorder.last_job_id
        elif step.name is not None:
            params["name"] = step.name
        if step.schedule is not None:
            params["schedule"] = step.schedule
        if step.prompt is not None:
            params["prompt"] = step.prompt
        recorder.muted = not step.recorded
        reply = await recorder.call("cron.manage", params)
        recorder.muted = False
        if step.action == "add" and reply.get("result", {}).get("job_id"):
            recorder.last_job_id = reply["result"]["job_id"]
    elif isinstance(step, CronSubmit):
        await recorder.call(
            "cron.submit",
            {"job_id": recorder.last_job_id, "request_id": step.request_id, "extra_prompt": ""},
        )
    elif isinstance(step, WaitWatchEvent):
        if step.event_type in recorder.last_event_by_type:
            return
        try:
            while True:
                frame = await asyncio.wait_for(recorder.read(), step.timeout_s)
                params = frame.get("params", {})
                if frame.get("method") == "event" and params.get("type") == step.event_type:
                    return
        except TimeoutError:
            pass
    elif isinstance(step, RestartHermes):
        await recorder.socket.close()
        new_port = restart_fn()
        recorder.socket = await websockets.connect(
            f"ws://127.0.0.1:{new_port}/api/ws?token={TOKEN}", origin=None
        )
        await recorder.handshake()
    elif isinstance(step, MessageReact):
        await recorder.call(
            "message.react",
            {
                "profile": PROFILE,
                "session_id": recorder.session_id,
                "newest_role": step.newest_role,
                "emoji": step.emoji,
            },
        )
    elif isinstance(step, ResumeCurrent):
        resumed = await recorder.call(
            "session.resume",
            {"profile": PROFILE, "session_id": recorder.session_id, "display_projection": True},
        )
        res = resumed.get("result") or {}
        recorder.display_messages = res.get("display_messages")
        if isinstance(res.get("revision"), int):
            recorder.revision = res["revision"]
        if isinstance(res.get("execution_generation"), int):
            recorder.execution_generation = res["execution_generation"]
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
                "profile": PROFILE,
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


async def record(port, out, scenario, restart_fn=None):
    url = f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}"
    async with ready_gateway(url, TURN_TIMEOUT_SECONDS) as (socket, ready):
        recorder = Recorder(socket, out)
        await recorder.handshake(ready=recorder.receive(ready))
        return await run_scenario(recorder, port, scenario, restart_fn)


async def run_scenario(recorder, port, scenario, restart_fn):
    try:
        await recorder.call("runtime.describe", {})
        await recorder.call("profiles.list", {})
        if scenario.create_bot_chat:
            created = await recorder.call(
                "session.create",
                {"profile": PROFILE, "title": "Bot Chat", "hidden": True, "follow_profile_config": True},
            )
            if created["result"]["info"]["model"] != MODEL_ID:
                raise SystemExit("hermes is not using the fake provider")
            recorder.session_id = created["result"]["session_id"]
            recorder.session_epoch = created["result"].get("replay_epoch")
            recorder.revision = created["result"].get("revision", 0)
            recorder.execution_generation = created["result"].get("execution_generation", 0)
        for step in scenario.steps:
            await run_step(step, recorder, port, restart_fn=restart_fn)
    finally:
        await recorder.socket.close()
    return recorder


def hermes_env(home, hermes_home, managed):
    return os.environ | {
        "HOME": home,
        "HERMES_HOME": str(hermes_home),
        "HERMES_MANAGED_DIR": str(managed),
        "HERMES_DASHBOARD_SESSION_TOKEN": TOKEN,
    }


def spawn_hermes_process(home, hermes_home, managed):
    return subprocess.Popen(
        [os.environ["HERMES_BIN"], "serve", "--host", "127.0.0.1", "--port", "0"],
        env=hermes_env(home, hermes_home, managed),
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )


def stop_hermes(server, home, hermes_home, managed):
    server.terminate()
    server.wait()
    subprocess.run(
        [os.environ["HERMES_BIN"], "gateway", "stop", "--yes"],
        env=hermes_env(home, hermes_home, managed),
        stdout=subprocess.DEVNULL,
    )
    left = [
        process.pid
        for process in psutil.process_iter(["environ"])
        if (process.info["environ"] or {}).get("HERMES_HOME") == str(hermes_home)
    ]
    if left:
        raise SystemExit(f"processes {left} still use {hermes_home} after shutdown")


def prepare_hermes_home(home, provider, extra_config, extra_files=None):
    rendered = extra_config.replace("{base_url}", provider.base_url)
    hermes_home = write_hermes_home(
        Path(home) / ".hermes",
        provider.base_url,
        extra_config=rendered,
    )
    for rel_path, content in (extra_files or {}).items():
        target = hermes_home / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")
    managed = Path(home) / "managed"
    managed.mkdir(exist_ok=True)
    return hermes_home, managed


async def wait_for_gateway(port):
    url = f"ws://127.0.0.1:{port}/api/ws?token={TOKEN}"
    async with ready_gateway(url, TURN_TIMEOUT_SECONDS) as (_, frame):
        if json.loads(frame)["params"]["type"] != "gateway.ready":
            raise RuntimeError("expected gateway.ready before starting the client")


def serve_scenario(scenario):
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(scenario.provider) as provider:
        hermes_home, managed = prepare_hermes_home(home, provider, scenario.extra_config, scenario.extra_files)
        server = spawn_hermes_process(home, hermes_home, managed)
        try:
            port = ready_port(server)
            if scenario.seed_on_serve:
                with open(os.devnull, "w") as sink:
                    asyncio.run(record(port, sink, scenario))
            else:
                asyncio.run(wait_for_gateway(port))
            print(
                json.dumps({"port": port, "token": TOKEN, "model": MODEL_ID}),
                flush=True,
            )
            sys.stdin.read()
        finally:
            stop_hermes(server, home, hermes_home, managed)


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "--serve":
        serve_scenario(SCENARIOS[sys.argv[2]])
        return
    name, out_path = sys.argv[1], Path(sys.argv[2])
    scenario = SCENARIOS[name]
    with tempfile.TemporaryDirectory() as home, FakeLLMServer(scenario.provider) as provider:
        hermes_home, managed = prepare_hermes_home(home, provider, scenario.extra_config, scenario.extra_files)
        state = {"server": spawn_hermes_process(home, hermes_home, managed)}

        def restart():
            state["server"].terminate()
            state["server"].wait()
            state["server"] = spawn_hermes_process(home, hermes_home, managed)
            return ready_port(state["server"])

        try:
            with out_path.open("w") as out:
                recorder = asyncio.run(record(ready_port(state["server"]), out, scenario, restart_fn=restart))
            if name == "reconnect":
                print(f"reconnect pre_resume_events={recorder.pre_resume_events}")
        finally:
            stop_hermes(state["server"], home, hermes_home, managed)


main()
