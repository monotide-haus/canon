#!/usr/bin/env python3
"""Select affected Rust crates and PR CI jobs from the pull request diff.

Runs on `pull_request` in `.github/workflows/test.yml` so pull requests run only
the fast checks relevant to the changed files while `push` to `main` and manual
runs execute the full suite (all 3,943 offline tests, witness, bench-shape, and
deep ATIP L2).

Design:
- Parses workspace `Cargo.toml` manifests directly with stdlib `tomllib` (no
  `cargo metadata` invocation, so `scope` does not need a Rust toolchain).
- Maps changed paths under crate directories to their owning crate and expands
  through transitive reverse dependencies across `dependencies`,
  `dev-dependencies`, and `build-dependencies`.
- Fails closed to the full workspace whenever the diff is unavailable, a shared
  workspace/workflow file changes, or any changed file outside crate directories
  is not a pure repository metadata file or dedicated non-Rust package path
  (such as `conformance/cases/**`, `docs/cli/canon.cli.json`, `canon/skills/**`,
  `CHANGELOG.md`, `packages/website/src/content/docs/**`, `.canon/**`,
  `canon.yaml`, `schemas/**`, etc.).
- Keeps PR unit tests on `--workspace --lib` (filtered with `-E` to affected
  crates) so Cargo preserves full workspace feature unification and never
  recompiles external dependencies from the `main` cache.
- Selects targeted integration tests (`--workspace --test <stem>`) for directly
  modified integration test files, focused non-CLI crate changes, ATIP contract
  tests, and non-crate files verified by specific integration targets.
"""

from __future__ import annotations

import argparse
import os
import pathlib
import subprocess
import sys
import tomllib

# Pure repository metadata files that never affect Rust or JS test outcomes.
# Note: `.gitignore` is intentionally excluded because `canon-cli/tests/init.rs`
# reads the repository's `.gitignore`, and `README.md` is excluded because
# `atip_catalog_contract.rs` embeds it.
IGNORED_META_NAMES = frozenset(
    {
        ".gitattributes",
        ".editorconfig",
        ".mailmap",
        "LICENSE",
        "COPYING",
        "NOTICE",
    }
)

# Non-Rust paths covered exclusively by their dedicated JS/Bun jobs and never
# read by Rust tests. `packages/website/` is one too, except its pages under
# `src/content/`, which `docs_generated.rs` and other Rust tests read.
NON_RUST_ONLY_PATHS = (
    "packages/cli/",
    "packages/dashboard/",
    "examples/platformer/",
    "package.json",
    "bun.lock",
    "bunfig.toml",
    ".oxlintrc.json",
    ".oxfmtrc.json",
)

ATIP_EXTRA_PATHS = (
    "tools/atip-check/",
    "crates/canon-cli/tests/atip/",
    "docs/cli/canon.cli.json",
    ".github/workflows/test.yml",
    "scripts/ci-scope.py",
)

LAUNCHER_PATHS = (
    "scripts/design-lint.mjs",
    # The job lints it, beside the packages.
    "examples/platformer/",
    "packages/cli/",
    "packages/dashboard/",
    "packages/website/",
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
    # The script both sites run while two pages cross.
    "packages/website/src/components/press-through.js",
    "scripts/design-lint.mjs",
    "package.json",
    "bun.lock",
    "bunfig.toml",
    ".github/workflows/test.yml",
)

WEBSITE_PATHS = (
    "packages/website/",
    # What the browser tests of both sites read frames with.
    "packages/dashboard/test/browser.ts",
    "packages/dashboard/test/frames.ts",
    "scripts/design-lint.mjs",
    "package.json",
    "bun.lock",
    "bunfig.toml",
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
# The guard of released record kinds (crates/canon-model/tests/kind_stability.rs) holds this tree against every release
# tag: it runs whenever canon-model can have changed, in `rust-pr-tests`, the one pull request job that checks out the tags.
KIND_GUARD = "kind_stability"
# What runs when the change cannot be read.
FALLBACK_TESTS = (*ATIP_CONTRACT_TESTS, KIND_GUARD)

# Non-crate paths verified by specific Rust integration test targets. Touching
# any of these both fails closed to the full workspace unit suite and adds the
# verifying integration target(s) to `rust-pr-tests`.
EXTRA_INTEGRATION_TESTS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("conformance/", ("conformance", "conformance_schema_validation")),
    ("docs/cli/canon.cli.json", ("cli_spec", "atip_refusal_no_echo")),
    ("canon/skills/", ("docs_generated", "docs_lint", "guide", "secret_scan_repo_docs")),
    ("CHANGELOG.md", ("docs_generated",)),
    ("packages/website/src/content/docs/", ("docs_generated",)),
    (".canon/", ("secret_scan_repo_docs",)),
    ("canon.yaml", ("canon_yaml_schema", "real_canon_yaml")),
)

