#!/usr/bin/env python3
"""Release gate: verify that full ATIP L2 passed on `main` for this tree.

`test.yml` runs the fast ATIP L1 interface + fixture check on pull requests and
the full `atip check --deep L2` check on `push` to `main` and `workflow_dispatch`.
When that full L2 job succeeds, it uploads `atip-l2-pass-<tree>`. Before
`publish.yml` releases a tree, this script verifies that such a marker exists,
is not expired, belongs to this repository's `.github/workflows/test.yml` run
on `push` (`main`) or `workflow_dispatch`, and that the run's `atip` job
concluded `success`.

Fail-closed: any missing, expired, failed, foreign, or unreadable answer exits
non-zero so a broken main L2 run blocks the release.

    check-atip-l2-gate.py --repo <owner/name> [--tree <tree>] [--gh gh]
"""

from __future__ import annotations

import argparse
import datetime
import json
import subprocess
import sys
from typing import Callable

WORKFLOW_PATH = ".github/workflows/test.yml"
MARKER_PREFIX = "atip-l2-pass-"
ATIP_JOB_NAME = "atip check --deep L2 (canon)"
ALLOWED_EVENTS = frozenset({"push", "workflow_dispatch"})


def _expired(artifact: dict, now: datetime.datetime) -> bool:
    if artifact.get("expired") is True:
        return True
    stamp = artifact.get("expires_at")
    if not isinstance(stamp, str) or not stamp:
        return True
    return datetime.datetime.fromisoformat(stamp.replace("Z", "+00:00")) <= now


def _run_path(run: dict) -> str:
    return str(run.get("path", "")).split("@", 1)[0]


def _check_candidate(
    artifact: dict,
    repo: str,
    run: dict,
    jobs: list[dict],
    now: datetime.datetime,
) -> str:
    if _expired(artifact, now):
        return "expired"
    if not isinstance(run, dict):
        return "unreadable"
    head_repo = run.get("head_repository")
    if not isinstance(head_repo, dict) or head_repo.get("full_name") != repo:
        return "foreign_repo"
    if _run_path(run) != WORKFLOW_PATH:
        return "wrong_workflow"
    event = run.get("event")
    if event not in ALLOWED_EVENTS:
        return "wrong_event"
    if event == "push" and run.get("head_branch") != "main":
        return "wrong_branch"
    atip_jobs = [job for job in jobs if isinstance(job, dict) and job.get("name") == ATIP_JOB_NAME]
    if not atip_jobs:
        return "atip_job_missing"
    if any(job.get("status") == "completed" and job.get("conclusion") == "success" for job in atip_jobs):
        return "pass"
    return "atip_not_green"


def decide(
    repo: str,
    tree: str,
    artifacts: object,
    fetch_run: Callable[[int], object],
    fetch_jobs: Callable[[int], object],
    now: datetime.datetime,
) -> tuple[str, int | None]:
    """Return (`pass` | `<rejection>`, passing_run_id_or_None)."""
    if not isinstance(artifacts, dict) or not isinstance(artifacts.get("artifacts"), list):
        return "unreadable", None
    wanted = f"{MARKER_PREFIX}{tree}"
    candidates = [
        item
        for item in artifacts["artifacts"]
        if isinstance(item, dict) and item.get("name") == wanted
    ]
    if not candidates:
        return "no_record", None
    reason = "no_record"
    for artifact in sorted(candidates, key=lambda item: item.get("created_at") or "", reverse=True):
        workflow_run = artifact.get("workflow_run")
        run_id = workflow_run.get("id") if isinstance(workflow_run, dict) else None
        if not isinstance(run_id, int):
            reason = "unreadable"
            continue
        try:
            run = fetch_run(run_id)
            jobs_payload = fetch_jobs(run_id)
        except Exception:
            reason = "unreadable"
            continue
        jobs = jobs_payload.get("jobs") if isinstance(jobs_payload, dict) else None
        if not isinstance(jobs, list):
            reason = "unreadable"
            continue
        reason = _check_candidate(artifact, repo, run, jobs, now)
        if reason == "pass":
            return "pass", run_id
    return reason, None


def gh_api(gh: str, path: str) -> object:
    done = subprocess.run([gh, "api", path], capture_output=True, text=True, check=True, timeout=60)
    return json.loads(done.stdout)


def git_tree() -> str:
    done = subprocess.run(["git", "rev-parse", "HEAD^{tree}"], capture_output=True, text=True, check=True, timeout=30)
    return done.stdout.strip()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Verify that full ATIP L2 passed on main for this tree.")
    parser.add_argument("--repo", required=True, help="owner/name")
    parser.add_argument("--tree", default="", help="git tree SHA (defaults to HEAD^{tree})")
    parser.add_argument("--gh", default="gh", help="the gh CLI binary")
    args = parser.parse_args(argv)
    try:
        tree = args.tree or git_tree()
        artifacts = gh_api(args.gh, f"repos/{args.repo}/actions/artifacts?name={MARKER_PREFIX}{tree}&per_page=100")
        verdict, run_id = decide(
            args.repo,
            tree,
            artifacts,
            lambda rid: gh_api(args.gh, f"repos/{args.repo}/actions/runs/{rid}"),
            lambda rid: gh_api(args.gh, f"repos/{args.repo}/actions/runs/{rid}/jobs?per_page=100"),
            datetime.datetime.now(datetime.timezone.utc),
        )
    except Exception as error:
        print(json.dumps({"verdict": "unreadable", "reason": str(error)}, sort_keys=True))
        print(
            "::error::Cannot verify ATIP L2 status on main. Wait for or run `gh workflow run test.yml --ref main`, then rerun this release.",
            file=sys.stderr,
        )
        return 1
    out: dict[str, object] = {"verdict": verdict, "tree": tree}
    if run_id is not None:
        out["run_id"] = run_id
    print(json.dumps(out, sort_keys=True))
    if verdict != "pass":
        print(
            f"::error::Release blocked: ATIP --deep L2 has not passed on main for tree {tree} ({verdict}). "
            "Fix any L2 failure on main and run `gh workflow run test.yml --ref main`, then rerun this publish run.",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
