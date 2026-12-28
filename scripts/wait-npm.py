#!/usr/bin/env python3
"""Wait until npm shows a version of the platform packages, before the launcher that needs them is published (#464).

    wait-npm.py --version 0.70.0 [--dry-run] <package>...

npm answers a publish before the version can be installed, and not in the order of the publishes: the launcher of 0.69.0
was visible 20 seconds before one of its packages, and what was installed in between had no binary. A package is visible
once the document an installer reads names the version and its tarball can be fetched. Every other answer, a 404 of a
package never published before included, means "not yet". After 10 minutes the step fails and the launcher stays
unpublished. A dry run published nothing and waits for nothing.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

INSTALL_DOCUMENT = "application/vnd.npm.install-v1+json"


def _open(url: str, method: str = "GET", accept: str = "*/*"):
    return urllib.request.urlopen(urllib.request.Request(url, method=method, headers={"Accept": accept}), timeout=20)


def not_visible(registry: str, package: str, version: str) -> str | None:
    """Why an installer cannot get `package` at `version` yet; `None` when it can."""
    try:
        with _open(f"{registry}/{urllib.parse.quote(package, safe='@')}", accept=INSTALL_DOCUMENT) as answer:
            found = json.load(answer).get("versions", {}).get(version)
        if found is None:
            return "the version is not listed"
        with _open(found["dist"]["tarball"], method="HEAD"):
            return None
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        return f"{type(error).__name__}: {error}"


def wait(registry: str, packages: list[str], version: str, timeout: float, interval: float) -> dict[str, str]:
    """The packages that are still not visible after `timeout` seconds, each with why."""
    end = time.monotonic() + timeout
    left = dict.fromkeys(packages, "")
    while True:
        for package in list(left):
            why = not_visible(registry, package, version)
            if why is None:
                print(f"{package}@{version} is visible on npm", flush=True)
                del left[package]
            else:
                left[package] = why
        if not left or time.monotonic() >= end:
            return left
        time.sleep(interval)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--registry", default="https://registry.npmjs.org")
    parser.add_argument("--timeout", type=float, default=600)
    parser.add_argument("--interval", type=float, default=5)
    parser.add_argument("packages", nargs="+")
    args = parser.parse_args()
    if args.dry_run:
        print("dry run: nothing was published, nothing to wait for")
        return 0
    left = wait(args.registry, args.packages, args.version, args.timeout, args.interval)
    for package, why in left.items():
        print(f"::error::{package}@{args.version} is not visible on npm ({why})")
    if left:
        print(
            "The launcher is not published. When npm shows them, go on with: gh workflow run publish.yml "
            f"--ref v{args.version} -f recovery=true -f dry_run=false"
        )
    return 1 if left else 0


if __name__ == "__main__":
    sys.exit(main())
