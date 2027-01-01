#!/usr/bin/env python3
"""Cross-workflow release-safety / drift checker.

Adapted from the vendored upstream release pipeline's own cross-workflow
safety checker (recommended action #1) and RE-DERIVED against canon's own
two-workflow layout: canon inherits the upstream project's exact "two YAML
matrices that must stay
identical, with no native cross-file consistency check" risk the moment
`.github/workflows/build-native.yml` (test matrix) and `publish.yml`
(release matrix) both declare a per-target `matrix.settings` table.

This script fails CI the instant the build matrix (or its env, or a
platform package's `package.json` name, or `@monotide/canon`'s
`optionalDependencies` set) drifts from the others, or publish.yml stops
fetching exactly what build-native.yml uploads — closing the drift
hole BEFORE a broken release rather than discovering it via a failed publish.

It also performs deterministic supply-chain checks over tracked textual release
surfaces, excluding binary assets and fixture artifacts. External GitHub
Actions MUST be pinned to full commit SHAs; downloaded executables MUST
have a nearby SHA-256 verification before
extraction or execution; Compose images MUST use digest references; and
dependency installs MUST use a lockfile-safe mode. Local actions/workflows
and human-readable version comments remain allowed.

Dependency-free by design (stdlib `argparse`/`json`/`re`/`sys`/`pathlib`
only — no PyYAML, no `yq`), so it runs as the FIRST step of both workflows
on a bare runner. YAML matrix rows are extracted with an
indentation-aware line scanner (the upstream project's own no-PyYAML
approach), not a full parser: it only needs the handful of scalar fields
each `settings:` row carries.

Run `python3 scripts/check-release-workflow-safety.py --help` for the
complete list of checks. The fixture-only supply-chain API is intentionally
small (`supply_chain_errors`) so its reject/accept shapes can be tested
without a Git checkout or network access.

It also requires every `npm publish` step of publish.yml to split prereleases
from stable versions: a hyphenated version (`0.35.0-rc.1`) publishes with
`--tag next`, never `latest`, and a stable version keeps the plain command
(`prerelease_publish_errors`).

Coverage note (the upstream lesson): a
drift checker only guards what it is told to compare. This one compares
the build/publish matrices, the shared `CARGO_*` env, and the package
manifests (Bun version lives in root `package.json` `packageManager`,
read by `setup-bun` via `bun-version-file: package.json`).
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUILD_WF = ROOT / ".github/workflows/build-native.yml"
PUBLISH_WF = ROOT / ".github/workflows/publish.yml"

# The env vars build-native.yml MUST declare: the flags the release binary is built under, and the macOS
# deployment target (the binary's `minos`, checked by check-release-binary.py). publish.yml compiles nothing and
# declares none of them.
REQUIRED_ENV = ("CARGO_TERM_COLOR", "CARGO_INCREMENTAL", "MACOSX_DEPLOYMENT_TARGET")

MACOS_DEPLOYMENT_TARGET = "15.0"

# The only runner labels a release job may use: a pinned image, its label written down, never `-latest`
# (macOS arm64 is `macos-15`: `macos-26` was not assigned a runner in the 0.43 dry runs).
ALLOWED_RUNNERS = ("macos-15", "ubuntu-26.04", "ubuntu-26.04-arm", "windows-2025")

# publish.yml compiles nothing: see `no_compile_errors` (the build rules above are build-native.yml's alone).


def read(path: pathlib.Path) -> str:
    if not path.is_file():
        fail(f"missing workflow file: {path.relative_to(ROOT)}")
    return path.read_text(encoding="utf-8")


def top_level_env(text: str) -> dict[str, str]:
    """The top-level `env:` block's key: value pairs (2-space indent)."""
    out: dict[str, str] = {}
    lines = text.splitlines()
    in_env = False
    for line in lines:
        if line.rstrip() == "env:":
            in_env = True
            continue
        if in_env:
            m = re.match(r"^  (\w+): (.+)$", line)
            if m:
                out[m.group(1)] = m.group(2).strip()
            elif line and not line.startswith("  "):
                break  # dedented out of the env block
    return out


def matrix_rows(text: str) -> list[dict[str, str]]:
    """Every `matrix.settings` row as a {field: value} dict.

    Indentation-aware scan: each row starts at a `- host:` list item;
    subsequent deeper-indented `key: value` lines belong to that row
    until the next `- ` or a dedent.
    """
    rows: list[dict[str, str]] = []
    current: dict[str, str] | None = None
    row_indent = None
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        item = re.match(r"^\s*- (\w+): (.+)$", line)
        if item:
            # a new list item begins a new row
            if current is not None:
                rows.append(current)
            current = {}
            row_indent = indent
            current[item.group(1)] = item.group(2).strip().strip('"')
            continue
        if current is not None and row_indent is not None and indent > row_indent:
            kv = re.match(r"^\s*(\w+): (.+)$", line)
            if kv:
                current[kv.group(1)] = kv.group(2).strip().strip('"')
        elif current is not None and indent <= row_indent:
            rows.append(current)
            current = None
            row_indent = None
    if current is not None:
        rows.append(current)
    # keep only rows that actually look like build-matrix settings
    return [r for r in rows if "target" in r and "host" in r]


DASHBOARD_BUILD_CMD = "bun run --cwd packages/dashboard build"


def _job_block(text: str, job: str) -> str:
    """The lines of a top-level job (2-space-indented key under `jobs:`)."""
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line == f"  {job}:"), None)
    if start is None:
        return ""
    end = len(lines)
    for i in range(start + 1, len(lines)):
        if re.match(r"^  [\w-]+:\s*$", lines[i]):
            end = i
            break
    return "\n".join(lines[start:end])


def _step_block(job: str, step: str) -> str:
    """The text of the step named `step` inside a job block."""
    lines = job.splitlines()
    start = next((i for i, line in enumerate(lines) if line.strip() == f"- name: {step}"), None)
    if start is None:
        return ""
    end = len(lines)
    for i in range(start + 1, len(lines)):
        if re.match(r"^\s*- (name|uses):", lines[i]):
            end = i
            break
    return "\n".join(lines[start:end])


def dashboard_embed_errors(text: str, workflow: str) -> list[str]:
    """`canon dashboard` runs in any repo because every platform binary embeds
    the same dashboard app (0.25 D2): the app is built by exactly one job,
    and each build row downloads that build and hands it to `cargo build`
    as CANON_DASHBOARD_DIST. A row that skips the hand-off ships a binary
    whose dashboard says "not built".
    """
    errors: list[str] = []
    builds = text.count(DASHBOARD_BUILD_CMD)
    if builds != 1:
        errors.append(f"{workflow}: the dashboard app must be built by exactly one job ({DASHBOARD_BUILD_CMD!r} appears {builds} times)")
    build = _job_block(text, "build")
    if not build:
        return errors + [f"{workflow}: no `build` job"]
    needs = re.search(r"^    needs:\s*(.+)$", build, re.MULTILINE)
    if not needs or "dashboard" not in needs.group(1):
        errors.append(f"{workflow}: the build job must `needs` the dashboard job")
    if "name: dashboard-app" not in build:
        errors.append(f"{workflow}: the build job must download the `dashboard-app` artifact")
    cargo = _step_block(build, "Build canon-cli binary")
    if "CANON_DASHBOARD_DIST:" not in cargo or "cargo build" not in cargo:
        errors.append(f"{workflow}: the `Build canon-cli binary` step must set CANON_DASHBOARD_DIST for `cargo build`")
    dashboard = _job_block(text, "dashboard")
    if "name: dashboard-app" not in dashboard or "bun install --frozen-lockfile" not in dashboard:
        errors.append(f"{workflow}: the dashboard job must install with the frozen lockfile and upload `dashboard-app`")
    return errors


STABLE_PUBLISH = 'npm publish "$TARBALL" --provenance --access public'
PRERELEASE_PUBLISH = 'npm publish "$TARBALL" --provenance --access public --tag next'
PRERELEASE_GUARD = re.compile(r'^(?:el)?if \[\[ "\$VERSION" == \*-\* \]\]; then$')
GITHUB_RELEASE = re.compile(r"\bgh\s+release\b|action-gh-release|create-release")
PRERELEASE_TEST = re.compile(r"\*-\*|contains\([^)]*'-'[^)]*\)")


def _steps(job: str) -> list[str]:
    """Every step of a job block, each as its own text."""
    steps: list[str] = []
    current: list[str] = []
    for line in job.splitlines():
        if re.match(r"^\s*- (name|uses|run):", line):
            if current:
                steps.append("\n".join(current))
            current = []
        current.append(line)
    if current:
        steps.append("\n".join(current))
    return steps


def prerelease_publish_errors(text: str, workflow: str) -> list[str]:
    """A hyphenated version (`0.35.0-rc.1`) is a prerelease and publishes under
    the `next` dist-tag, never `latest`; a stable version keeps the one
    `npm publish "$TARBALL" --provenance --access public` it always ran. Every `npm
    publish` step carries the split, so no package lands on `latest` alone
    (npm refuses a prerelease without `--tag`, and a `--tag latest` would
    defeat the point). A GitHub release, if the workflow creates one, is
    marked prerelease for a hyphenated version.
    """
    errors: list[str] = []
    job = _job_block(text, "publish")
    if not job:
        return [f"{workflow}: no `publish` job"]
    if re.search(r"--tag[ =]latest\b", job):
        errors.append(f"{workflow}: the publish job must never pass `--tag latest`; a stable version publishes with no tag")
    publish_steps = [step for step in _steps(job) if "npm publish" in step]
    if not publish_steps:
        errors.append(f"{workflow}: the publish job has no `npm publish` step")
    for step in publish_steps:
        name = step.splitlines()[0].strip()
        lines = [
            line.strip()
            for line in step.splitlines()
            if line.strip() and not line.strip().startswith("#")
        ]
        publishes = [i for i, line in enumerate(lines) if line.startswith("npm publish")]
        stable = [i for i in publishes if lines[i] == STABLE_PUBLISH]
        pre = [i for i in publishes if lines[i] == PRERELEASE_PUBLISH]
        if len(stable) != 1 or len(pre) != 1 or len(publishes) != 2:
            errors.append(
                f"{workflow}: `{name}` must run exactly `{STABLE_PUBLISH}` and `{PRERELEASE_PUBLISH}`, "
                f"found {[lines[i] for i in publishes]}"
            )
            continue
        if not PRERELEASE_GUARD.match(lines[pre[0] - 1]):
            errors.append(
                f"{workflow}: `{name}`: `{PRERELEASE_PUBLISH}` must sit directly under "
                "`elif [[ \"$VERSION\" == *-* ]]; then` (a hyphenated version is a prerelease)"
            )
        if lines[stable[0] - 1] != "else" or stable[0] < pre[0]:
            errors.append(
                f"{workflow}: `{name}`: `{STABLE_PUBLISH}` must be the `else` branch after the prerelease branch"
            )
        if not re.search(r"^\s*VERSION:\s*\S", step, re.MULTILINE):
            errors.append(f"{workflow}: `{name}` must set VERSION in its env, or the prerelease test reads nothing")
    for step in _steps(text):
        if GITHUB_RELEASE.search(step) and not (
            "prerelease" in step and PRERELEASE_TEST.search(step)
        ):
            name = step.splitlines()[0].strip()
            errors.append(f"{workflow}: `{name}` creates a GitHub release and must mark a hyphenated version prerelease")
    return errors


# ---------------------------------------------------------------------------
# 0.42 release portability: the floor each release binary declares, the four
# packages, the smokes before a publish, the dry run, the time limits.
# Every function takes the text it reads (a workflow, a manifest, a source
# file), so the tests feed it a copy with one rule broken.
# ---------------------------------------------------------------------------

EXPECTED_TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
    "x86_64-pc-windows-msvc",
)
LG_PAGE_TARGET = "aarch64-unknown-linux-musl"
LG_PAGE = "16"
SMOKE_JOBS = {"smoke-binary": "binary", "smoke-install": "install"}
BINARY_CHECK_STEP = "Check the binary keeps the floor of its platform"
RUNNER_REF = re.compile(r"^\$\{\{\s*matrix\.settings\.(\w+)\s*\}\}$")


def _job_names(text: str) -> list[str]:
    """The keys directly under `jobs:` (2-space indent), in order."""
    names: list[str] = []
    in_jobs = False
    for line in text.splitlines():
        if line.rstrip() == "jobs:":
            in_jobs = True
            continue
        if in_jobs:
            match = re.match(r"^  ([\w-]+):\s*$", line)
            if match:
                names.append(match.group(1))
            elif line and not line.startswith(" "):
                break
    return names


def _scan_rows(text: str) -> list[dict[str, str]]:
    """Every `- key: value` list item with its deeper `key: value` lines, as a dict (matrix rows, and steps)."""
    rows: list[dict[str, str]] = []
    current: dict[str, str] | None = None
    row_indent = 0
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip())
        item = re.match(r"^\s*- (\w+): (.+)$", line)
        if item:
            if current is not None:
                rows.append(current)
            current = {item.group(1): item.group(2).strip().strip('"')}
            row_indent = indent
            continue
        if current is not None and indent > row_indent:
            kv = re.match(r"^\s*(\w+): (.+)$", line)
            if kv:
                current[kv.group(1)] = kv.group(2).strip().strip('"')
        elif current is not None:
            rows.append(current)
            current = None
    if current is not None:
        rows.append(current)
    return rows


def _field(job: str, key: str) -> str | None:
    """A job's own scalar key (4-space indent)."""
    match = re.search(rf"^    {re.escape(key)}:[ \t]*(.*?)[ \t]*$", job, re.MULTILINE)
    return match.group(1) if match else None


def _needs(job: str) -> set[str]:
    """The jobs a job waits for: `needs: x`, `needs: [x, y]` or a block list."""
    lines = job.splitlines()
    for index, line in enumerate(lines):
        match = re.match(r"^    needs:\s*(.*)$", line)
        if not match:
            continue
        value = match.group(1).strip()
        if value.startswith("["):
            return {item.strip() for item in value.strip("[]").split(",") if item.strip()}
        if value:
            return {value}
        found: set[str] = set()
        for follow in lines[index + 1 :]:
            item = re.match(r"^      - (\S+)\s*$", follow)
            if not item:
                break
            found.add(item.group(1))
        return found
    return set()


def runner_label_errors(text: str, workflow: str) -> list[str]:
    """Every job runs on a pinned runner image from ALLOWED_RUNNERS, a matrix row's included: `-latest` follows
    the newest image and moves the floor of a binary with no change here."""
    errors: list[str] = []
    for name in _job_names(text):
        job = _job_block(text, name)
        if _field(job, "uses") is not None:
            continue
        runs_on = _field(job, "runs-on")
        if runs_on is None:
            errors.append(f"{workflow}: job `{name}` has no `runs-on`")
            continue
        labels: list[str] = []
        reference = RUNNER_REF.match(runs_on)
        if reference:
            key = reference.group(1)
            labels = [row[key] for row in _scan_rows(job) if key in row]
            if not labels:
                errors.append(f"{workflow}: job `{name}` runs on matrix.settings.{key} and no matrix row has it")
        else:
            labels = [runs_on.strip("\"'")]
        for label in labels:
            if label not in ALLOWED_RUNNERS:
                reason = " (`-latest` is the newest image, not a floor)" if label.endswith("-latest") else ""
                errors.append(
                    f"{workflow}: job `{name}` runs on `{label}`{reason}; the allowed runner labels are {', '.join(ALLOWED_RUNNERS)}"
                )
    return errors


def build_row_errors(rows: list[dict[str, str]], workflow: str) -> list[str]:
    """The four build rows: macOS arm64, and Linux x64 and arm64 built as musl targets on their own host
    (no job `container:`; the aarch64 row runs a digest-pinned `rust:alpine` image in a step, see
    `alpine_build_errors`), Windows x64; `lg_page` and `alpine_image` on the aarch64 musl row alone."""
    errors: list[str] = []
    by_target = {row.get("target", ""): row for row in rows}
    for target in EXPECTED_TARGETS:
        if target not in by_target:
            errors.append(f"{workflow}: the build matrix has no row for {target}")
    for row in rows:
        host, target = row.get("host", ""), row.get("target", "")
        if host.startswith("ubuntu-"):
            if not target.endswith("-unknown-linux-musl"):
                errors.append(f"{workflow}: the Linux row {host}/{target} must build a musl target (a static binary has no glibc floor)")
            elif (target.startswith("aarch64"), host.endswith("-arm")) not in {(True, True), (False, False)}:
                errors.append(f"{workflow}: {target} must build on its own architecture: x86_64 on ubuntu-26.04, aarch64 on ubuntu-26.04-arm (found {host})")
        elif host.startswith("macos-"):
            if target != "aarch64-apple-darwin":
                errors.append(f"{workflow}: the macOS row {host} builds {target}; macOS is arm64 only (aarch64-apple-darwin)")
        elif host.startswith("windows-"):
            if target != "x86_64-pc-windows-msvc":
                errors.append(f"{workflow}: the Windows row {host} builds {target}; Windows is x64 only (x86_64-pc-windows-msvc)")
        if "gnu" in target:
            errors.append(f"{workflow}: row {target} is a gnu target; releases are musl (Linux), msvc (Windows) and darwin")
        has_page = "lg_page" in row
        if target == LG_PAGE_TARGET and row.get("lg_page") != LG_PAGE:
            errors.append(f"{workflow}: the {LG_PAGE_TARGET} row must set `lg_page: \"{LG_PAGE}\"` (JEMALLOC_SYS_WITH_LG_PAGE={LG_PAGE}, 64K pages), found {row.get('lg_page')!r}")
        elif target != LG_PAGE_TARGET and has_page:
            errors.append(f"{workflow}: only the {LG_PAGE_TARGET} row sets `lg_page`; {target} has it (x86_64 is 4K pages, other targets have no jemalloc)")
        image = row.get("alpine_image")
        if target == LG_PAGE_TARGET and not (image and re.match(r"^rust:[\w.]+-alpine[\w.]*@sha256:", image)):
            errors.append(f"{workflow}: the {LG_PAGE_TARGET} row must set `alpine_image: rust:<toolchain>-alpine<version>@sha256:<digest>` (Ubuntu's musl-gcc cannot compile jemalloc there), found {image!r}")
        elif target != LG_PAGE_TARGET and image is not None:
            errors.append(f"{workflow}: only the {LG_PAGE_TARGET} row sets `alpine_image`; {target} has it (the other rows build on their host)")
    return errors


