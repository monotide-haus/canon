#!/usr/bin/env python3
"""The release binaries are built once, by build-native.yml; publish.yml fetches them.

Three commands share one manifest schema (`build-manifest.json`, below):

    release-build.py record --commit C --event E --run-id N --run-attempt N --artifacts DIR --man DIR --out FILE [--key K]
    release-build.py find   --repo OWNER/NAME [--key K] [--sha SHA]...
    release-build.py verify --repo OWNER/NAME --run-id N --dir DIR [--key K]

A build counts for every commit with the same build key (scripts/ci_reuse.py: every tracked file but the records, the
changelog and the prose, which no binary is made from). `record` (build-native.yml `manifest` job) writes the manifest of
what the run built: the key and the commit, the sha256 of the four canon binaries, of the two canon-server binaries (the
server image's) and of every man page. `find` (publish.yml `fetch-build`, and build-native.yml `scope` before it builds)
looks for the manifest artifact `build-manifest-<key>`, and answers with the build-native run that uploaded it, after
computing the key again from the commit that run names. `verify` matches what was downloaded to the manifest and checks
the manifest's attestation. The command `find` waits for a run that is still building this code, and says when that run is
still building as the wait ends, or has failed.

The answer of `find` and `verify` is one JSON line on stdout: `verdict` (`pass`, or a rejection code) and, for a
rejection, `reason`. The exit value is 0 for a pass, 1 for a rejection, 2 when no answer can be given (the API cannot be
read, bad arguments). A rejection also writes the command that fixes it to stderr: its wording is not a contract, the
verdict is. Standard library only; it runs on the runner's `python3` with the runner's `gh`.
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
from typing import Callable

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import ci_reuse  # noqa: E402
from ci_reuse import Unreadable, reject  # noqa: E402

# 2 (0.51): the manifest names the canon-server binaries too (`servers`). 3: it names the build key (`key`), not the tree. 4 (0.63): `servers` holds the web pages.
SCHEMA = 4
MANIFEST_FILE = "build-manifest.json"
MANIFEST_ARTIFACT = "build-manifest-"
CLAIM_ARTIFACT = "build-claim-"
# Longer than a build takes; the limit of the `fetch-build` job is longer still.
WAIT_SECONDS = 25 * 60
WORKFLOW = ".github/workflows/build-native.yml"
# target -> the binary's file name in its `canon-binary-<target>` artifact.
TARGETS = {
    "aarch64-apple-darwin": "canon",
    "x86_64-unknown-linux-musl": "canon",
    "aarch64-unknown-linux-musl": "canon",
    "x86_64-pc-windows-msvc": "canon.exe",
}
# target -> the file name in its `canon-server-<target>` artifact: the server image is Linux only. `web` is no target: it is
# the server's web pages, one tar for both.
SERVER_TARGETS = {
    "x86_64-unknown-linux-musl": "canon-server",
    "aarch64-unknown-linux-musl": "canon-server",
    "web": "web.tar",
}
# manifest key, artifact prefix, target -> file name: every binary the manifest names.
GROUPS = (("binaries", "canon-binary-", TARGETS), ("servers", "canon-server-", SERVER_TARGETS))
MAN_ARTIFACT = "man-pages"

# Verdict -> the command that fixes it (a hint on stderr).
PRESCRIPTION = {
    "no_run": "gh workflow run build-native.yml --ref <branch or tag>, then gh run rerun <publish run> --failed",
    "in_progress": "once the build-native run of this code has ended, gh run rerun <this run> --failed",
    "key_mismatch": "gh workflow run build-native.yml --ref <ref> to build this code",
    "expired": "gh workflow run build-native.yml --ref <ref>",
    "run_not_green": "fix the failure of the build-native run",
    "foreign_repo": "investigate: the run is from another repository (a fork's pull request)",
    "wrong_workflow": "investigate: the run is not this repository's build-native.yml",
    "wrong_event": "investigate: the run is no push to main, no manual run and no release branch's",
    "head_mismatch": "investigate: the run vouches for code its own commit does not hold; then gh workflow run build-native.yml --ref <ref>",
    "incomplete": "gh workflow run build-native.yml --ref <ref> to build the same code again",
    "checksum_mismatch": "investigate, then build again",
    "attestation_invalid": "build again with gh workflow run build-native.yml --ref <ref>",
}


def sha256_of(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def pair_digest(path: pathlib.Path) -> str | None:
    """The hash a `<file>.sha256` pair names (`<hex>  <name>`), or None when it is missing or unreadable."""
    try:
        first = path.read_text(encoding="utf-8").split()
    except OSError:
        return None
    return first[0].lower() if first and re.fullmatch(r"[0-9a-fA-F]{64}", first[0]) else None


def man_files(directory: pathlib.Path) -> dict[str, str]:
    return {p.relative_to(directory).as_posix(): sha256_of(p) for p in sorted(directory.rglob("*")) if p.is_file()}


# ---------------------------------------------------------------- record


def record(key: str, commit: str, event: str, run_id: int, attempt: int, artifacts: pathlib.Path, man: pathlib.Path) -> dict:
    """The manifest of the downloaded artifacts, or a rejection when one is missing or differs from its `.sha256` pair."""
    digests: dict[str, dict[str, str]] = {}
    for group, prefix, targets in GROUPS:
        digests[group] = {}
        for target, name in targets.items():
            binary = artifacts / f"{prefix}{target}" / name
            if not binary.is_file():
                return reject("incomplete", f"no {name} binary for {target}")
            actual = sha256_of(binary)
            if pair_digest(binary.with_name(name + ".sha256")) != actual:
                return reject("checksum_mismatch", f"{target}: the {name} binary differs from its .sha256 pair")
            digests[group][target] = actual
    pages = man_files(man) if man.is_dir() else {}
    if not pages:
        return reject("incomplete", "no man pages")
    return {
        "verdict": "pass",
        "manifest": {
            "schema": SCHEMA,
            "key": key,
            "commit": commit,
            "event": event,
            "run": {"id": run_id, "attempt": attempt},
            **digests,
            "man": pages,
        },
    }


# ---------------------------------------------------------------- find


def run_green(run: dict) -> dict | None:
    if run.get("conclusion") != "success":
        return reject("run_not_green", f"run {run.get('id')} concluded {run.get('conclusion')}")
    return None


def find_running(api: ci_reuse.Api, repo: str, key: str, key_of: ci_reuse.KeyOf, own_run: str = "") -> dict:
    """The build-native run that is building this code now, by the claim its `dashboard` job uploaded."""
    return ci_reuse.find_run(api, repo, WORKFLOW, CLAIM_ARTIFACT + key, key, key_of, ci_reuse.still_running(own_run), ci_reuse.utc_now())


def find(api: ci_reuse.Api, repo: str, key: str, shas: list[str], key_of: ci_reuse.KeyOf, now: datetime.datetime | None = None, own_run: str = "") -> dict:
    """The build-native run that built the code of `key`, or why there is none. `own_run`, the run that asks, is no run of the code."""
    now = now or ci_reuse.utc_now()
    answer = ci_reuse.find_run(api, repo, WORKFLOW, MANIFEST_ARTIFACT + key, key, key_of, run_green, now)
    if answer["verdict"] != "no_record":
        return answer
    runs: list[dict] = []
    for sha in dict.fromkeys(shas):
        runs += ci_reuse.listed(api(f"repos/{repo}/actions/workflows/{pathlib.PurePosixPath(WORKFLOW).name}/runs?head_sha={sha}&per_page=100"), "workflow_runs")
    runs = [run for run in runs if str(run.get("id")) != own_run]
    if any(run.get("status") in ci_reuse.RUNNING for run in runs):
        return reject("in_progress", "a build-native run of this commit is still running")
    if any(run.get("conclusion") == "success" for run in runs):
        return reject("key_mismatch", f"the build-native runs of this commit built nothing with the key {key}")
    return reject("no_run", f"no build-native run built the code of key {key}")


def run_url(repo: str, run_id: int) -> str:
    return f"https://github.com/{repo}/actions/runs/{run_id}"


def ended_red(run: dict) -> dict | None:
    if run.get("status") != "completed" or run.get("conclusion") == "success":
        return reject("not_failed", f"run {run.get('id')} has not failed")
    return None


def wait_for_build(api: ci_reuse.Api, repo: str, key: str, shas: list[str], key_of: ci_reuse.KeyOf, own_run: str) -> dict:
    """`find`, waiting up to WAIT_SECONDS for a run that is building this code. A rejection says what became of that run:
    it is still building, or it ended without the binaries."""
    busy: dict = {}

    def running() -> dict:
        nonlocal busy
        busy = find_running(api, repo, key, key_of, own_run)
        return busy

    answer = ci_reuse.settle(lambda: find(api, repo, key, shas, key_of, own_run=own_run), running, WAIT_SECONDS)
    if answer["verdict"] == "pass":
        return answer
    # `settle` leaves a run that is still going only when the wait ends.
    if busy["verdict"] == "pass":
        url = run_url(repo, busy["run_id"])
        return reject("in_progress", f"run {busy['run_id']} is still building this code after {WAIT_SECONDS // 60} minutes of waiting ({url}): rerun this job once that run has ended")
    if answer["verdict"] in ("no_run", "key_mismatch"):
        failed = ci_reuse.find_run(api, repo, WORKFLOW, CLAIM_ARTIFACT + key, key, key_of, ended_red, ci_reuse.utc_now())
        if failed["verdict"] == "pass":
            return reject("run_not_green", f"run {failed['run_id']} (commit {failed['commit']}) was building this code and did not succeed: {run_url(repo, failed['run_id'])}")
    return answer


# ---------------------------------------------------------------- verify


def gh_attestation(manifest: pathlib.Path, repo: str) -> list:
    """`gh attestation verify` of the manifest: the attestations it accepts, or an empty list when it refuses."""
    try:
        done = subprocess.run(
            ["gh", "attestation", "verify", str(manifest), "--repo", repo, "--signer-workflow", f"{repo}/{WORKFLOW}", "--format", "json"],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise Unreadable(f"gh cannot run: {error}") from error
    if done.returncode != 0:
        return []
    try:
        result = json.loads(done.stdout)
    except json.JSONDecodeError:
        return []
    return result if isinstance(result, list) else []


def _invocation_runs(node: object) -> set[int]:
    """Every run number a `runInvocationURI` in an attestation result names."""
    found: set[int] = set()
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "runInvocationURI" and isinstance(value, str):
                match = re.search(r"/actions/runs/(\d+)", value)
                if match:
                    found.add(int(match.group(1)))
            else:
                found |= _invocation_runs(value)
    elif isinstance(node, list):
        for item in node:
            found |= _invocation_runs(item)
    return found


Attest = Callable[[pathlib.Path, str], list]


def verify(directory: pathlib.Path, repo: str, run_id: int, key: str, attest: Attest = gh_attestation) -> dict:
    """The download in `directory` (`canon-binary-<target>/`, `canon-server-<target>/`, `man-pages/`, `manifest/build-manifest.json`) against its manifest."""
    manifest_path = directory / "manifest" / MANIFEST_FILE
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return reject("incomplete", "the manifest is missing or unreadable")
    if not isinstance(manifest, dict) or manifest.get("schema") != SCHEMA:
        return reject("incomplete", "the manifest has no known schema")
    if manifest.get("key") != key:
        return reject("key_mismatch", f"the manifest names key {manifest.get('key')}, not {key}")
    pages = manifest.get("man")
    if not isinstance(pages, dict) or not pages:
        return reject("incomplete", "the manifest lacks its man pages")
    for group, prefix, targets in GROUPS:
        digests = manifest.get(group)
        if not isinstance(digests, dict):
            return reject("incomplete", f"the manifest lacks its {group}")
        for target, name in targets.items():
            if target not in digests:
                return reject("incomplete", f"the manifest has no {name} for {target}")
            binary = directory / f"{prefix}{target}" / name
            if not binary.is_file():
                return reject("incomplete", f"no downloaded {name} binary for {target}")
            pair = pair_digest(binary.with_name(name + ".sha256"))
            if pair is None:
                return reject("incomplete", f"no .sha256 pair of {name} for {target}")
            actual = sha256_of(binary)
            if not (actual == pair == str(digests[target]).lower()):
                return reject("checksum_mismatch", f"{target}: the {name} binary, its .sha256 pair and the manifest do not agree")
    man_dir = directory / MAN_ARTIFACT
    have = man_files(man_dir) if man_dir.is_dir() else {}
    if set(have) != set(pages):
        return reject("incomplete", "the downloaded man pages are not the manifest's list")
    if any(have[name] != str(pages[name]).lower() for name in have):
        return reject("checksum_mismatch", "a man page differs from the manifest")
    attestations = attest(manifest_path, repo)
    if run_id not in _invocation_runs(attestations):
        return reject("attestation_invalid", f"no attestation of this manifest from build-native run {run_id}")
    return {"verdict": "pass", "key": key, "run_id": run_id}


# ---------------------------------------------------------------- command line


def emit(answer: dict) -> int:
    print(json.dumps(answer, sort_keys=True))
    if answer["verdict"] == "pass":
        return 0
    hint = PRESCRIPTION.get(answer["verdict"])
    if hint:
        print(f"release-build: {answer['verdict']}: {answer.get('reason', '')}\n  fix: {hint}", file=sys.stderr)
    return 1


def git_shas() -> list[str]:
    """The checked-out commit and its parents (the merge commit of a release is built from its parents' runs)."""
    try:
        done = subprocess.run(["git", "rev-list", "--parents", "-n", "1", "HEAD"], capture_output=True, text=True, check=True)
    except (OSError, subprocess.CalledProcessError) as error:
        raise Unreadable(f"git cannot list the checked-out commit: {error}") from error
    return done.stdout.split()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Record, find and verify the manifest of a build-native run.")
    commands = parser.add_subparsers(dest="command", required=True)

    rec = commands.add_parser("record", help="write the manifest of the downloaded artifacts")
    rec.add_argument("--key", help="default: the build key of the checkout")
    rec.add_argument("--commit", required=True)
    rec.add_argument("--event", required=True)
    rec.add_argument("--run-id", type=int, required=True)
    rec.add_argument("--run-attempt", type=int, required=True)
    rec.add_argument("--artifacts", type=pathlib.Path, required=True, help="the directory holding canon-binary-<target>/ and canon-server-<target>/")
    rec.add_argument("--man", type=pathlib.Path, required=True, help="the man pages directory")
    rec.add_argument("--out", type=pathlib.Path, required=True)

    fnd = commands.add_parser("find", help="the build-native run that built this code")
    fnd.add_argument("--repo", required=True)
    fnd.add_argument("--key", help="default: the build key of the checkout")
    fnd.add_argument("--sha", action="append", default=[], help="a commit whose runs to look for (default: HEAD and its parents)")

    ver = commands.add_parser("verify", help="match the download to its manifest and attestation")
    ver.add_argument("--repo", required=True)
    ver.add_argument("--run-id", type=int, required=True)
    ver.add_argument("--dir", type=pathlib.Path, required=True)
    ver.add_argument("--key", help="default: the build key of the checkout")

    args = parser.parse_args(argv)
    try:
        if args.command == "record":
            answer = record(args.key or ci_reuse.key("build"), args.commit, args.event, args.run_id, args.run_attempt, args.artifacts, args.man)
            if answer["verdict"] != "pass":
                return emit(answer)
            args.out.write_text(json.dumps(answer["manifest"], indent=2, sort_keys=True) + "\n", encoding="utf-8")
            return emit({"verdict": "pass"})
        if args.command == "find":
            key = args.key or ci_reuse.key("build")
            shas, key_of = args.sha or git_shas(), ci_reuse.key_of_run_commit("build")
            answer = wait_for_build(ci_reuse.gh_api, args.repo, key, shas, key_of, os.environ.get("GITHUB_RUN_ID", ""))
            if answer["verdict"] == "pass":
                ci_reuse.append_env_file("GITHUB_OUTPUT", f"run_id={answer['run_id']}\nkey={key}\n")
                ci_reuse.append_env_file("GITHUB_STEP_SUMMARY", f"Binaries come from build-native run {answer['run_id']} (commit {answer['commit']}, build key {key}).\n")
            return emit(answer)
        return emit(verify(args.dir, args.repo, args.run_id, args.key or ci_reuse.key("build")))
    except Unreadable as error:
        print(json.dumps({"verdict": "unreadable", "reason": str(error)}))
        return 2


if __name__ == "__main__":
    sys.exit(main())
