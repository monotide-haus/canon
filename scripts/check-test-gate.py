#!/usr/bin/env python3
"""The full suite runs once per code, and nothing is published without it.

test.yml records two results as artifacts, each uploaded only by a job that ends green:

    suite-pass-<suite key>   job SUITE_JOB: every job of the full suite passed (its `needs`); the gate on the records is not one of them,
                             so records that come after the code do not cost a second suite
    corpus-pass-<tree>       job CORPUS_JOB: canon's gate and the tests that read the records or CHANGELOG.md, on this tree

    check-test-gate.py plan    --repo O/N --event E [--own-run N]   test.yml `plan`: what this run has to run
    check-test-gate.py publish --repo O/N                           publish.yml `fetch-build`: may this commit go out

A trial (`X.Y.Z-trial.N` in Cargo.toml, and nothing else) is the server image and chart alone, to try a server while the records
still wait for an answer: `publish` then needs the suite and not `corpus`, and says so. No input asks for it, so no other version
can go out without the records.

`plan` looks for the two results of the commit at hand (scripts/ci_reuse.py says which runs count) and writes the job
outputs `suite` and `corpus`, each `run` or `reuse`, and `key` and `tree`. A run of the same key that is still going is
followed, not repeated: its result is the one publish.yml will ask for. A push to main always runs `corpus`: canon's gate
reads the history too, which a squash merge changes under the same tree. A manual run runs everything. Whatever it cannot
read, it runs: a wrong `plan` costs time. A release pull request whose branch is behind its base is refused.

`publish` needs both results, takes `corpus` from any trusted run of this tree without waiting for main's, and waits for a suite of this code that is still going, so a tag may follow the merge at
once. Anything missing, expired, not green, from elsewhere or unreadable stops the release.
Exit 0 is a pass, 1 a refusal, 2 no answer. Standard library only.
"""

from __future__ import annotations

import argparse
import datetime
import json
import pathlib
import re
import sys
import time
import tomllib
from typing import Callable

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import ci_reuse  # noqa: E402

WORKFLOW = ".github/workflows/test.yml"
SUITE_JOB = "Full suite passed"
CORPUS_JOB = "gate, records and changelog (this tree)"
SUITE_ARTIFACT = "suite-pass-"
CORPUS_ARTIFACT = "corpus-pass-"
CLAIM_ARTIFACT = "suite-claim-"
# Longer than the full suite takes; the limit of the `fetch-build` job is longer still.
WAIT_SECONDS = 25 * 60
TRIAL = re.compile(r"\d+\.\d+\.\d+-trial\.\d+")


def is_trial(cargo_toml: str) -> bool:
    """Whether the version of `[workspace.package]` is a trial's."""
    version = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    return TRIAL.fullmatch(version) is not None


def job_green(api: ci_reuse.Api, repo: str, name: str) -> ci_reuse.Judge:
    """Accepts a run whose job `name` succeeded. The run itself may still be going, or have failed elsewhere."""

    def judge(run: dict) -> dict | None:
        jobs = ci_reuse.listed(api(f"repos/{repo}/actions/runs/{run.get('id')}/jobs?per_page=100"), "jobs")
        if any(job.get("name") == name and job.get("status") == "completed" and job.get("conclusion") == "success" for job in jobs):
            return None
        return ci_reuse.reject("job_not_green", f"job `{name}` of run {run.get('id')} did not succeed")

    return judge


def find_suite(api: ci_reuse.Api, repo: str, wanted: str, key_of: ci_reuse.KeyOf, now: datetime.datetime) -> dict:
    return ci_reuse.find_run(api, repo, WORKFLOW, SUITE_ARTIFACT + wanted, wanted, key_of, job_green(api, repo, SUITE_JOB), now)


def find_running(api: ci_reuse.Api, repo: str, wanted: str, key_of: ci_reuse.KeyOf, own_run: str) -> dict:
    """The run that is testing this code now, by the claim its `plan` job uploaded."""
    return ci_reuse.find_run(api, repo, WORKFLOW, CLAIM_ARTIFACT + wanted, wanted, key_of, ci_reuse.still_running(own_run), ci_reuse.utc_now())


def find_corpus(api: ci_reuse.Api, repo: str, tree: str, tree_of: ci_reuse.KeyOf, now: datetime.datetime) -> dict:
    return ci_reuse.find_run(api, repo, WORKFLOW, CORPUS_ARTIFACT + tree, tree, tree_of, job_green(api, repo, CORPUS_JOB), now)