def jemalloc_errors(text: str, workflow: str, cargo_text: str, main_text: str) -> list[str]:
    """jemalloc is the allocator of musl builds only: the dependency hangs on `cfg(target_env = "musl")`, the
    global allocator too, and the page size reaches the build through the one `Build canon-cli binary` step."""
    errors: list[str] = []
    deps = re.search(r"^\[dependencies\]\n(.*?)(?=^\[)", cargo_text, re.MULTILINE | re.DOTALL)
    if deps and "tikv-jemallocator" in deps.group(1):
        errors.append("crates/canon-cli/Cargo.toml: tikv-jemallocator is in [dependencies]; it belongs under [target.'cfg(target_env = \"musl\")'.dependencies] only")
    musl = re.search(r"^\[target\.'cfg\(target_env = \"musl\"\)'\.dependencies\]\n(.*?)(?=^\[|\Z)", cargo_text, re.MULTILINE | re.DOTALL)
    if not musl or "tikv-jemallocator" not in musl.group(1):
        errors.append("crates/canon-cli/Cargo.toml: tikv-jemallocator must be a dependency of [target.'cfg(target_env = \"musl\")'.dependencies]")
    if not re.search(r'#\[cfg\(target_env = "musl"\)\]\s*#\[global_allocator\]', main_text):
        errors.append("crates/canon-cli/src/main.rs: the jemalloc #[global_allocator] must sit under #[cfg(target_env = \"musl\")]")
    build = _step_block(_job_block(text, "build"), "Build canon-cli binary")
    if "JEMALLOC_SYS_WITH_LG_PAGE: ${{ matrix.settings.lg_page }}" not in build:
        errors.append(f"{workflow}: the `Build canon-cli binary` step must set `JEMALLOC_SYS_WITH_LG_PAGE: ${{{{ matrix.settings.lg_page }}}}` (the aarch64 musl row's 64K pages)")
    for number, line in enumerate(text.splitlines(), 1):
        source = _source_line(line)
        if "JEMALLOC_SYS_WITH_LG_PAGE" in source and "matrix.settings.lg_page" not in source and "unset" not in source and '[ -n "$JEMALLOC' not in source and "-e JEMALLOC_SYS_WITH_LG_PAGE" not in source:
            errors.append(f"{workflow}:{number}: JEMALLOC_SYS_WITH_LG_PAGE may only be set from the matrix row's `lg_page`")
    return errors


def alpine_build_errors(text: str, workflow: str) -> list[str]:
    """The aarch64 musl row builds in its `alpine_image`: the one `Build canon-cli binary` step reads the row's image
    and runs it with `docker run` (the workspace mounted, the dashboard and the page size passed in), and the
    toolchain inside is checked against rust-toolchain.toml; the host `Install Rust` step skips that row."""
    errors: list[str] = []
    build = _job_block(text, "build")
    step = _step_block(build, "Build canon-cli binary")
    for needle, why in (
        ("ALPINE_IMAGE: ${{ matrix.settings.alpine_image }}", "read the row's `alpine_image` into ALPINE_IMAGE"),
        ('docker run --rm -i', "run the image with `docker run --rm -i`"),
        ('"$ALPINE_IMAGE" sh -s', 'run the image `"$ALPINE_IMAGE"` (the row\'s, nothing else) with `sh -s`'),
        ('-v "$GITHUB_WORKSPACE:$GITHUB_WORKSPACE"', "mount the workspace"),
        ("-e CANON_DASHBOARD_DIST", "pass CANON_DASHBOARD_DIST into the container"),
        ("-e JEMALLOC_SYS_WITH_LG_PAGE", "pass JEMALLOC_SYS_WITH_LG_PAGE into the container"),
        ('"$got" != "$want"', "compare the image's rustc with rust-toolchain.toml"),
        ("cargo build --locked --release -p canon-cli", "run `cargo build --locked --release -p canon-cli`"),
    ):
        if needle not in step:
            errors.append(f"{workflow}: the `Build canon-cli binary` step must {why}")
    install = _step_block(build, "Install Rust")
    if "if: matrix.settings.alpine_image == ''" not in install:
        errors.append(f"{workflow}: the `Install Rust` step must skip the rows that build in an `alpine_image` (`if: matrix.settings.alpine_image == ''`)")
    return errors


def macos_target_errors(env: dict[str, str], workflow: str) -> list[str]:
    value = env.get("MACOSX_DEPLOYMENT_TARGET", "").strip("\"'")
    if value != MACOS_DEPLOYMENT_TARGET:
        return [f"{workflow}: env MACOSX_DEPLOYMENT_TARGET must be \"{MACOS_DEPLOYMENT_TARGET}\" (found {value or 'nothing'}): the macOS binary's minos is the floor"]
    return []


def crt_static_errors(cargo_config: str, workflows: dict[str, str]) -> list[str]:
    """msvc links the C runtime statically from the one cargo config file; a workflow `RUSTFLAGS` would replace it."""
    errors: list[str] = []
    section = re.search(r"^\[target\.[^\]\n]*msvc[^\]\n]*\]\n(.*?)(?=^\[|\Z)", cargo_config, re.MULTILINE | re.DOTALL)
    if not section or "target-feature=+crt-static" not in section.group(1):
        errors.append(".cargo/config.toml: a [target.…msvc…] table must set rustflags with `target-feature=+crt-static`")
    for name, text in workflows.items():
        for number, line in enumerate(text.splitlines(), 1):
            if re.search(r"\w*RUSTFLAGS\w*", _source_line(line)):
                errors.append(f"{name}:{number}: a workflow must not set RUSTFLAGS: it replaces the flags of .cargo/config.toml (the msvc crt-static)")
    return errors


def binary_check_errors(text: str, workflow: str, rows: list[dict[str, str]], checker_text: str) -> list[str]:
    """Every build row reads its binary: the `build` job's check step runs scripts/check-release-binary.py with the row's target,
    and that script knows every row's target."""
    errors: list[str] = []
    build = _job_block(text, "build")
    step = _step_block(build, BINARY_CHECK_STEP)
    if not step:
        errors.append(f"{workflow}: the build job has no step `{BINARY_CHECK_STEP}` (scripts/check-release-binary.py on every row)")
    elif "scripts/check-release-binary.py" not in step or '--target "${{ matrix.settings.target }}"' not in step:
        errors.append(f"{workflow}: step `{BINARY_CHECK_STEP}` must run scripts/check-release-binary.py --target \"${{{{ matrix.settings.target }}}}\"")
    if re.search(r"^\s+if:", step, re.MULTILINE):
        errors.append(f"{workflow}: step `{BINARY_CHECK_STEP}` must run on every row, with no `if:`")
    known = set(re.findall(r'^    "([\w-]+)": \{"format"', checker_text, re.MULTILINE))
    for row in rows:
        if row.get("target") not in known:
            errors.append(f"{workflow}: scripts/check-release-binary.py does not know the target {row.get('target')} of a build row")
    if re.search(r"^\s+container:", build, re.MULTILINE):
        errors.append(f"{workflow}: the build job must not run in a `container:`; the aarch64 musl row runs its image with `docker run` in a step, the other Linux rows link on the host")
    return errors


def launcher_errors(index_ts: str, rows: list[dict[str, str]], manifests: dict[str, dict]) -> list[str]:
    """The launcher resolves linux/x64 and linux/arm64 whatever the host libc (no libc detection), exactly the
    packages the matrix ships; the Linux packages carry no `libc` filter; every package declares its own os/cpu."""
    errors: list[str] = []
    for needle in ("CANON_LIBC", "detectLibcKind", "ldd --version", "glibc", "-linux-gnu"):
        if needle in index_ts:
            errors.append(f"packages/cli/src/index.ts: libc detection is gone from the launcher; `{needle}` is still there")
    function = re.search(r"function resolveTargetPackageName\(\)[^{]*\{(.*?)\n\}\n", index_ts, re.DOTALL)
    if not function:
        errors.append("packages/cli/src/index.ts: no resolveTargetPackageName function")
        return errors
    resolved = set(re.findall(r'"(core-[\w-]+)"', function.group(1)))
    shipped = {row["package_dir"] for row in rows if row.get("package_dir")}
    for missing in sorted(shipped - resolved):
        errors.append(f"packages/cli/src/index.ts: the launcher cannot resolve the matrix package {missing}")
    for extra in sorted(resolved - shipped):
        errors.append(f"packages/cli/src/index.ts: the launcher resolves {extra}, which no matrix row ships")
    for directory, manifest in sorted(manifests.items()):
        if "libc" in manifest:
            errors.append(f"packages/{directory}/package.json: no `libc` filter (a static binary runs on any libc)")
        match = re.fullmatch(r"core-(darwin|linux|win32)-(arm64|x64)", directory)
        if match:
            if manifest.get("os") != [match.group(1)] or manifest.get("cpu") != [match.group(2)]:
                errors.append(
                    f"packages/{directory}/package.json: os/cpu are {manifest.get('os')}/{manifest.get('cpu')}, "
                    f"expected [{match.group(1)!r}]/[{match.group(2)!r}]"
                )
    return errors


def _tokens(text: str, pattern: str) -> set[str]:
    return set(re.findall(pattern, text, re.MULTILINE))


def package_set_errors(
    publish_text: str,
    rows: list[dict[str, str]],
    package_names: dict[str, str],
    launcher_name: str,
    bun_lock: str,
    optional_keys: set[str],
) -> list[str]:
    """The platform packages are one set everywhere: build, download, checksum, executable bit, version, pack, the
    pre-flight, the publish steps, `optionalDependencies`, bun.lock. A place that lacks one names it. The rows are
    build-native.yml's; a package's name is the `name` of its own package.json (`package_names`, by directory)."""
    errors: list[str] = []
    dirs = {row["package_dir"] for row in rows if row.get("package_dir")}
    names = {package_names[directory] for directory in dirs if directory in package_names}
    package = _job_block(publish_text, "package")
    publish = _job_block(publish_text, "publish")

    def compare(place: str, got: set[str], want: set[str]) -> None:
        if got != want:
            errors.append(f"{place}: package set drift: missing {sorted(want - got)}, extra {sorted(got - want)}")

    def step(job: str, name: str, place: str) -> str:
        block = _step_block(job, name)
        if not block:
            errors.append(f"publish.yml: no step `{name}` ({place})")
        return block

    downloads = re.findall(r"name: canon-binary-([\w-]+)\s*\n\s*path: packages/([\w-]+)/bin", package)
    compare("publish.yml package job: binary downloads", {d for _, d in downloads}, dirs)
    by_dir = {row["package_dir"]: row.get("target") for row in rows if row.get("package_dir")}
    for target, directory in downloads:
        if by_dir.get(directory) != target:
            errors.append(f"publish.yml package job: packages/{directory}/bin downloads canon-binary-{target}, the matrix builds {by_dir.get(directory)} for it")
    block = step(package, "Verify binary checksum handoff", "checksum verification")
    compare("publish.yml: checksum verification", _tokens(block, r"cd packages/([\w-]+)/bin && sha256sum -c"), dirs)
    block = step(package, "Stage binaries executable", "executable bit")
    compare("publish.yml: executable bit", _tokens(block, r"chmod \+x packages/([\w-]+)/bin/"), dirs)
    block = step(package, "Apply the workspace version to every package.json", "version")
    version_line = re.search(r"for pkg in (.*); do", block)
    compare("publish.yml: version application", _tokens(version_line.group(1) if version_line else "", r"packages/([\w-]+)"), dirs | {"cli"})
    block = step(package, "Pack every package into tarballs/", "pack")
    pack_line = re.search(r"for pkg in (.*); do", block)
    compare("publish.yml: npm pack", _tokens(pack_line.group(1) if pack_line else "", r"packages/([\w-]+)"), dirs | {"cli"})
    block = _step_block(publish, "Pre-flight npm release state (fresh-release gate + recovery + first-publish token)")
    if not block:
        errors.append("publish.yml: no pre-flight step in the publish job")
    preflight_line = re.search(r"for pkg_dir in (.*); do", block)
    compare("publish.yml: pre-flight", set((preflight_line.group(1) if preflight_line else "").split()), dirs | {"cli"})
    published: list[str] = []
    for item in _steps(publish):
        if "npm publish" in item:
            package_env = re.search(r'^\s*PACKAGE:\s*"?([^"\s]+)"?\s*$', item, re.MULTILINE)
            published.append(package_env.group(1) if package_env else "<no PACKAGE>")
    compare("publish.yml: npm publish steps", set(published), names | {launcher_name})
    if len(published) != len(set(published)):
        errors.append(f"publish.yml: a package is published by two steps: {published}")
    arm = package_names.get("core-linux-arm64")
    if published and (published[0] != arm or published[-1] != launcher_name):
        errors.append(
            f"publish.yml: publish order must put {arm} first (its first publish needs the token, so a failure stops before any other "
            f"package goes out) and the launcher {launcher_name} last, found {published}"
        )
    compare("packages/cli optionalDependencies", optional_keys, names)
    compare("bun.lock workspaces", _tokens(bun_lock, r'^    "packages/(core-[\w-]+)": \{'), dirs)
    for name in sorted(dirs | {"cli"}):
        if not (ROOT / "packages" / name / "package.json").is_file():
            errors.append(f"packages/{name}/package.json is missing")
    return errors


IMAGE_KEY = re.compile(r"^\s*(?:-\s*)?((?:[\w-]*_)?(?:image|container|IMAGE|CONTAINER)):[ \t]*(\S+)")


def image_digest_errors(text: str, workflow: str) -> list[str]:
    """An image a workflow names (`image:`, `container:`, `POSTGRES_IMAGE:`) is pinned by digest: a tag moves."""
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        match = IMAGE_KEY.match(_source_line(line))
        if not match:
            continue
        value = match.group(2).strip("\"'")
        if value.startswith("${{") or value in ("|", ">"):
            continue
        if not re.search(r"@sha256:[0-9a-fA-F]{64}$", value):
            errors.append(f"{workflow}:{number}: image {value!r} must be pinned with an @sha256: digest")
    return errors


def _image_family(image: str) -> str:
    name = image.split("@", 1)[0]
    if name.startswith("debian:12") or name.endswith("-bookworm-slim"):
        return "glibc"
    if name.startswith("alpine:") or name.endswith("-alpine"):
        return "musl"
    return "other"


def smoke_errors(publish_text: str, build_text: str, other_texts: dict[str, str]) -> list[str]:
    """Two smokes run in publish.yml, on x64 and arm64 each in a glibc image (debian:12, glibc 2.36: the 0.41
    floor killed it) and a musl one, and `publish` waits for both; no other workflow has them."""
    errors: list[str] = []
    names = set(_job_names(publish_text))
    publish = _job_block(publish_text, "publish")
    needs = _needs(publish)
    for job_name, mode in SMOKE_JOBS.items():
        if job_name not in names:
            errors.append(f"publish.yml: no `{job_name}` job (the pre-publish smoke of the {mode} path)")
            continue
        job = _job_block(publish_text, job_name)
        if f"release-smoke.sh {mode} " not in job:
            errors.append(f"publish.yml: `{job_name}` must run scripts/release-smoke.sh {mode}")
        if job_name not in needs:
            errors.append(f"publish.yml: the publish job must wait for `{job_name}` (needs: {sorted(needs)})")
        rows = [row for row in _scan_rows(job) if "runner" in row]
        for runner in ("ubuntu-26.04", "ubuntu-26.04-arm"):
            families = {_image_family(row.get("image", "")) for row in rows if row["runner"] == runner}
            if families != {"glibc", "musl"}:
                errors.append(f"publish.yml: `{job_name}` must run on {runner} in a debian:12 (glibc) image and an alpine (musl) image, found {sorted(families)}")
    if "package" not in needs:
        errors.append("publish.yml: the publish job must wait for `package` (the tarballs it publishes)")
    for name, text in {"build-native.yml": build_text, **other_texts}.items():
        for job_name in _job_names(text):
            if job_name in SMOKE_JOBS:
                errors.append(f"{name}: the smoke job `{job_name}` belongs to publish.yml only (not on pull requests or every push)")
        if "release-smoke" in text:
            errors.append(f"{name}: scripts/release-smoke.sh runs from publish.yml only")
    triggers = publish_text.split("\npermissions:", 1)[0]
    if re.search(r"^  (?:pull_request|pull_request_target|schedule):|^    branches:", triggers, re.MULTILINE):
        errors.append("publish.yml: runs on tags and by hand only; its smokes must not run on pull requests or every push")
    for job_name in ("smoke-install", "publish"):
        job = _job_block(publish_text, job_name)
        if job and "name: npm-tarballs" not in job:
            errors.append(f"publish.yml: `{job_name}` must download the `npm-tarballs` that `package` packed")
    if re.search(r"\bnpm pack(?!\w)", "\n".join(_source_line(line) for line in publish.splitlines())):
        errors.append("publish.yml: the publish job must not `npm pack` again; it publishes the tarballs the smoke installed")
    for line in publish_text.splitlines():
        if "npm publish" in _source_line(line) and 'npm publish "$TARBALL"' not in line:
            errors.append(f"publish.yml: `{line.strip()}` must publish the packed tarball (npm publish \"$TARBALL\" ...)")
    return errors


# The GitHub Actions expression subset a publish step's `if:` may use, evaluated the way Actions does
# (null, boolean, number, string; `==` on two different types compares them as numbers).
_COND_TOKEN = re.compile(r"\s*(?:(?P<str>'(?:[^']|'')*')|(?P<num>\d+(?:\.\d+)?)|(?P<op>\|\||&&|==|!=|!|\(|\)|,)|(?P<id>[A-Za-z_][\w.\-]*))")


