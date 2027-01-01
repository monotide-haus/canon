#!/usr/bin/env python3
"""Unit tests for scripts/pr-guard-sync.py (no network calls)."""

from __future__ import annotations

import importlib.util
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("pr_guard_sync", ROOT / "pr-guard-sync.py")
assert SPEC and SPEC.loader
SYNC = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SYNC)


def wf_run(
    name: str = "PR Guard",
    *,
    id: int = 10,
    status: str = "completed",
    conclusion: str | None = "failure",
    event: str = "pull_request",
) -> dict:
    return {
        "id": id,
        "name": name,
        "status": status,
        "conclusion": conclusion,
        "event": event,
    }


def job(name: str, conclusion: str = "success") -> dict:
    return {"name": name, "conclusion": conclusion}


class SelectStalePrGuardRunTests(unittest.TestCase):
    def test_selects_stale_required_checks_failure_when_all_other_jobs_passed(self) -> None:
        runs = [wf_run("Test", id=11, conclusion="success"), wf_run("PR Guard", id=10, conclusion="failure")]
        jobs = {
            10: [
                job("Release workflow safety check", "success"),
                job("The server chart renders", "success"),
                job("Man-page generator builds (cargo check)", "success"),
                job("agent packs (writing, rust, docs, cli-design)", "success"),
                job("Required checks", "failure"),
            ]
        }
        target, reason = SYNC.select_stale_pr_guard_run(runs, jobs)
        self.assertEqual(target, 10)
        self.assertIn("10", reason)

    def test_ignores_when_another_pr_guard_job_failed(self) -> None:
        runs = [wf_run("PR Guard", id=10, conclusion="failure")]
        jobs = {
            10: [
                job("Release workflow safety check", "success"),
                job("agent packs (writing, rust, docs, cli-design)", "failure"),
                job("Required checks", "failure"),
            ]
        }
        target, reason = SYNC.select_stale_pr_guard_run(runs, jobs)
        self.assertIsNone(target)
        self.assertIn("agent packs", reason)

    def test_ignores_in_progress_or_green_pr_guard_run(self) -> None:
        for state in (
            wf_run("PR Guard", id=10, status="in_progress", conclusion=None),
            wf_run("PR Guard", id=10, status="completed", conclusion="success"),
            wf_run("PR Guard", id=10, status="completed", conclusion="cancelled"),
        ):
            target, _ = SYNC.select_stale_pr_guard_run([state], {})
            self.assertIsNone(target)

    def test_uses_newest_pr_guard_run_only(self) -> None:
        runs = [
            wf_run("PR Guard", id=10, conclusion="failure"),
            wf_run("PR Guard", id=20, conclusion="success"),
        ]
        jobs = {
            10: [job("Release workflow safety check", "success"), job("Required checks", "failure")],
        }
        target, _ = SYNC.select_stale_pr_guard_run(runs, jobs)
        self.assertIsNone(target)

    def test_ignores_when_no_pr_guard_run_or_empty_jobs(self) -> None:
        self.assertIsNone(SYNC.select_stale_pr_guard_run([wf_run("Test", id=1, conclusion="success")], {})[0])
        self.assertIsNone(SYNC.select_stale_pr_guard_run([wf_run("PR Guard", id=10, conclusion="failure")], {10: []})[0])

    def test_ignores_when_required_checks_was_cancelled_not_failed(self) -> None:
        runs = [wf_run("PR Guard", id=10, conclusion="failure")]
        jobs = {
            10: [
                job("Release workflow safety check", "success"),
                job("Required checks", "cancelled"),
            ]
        }
        self.assertIsNone(SYNC.select_stale_pr_guard_run(runs, jobs)[0])


if __name__ == "__main__":
    unittest.main()
