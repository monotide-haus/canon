#!/usr/bin/env python3
"""Tests of scripts/wait-npm.py against a registry on loopback."""

from __future__ import annotations

import http.server
import json
import pathlib
import subprocess
import sys
import threading
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "wait-npm.py"
ONE, TWO = "@monotide/canon-core-linux-x64", "@monotide/canon-core-darwin-arm64"


class Registry:
    """Lists 1.0.0 of a package from its `listed`-th document read on, and gives its tarball from the `fetched`-th try on."""

    def __init__(self, listed: dict[str, int], fetched: dict[str, int] | None = None) -> None:
        self.reads: dict[str, int] = {}
        self.order: list[str] = []
        registry = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_: object) -> None:
                pass

            def answer(self, status: int, body: bytes = b"") -> None:
                self.send_response(status)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                if self.command != "HEAD":
                    self.wfile.write(body)

            def count(self, key: str) -> int:
                registry.order.append(key)
                registry.reads[key] = registry.reads.get(key, 0) + 1
                return registry.reads[key]

            def do_GET(self) -> None:
                package = self.path[1:].replace("%2F", "/")
                if package not in listed:
                    return self.answer(404)
                versions = {"0.9.0": {}}
                if self.count(package) >= listed[package]:
                    versions["1.0.0"] = {"dist": {"tarball": f"{registry.url}/tar/{package}"}}
                self.answer(200, json.dumps({"versions": versions}).encode())

            def do_HEAD(self) -> None:
                package = self.path.removeprefix("/tar/")
                self.answer(200 if self.count(f"tar {package}") >= (fetched or {}).get(package, 1) else 404)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def wait(self, *packages: str, timeout: str = "30", extra: tuple[str, ...] = ()) -> subprocess.CompletedProcess[str]:
        try:
            return subprocess.run(
                [sys.executable, str(SCRIPT), "--version", "1.0.0", "--registry", self.url, "--timeout", timeout, "--interval", "0.02", *extra, *packages],
                capture_output=True, text=True, timeout=60,
            )
        finally:
            self.server.shutdown()
            self.server.server_close()


class WaitTests(unittest.TestCase):
    def test_atip_release050_21_it_ends_only_when_the_last_package_can_be_installed(self) -> None:
        registry = Registry({ONE: 1, TWO: 3}, {TWO: 2})
        done = registry.wait(ONE, TWO)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual(registry.reads, {ONE: 1, f"tar {ONE}": 1, TWO: 4, f"tar {TWO}": 2})
        self.assertEqual(registry.order[-1], f"tar {TWO}")

    def test_atip_release050_22_a_package_that_never_shows_fails_and_is_named(self) -> None:
        for registry in (Registry({ONE: 1}), Registry({ONE: 1, TWO: 10**9}), Registry({ONE: 1, TWO: 1}, {TWO: 10**9})):
            done = registry.wait(ONE, TWO, timeout="0.2")
            self.assertEqual(done.returncode, 1, done.stdout)
            self.assertIn(f"::error::{TWO}@1.0.0 is not visible on npm", done.stdout)
            self.assertNotIn(f"::error::{ONE}", done.stdout)
            self.assertIn("recovery=true", done.stdout)

    def test_a_dry_run_asks_nothing(self) -> None:
        registry = Registry({})
        self.assertEqual(registry.wait(ONE, extra=("--dry-run",)).returncode, 0)
        self.assertEqual(registry.order, [])


if __name__ == "__main__":
    unittest.main()