class _Cond:
    def __init__(self, text: str, context: dict[str, object]) -> None:
        self.context = context
        self.tokens: list[tuple[str, str]] = []
        position = 0
        text = text.strip()
        while position < len(text):
            match = _COND_TOKEN.match(text, position)
            if not match or match.end() == position:
                raise ValueError(f"cannot read `{text[position:]}`")
            kind = match.lastgroup or ""
            self.tokens.append((kind, match.group(kind)))
            position = match.end()
        self.index = 0

    def peek(self) -> tuple[str, str] | None:
        return self.tokens[self.index] if self.index < len(self.tokens) else None

    def take(self) -> tuple[str, str]:
        token = self.peek()
        if token is None:
            raise ValueError("the condition ends early")
        self.index += 1
        return token

    def parse(self) -> object:
        value = self.or_expr()
        leftover = self.peek()
        if leftover is not None:
            raise ValueError(f"unexpected `{leftover[1]}`")
        return value

    def or_expr(self) -> object:
        value = self.and_expr()
        while self.peek() == ("op", "||"):
            self.take()
            right = self.and_expr()
            value = value if _truthy(value) else right
        return value

    def and_expr(self) -> object:
        value = self.eq_expr()
        while self.peek() == ("op", "&&"):
            self.take()
            right = self.eq_expr()
            value = right if _truthy(value) else value
        return value

    def eq_expr(self) -> object:
        value = self.unary()
        while self.peek() in (("op", "=="), ("op", "!=")):
            operator = self.take()[1]
            right = self.unary()
            equal = _loose_equal(value, right)
            value = equal if operator == "==" else not equal
        return value

    def unary(self) -> object:
        if self.peek() == ("op", "!"):
            self.take()
            return not _truthy(self.unary())
        return self.primary()

    def primary(self) -> object:
        kind, text = self.take()
        if (kind, text) == ("op", "("):
            value = self.or_expr()
            if self.take() != ("op", ")"):
                raise ValueError("a `(` is not closed")
            return value
        if kind == "str":
            return text[1:-1].replace("''", "'")
        if kind == "num":
            return float(text)
        if kind == "id":
            if self.peek() == ("op", "(") and text.lower() in ("startswith", "cancelled"):
                self.take()
                args: list[object] = []
                if self.peek() != ("op", ")"):
                    args.append(self.or_expr())
                    while self.peek() == ("op", ","):
                        self.take()
                        args.append(self.or_expr())
                if self.take() != ("op", ")"):
                    raise ValueError("a `(` is not closed")
                if text.lower() == "cancelled":
                    return False
                if len(args) != 2:
                    raise ValueError("startsWith takes two arguments")
                return _render(args[0]).lower().startswith(_render(args[1]).lower())
            if text in ("true", "false"):
                return text == "true"
            if text == "null":
                return None
            if text not in self.context:
                raise ValueError(f"`{text}` is not a context this check knows (github.event_name, inputs.dry_run, github.event.inputs.dry_run)")
            return self.context[text]
        raise ValueError(f"unexpected `{text}`")


def _truthy(value: object) -> bool:
    if value is None:
        return False
    if isinstance(value, bool):
        return value
    if isinstance(value, float):
        return value != 0 and value == value
    return value != ""


def _number(value: object) -> float:
    if value is None:
        return 0.0
    if isinstance(value, bool):
        return 1.0 if value else 0.0
    if isinstance(value, float):
        return value
    text = str(value).strip()
    if text == "":
        return 0.0
    try:
        return float(text)
    except ValueError:
        return float("nan")


def _loose_equal(left: object, right: object) -> bool:
    if type(left) is type(right):
        if isinstance(left, str) and isinstance(right, str):
            return left.lower() == right.lower()
        return left == right
    return _number(left) == _number(right)


# What a publish step's NPM_CONFIG_DRY_RUN must read, as the string npm gets, in each case: a tag push publishes for real
# (`false`, not an empty string), a manual run with dry_run=true publishes nothing, a manual run with dry_run=false is real.
DRY_RUN_SCENARIOS = (
    ("a tag push (no inputs)", {"github.event_name": "push", "inputs.dry_run": None, "github.event.inputs.dry_run": None}, "false"),
    ("a manual run with dry_run=true", {"github.event_name": "workflow_dispatch", "inputs.dry_run": True, "github.event.inputs.dry_run": "true"}, "true"),
    ("a manual run with dry_run=false", {"github.event_name": "workflow_dispatch", "inputs.dry_run": False, "github.event.inputs.dry_run": "false"}, "false"),
)
# A publish step's environment entry (10 spaces: under the step's `env:`), the way npm reads `npm_config_*`: any case, `_` or `-`.
DRY_RUN_ENV = re.compile(r"^ {10}(npm_config_dry[_-]run):[ \t]*(.*?)[ \t]*$", re.IGNORECASE)
# Every other way to switch npm into a dry run: the variable in any spelling and place, `npm … set … dry-run` (`npm config set`,
# `npm c set`, `npm set`, with options or a location in between) and the setting written as an `.npmrc` entry.
DRY_RUN_SETTING = re.compile(
    r"npm_config_dry[_-]run|\bnpm\b[^\n;&|]*?\bset\b[^\n;&|]*?\bdry[_-]run\b|npmrc[^\n]*\bdry[_-]run\b|\bdry[_-]run[^\n]*npmrc|^[\s\"']*dry[_-]run[ \t]*=",
    re.IGNORECASE,
)


def _step_condition(step: str) -> str | None:
    match = re.search(r"^ {8}if:[ \t]*(.*?)[ \t]*$", step, re.MULTILINE)
    if not match:
        return None
    return _unwrap(match.group(1))


def _unwrap(value: str) -> str:
    wrapped = re.fullmatch(r"\$\{\{\s*(.*?)\s*\}\}", value)
    return wrapped.group(1) if wrapped else value


def _render(value: object) -> str:
    """A value as Actions writes it into an environment variable or a string."""
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, float):
        return str(int(value)) if value == int(value) else repr(value)
    return str(value)


def _uncommented(text: str) -> list[str]:
    return [line for line in text.splitlines() if not line.lstrip().startswith("#")]


def _publishes(step: str) -> bool:
    return any("npm publish" in line for line in _uncommented(step))


def dry_run_errors(text: str, workflow: str) -> list[str]:
    """A manual run is a dry run unless told otherwise, and a dry run runs the five `npm publish` commands as a release
    does, with `NPM_CONFIG_DRY_RUN` set on those steps: no `if:` reads dry_run, no command carries `--dry-run`, and each
    step's value, read as Actions reads it, is `false` for a tag push (no inputs), `true` for dry_run=true and `false` for
    dry_run=false. The string `false` is truthy to Actions, so the value is compared, not its truth."""
    errors: list[str] = []
    inputs = re.search(r"^      dry_run:\n((?:        .*\n)+)", text, re.MULTILINE)
    if not inputs or not re.search(r"^        type: boolean$", inputs.group(1), re.MULTILINE) or not re.search(r"^        default: true$", inputs.group(1), re.MULTILINE):
        errors.append(f"{workflow}: workflow_dispatch needs a boolean input `dry_run` whose default is true")
    for name in _job_names(text):
        job = _job_block(text, name)
        job_if = _field(job, "if")
        if job_if is not None and "dry_run" in job_if:
            errors.append(f"{workflow}: job `{name}` has an `if:` on dry_run; a dry run skips nothing")
        publishes = 0
        for step in _steps(job):
            title = step.splitlines()[0].strip()
            condition = _step_condition(step)
            if condition is not None and "dry_run" in condition:
                errors.append(f"{workflow}: `{title}` has an `if:` on dry_run; a dry run skips nothing (the publish steps carry NPM_CONFIG_DRY_RUN instead)")
            if not _publishes(step):
                continue
            publishes += 1
            if any("npm publish" in line and "--dry-run" in line for line in _uncommented(step)):
                errors.append(f"{workflow}: `{title}` writes `--dry-run` in the command; a release runs the same command and must publish")
            settings = [match for match in map(DRY_RUN_ENV.match, step.splitlines()) if match]
            if not settings:
                errors.append(f"{workflow}: `{title}` has no NPM_CONFIG_DRY_RUN in its `env:`")
            for setting in settings:
                value = setting.group(2)
                expression = re.fullmatch(r"\$\{\{\s*(.*?)\s*\}\}", value)
                for label, context, want in DRY_RUN_SCENARIOS:
                    try:
                        got = _render(_Cond(expression.group(1), context).parse()) if expression else value.strip("\"'")
                    except ValueError as error:
                        errors.append(f"{workflow}: `{title}`: `{value}` cannot be read ({error})")
                        break
                    if got != want:
                        errors.append(f"{workflow}: `{title}`: {setting.group(1)} must read `{want}` for {label}, reads `{got}`")
        if publishes and name != "publish":
            errors.append(f"{workflow}: `npm publish` belongs to the `publish` job, found in `{name}`")
    return errors


def dry_run_setting_errors(text: str, workflow: str) -> list[str]:
    """npm's dry run is set on the five publish steps and nowhere else: on a job or the workflow it would also stop
    `npm install -g npm@…` from installing in a dry run; the other ways in are another step's `env:`, a write to
    `$GITHUB_ENV`, `npm config set dry-run` (any options, any alias) and a `dry-run=` entry written into an `.npmrc`. The name is read in any case and as `dry_run` or `dry-run`."""
    allowed: set[int] = set()
    position = 0
    for step in _steps(text):
        if _publishes(step):
            allowed.update(position + offset for offset, line in enumerate(step.split("\n")) if DRY_RUN_ENV.match(line))
        position += step.count("\n") + 1
    errors: list[str] = []
    for number, line in enumerate(text.splitlines()):
        if number not in allowed and not line.lstrip().startswith("#") and DRY_RUN_SETTING.search(line):
            errors.append(f"{workflow}:{number + 1}: npm's dry run is set on the `npm publish` steps only: `{line.strip()}`")
    return errors


def _run_script(step: str) -> str:
    """The body of a step's `run:` (block scalar or one line), comments included."""
    lines = step.splitlines()
    for index, line in enumerate(lines):
        match = re.match(r"^(\s*)(- )?run:[ \t]*(.*)$", line)
        if not match:
            continue
        key_indent = len(match.group(1)) + (2 if match.group(2) else 0)
        if not re.fullmatch(r"[|>][+-]?\d*", match.group(3).strip()):
            return match.group(3)
        body: list[str] = []
        for follow in lines[index + 1 :]:
            if follow.strip() and len(follow) - len(follow.lstrip()) <= key_indent:
                break
            body.append(follow)
        return "\n".join(body)
    return ""


def _whoami_calls(script: str) -> list[int]:
    """The line (0-based) of every `npm … whoami` in a shell script, whatever its form: in a simple command an unquoted
    `npm` word followed by a `whoami` word is a call, so an assignment, `env`, `command`, `timeout 30`, `time`, `exec` in
    front and options (`--loglevel=error`, `--registry <url>`) in between do not matter. Text in quotes and comments is
    not read; `$( )` and backticks are, quotes or not. Line continuations join."""
    calls: list[int] = []
    heredocs: list[str] = []
    saved: list[tuple[list[tuple[str, int]], str, bool, int]] = []
    modes = ["code"]
    words: list[tuple[str, int]] = []
    word = ""
    open_word = False
    word_line = 0
    line = 0

    def end_word() -> None:
        nonlocal word, open_word
        if open_word:
            words.append((word, word_line))
        word, open_word = "", False

    def end_command() -> None:
        nonlocal words
        end_word()
        for index, (first, first_line) in enumerate(words):
            if first.rsplit("/", 1)[-1] == "npm" and any(later == "whoami" for later, _ in words[index + 1 :]):
                calls.append(first_line)
                break
        words = []

    def add(char: str) -> None:
        nonlocal word, open_word, word_line
        if not open_word:
            open_word, word_line = True, line
        word += char

    def open_substitution(kind: str) -> None:
        nonlocal words, word, open_word, word_line
        saved.append((words, word, open_word, word_line))
        words, word, open_word = [], "", False
        modes.append(kind)

    def close_substitution() -> None:
        nonlocal words, word, open_word, word_line
        end_command()
        words, word, open_word, word_line = saved.pop()
        modes.pop()
        add("\0")

    i = 0
    while i < len(script):
        char = script[i]
        mode = modes[-1]
        pair = script[i : i + 2]
        if mode == "sq":
            if char == "'":
                modes.pop()
                add("\0")
            elif char == "\n":
                line += 1
        elif mode == "dq":
            if char == '"':
                modes.pop()
                add("\0")
            elif char == "\\" and i + 1 < len(script):
                line += script[i + 1] == "\n"
                i += 1
            elif pair == "$(":
                open_substitution("paren")
                i += 1
            elif pair == "${":
                open_substitution("brace")
                i += 1
            elif char == "`":
                open_substitution("bt")
            elif char == "\n":
                line += 1
        else:
            if char == "\\" and i + 1 < len(script):
                if script[i + 1] == "\n":
                    line += 1
                else:
                    add(script[i + 1])
                i += 1
            elif char == "'":
                modes.append("sq")
            elif char == '"':
                modes.append("dq")
            elif pair == "$(":
                open_substitution("paren")
                i += 1
            elif pair == "${":
                open_substitution("brace")
                i += 1
            elif char == "}" and mode == "brace":
                close_substitution()
            elif pair == "<<":
                end_word()
                if script[i : i + 3] == "<<<":
                    i += 2
                else:
                    k = i + 2
                    if script[k : k + 1] == "-":
                        k += 1
                    while k < len(script) and script[k] in " \t":
                        k += 1
                    delimiter = ""
                    while k < len(script) and script[k] not in " \t\n;&|<>()":
                        if script[k] not in "'\"\\":
                            delimiter += script[k]
                        k += 1
                    heredocs.append(delimiter)
                    i = k - 1
            elif char in "<>":
                end_word()
            elif char == "`":
                if mode == "bt":
                    close_substitution()
                else:
                    open_substitution("bt")
            elif char == "(":
                end_command()
                modes.append("sub")
            elif char == ")":
                if mode == "paren":
                    close_substitution()
                else:
                    end_command()
                    if mode == "sub":
                        modes.pop()
            elif char == "#" and not open_word and mode != "brace":
                while i + 1 < len(script) and script[i + 1] != "\n":
                    i += 1
            elif char in " \t":
                end_word()
            elif char == "\n":
                end_command()
                line += 1
                while heredocs:
                    delimiter = heredocs.pop(0)
                    j = i + 1
                    while j < len(script):
                        eol = script.find("\n", j)
                        eol = len(script) if eol < 0 else eol
                        done = script[j:eol].strip() == delimiter
                        line += eol < len(script)
                        j = eol + 1
                        if done:
                            break
                    i = j - 1
            elif char in ";&|":
                end_command()
            else:
                add(char)
        i += 1
    while saved:
        close_substitution()
    end_command()
    return calls


_TARBALL_ASSIGN = re.compile(r"(?:^|[;&|(){]|\bthen\b|\bdo\b|\belse\b)[ \t]*(?:(?:export|declare|typeset|readonly|local)\b(?:[ \t]+-[A-Za-z]+)*[ \t]+)?TARBALL=(\S*)", re.MULTILINE)
_TARBALL_OTHER_SOURCE = re.compile(r"\bfor[ \t]+TARBALL\b|\bread\b[^\n;&|]*\bTARBALL\b|\bprintf[ \t]+-v[ \t]+TARBALL\b|\b(?:mapfile|readarray)\b[^\n;&|]*\bTARBALL\b|\bTARBALL\+=")


def tarball_errors(text: str, workflow: str) -> list[str]:
    """npm reads `a/b.tgz` as the GitHub shorthand `owner/repo` and runs `git ls-remote` (0.42.0's tag run stopped at its first
    publish so); a path is a tarball only with `./`, `../` or `/` in front. Each publish step of `npm publish "$TARBALL"` assigns
    TARBALL in its own `run:` a value that starts so, whatever the quotes, `export`/`declare`/`readonly`/`local` in front.
    A value that starts with a command substitution cannot be read and is refused; so is any other source of TARBALL: the
    step's `env:`, `$GITHUB_ENV`, `for`, `read` and `printf -v`."""
    errors: list[str] = []
    for step in _steps(text):
        title = step.splitlines()[0].strip()
        code = "\n".join(_uncommented(step))
        if "GITHUB_ENV" in code and "TARBALL" in code:
            errors.append(f"{workflow}: `{title}` writes TARBALL through $GITHUB_ENV; the publish step must assign it itself")
        if not re.search(r"\bnpm[ \t]+publish\b[^\n]*\$\{?TARBALL\b", code):
            continue
        if re.search(r"^\s+[\"']?TARBALL[\"']?:", code, re.MULTILINE):
            errors.append(f"{workflow}: `{title}` takes TARBALL from its `env:`; the publish step must assign it in its script")
        script = "\n".join(_uncommented(_run_script(step)))
        if _TARBALL_OTHER_SOURCE.search(script):
            errors.append(f"{workflow}: `{title}` takes TARBALL from `for`, `read`, `mapfile`, `+=` or `printf -v`; the publish step must assign it directly")
        values = [match.group(1).lstrip("\"'") for match in _TARBALL_ASSIGN.finditer(script)]
        if not values:
            errors.append(f"{workflow}: `{title}` assigns TARBALL no readable value (npm reads a/b.tgz as a GitHub repo)")
        for value in values:
            if not value.startswith(("./", "../", "/")):
                errors.append(f"{workflow}: `{title}`: TARBALL=\"{value}\" must start with ./, ../ or / (npm reads a/b.tgz as a GitHub repo)")
    return errors


# The output of the `scope` job that every other build job reads, as `needs.scope.outputs.skip` is in each case: only
# an explicit `true` skips; no output, an empty one or the wrong word builds.
SCOPE_SCENARIOS = (
    ("skip=true", "true", False),
    ("skip=false", "false", True),
    ("an empty skip", "", True),
    ("no skip output", None, True),
)


def _triggers(text: str) -> dict[str, str]:
    """The keys under `on:`, each with what is written after it and below it."""
    lines = text.splitlines()
    start = next((i for i, line in enumerate(lines) if line.rstrip() == "on:"), None)
    triggers: dict[str, str] = {}
    if start is None:
        return triggers
    name = ""
    for line in lines[start + 1 :]:
        if line and not line.startswith((" ", "#")):
            break
        found = re.match(r"^  ([\w-]+):(.*)$", line)
        if found:
            name = found.group(1)
            triggers[name] = found.group(2)
        elif name and line.startswith("    "):
            triggers[name] += "\n" + line
    return triggers


FOLLOW_COMMAND = 'python3 scripts/release-build.py find --repo "$GITHUB_REPOSITORY"'