def plan(api: ci_reuse.Api, repo: str, event: str, own_run: str, wanted: str, tree: str, key_of: ci_reuse.KeyOf, tree_of: ci_reuse.KeyOf) -> dict:
    """`suite` and `corpus`, each `run` or `reuse`, and `why`."""
    if event == "workflow_dispatch":
        return {"suite": "run", "corpus": "run", "why": "a manual run runs everything"}
    try:
        suite = find_suite(api, repo, wanted, key_of, ci_reuse.utc_now())
        why = f"the full suite passed for this code in run {suite.get('run_id')} (commit {suite.get('commit')})"
        if suite["verdict"] != "pass":
            going = find_running(api, repo, wanted, key_of, own_run)
            if going["verdict"] != "pass":
                return {"suite": "run", "corpus": "run", "why": f"no accepted result of this code ({suite['verdict']}: {suite['reason']})"}
            why = f"run {going['run_id']} (commit {going['commit']}) is testing this code; publish waits for its result"
        if event == "push":
            return {"suite": "reuse", "corpus": "run", "why": f"{why}; the gate reads the history, and main has its own"}
        corpus = find_corpus(api, repo, tree, tree_of, ci_reuse.utc_now())
    except ci_reuse.Unreadable as error:
        return {"suite": "run", "corpus": "run", "why": f"the earlier results cannot be read: {error}"}
    if corpus["verdict"] == "pass":
        return {"suite": "reuse", "corpus": "reuse", "why": f"{why}; gate and records passed for this tree in run {corpus['run_id']}"}
    return {"suite": "reuse", "corpus": "run", "why": why}


def publish(api: ci_reuse.Api, repo: str, wanted: str, tree: str, key_of: ci_reuse.KeyOf, tree_of: ci_reuse.KeyOf, sleep: Callable[[float], None] = time.sleep, trial: bool = False) -> dict:
    """Both results, or the first that is missing. A `trial` needs the suite alone."""
    suite = ci_reuse.settle(lambda: find_suite(api, repo, wanted, key_of, ci_reuse.utc_now()), lambda: find_running(api, repo, wanted, key_of, ""), WAIT_SECONDS, sleep=sleep)
    if suite["verdict"] != "pass":
        return {**suite, "missing": "suite"}
    if trial:
        return {"verdict": "pass", "suite_run": suite["run_id"], "corpus_run": None}
    corpus = find_corpus(api, repo, tree, tree_of, ci_reuse.utc_now())
    if corpus["verdict"] != "pass":
        return {**corpus, "missing": "corpus"}
    return {"verdict": "pass", "suite_run": suite["run_id"], "corpus_run": corpus["run_id"]}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the full suite once per code; publish nothing without it.")
    commands = parser.add_subparsers(dest="command", required=True)
    planned = commands.add_parser("plan", help="what this run of test.yml has to run")
    planned.add_argument("--event", required=True, help="the GitHub event name")
    planned.add_argument("--own-run", default="", help="this run's id")
    gate = commands.add_parser("publish", help="fail unless this commit passed everything")
    for command in (planned, gate):
        command.add_argument("--repo", required=True, help="owner/name")
    args = parser.parse_args(argv)
    try:
        if args.command == "plan" and args.event == "pull_request":
            stale = ci_reuse.stale_release_branch()
            if stale:
                print(f"::error::{stale}", file=sys.stderr)
                return 1
        wanted, tree = ci_reuse.key("suite"), ci_reuse.key("tree")
        key_of, tree_of = ci_reuse.key_of_run_commit("suite"), ci_reuse.key_of_run_commit("tree")
        if args.command == "plan":
            answer = {**plan(ci_reuse.gh_api, args.repo, args.event, args.own_run, wanted, tree, key_of, tree_of), "key": wanted, "tree": tree}
            print(json.dumps(answer, sort_keys=True))
            ci_reuse.append_env_file("GITHUB_OUTPUT", "".join(f"{name}={answer[name]}\n" for name in ("suite", "corpus", "key", "tree")))
            ci_reuse.append_env_file("GITHUB_STEP_SUMMARY", f"Full suite: **{answer['suite']}**, gate and records: **{answer['corpus']}**. {answer['why']}.\n")
            return 0
        trial = is_trial(pathlib.Path("Cargo.toml").read_text(encoding="utf-8"))
        answer = publish(ci_reuse.gh_api, args.repo, wanted, tree, key_of, tree_of, trial=trial)
    except ci_reuse.Unreadable as error:
        print(json.dumps({"verdict": "unreadable", "reason": str(error)}))
        print("::error::Release stopped: the test results cannot be read. Rerun this job when the API answers.", file=sys.stderr)
        return 2
    print(json.dumps({**answer, "key": wanted, "tree": tree}, sort_keys=True))
    if answer["verdict"] == "pass" and trial:
        note = f"Trial: the full suite passed for this code in test.yml run {answer['suite_run']}. The gate and the records were NOT asked."
        print(f"::warning::{note}")
        ci_reuse.append_env_file("GITHUB_STEP_SUMMARY", note + "\n")
        return 0
    if answer["verdict"] == "pass":
        ci_reuse.append_env_file("GITHUB_STEP_SUMMARY", f"The full suite passed for this code in test.yml run {answer['suite_run']}, gate and records for this tree in run {answer['corpus_run']}.\n")
        return 0
    print(
        f"::error::Release stopped: no accepted {answer['missing']} result ({answer['verdict']}: {answer['reason']}). Wait for this commit's Test run, "
        "or `gh workflow run test.yml --ref <branch or tag>`, then `gh run rerun <this run> --failed`.",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
