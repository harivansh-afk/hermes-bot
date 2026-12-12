import argparse
import ast
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
PROTO = ROOT / "crates/hermes-proto/src"
LOCK = json.loads((ROOT / "flake.lock").read_text())["nodes"]["hermes-agent"]["locked"]
UPSTREAM = f"{LOCK['owner']}/{LOCK['repo']}"
ROUTES = {
    "GET /api/skills",
    "GET /api/skills/content",
    "GET /api/sessions/search",
    "GET /api/cron/jobs/{job_id}",
    "POST /api/cron/jobs",
    "PUT /api/cron/jobs/{job_id}",
    "GET /api/cron/jobs/{job_id}/runs",
    "POST /api/cron/jobs/{job_id}/trigger",
    "POST /api/cron/jobs/{job_id}/cancel",
    "GET /api/media",
    "GET /api/fs/download",
    "GET /api/config",
    "DELETE /api/profiles/{name}",
    "WEBSOCKET /api/ws",
}
UNCATALOGUED = {
    "agent.step",
    "approval.request",
    "approval.settled",
    "clarify.request",
    "clarify.settled",
    "session.replay_gap",
    "session.updated",
}


def git(repo, *args):
    command = ["git", "-C", repo, *args]
    return subprocess.check_output(command, text=True).rstrip()


def routes(repo, rev):
    files = git(repo, "ls-tree", "-r", "--name-only", rev, "hermes_cli/web_routers")
    for path in files.splitlines():
        if not path.endswith(".py"):
            continue
        tree = ast.parse(git(repo, "show", f"{rev}:{path}"), filename=path)
        for fn in tree.body:
            if isinstance(fn, (ast.FunctionDef, ast.AsyncFunctionDef)):
                yield from endpoints(fn)


def endpoints(fn):
    for decorator in fn.decorator_list:
        match decorator:
            case ast.Call(func=ast.Attribute(attr=verb), args=[ast.Constant(value=path), *_]):
                key = f"{verb.upper()} {path}"
                if key in ROUTES:
                    yield key, signature(fn.args)


def signature(args):
    fields = args.args + args.kwonlyargs
    defaults = [None] * (len(args.args) - len(args.defaults)) + args.defaults + args.kw_defaults
    return {
        "properties": {field.arg: ast.unparse(field.annotation) for field in fields},
        "required": [field.arg for field, default in zip(fields, defaults, strict=True) if default is None],
    }


def catalog(doc, methods, events):
    absent = UNCATALOGUED - {entry["name"] for entry in doc["x-notifications"]}
    groups = [
        (("methods", "x-canonical-methods"), methods),
        (("x-notifications",), events - absent),
        (("x-server-requests",), {"secret", "sudo", "clarify"}),
    ]
    for sections, names in groups:
        missing = names.copy()
        for section in sections:
            entries = {entry["name"]: entry for entry in doc[section]}
            missing.difference_update(entries)
            for name in sorted(names & entries.keys()):
                entry = entries[name]
                entry.pop("summary", None)
                yield f"{section} {name}", entry
        if missing:
            raise SystemExit(f"Missing {sections}: {sorted(missing)}")


def references(node):
    if isinstance(node, dict):
        if "$ref" in node:
            yield node["$ref"]
        for value in node.values():
            yield from references(value)
    elif isinstance(node, list):
        for value in node:
            yield from references(value)


def contracts(repo, rev, methods, events):
    doc = json.loads(git(repo, "show", f"{rev}:apps/shared/src/gateway-contract.openrpc.json"))
    items = dict(catalog(doc, methods, events))
    pending = set(references(items))
    while pending:
        ref = pending.pop()
        schema = doc["components"]["schemas"][ref.removeprefix("#/components/schemas/")]
        items[ref] = schema
        pending.update(set(references(schema)) - items.keys())
    items.update(routes(repo, rev))
    if missing := ROUTES - items.keys():
        raise SystemExit(f"{rev}: missing routes: {sorted(missing)}")
    ws = git(repo, "show", f"{rev}:tui_gateway/ws.py")
    if not re.search(r'== ["\']gateway\.ping["\']', ws):
        raise SystemExit(f"{rev}: missing gateway.ping handler")
    print(f"{rev}: {len(items)} contracts including {len(ROUTES)} routes, plus gateway.ping")
    return items


def differences(path, old, new):
    if old == new:
        return
    match old, new:
        case dict(), dict():
            yield from mapping_changes(path, old, new)
        case list(), list() if path.endswith(".enum") and set(old) <= set(new):
            print(f"Review added enum values: {path}: {sorted(set(new) - set(old))}")
        case list(), list() if len(old) == len(new):
            for i, value in enumerate(old):
                yield from differences(f"{path}[{i}]", value, new[i])
        case _:
            yield f"{path}: {old!r} -> {new!r}"


def mapping_changes(path, old, new):
    properties = path.endswith(".properties")
    ignored = set() if properties else {"description", "title"}
    for key in sorted(old.keys() - new.keys() - ignored):
        yield f"{path}.{key} removed"
    for key in sorted(new.keys() - old.keys() - ignored):
        if properties:
            print(f"Review added field: {path}.{key}")
        else:
            yield f"{path}.{key} added: {new[key]!r}"
    for key in sorted((old.keys() & new.keys()) - ignored):
        yield from differences(f"{path}.{key}", old[key], new[key])


def check(repo, revision):
    pin = LOCK["rev"]
    main = git(repo, "rev-parse", "--verify", f"{revision}^{{commit}}")
    print(f"Comparing {UPSTREAM} pin {pin} with main {main}", flush=True)
    if output := os.getenv("GITHUB_OUTPUT"):
        with Path(output).open("a") as stream:
            print(f"main=github:{UPSTREAM}/{main}", file=stream)
    methods = set(re.findall(r'=> "([a-z._]+)"', (PROTO / "call.rs").read_text()))
    methods.remove("gateway.ping")
    events = set(re.findall(r'"([a-z._]+)" =>', (PROTO / "event.rs").read_text()))
    if not events:
        raise SystemExit("No event decoder arms found in event.rs")
    print(f"Events outside the release catalog: {sorted(events & UNCATALOGUED)}")
    old = contracts(repo, pin, methods, events)
    new = contracts(repo, main, methods, events)
    errors = []
    for key in sorted(old):
        if key in new:
            errors.extend(differences(key, old[key], new[key]))
        else:
            errors.append(f"{key} removed")
    if errors:
        raise SystemExit("\n".join(errors))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, help="Local Hermes Agent Git repository")
    parser.add_argument("--revision", default="origin/main")
    args = parser.parse_args()
    if args.repo:
        check(args.repo, args.revision)
        return
    with tempfile.TemporaryDirectory() as repo:
        git(repo, "init", "--bare", "-q")
        git(
            repo,
            "fetch",
            "--depth=1",
            f"https://github.com/{UPSTREAM}.git",
            LOCK["rev"],
            "refs/heads/main:refs/remotes/origin/main",
        )
        check(repo, args.revision)


if __name__ == "__main__":
    main()