def scope_errors(text: str, workflow: str) -> list[str]:
    """build-native.yml runs on a push to main or to a `release/` branch and by hand, for no pull request (a release build takes
    longer than a pull request's verdict may), and builds when its `scope` job says so, never by a `paths:` filter (GitHub reads
    the first 3,000 changed files only: 0.42's 4,043-file release skipped the build). Every job but `scope` and `safety` waits for
    `scope` and runs unless its `skip` output is exactly `true`, so a missing output, a wrong name or an empty value builds,
    and a job that needs a positive value to run is refused."""
    errors: list[str] = []
    triggers = _triggers(text)
    for name in ("pull_request", "pull_request_target"):
        if name in triggers:
            errors.append(f"{workflow}: `{name}` must not run this workflow: no pull request waits for a release build; a release branch's pushes build it")
    push = triggers.get("push", "")
    branches = re.search(r"^    branches:[ \t]*\[(.*)\][ \t]*$", push, re.MULTILINE)
    if not branches or {branch.strip().strip("\"'") for branch in branches.group(1).split(",")} != {"main", "release/**"}:
        errors.append(f'{workflow}: `push` must name `branches: [main, "release/**"]`: a release branch builds what publish.yml fetches, main saves the caches')
    if re.search(r"\bpaths(?:-ignore)?\b", push):
        errors.append(f"{workflow}: `push` has a `paths` or `paths-ignore` filter; the `scope` job decides what builds")
    if "workflow_dispatch" not in triggers:
        errors.append(f"{workflow}: `workflow_dispatch` must run this workflow (an expired or missing build is made by hand)")
    scope = _job_block(text, "scope")
    if not scope:
        errors.append(f"{workflow}: no `scope` job to decide whether the builds run")
    else:
        if _field(scope, "if") is not None or any(_step_condition(step) is not None for step in _steps(scope)):
            errors.append(f"{workflow}: the `scope` job and its steps have no `if:`; a skipped `scope` skips every build job (only an explicit skip=true skips)")
        if _field(scope, "timeout-minutes") != "5":
            errors.append(f"{workflow}: the `scope` job has `timeout-minutes: 5`")
        for output in ("skip", "mode", "exclude", "key"):
            if not re.search(rf"^    outputs:\n(?:      .*\n)*?      {output}:", scope + "\n", re.MULTILINE):
                errors.append(f"{workflow}: the `scope` job must output `{output}`")
    follow = _job_block(text, "follow")
    code = "\n".join(_uncommented(follow))
    # The whole `run:`: one line, and no line indented under it that would continue it.
    command = re.search(rf"^        run: {re.escape(FOLLOW_COMMAND)}[ \t]*$(?!(?:\n[ \t]*)*\n {{9}})", code, re.MULTILINE)
    if not follow or "scope" not in _needs(follow) or not command:
        errors.append(f"{workflow}: a `follow` job must wait for `scope` and have a step with `run: {FOLLOW_COMMAND}` and nothing else: a commit that follows another's build shows how it ends")
    else:
        if re.search(r"^(?:      - |        )if[ \t]*:|^[ \t]*(?:- )?continue-on-error[ \t]*:", code, re.MULTILINE):
            errors.append(f"{workflow}: job `follow` has no `continue-on-error` and its steps no `if:`: it fails when the build it follows did")
        condition = _field(follow, "if") or ""
        for mode in ("follow", "release", "skip", None):
            try:
                got = _reads(condition, {"needs.scope.outputs.mode": mode, "needs.scope.outputs.skip": None if mode is None else str(mode != "release").lower()})
            except ValueError as error:
                errors.append(f"{workflow}: job `follow`: the condition `{condition}` cannot be read ({error})")
                break
            if got != (mode == "follow"):
                errors.append(f"{workflow}: job `follow` must {'run' if mode == 'follow' else 'be skipped'} when `scope` says {mode}")
    for name in _job_names(text):
        if name in ("scope", "safety", "follow"):
            continue
        job = _job_block(text, name)
        if "scope" not in _needs(job):
            errors.append(f"{workflow}: job `{name}` must wait for `scope` (needs: {sorted(_needs(job))})")
        condition = _field(job, "if")
        if condition is None:
            errors.append(f"{workflow}: job `{name}` has no `if:` that skips it when `scope` says skip")
            continue
        for label, value, want in SCOPE_SCENARIOS:
            try:
                got = _truthy(_Cond(_unwrap(condition), {"needs.scope.outputs.skip": value, "needs.scope.outputs.mode": None}).parse())
            except ValueError as error:
                errors.append(f"{workflow}: job `{name}`: the condition `{condition}` cannot be read ({error})")
                break
            if got != want:
                errors.append(f"{workflow}: job `{name}`: the condition `{condition}` must {'build' if want else 'skip'} for {label}")
    return errors


def preflight_errors(text: str, workflow: str) -> list[str]:
    """The pre-flight runs in a dry run too; `npm whoami` only while some package is not on npm; a recovery with
    dry_run fails early."""
    errors: list[str] = []
    publish = _job_block(text, "publish")
    step = _step_block(publish, "Pre-flight npm release state (fresh-release gate + recovery + first-publish token)")
    if not step:
        return [f"{workflow}: the publish job has no pre-flight step"]
    if _step_condition(step) is not None:
        errors.append(f"{workflow}: the pre-flight is read-only and runs in a dry run: it has no `if:`")
    if "npm view" not in step:
        errors.append(f"{workflow}: the pre-flight must ask npm (`npm view`) whether each package exists")
    script = _run_script(step)
    stack: list[tuple[str, bool]] = []  # (condition, in its then-branch)
    guarded_at: list[bool] = []  # per line of the script: inside `if [ -n "$ABSENT" ]; then`
    for raw in script.splitlines():
        line = raw.strip()
        guarded_at.append(any(cond == '[ -n "$ABSENT" ]' and then for cond, then in stack))
        if re.match(r"^if .*; then$", line):
            stack.append((line[3:-6].strip(), True))
        elif line.startswith("elif ") or line == "else":
            if stack:
                stack[-1] = (stack[-1][0], False)
        elif line == "fi" and stack:
            stack.pop()
    calls = _whoami_calls(script)
    unguarded = [line for line in calls if not guarded_at[line]]
    if not calls:
        errors.append(f"{workflow}: the pre-flight must run `npm whoami` while a package is missing from npm (a first publish needs the token)")
    elif unguarded:
        errors.append(f"{workflow}: every `npm whoami` in the pre-flight must run only under `if [ -n \"$ABSENT\" ]; then` (a package of the set is not on npm); once all are, trusted publishing needs no token ({len(unguarded)} of {len(calls)} do not)")
    read_version = _job_block(text, "read-version")
    refuse = next((s for s in _steps(read_version) if "DRY_RUN" in s and "RECOVERY" in s), "")
    if not refuse or "exit 1" not in refuse or '"${RECOVERY:-false}" = "true"' not in refuse or '"${DRY_RUN:-false}" = "true"' not in refuse:
        errors.append(f"{workflow}: read-version must fail early on recovery=true with dry_run=true (a step reading RECOVERY and DRY_RUN and exiting 1)")
    return errors


NEXT_TAG_STEP = "Move a stale next dist-tag past the stable release"


def next_tag_errors(text: str, workflow: str) -> list[str]:
    """A stable release moves a `next` dist-tag that ranks below it (#171): one step, after every publish step of the
    `publish` job, that runs scripts/next-dist-tag.py, reads dry_run from its env (no `if:` on it) and never publishes
    under `latest` by hand."""
    publish = _job_block(text, "publish")
    steps = _steps(publish)
    index = next((i for i, step in enumerate(steps) if step.lstrip().startswith(f"- name: {NEXT_TAG_STEP}")), None)
    if index is None:
        return [f"{workflow}: the publish job has no `{NEXT_TAG_STEP}` step"]
    step = steps[index]
    errors: list[str] = []
    last_publish = max((i for i, other in enumerate(steps) if _publishes(other)), default=-1)
    if index < last_publish:
        errors.append(f"{workflow}: `{NEXT_TAG_STEP}` must come after the last publish step")
    script = _run_script(step)
    if "scripts/next-dist-tag.py" not in script:
        errors.append(f"{workflow}: `{NEXT_TAG_STEP}` must run scripts/next-dist-tag.py")
    if "--tag latest" in script or "npm publish" in "\n".join(_uncommented(step)):
        errors.append(f"{workflow}: `{NEXT_TAG_STEP}` must not publish or tag `latest`")
    if not re.search(r"^\s+DRY_RUN: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.dry_run \}\}$", step, re.MULTILINE) or "--dry-run" not in script:
        errors.append(f"{workflow}: `{NEXT_TAG_STEP}` must read dry_run from its env and pass --dry-run to the script")
    return errors


WAIT_STEP = "Wait until npm shows the platform packages"


def npm_wait_errors(text: str, workflow: str) -> list[str]:
    """The launcher is published only once npm shows every platform package of its version (#464): one step of the
    `publish` job between the last platform package and the launcher, that names each of them to scripts/wait-npm.py."""
    steps = _steps(_job_block(text, "publish"))
    index = next((i for i, step in enumerate(steps) if step.lstrip().startswith(f"- name: {WAIT_STEP}")), None)
    if index is None:
        return [f"{workflow}: the publish job has no `{WAIT_STEP}` step"]
    step = steps[index]
    errors: list[str] = []
    published = {}
    for i, other in enumerate(steps):
        package = re.search(r'^\s+PACKAGE: "(@[\w./-]+)"$', other, re.MULTILINE)
        if package and _publishes(other):
            published[package.group(1)] = i
    launcher = published.pop("@monotide/canon", -1)
    if index > launcher or index < max(published.values(), default=-1):
        errors.append(f"{workflow}: `{WAIT_STEP}` must come after the platform packages and before the launcher")
    script = "\n".join(_uncommented(_run_script(step)))
    if "scripts/wait-npm.py" not in script:
        errors.append(f"{workflow}: `{WAIT_STEP}` must run scripts/wait-npm.py")
    if _step_condition(step) is not None or any("continue-on-error" in line for line in _uncommented(step)) or "||" in script:
        errors.append(f"{workflow}: `{WAIT_STEP}` always runs and its failure stops the launcher: no `if:`, no `continue-on-error`, no `||`")
    named = set(re.findall(r"@monotide/[\w-]+", script))
    if named != set(published):
        errors.append(f"{workflow}: `{WAIT_STEP}` waits for {sorted(named)}, the job publishes {sorted(published)} before the launcher")
    if not re.search(r"^\s+DRY_RUN: \$\{\{ github\.event_name == 'workflow_dispatch' && inputs\.dry_run \}\}$", step, re.MULTILINE) or "--dry-run" not in script:
        errors.append(f"{workflow}: `{WAIT_STEP}` must read dry_run from its env and pass --dry-run to the script")
    return errors


def timeout_errors(text: str, workflow: str) -> list[str]:
    """Every job has `timeout-minutes`, a positive multiple of 5 (three times the longest measured run, rounded up to 5). A job that calls a reusable
    workflow (`uses:`) takes none (GitHub rejects the key there): the called workflow's own job limits it, and `ci_call_errors` holds the call itself."""
    errors: list[str] = []
    for name in _job_names(text):
        job = _job_block(text, name)
        if _field(job, "uses") is not None:
            continue
        value = _field(job, "timeout-minutes")
        if value is None:
            errors.append(f"{workflow}: job `{name}` has no `timeout-minutes` (the default holds a runner for 6 hours)")
        elif not value.isdigit() or int(value) <= 0 or int(value) % 5 or int(value) > 360:
            errors.append(f"{workflow}: job `{name}` has `timeout-minutes: {value}`; the rule is a positive multiple of 5")
    return errors


STATUS_FUNCTION = re.compile(r"\b(?:always|cancelled|failure)\(\)")


def silent_skip_errors(text: str, workflow: str) -> list[str]:
    """A job whose `if` calls no status function is skipped when any job above it, not only one it names in `needs`, was skipped or
    failed. A job with a status function runs past such a job, so what waits for it needs one too: else it is skipped although all
    it waits for is green. 0.62.0's suite passed and left no record that way."""
    jobs = {name: _job_block(text, name) for name in _job_names(text)}
    guarded = {name for name, job in jobs.items() if STATUS_FUNCTION.search(_field(job, "if") or "")}

    def above(name: str, seen: set[str]) -> set[str]:
        for parent in _needs(jobs.get(name, "")) - seen:
            seen.add(parent)
            above(parent, seen)
        return seen

    return [
        f"{workflow}: job `{name}` waits for `{sorted(past)[0]}`, which runs past a skipped or failed job, and calls no status function in its `if`: "
        "GitHub skips it with that job; write `!cancelled() && ...`"
        for name in jobs
        if name not in guarded and (past := above(name, set()) & guarded)
    ]


PACK_JOB = "packs"
REQUIRED_JOB = "required"
PACK_ACTION = "monotide-haus/ci/actions/pack-check"
PACKS = ("writing", "rust", "docs", "cli-design")
PACK_NAMES = {"rust": "rust pack (lints, code rules, crate layers)"}
PACK_JOB_KEYS = {"name", "runs-on", "timeout-minutes", "steps"}
# The job `required` as it has to read, comments and action SHAs aside: any other `if`, `env`, `run`, name or key may let a red run pass.
REQUIRED_CHECKS = """\
  required:
    name: Required checks
    needs: [safety, chart, man-check, packs]
    if: ${{ always() && github.event_name == 'pull_request' }}
    runs-on: ubuntu-26.04
    timeout-minutes: 120
    permissions:
      actions: read
      contents: read
      pull-requests: read
    steps:
      - name: Every other job of PR Guard succeeded
        env:
          RESULTS: ${{ toJSON(needs) }}
        run: |
          set -euo pipefail
          jq -r 'to_entries[] | "\\(.key): \\(.value.result)"' <<< "$RESULTS"
          jq -e 'length > 0 and all(.[]; .result == "success")' <<< "$RESULTS" > /dev/null
      - uses: actions/checkout@SHA
      - name: Wait for Test at the head sha
        env:
          GH_TOKEN: ${{ github.token }}
          REPO: ${{ github.repository }}
          PR: ${{ github.event.pull_request.number }}
          SHA: ${{ github.event.pull_request.head.sha }}
        run: python3 scripts/pr-aggregate.py --repo "$REPO" --pr "$PR" --sha "$SHA" --poll-seconds 10
      - name: A cancelled run does not pass
        if: ${{ cancelled() }}
        run: exit 1"""
GATE_LAYER = ["- name: gate", 'paths: ["crates/canon-gate"]', "mayImport: [model, store]"]


def _code(block: str) -> list[str]:
    """The lines of a block without comment and blank lines, a pinned action's SHA and version comment as `@SHA`."""
    return [re.sub(r"@[0-9a-f]{40}(?: +#.*)?$", "@SHA", line.rstrip()) for line in block.splitlines() if line.strip() and not line.lstrip().startswith("#")]


def _pack_step(pack: str) -> list[str]:
    # the first pack needs no status function; each later one runs after a failed one
    condition = [] if pack == PACKS[0] else ["        if: ${{ !cancelled() }}"]
    return [f"      - name: {PACK_NAMES.get(pack, f'{pack} pack')}", *condition, f"        uses: {PACK_ACTION}@SHA", "        with:", f"          pack: {pack}"]


def layer_errors(packs_text: str) -> list[str]:
    """The layer rule `canon-gate` rests on is declared: without `layers:` the rust pack checks none and stays green."""
    rust = re.search(r"^  rust:\n((?:(?:   .*)?\n)*)", packs_text, re.MULTILINE)
    lines = [line.strip() for line in _code(rust.group(1) if rust else "")]
    if "layers:" in lines and GATE_LAYER[0] in lines[lines.index("layers:") :]:
        start = lines.index(GATE_LAYER[0], lines.index("layers:"))
        end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith("- name:") or lines[i].endswith(":")), len(lines))
        if lines[start:end] == GATE_LAYER:
            return []
    return [f".agent-packs.yaml: the rust pack's `layers:` must hold the layer `gate` as {'; '.join(GATE_LAYER)}"]


def pack_errors(text: str, workflow: str, packs_text: str) -> list[str]:
    """#216: the job `packs` runs every pack on every pull request, and `required` fails unless it and every other job of the
    workflow succeeded, a cancelled run included. `packs` builds and runs this repository's code, so it holds no secret and
    leaves no token in the checkout, the workflow grants reading only, and no `pull_request_target` runs it."""
    errors = layer_errors(packs_text)
    job = _job_block(text, PACK_JOB)
    if not job:
        return [*errors, f"{workflow}: no `{PACK_JOB}` job (the agent pack checks)"]
    ran = [_code(step) for step in _steps(job) if any(PACK_ACTION in line for line in _code(step))]
    if ran != [_pack_step(pack) for pack in PACKS]:
        errors.append(
            f"{workflow}: job `{PACK_JOB}` must run the packs {', '.join(PACKS)} with `{PACK_ACTION}@<SHA>`, one step each and nothing "
            "beside `name`, `uses`, `with.pack` and, after the first, `if: ${{ !cancelled() }}`"
        )
    keys = set(re.findall(r"^    ([\w-]+):", job, re.MULTILINE))
    if keys - PACK_JOB_KEYS or any("continue-on-error" in line for line in _code(job)):
        errors.append(f"{workflow}: job `{PACK_JOB}` runs on every pull request and its failure fails it: no job key but {', '.join(sorted(PACK_JOB_KEYS))}, no `continue-on-error`")
    if re.search(r"\bsecrets\b|github\.token|GITHUB_TOKEN", "\n".join(_uncommented(job))):
        errors.append(f"{workflow}: job `{PACK_JOB}` runs this repository's code: no secret, no token")
    if not any("actions/checkout@" in step and _with_value(step, "persist-credentials") == "false" for step in _steps(job)):
        errors.append(f"{workflow}: job `{PACK_JOB}` must check out with `persist-credentials: false`")
    if re.findall(r"^permissions:.*\n(?:  .*\n)*", text, re.MULTILINE) != ["permissions:\n  contents: read\n"]:
        errors.append(f"{workflow}: the workflow's permissions are `contents: read` and nothing else")
    if "pull_request_target" in _triggers(text):
        errors.append(f"{workflow}: `pull_request_target` would run a fork's code with this repository's secrets")
    required = _job_block(text, REQUIRED_JOB)
    others = set(_job_names(text)) - {REQUIRED_JOB}
    if _needs(required) != others:
        errors.append(f"{workflow}: job `{REQUIRED_JOB}` must need every other job ({', '.join(sorted(others))}): a red job outside it blocks no merge")
    if _code(required) != REQUIRED_CHECKS.splitlines():
        errors.append(f"{workflow}: job `{REQUIRED_JOB}` differs from `REQUIRED_CHECKS`: a skipped, renamed or lenient required check lets a red run pass")
    return errors


# ---------------------------------------------------------------------------
# 0.44 build once: build-native.yml is the one place anything is compiled; publish.yml fetches the artifacts of its run
# (`fetch-build`), checks them against the attested manifest and uploads them again for its own jobs.
# ---------------------------------------------------------------------------

FETCH_JOB = "fetch-build"
MANIFEST_JOB = "manifest"
MAN_ARTIFACT = "man-pages"
MANIFEST_ARTIFACT = "build-manifest-"
BINARY_ARTIFACT = "canon-binary-"
ATTEST_ACTION = "actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8"
COMPILE_WORD = re.compile(r"\b(?:cargo|rustup|rustc)\b|setup-rust")
BUILD_RETENTION = ((BINARY_ARTIFACT, 14), (MAN_ARTIFACT, 14), (MANIFEST_ARTIFACT, 14), ("canon-server-", 14), ("dashboard-app", 1))
PUBLISH_RETENTION = ((BINARY_ARTIFACT, 7), ("canon-server-", 7), (MAN_ARTIFACT, 7), ("npm-tarballs", 30))


def _permissions(job: str) -> dict[str, str]:
    """A job's own `permissions:` block (4-space indent) as scope: access."""
    lines = job.splitlines()
    for index, line in enumerate(lines):
        if re.match(r"^    permissions:\s*$", line):
            found: dict[str, str] = {}
            for follow in lines[index + 1 :]:
                item = re.match(r"^      ([\w-]+):\s*(\S+)\s*$", follow)
                if not item:
                    break
                found[item.group(1)] = item.group(2)
            return found
    return {}


