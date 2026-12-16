#!/usr/bin/env python3
"""Tests of scripts/check-atip-l2-gate.py: release gate requiring main ATIP L2 pass."""

from __future__ import annotations

import datetime
import importlib.util
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("check_atip_l2_gate", ROOT / "check-atip-l2-gate.py")
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)

REPO = "monotide-haus/canon"
TREE = "a" * 40
NOW = datetime.datetime(2026, 12, 16, 12, 0, 0, tzinfo=datetime.timezone.utc)
FUTURE = "2026-12-30T12:00:00Z"
PAST = "2026-12-01T12:00:00Z"


def make_artifact(run_id: int = 100, *, expired: bool = False, expires_at: str = FUTURE) -> dict:
    return {
        "name": f"{GATE.MARKER_PREFIX}{TREE}",
        "expired": expired,
        "expires_at": expires_at,
        "created_at": "2026-12-16T11:00:00Z",
        "workflow_run": {"id": run_id},
    }


def make_run(
    *,
    repo: str = REPO,
    path: str = ".github/workflows/test.yml",
    event: str = "push",
    branch: str = "main",
) -> dict:
    return {
        "head_repository": {"full_name": repo},
        "path": path,
        "event": event,
        "head_branch": branch,
    }


def make_jobs(conclusion: str = "success", name: str = GATE.ATIP_JOB_NAME) -> dict:
    return {"jobs": [{"name": name, "status": "completed", "conclusion": conclusion}]}


class AtipL2GateTests(unittest.TestCase):
    def test_accepts_green_main_push_l2(self) -> None:
        verdict, run_id = GATE.decide(
            REPO,
            TREE,
            {"artifacts": [make_artifact(42)]},
            lambda _: make_run(),
            lambda _: make_jobs("success"),
            NOW,
        )
        self.assertEqual((verdict, run_id), ("pass", 42))

    def test_accepts_green_workflow_dispatch_l2(self) -> None:
        verdict, run_id = GATE.decide(
            REPO,
            TREE,
            {"artifacts": [make_artifact(77)]},
            lambda _: make_run(event="workflow_dispatch", branch="release/0.57.0"),
            lambda _: make_jobs("success"),
            NOW,
        )
        self.assertEqual((verdict, run_id), ("pass", 77))

    def test_rejects_missing_marker(self) -> None:
        self.assertEqual(
            GATE.decide(REPO, TREE, {"artifacts": []}, lambda _: make_run(), lambda _: make_jobs(), NOW),
            ("no_record", None),
        )

    def test_rejects_expired_marker(self) -> None:
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact(expired=True, expires_at=PAST)]},
                lambda _: make_run(),
                lambda _: make_jobs(),
                NOW,
            ),
            ("expired", None),
        )

    def test_rejects_pull_request_marker(self) -> None:
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(event="pull_request"),
                lambda _: make_jobs(),
                NOW,
            ),
            ("wrong_event", None),
        )

    def test_rejects_non_main_push(self) -> None:
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(event="push", branch="feat/other"),
                lambda _: make_jobs(),
                NOW,
            ),
            ("wrong_branch", None),
        )

    def test_rejects_foreign_repo_and_wrong_workflow(self) -> None:
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(repo="fork/canon"),
                lambda _: make_jobs(),
                NOW,
            ),
            ("foreign_repo", None),
        )
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(path=".github/workflows/other.yml"),
                lambda _: make_jobs(),
                NOW,
            ),
            ("wrong_workflow", None),
        )

    def test_rejects_failed_or_missing_atip_job(self) -> None:
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(),
                lambda _: make_jobs("failure"),
                NOW,
            ),
            ("atip_not_green", None),
        )
        self.assertEqual(
            GATE.decide(
                REPO,
                TREE,
                {"artifacts": [make_artifact()]},
                lambda _: make_run(),
                lambda _: make_jobs("success", name="other"),
                NOW,
            ),
            ("atip_job_missing", None),
        )

    def test_fails_closed_on_api_error(self) -> None:
        def boom(_: int) -> object:
            raise RuntimeError("boom")

        self.assertEqual(
            GATE.decide(REPO, TREE, {"artifacts": [make_artifact()]}, boom, lambda _: make_jobs(), NOW),
            ("unreadable", None),
        )


if __name__ == "__main__":
    unittest.main()