# Crates whose tests invoke the DuckDB CLI.
DUCKDB_CRATES = frozenset({"canon-store", "canon-report", "canon-server"})


def _matches(path: str, entries: tuple[str, ...]) -> bool:
    return any(path.startswith(entry) if entry.endswith("/") else path == entry for entry in entries)


def _is_package_manifest(path: str) -> bool:
    parts = path.split("/")
    return len(parts) == 3 and parts[0] == "packages" and parts[2] == "package.json"


def _is_ignored_meta(path: str) -> bool:
    base = path.rsplit("/", 1)[-1]
    return base in IGNORED_META_NAMES or base.startswith(("LICENSE.", "LICENSE-"))


def _is_non_rust_only(path: str) -> bool:
    if path.startswith("packages/website/"):
        return not path.startswith("packages/website/src/content/")
    return _matches(path, NON_RUST_ONLY_PATHS) or _is_package_manifest(path)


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


def load_workspace_graph(
    repo: pathlib.Path,
) -> tuple[list[str], dict[str, str], dict[str, set[str]], dict[str, list[str]]] | None:
    """Return (all_crates, dir_to_crate, reverse_deps, crate_tests) from workspace Cargo.toml files."""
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
    crate_tests: dict[str, list[str]] = {}
    parsed_members: list[tuple[str, dict]] = []
    for rel in members:
        if not isinstance(rel, str):
            continue
        crate_dir = repo / rel
        manifest = crate_dir / "Cargo.toml"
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
        tests_dir = crate_dir / "tests"
        if tests_dir.is_dir():
            crate_tests[name] = sorted(p.stem for p in tests_dir.glob("*.rs") if p.is_file())
        else:
            crate_tests[name] = []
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
    return sorted(all_crates), dir_to_crate, reverse_deps, crate_tests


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
    crate_tests: dict[str, list[str]] | None = None,
) -> dict[str, object]:
    """Compute PR job scope outputs from changed files and the workspace graph."""
    crate_tests = crate_tests or {}
    if files is None:
        return _format_result(
            all_crates=all_crates,
            affected=list(all_crates),
            changed_tests=list(FALLBACK_TESTS),
            tests_duckdb=False,
            atip_changed=True,
            launcher_changed=True,
            dashboard_changed=True,
            website_changed=True,
            platformer_changed=True,
            audit_changed=True,
        )

    workspace_wide = False
    direct: set[str] = set()
    for path in files:
        matched_crate: str | None = None
        for prefix, crate in dir_to_crate.items():
            if path.startswith(prefix):
                matched_crate = crate
                break
        if matched_crate is not None:
            direct.add(matched_crate)
            continue
        if _is_ignored_meta(path) or _is_non_rust_only(path):
            continue
        # Fail closed: any file outside crate directories, dedicated non-Rust
        # packages, and pure repository metadata may be read by workspace tests.
        workspace_wide = True

    if workspace_wide:
        affected = list(all_crates)
    else:
        affected = expand_reverse_deps(direct, reverse_deps) if direct else []

    cli_affected = "canon-cli" in affected
    selected_tests: set[str] = {KIND_GUARD} if "canon-model" in affected else set()
    tests_duckdb = False

    # Include any directly modified top-level integration test file across crates.
    for path in files:
        for prefix, crate in dir_to_crate.items():
            tests_prefix = f"{prefix}tests/"
            if path.startswith(tests_prefix) and path.endswith(".rs"):
                rest = path[len(tests_prefix) :]
                if "/" not in rest:
                    selected_tests.add(rest[:-3])
                    if crate in DUCKDB_CRATES:
                        tests_duckdb = True
                break
        for pattern, targets in EXTRA_INTEGRATION_TESTS:
            if path.startswith(pattern) if pattern.endswith("/") else path == pattern:
                selected_tests.update(targets)

    # For focused non-CLI crate changes (1-3 non-CLI crates), also run their
    # integration test targets using `--workspace --test <stem>` (preserves full
    # workspace feature unification so zero external dependencies recompile).
    non_cli_affected = [c for c in affected if c != "canon-cli"]
    if not workspace_wide and 1 <= len(non_cli_affected) <= 3:
        for crate in non_cli_affected:
            targets = crate_tests.get(crate, [])
            if targets:
                selected_tests.update(targets)
                if crate in DUCKDB_CRATES:
                    tests_duckdb = True

    atip_changed = cli_affected or any(_matches(path, ATIP_EXTRA_PATHS) for path in files)
    if atip_changed and cli_affected:
        selected_tests.update(ATIP_CONTRACT_TESTS)
    # canon-cli integration tests run every leaf command (schema_examples,
    # write_refusal_idempotency), and `canon report` needs the duckdb binary.
    if cli_affected and selected_tests:
        tests_duckdb = True

    launcher_changed = any(_matches(path, LAUNCHER_PATHS) or _is_package_manifest(path) for path in files)
    dashboard_changed = any(_matches(path, DASHBOARD_PATHS) for path in files)
    website_changed = any(_matches(path, WEBSITE_PATHS) for path in files)
    platformer_changed = any(_matches(path, PLATFORMER_PATHS) for path in files)
    audit_changed = any(_matches(path, AUDIT_PATHS) or _is_package_manifest(path) for path in files)

    return _format_result(
        all_crates=all_crates,
        affected=affected,
        changed_tests=sorted(selected_tests),
        tests_duckdb=tests_duckdb,
        atip_changed=atip_changed,
        launcher_changed=launcher_changed,
        dashboard_changed=dashboard_changed,
        website_changed=website_changed,
        platformer_changed=platformer_changed,
        audit_changed=audit_changed,
    )