def _uses_steps(job: str, action: str) -> list[str]:
    return [step for step in _steps(job) if re.search(rf"^\s+(?:- )?uses:\s*actions/{action}@", step, re.MULTILINE)]


def _with_value(step: str, key: str) -> str | None:
    match = re.search(rf"^\s+{re.escape(key)}:[ \t]*(.*?)[ \t]*$", step, re.MULTILINE)
    return match.group(1).strip("\"'") if match else None


def _artifact_names(job: str, action: str) -> set[str]:
    """The artifact names a job's upload or download steps use; `${{ matrix.settings.target }}` is every target."""
    names: set[str] = set()
    for step in _uses_steps(job, action):
        name = _with_value(step, "name")
        if name is None:
            continue
        if "${{ matrix.settings.target }}" in name:
            names |= {name.replace("${{ matrix.settings.target }}", target) for target in EXPECTED_TARGETS}
        else:
            names.add(name)
    return names


def no_compile_errors(text: str, workflow: str) -> list[str]:
    """publish.yml compiles nothing: no cargo, rustup, rustc, setup-rust, dashboard build, `host:` matrix row, build job
    (`dashboard`, `man`, `build`), and no `CARGO_*` or `MACOSX_DEPLOYMENT_TARGET` in its top-level env."""
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        source = _source_line(line)
        if COMPILE_WORD.search(source):
            errors.append(f"{workflow}:{number}: this workflow compiles nothing (build-native.yml does); `{source.strip()}`")
        if DASHBOARD_BUILD_CMD in source:
            errors.append(f"{workflow}:{number}: the dashboard app is built by build-native.yml only")
        if re.match(r"^\s*(?:-\s*)?host:", source):
            errors.append(f"{workflow}:{number}: a `host:` matrix row is a build row; builds belong to build-native.yml")
    for job in ("dashboard", "man", "build"):
        if _job_block(text, job):
            errors.append(f"{workflow}: job `{job}` is a build job; builds belong to build-native.yml")
    for key in top_level_env(text):
        if key.startswith("CARGO_") or key == "MACOSX_DEPLOYMENT_TARGET":
            errors.append(f"{workflow}: env {key} is a build setting; it belongs to build-native.yml")
    return errors


def artifact_contract_errors(build_text: str, publish_text: str) -> list[str]:
    """What build-native.yml uploads and what publish.yml downloads from it are one set of names: per target
    `canon-binary-<target>`, `man-pages` and a `build-manifest-` name; and every binary or man pages download of the
    other jobs of publish.yml is a name `fetch-build` uploaded again."""
    errors: list[str] = []
    uploads = _artifact_names(build_text, "upload-artifact")
    fetch = _job_block(publish_text, FETCH_JOB)
    downloads = _artifact_names(fetch, "download-artifact")
    wanted = [f"{BINARY_ARTIFACT}{target}" for target in EXPECTED_TARGETS] + [MAN_ARTIFACT]
    for name in wanted:
        if name not in uploads:
            errors.append(f"build-native.yml: no upload of `{name}`")
        if name not in downloads:
            errors.append(f"publish.yml: `{FETCH_JOB}` does not download `{name}`")
    if not any(name.startswith(MANIFEST_ARTIFACT) for name in uploads):
        errors.append(f"build-native.yml: no upload named `{MANIFEST_ARTIFACT}<key>`")
    if not any(name.startswith(MANIFEST_ARTIFACT) for name in downloads):
        errors.append(f"publish.yml: `{FETCH_JOB}` does not download a `{MANIFEST_ARTIFACT}<key>` artifact")
    for name in sorted(downloads):
        prefix = name.split("${{", 1)[0]
        found = any(up.startswith(prefix) for up in uploads) if "${{" in name else name in uploads
        if not found:
            errors.append(f"publish.yml: `{FETCH_JOB}` downloads `{name}`, which build-native.yml does not upload")
    reuploaded = _artifact_names(fetch, "upload-artifact")
    for job_name in _job_names(publish_text):
        if job_name == FETCH_JOB:
            continue
        for name in sorted(_artifact_names(_job_block(publish_text, job_name), "download-artifact")):
            if (name.startswith(BINARY_ARTIFACT) or name == MAN_ARTIFACT) and name not in reuploaded:
                errors.append(f"publish.yml: job `{job_name}` downloads `{name}`, which `{FETCH_JOB}` does not upload again")
    return errors


SERVER_ARTIFACT = "canon-server-"
SERVER_TARGETS = ("x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl")
# What the image is made of: `canon-server-<target>`, the web pages, and the canon binaries the server runs.
IMAGE_ARTIFACTS = (*(f"{SERVER_ARTIFACT}{target}" for target in (*SERVER_TARGETS, "web")), *(f"{BINARY_ARTIFACT}{target}" for target in SERVER_TARGETS))
# A trial (`X.Y.Z-trial.N`) is the image and the chart alone (publish.yml, "Trials").
NOT_A_TRIAL = "${{ needs.read-version.outputs.trial != 'true' }}"
NPM_JOBS = ("package", "smoke-binary", "smoke-install", "publish")
STABLE_ONLY = 'if [[ "$VERSION" != *-* ]]; then'
DEPLOYABLE_JOBS = ("image", "chart")
DEPLOYABLE_PUSH = {"image": "docker buildx build", "chart": "helm push"}


def deployable_errors(build_text: str, publish_text: str, workflows: dict[str, str]) -> list[str]:
    """The canon server image and the canon-remote chart (0.51): build-native.yml uploads `canon-server-<target>` for the
    two Linux musl targets and `canon-server-web`, `fetch-build` downloads them from its run (verified by the manifest) and uploads them
    again, `image` takes them and the two canon binaries from there; a version with a hyphen never becomes `latest`; `image` and `chart` are the only jobs of any workflow with `packages: write`, wait for
    `read-version` (and `chart` for `image`). The npm `publish` waits for neither: no npm package reads them, and a fault of
    the image registry must not hold npm back; each registry call goes through scripts/retry-transient.sh. Each pushes in the one step that reads
    DRY_RUN from the dry-run input, and only on its non-dry-run branch."""
    errors: list[str] = []
    uploads = _artifact_names(build_text, "upload-artifact")
    fetch = _job_block(publish_text, FETCH_JOB)
    fetched, reuploaded = _artifact_names(fetch, "download-artifact"), _artifact_names(fetch, "upload-artifact")
    for name in IMAGE_ARTIFACTS:
        if name not in uploads:
            errors.append(f"build-native.yml: no upload of `{name}` (part of the canon server image)")
        if name not in fetched or name not in reuploaded:
            errors.append(f"publish.yml: `{FETCH_JOB}` must download `{name}` from the build-native run and upload it again")
        if name not in _artifact_names(_job_block(publish_text, "image"), "download-artifact"):
            errors.append(f"publish.yml: job `image` does not download `{name}`")
    for name, text in workflows.items():
        for job_name in _job_names(text):
            granted = _permissions(_job_block(text, job_name)).get("packages")
            wanted = "write" if name == "publish.yml" and job_name in DEPLOYABLE_JOBS else None
            if granted != wanted and not (granted == "read" and wanted is None):
                errors.append(f"{name}: job `{job_name}` has `packages: {granted}`; `packages: write` belongs to publish.yml's {' and '.join(DEPLOYABLE_JOBS)} alone")
        if re.search(r"^\s+packages:\s*write", text.split("\njobs:", 1)[0], re.MULTILINE):
            errors.append(f"{name}: the workflow-level permissions must not grant `packages: write`")
    for job_name in DEPLOYABLE_JOBS:
        job = _job_block(publish_text, job_name)
        if not job:
            errors.append(f"publish.yml: no `{job_name}` job (the canon server's deployables go out with the CLI)")
            continue
        wanted_needs = {"read-version"} | ({"image"} if job_name == "chart" else {FETCH_JOB})
        if not wanted_needs <= _needs(job):
            errors.append(f"publish.yml: job `{job_name}` must wait for {sorted(wanted_needs)}")
        pushes = [step for step in _steps(job) if any(DEPLOYABLE_PUSH[job_name] in line for line in _uncommented(step))]
        if len(pushes) != 1:
            errors.append(f"publish.yml: job `{job_name}` must push in one step (found {len(pushes)})")
            continue
        step = pushes[0]
        if "DRY_RUN: ${{ github.event_name == 'workflow_dispatch' && inputs.dry_run }}" not in step:
            errors.append(f"publish.yml: the push step of `{job_name}` must read `DRY_RUN: ${{{{ github.event_name == 'workflow_dispatch' && inputs.dry_run }}}}`")
        script = _run_script(step)
        for line in _uncommented(script):
            if re.search(r"\blatest\b", line) and not line.strip().startswith(STABLE_ONLY):
                errors.append(f"publish.yml: `{job_name}` may name `latest` only behind `{STABLE_ONLY}`: `{line.strip()}`")
        dry = re.search(r'if \[ "\$DRY_RUN" = "true" \]; then\n(.*?)\n\s*else\n', script, re.DOTALL)
        if not dry or "(dry-run)" not in dry.group(1) or re.search(r"--push\b|helm push|docker push|registry login|docker login", dry.group(1)):
            errors.append(f"publish.yml: the push step of `{job_name}` must say `(dry-run)` and push nothing when DRY_RUN is true")
        for line in _uncommented(script):
            if re.search(r'helm push|(?:docker|registry) login|"\$\{build\[@\]\}"', line) and "scripts/retry-transient.sh " not in line:
                errors.append(f"publish.yml: a registry call of `{job_name}` must run through scripts/retry-transient.sh: `{line.strip()}`")
    for job_name in NPM_JOBS:
        if _field(_job_block(publish_text, job_name), "if") != NOT_A_TRIAL:
            errors.append(f"publish.yml: job `{job_name}` must have `if: {NOT_A_TRIAL}`: a trial publishes nothing on npm")
    for job_name in _job_names(publish_text):
        if job_name not in DEPLOYABLE_JOBS and set(DEPLOYABLE_JOBS) & _needs(_job_block(publish_text, job_name)):
            errors.append(f"publish.yml: job `{job_name}` must not wait for {list(DEPLOYABLE_JOBS)}: nothing on npm depends on them")
    return errors


def retention_errors(text: str, workflow: str, rules: tuple[tuple[str, int], ...]) -> list[str]:
    """Every `upload-artifact` step sets `retention-days` (the 90-day default piled up 10GB), by the rule of its name."""
    errors: list[str] = []
    for step in _uses_steps(text, "upload-artifact"):
        name = _with_value(step, "name") or "?"
        value = _with_value(step, "retention-days")
        if value is None or not value.isdigit():
            errors.append(f"{workflow}: the upload of `{name}` has no `retention-days`")
            continue
        for prefix, days in rules:
            if name.startswith(prefix) and int(value) != days:
                errors.append(f"{workflow}: the upload of `{name}` keeps {value} days; the rule is {days}")
    return errors


def manifest_job_errors(text: str, workflow: str) -> list[str]:
    """build-native.yml's `manifest` job waits for `build` and `man`, records and attests the manifest, uploads it under
    `build-manifest-<key>`; the attestation permissions are its alone."""
    errors: list[str] = []
    job = _job_block(text, MANIFEST_JOB)
    if not job:
        return [f"{workflow}: no `{MANIFEST_JOB}` job (the manifest publish.yml finds the build by)"]
    missing = {"build", "man"} - _needs(job)
    if missing:
        errors.append(f"{workflow}: the `{MANIFEST_JOB}` job must wait for {sorted(missing)}")
    permissions = _permissions(job)
    for scope in ("id-token", "attestations"):
        if permissions.get(scope) != "write":
            errors.append(f"{workflow}: the `{MANIFEST_JOB}` job needs `{scope}: write` to attest the manifest")
    for name in _job_names(text):
        if name != MANIFEST_JOB and {"id-token", "attestations"} & {scope for scope, access in _permissions(_job_block(text, name)).items() if access == "write"}:
            errors.append(f"{workflow}: job `{name}` has an attestation permission; only `{MANIFEST_JOB}` does")
    if re.search(r"^\s+(?:id-token|attestations):", text.split("\njobs:", 1)[0], re.MULTILINE):
        errors.append(f"{workflow}: the workflow-level permissions must not grant attestation (only `{MANIFEST_JOB}` does)")
    attest = [step for step in _steps(job) if ATTEST_ACTION in step]
    if not attest:
        errors.append(f"{workflow}: the `{MANIFEST_JOB}` job must attest the manifest with `{ATTEST_ACTION}`")
    elif any(re.search(r"^\s+if:", step, re.MULTILINE) for step in attest):
        errors.append(f"{workflow}: the attest step has no `if:`: publish.yml refuses a manifest without its attestation")
    if "release-build.py record" not in job:
        errors.append(f"{workflow}: the `{MANIFEST_JOB}` job must write the manifest with scripts/release-build.py record")
    if not any((_with_value(step, "name") or "").startswith(MANIFEST_ARTIFACT) for step in _uses_steps(job, "upload-artifact")):
        errors.append(f"{workflow}: the `{MANIFEST_JOB}` job must upload an artifact named `{MANIFEST_ARTIFACT}<key>`")
    return errors


def _floor_targets(step: str) -> dict[str, bool]:
    """target -> whether its check line carries `--page-size skip`, for each `check-release-binary.py` line of a step."""
    found: dict[str, bool] = {}
    for line in step.splitlines():
        source = _source_line(line)
        if "check-release-binary.py" in source:
            target = re.search(r"--target (\S+)", source)
            if target:
                found[target.group(1)] = bool(re.search(r"--page-size[ =]skip\b", source))
    return found


def fetch_build_errors(text: str, workflow: str) -> list[str]:
    """The `fetch-build` job of publish.yml: finds the run, downloads with the run id and a token, verifies before it
    uploads, reads every target's floor (the page size of the aarch64 musl row aside, which `smoke-binary` reads on its
    arm runner), and the jobs after it wait for it."""
    errors: list[str] = []
    job = _job_block(text, FETCH_JOB)
    if not job:
        return [f"{workflow}: no `{FETCH_JOB}` job (it fetches the binaries build-native.yml built)"]
    if _field(job, "runs-on") != "ubuntu-26.04":
        errors.append(f"{workflow}: `{FETCH_JOB}` runs on ubuntu-26.04")
    if "read-version" not in _needs(job):
        errors.append(f"{workflow}: `{FETCH_JOB}` must wait for `read-version`")
    if _field(job, "timeout-minutes") != "60":
        errors.append(f"{workflow}: `{FETCH_JOB}` has `timeout-minutes: 60` (it waits up to 25 minutes each for a suite and a build that are still going)")
    permissions = _permissions(job)
    for scope in ("contents", "actions", "attestations"):
        if permissions.get(scope) != "read":
            errors.append(f"{workflow}: `{FETCH_JOB}` needs `{scope}: read` (found {permissions.get(scope)!r})")
    for scope, access in permissions.items():
        if access != "read":
            errors.append(f"{workflow}: `{FETCH_JOB}` must only read: `{scope}: {access}`")
    steps = _steps(job)
    for step in _uses_steps(job, "download-artifact"):
        name = _with_value(step, "name") or "?"
        for key in ("run-id", "github-token", "repository"):
            if _with_value(step, key) is None:
                errors.append(f"{workflow}: the download of `{name}` in `{FETCH_JOB}` has no `{key}` (it reads another run's artifact)")
        mismatch = _with_value(step, "digest-mismatch")
        if mismatch not in (None, "error"):
            errors.append(f"{workflow}: the download of `{name}` sets `digest-mismatch: {mismatch}`; only `error` (the default) is allowed")
    positions = {key: [i for i, step in enumerate(steps) if marker in step] for key, marker in (
        ("test-gate", "check-test-gate.py publish"), ("find", "release-build.py find"), ("verify", "release-build.py verify"), ("floor", f"- name: {BINARY_CHECK_STEP}"),
    )}
    for key, found in positions.items():
        if len(found) != 1:
            errors.append(f"{workflow}: `{FETCH_JOB}` must have exactly one `{key}` step (found {len(found)})")
    if len(positions["test-gate"]) == 1 and re.search(r"^\s+if:", steps[positions["test-gate"][0]], re.MULTILINE):
        errors.append(f"{workflow}: the full-suite gate step in `{FETCH_JOB}` must run on every release, with no `if:`")
    floor = _step_block(job, BINARY_CHECK_STEP)
    if re.search(r"^\s+if:", floor, re.MULTILINE):
        errors.append(f"{workflow}: step `{BINARY_CHECK_STEP}` in `{FETCH_JOB}` must run for every target, with no `if:`")
    targets = _floor_targets(floor)
    for target in EXPECTED_TARGETS:
        if target not in targets:
            errors.append(f"{workflow}: step `{BINARY_CHECK_STEP}` in `{FETCH_JOB}` does not read {target}")
        elif targets[target] != (target == LG_PAGE_TARGET):
            errors.append(f"{workflow}: `--page-size skip` belongs to {LG_PAGE_TARGET} alone (its page size is read by `smoke-binary` on the arm runner); {target} has {'it' if targets[target] else 'not'}")
    if all(len(found) == 1 for found in positions.values()):
        gate_at, find_at, verify_at, floor_at = positions["test-gate"][0], positions["find"][0], positions["verify"][0], positions["floor"][0]
        downloads = [i for i, step in enumerate(steps) if re.search(r"^\s+(?:- )?uses:\s*actions/download-artifact@", step, re.MULTILINE)]
        if not downloads or not (gate_at < min(downloads) and find_at < min(downloads) and max(downloads) < verify_at):
            errors.append(f"{workflow}: `{FETCH_JOB}` must check the full-suite gate and find the run, then download, then verify")
        for i, step in enumerate(steps):
            if re.search(r"^\s+(?:- )?uses:\s*actions/upload-artifact@", step, re.MULTILINE) and not (i > verify_at and i > floor_at and i > gate_at):
                errors.append(f"{workflow}: `{FETCH_JOB}` uploads before it has verified the full-suite gate, binaries, and floors")
                break
    for name in ("package", "smoke-binary"):
        needs = _needs(_job_block(text, name))
        if FETCH_JOB not in needs or "build" in needs:
            errors.append(f"{workflow}: job `{name}` must wait for `{FETCH_JOB}`, not `build` (needs: {sorted(needs)})")
    smoke = _step_block(_job_block(text, "smoke-binary"), BINARY_CHECK_STEP)
    if not smoke or "check-release-binary.py" not in smoke or '--target "${{ matrix.settings.target }}"' not in smoke:
        errors.append(f"{workflow}: `smoke-binary` must run step `{BINARY_CHECK_STEP}` with scripts/check-release-binary.py --target \"${{{{ matrix.settings.target }}}}\"")
    elif re.search(r"--page-size[ =]skip\b", smoke) or re.search(r"^\s+if:", smoke, re.MULTILINE):
        errors.append(f"{workflow}: the floor check of `smoke-binary` reads the page size and has no `if:` (it is the one place that can)")
    return errors



