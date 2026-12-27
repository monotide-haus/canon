#!/usr/bin/env python3
"""When a CI result of one commit counts for another: the content keys, the proof that they hold, and the runs trusted.

The same code is built and tested once. `check-test-gate.py` (the full suite) and `release-build.py` (the native
binaries) accept the result of an earlier run when its KEY is the key of the commit at hand:

    build  every tracked file except EXCLUDED["build"] (KEPT stays in): what the release binaries are made from
    suite  every tracked file except EXCLUDED["suite"]: what the full suite reads
    tree   git's own tree of the commit: every file, for the tests that read what the suite key leaves out

A key names what is LEFT OUT. A new file or directory is in every key until someone writes it here, so a mistake costs
one run too many and never accepts too much. `.github/` and `scripts/` are in every key: a result counts only for the
same workflow files that made it.

What is left out must not be read. That is checked in the runs themselves, not believed:

    check-depinfo FILE.d...   cargo's own list of the files a binary was compiled from names no excluded file
    watch KIND / unread KIND  between the two, no process read an excluded file (by its access time; Linux); `unread suite`
                              also finds a test that compiles one in

A run is trusted (`run_problem`) when it is of this repository and the right workflow file, was started by hand, by a
push to main or to a `release/` branch, or by a `release/` pull request, and when the key computed again from the commit
it ran on is the key wanted: what a run says about itself is not enough, and a branch that changes a workflow changes
its own key.

    ci_reuse.py key build|suite|tree [--commit C]     print the key
    ci_reuse.py deps-key                              the cache key of the external dependencies' build, as step outputs
    ci_reuse.py corpus-tests filter|args              the tests that read what the suite key leaves out

Standard library only; it runs on the runner's `python3` (Windows and macOS too) with the runner's `git` and `gh`.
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
import time
from typing import Callable, Iterable

EXCLUDED: dict[str, tuple[str, ...]] = {
    "build": (".canon/", "docs/", "evals/", "AGENTS.md", "ARCHITECTURE.md", "CHANGELOG.md", "README.md"),
    # The records a release adds after its code is done. `.canon/policy.yaml`, `.canon/vocab/` and whatever else is in `.canon/` stay in the key.
    "suite": (".canon/archive/", ".canon/artifacts/", ".canon/changes/", ".canon/ledger/", ".canon/specs/", "CHANGELOG.md"),
}
# Inside a directory left out, and in the key all the same: canon-server compiles the operation list in.
KEPT: dict[str, tuple[str, ...]] = {"build": ("docs/cli/",), "suite": ()}
# The test files (crates/*/tests/<name>.rs) that read what the suite key leaves out: the records or CHANGELOG.md. They run in
# test.yml's `corpus` job for every tree, never by reuse, and the other jobs leave them out. A test that belongs here and
# is missing turns the `offline` job red (`unread suite`). A name may be a glob: `plans_*_removed` holds that no live file, this
# one included, spells the dialect in its name.
CORPUS_TESTS = (
    "atip_catalog_contract",
    "brief_codecite_corpus",
    "canon_060_roadmap_gates",
    "cli_ids",
    "docs_generated",
    "leaf_coverage",
    "old_names",
    "plans_*_removed",
    "record_format_058a",
    "record_links",
    "secret_scan_repo_docs",
    "session_ingest_removed",
    "steps_corpus",
)
RELEASE_PREFIX = "release/"
RUNNING = ("queued", "in_progress", "waiting", "pending", "requested")
SHA = re.compile(r"[0-9a-f]{40}")
# Older than any file of a checkout: with `relatime` the next read of a file moves its access time.
LONG_AGO = 946684800

Api = Callable[[str], object]
KeyOf = Callable[[str], str]


class Unreadable(Exception):
    """No answer can be given (the API, git or a tool cannot be read)."""


def reject(verdict: str, reason: str) -> dict:
    return {"verdict": verdict, "reason": reason}


# ---------------------------------------------------------------- keys


def git(*args: str, repo: pathlib.Path | str = ".") -> bytes:
    try:
        return subprocess.run(["git", *args], cwd=repo, capture_output=True, check=True).stdout
    except OSError as error:
        raise Unreadable(f"git cannot run: {error}") from error
    except subprocess.CalledProcessError as error:
        raise Unreadable(f"git {' '.join(args)} failed: {error.stderr.decode(errors='replace').strip()[:300]}") from error


def corpus_tests(root: pathlib.Path) -> list[str]:
    """The test files CORPUS_TESTS names. A name that matches none is an error: its test would silently run nowhere it should."""
    names: list[str] = []
    for pattern in CORPUS_TESTS:
        found = sorted({path.stem for path in root.glob(f"crates/*/tests/{pattern}.rs")})
        if not found:
            raise Unreadable(f"CORPUS_TESTS names `{pattern}`, and no crates/*/tests/{pattern}.rs exists")
        names += found
    return names


def left_out(path: str, kind: str) -> bool:
    if path.startswith(KEPT[kind]):
        return False
    return any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in EXCLUDED[kind])


def key(kind: str, commit: str = "HEAD", repo: pathlib.Path | str = ".") -> str:
    """The key of a commit that is in the repository: 40 hex for `tree` (git's), 64 for the others."""
    if kind == "tree":
        return git("rev-parse", "--verify", f"{commit}^{{tree}}", repo=repo).decode().strip()
    digest = hashlib.sha256(f"canon {kind} key 1\0".encode())
    kept = 0
    for entry in git("ls-tree", "-r", "-z", "--full-tree", commit, repo=repo).split(b"\0"):
        if entry and not left_out(entry.split(b"\t", 1)[1].decode("utf-8", "surrogateescape"), kind):
            digest.update(entry + b"\0")
            kept += 1
    if not kept:
        raise Unreadable(f"commit {commit} has no file in the {kind} key")
    return digest.hexdigest()


def key_of_run_commit(kind: str, repo: pathlib.Path | str = ".") -> KeyOf:
    """The key of the commit a run names, fetched when it is absent. For a job with a shallow checkout: the fetch is one."""

    def compute(sha: str) -> str:
        if not SHA.fullmatch(sha):
            raise Unreadable(f"{sha!r} is no commit")
        try:
            git("cat-file", "-e", f"{sha}^{{commit}}", repo=repo)
        except Unreadable:
            git("fetch", "--quiet", "--no-tags", "--depth=1", "--filter=blob:none", "origin", sha, repo=repo)
        return key(kind, sha, repo)

    return compute


def deps_key(repo: pathlib.Path | str = ".") -> str:
    """The key of a cache of the external dependencies' build: Cargo.lock and Cargo.toml without the versions of the
    workspace's own packages, which every release changes and no dependency is built from. It starts with the toolchain:
    a cache of the same toolchain and other dependencies is still worth restoring."""
    root = pathlib.Path(repo)
    digest = hashlib.sha256(b"canon deps key 1\0")
    for package in (root / "Cargo.lock").read_text(encoding="utf-8").split("[[package]]"):
        own = re.search(r'^name = "', package, re.MULTILINE) and not re.search(r'^source = "', package, re.MULTILINE)
        digest.update((re.sub(r'^version = "[^"]*"\n', "", package, count=1, flags=re.MULTILINE) if own else package).encode() + b"\0")
    manifest = (root / "Cargo.toml").read_text(encoding="utf-8")
    manifest, found = re.subn(r'(^\[workspace\.package\]\n(?:(?!\[).*\n)*?)version = "[^"]*"\n', r"\1", manifest, count=1, flags=re.MULTILINE)
    if not found:
        raise Unreadable("Cargo.toml has no [workspace.package] version")
    digest.update(manifest.encode() + b"\0")
    digest.update((root / ".cargo/config.toml").read_text(encoding="utf-8").encode())
    return f"{toolchain(root)}-{digest.hexdigest()[:32]}"


def toolchain(root: pathlib.Path) -> str:
    found = re.search(r'^channel\s*=\s*"([^"]+)"', (root / "rust-toolchain.toml").read_text(encoding="utf-8"), re.MULTILINE)
    if not found:
        raise Unreadable("rust-toolchain.toml names no channel")
    return found.group(1)


# ---------------------------------------------------------------- the proof that what is left out is not read


def depinfo_paths(text: str) -> list[str]:
    """The files a dep-info file (`<target>: <file> <file>...`, a space in a name written `\\ `) says its target is made from."""
    paths: list[str] = []
    for line in text.replace("\\\n", " ").splitlines():
        _, found, files = line.partition(": ")
        if found:
            paths += [token.replace("\\ ", " ") for token in re.findall(r"(?:\\ |[^\s])+", files)]
    return paths


def depinfo_problems(text: str, root: str, kind: str = "build") -> list[str]:
    """Why a binary's dep-info does not prove that nothing excluded was compiled into it."""

    def plain(path: str) -> str:
        path = path.replace("\\", "/")
        return path[4:] if path.startswith("//?/") else path

    base = plain(root).rstrip("/") + "/"
    windows = re.match(r"^[A-Za-z]:/", base) is not None
    inside: list[str] = []
    for path in map(plain, depinfo_paths(text)):
        absolute = path if path.startswith("/") or re.match(r"^[A-Za-z]:/", path) else base + path
        parts: list[str] = []
        for part in absolute.split("/"):
            if part == "..":
                parts.pop()
            elif part != ".":
                parts.append(part)
        absolute = "/".join(parts)
        if (absolute.lower().startswith(base.lower()) if windows else absolute.startswith(base)):
            inside.append(absolute[len(base):])
    if not any(path.startswith("crates/") for path in inside):
        return ["the dep-info names no file of crates/: it cannot be read, or it is of another checkout"]
    return [f"{path} is compiled in, and the {kind} key leaves it out" for path in inside if left_out(path, kind)]


def excluded_files(kind: str) -> list[str]:
    names = git("ls-files", "-z").decode("utf-8", "surrogateescape").split("\0")
    return [name for name in names if name and left_out(name, kind) and not os.path.islink(name) and os.path.isfile(name)]


def watch(kind: str) -> None:
    """Set the access time of every excluded file long ago, and prove on one of them that a read moves it."""
    files = excluded_files(kind)
    if not files:
        raise Unreadable(f"no file of the checkout is left out of the {kind} key")

    def reset(name: str) -> None:
        os.utime(name, (LONG_AGO, LONG_AGO))

    for name in files:
        reset(name)
    # Later git commands must not read these files to compare them: the times just set are in the index, and the ctime,
    # which setting a time changes, does not count.
    git("config", "core.trustctime", "false")
    git("update-index", "-q", "--refresh")
    for name in files:
        reset(name)
    probe = next((name for name in files if os.path.getsize(name)), files[0])
    pathlib.Path(probe).read_bytes()
    if read_since_watch(kind) != [probe]:
        raise Unreadable("this file system does not show reads by access time")
    reset(probe)
    print(f"watching {len(files)} files the {kind} key leaves out")


INCLUDE = re.compile(r'\binclude(?:_str|_bytes)?!\(\s*(?:concat!\(\s*env!\("CARGO_MANIFEST_DIR"\)\s*,\s*)?"([^"]+)"')


def compiled_records(root: pathlib.Path) -> list[tuple[pathlib.Path, str]]:
    """Each source and the file it compiles in that the suite key leaves out: a path in the macro is relative to its file, or to its
    crate behind CARGO_MANIFEST_DIR."""
    found: list[tuple[pathlib.Path, str]] = []
    for source in sorted(root.glob("crates/*/**/*.rs")):
        crate = root / "crates" / source.relative_to(root / "crates").parts[0]
        for match in INCLUDE.finditer(source.read_text(encoding="utf-8")):
            base = crate if "CARGO_MANIFEST_DIR" in match.group(0) else source.parent
            target = os.path.relpath(os.path.normpath(f"{base}/{match.group(1)}"), root).replace(os.sep, "/")
            if left_out(target, "suite"):
                found.append((source, target))
    return found


def included_elsewhere(root: pathlib.Path) -> list[str]:
    """The sources outside CORPUS_TESTS that compile in a file the suite key leaves out. `watch` starts after the compile, so an
    `include_str!` is found in the source."""
    corpus = corpus_tests(root)
    return [
        f"{source.relative_to(root).as_posix()} compiles in {target}, which the suite key leaves out: add the test to CORPUS_TESTS in scripts/ci_reuse.py"
        for source, target in compiled_records(root)
        if not (source.stem in corpus and source.parent.name == "tests")
    ]


def corpus_build_key(repo: pathlib.Path | str = ".") -> str:
    """The key of the built tests of CORPUS_TESTS: the suite key and every left-out file that is compiled in. What they read when they run is not in it."""
    root = pathlib.Path(repo)
    digest = hashlib.sha256(f"canon corpus build 1\0{key('suite', repo=repo)}\0".encode())
    for target in sorted({target for _, target in compiled_records(root)}):
        digest.update(target.encode() + b"\0" + hashlib.sha256((root / target).read_bytes()).digest())
    return digest.hexdigest()


def read_since_watch(kind: str) -> list[str]:
    return [name for name in excluded_files(kind) if os.stat(name).st_atime > LONG_AGO + 1]


# ---------------------------------------------------------------- the runs that count


def gh_api(path: str) -> object:
    try:
        done = subprocess.run(["gh", "api", path], capture_output=True, text=True, check=False, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Unreadable(f"gh cannot answer: {error}") from error
    if done.returncode != 0:
        raise Unreadable(f"gh api {path} failed: {done.stderr.strip()[:300]}")
    try:
        return json.loads(done.stdout)
    except json.JSONDecodeError as error:
        raise Unreadable(f"gh api {path} answered no JSON") from error


def listed(answer: object, field: str) -> list[dict]:
    """The objects of a list answer of the API; anything else is no answer."""
    items = answer.get(field) if isinstance(answer, dict) else None
    if not isinstance(items, list):
        raise Unreadable(f"the API answered no `{field}`")
    return [item for item in items if isinstance(item, dict)]


def utc_now() -> datetime.datetime:
    return datetime.datetime.now(datetime.timezone.utc)


def expired(artifact: dict, now: datetime.datetime) -> bool:
    if artifact.get("expired") is not False:
        return True
    try:
        return datetime.datetime.fromisoformat(str(artifact.get("expires_at")).replace("Z", "+00:00")) <= now
    except ValueError:
        return True


def run_problem(run: dict, repo: str, workflow: str, wanted: str, key_of: KeyOf) -> dict | None:
    """Why a run cannot vouch for the key `wanted`, or None. Whether it is green is the caller's question."""
    number = run.get("id")
    head = (run.get("head_repository") or {}).get("full_name") or ""
    if head.lower() != repo.lower():
        return reject("foreign_repo", f"run {number} comes from {head or 'an unknown repository'}")
    path = str(run.get("path", "")).split("@", 1)[0]
    if path != workflow:
        return reject("wrong_workflow", f"run {number} is {path or 'an unknown workflow'}")
    event, branch = run.get("event"), str(run.get("head_branch") or "")
    on_release = branch.startswith(RELEASE_PREFIX)
    if not (event == "workflow_dispatch" or (event == "push" and (branch == "main" or on_release)) or (event == "pull_request" and on_release)):
        return reject("wrong_event", f"run {number} is a {event} of {branch or 'an unknown branch'}")
    if key_of(str(run.get("head_sha", ""))) != wanted:
        return reject("head_mismatch", f"run {number} ran on commit {run.get('head_sha')}, whose key is another one")
    return None


Judge = Callable[[dict], "dict | None"]


def find_run(api: Api, repo: str, workflow: str, artifact_name: str, wanted: str, key_of: KeyOf, judge: Judge, now: datetime.datetime) -> dict:
    """The newest run that uploaded `artifact_name`, vouches for `wanted` and passes `judge`, or why there is none."""
    listing = listed(api(f"repos/{repo}/actions/artifacts?name={artifact_name}&per_page=100"), "artifacts")
    candidates = sorted((item for item in listing if item.get("name") == artifact_name), key=lambda item: str(item.get("created_at", "")), reverse=True)
    first: dict | None = None
    for artifact in candidates:
        run_id = (artifact.get("workflow_run") or {}).get("id")
        if expired(artifact, now):
            problem: dict | None = reject("expired", f"artifact {artifact_name} has expired")
        else:
            run = api(f"repos/{repo}/actions/runs/{run_id}")
            if not isinstance(run, dict):
                raise Unreadable(f"run {run_id} answered no object")
            problem = run_problem(run, repo, workflow, wanted, key_of) or judge(run)
            if problem is None:
                return {"verdict": "pass", "run_id": run_id, "commit": str(run.get("head_sha", ""))}
        first = first or problem
    return first or reject("no_record", f"no run uploaded {artifact_name}")


def still_running(own_run: str) -> Judge:
    """Accepts a run that is not finished; never the run that asks."""

    def judge(run: dict) -> dict | None:
        if str(run.get("id")) == own_run or run.get("status") not in RUNNING:
            return reject("not_running", f"run {run.get('id')} is not running")
        return None

    return judge


def settle(passed: Callable[[], dict], running: Callable[[], dict], limit: float, sleep: Callable[[float], None] = time.sleep) -> dict:
    """The accepted result, waiting for a run of the same key that is still going (publish.yml: the tag may be there first).
    The last rejection when no such run is left, or after `limit` seconds."""
    pause, waited = 20.0, 0.0
    while True:
        busy = running()
        # In this order: a run that ends between the two questions has its result found.
        answer = passed()
        if answer["verdict"] == "pass" or busy["verdict"] != "pass" or waited >= limit:
            return answer
        print(f"waiting for run {busy['run_id']}, which has the same key", file=sys.stderr, flush=True)
        sleep(pause)
        waited += pause


def stale_release_branch(repo: pathlib.Path | str = ".") -> str | None:
    """Why a pull request's checked-out merge commit is not the tree of its own branch, or None. A result is bound to the
    branch's commit, the one a run names and anyone can read later; the merge commit cannot be read after the merge."""
    parents = git("rev-list", "--parents", "-n", "1", "HEAD", repo=repo).decode().split()
    if len(parents) != 3:
        return "the checkout is not a pull request's merge commit with its two parents (fetch-depth: 2)"
    if key("tree", "HEAD", repo) != key("tree", parents[2], repo):
        return "the release branch is behind its base: merge main into it. What runs here must be what main becomes"
    return None


def append_env_file(variable: str, text: str) -> None:
    path = os.environ.get(variable)
    if path:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(text)


# ---------------------------------------------------------------- command line


def report(problems: Iterable[str], passed: str) -> int:
    problems = list(problems)
    for problem in problems[:20]:
        print(f"::error::{problem}", file=sys.stderr)
    if len(problems) > 20:
        print(f"and {len(problems) - 20} more", file=sys.stderr)
    if not problems:
        print(passed)
    return 1 if problems else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Content keys of a commit and the checks that they hold.")
    commands = parser.add_subparsers(dest="command", required=True)
    one = commands.add_parser("key", help="the key of a commit")
    one.add_argument("kind", choices=("build", "suite", "tree"))
    one.add_argument("--commit", default="HEAD")
    commands.add_parser("deps-key", help="the key of the external dependencies' build")
    commands.add_parser("corpus-build-key", help="the key of the built tests that read the records")
    tests = commands.add_parser("corpus-tests", help="the tests that read what the suite key leaves out")
    tests.add_argument("form", choices=("filter", "args"), help="a nextest filter, or cargo's `--test` arguments")
    info = commands.add_parser("check-depinfo", help="no excluded file is compiled in")
    info.add_argument("files", nargs="+", type=pathlib.Path)
    for name, text in (("watch", "start to watch the excluded files"), ("unread", "fail when one was read since `watch`")):
        commands.add_parser(name, help=text).add_argument("kind", choices=sorted(EXCLUDED))
    args = parser.parse_args(argv)
    try:
        if args.command == "key":
            print(key(args.kind, args.commit))
        elif args.command == "deps-key":
            print(f"key={deps_key()}\ntoolchain={toolchain(pathlib.Path())}")
        elif args.command == "corpus-build-key":
            print(f"key={corpus_build_key()}")
        elif args.command == "corpus-tests":
            names = corpus_tests(pathlib.Path())
            print(" | ".join(f"binary(={name})" for name in names) if args.form == "filter" else " ".join(f"--test {name}" for name in names))
        elif args.command == "check-depinfo":
            return report(
                (f"{path}: {problem}" for path in args.files for problem in depinfo_problems(path.read_text(encoding="utf-8"), os.getcwd())),
                "no file the build key leaves out is compiled in",
            )
        elif args.command == "watch":
            watch(args.kind)
        else:
            compiled = included_elsewhere(pathlib.Path()) if args.kind == "suite" else []
            return report(
                [*compiled, *(f"{name} was read, and the {args.kind} key leaves it out: see EXCLUDED and CORPUS_TESTS in scripts/ci_reuse.py" for name in read_since_watch(args.kind))],
                f"nothing the {args.kind} key leaves out was read",
            )
    except (Unreadable, OSError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
