#!/usr/bin/env python3
"""Tests of scripts/pr-aggregate.py: the verdict on the runs of a pull request (no call is made)."""

from __future__ import annotations

import importlib.util
import pathlib
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("pr_aggregate", ROOT / "pr-aggregate.py")
assert SPEC and SPEC.loader
AGG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(AGG)

PATHS = AGG.filter_paths((ROOT.parent / ".github" / "workflows" / "test.yml").read_text(encoding="utf-8"))


def run(name: str, status: str = "completed", conclusion: str | None = "success", id: int = 1) -> dict:
    return {"name": name, "status": status, "conclusion": conclusion, "id": id}


class FilterTests(unittest.TestCase):
    def test_the_paths_come_from_test_yml(self) -> None:
        self.assertIn("crates/**", PATHS)
        self.assertIn("Cargo.lock", PATHS)

    def test_a_rust_file_is_in_the_filter_and_a_doc_is_not(self) -> None:
        self.assertTrue(AGG.touches_filter(["crates/canon-cli/src/main.rs"], PATHS))
        self.assertFalse(AGG.touches_filter(["README.md", "docs/page.md"], PATHS))


class VerdictTests(unittest.TestCase):
    RUST = ["crates/canon-cli/src/main.rs"]
    DOCS = ["README.md"]

    def test_a_green_test_passes(self) -> None:
        self.assertEqual(AGG.verdict([run("Test")], self.RUST, PATHS)[0], "pass")

    def test_no_test_run_outside_the_filter_passes(self) -> None:
        self.assertEqual(AGG.verdict([], self.DOCS, PATHS)[0], "pass")

    def test_a_skipped_test_is_green(self) -> None:
        self.assertEqual(AGG.verdict([run("Test", conclusion="skipped")], self.DOCS, PATHS)[0], "pass")

    def test_a_failed_or_cancelled_test_fails(self) -> None:
        for conclusion in ("failure", "cancelled"):
            self.assertEqual(AGG.verdict([run("Test", conclusion=conclusion)], self.RUST, PATHS)[0], "fail", conclusion)

    def test_a_run_in_progress_waits(self) -> None:
        runs = [run("Test", status="in_progress", conclusion=None)]
        self.assertEqual(AGG.verdict(runs, self.RUST, PATHS), ("wait", "running:Test"))

    def test_a_filtered_in_change_with_no_test_run_yet_waits(self) -> None:
        self.assertEqual(AGG.verdict([], self.RUST, PATHS), ("wait", "missing:Test"))

    def test_the_runs_of_other_workflows_neither_pass_nor_fail_it(self) -> None:
        guard = run("PR Guard", status="in_progress", conclusion=None, id=9)
        self.assertEqual(AGG.verdict([guard, run("Test")], self.RUST, PATHS)[0], "pass")
        self.assertEqual(AGG.verdict([run("PR Guard")], self.RUST, PATHS), ("wait", "missing:Test"))

    def test_a_rerun_replaces_the_failed_run_it_follows(self) -> None:
        runs = [run("Test", id=2), run("Test", conclusion="failure", id=1)]
        self.assertEqual(AGG.verdict(runs, self.RUST, PATHS)[0], "pass")

    def test_a_test_run_outside_the_filter_still_counts_when_it_exists(self) -> None:
        self.assertEqual(AGG.verdict([run("Test", conclusion="failure")], self.DOCS, PATHS)[0], "fail")


if __name__ == "__main__":
    unittest.main()
