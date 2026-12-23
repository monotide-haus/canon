#!/usr/bin/env python3
"""Tests of scripts/retry-transient.sh: which failures are tried again, how often, and what the caller sees."""

from __future__ import annotations

import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "retry-transient.sh"


class RetryTests(unittest.TestCase):
    def call(self, message: str, fail_times: int, status: int = 1) -> tuple[int, int, str]:
        """(exit status, attempts, stdout) of a command that prints `message` on stderr and fails `fail_times` times."""
        with tempfile.TemporaryDirectory() as directory:
            count = pathlib.Path(directory) / "count"
            script = 'echo x >> "$1"; if [ "$(wc -l < "$1")" -le "$2" ]; then echo "$3" >&2; exit "$4"; fi; echo done'
            done = subprocess.run(
                [str(SCRIPT), "bash", "-c", script, "_", str(count), str(fail_times), message, str(status)],
                capture_output=True, text=True, check=False, env={**os.environ, "RETRY_DELAYS": "0 0 0", "RUNNER_TEMP": directory},
            )
            return done.returncode, len(count.read_text(encoding="utf-8").splitlines()), done.stdout

    def test_the_fault_that_stopped_0_61_5_is_tried_again(self) -> None:
        status, attempts, out = self.call('Error: failed to perform "Tag" on destination: sha256:a21854d7: not found', 1)
        self.assertEqual((status, attempts), (0, 2))
        self.assertIn("done", out)

    def test_faults_of_the_other_side_are_tried_again(self) -> None:
        for message in ("unexpected status from HEAD request: 503 Service Unavailable", "toomanyrequests: 429 Too Many Requests", "received unexpected HTTP status: 502 Bad Gateway", "net/http: TLS handshake timeout", "read: connection reset by peer", "response status code 500: internal"):
            self.assertEqual(self.call(message, 2)[:2], (0, 3), message)

    def test_any_other_failure_ends_at_once_with_its_status(self) -> None:
        for message in ("denied: permission_denied: write_package", "unauthorized: 401", "Error: chart metadata is missing", "manifest unknown: not found", "layer sha256:500a is 5030 bytes"):
            self.assertEqual(self.call(message, 9, status=7)[:2], (7, 1), message)

    def test_a_fault_that_stays_fails_after_four_attempts(self) -> None:
        self.assertEqual(self.call("i/o timeout", 99, status=3)[:2], (3, 4))

    def test_no_command_is_a_usage_error(self) -> None:
        self.assertEqual(subprocess.run([str(SCRIPT)], capture_output=True, check=False).returncode, 2)


if __name__ == "__main__":
    unittest.main()
