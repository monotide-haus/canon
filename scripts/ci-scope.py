#!/usr/bin/env python3
"""Select affected Rust crates and PR CI jobs from the pull request diff.

Runs on `pull_request` in `.github/workflows/test.yml` so pull requests run only
the fast checks relevant to the changed files while `push` to `main` and manual
runs execute the full suite (all offline tests, witness, bench-shape, ATIP L2).

The changed files come from `git diff --no-renames --name-only -z <base> HEAD`
using the checked-out merge commit's first parent (the base). The workspace
crate dependency graph comes from `cargo metadata --no-deps --format-version 1`.
Any unreadable diff or metadata fails closed to selecting every crate and job.

    ci-scope.py [--repo <dir>] [--cargo cargo]
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys

# Files that affect every workspace crate when touched.
RUST_WORKSPACE_FILES = (
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "clippy.toml",
    "deny.toml",
    "mise.toml",
    ".github/workflows/test.yml",
    "scripts/check_visibility.sh",
    "scripts/check_git_boundary.py",
    "scripts/ci-scope.py",
)
RUST_WORKSPACE_DIRS = (
    ".github/actions/setup-rust/",
)

ATIP_EXTRA_PATHS = (
    "tools/atip-check/",
    "crates/canon-cli/tests/atip/",
    ".github/workflows/test.yml",
    "scripts/ci-scope.py",
)

LAUNCHER_PATHS = (
    "packages/cli/",
    "packages/dashboard/",
    "package.json",
    "bun.lock",
    "bunfig.toml",
    ".oxlintrc.json",
    ".oxfmtrc.json",
    ".github/workflows/test.yml",
    "scripts/ci-scope.py",
)

DASHBOARD_PATHS = (
    "packages/dashboard/",
    "package.json",
    "bun.lock",
    ".github/workflows/test.yml",
)

PLATFORMER_PATHS = (
    "examples/platformer/",
    ".github/workflows/test.yml",
)

AUDIT_PATHS = (
    "bun.lock",
    "package.json",
    "examples/platformer/",
    "tools/atip-check/",
    ".github/workflows/test.yml",
)

# Contract tests that assert `.github/workflows/test.yml` and the ATIP fixture agree.
ATIP_CONTRACT_TESTS = ("atip_catalog_contract", "atip_batch_element_refusal")


def _matches(path: str, entries: tuple[str, ...]) -> bool:
    return any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in entries)


def _is_package_manifest(path: str) -> bool:
    parts = path.split("/")
    return len(parts) == 3 and parts[0] == "packages" and parts[2] == "package.json"


def changed_files(repo: pathlib.Path) -> list[str] | None:
    """Changed paths on a PR merge commit against its base, or None if unavailable."""
    try:
        parents = subprocess.run(
            ["git", "rev-list", "--parents", "-n", "1", "HEAD"],
            cwd=repo,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.split()
        if len(parents) < 3:
            return None
        diff = subprocess.run(
            ["git", "diff", "--no-renames", "--name-only", "-z", parents[1], "HEAD"],
            cwd=repo,
            capture_output=True,
            check=True,
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        return None
    return [name.decode("utf-8", "surrogateescape") for name in diff.split(b"\0") if name]


def load_workspace_graph(repo: pathlib.Path, cargo: str = "cargo") -> tuple[list[str], dict[str, str], dict[str, set[str]]] | None:
    """Return (all_crates, dir_to_crate, reverse_deps) from `cargo metadata`, or None on error."""
    try:
        out = subprocess.run(
            [cargo, "metadata", "--no-deps", "--format-version", "1"],
            cwd=repo,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
        meta = json.loads(out)
    except (OSError, subprocess.CalledProcessError, json.JSONDecodeError):
        return None
    packages = meta.get("packages")
    if not isinstance(packages, list) or not packages:
        return None
    repo_resolved = repo.resolve()
    all_crates: list[str] = []
    dir_to_crate: dict[str, str] = {}
    workspace_names: set[str] = set()
    for pkg in packages:
        name = pkg.get("name")
        manifest = pkg.get("manifest_path")
        if not isinstance(name, str) or not isinstance(manifest, str):
            continue
        all_crates.append(name)
        workspace_names.add(name)
        try:
            rel_dir = pathlib.Path(manifest).resolve().parent.relative_to(repo_resolved).as_posix()
        except ValueError:
            rel_dir = f"crates/{name}"
        dir_to_crate[rel_dir.rstrip("/") + "/"] = name
    reverse_deps: dict[str, set[str]] = {name: set() for name in workspace_names}
    for pkg in packages:
        name = pkg.get("name")
        if name not in workspace_names:
            continue
        for dep in pkg.get("dependencies", []):
            dep_name = dep.get("name")
            if isinstance(dep_name, str) and dep_name in workspace_names:
                reverse_deps[dep_name].add(name)
    return sorted(all_crates), dir_to_crate, reverse_deps


def expand_reverse_deps(seeds: set[str], reverse_deps: dict[str, set[str]]) -> list[str]:
    """Transitive closure of `seeds` through `reverse_deps`, sorted."""
    visited = set(seeds)
    stack = list(seeds)
    while stack:
        current = stack.pop()
        for dependent in reverse_deps.get(current, ()):
            if dependent not in visited:
                visited.add(dependent)
                stack.append(dependent)
    return sorted(visited)


def decide(
    files: list[str] | None,
    all_crates: list[str],
    dir_to_crate: dict[str, str],
    reverse_deps: dict[str, set[str]],
) -> dict[str, object]:
    """Compute PR job scope outputs from changed files and the workspace graph."""
    if files is None:
        affected = list(all_crates)
        non_cli = [c for c in affected if c != "canon-cli"]
        cli_tests = list(ATIP_CONTRACT_TESTS)
        return _format_result(
            affected=affected,
            non_cli=non_cli,
            cli_tests=cli_tests,
            atip_changed=True,
            launcher_changed=True,
            dashboard_changed=True,
            platformer_changed=True,
            audit_changed=True,
        )

    workspace_wide = any(
        path in RUST_WORKSPACE_FILES or _matches(path, RUST_WORKSPACE_DIRS)
        for path in files
    )
    if workspace_wide:
        affected = list(all_crates)
    else:
        direct: set[str] = set()
        for path in files:
            for prefix, crate in dir_to_crate.items():
                if path.startswith(prefix):
                    direct.add(crate)
                    break
        affected = expand_reverse_deps(direct, reverse_deps) if direct else []

    non_cli = [c for c in affected if c != "canon-cli"]
    cli_affected = "canon-cli" in affected

    cli_tests_set: set[str] = set()
    for path in files:
        # Top-level integration test target: crates/canon-cli/tests/<stem>.rs
        if path.startswith("crates/canon-cli/tests/") and path.endswith(".rs"):
            rest = path[len("crates/canon-cli/tests/") :]
            if "/" not in rest:
                cli_tests_set.add(rest[:-3])

    atip_changed = cli_affected or any(_matches(path, ATIP_EXTRA_PATHS) for path in files)
    if atip_changed and cli_affected:
        cli_tests_set.update(ATIP_CONTRACT_TESTS)

    launcher_changed = any(_matches(path, LAUNCHER_PATHS) or _is_package_manifest(path) for path in files)
    dashboard_changed = any(_matches(path, DASHBOARD_PATHS) for path in files)
    platformer_changed = any(_matches(path, PLATFORMER_PATHS) for path in files)
    audit_changed = any(_matches(path, AUDIT_PATHS) or _is_package_manifest(path) for path in files)

    return _format_result(
        affected=affected,
        non_cli=non_cli,
        cli_tests=sorted(cli_tests_set),
        atip_changed=atip_changed,
        launcher_changed=launcher_changed,
        dashboard_changed=dashboard_changed,
        platformer_changed=platformer_changed,
        audit_changed=audit_changed,
    )


def _format_result(
    *,
    affected: list[str],
    non_cli: list[str],
    cli_tests: list[str],
    atip_changed: bool,
    launcher_changed: bool,
    dashboard_changed: bool,
    platformer_changed: bool,
    audit_changed: bool,
) -> dict[str, object]:
    shard_count = 2 if len(non_cli) > 3 else 1
    return {
        "rust_changed": bool(affected),
        "affected_crates": affected,
        "non_cli_crates": non_cli,
        "non_cli_flags": " ".join(f"-p {crate}" for crate in non_cli),
        "non_cli_shards": list(range(1, shard_count + 1)),
        "non_cli_shard_count": shard_count,
        "cli_affected": "canon-cli" in affected,
        "cli_changed_tests": " ".join(f"--test {stem}" for stem in cli_tests),
        "atip_changed": atip_changed,
        "launcher_changed": launcher_changed,
        "dashboard_changed": dashboard_changed,
        "platformer_changed": platformer_changed,
        "audit_changed": audit_changed,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Select affected crates and PR jobs from the pull request diff.")
    parser.add_argument("--repo", default=".", help="the checked-out repository")
    parser.add_argument("--cargo", default="cargo", help="the cargo binary")
    args = parser.parse_args(argv)
    repo = pathlib.Path(args.repo)
    graph = load_workspace_graph(repo, args.cargo)
    if graph is None:
        # Fail closed if cargo metadata cannot be read.
        all_crates = sorted(
            p.name for p in (repo / "crates").iterdir() if p.is_dir() and (p / "Cargo.toml").is_file()
        ) if (repo / "crates").is_dir() else []
        result = decide(None, all_crates, {}, {})
        files: list[str] | None = None
    else:
        all_crates, dir_to_crate, reverse_deps = graph
        files = changed_files(repo)
        result = decide(files, all_crates, dir_to_crate, reverse_deps)

    print(
        f"ci-scope: {'changed files unknown' if files is None else f'{len(files)} changed files'} -> "
        f"crates={result['affected_crates']} atip={result['atip_changed']} "
        f"launcher={result['launcher_changed']} platformer={result['platformer_changed']} audit={result['audit_changed']}"
    )
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as handle:
            handle.write(f"rust_changed={'true' if result['rust_changed'] else 'false'}\n")
            handle.write(f"affected_crates={' '.join(result['affected_crates'])}\n")
            handle.write(f"non_cli_flags={result['non_cli_flags']}\n")
            handle.write(f"non_cli_shards={json.dumps(result['non_cli_shards'], separators=(',', ':'))}\n")
            handle.write(f"non_cli_shard_count={result['non_cli_shard_count']}\n")
            handle.write(f"cli_affected={'true' if result['cli_affected'] else 'false'}\n")
            handle.write(f"cli_changed_tests={result['cli_changed_tests']}\n")
            handle.write(f"atip_changed={'true' if result['atip_changed'] else 'false'}\n")
            handle.write(f"launcher_changed={'true' if result['launcher_changed'] else 'false'}\n")
            handle.write(f"dashboard_changed={'true' if result['dashboard_changed'] else 'false'}\n")
            handle.write(f"platformer_changed={'true' if result['platformer_changed'] else 'false'}\n")
            handle.write(f"audit_changed={'true' if result['audit_changed'] else 'false'}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
