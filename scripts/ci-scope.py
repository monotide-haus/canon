#!/usr/bin/env python3
"""Select affected Rust crates and PR CI jobs from the pull request diff.

Runs on `pull_request` in `.github/workflows/test.yml` so pull requests run only
the fast checks relevant to the changed files while `push` to `main` and manual
runs execute the full suite (all offline tests, witness, bench-shape, ATIP L2).

The changed files come from `git diff --no-renames --name-only -z <base> HEAD`
using the checked-out merge commit's first parent (the base). The workspace
crate dependency graph is parsed directly from `Cargo.toml` and each member's
`Cargo.toml` with Python's stdlib `tomllib` (no `cargo` / toolchain install
required). Any unreadable diff or manifest fails closed to selecting every
crate and job.

    ci-scope.py [--repo <dir>]
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import tomllib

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

# Crates whose tests invoke the DuckDB CLI.
DUCKDB_CRATES = frozenset({"canon-store", "canon-report"})

# Disjoint non-CLI crate groups so wide PRs compile and test each subset in
# parallel without compiling all 11 crates on every runner.
CRATE_GROUPS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("store-ingest-report", ("canon-store", "canon-ingest", "canon-report")),
    ("policy-gate-learn-vocab", ("canon-policy", "canon-gate", "canon-learn", "canon-vocab")),
    ("model-fmt-plugin-server", ("canon-model", "canon-fmt", "canon-plugin", "canon-server")),
)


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


def load_workspace_graph(repo: pathlib.Path) -> tuple[list[str], dict[str, str], dict[str, set[str]]] | None:
    """Return (all_crates, dir_to_crate, reverse_deps) by reading workspace Cargo.toml files."""
    root_manifest = repo / "Cargo.toml"
    if not root_manifest.is_file():
        return None
    try:
        root_doc = tomllib.loads(root_manifest.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        return None
    members = root_doc.get("workspace", {}).get("members")
    if not isinstance(members, list) or not members:
        return None

    all_crates: list[str] = []
    dir_to_crate: dict[str, str] = {}
    parsed_members: list[tuple[str, dict]] = []
    for rel in members:
        if not isinstance(rel, str):
            continue
        manifest = repo / rel / "Cargo.toml"
        if not manifest.is_file():
            return None
        try:
            doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
        except (OSError, tomllib.TOMLDecodeError):
            return None
        name = doc.get("package", {}).get("name")
        if not isinstance(name, str) or not name:
            return None
        all_crates.append(name)
        dir_to_crate[rel.strip("/") + "/"] = name
        parsed_members.append((name, doc))

    workspace_names = set(all_crates)
    reverse_deps: dict[str, set[str]] = {name: set() for name in workspace_names}
    for name, doc in parsed_members:
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            deps = doc.get(section)
            if not isinstance(deps, dict):
                continue
            for dep_key, dep_val in deps.items():
                dep_name = dep_val.get("package", dep_key) if isinstance(dep_val, dict) else dep_key
                if dep_name in workspace_names and dep_name != name:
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


def _group_non_cli(non_cli: list[str]) -> list[dict[str, object]]:
    """Partition affected non-CLI crates into disjoint build/test groups."""
    if not non_cli:
        return []
    if len(non_cli) <= 3:
        return [
            {
                "name": "affected",
                "flags": " ".join(f"-p {crate}" for crate in non_cli),
                "duckdb": any(crate in DUCKDB_CRATES for crate in non_cli),
            }
        ]
    remaining = set(non_cli)
    groups: list[dict[str, object]] = []
    for group_name, members in CRATE_GROUPS:
        selected = [crate for crate in members if crate in remaining]
        if selected:
            remaining.difference_update(selected)
            groups.append(
                {
                    "name": group_name,
                    "flags": " ".join(f"-p {crate}" for crate in selected),
                    "duckdb": any(crate in DUCKDB_CRATES for crate in selected),
                }
            )
    if remaining:
        extra = sorted(remaining)
        groups.append(
            {
                "name": "extra",
                "flags": " ".join(f"-p {crate}" for crate in extra),
                "duckdb": any(crate in DUCKDB_CRATES for crate in extra),
            }
        )
    return groups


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
    groups = _group_non_cli(non_cli)
    return {
        "rust_changed": bool(affected),
        "affected_crates": affected,
        "non_cli_crates": non_cli,
        "non_cli_flags": " ".join(f"-p {crate}" for crate in non_cli),
        "non_cli_groups": groups,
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
    args = parser.parse_args(argv)
    repo = pathlib.Path(args.repo)
    graph = load_workspace_graph(repo)
    if graph is None:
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
        f"crates={result['affected_crates']} groups={len(result['non_cli_groups'])} atip={result['atip_changed']} "
        f"launcher={result['launcher_changed']} platformer={result['platformer_changed']} audit={result['audit_changed']}"
    )
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as handle:
            handle.write(f"rust_changed={'true' if result['rust_changed'] else 'false'}\n")
            handle.write(f"affected_crates={' '.join(result['affected_crates'])}\n")
            handle.write(f"non_cli_flags={result['non_cli_flags']}\n")
            handle.write(f"non_cli_groups={json.dumps(result['non_cli_groups'], separators=(',', ':'))}\n")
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
