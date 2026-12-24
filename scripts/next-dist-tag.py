#!/usr/bin/env python3
"""After a stable release, move a package's `next` dist-tag when it still names a version lower than `latest` (#171).

`publish.yml` publishes a prerelease under `--tag next` and a stable version under `latest`. A `next` left on an old
prerelease then points users at something older than the stable line. This step reads `npm view <pkg> dist-tags --json`
and, when `next` exists and is lower than `latest`, runs `npm dist-tag add <pkg>@<version> next`.

    next-dist-tag.py --package @monotide/canon --version 0.50.0 [--dry-run]

A dry run reads and judges and moves nothing. A failed npm lookup fails the step; it is never read as "no `next`". A move
that npm refuses does not: npm takes trusted publishing for `npm publish` alone, so the move needs a token, and by now every
package is out. The step then warns with the command a maintainer runs.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys

SEMVER = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$")


def _key(version: str) -> tuple:
    """Semver precedence key: core numbers, then a release above any prerelease, then the prerelease identifiers."""
    match = SEMVER.match(version)
    if not match:
        raise ValueError(f"not a semver version: {version!r}")
    major, minor, patch, pre = match.groups()
    identifiers = () if pre is None else tuple((0, int(i), "") if i.isdigit() else (1, 0, i) for i in pre.split("."))
    return (int(major), int(minor), int(patch), pre is None, identifiers)


def verdict(latest: str | None, next_tag: str | None) -> str:
    """`lower` when `next` exists and ranks below `latest`; `absent` with no `next` (or no `latest`); else `current`."""
    if not next_tag or not latest:
        return "absent"
    return "lower" if _key(next_tag) < _key(latest) else "current"


def dist_tags(package: str) -> dict[str, str]:
    done = subprocess.run(["npm", "view", package, "dist-tags", "--json"], capture_output=True, text=True)
    if done.returncode != 0:
        raise SystemExit(f"npm view {package} dist-tags failed:\n{done.stdout}{done.stderr}")
    tags = json.loads(done.stdout)
    if not isinstance(tags, dict):
        raise SystemExit(f"npm view {package} dist-tags: not an object: {done.stdout!r}")
    return tags


def summary(line: str) -> None:
    print(line)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args(argv)
    if SEMVER.match(args.version) is None:
        raise SystemExit(f"--version {args.version!r} is not a semver version")
    if "-" in args.version:
        summary(f"{args.package}: {args.version} is a prerelease and publishes under `next`; nothing to move")
        return 0
    tags = dist_tags(args.package)
    state = verdict(tags.get("latest"), tags.get("next"))
    if state != "lower":
        summary(f"{args.package}: next {tags.get('next', 'absent')}, latest {tags.get('latest')}: `next` is kept")
        return 0
    if args.dry_run:
        summary(f"{args.package}: next {tags['next']} is lower than latest {tags['latest']}: a release moves it to {args.version} (dry run: not moved)")
        return 0
    move = ["npm", "dist-tag", "add", f"{args.package}@{args.version}", "next"]
    if subprocess.run(move).returncode != 0:
        summary(f"{args.package}: next still names {tags['next']}, npm refused to move it")
        print(f"::warning title=next was not moved::{args.package}: npm refused the move; log in to npm and run `{' '.join(move)}`")
        return 0
    summary(f"{args.package}: next moved from {tags['next']} to {args.version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
