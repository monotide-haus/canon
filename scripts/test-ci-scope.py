#!/usr/bin/env python3
"""Tests of scripts/ci-scope.py: affected crate reverse-dependency selection and PR job scoping."""

from __future__ import annotations

import importlib.util
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("ci_scope", ROOT / "ci-scope.py")
assert SPEC and SPEC.loader
SCOPE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SCOPE)

ALL_CRATES = [
    "canon-cli",
    "canon-fmt",
    "canon-gate",
    "canon-ingest",
    "canon-learn",
    "canon-model",
    "canon-plugin",
    "canon-policy",
    "canon-report",
    "canon-server",
    "canon-store",
    "canon-vocab",
]
DIR_TO_CRATE = {f"crates/{name}/": name for name in ALL_CRATES}
REVERSE_DEPS = {
    "canon-model": {
        "canon-store",
        "canon-ingest",
        "canon-gate",
        "canon-policy",
        "canon-learn",
        "canon-report",
        "canon-cli",
        "canon-fmt",
        "canon-plugin",
        "canon-vocab",
        "canon-server",
    },
    "canon-store": {"canon-ingest", "canon-gate", "canon-learn", "canon-report", "canon-cli", "canon-plugin"},
    "canon-ingest": {"canon-learn", "canon-report", "canon-cli"},
    "canon-gate": {"canon-learn", "canon-cli", "canon-vocab"},
    "canon-policy": {"canon-gate", "canon-cli", "canon-vocab"},
    "canon-learn": {"canon-report", "canon-cli"},
    "canon-report": {"canon-cli"},
    "canon-fmt": {"canon-cli"},
    "canon-plugin": {"canon-cli"},
    "canon-vocab": {"canon-cli"},
    "canon-cli": set(),
    "canon-server": set(),
}
CRATE_TESTS = {
    "canon-server": ["dependencies", "server_forgejo"],
    "canon-fmt": ["fixtures_check"],
    "canon-report": ["snapshot"],
}


class ScopeSelectionTests(unittest.TestCase):
    def decide(self, files: list[str] | None) -> dict[str, object]:
        return SCOPE.decide(files, ALL_CRATES, DIR_TO_CRATE, REVERSE_DEPS, CRATE_TESTS)

    def test_leaf_crate_change_selects_only_that_crate_and_its_tests(self) -> None:
        got = self.decide(["crates/canon-server/src/lib.rs"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ["canon-server"])
        self.assertEqual(got["pkg_filter"], "package(canon-server)")
        self.assertEqual(got["changed_tests"], "--test dependencies --test server_forgejo")
        self.assertFalse(got["unit_duckdb"])
        self.assertFalse(got["tests_duckdb"])
        self.assertFalse(got["atip_changed"])
        self.assertFalse(got["launcher_changed"])
        self.assertFalse(got["platformer_changed"])
        self.assertFalse(got["audit_changed"])

    def test_mid_graph_crate_selects_transitive_reverse_dependents(self) -> None:
        got = self.decide(["crates/canon-policy/src/eval.rs"])
        self.assertEqual(
            got["affected_crates"],
            ["canon-cli", "canon-gate", "canon-learn", "canon-policy", "canon-report", "canon-vocab"],
        )
        self.assertIn("package(canon-policy)", str(got["pkg_filter"]))
        self.assertIn("package(canon-cli)", str(got["pkg_filter"]))
        self.assertTrue(got["unit_duckdb"])
        self.assertTrue(got["atip_changed"])

    def test_cli_test_file_change_selects_that_integration_target(self) -> None:
        got = self.decide(["crates/canon-cli/tests/gate.rs"])
        self.assertEqual(got["affected_crates"], ["canon-cli"])
        self.assertEqual(got["pkg_filter"], "package(canon-cli)")
        self.assertTrue(got["atip_changed"])
        self.assertIn("--test gate", str(got["changed_tests"]))
        self.assertIn("--test atip_catalog_contract", str(got["changed_tests"]))

    def test_workspace_file_change_selects_all_crates_with_empty_filter(self) -> None:
        got = self.decide(["Cargo.toml"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertTrue(got["unit_duckdb"])
        self.assertTrue(got["atip_changed"])
        self.assertIn("--test atip_catalog_contract", str(got["changed_tests"]))

    def test_launcher_only_change_skips_rust_and_atip(self) -> None:
        got = self.decide(["packages/cli/src/index.ts"])
        self.assertFalse(got["rust_changed"])
        self.assertEqual(got["affected_crates"], [])
        self.assertFalse(got["atip_changed"])
        self.assertTrue(got["launcher_changed"])
        self.assertFalse(got["dashboard_changed"])
        self.assertFalse(got["platformer_changed"])

    def test_dashboard_change_enables_dashboard_and_launcher(self) -> None:
        got = self.decide(["packages/dashboard/src/App.tsx"])
        self.assertFalse(got["rust_changed"])
        self.assertTrue(got["launcher_changed"])
        self.assertTrue(got["dashboard_changed"])

    def test_platformer_only_change_selects_platformer_and_audit(self) -> None:
        got = self.decide(["examples/platformer/src/main.ts"])
        self.assertFalse(got["rust_changed"])
        self.assertFalse(got["atip_changed"])
        self.assertTrue(got["platformer_changed"])
        self.assertTrue(got["audit_changed"])

    def test_docs_only_change_selects_nothing(self) -> None:
        got = self.decide(["README.md", "docs/design/note.md"])
        self.assertFalse(got["rust_changed"])
        self.assertFalse(got["atip_changed"])
        self.assertFalse(got["launcher_changed"])
        self.assertFalse(got["platformer_changed"])
        self.assertFalse(got["audit_changed"])

    def test_unknown_diff_fails_closed_to_everything(self) -> None:
        got = self.decide(None)
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertTrue(got["atip_changed"])
        self.assertTrue(got["launcher_changed"])
        self.assertTrue(got["dashboard_changed"])
        self.assertTrue(got["platformer_changed"])
        self.assertTrue(got["audit_changed"])

    def test_real_workspace_graph_loads_all_twelve_crates_without_cargo(self) -> None:
        graph = SCOPE.load_workspace_graph(ROOT.parent)
        self.assertIsNotNone(graph)
        assert graph is not None
        crates, dir_to_crate, reverse_deps, crate_tests = graph
        self.assertEqual(crates, ALL_CRATES)
        self.assertIn("crates/canon-cli/", dir_to_crate)
        self.assertIn("canon-cli", reverse_deps["canon-model"])
        self.assertIn("canon-gate", reverse_deps["canon-policy"])
        self.assertIn("dependencies", crate_tests["canon-server"])


if __name__ == "__main__":
    unittest.main()
