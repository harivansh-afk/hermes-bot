import argparse
import json
import os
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


def plan(paths):
    owners, tests, consumers = workspace()
    sources = defaultdict(list)
    targets = defaultdict(set)
    for path in paths:
        directory = Path(*path.parts[:3])
        if directory in owners:
            sources[owners[directory]].append(str(path))
        elif directory in tests:
            name, package_tests = tests[directory]
            target = package_tests.get(path)
            if target is None and len(path.parts) > 4:
                target = package_tests.get(directory / f"{path.parts[3]}.rs")
            targets[name].update(target or set().union(*package_tests.values()))
        else:
            return [["--workspace"]]
    return commands(sources, targets, consumers)


def commands(sources, targets, consumers):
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
    for name in sorted(targets.keys() - packages):
        flags = [arg for test in sorted(targets[name]) for arg in ("--test", test)]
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
