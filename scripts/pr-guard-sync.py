#!/usr/bin/env python3
"""Rerun a stale `PR Guard / Required checks` failure after `Test` succeeds on the same head SHA.

When `Test` fails transiently on a pull request, `PR Guard / Required checks` (`scripts/pr-aggregate.py`)
records a failure and finishes. If `Test` is later re-run and succeeds, GitHub does not automatically
re-run `PR Guard`, leaving the required status check stuck red on the pull request.

Triggered by `.github/workflows/pr-guard-sync.yml` (`workflow_run` on `Test` completing with `success`
for a `pull_request` event), this script finds the newest `PR Guard` run at the same `head_sha` and calls
`rerun-failed-jobs` ONLY when:
- that newest `PR Guard` run is `completed` with `conclusion == "failure"`,
- its `Required checks` job failed, and
- every other job in that `PR Guard` run succeeded (at least one).

A genuinely failing `safety`, `chart`, `man-check`, or `packs` job is never re-run automatically.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys

PR_GUARD_WORKFLOW = "PR Guard"
REQUIRED_JOB_NAME = "Required checks"


def select_stale_pr_guard_run(
    runs: list[dict],
    jobs_by_run: dict[int, list[dict]],
) -> tuple[int | None, str]:
    """Return `(run_id, reason)` for a stale failed `PR Guard` run, or `(None, reason)` if no rerun is needed."""
    guard_runs = [
        run
        for run in runs
        if run.get("name") == PR_GUARD_WORKFLOW and run.get("event", "pull_request") == "pull_request"
    ]
    if not guard_runs:
        return None, "no PR Guard run for this head SHA"

    newest = max(guard_runs, key=lambda run: run.get("id", 0))
    run_id = newest.get("id")
    if not isinstance(run_id, int):
        return None, "newest PR Guard run has no numeric id"

    status = newest.get("status")
    conclusion = newest.get("conclusion")
    if status != "completed":
        return None, f"PR Guard run {run_id} is {status}"
    if conclusion != "failure":
        return None, f"PR Guard run {run_id} concluded {conclusion}"

    jobs = jobs_by_run.get(run_id, [])
    if not jobs:
        return None, f"PR Guard run {run_id} has no jobs"

    required_jobs = [job for job in jobs if job.get("name") == REQUIRED_JOB_NAME]
    other_jobs = [job for job in jobs if job.get("name") != REQUIRED_JOB_NAME]
    if len(required_jobs) != 1 or not other_jobs:
        return None, f"PR Guard run {run_id} has unexpected job set"

    if required_jobs[0].get("conclusion") != "failure":
        return None, f"{REQUIRED_JOB_NAME} concluded {required_jobs[0].get('conclusion')}"

    non_green_others = [
        f"{job.get('name')}:{job.get('conclusion')}"
        for job in other_jobs
        if job.get("conclusion") != "success"
    ]
    if non_green_others:
        return None, f"other PR Guard jobs did not succeed ({', '.join(non_green_others)})"

    return run_id, f"stale {REQUIRED_JOB_NAME} failure on PR Guard run {run_id}"


def gh(*args: str) -> str:
    done = subprocess.run(["gh", *args], capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"gh {' '.join(args)} failed:\n{done.stdout}{done.stderr}")
    return done.stdout


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)

    listing = json.loads(
        gh("api", f"repos/{args.repo}/actions/workflows/pr-guard.yml/runs?head_sha={args.sha}&event=pull_request&per_page=100")
    )
    runs = listing.get("workflow_runs", [])
    guard_runs = [run for run in runs if run.get("name") == PR_GUARD_WORKFLOW]
    jobs_by_run: dict[int, list[dict]] = {}
    if guard_runs:
        newest = max(guard_runs, key=lambda run: run.get("id", 0))
        if newest.get("status") == "completed" and newest.get("conclusion") == "failure" and isinstance(newest.get("id"), int):
            run_id = newest["id"]
            jobs_resp = json.loads(gh("api", f"repos/{args.repo}/actions/runs/{run_id}/jobs?per_page=100"))
            jobs_by_run[run_id] = jobs_resp.get("jobs", [])

    target_id, reason = select_stale_pr_guard_run(runs, jobs_by_run)
    if target_id is None:
        print(f"noop: {reason}")
        return 0

    if args.dry_run:
        print(f"dry-run: would rerun failed jobs of {reason}")
        return 0

    gh("api", "-X", "POST", f"repos/{args.repo}/actions/runs/{target_id}/rerun-failed-jobs")
    print(f"rerun-requested: {reason}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
