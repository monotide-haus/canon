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
        "canon-learn",
        "canon-report",
        "canon-cli",
        "canon-fmt",
        "canon-policy",
        "canon-vocab",
        "canon-plugin",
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
    "canon-server": ["dependencies", "store"],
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
        self.assertEqual(got["changed_tests"], "--test dependencies --test store")
        # one of its tests runs the DuckDB of the image
        self.assertTrue(got["unit_duckdb"])
        self.assertTrue(got["tests_duckdb"])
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
        self.assertTrue(got["tests_duckdb"])

    def test_workspace_file_change_selects_all_crates_with_empty_filter(self) -> None:
        got = self.decide(["Cargo.toml"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertTrue(got["unit_duckdb"])
        self.assertTrue(got["atip_changed"])
        self.assertIn("--test atip_catalog_contract", str(got["changed_tests"]))

    def test_conformance_cases_fail_closed_and_run_conformance_tests(self) -> None:
        got = self.decide(["conformance/cases/gate-clean/expected/1.out"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertIn("--test conformance", str(got["changed_tests"]))
        self.assertIn("--test conformance_schema_validation", str(got["changed_tests"]))

    def test_cli_spec_json_fails_closed_and_runs_cli_spec_tests(self) -> None:
        got = self.decide(["docs/cli/canon.cli.json"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertTrue(got["atip_changed"])
        self.assertIn("--test cli_spec", str(got["changed_tests"]))
        self.assertIn("--test atip_refusal_no_echo", str(got["changed_tests"]))
    def test_canon_skills_fail_closed_and_run_docs_and_guide_tests(self) -> None:
        got = self.decide(["canon/skills/reference/role-planner.md"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertIn("--test docs_generated", str(got["changed_tests"]))
        self.assertIn("--test docs_lint", str(got["changed_tests"]))
        self.assertIn("--test guide", str(got["changed_tests"]))
        self.assertIn("--test secret_scan_repo_docs", str(got["changed_tests"]))

    def test_changelog_and_website_cli_mdx_fail_closed_and_run_docs_generated(self) -> None:
        for path in (
            "CHANGELOG.md",
            "packages/website/src/content/docs/cli.mdx",
            "packages/website/src/content/docs/ko/cli.mdx",
        ):
            with self.subTest(path=path):
                got = self.decide([path])
                self.assertTrue(got["rust_changed"])
                self.assertEqual(got["affected_crates"], ALL_CRATES)
                self.assertEqual(got["pkg_filter"], "")
                self.assertIn("--test docs_generated", str(got["changed_tests"]))

    def test_dot_canon_and_canon_yaml_fail_closed_with_matching_tests(self) -> None:
        got_canon = self.decide([".canon/policy.yaml"])
        self.assertTrue(got_canon["rust_changed"])
        self.assertEqual(got_canon["affected_crates"], ALL_CRATES)
        self.assertIn("--test secret_scan_repo_docs", str(got_canon["changed_tests"]))

        got_yaml = self.decide(["canon.yaml"])
        self.assertTrue(got_yaml["rust_changed"])
        self.assertEqual(got_yaml["affected_crates"], ALL_CRATES)
        self.assertIn("--test canon_yaml_schema", str(got_yaml["changed_tests"]))
        self.assertIn("--test real_canon_yaml", str(got_yaml["changed_tests"]))

    def test_schemas_and_unmapped_files_fail_closed_to_full_workspace(self) -> None:
        for path in ("schemas/record.schema.json", "README.md", "docs/design/note.md", ".gitignore"):
            with self.subTest(path=path):
                got = self.decide([path])
                self.assertTrue(got["rust_changed"])
                self.assertEqual(got["affected_crates"], ALL_CRATES)
                self.assertEqual(got["pkg_filter"], "")

    def test_crate_schemas_map_to_owning_crate_and_reverse_dependents(self) -> None:
        got = self.decide(["crates/canon-model/schemas/approval-relay.schema.json"])
        self.assertTrue(got["rust_changed"])
        self.assertIn("canon-model", got["affected_crates"])
        self.assertIn("canon-cli", got["affected_crates"])

    def test_leaf_crate_plus_unmapped_file_fails_closed_to_full_workspace(self) -> None:
        got = self.decide(["crates/canon-server/src/lib.rs", "conformance/cases/version/case.yaml"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ALL_CRATES)
        self.assertEqual(got["pkg_filter"], "")
        self.assertIn("--test conformance", str(got["changed_tests"]))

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

    def test_website_change_enables_website_and_launcher_and_skips_rust(self) -> None:
        got = self.decide(["packages/website/src/styles/theme.css"])
        self.assertFalse(got["rust_changed"])
        self.assertTrue(got["launcher_changed"])
        self.assertTrue(got["website_changed"])
        self.assertFalse(got["dashboard_changed"])

    def test_what_both_sites_use_runs_the_tests_of_both(self) -> None:
        for path in (
            "packages/website/src/components/press-through.js",
            "packages/dashboard/test/browser.ts",
            "packages/dashboard/test/frames.ts",
        ):
            got = self.decide([path])
            self.assertTrue(got["dashboard_changed"], path)
            self.assertTrue(got["website_changed"], path)

    def test_bun_settings_run_the_dashboard_and_website_tests(self) -> None:
        got = self.decide(["bunfig.toml"])
        self.assertTrue(got["dashboard_changed"])
        self.assertTrue(got["website_changed"])

    def test_platformer_only_change_selects_platformer_and_audit(self) -> None:
        got = self.decide(["examples/platformer/src/main.ts"])
        self.assertFalse(got["rust_changed"])
        self.assertFalse(got["atip_changed"])
        self.assertTrue(got["platformer_changed"])
        self.assertTrue(got["audit_changed"])

    def test_pure_repository_metadata_selects_nothing(self) -> None:
        got = self.decide(["LICENSE", "LICENSE-MIT", ".editorconfig", ".gitattributes"])
        self.assertFalse(got["rust_changed"])
        self.assertEqual(got["affected_crates"], [])
        self.assertFalse(got["atip_changed"])
        self.assertFalse(got["launcher_changed"])
        self.assertFalse(got["platformer_changed"])
        self.assertFalse(got["audit_changed"])

    def test_leaf_crate_plus_pure_metadata_keeps_narrow_selection(self) -> None:
        got = self.decide(["crates/canon-server/src/lib.rs", "LICENSE"])
        self.assertTrue(got["rust_changed"])
        self.assertEqual(got["affected_crates"], ["canon-server"])
        self.assertEqual(got["pkg_filter"], "package(canon-server)")

    def test_a_change_that_can_touch_a_record_kind_runs_the_release_guard(self) -> None:
        for files in (["crates/canon-model/src/lib.rs"], ["Cargo.lock"], None):
            self.assertIn("--test kind_stability", str(self.decide(files)["changed_tests"]), files)
        self.assertNotIn("kind_stability", str(self.decide(["crates/canon-policy/src/eval.rs"])["changed_tests"]))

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
