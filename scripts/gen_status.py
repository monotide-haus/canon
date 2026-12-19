#!/usr/bin/env python3
"""Deterministic generator and drift checker for spec/status.json (schemaVersion 3)."""

from __future__ import annotations

import argparse
import datetime
import json
import os
import pathlib
import re
import subprocess
import sys

ISO_TS_RE = re.compile(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})")


def run_cmd(argv: list[str], cwd: pathlib.Path) -> str:
    done = subprocess.run(argv, cwd=cwd, capture_output=True, text=True)
    if done.returncode != 0:
        raise RuntimeError(
            f"command failed ({done.returncode}): {' '.join(argv)}\nstdout: {done.stdout}\nstderr: {done.stderr}"
        )
    return done.stdout


def to_utc_z(ts: str) -> str:
    dt = datetime.datetime.fromisoformat(ts.replace("Z", "+00:00"))
    return dt.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def latest_non_status_commit(repo: pathlib.Path) -> tuple[str, str]:
    out = run_cmd(
        [
            "git",
            "log",
            "-1",
            "--format=%H%n%cI",
            "--",
            ".",
            ":!spec/status.json",
            ":!spec/STATUS.md",
            ":!spec/INDEX.md",
            ":!spec/CHANGES.md",
            ":!spec/REGISTRY.md",
        ],
        cwd=repo,
    ).strip()
    lines = out.splitlines()
    if len(lines) < 2:
        raise RuntimeError(f"unexpected git log output: {out!r}")
    return lines[0].strip(), to_utc_z(lines[1].strip())


def extract_approved_at(brief_entry: dict) -> str | None:
    if brief_entry.get("status") != "approved":
        return None
    approval = brief_entry.get("approval")
    if isinstance(approval, str):
        m = ISO_TS_RE.search(approval)
        if m:
            return to_utc_z(m.group(0))
    return None


def collect_canon_subjects(repo: pathlib.Path, canon_bin: str) -> list[dict]:
    raw = run_cmd([canon_bin, "status", "--repo", str(repo), "--json"], cwd=repo)
    envelope = json.loads(raw)
    data = envelope.get("data")
    if not isinstance(data, dict) or not isinstance(data.get("subjects"), list):
        raise RuntimeError("unexpected `canon status --json` envelope")
    subjects = []
    for subj in data["subjects"]:
        status = subj.get("status")
        if status == "retired":
            continue
        changes = []
        for brief in subj.get("briefs") or []:
            change_slug = brief.get("change")
            if not isinstance(change_slug, str) or not change_slug:
                continue
            changes.append(
                {
                    "change": change_slug,
                    "brief": brief.get("brief") if isinstance(brief.get("brief"), str) else None,
                    "ticket": None,
                    "approvedAt": extract_approved_at(brief),
                }
            )
        subjects.append(
            {
                "id": subj["id"],
                "status": status,
                "scenarios": int(subj.get("scenarios", 0)),
                "evidenced": int(subj.get("evidenced", 0)),
                "reviewed": int(subj.get("reviewed", 0)),
                "divergent": int(subj.get("divergent", 0)),
                "openBlockers": int(subj.get("openBlockers", 0)),
                "changes": changes,
            }
        )
    subjects.sort(key=lambda s: s["id"])
    return subjects


def collect_workspace_layers(repo: pathlib.Path) -> list[dict]:
    layers: list[dict] = []
    crates_dir = repo / "crates"
    if crates_dir.is_dir():
        crates = sorted(
            p.name for p in crates_dir.iterdir() if p.is_dir() and (p / "Cargo.toml").is_file()
        )
        layers.append(
            {
                "id": "crates",
                "title": "Rust workspace crates",
                "denominators": [{"label": "crates", "num": len(crates), "den": len(crates)}],
                "rows": [
                    {"kind": "crate", "id": name, "title": name, "status": "passed"}
                    for name in crates
                ],
            }
        )
    packages_dir = repo / "packages"
    if packages_dir.is_dir():
        packages = sorted(
            p.name for p in packages_dir.iterdir() if p.is_dir() and (p / "package.json").is_file()
        )
        layers.append(
            {
                "id": "packages",
                "title": "Distribution packages",
                "denominators": [{"label": "packages", "num": len(packages), "den": len(packages)}],
                "rows": [
                    {"kind": "package", "id": name, "title": name, "status": "passed"}
                    for name in packages
                ],
            }
        )
    return layers


def build_status(repo: pathlib.Path, canon_bin: str) -> dict:
    commit, generated_at = latest_non_status_commit(repo)
    return {
        "schemaVersion": 3,
        "generatedAt": generated_at,
        "commit": commit,
        "generatedBy": {"name": "canon-gen-status", "version": "1.0.0"},
        "canon": {"subjects": collect_canon_subjects(repo, canon_bin)},
        "repository": {
            "layers": collect_workspace_layers(repo),
            "open": [],
        },
    }


def is_synthetic_ci_checkout(repo: pathlib.Path) -> bool:
    shallow = subprocess.run(
        ["git", "rev-parse", "--is-shallow-repository"],
        cwd=repo,
        capture_output=True,
        text=True,
    )
    if shallow.returncode == 0 and shallow.stdout.strip() == "true":
        return True
    merge_parent = subprocess.run(
        ["git", "rev-parse", "--verify", "-q", "HEAD^2"],
        cwd=repo,
        capture_output=True,
        text=True,
    )
    return merge_parent.returncode == 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate or check spec/status.json (schemaVersion 3)")
    parser.add_argument("--repo", default=".", help="Repository root path")
    parser.add_argument("--canon", default=os.environ.get("CANON_BIN", "canon"), help="Path to canon binary")
    parser.add_argument("--check", action="store_true", help="Fail if spec/status.json differs from generated output")
    args = parser.parse_args()

    repo = pathlib.Path(args.repo).resolve()
    target = repo / "spec" / "status.json"
    expected_doc = build_status(repo, args.canon)
    rendered = json.dumps(expected_doc, indent=2) + "\n"

    if args.check:
        if not target.is_file():
            sys.stderr.write(f"missing {target}\n")
            return 1
        current = target.read_text(encoding="utf-8")
        if is_synthetic_ci_checkout(repo):
            try:
                actual_doc = json.loads(current)
            except json.JSONDecodeError as exc:
                sys.stderr.write(f"invalid JSON in {target}: {exc}\n")
                return 1
            for key in ("schemaVersion", "generatedBy", "canon", "repository"):
                if actual_doc.get(key) != expected_doc.get(key):
                    sys.stderr.write(
                        f"spec/status.json `{key}` drifted; run `python3 scripts/gen_status.py`\n"
                    )
                    return 1
            return 0
        if current != rendered:
            sys.stderr.write("spec/status.json is out of date; run `python3 scripts/gen_status.py`\n")
            return 1
        return 0

    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(rendered, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