# ---------------------------------------------------------------------------
# 0.44 CI optimization: build-native.yml builds by `mode`; its caches are saved by a release, main or manual run only; test.yml runs the full
# suite once per code.
# ---------------------------------------------------------------------------

# What `mode` values the jobs of build-native.yml run in (with `skip` false): `man` and `manifest` only in a release (and in a mode this table does not name),
# the others in every mode.
RELEASE_ONLY_JOBS = ("man", "manifest")
EVERY_MODE_JOBS = ("dashboard", "build")
MODE_SCENARIOS = (("release", "release"), ("native", "native"), ("quick", "quick"), ("an unknown mode", "no-such-mode"), ("an empty mode", ""), ("no mode output", None))
SAVE_SCENARIOS = (
    # (label, branch, event, cache-hit, outcome of the clean step, saves)
    ("a push of a release branch", "release/0.44.0", "push", "false", "success", True),
    ("a push of a release branch that found no cache", "release/0.44.0", "push", "", "success", True),
    ("a manual run", "feat/x", "workflow_dispatch", "false", "success", True),
    ("a push to main", "main", "push", "false", "success", True),
    ("a push of a release branch that restored the exact cache", "release/0.44.0", "push", "true", "success", False),
    ("a manual run that restored the exact cache", "feat/x", "workflow_dispatch", "true", "success", False),
    ("a push of a release branch whose clean step failed", "release/0.44.0", "push", "false", "failure", False),
    ("a manual run whose clean step was skipped", "feat/x", "workflow_dispatch", "false", "skipped", False),
)
CACHE_JOBS = ("build", "man")
CACHE_RESTORE = "actions/cache/restore@"
CACHE_SAVE = "actions/cache/save@"


def _step_id(step: str) -> str | None:
    match = re.search(r"^\s+id:[ \t]*(\S+)[ \t]*$", step, re.MULTILINE)
    return match.group(1) if match else None


def mode_job_errors(text: str, workflow: str) -> list[str]:
    """`man` and `manifest` run when `skip` is not `true` and `mode` is not `quick` or `native` (so in `release`, and in a value this workflow does not
    name, and when there is none); `dashboard` and `build` run in every mode: a condition on `mode` there would leave a `quick` run without the app its
    row embeds."""
    errors: list[str] = []
    for name in RELEASE_ONLY_JOBS + EVERY_MODE_JOBS:
        job = _job_block(text, name)
        if not job:
            errors.append(f"{workflow}: no `{name}` job")
            continue
        condition = _field(job, "if")
        if condition is None:
            continue  # `scope_errors` refuses a job with no condition
        for label, mode in MODE_SCENARIOS:
            want = name in EVERY_MODE_JOBS or mode not in ("quick", "native")
            try:
                got = _truthy(_Cond(_unwrap(condition), {"needs.scope.outputs.skip": "false", "needs.scope.outputs.mode": mode}).parse())
            except ValueError as error:
                errors.append(f"{workflow}: job `{name}`: the condition `{condition}` cannot be read ({error})")
                break
            if got != want:
                errors.append(f"{workflow}: job `{name}` must {'run' if want else 'be skipped'} for {label}")
    return errors


def matrix_mode_errors(text: str, workflow: str, exclude_for) -> list[str]:
    """The rows `build` runs by mode: the `exclude` of its matrix is the list `scope` writes (`exclude_for(mode)`, scripts/build-scope.py): `quick` runs the
    x86_64 musl row alone; `native`, `release`, a value this workflow does not name and none run all four."""
    errors: list[str] = []
    build = _job_block(text, "build")
    if not re.search(r"^        exclude:[ \t]*\$\{\{\s*fromJSON\(\s*needs\.scope\.outputs\.exclude\b[^}]*\}\}[ \t]*$", build, re.MULTILINE):
        errors.append(f"{workflow}: the `build` matrix must take its `exclude` from the `scope` output (`exclude: ${{{{ fromJSON(needs.scope.outputs.exclude || '[]') }}}}`)")
        return errors
    rows = matrix_rows(build)
    for label, mode in (("quick", "quick"), ("native", "native"), ("release", "release"), ("an unknown mode", "no-such-mode"), ("an empty mode", "")):
        try:
            excluded = exclude_for(mode)
        except (ValueError, TypeError) as error:
            errors.append(f"{workflow}: the rows of mode {label} cannot be read ({error})")
            continue
        ran = {
            row.get("target", "")
            for row in rows
            if not any(all(row.get(key) == value for key, value in (entry.get("settings") or {}).items()) for entry in excluded)
        }
        want = {"x86_64-unknown-linux-musl"} if mode == "quick" else set(EXPECTED_TARGETS)
        if ran != want:
            errors.append(f"{workflow}: mode {label} must build {sorted(want)}, the rows left are {sorted(ran)}")
    return errors


def cache_save_errors(text: str, workflow: str) -> list[str]:
    """`build` and `man` restore their cache in every run and save it in every run whose restore was no exact match, after the
    artifacts are uploaded and after a clean step (`id: strip`) that succeeded; both steps may fail without failing the job."""
    errors: list[str] = []
    for name in CACHE_JOBS:
        job = _job_block(text, name)
        steps = _steps(job)
        restores = [s for s in steps if CACHE_RESTORE in s]
        saves = [s for s in steps if CACHE_SAVE in s]
        if any(re.search(r"uses:\s*actions/cache@", s) for s in steps):
            errors.append(f"{workflow}: job `{name}` uses `actions/cache`, which saves in every run; it restores with `actions/cache/restore` and saves with `actions/cache/save`")
        if len(restores) != 1 or _step_condition(restores[0]) is not None or _step_id(restores[0]) != "cache":
            errors.append(f"{workflow}: job `{name}` must restore its cache in every run: one `actions/cache/restore` step, `id: cache`, with no `if:`")
        if len(saves) != 1:
            errors.append(f"{workflow}: job `{name}` must have exactly one `actions/cache/save` step (found {len(saves)})")
            continue
        save = saves[0]
        strips = [s for s in steps if "ci-strip-workspace-build.sh" in s and CACHE_SAVE not in s]
        uploads = [i for i, s in enumerate(steps) if re.search(r"^\s+(?:- )?uses:\s*actions/upload-artifact@", s, re.MULTILINE)]
        if len(strips) != 1 or _step_id(strips[0]) != "strip":
            errors.append(f"{workflow}: job `{name}` must clean the build with one step `id: strip` (scripts/ci-strip-workspace-build.sh) before it saves")
            continue
        at = steps.index(save)
        strip_at = steps.index(strips[0])
        if not strip_at < at:
            errors.append(f"{workflow}: job `{name}` saves the cache before it has cleaned the build")
        if not uploads or not min(strip_at, at) > max(uploads):
            errors.append(f"{workflow}: job `{name}` must clean and save after the last artifact upload (cache hygiene must not stop a release)")
        for step, what in ((strips[0], "clean"), (save, "save")):
            if not re.search(r"^\s+continue-on-error:\s*true\s*$", step, re.MULTILINE):
                errors.append(f"{workflow}: the {what} step of `{name}` must have `continue-on-error: true`")
        condition = _step_condition(save)
        if condition is None:
            errors.append(f"{workflow}: the save step of `{name}` has no `if:`; it would save in every run")
            continue
        for label, branch, event, hit, outcome, want in SAVE_SCENARIOS:
            context = {
                "github.ref_name": branch,
                "github.event_name": event,
                "steps.cache.outputs.cache-hit": hit,
                "steps.strip.outcome": outcome,
            }
            try:
                got = _truthy(_Cond(condition, context).parse())
            except ValueError as error:
                errors.append(f"{workflow}: the save step of `{name}`: the condition `{condition}` cannot be read ({error})")
                break
            if got != want:
                errors.append(f"{workflow}: the save step of `{name}` must {'save' if want else 'not save'} for {label}")
    return errors


DEPS_CACHE_JOB = "deps-cache"
# (label, event, ref, whether `deps-cache` runs)
DEPS_CACHE_SCENARIOS = (
    ("a push to main", "push", "refs/heads/main", True),
    ("a manual run of main", "workflow_dispatch", "refs/heads/main", True),
    ("a manual run of another branch", "workflow_dispatch", "refs/heads/feat/x", False),
    ("a pull request", "pull_request", "refs/pull/1/merge", False),
)


def test_cache_errors(text: str, workflow: str) -> list[str]:
    """test.yml's caches are saved by `deps-cache` alone, on main, with no other job above it: main reuses the suite of the release branch, so a job of
    the suite that saved would not run there, and pull requests would compile the dependencies until their limit (0.62.0). It has a row for every
    cache another job restores, and it saves under the key it looked up whenever that key was missing. The one exception is the built tests of
    `corpus`: a push of records to the same pull request takes them, so that job saves them where it runs, under the key of what they are built from."""
    job = _job_block(text, DEPS_CACHE_JOB)
    if not job:
        return [f"{workflow}: missing job `{DEPS_CACHE_JOB}`"]
    errors: list[str] = []
    if _needs(job):
        errors.append(f"{workflow}: `{DEPS_CACHE_JOB}` must wait for no job: one that is skipped would leave main without a cache")
    condition = _field(job, "if")
    for label, event, ref, want in DEPS_CACHE_SCENARIOS:
        try:
            got = _reads(condition, {"github.event_name": event, "github.ref": ref})
        except ValueError as error:
            errors.append(f"{workflow}: `{DEPS_CACHE_JOB}`: condition `{condition}` cannot be read ({error})")
            break
        if got != want:
            errors.append(f"{workflow}: `{DEPS_CACHE_JOB}` must {'run' if want else 'be skipped'} for {label}")
    steps = _steps(job)
    looks = [step for step in steps if CACHE_RESTORE in step and _step_id(step) == "cache"]
    saves = [step for step in steps if CACHE_SAVE in step]
    missed = "steps.cache.outputs.cache-hit != 'true'"
    if len(looks) != 1 or len(saves) != 1 or _step_condition(saves[0]) != missed or _with_value(saves[0], "key") != _with_value(looks[0], "key"):
        errors.append(f"{workflow}: `{DEPS_CACHE_JOB}` must look a key up in one step `id: cache` and save it in one step with `if: {missed}`")
    for name in _job_names(text):
        if name == DEPS_CACHE_JOB:
            continue
        saved = [step for step in _steps(_job_block(text, name)) if CACHE_SAVE in step or "uses: actions/cache@" in step]
        if name == CORPUS_JOB:
            if len(saved) != 1 or CACHE_SAVE not in saved[0] or _with_value(saved[0], "key") != CORPUS_TESTS_KEY or _step_condition(saved[0]) != "steps.tests.outputs.cache-hit != 'true'":
                errors.append(f"{workflow}: `{CORPUS_JOB}` must save one cache, its built tests, as `{CORPUS_TESTS_KEY}` when that key was missing")
        elif saved:
            errors.append(f"{workflow}: job `{name}` saves a cache; only `{DEPS_CACHE_JOB}` may")
    rows = set(re.findall(r"^\s+- cache: (\S+)$", job, re.MULTILINE))
    restored = set(re.findall(r"^\s+key: canon-test-([a-z-]+)-deps-", text, re.MULTILINE))
    if rows != restored:
        errors.append(f"{workflow}: `{DEPS_CACHE_JOB}` saves {sorted(rows)} and the other jobs restore {sorted(restored)}")
    return errors


# test.yml's calls of the stack standard's reusable workflows (monotide-haus/ci, STD-CI): job name -> workflow file.
CI_WORKFLOWS = "monotide-haus/ci/.github/workflows/"
CI_CALLS = {"rust": "rust.yml"}


def ci_call_errors(text: str, workflow: str) -> list[str]:
    """Each job of `CI_CALLS` calls its monotide-haus/ci workflow at a full commit SHA (STD-CI-1), names its runner as a JSON array of labels of
    `ALLOWED_RUNNERS` (STD-CI-2: the input has no default) and `cache: github` (every allowed runner is GitHub-hosted: `node` is the cache of a self-hosted
    runner), and grants `contents: read` and `actions: read` and nothing more (the workflow reads the artifacts API; a nested job cannot hold more than its caller)."""
    errors: list[str] = []
    for name, file in CI_CALLS.items():
        job = _job_block(text, name)
        if not job:
            errors.append(f"{workflow}: no `{name}` job (the call of {CI_WORKFLOWS}{file})")
            continue
        uses = (_field(job, "uses") or "").split(" #")[0].strip()
        if not re.fullmatch(rf"{re.escape(CI_WORKFLOWS + file)}@[0-9a-fA-F]{{40}}", uses):
            errors.append(f"{workflow}: job `{name}` must call `{CI_WORKFLOWS}{file}@<full commit SHA>`, found {uses!r}")
        try:
            labels = json.loads(_with_value(job, "runs-on") or "")
        except json.JSONDecodeError:
            labels = None
        if not isinstance(labels, list) or not labels or not all(isinstance(label, str) for label in labels):
            errors.append(f"{workflow}: job `{name}` must pass `runs-on` as a JSON array of runner labels")
        else:
            for label in labels:
                if label not in ALLOWED_RUNNERS:
                    errors.append(f"{workflow}: job `{name}` runs on `{label}`; the allowed runner labels are {', '.join(ALLOWED_RUNNERS)}")
        if _with_value(job, "cache") != "github":
            errors.append(f"{workflow}: job `{name}` must pass `cache: github` (the allowed runners are GitHub-hosted)")
        if _permissions(job) != {"actions": "read", "contents": "read"}:
            errors.append(f"{workflow}: job `{name}` must grant `actions: read` and `contents: read` and nothing else, found {_permissions(job)}")
    return errors

PLAN_JOB = "plan"
SUITE_JOB = "suite"
CORPUS_JOB = "corpus"
CORPUS_TESTS_KEY = "canon-corpus-tests-${{ steps.built.outputs.key }}"
# The jobs that run only as part of the full suite, and the ones an ordinary pull request may also need. `suite` waits for all.
FULL_ONLY_JOBS = ("rust", "offline", "witness", "bench-shape", "atip")
SHARED_JOBS = ("clippy", "audit", "launcher", "platformer")
PR_FAST_JOBS = ("scope", "rust-fmt-deny", "rust-pr-unit", "rust-pr-tests", "atip-pr")
ATIP_ISSUE_JOB = "atip-l2-issue"
# (label, event, head branch, the pull request's own repository, whether `plan` runs). A skipped `plan` skips every job that reads it.
PLAN_SCENARIOS = (
    ("an ordinary pull request", "pull_request", "feat/x", "o/canon", False),
    ("a release pull request", "pull_request", "release/0.62.0", "o/canon", True),
    ("a fork's pull request from a branch named release/", "pull_request", "release/0.62.0", "mallory/canon", False),
    ("a push to main", "push", "", None, True),
    ("a manual run", "workflow_dispatch", "", None, True),
)


def _reads(condition: str | None, context: dict[str, object]) -> bool:
    return condition is not None and _truthy(_Cond(_unwrap(condition), context).parse())


