#!/usr/bin/env python3
"""Tests of scripts/check-test-gate.py: what a run of test.yml runs, and what stops a release."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("check_test_gate", ROOT / "check-test-gate.py")
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GATE)

REPO = "owner/canon"
KEY = "1" * 64
TREE = "b" * 40
SHA = "a" * 40
SUITE, CORPUS, CLAIM = GATE.SUITE_ARTIFACT + KEY, GATE.CORPUS_ARTIFACT + TREE, GATE.CLAIM_ARTIFACT + KEY


class FakeApi:
    """GitHub's answers: which run uploaded which artifact, and each run's jobs (name: conclusion)."""

    def __init__(self, uploads: dict[str, int], jobs: dict[int, dict[str, str | None]], **run_fields: object) -> None:
        self.uploads, self.jobs, self.run_fields = uploads, jobs, run_fields

    def __call__(self, path: str) -> object:
        if "/actions/artifacts?name=" in path:
            name = path.split("name=")[1].split("&")[0]
            if name not in self.uploads:
                return {"artifacts": []}
            return {"artifacts": [{"name": name, "expired": False, "expires_at": "2999-01-01T00:00:00Z", "created_at": "x", "workflow_run": {"id": self.uploads[name]}}]}
        if path.endswith("/jobs?per_page=100"):
            jobs = self.jobs[int(path.split("/runs/")[1].split("/")[0])]
            return {"jobs": [{"name": name, "status": "completed" if done else "in_progress", "conclusion": done} for name, done in jobs.items()]}
        return {"id": int(path.rsplit("/", 1)[1]), "path": GATE.WORKFLOW, "event": "pull_request", "head_branch": "release/1.0.0", "head_sha": SHA, "head_repository": {"full_name": REPO}, "status": "completed", **self.run_fields}


GREEN = {GATE.SUITE_JOB: "success", GATE.CORPUS_JOB: "success"}


def down(path: str) -> object:
    raise GATE.ci_reuse.Unreadable("down")


class PublishTests(unittest.TestCase):
    def publish(self, api, key: str = KEY, tree: str = TREE) -> dict:
        return GATE.publish(api, REPO, KEY, TREE, lambda sha: key, lambda sha: tree, sleep=self.fail)

    def test_a_green_suite_of_this_code_and_a_green_corpus_of_this_tree_pass(self) -> None:
        answer = self.publish(FakeApi({SUITE: 1, CORPUS: 2}, {1: GREEN, 2: {GATE.CORPUS_JOB: "success"}}))
        self.assertEqual((answer["verdict"], answer["suite_run"], answer["corpus_run"]), ("pass", 1, 2))

    def test_either_result_missing_stops_the_release(self) -> None:
        self.assertEqual(self.publish(FakeApi({CORPUS: 1}, {1: GREEN}))["missing"], "suite")
        self.assertEqual(self.publish(FakeApi({SUITE: 1}, {1: GREEN}))["missing"], "corpus")

    def test_a_trial_needs_the_suite_and_not_the_records(self) -> None:
        trial = lambda api: GATE.publish(api, REPO, KEY, TREE, lambda sha: KEY, lambda sha: TREE, sleep=self.fail, trial=True)
        self.assertEqual(trial(FakeApi({SUITE: 1}, {1: {**GREEN, GATE.CORPUS_JOB: "failure"}}))["verdict"], "pass")
        self.assertEqual(trial(FakeApi({CORPUS: 1}, {1: GREEN}))["missing"], "suite")
        self.assertEqual(trial(FakeApi({SUITE: 1}, {1: {**GREEN, GATE.SUITE_JOB: "failure"}}))["verdict"], "job_not_green")

    def test_only_a_trial_version_is_a_trial(self) -> None:
        for version, trial in (("0.63.0-trial.1", True), ("0.63.0", False), ("0.63.0-rc.1", False), ("0.63.0-rc.1-trial.1", False), ("0.63.0-trial", False), ("0.63.0-trial.1.2", False)):
            self.assertEqual(GATE.is_trial(f'[workspace.package]\nversion = "{version}"\n'), trial, version)

    def test_an_artifact_of_a_run_whose_job_did_not_succeed_stops_the_release(self) -> None:
        for conclusion in ("failure", "cancelled", "skipped", None):
            answer = self.publish(FakeApi({SUITE: 1, CORPUS: 1}, {1: {**GREEN, GATE.SUITE_JOB: conclusion}}))
            self.assertEqual((answer["verdict"], answer["missing"]), ("job_not_green", "suite"), conclusion)
            answer = self.publish(FakeApi({SUITE: 1, CORPUS: 1}, {1: {**GREEN, GATE.CORPUS_JOB: conclusion}}))
            self.assertEqual((answer["verdict"], answer["missing"]), ("job_not_green", "corpus"), conclusion)
        self.assertEqual(self.publish(FakeApi({SUITE: 1, CORPUS: 1}, {1: {}}))["verdict"], "job_not_green")

    def test_a_run_of_other_code_another_repository_or_workflow_stops_the_release(self) -> None:
        both = ({SUITE: 1, CORPUS: 1}, {1: GREEN})
        self.assertEqual(self.publish(FakeApi(*both), key="2" * 64)["verdict"], "head_mismatch")
        self.assertEqual(self.publish(FakeApi(*both), tree="c" * 40), {**self.publish(FakeApi(*both), tree="c" * 40), "verdict": "head_mismatch", "missing": "corpus"})
        self.assertEqual(self.publish(FakeApi(*both, head_repository={"full_name": "mallory/canon"}))["verdict"], "foreign_repo")
        self.assertEqual(self.publish(FakeApi(*both, path=".github/workflows/pr-guard.yml"))["verdict"], "wrong_workflow")
        self.assertEqual(self.publish(FakeApi(*both, head_branch="feat/x"))["verdict"], "wrong_event")

    def test_a_tag_that_is_there_before_the_suite_ends_waits_for_it(self) -> None:
        for conclusion, want in (("success", "pass"), ("failure", "job_not_green")):
            api = FakeApi({CLAIM: 5, CORPUS: 5}, {5: GREEN}, status="in_progress")
            polls = []

            def sleep(seconds: float) -> None:
                polls.append(seconds)
                if len(polls) == 3:
                    api.uploads[SUITE] = 5
                    api.jobs[5] = {**GREEN, GATE.SUITE_JOB: conclusion}
                    api.run_fields = {}

            with contextlib.redirect_stderr(io.StringIO()):
                answer = GATE.publish(api, REPO, KEY, TREE, lambda sha: KEY, lambda sha: TREE, sleep=sleep)
            self.assertEqual((answer["verdict"], len(polls)), (want, 3))

    def test_an_api_that_cannot_be_read_is_no_pass(self) -> None:
        with self.assertRaises(GATE.ci_reuse.Unreadable):
            self.publish(down)


class PlanTests(unittest.TestCase):
    def plan(self, api, event: str = "pull_request") -> tuple[str, str]:
        answer = GATE.plan(api, REPO, event, "99", KEY, TREE, lambda sha: KEY, lambda sha: TREE)
        return answer["suite"], answer["corpus"]

    def test_new_code_runs_everything(self) -> None:
        self.assertEqual(self.plan(FakeApi({}, {})), ("run", "run"))

    def test_new_records_on_tested_code_run_the_corpus_job_alone(self) -> None:
        self.assertEqual(self.plan(FakeApi({SUITE: 1}, {1: GREEN})), ("reuse", "run"))

    def test_a_tested_tree_runs_nothing_again_on_its_branch(self) -> None:
        self.assertEqual(self.plan(FakeApi({SUITE: 1, CORPUS: 2}, {1: GREEN, 2: GREEN})), ("reuse", "reuse"))

    def test_main_runs_the_gate_again_on_a_tested_tree_because_a_squash_has_another_history(self) -> None:
        self.assertEqual(self.plan(FakeApi({SUITE: 1, CORPUS: 2}, {1: GREEN, 2: GREEN}), "push"), ("reuse", "run"))
        self.assertEqual(self.plan(FakeApi({CLAIM: 5, CORPUS: 2}, {2: GREEN, 5: {}}, status="in_progress"), "push"), ("reuse", "run"))

    def test_new_code_runs_the_corpus_job_even_when_this_tree_passed_it(self) -> None:
        # The witness of the full suite needs the record of this run's corpus job.
        self.assertEqual(self.plan(FakeApi({CORPUS: 2}, {2: GREEN})), ("run", "run"))

    def test_a_manual_run_runs_everything(self) -> None:
        self.assertEqual(self.plan(FakeApi({SUITE: 1, CORPUS: 1}, {1: GREEN}), "workflow_dispatch"), ("run", "run"))

    def test_a_red_suite_is_run_again(self) -> None:
        self.assertEqual(self.plan(FakeApi({SUITE: 1}, {1: {GATE.SUITE_JOB: "failure"}})), ("run", "run"))

    def test_what_cannot_be_read_is_run(self) -> None:
        self.assertEqual(self.plan(down), ("run", "run"))

    def test_a_run_that_is_testing_the_same_code_is_followed_and_the_new_records_are_checked(self) -> None:
        self.assertEqual(self.plan(FakeApi({CLAIM: 5}, {5: {}}, status="in_progress")), ("reuse", "run"))

    def test_a_claim_of_a_run_that_ended_or_of_this_very_run_is_not_followed(self) -> None:
        self.assertEqual(self.plan(FakeApi({CLAIM: 5}, {5: {}})), ("run", "run"))
        self.assertEqual(self.plan(FakeApi({CLAIM: 99}, {99: {}}, status="in_progress")), ("run", "run"))


if __name__ == "__main__":
    unittest.main()
