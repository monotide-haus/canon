#!/usr/bin/env python3
"""Tests of scripts/build-scope.py: new code of a release branch, manual runs and a main without caches build; the rest skips."""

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


def pull_request(repo: pathlib.Path, change, base_moves: bool = False) -> None:
    git(repo, "init", "-q", "-b", "main")
    write(repo, {"README.md": "base", "scripts/x": "base"})
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    git(repo, "checkout", "-q", "-b", "topic")
    change(repo)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "topic", "--allow-empty")
    git(repo, "checkout", "-q", "main")
    if base_moves:
        write(repo, {"elsewhere.txt": "base moved"})
        git(repo, "add", "-A")
        git(repo, "commit", "-q", "-m", "base moves")
    git(repo, "merge", "-q", "--no-ff", "-m", "merge", "topic")


class DecisionTests(unittest.TestCase):
    def mode(self, event: str, head: str) -> str:
        return SCOPE.mode_of(event, head)

    def test_a_manual_run_is_a_release(self) -> None:
        self.assertEqual(self.mode("workflow_dispatch", ""), "release")

    def test_a_release_branch_is_a_release(self) -> None:
        self.assertEqual(self.mode("pull_request", "release/0.57.0"), "release")

    def test_an_ordinary_pull_request_skips_native_builds(self) -> None:
        for head in ("feat/x", "docs/x", "feat/release/0.57.0", "release"):
            self.assertEqual(self.mode("pull_request", head), "skip", head)

    def test_an_empty_head_ref_on_pull_request_fails_closed_to_release(self) -> None:
        self.assertEqual(self.mode("pull_request", ""), "release")

    def test_release_and_unknown_modes_exclude_no_rows(self) -> None:
        for mode in ("release", "native", "skip", "", "no-such-mode"):
            self.assertEqual(SCOPE.exclude_for(mode), [], mode)


KEY = "1" * 64


class Api:
    """GitHub's answers: the build that uploaded a manifest or a claim of KEY, and main's caches."""

    def __init__(self, manifest: int | None = None, claim: int | None = None, caches: list[str] | None = None, **run: object) -> None:
        self.uploads = {f"build-manifest-{KEY}": manifest, f"build-claim-{KEY}": claim}
        self.caches, self.run = caches or [], run

    def __call__(self, path: str) -> object:
        if "/actions/caches?" in path:
            name = path.split("key=")[1].split("&")[0]
            return {"actions_caches": [{"key": key} for key in self.caches if key.startswith(name)]}
        if "/actions/artifacts?" in path:
            name = path.split("name=")[1].split("&")[0]
            run_id = self.uploads.get(name)
            return {"artifacts": [{"name": name, "expired": False, "expires_at": "2999-01-01T00:00:00Z", "workflow_run": {"id": run_id}}] if run_id else []}
        return {"id": int(path.rsplit("/", 1)[1]), "path": ".github/workflows/build-native.yml", "event": "pull_request", "head_branch": "release/1", "head_sha": "a" * 40, "head_repository": {"full_name": "o/canon"}, "status": "completed", "conclusion": "success", **self.run}


class EarlierBuildTests(unittest.TestCase):
    def mode(self, api, event: str = "pull_request", key_of=lambda sha: KEY) -> str:
        return SCOPE.decide(event, "release/1" if event == "pull_request" else "", "o/canon", "99", ROOT.parent, KEY, api, key_of)[0]

    def test_code_a_green_run_built_is_not_built_again(self) -> None:
        self.assertEqual(self.mode(Api(manifest=5)), "skip")

    def test_new_code_a_red_run_and_a_run_of_other_code_are_built(self) -> None:
        self.assertEqual(self.mode(Api()), "release")
        self.assertEqual(self.mode(Api(manifest=5, conclusion="failure")), "release")
        self.assertEqual(self.mode(Api(manifest=5), key_of=lambda sha: "2" * 64), "release")

    def test_a_manual_run_builds_what_was_built_before(self) -> None:
        self.assertEqual(self.mode(Api(manifest=5), "workflow_dispatch"), "release")

    def test_a_run_that_is_building_the_same_code_is_followed_and_one_that_ended_is_not(self) -> None:
        self.assertEqual(self.mode(Api(claim=5, status="in_progress", conclusion=None)), "skip")
        self.assertEqual(self.mode(Api(claim=5, conclusion="failure")), "release")
        self.assertEqual(self.mode(Api(claim=99, status="in_progress", conclusion=None)), "release")

    def test_an_api_that_cannot_be_read_builds(self) -> None:
        def down(path: str) -> object:
            raise SCOPE.ci_reuse.Unreadable("down")

        for event in ("pull_request", "push"):
            self.assertEqual(self.mode(down, event), "release")

    def test_a_push_to_main_builds_only_when_a_cache_is_missing(self) -> None:
        names = SCOPE.cache_names(ROOT.parent)
        self.assertEqual(len(names), 5)
        self.assertEqual(self.mode(Api(caches=names), "push"), "skip")
        for left_out in names:
            self.assertEqual(self.mode(Api(caches=[name for name in names if name != left_out]), "push"), "release", left_out)
        self.assertEqual(self.mode(Api(caches=[name + "0" for name in names]), "push"), "release")

    def test_the_cache_names_are_the_ones_the_workflow_restores(self) -> None:
        text = (ROOT.parent / ".github/workflows/build-native.yml").read_text(encoding="utf-8")
        for spelled in ("canon-cli-man-cargo-${{ steps.deps.outputs.key }}", "canon-cli-${{ matrix.settings.target }}-cargo-${{ steps.deps.outputs.key }}"):
            self.assertIn(f"          key: {spelled}\n", text)
        deps = SCOPE.ci_reuse.deps_key(ROOT.parent)
        self.assertEqual(set(SCOPE.cache_names(ROOT.parent)), {f"canon-cli-{name}-cargo-{deps}" for name in ("man", *SCOPE.release_build.TARGETS)})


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
            pull_request(repo, lambda r: None)
            got = self.outputs(repo, "workflow_dispatch", "")
        self.assertEqual((got["skip"], got["mode"], json.loads(got["exclude"])), ("false", "release", []))

    def test_empty_head_ref_fails_closed_to_release(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo = pathlib.Path(directory)
            pull_request(repo, lambda r: write(r, {"README.md": "y"}))
            got = self.outputs(repo, "pull_request", "")
        self.assertEqual((got["skip"], got["mode"]), ("false", "release"))

    def test_a_release_branch_behind_its_base_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            repo = pathlib.Path(directory)
            pull_request(repo, lambda r: write(r, {"README.md": "y"}), base_moves=True)
            with self.assertRaises(subprocess.CalledProcessError) as refused:
                self.outputs(repo, "pull_request", "release/0.57.0")
        self.assertIn(b"behind its base", refused.exception.stderr)


if __name__ == "__main__":
    unittest.main()