def test_split_errors(text: str, workflow: str) -> list[str]:
    """test.yml splits the fast pull request checks from the full suite, and runs the full suite once per code:
    - `plan` runs on a `release/` pull request of this repository, a push to main and a manual run, never on another pull request; it asks
      scripts/check-test-gate.py and reads only.
    - the full-suite jobs wait for `plan` and run when it says `suite == 'run'`, and only then (no output, an empty one: they do not run, and
      `suite` records nothing); `corpus` runs when it says `corpus == 'run'`. The jobs an ordinary pull request shares run in the full suite too.
    - `suite` waits for every one of them, checks every result and uploads `suite-pass-<key>`; `corpus` uploads `corpus-pass-<tree>`. The two job
      names are the ones scripts/check-test-gate.py looks for.
    - `scope` runs on every pull request `plan` does not take, and the fast jobs wait for it and run only on `pull_request`; `atip-pr` runs ATIP L2 `--static` with `--spec` and `--fixture` (never `--deep`).
    - `atip-l2-issue` runs on a `main` push when `atip` fails, but not when its ATIP check passed and a later step failed; `issues: write` is
      restricted to that job alone.
    """
    errors: list[str] = []
    jobs = {name: _job_block(text, name) for name in _job_names(text)}
    for name in (PLAN_JOB, SUITE_JOB, CORPUS_JOB, *FULL_ONLY_JOBS, *SHARED_JOBS, *PR_FAST_JOBS, ATIP_ISSUE_JOB):
        if name not in jobs:
            errors.append(f"{workflow}: missing job `{name}`")
    if errors:
        return errors

    def expect(name: str, label: str, context: dict[str, object], want: bool) -> None:
        condition = _field(jobs[name], "if")
        try:
            got = _reads(condition, context)
        except ValueError as error:
            errors.append(f"{workflow}: job `{name}`: condition `{condition}` cannot be read ({error})")
            return
        if got != want or condition is None:
            errors.append(f"{workflow}: job `{name}` must {'run' if want else 'be skipped'} for {label}")

    for label, event, head, source, want in PLAN_SCENARIOS:
        expect(PLAN_JOB, label, {"github.event_name": event, "github.head_ref": head, "github.event.pull_request.head.repo.full_name": source, "github.repository": "o/canon"}, want)
        # `scope` takes the pull requests `plan` does not, so each has its tests, and none has them twice.
        expect("scope", label, {"github.event_name": event, "github.head_ref": head, "github.event.pull_request.head.repo.full_name": source, "github.repository": "o/canon"}, event == "pull_request" and not want)
    if "check-test-gate.py plan " not in jobs[PLAN_JOB] or _permissions(jobs[PLAN_JOB]) != {"actions": "read", "contents": "read"}:
        errors.append(f"{workflow}: `{PLAN_JOB}` must run scripts/check-test-gate.py plan with `actions: read` and `contents: read` alone")
    for name in (*FULL_ONLY_JOBS, SUITE_JOB, CORPUS_JOB):
        output = "corpus" if name == CORPUS_JOB else "suite"
        if PLAN_JOB not in _needs(jobs[name]):
            errors.append(f"{workflow}: job `{name}` must wait for `{PLAN_JOB}`")
        for value, want in (("run", True), ("reuse", False), ("", False), (None, False)):
            expect(name, f"{output}={value!r}", {"needs.offline.result": "success", "needs.plan.outputs.suite": None, "needs.plan.outputs.corpus": None, f"needs.plan.outputs.{output}": value}, want)
    for name in SHARED_JOBS:
        if PLAN_JOB not in _needs(jobs[name]):
            errors.append(f"{workflow}: job `{name}` must wait for `{PLAN_JOB}`")
        context: dict[str, object] = {"github.event_name": "pull_request", "needs.scope.result": "skipped", "needs.scope.outputs.rust_changed": None, "needs.scope.outputs.audit_changed": None, "needs.scope.outputs.launcher_changed": None, "needs.scope.outputs.platformer_changed": None}
        expect(name, "the full suite", {**context, "needs.plan.outputs.suite": "run"}, True)
        expect(name, "a pull request it does not concern", {**context, "needs.plan.outputs.suite": None}, False)

    suite = jobs[SUITE_JOB]
    missing = {PLAN_JOB, *FULL_ONLY_JOBS, *SHARED_JOBS} - _needs(suite)
    if missing:
        errors.append(f"{workflow}: `{SUITE_JOB}` must wait for {sorted(missing)}: it says the full suite passed")
    if CORPUS_JOB in _needs(suite):
        errors.append(f"{workflow}: `{SUITE_JOB}` must not wait for `{CORPUS_JOB}`: that result is of the tree, and publish.yml asks for it by itself")
    corpus_steps = _steps(jobs[CORPUS_JOB])
    order = [next((i for i, step in enumerate(corpus_steps) if needle in step), -1) for needle in ("cargo nextest run", "name: canon-witness-corpus", "./target/debug/canon gate check")]
    if -1 in order or order != sorted(order) or "for leg in 1 2 3 4 corpus; do" not in jobs["witness"]:
        errors.append(f"{workflow}: `{CORPUS_JOB}` must run its tests, hand over their record and then check the gate, and `witness` must need that record")
    if "RESULTS: ${{ toJSON(needs) }}" not in suite or 'all(.[]; .result == "success")' not in suite:
        errors.append(f"{workflow}: `{SUITE_JOB}` must check that every job it waits for has the result `success`")
    for name, artifact, constant in ((SUITE_JOB, "suite-pass-${{ needs.plan.outputs.key }}", "SUITE_JOB"), (CORPUS_JOB, "corpus-pass-${{ needs.plan.outputs.tree }}", "CORPUS_JOB")):
        steps = _steps(jobs[name])
        if _with_value(steps[-1], "name") != artifact or not _uses_steps(steps[-1], "upload-artifact") or _with_value(steps[-1], "overwrite") != "true" or _step_condition(steps[-1]) is not None:
            errors.append(f"{workflow}: the last step of `{name}` must upload `{artifact}` with `overwrite: true` and no `if:`")
        if any("continue-on-error" in line for line in _uncommented(jobs[name])):
            errors.append(f"{workflow}: `{name}` must not continue on an error: its artifact says it passed")
        found = re.search(rf'^{constant} = "([^"]+)"$', read(ROOT / "scripts/check-test-gate.py"), re.MULTILINE)
        if not found or _field(jobs[name], "name") != found.group(1):
            errors.append(f"{workflow}: the name of job `{name}` must be scripts/check-test-gate.py's {constant}")

    for name in PR_FAST_JOBS:
        if name == "scope":
            continue
        if "scope" not in _needs(jobs[name]):
            errors.append(f"{workflow}: PR job `{name}` must wait for `scope`")
        for event, want in (("pull_request", True), ("push", False), ("workflow_dispatch", False)):
            expect(name, f"`{event}`", {
                "github.event_name": event,
                "needs.scope.outputs.rust_changed": "true",
                "needs.scope.outputs.changed_tests": "--test atip_catalog_contract",
                "needs.scope.outputs.atip_changed": "true",
            }, want)
    checkout = next((step for step in _steps(jobs["rust-pr-tests"]) if "actions/checkout@" in step), "")
    if _with_value(checkout, "fetch-depth") != "0":
        errors.append(f"{workflow}: `rust-pr-tests` must check out with `fetch-depth: 0`: the guard of released record kinds returns early without release tags")
    run_lines = [line.strip() for line in jobs["atip-pr"].splitlines() if line.strip().startswith("run:") and "atip check" in line]
    atip_cmd = run_lines[0] if run_lines else ""
    if "--level L2" not in atip_cmd or "--static" not in atip_cmd or "--spec docs/cli/canon.cli.json" not in atip_cmd or "--fixture crates/canon-cli/tests/atip/canon.fixture.json" not in atip_cmd:
        errors.append(f"{workflow}: `atip-pr` must run ATIP L2 `--static` with `--spec docs/cli/canon.cli.json` and `--fixture crates/canon-cli/tests/atip/canon.fixture.json`")
    if "--deep" in atip_cmd:
        errors.append(f"{workflow}: `atip-pr` must not pass `--deep` (reserved for the full suite)")
    if not re.search(r"^\s+run: \S*atip check .*--level L2 .*--deep ", jobs["atip"], re.MULTILINE):
        errors.append(f"{workflow}: `atip` must run ATIP L2 with `--deep`")
    issue_job = jobs[ATIP_ISSUE_JOB]
    if "atip" not in _needs(issue_job):
        errors.append(f"{workflow}: `{ATIP_ISSUE_JOB}` must wait for `atip`")
    perms = _permissions(issue_job)
    if perms != {"contents": "read", "issues": "write"}:
        errors.append(f"{workflow}: `{ATIP_ISSUE_JOB}` must grant only `contents: read` and `issues: write`, found {perms}")
    if "gh issue create" not in issue_job:
        errors.append(f"{workflow}: `{ATIP_ISSUE_JOB}` must create a GitHub issue on main L2 failure")
    if not re.search(r"(?m)^      check: \$\{\{ steps\.check\.outcome \}\}$", jobs["atip"]):
        errors.append(f"{workflow}: `atip` must hand over the outcome of its step `check`, which `{ATIP_ISSUE_JOB}` reads")
    # `failure()` is a function of GitHub that `_Cond` does not know: it stands first, and the rest is read without it.
    condition = _field(issue_job, "if") or ""
    if not condition.startswith("failure() && "):
        errors.append(f"{workflow}: `{ATIP_ISSUE_JOB}` must run on `failure()`")
    else:
        for label, check, want in (("a failed ATIP check", "failure", True), ("a job that ended before its ATIP check", None, True), ("a failure after a passed ATIP check", "success", False)):
            context = {"needs.atip.outputs.check": check, "github.event_name": "push", "github.ref": "refs/heads/main"}
            if _reads(condition.removeprefix("failure() && "), context) != want:
                errors.append(f"{workflow}: `{ATIP_ISSUE_JOB}` must {'run' if want else 'be skipped'} for {label}")
    for name, job in jobs.items():
        if name != ATIP_ISSUE_JOB and _permissions(job).get("issues") == "write":
            errors.append(f"{workflow}: job `{name}` grants `issues: write`; only `{ATIP_ISSUE_JOB}` may")
    return errors


# Where a run proves that nothing its key leaves out was read: (workflow, job, the kind of key, the text of the step between).
READ_WATCHES = (
    ("test.yml", "offline", "suite", "cargo nextest run --workspace"),
    ("build-native.yml", "dashboard", "build", DASHBOARD_BUILD_CMD),
    ("build-native.yml", "man", "build", "--example canon-man"),
)
DEPINFO_STEP = "Check nothing left out of the key is compiled in"


def reuse_errors(workflows: dict[str, str]) -> list[str]:
    """A result is reused for every commit with the same key, so what the key leaves out must not be read: each of READ_WATCHES has `watch`, its
    work and `unread` in this order with every test of the job between the two, and every build row reads cargo's dep-info after its last compile and before it uploads. None has an `if:`
    or may fail quietly. `offline` leaves out exactly the tests `corpus` runs, both by the list of scripts/ci_reuse.py."""
    errors: list[str] = []
    for workflow, name, kind, work in READ_WATCHES:
        steps = _steps(_job_block(workflows[workflow], name))
        at = [[i for i, step in enumerate(steps) if needle in "\n".join(_uncommented(step))] for needle in (f"ci_reuse.py watch {kind}", work, f"ci_reuse.py unread {kind}")]
        if [len(found) for found in at] != [1, 1, 1] or not at[0][0] < at[1][0] < at[2][0]:
            errors.append(f"{workflow}: job `{name}` must run `ci_reuse.py watch {kind}`, `{work}` and `ci_reuse.py unread {kind}` once each, in this order")
            continue
        late = [step.splitlines()[0].strip() for i, step in enumerate(steps) if (i < at[0][0] or i > at[2][0]) and re.search(r"cargo (?:test|nextest run)\b(?![^\n]*--no-run)", "\n".join(_uncommented(step)))]
        if late:
            errors.append(f"{workflow}: job `{name}` runs tests outside `watch` and `unread`, where no read is seen: {late}")
        for index in (at[0][0], at[2][0]):
            if _step_condition(steps[index]) is not None or "continue-on-error" in steps[index]:
                errors.append(f"{workflow}: the read check of `{name}` has no `if:` and must fail the job")
    steps = _steps(_job_block(workflows["build-native.yml"], "build"))
    check_at = [i for i, step in enumerate(steps) if f"- name: {DEPINFO_STEP}" in step]
    compiles = [i for i, step in enumerate(steps) if "cargo build" in "\n".join(_uncommented(step))]
    uploads = [i for i, step in enumerate(steps) if _uses_steps(step, "upload-artifact")]
    if len(check_at) != 1 or not compiles or not uploads or not max(compiles) < check_at[0] < min(uploads):
        errors.append(f"build-native.yml: the build job must run `{DEPINFO_STEP}` once, after the last compile and before the first upload")
    else:
        step = steps[check_at[0]]
        if "ci_reuse.py check-depinfo" not in step or "release/canon.d" not in step or "release/canon-server.d" not in step or _step_condition(step) is not None or "continue-on-error" in step:
            errors.append(f"build-native.yml: `{DEPINFO_STEP}` must read canon.d and canon-server.d with ci_reuse.py check-depinfo, on every row, and fail it")
    offline, corpus = _job_block(workflows["test.yml"], "offline"), _job_block(workflows["test.yml"], CORPUS_JOB)
    if "corpus=$(python3 scripts/ci_reuse.py corpus-tests filter)" not in offline or 'and not ($corpus)"' not in offline:
        errors.append("test.yml: `offline` must leave out exactly the tests of `ci_reuse.py corpus-tests filter`")
    if "ci_reuse.py corpus-tests args" not in corpus or not re.search(r'cargo nextest archive [^\n]*"\$\{tests\[@\]\}" --archive-file target/corpus-tests\.tar\.zst', corpus) or "cargo nextest run --archive-file target/corpus-tests.tar.zst" not in corpus or "id: built\n        run: python3 scripts/ci_reuse.py corpus-build-key" not in corpus or "canon gate check" not in corpus:
        errors.append("test.yml: `corpus` must run the tests of `ci_reuse.py corpus-tests args` and `canon gate check`")
    return errors


ERRORS: list[str] = []


def check(cond: bool, msg: str) -> None:
    if not cond:
        ERRORS.append(msg)


def fail(msg: str) -> None:
    print(f"check-release-workflow-safety: FATAL: {msg}", file=sys.stderr)
    sys.exit(2)


FULL_SHA = re.compile(r"^[0-9a-fA-F]{40}$")
SHA256 = re.compile(r"@sha256:[0-9a-fA-F]{64}(?:$|[\s\"'])")
ACTION_USE = re.compile(r"^\s*(?:-\s*)?uses:\s*([^\s#]+)")
DOWNLOAD_TOOL = re.compile(r"\b(curl|wget)\b")
CHECKSUM_TOOL = re.compile(
    r"\b(?:sha256sum|shasum\s+-a\s+256|openssl\s+dgst\s+-sha256)\b"
)
INSTALL_COMMAND = re.compile(
    r"\b(?:npm|bun|pnpm|yarn)\s+(?:install|i|ci|add|update|upgrade)\b"
)
FLOATING_CHANNEL = re.compile(
    r"@[^\s\"']*(?:latest|stable|next|beta|canary|nightly)(?:[\s\"']|$)",
    re.IGNORECASE,
)
FLOATING_RANGE = re.compile(r"@[^\s\"']*(?:[\^~*]|>=|<=|>|<|[0-9]+[.]x)(?:[\s\"']|$)")
LOCKFILE_FLAG = re.compile(r"(?:--frozen-lockfile|--locked|--immutable)\b")

# Never decode binary assets, even when their names resemble release surfaces.
BINARY_SUFFIXES = frozenset(
    {
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".ico", ".bmp", ".tiff",
        ".parquet", ".wasm", ".zip", ".tar", ".gz", ".bz2", ".xz", ".7z",
        ".bin", ".exe", ".dll", ".so", ".dylib", ".a", ".o", ".pdf",
        ".woff", ".woff2", ".ttf", ".otf", ".mp3", ".mp4", ".wav",
        ".sqlite", ".db", ".pyc",
    }
)


EXACT_SEMVER = re.compile(
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$"
)


def _has_floating_package_spec(command: str) -> bool:
    """Reject partial/range/tag package versions, while allowing scopes."""
    for token in re.findall(r"""[^\s;&|"'`]+""", command):
        if token.startswith("-") or "@" not in token:
            continue
        if token.startswith("@"):
            at = token.find("@", 1)
        else:
            at = token.rfind("@")
        if at <= 0 or at + 1 >= len(token):
            continue
        version = token[at + 1 :].rstrip(",)")
        if version.startswith(("file:", "git+", "http:", "https:")):
            continue
        if not EXACT_SEMVER.fullmatch(version):
            return True
    return False


def _source_line(line: str) -> str:
    """Return a source line with full-line and trailing comments removed."""
    if line.lstrip().startswith("#"):
        return ""
    return line.split("#", 1)[0]


def _logical_lines(lines: list[str]) -> list[tuple[int, str]]:
    """Join shell-style continuation lines while retaining the first line number."""
    out: list[tuple[int, str]] = []
    index = 0
    while index < len(lines):
        line = _source_line(lines[index])
        start = index
        while line.rstrip().endswith("\\") and index + 1 < len(lines):
            index += 1
            line = f"{line.rstrip()[:-1]} {_source_line(lines[index]).strip()}"
        out.append((start, line))
        index += 1
    return out


def _relative(path: pathlib.Path, root: pathlib.Path) -> str:
    return str(path.relative_to(root))


def _is_workflow(path: pathlib.Path) -> bool:
    """Workflow files and composite actions: both carry `uses:` refs and `run:` steps."""
    if path.suffix not in {".yml", ".yaml"}:
        return False
    return (len(path.parts) >= 3 and path.parts[0:2] == (".github", "workflows")) or (
        len(path.parts) >= 4 and path.parts[0:2] == (".github", "actions")
    )


def _is_compose(path: pathlib.Path) -> bool:
    name = path.name.lower()
    return (
        path.suffix in {".yml", ".yaml"}
        and ("compose" in name or name in {"docker.yml", "docker.yaml"})
    )


def _is_release_script(path: pathlib.Path) -> bool:
    """Select tracked root scripts, excluding checker tests and fixture data."""
    if not path.parts or path.parts[0] != "scripts":
        return False
    if any(part in {"test-fixtures", "fixtures"} for part in path.parts):
        return False
    if path.name.startswith("test-") or path.name == pathlib.Path(__file__).name:
        return False
    return path.suffix in {".sh", ".bash", ".py", ".js", ".ts"}