def _format_result(
    *,
    all_crates: list[str],
    affected: list[str],
    changed_tests: list[str],
    tests_duckdb: bool,
    atip_changed: bool,
    launcher_changed: bool,
    dashboard_changed: bool,
    website_changed: bool,
    platformer_changed: bool,
    audit_changed: bool,
) -> dict[str, object]:
    if not affected or set(affected) == set(all_crates):
        pkg_filter = ""
    else:
        pkg_filter = " | ".join(f"package({crate})" for crate in affected)
    return {
        "rust_changed": bool(affected),
        "affected_crates": affected,
        "pkg_filter": pkg_filter,
        "unit_duckdb": any(crate in DUCKDB_CRATES for crate in affected),
        "changed_tests": " ".join(f"--test {stem}" for stem in changed_tests),
        "tests_duckdb": tests_duckdb,
        "atip_changed": atip_changed,
        "launcher_changed": launcher_changed,
        "dashboard_changed": dashboard_changed,
        "website_changed": website_changed,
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
        result = _format_result(
            all_crates=[],
            affected=["workspace"],
            changed_tests=list(FALLBACK_TESTS),
            tests_duckdb=False,
            atip_changed=True,
            launcher_changed=True,
            dashboard_changed=True,
            website_changed=True,
            platformer_changed=True,
            audit_changed=True,
        )
        result["pkg_filter"] = ""
    else:
        all_crates, dir_to_crate, reverse_deps, crate_tests = graph
        files = changed_files(repo)
        result = decide(files, all_crates, dir_to_crate, reverse_deps, crate_tests)

    print(
        f"scope: rust_changed={result['rust_changed']} "
        f"affected={result['affected_crates']} "
        f"pkg_filter={result['pkg_filter']!r} "
        f"unit_duckdb={result['unit_duckdb']} "
        f"changed_tests={result['changed_tests']!r} "
        f"atip={result['atip_changed']} launcher={result['launcher_changed']} "
        f"dashboard={result['dashboard_changed']} website={result['website_changed']} platformer={result['platformer_changed']} "
        f"audit={result['audit_changed']}"
    )

    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as handle:
            handle.write(f"rust_changed={'true' if result['rust_changed'] else 'false'}\n")
            handle.write(f"affected_crates={' '.join(result['affected_crates'])}\n")
            handle.write(f"pkg_filter={result['pkg_filter']}\n")
            handle.write(f"unit_duckdb={'true' if result['unit_duckdb'] else 'false'}\n")
            handle.write(f"changed_tests={result['changed_tests']}\n")
            handle.write(f"tests_duckdb={'true' if result['tests_duckdb'] else 'false'}\n")
            handle.write(f"atip_changed={'true' if result['atip_changed'] else 'false'}\n")
            handle.write(f"launcher_changed={'true' if result['launcher_changed'] else 'false'}\n")
            handle.write(f"dashboard_changed={'true' if result['dashboard_changed'] else 'false'}\n")
            handle.write(f"website_changed={'true' if result['website_changed'] else 'false'}\n")
            handle.write(f"platformer_changed={'true' if result['platformer_changed'] else 'false'}\n")
            handle.write(f"audit_changed={'true' if result['audit_changed'] else 'false'}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
