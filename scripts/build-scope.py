#!/usr/bin/env python3
"""Decide whether build-native.yml builds: the `scope` job's one script.

Native release builds (four platforms, man pages, attested manifest) belong to
release runs (`release/...` pull requests and manual `workflow_dispatch` runs),
not ordinary pull requests. Ordinary pull requests skip the native build so PR
wall time stays under two minutes; `pr-guard.yml` still checks the man-page
generator on every pull request and `test.yml` runs affected Rust/JS/ATIP checks.

An empty or unreadable head ref on a pull request fails closed to `release`.
The answers are the job outputs, written to $GITHUB_OUTPUT:

    skip     `true` only for an ordinary (non-`release/`) pull request
    mode     `release` (non-PR, `release/` head, or unknown head ref) or `skip`
    exclude  the matrix `exclude` list as JSON (`[]` for release and skip)

    build-scope.py --event <name> --head-ref <branch> [--repo <dir>]
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys

# Paths the native binary build reads (kept as documentation and for callers).
BUILD_PATHS = (
    "crates/",
    "packages/dashboard/",
    ".cargo/",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".github/workflows/",
    ".github/actions/",
    "canon/skills/",
    "bun.lock",
    "package.json",
    "scripts/",
)
RELEASE_PREFIX = "release/"
QUICK_FIELD = "quick"
QUICK_EXCLUDE = [{"settings": {QUICK_FIELD: "false"}}]


def touches_build(path: str) -> bool:
    return any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in BUILD_PATHS)


def changed_files(repo: pathlib.Path) -> list[str] | None:
    """The paths the checked-out merge commit changes against its base, or None when git cannot say."""
    try:
        parents = subprocess.run(["git", "rev-list", "--parents", "-n", "1", "HEAD"], cwd=repo, capture_output=True, text=True, check=True).stdout.split()
        if len(parents) < 3:
            return None
        diff = subprocess.run(
            ["git", "diff", "--no-renames", "--name-only", "-z", f"{parents[1]}", "HEAD"],
            cwd=repo,
            capture_output=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return None
    return [name.decode("utf-8", "surrogateescape") for name in diff.split(b"\0") if name]


def mode_of(event: str, head_ref: str, files: list[str] | None = None) -> str:
    """`release` or `skip`."""
    if event != "pull_request" or not head_ref or head_ref.startswith(RELEASE_PREFIX):
        return "release"
    return "skip"


def exclude_for(mode: str) -> list[dict]:
    """The rows left out of the matrix: none for release or any unknown mode."""
    return QUICK_EXCLUDE if mode == "quick" else []


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Decide whether build-native.yml builds (the `scope` job).")
    parser.add_argument("--event", required=True, help="the GitHub event name")
    parser.add_argument("--head-ref", default="", help="the pull request's head branch")
    parser.add_argument("--repo", default=".", help="the checked-out repository")
    args = parser.parse_args(argv)
    mode = mode_of(args.event, args.head_ref)
    print(f"scope: {mode} (event {args.event or '-'}, head {args.head_ref or '-'})")
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as handle:
            handle.write(f"skip={'true' if mode == 'skip' else 'false'}\n")
            handle.write(f"mode={mode}\n")
            handle.write(f"exclude={json.dumps(exclude_for(mode), separators=(',', ':'))}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