def _scan_action_refs(path: pathlib.Path, text: str, root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        source = _source_line(line)
        match = ACTION_USE.match(source)
        if not match:
            continue
        ref = match.group(1).strip("\"'")
        # Local actions and reusable workflows are resolved from this checkout;
        # they have no external mutable ref to pin.
        if ref.startswith("./") or ref.startswith("../"):
            continue
        at = ref.rfind("@")
        revision = ref[at + 1 :] if at >= 0 else ""
        if at < 0 or not FULL_SHA.fullmatch(revision):
            errors.append(
                f"{_relative(path, root)}:{number}: GitHub uses ref {ref!r} "
                "must be a full 40-hex commit SHA (version comments are allowed)"
            )
    return errors


def _download_target(command: str) -> str | None:
    match = re.search(
        r"(?:--output(?:=|\s+)|--output-document(?:=|\s+)|-o\s+|-O\s+)"
        r"[\"']?([^\\\s\"';&|]+)",
        command,
    )
    if match:
        return match.group(1)
    # Redirection is also a downloaded file, while a pipe is an executable
    # download and deliberately has no acceptable target-less form.
    match = re.search(r">\s*[\"']?([^\\\s\"';&|]+)", command)
    return match.group(1) if match else None


def _download_is_executable(command: str) -> bool:
    return "|" in command or bool(
        re.search(r"\b(?:chmod\s+\+x|exec|source)\b", command)
    )


def _checksum_mentions_target(line: str, target: str | None) -> bool:
    if target is None or re.search(r"\bsha256sum\s+-c\b", line):
        return True
    basename = pathlib.PurePosixPath(target.strip("\"'")).name
    return target in line or (basename and basename in line)


def _checksum_mentions_target(line: str, target: str | None) -> bool:
    if target is None:
        return True
    basename = pathlib.PurePosixPath(target.strip("\"'")).name
    return target in line or (basename and basename in line)


def _has_nearby_checksum(lines: list[str], start: int, target: str | None) -> bool:
    """Require verification after download and before first use of its artifact."""
    end = min(len(lines), start + 24)
    for index in range(start + 1, end):
        line = _source_line(lines[index])
        if not line:
            continue
        if CHECKSUM_TOOL.search(line) and _checksum_mentions_target(line, target):
            return True
        if target and target in line and re.search(
            r"\b(?:unzip|tar|7z|gzip|gunzip|unxz|chmod|install|exec|source)\b",
            line,
        ):
            return False
    return False


def _scan_downloads(path: pathlib.Path, text: str, root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    lines = text.splitlines()
    for number, command in _logical_lines(lines):
        if not DOWNLOAD_TOOL.search(command) or not re.search(r"https?://", command):
            continue
        target = _download_target(command)
        executable = _download_is_executable(command)
        # A curl health probe has neither an output target nor an executable
        # pipe. wget without -O still writes a file and is therefore checked.
        tool = DOWNLOAD_TOOL.search(command)
        if target is None and not executable and tool and tool.group(1) == "curl":
            continue
        # A compact shell command may verify and extract on one line; honor
        # the ordering in that command rather than requiring a new line.
        checksum_at = CHECKSUM_TOOL.search(command)
        extraction_at = re.search(
            r"\b(?:unzip|tar|7z|gzip|gunzip|unxz|chmod|install|exec|source)\b",
            command,
        )
        if checksum_at and (
            extraction_at is None or checksum_at.start() < extraction_at.start()
        ) and _checksum_mentions_target(command, target):
            continue
        if not _has_nearby_checksum(lines, number, target):
            errors.append(
                f"{_relative(path, root)}:{number + 1}: {tool.group(1)} download "
                "must have a nearby SHA-256 verification before extraction or execution"
            )
    return errors


def _scan_compose_images(path: pathlib.Path, text: str, root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    for number, line in enumerate(text.splitlines(), 1):
        source = _source_line(line)
        match = re.match(r"^\s*image:\s*([^\s]+)", source)
        if match and not SHA256.search(match.group(1)):
            errors.append(
                f"{_relative(path, root)}:{number}: Compose image {match.group(1)!r} "
                "must use an @sha256: digest"
            )
    return errors


def _scan_installs(path: pathlib.Path, text: str, root: pathlib.Path) -> list[str]:
    errors: list[str] = []
    lines = text.splitlines()
    for number, command in _logical_lines(lines):
        source = command.strip()
        match = INSTALL_COMMAND.search(source)
        if not match:
            continue
        if (
            FLOATING_CHANNEL.search(source)
            or FLOATING_RANGE.search(source)
            or _has_floating_package_spec(source)
        ):
            errors.append(
                f"{_relative(path, root)}:{number + 1}: package install uses a "
                "floating npm/channel version"
            )
        # npm ci is explicitly lockfile-backed. Global tool upgrades have no
        # project lockfile to honor, but still undergo the floating-channel
        # check above.
        global_install = bool(re.search(r"(?:^|\s)(?:-g|--global)(?:\s|$)", source))
        is_ci = bool(re.search(r"\b(?:npm\s+ci)\b", source))
        if not global_install and not is_ci and not LOCKFILE_FLAG.search(source):
            errors.append(
                f"{_relative(path, root)}:{number + 1}: package install must use "
                "--frozen-lockfile, --locked, or an equivalent lockfile-safe mode"
            )
    return errors


def supply_chain_errors(
    root: pathlib.Path, tracked_files: list[pathlib.Path] | list[str]
) -> list[str]:
    """Scan only the supplied tracked paths; deterministic and network-free.

    ``tracked_files`` is explicit to make fixture tests independent of Git.
    Production callers pass the output of ``git ls-files``.
    """
    errors: list[str] = []
    for item in sorted(tracked_files, key=str):
        relative = pathlib.Path(item)
        if relative.suffix.lower() in BINARY_SUFFIXES:
            continue
        if not (
            _is_workflow(relative)
            or _is_compose(relative)
            or _is_release_script(relative)
        ):
            continue
        path = relative if relative.is_absolute() else root / relative
        if not path.is_file():
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError as error:
            errors.append(f"{_relative(path, root)}: cannot read as UTF-8: {error}")
            continue
        if _is_workflow(relative):
            errors.extend(_scan_action_refs(path, text, root))
            errors.extend(_scan_downloads(path, text, root))
            errors.extend(_scan_installs(path, text, root))
        elif _is_compose(relative):
            errors.extend(_scan_compose_images(path, text, root))
        elif _is_release_script(relative):
            errors.extend(_scan_downloads(path, text, root))
            errors.extend(_scan_installs(path, text, root))
    return errors


def tracked_paths(root: pathlib.Path) -> list[pathlib.Path]:
    result = subprocess.run(
        ["git", "ls-files", "-z"],
        cwd=root,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        return []
    return [
        pathlib.Path(item)
        for item in result.stdout.decode("utf-8").split("\0")
        if item and not item.startswith("scripts/test-fixtures/")
    ]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Check release matrix/package drift and deterministic supply-chain "
            "policy for tracked workflows, Compose files, and release scripts."
        ),
        epilog=(
            "Supply-chain policy: external uses: refs require 40-hex commit "
            "SHAs; curl/wget executable downloads require nearby SHA-256 "
            "verification; Compose images require @sha256: digests; npm/bun/"
            "pnpm/yarn installs require frozen lockfiles and reject floating "
            "channels. Local actions/workflows are allowed. Release policy: "
            "every npm publish step of publish.yml publishes a hyphenated "
            "(prerelease) version with --tag next, never latest."
        ),
    )
    parser.parse_args(argv)
    ERRORS.clear()
    supply_files = tracked_paths(ROOT)
    if not supply_files:
        ERRORS.append("cannot list tracked files for supply-chain checks")
    else:
        ERRORS.extend(supply_chain_errors(ROOT, supply_files))

    build_text = read(BUILD_WF)
    publish_text = read(PUBLISH_WF)

    # 1. build-native.yml declares the env the release binary is built under. publish.yml compiles nothing and
    #    declares none of it (`no_compile_errors`).
    build_env = top_level_env(build_text)
    for key in REQUIRED_ENV:
        check(key in build_env, f"build-native.yml env missing {key}")

    # 2. The build matrix is build-native.yml's alone.
    build_rows = matrix_rows(_job_block(build_text, "build"))
    check(len(build_rows) >= 1, "build-native.yml has no matrix rows")

    # 3. A platform package's `name` is the one in its own package.json (no second copy in a matrix); each row's
    #    package_dir exists.
    package_names: dict[str, str] = {}
    for row in build_rows:
        pkg_dir = row.get("package_dir")
        if not pkg_dir:
            continue
        manifest = ROOT / "packages" / pkg_dir / "package.json"
        if not manifest.is_file():
            ERRORS.append(f"build row {row.get('target')}: packages/{pkg_dir}/package.json is missing")
            continue
        actual = json.loads(manifest.read_text(encoding="utf-8")).get("name")
        check(isinstance(actual, str) and bool(actual), f"packages/{pkg_dir}/package.json has no `name`")
        if isinstance(actual, str) and actual:
            package_names[pkg_dir] = actual
    platform_names = set(package_names.values())

    # 4. @monotide/canon's optionalDependencies keys are EXACTLY the set of
    #    platform package names the build matrix ships (no orphan dep,
    #    no unshipped platform).
    cli_manifest = ROOT / "packages/cli/package.json"
    if cli_manifest.is_file():
        opt = json.loads(cli_manifest.read_text(encoding="utf-8")).get("optionalDependencies", {})
        opt_keys = set(opt.keys())
        check(
            opt_keys == platform_names,
            f"@monotide/canon optionalDependencies drift:\n  optionalDependencies={sorted(opt_keys)}\n  platform package names ={sorted(platform_names)}",
        )
    else:
        ERRORS.append("packages/cli/package.json is missing")

    # 5. The platform packages are one set in every place a release names them
    #    (download, checksum, executable bit, version, pack, pre-flight, the
    #    publish steps in order, optionalDependencies, bun.lock); see
    #    `package_set_errors`, run with the other 0.42 rules below.

    # 6. Every package.json in the repo carries the Cargo workspace version.
    #    publish.yml rewrites the three PUBLISHED manifests from
    #    `[workspace.package].version` at release time, so a stale committed
    #    version never reaches npm — which is exactly why it can rot
    #    unnoticed in the tree (found at v0.2.1 with all three still on
    #    0.1.0, and two more numbers across the private packages). A
    #    committed manifest that disagrees with the tag being cut is a
    #    reader-facing lie, so it is asserted here rather than left to the
    #    rewrite. Private packages are included deliberately: one repo, one
    #    version, one rule to check.
    cargo_text = read(ROOT / "Cargo.toml")
    m = re.search(r'\[workspace\.package\](?:(?!^\[).|\n)*?^version = "([^"]+)"', cargo_text, re.MULTILINE)
    if not m:
        fail("Cargo.toml has no [workspace.package] version")
    workspace_version = m.group(1)
    # Scan from ROOT, not just packages/ — the first cut missed tracked
    # `examples/platformer/package.json`, so the rule claimed "every
    # package.json" while a manifest sat at 0.0.0 and the check passed.
    # Excluded paths are dependency/build output, never source.
    excluded = {"node_modules", "dist", ".astro", "target", "vendors", ".git"}
    manifests = sorted(
        p for p in ROOT.rglob("package.json") if excluded.isdisjoint(p.parts)
    )
    check(bool(manifests), "no package.json found to version-check — the scan is broken, not the tree")
    for manifest in manifests:
        rel = manifest.relative_to(ROOT)
        try:
            found = json.loads(manifest.read_text()).get("version")
        except (OSError, json.JSONDecodeError) as e:
            # An unreadable manifest must FAIL, never pass vacuously.
            ERRORS.append(f"cannot read {rel} for the version check: {e}")
            continue
        check(
            found == workspace_version,
            f"version drift in {rel}: package.json={found!r} vs Cargo.toml [workspace.package]={workspace_version!r}",
        )

    chart_path = ROOT / "deploy/chart/canon-remote/Chart.yaml"
    if not chart_path.is_file():
        ERRORS.append(
            "missing deploy/chart/canon-remote/Chart.yaml for the version check"
        )
    else:
        chart_text = chart_path.read_text(encoding="utf-8")
        cm_ver = re.search(
            r'^version:\s*(?:"([^"]+)"|\'([^\']+)\'|(\S+))\s*$',
            chart_text,
            re.MULTILINE,
        )
        cm_app = re.search(
            r'^appVersion:\s*(?:"([^"]+)"|\'([^\']+)\'|(\S+))\s*$',
            chart_text,
            re.MULTILINE,
        )
        chart_ver = next((g for g in cm_ver.groups() if g is not None), None) if cm_ver else None
        chart_app = next((g for g in cm_app.groups() if g is not None), None) if cm_app else None
        check(
            chart_ver == workspace_version,
            f"version drift in deploy/chart/canon-remote/Chart.yaml: version={chart_ver!r} vs Cargo.toml [workspace.package]={workspace_version!r}",
        )
        check(
            chart_app == workspace_version,
            f"version drift in deploy/chart/canon-remote/Chart.yaml: appVersion={chart_app!r} vs Cargo.toml [workspace.package]={workspace_version!r}",
        )

    # 9. Every platform row embeds the one dashboard build (build-native.yml; publish.yml builds none: see
    #    `no_compile_errors`).
    ERRORS.extend(dashboard_embed_errors(build_text, "build-native.yml"))
    # 10. Every `npm publish` step splits stable from prerelease: a hyphenated
    #    version publishes `--tag next`, never `latest`.
    ERRORS.extend(prerelease_publish_errors(publish_text, "publish.yml"))

    # 11. 0.42 release portability: the floor each binary declares and the
    #     checks that keep it (see each function's docstring).
    other_texts = {name: read(ROOT / ".github/workflows" / name) for name in ("test.yml", "pr-guard.yml")}
    workflow_texts = {"build-native.yml": build_text, "publish.yml": publish_text, **other_texts}
    for name, text in workflow_texts.items():
        ERRORS.extend(timeout_errors(text, name))
        ERRORS.extend(silent_skip_errors(text, name))
    for name in ("build-native.yml", "publish.yml", "test.yml", "pr-guard.yml"):
        ERRORS.extend(runner_label_errors(workflow_texts[name], name))
    for name in ("build-native.yml", "publish.yml"):
        ERRORS.extend(image_digest_errors(workflow_texts[name], name))
    ERRORS.extend(macos_target_errors(top_level_env(build_text), "build-native.yml"))
    ERRORS.extend(build_row_errors(build_rows, "build-native.yml"))
    cargo_toml = read(ROOT / "crates/canon-cli/Cargo.toml")
    main_rs = read(ROOT / "crates/canon-cli/src/main.rs")
    binary_checker = read(ROOT / "scripts/check-release-binary.py")
    ERRORS.extend(jemalloc_errors(build_text, "build-native.yml", cargo_toml, main_rs))
    ERRORS.extend(alpine_build_errors(build_text, "build-native.yml"))
    ERRORS.extend(binary_check_errors(build_text, "build-native.yml", build_rows, binary_checker))
    ERRORS.extend(crt_static_errors(read(ROOT / ".cargo/config.toml"), {"build-native.yml": build_text, "publish.yml": publish_text, **other_texts}))
    platform_manifests = {
        directory.name: json.loads((directory / "package.json").read_text(encoding="utf-8"))
        for directory in sorted((ROOT / "packages").glob("core-*"))
        if (directory / "package.json").is_file()
    }
    ERRORS.extend(launcher_errors(read(ROOT / "packages/cli/src/index.ts"), build_rows, platform_manifests))
    launcher_name = json.loads(cli_manifest.read_text(encoding="utf-8")).get("name", "") if cli_manifest.is_file() else ""
    optional_keys = set(json.loads(cli_manifest.read_text(encoding="utf-8")).get("optionalDependencies", {})) if cli_manifest.is_file() else set()
    ERRORS.extend(package_set_errors(publish_text, build_rows, package_names, launcher_name, read(ROOT / "bun.lock"), optional_keys))
    ERRORS.extend(smoke_errors(publish_text, build_text, other_texts))
    ERRORS.extend(dry_run_errors(publish_text, "publish.yml"))
    ERRORS.extend(preflight_errors(publish_text, "publish.yml"))
    ERRORS.extend(next_tag_errors(publish_text, "publish.yml"))
    ERRORS.extend(npm_wait_errors(publish_text, "publish.yml"))
    ERRORS.extend(scope_errors(build_text, "build-native.yml"))
    ERRORS.extend(tarball_errors(publish_text, "publish.yml"))
    for name, text in workflow_texts.items():
        ERRORS.extend(dry_run_setting_errors(text, name))

    # 12. 0.44 build once: publish.yml compiles nothing and fetches what build-native.yml built, by the manifest
    #     that run attests; both keep their artifacts for a bounded time.
    ERRORS.extend(no_compile_errors(publish_text, "publish.yml"))
    ERRORS.extend(fetch_build_errors(publish_text, "publish.yml"))
    ERRORS.extend(artifact_contract_errors(build_text, publish_text))
    ERRORS.extend(manifest_job_errors(build_text, "build-native.yml"))
    ERRORS.extend(deployable_errors(build_text, publish_text, workflow_texts))
    # 13. 0.44 CI optimization: build-native.yml builds by `mode` and saves its caches in a release, main or manual run only; test.yml runs the
    #     full suite once per code and records what passed.
    build_scope = importlib.util.spec_from_file_location("build_scope", ROOT / "scripts/build-scope.py")
    if build_scope is None or build_scope.loader is None:
        fail("cannot load scripts/build-scope.py")
    build_scope_module = importlib.util.module_from_spec(build_scope)
    build_scope.loader.exec_module(build_scope_module)
    ERRORS.extend(mode_job_errors(build_text, "build-native.yml"))
    ERRORS.extend(matrix_mode_errors(build_text, "build-native.yml", build_scope_module.exclude_for))
    ERRORS.extend(cache_save_errors(build_text, "build-native.yml"))
    ERRORS.extend(test_split_errors(other_texts["test.yml"], "test.yml"))
    ERRORS.extend(test_cache_errors(other_texts["test.yml"], "test.yml"))
    ERRORS.extend(reuse_errors(workflow_texts))
    ERRORS.extend(ci_call_errors(other_texts["test.yml"], "test.yml"))
    ERRORS.extend(pack_errors(other_texts["pr-guard.yml"], "pr-guard.yml", read(ROOT / ".agent-packs.yaml")))
    ERRORS.extend(retention_errors(build_text, "build-native.yml", BUILD_RETENTION))
    ERRORS.extend(retention_errors(publish_text, "publish.yml", PUBLISH_RETENTION))

    # 7. Repo-root hygiene. An agent-authored patch fragment landed at the
    #    repo root in s43 round 7 and was committed by a `git add -A`: a file
    #    literally named `ord.split(.-.).all(digits),|true => ...`. Nothing
    #    caught it — not the gate, not this checker, not any test — and it
    #    would have shipped in the v0.5.0 source archive. The root is a small,
    #    slow-moving set, so an allow-list is cheap and the failure is loud.
    #    A NEW legitimate root file is one line here; a stray one is a red
    #    build.
    allowed_root = {
        "ARCHITECTURE.md",
        # Repository agent instructions (root entry point).
        "AGENTS.md",
        ".gitignore",
        # Commits `git blame` skips (mechanical reformats); GitHub reads it from the root.
        ".git-blame-ignore-revs",
        # Agent pack configuration.
        ".agent-packs.yaml",
        # Renovate config extending monotide-haus/ci's shared preset (stack standard).
        "renovate.json",
        "Cargo.lock",
        "Cargo.toml",
        # Workspace clippy configuration (030-rust-coding-rules.md §1); clippy reads it from the root.
        "clippy.toml",
        # The cargo-deny configuration (advisories, licenses, bans, sources); `cargo deny` reads it from the root.
        "deny.toml",
        # The one Rust toolchain pin; rustup and cargo read it from the root.
        "rust-toolchain.toml",
        # The tools the test suite needs besides Rust (the DuckDB CLI); the shared rust.yml installs them with `mise: true`.
        "mise.toml",
        "README.md",
        # The release notes (README.md only introduces the project); read by the docs tests and the README's Changelog link.
        "CHANGELOG.md",
        "bun.lock",
        # The bun install configuration (the hoisted linker of the root workspace); bun reads it from the root.
        "bunfig.toml",
        "canon.yaml",
        # The contributor command recipes (`just --list`); each mirrors a CI step.
        "justfile",
        # The Orca "Forca" workspace recipe (#66); Orca reads it from the root.
        "orca.yaml",
        "package.json",
        # The oxlint and oxfmt configurations; both tools read them from the root.
        ".oxlintrc.json",
        ".oxfmtrc.json",
    }
    # `check=False` + reading only stdout would pass VACUOUSLY: in a source
    # tarball with git installed, `git ls-files` exits 128 with empty stdout,
    # so `tracked_root` would be empty and every stray file would look absent.
    # A hygiene check that reports success when it could not look is worse
    # than no check at all.
    ls = subprocess.run(
        ["git", "ls-files"], cwd=ROOT, capture_output=True, text=True, check=False
    )
    if ls.returncode != 0:
        ERRORS.append(
            "cannot list tracked files for the repo-root check: "
            f"`git ls-files` exited {ls.returncode} ({ls.stderr.strip() or 'no stderr'})"
        )
        tracked_root: set[str] = set()
    else:
        tracked_root = {
            line for line in ls.stdout.splitlines() if line and "/" not in line
        }
    for stray in sorted(tracked_root - allowed_root):
        ERRORS.append(
            f"unexpected tracked file at the repo root: {stray!r} — "
            "delete it, or add it to `allowed_root` if it is genuinely part of the repo"
        )

    if ERRORS:
        print("check-release-workflow-safety: DRIFT DETECTED\n", file=sys.stderr)
        for e in ERRORS:
            print(f"  - {e}", file=sys.stderr)
        return 1
    print("check-release-workflow-safety: OK — build/publish matrices, env, and manifests are coherent")
    return 0


if __name__ == "__main__":
    sys.exit(main())
