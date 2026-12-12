import argparse
import json
import os
import re
import shlex
import subprocess
from collections import defaultdict
from pathlib import Path


def workspace():
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"]
    )
    data = json.loads(metadata)
    root = Path(data["workspace_root"])
    sources = {}
    tests = {}
    consumers = defaultdict(set)
    for package in data["packages"]:
        name = package["name"]
        directory = Path(package["manifest_path"]).parent.relative_to(root)
        sources[directory / "src"] = name
        sources[directory / "assets"] = name
        tests[directory / "tests"] = name, {
            Path(target["src_path"]).relative_to(root): {target["name"]}
            for target in package["targets"]
            if "test" in target["kind"]
        }
        for dep in package["dependencies"]:
            if "path" in dep:
                consumers[dep["name"]].add(name)
    return sources, tests, consumers


def affected(seeds, consumers):
    result = set(seeds)
    pending = list(seeds)
    while pending:
        new = consumers[pending.pop()] - result
        result.update(new)
        pending.extend(new)
    return result


def fixture_users(paths):
    recordings = {p for p in paths if re.fullmatch(r"fixtures/.+\.jsonl?", str(p))}
    if not recordings:
        return paths, set()
    users = set()
    libraries = set()
    found = set()
    for path in Path("crates").glob("*/*/**/*.rs"):
        refs = set(map(Path, re.findall(r'fixtures/[^"]+\.jsonl?(?=")', path.read_text())))
        if not refs & recordings:
            continue
        found.update(refs)
        if path.parts[2] == "src":
            libraries.add(path.parts[1])
        else:
            users.add(path)
    return sorted(set(paths) - found | users), libraries


def render_sections(paths):
    hunks = os.environ.get("render_hunks", "").splitlines()
    if paths != [Path("crates/hermes-ui/tests/render.rs")]:
        return []
    source = Path("crates/hermes-ui/tests/render.rs").read_text()
    names = set(re.findall(r'^    \("(\w+)", "\w+", \1\),$', source, re.M))
    sections = set()
    lines = source.splitlines()
    for hunk in hunks:
        match = re.match(r"@@ -[\d,]+ \+(\d+)(?:,(\d+))? @@ fn (\w+)\(", hunk)
        if not match or match[3] not in names:
            return []
        start = int(match[1]) - 1
        changed = lines[start:start + int(match[2] or 1)]
        if not changed or any(line and not line.startswith(" ") for line in changed):
            return []
        sections.add(match[3])
    return sorted(sections)


def test_targets(path, package_tests):
    target = package_tests.get(path)
    if target is None and len(path.parts) > 4:
        target = package_tests.get(Path(*path.parts[:3]) / f"{path.parts[3]}.rs")
    return target or set().union(*package_tests.values())


def plan(paths):
    sections = render_sections(paths)
    if sections:
        return [["-p", "hermes-ui", "--test", "render", "--", *sections]]
    owners, tests, consumers = workspace()
    sources = defaultdict(list)
    targets = defaultdict(set)
    paths, libraries = fixture_users(paths)
    for path in paths:
        directory = Path(*path.parts[:3])
        if directory in owners:
            sources[owners[directory]].append(str(path))
        elif directory in tests:
            name, package_tests = tests[directory]
            targets[name].update(test_targets(path, package_tests))
        else:
            return [["--workspace"]]
    return commands(sources, targets, consumers, libraries)


def commands(sources, targets, consumers, libraries):
    packages = affected(sources, consumers)
    jobs = []
    ui = "hermes-ui"
    if ui in sources and ui not in affected(sources.keys() - {ui}, consumers) and ui not in targets:
        packages.remove(ui)
        jobs = [
            ["-p", ui, "--lib"],
            ["-p", ui, "--test", "render", "--", *sources[ui]],
        ]
    if packages:
        jobs.insert(0, [arg for name in sorted(packages) for arg in ("-p", name)])
    for name in sorted((targets.keys() | libraries) - packages):
        flags = [arg for test in sorted(targets[name]) for arg in ("--test", test)]
        if name in libraries:
            flags.append("--lib")
        jobs.append(["-p", name, *flags])
    return jobs


def cargo_commands(job, ci):
    if not ci:
        yield ["cargo", "test", *job]
        return
    common = ["--locked", "--offline", "-j", os.environ["NIX_BUILD_CORES"]]
    targets = job[:job.index("--")] if "--" in job else job
    if "--test" not in targets and "--lib" not in targets:
        targets = [*targets, "--all-targets"]
    yield ["cargo", "clippy", *common, *targets, "--", "-D", "warnings"]
    if "--" not in job:
        job = [*job, "--", "--nocapture"]
    yield ["cargo", "test", "--release", *common, *job]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--plan", action="store_true")
    parser.add_argument("--ci", action="store_true")
    parser.add_argument("files", nargs="*")
    args = parser.parse_args()
    files = args.files or os.environ["changed"].splitlines()
    paths = [
        Path(f) for f in files
        if not f.startswith("docs/") and f not in {"AGENTS.md", "README.md"}
    ]
    if not paths:
        print("No tests selected")
        return
    for job in plan(paths):
        for cmd in cargo_commands(job, args.ci):
            print("+", shlex.join(cmd), flush=True)
            if not args.plan:
                subprocess.run(cmd, check=True)


if __name__ == "__main__":
    main()
