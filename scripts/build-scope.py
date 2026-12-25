#!/usr/bin/env python3
"""Decide whether build-native.yml builds: the `scope` job's one script.

Native release builds (four platforms, man pages, attested manifest) run on pushes and by hand, never for a pull
request: they take longer than a pull request's verdict may. The answers are the job outputs, written to
$GITHUB_OUTPUT:

    skip     `true` when nothing is built: see `reason`
    mode     `release`, `follow` or `skip`
    exclude  the matrix `exclude` list as JSON (`[]` for every mode but `quick`)
    key      the build key of the checkout (scripts/ci_reuse.py)

    event                                      builds
    a push to a `release/` branch              unless a green run already built the same code (same build key: `skip`), or
                                               a run is building it now (`follow`: the `follow` job waits for that run and
                                               ends as it does, so this commit does not show green over a failing build)
    a push to main                             only when main has no cache of the dependencies' build under today's key:
                                               a cache saved from main is the one every later run may restore
    a manual run, or anything else             always

Whatever cannot be read is built: a wrong answer here costs time.

    build-scope.py --event <name> --branch <name> [--base-repo O/N] [--own-run N]
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import ci_reuse  # noqa: E402

SPEC = importlib.util.spec_from_file_location("release_build", ROOT / "release-build.py")
assert SPEC and SPEC.loader
release_build = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release_build)

QUICK_EXCLUDE = [{"settings": {"quick": "false"}}]


def exclude_for(mode: str) -> list[dict]:
    """The rows left out of the matrix: none for release or any unknown mode."""
    return QUICK_EXCLUDE if mode == "quick" else []


def cache_names(repo: pathlib.Path) -> list[str]:
    """The cache keys build-native.yml restores for this checkout, as its `key:` lines spell them."""
    return [f"canon-cli-{name}-cargo-{ci_reuse.deps_key(repo)}" for name in ("man", *release_build.TARGETS)]


def main_has_caches(api: ci_reuse.Api, repo: str, names: list[str]) -> bool:
    for name in names:
        caches = ci_reuse.listed(api(f"repos/{repo}/actions/caches?key={name}&ref=refs/heads/main"), "actions_caches")
        if not any(cache.get("key") == name for cache in caches):
            return False
    return True


def decide(event: str, branch: str, base_repo: str, own_run: str, repo: pathlib.Path, key: str, api: ci_reuse.Api = ci_reuse.gh_api, key_of: ci_reuse.KeyOf | None = None) -> tuple[str, str]:
    """(`release`, `follow` or `skip`, why)."""
    try:
        if event == "push" and branch == "main":
            if main_has_caches(api, base_repo, cache_names(repo)):
                return "skip", "main has the cache of every row"
            return "release", "main lacks a cache of the dependencies' build"
        if event == "push" and branch.startswith(ci_reuse.RELEASE_PREFIX):
            key_of = key_of or ci_reuse.key_of_run_commit("build", repo)
            found = release_build.find(api, base_repo, key, [], key_of)
            if found["verdict"] == "pass":
                return "skip", f"run {found['run_id']} (commit {found['commit']}) built this code"
            going = release_build.find_running(api, base_repo, key, key_of, own_run)
            if going["verdict"] == "pass":
                return "follow", f"run {going['run_id']} (commit {going['commit']}) is building this code"
            return "release", f"no accepted build of this code ({found['verdict']}: {found['reason']})"
    except (ci_reuse.Unreadable, OSError) as error:
        return "release", f"the earlier builds cannot be read: {error}"
    return "release", f"a {event} run of {branch or 'no branch'} always builds"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Decide whether build-native.yml builds (the `scope` job).")
    parser.add_argument("--event", required=True, help="the GitHub event name")
    parser.add_argument("--branch", default="", help="the branch of the run")
    parser.add_argument("--base-repo", default="", help="this repository, owner/name")
    parser.add_argument("--own-run", default="", help="this run's id")
    parser.add_argument("--repo", default=".", type=pathlib.Path, help="the checked-out repository")
    args = parser.parse_args(argv)
    try:
        key = ci_reuse.key("build", repo=args.repo)
    except ci_reuse.Unreadable as error:
        print(f"::error::{error}", file=sys.stderr)
        return 2
    mode, why = decide(args.event, args.branch, args.base_repo, args.own_run, args.repo, key)
    print(f"scope: {mode} ({why})")
    ci_reuse.append_env_file("GITHUB_STEP_SUMMARY", f"Native build: **{mode}**. {why}.\n")
    ci_reuse.append_env_file(
        "GITHUB_OUTPUT",
        f"skip={'false' if mode == 'release' else 'true'}\nmode={mode}\nexclude={json.dumps(exclude_for(mode), separators=(',', ':'))}\nkey={key}\n",
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
