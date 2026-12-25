#!/usr/bin/env python3
"""Tests of scripts/next-dist-tag.py: the verdict on the two versions, and the step's calls with npm faked."""

from __future__ import annotations

import importlib.util
import os
import pathlib
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("next_dist_tag", ROOT / "next-dist-tag.py")
assert SPEC and SPEC.loader
TAG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TAG)


class VerdictTests(unittest.TestCase):
    def test_an_old_prerelease_is_lower(self) -> None:
        self.assertEqual(TAG.verdict("0.49.0", "0.48.0-rc.1"), "lower")

    def test_a_prerelease_of_the_same_core_is_lower_than_its_release(self) -> None:
        self.assertEqual(TAG.verdict("0.50.0", "0.50.0-rc.2"), "lower")

    def test_prerelease_numbers_compare_as_numbers(self) -> None:
        self.assertEqual(TAG.verdict("1.0.0", "1.0.0-rc.9"), "lower")
        self.assertEqual(TAG.verdict("1.0.0-rc.10", "1.0.0-rc.9"), "lower")
        self.assertEqual(TAG.verdict("1.0.0-rc.9", "1.0.0-rc.10"), "current")

    def test_a_next_ahead_of_latest_is_current(self) -> None:
        self.assertEqual(TAG.verdict("0.49.0", "0.50.0-rc.1"), "current")

    def test_equal_versions_are_current(self) -> None:
        self.assertEqual(TAG.verdict("0.49.0", "0.49.0"), "current")

    def test_no_next_is_absent(self) -> None:
        self.assertEqual(TAG.verdict("0.49.0", None), "absent")


class StepTests(unittest.TestCase):
    def run_step(self, tags: str, *extra: str, view_exit: int = 0, add_exit: int = 0, version: str = "0.50.0") -> tuple[int, list[str]]:
        with tempfile.TemporaryDirectory() as directory:
            bin_dir = pathlib.Path(directory)
            log = bin_dir / "calls.log"
            npm = bin_dir / "npm"
            npm.write_text(
                "#!/bin/sh\n"
                f'echo "$@" >> "{log}"\n'
                'if [ "$1" = "view" ]; then\n'
                f"  printf '%s' '{tags}'\n  exit {view_exit}\nfi\nexit {add_exit}\n",
                encoding="utf-8",
            )
            npm.chmod(npm.stat().st_mode | stat.S_IEXEC)
            env = {**os.environ, "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}"}
            env.pop("GITHUB_STEP_SUMMARY", None)
            done = subprocess.run([sys.executable, str(ROOT / "next-dist-tag.py"), "--package", "@monotide/canon", "--version", version, *extra], env=env, capture_output=True, text=True)
            calls = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
            self.output = done.stdout
            return done.returncode, calls

    def test_a_lower_next_is_moved_to_the_release(self) -> None:
        code, calls = self.run_step('{"latest":"0.49.0","next":"0.48.0-rc.1"}')
        self.assertEqual(code, 0)
        self.assertIn("dist-tag add @monotide/canon@0.50.0 next", calls)

    def test_a_refused_move_warns_with_the_command_and_does_not_fail_the_release(self) -> None:
        code, _ = self.run_step('{"latest":"0.49.0","next":"0.48.0-rc.1"}', add_exit=1)
        self.assertEqual(code, 0)
        self.assertIn("::warning", self.output)
        self.assertIn("npm dist-tag add @monotide/canon@0.50.0 next", self.output)
        self.assertNotIn("next moved from", self.output)

    def test_a_dry_run_moves_nothing(self) -> None:
        code, calls = self.run_step('{"latest":"0.49.0","next":"0.48.0-rc.1"}', "--dry-run")
        self.assertEqual(code, 0)
        self.assertFalse([call for call in calls if call.startswith("dist-tag")])

    def test_no_next_adds_nothing(self) -> None:
        code, calls = self.run_step('{"latest":"0.49.0"}')
        self.assertEqual(code, 0)
        self.assertFalse([call for call in calls if call.startswith("dist-tag")])

    def test_a_next_at_or_above_latest_adds_nothing(self) -> None:
        code, calls = self.run_step('{"latest":"0.49.0","next":"0.50.0-rc.1"}')
        self.assertEqual(code, 0)
        self.assertFalse([call for call in calls if call.startswith("dist-tag")])

    def test_a_failed_lookup_fails_the_step(self) -> None:
        code, calls = self.run_step("E404", view_exit=1)
        self.assertNotEqual(code, 0)
        self.assertFalse([call for call in calls if call.startswith("dist-tag")])

    def test_a_prerelease_release_asks_npm_nothing(self) -> None:
        code, calls = self.run_step('{"latest":"0.49.0","next":"0.48.0-rc.1"}', version="0.51.0-rc.1")
        self.assertEqual(code, 0)
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
