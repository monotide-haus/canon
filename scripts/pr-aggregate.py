#!/usr/bin/env python3
"""The one check a ruleset requires of a pull request (#171, brief F10): `Test` at the PR's head sha.

`test.yml` filters its `pull_request` trigger by `paths:`, so a docs-only PR gets no `Test` jobs, which makes it no fit
for a required check by itself. This script (job `required` of `pr-guard.yml`, which runs on every PR) reads the runs
for the head sha and says:

- pass: `Test` is complete and green, or it is absent because no changed file is in its `paths:`;
- fail: it failed or was cancelled, or never appeared, or did not finish in time;
- wait: otherwise.

`build-native.yml` runs for no pull request: a release branch's binaries are built by its pushes, and publish.yml
refuses a tag without them.

`verdict` takes the runs (workflow name, status, conclusion) and the changed files and makes no call. The `paths:` list is
read from `test.yml`, never written a second time.
    pr-aggregate.py --repo OWNER/REPO --pr N --sha SHA [--workflow .github/workflows/test.yml]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import subprocess
import sys
import time

WORKFLOW = "Test"
GREEN = {"success", "skipped", "neutral"}


def filter_paths(workflow_text: str) -> list[str]:
    """The `paths:` of the `pull_request` trigger of a workflow file."""
    lines = workflow_text.splitlines()
    start = next((i for i, line in enumerate(lines) if line == "  pull_request:"), None)
    if start is None:
        raise ValueError("the workflow has no pull_request trigger")
    paths: list[str] = []
    in_paths = False
    for line in lines[start + 1:]:
        if re.match(r"^  \S", line) or re.match(r"^\S", line):
            break
        if line == "    paths:":
            in_paths = True
            continue
        if in_paths:
            match = re.match(r'^      - "?([^"#]+?)"?\s*(?:#.*)?$', line)
            if not match:
                break
            paths.append(match.group(1))
    if not paths:
        raise ValueError("the pull_request trigger has no paths: filter")
    return paths


def _glob(pattern: str) -> re.Pattern[str]:
    """GitHub's path glob: `**` crosses directories, `*` and `?` stay inside one."""
    out = ""
    i = 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out += "(?:.*/)?"
            i += 3
        elif pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        elif pattern[i] == "?":
            out += "[^/]"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(out + r"\Z")


def touches_filter(changed: list[str], paths: list[str]) -> bool:
    patterns = [_glob(path) for path in paths]
    return any(pattern.match(name) for name in changed for pattern in patterns)


def verdict(runs: list[dict], changed: list[str], paths: list[str]) -> tuple[str, str]:
    """(`pass` | `fail` | `wait`, why). A run is {name, status, conclusion[, id]}; the newest id of `Test` counts."""
    tests = [run for run in runs if run["name"] == WORKFLOW]
    if not tests:
        return ("wait", f"missing:{WORKFLOW}") if touches_filter(changed, paths) else ("pass", "")
    run = max(tests, key=lambda run: run.get("id", 0))
    if run.get("status") != "completed":
        return "wait", f"running:{WORKFLOW}"
    if run.get("conclusion") not in GREEN:
        return "fail", f"{WORKFLOW}:{run.get('conclusion')}"
    return "pass", ""


def gh(*args: str) -> str:
    done = subprocess.run(["gh", *args], capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"gh {' '.join(args)} failed:\n{done.stdout}{done.stderr}")
    return done.stdout


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True)
    parser.add_argument("--pr", required=True)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--workflow", default=".github/workflows/test.yml")
    parser.add_argument("--appear-seconds", type=int, default=600, help="how long a needed run may stay absent")
    parser.add_argument("--finish-seconds", type=int, default=6900, help="how long the runs may take to finish")
    parser.add_argument("--poll-seconds", type=int, default=30)
    args = parser.parse_args(argv)
    paths = filter_paths(pathlib.Path(args.workflow).read_text(encoding="utf-8"))
    changed = gh("api", "--paginate", f"repos/{args.repo}/pulls/{args.pr}/files", "--jq", ".[].filename").split()
    started = time.monotonic()
    while True:
        listing = json.loads(gh("api", f"repos/{args.repo}/actions/runs?head_sha={args.sha}&event=pull_request&per_page=100"))
        runs = listing["workflow_runs"]
        state, detail = verdict(runs, changed, paths)
        print(f"{state} {detail}".strip(), flush=True)
        if state != "wait":
            return 0 if state == "pass" else 1
        elapsed = time.monotonic() - started
        if detail.startswith("missing:") and elapsed > args.appear_seconds:
            print(f"fail: {detail[8:]} did not appear in {args.appear_seconds}s", file=sys.stderr)
            return 1
        if elapsed > args.finish_seconds:
            print(f"fail: the runs did not finish in {args.finish_seconds}s ({detail})", file=sys.stderr)
            return 1
        time.sleep(args.poll_seconds)


if __name__ == "__main__":
    sys.exit(main())
