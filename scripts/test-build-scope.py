#!/usr/bin/env python3
"""Tests of scripts/build-scope.py: release branches and manual runs build; ordinary PRs skip."""

from __future__ import annotations

import importlib.util
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("build_scope", ROOT / "build-scope.py")
assert SPEC and SPEC.loader
SCOPE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SCOPE)


def git(repo: pathlib.Path, *args: str) -> None:
    subprocess.run(
        ["git", "-c", "user.name=test", "-c", "user.email=test@example.com", *args],
        cwd=repo,
        check=True,
        capture_output=True,
    )


def write(repo: pathlib.Path, files: dict[str, str]) -> None:
    for name, text in files.items():
        path = repo / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def pull_request(repo: pathlib.Path, change) -> None:
    git(repo, "init", "-q", "-b", "main")
    write(repo, {"README.md": "base", "scripts/x": "base"})
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    git(repo, "checkout", "-q", "-b", "topic")
    change(repo)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "topic", "--allow-empty")
    git(repo, "checkout", "-q", "main")
    write(repo, {"elsewhere.txt": "base moved"})
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base moves")
    git(repo, "merge", "-q", "--no-ff", "-m", "merge", "topic")


class DecisionTests(unittest.TestCase):
    def mode(self, event: str, head: str, files: list[str] | None = None) -> str:
        return SCOPE.mode_of(event, head, files)

    def test_a_manual_run_is_a_release(self) -> None:
        self.assertEqual(self.mode("workflow_dispatch", "", []), "release")
        self.assertEqual(self.mode("workflow_dispatch", "", None), "release")

    def test_a_release_branch_is_a_release_whatever_changed(self) -> None:
        self.assertEqual(self.mode("pull_request", "release/0.57.0", ["docs/a.md"]), "release")
        self.assertEqual(self.mode("pull_request", "release/0.57.0", []), "release")
        self.assertEqual(self.mode("pull_request", "release/0.57.0", ["crates/a/lib.rs"]), "release")

    def test_an_ordinary_pull_request_skips_native_builds(self) -> None:
        self.assertEqual(self.mode("pull_request", "feat/x", ["crates/a/lib.rs"]), "skip")
        self.assertEqual(self.mode("pull_request", "feat/x", ["Cargo.lock"]), "skip")
        self.assertEqual(self.mode("pull_request", "docs/x", ["README.md"]), "skip")
        self.assertEqual(self.mode("pull_request", "feat/release/0.57.0", ["crates/a/lib.rs"]), "skip")
        self.assertEqual(self.mode("pull_request", "release", ["crates/a/lib.rs"]), "skip")

    def test_an_empty_head_ref_on_pull_request_fails_closed_to_release(self) -> None:
        self.assertEqual(self.mode("pull_request", "", ["docs/a.md"]), "release")

    def test_release_and_unknown_modes_exclude_no_rows(self) -> None:
        for mode in ("release", "native", "skip", "", "no-such-mode"):
            self.assertEqual(SCOPE.exclude_for(mode), [], mode)


class EndToEndTests(unittest.TestCase):
    def outputs(self, repo: pathlib.Path, event: str, head_ref: str) -> dict[str, str]:
        with tempfile.TemporaryDirectory() as directory:
            output = pathlib.Path(directory) / "output"
            env = {**os.environ, "GITHUB_OUTPUT": str(output)}
            subprocess.run(
                [sys.executable, str(ROOT / "build-scope.py"), "--event", event, "--head-ref", head_ref, "--repo", str(repo)],
                env=env,
                check=True,
                capture_output=True,
            )
            return dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())

    def test_ordinary_pr_skips(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo = pathlib.Path(directory) / "repo"
            repo.mkdir()
            pull_request(repo, lambda r: write(r, {"crates/a/lib.rs": "y"}))
            got = self.outputs(repo, "pull_request", "feat/x")
        self.assertEqual((got["skip"], got["mode"], json.loads(got["exclude"])), ("true", "skip", []))

    def test_release_branch_builds_all_rows(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo = pathlib.Path(directory) / "repo"
            repo.mkdir()
            pull_request(repo, lambda r: write(r, {"README.md": "y"}))
            got = self.outputs(repo, "pull_request", "release/0.57.0")
        self.assertEqual((got["skip"], got["mode"], json.loads(got["exclude"])), ("false", "release", []))

    def test_manual_run_builds_all_rows(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo = pathlib.Path(directory) / "repo"
            repo.mkdir()
            got = self.outputs(repo, "workflow_dispatch", "")
        self.assertEqual((got["skip"], got["mode"], json.loads(got["exclude"])), ("false", "release", []))

    def test_empty_head_ref_fails_closed_to_release(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            got = self.outputs(pathlib.Path(directory), "pull_request", "")
        self.assertEqual((got["skip"], got["mode"]), ("false", "release"))


if __name__ == "__main__":
    unittest.main()
