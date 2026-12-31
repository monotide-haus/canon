# Contributor recipes. Each runs the command a CI job runs, with the same
# options (.github/workflows/test.yml, build-native.yml, pr-guard.yml).
# CI itself does not call just.

set shell := ["bash", "-euo", "pipefail", "-c"]

# Cargo's build output directory; the gate and bench recipes run the binaries from here.
target := env("CARGO_TARGET_DIR", "target")

# The checker `just atip-install` installs; the recipes call it by path, never from PATH.
atip_bin := "tools/atip-check/node_modules/.bin/atip"

# List the recipes.
default:
    @just --list

# Build the canon binary (debug).
build:
    cargo build --locked -p canon-cli

# Install canon from this checkout.
install:
    cargo install --path crates/canon-cli

# The workspace tests (test.yml `offline`, without the network ban). The checker (`atip check`) is the atip repo's: its tests are not run here (`just atip` runs it on canon).
test:
    cargo test --workspace --locked

# The unit tests of canon-cli under three callers: none, an implementer with an actor, and an unknown role. A unit test that reads the declared role
# or actor from the environment (`closing_role` once did) answers differently in two of them and fails here; `tests/hermetic_env.rs` covers the tests that start the binary.
# Only canon-cli has such tests (canon-model has one comment); `test` already runs every other crate's lib tests without a caller.
test-callers:
    env -u CANON_ROLE -u CANON_ACTOR cargo test -p canon-cli --lib --locked
    env CANON_ROLE=implementer CANON_ACTOR=impl-someone cargo test -p canon-cli --lib --locked
    env -u CANON_ACTOR CANON_ROLE=no-such-role cargo test -p canon-cli --lib --locked

# The two clippy runs of test.yml `clippy`, and its git boundary scan (every git call goes through `canon_store::git`).
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo clippy --workspace --lib --bins --locked -- -D warnings -D clippy::unwrap_used
    python3 scripts/check_git_boundary.py

# Canon gates its own spec corpus: build, sync the scenario index, check.
gate:
    cargo build --locked -p canon-cli
    {{ target }}/debug/canon inventory sync
    {{ target }}/debug/canon gate check

# Rewrite the generated documentation blocks from the command spec.
docs:
    CANON_BLESS_DOCS=1 cargo test -p canon-cli --test docs_generated

# Make the stored rule calls again (tests/atip/rule_calls.jsonl): what the search for a call that breaks or meets a rule finds, kept as data that
# `atip_check_order` and `arg_rules` read. Run it after a rule, an example, a value table or the searcher (tests/rule_support/search.rs) changes.
rule-calls:
    CANON_BLESS_RULE_CALLS=1 cargo test -p canon-cli --test arg_rules the_stored_rule_calls

# Make them again and fail when the table in the repository differs (stage the table first). Run it once before a release, like `atip-deep`: CI does not
# search on every push; the digest of each row and the re-evaluation of its call catch a changed input on every push.
rule-calls-check:
    just rule-calls
    git diff --exit-code crates/canon-cli/tests/atip/rule_calls.jsonl

# Rewrite the conformance expectations (review the diff before committing).
conformance:
    conformance/regenerate.sh

# The release-workflow safety check and its test, the release binary check's test, and the build-scope script's test.
# On a binary: `python3 scripts/check-release-binary.py --target <triple> <canon>` (see its header).
release-check:
    python3 scripts/check-release-workflow-safety.py
    python3 scripts/test-release-workflow-safety.py
    python3 scripts/test-check-release-binary.py
    python3 scripts/test-build-scope.py
    python3 scripts/test-ci-scope.py
    python3 scripts/test-ci-reuse.py
    python3 scripts/test-check-test-gate.py
    python3 scripts/test-retry-transient.py
    python3 scripts/test-release-build.py
    python3 scripts/test-next-dist-tag.py
    python3 scripts/test-wait-npm.py
    python3 scripts/test-pr-aggregate.py

# Pre-release compatibility check against installed `forca` (`works open` -> checkpoint -> `works close`).
forca-compat:
    cargo build --locked -p canon-cli
    bash scripts/check-forca-compat.sh {{ target }}/debug/canon

# The npm launcher's tests (test.yml `launcher`).
launcher:
    bun install --frozen-lockfile
    cd packages/cli && bun test

# The example game's tests, one per scenario (test.yml `platformer`).
platformer:
    cd examples/platformer && bun install --frozen-lockfile
    cd examples/platformer && bun run test:junit

# Build the dashboard app (build-native.yml `dashboard`).
dashboard:
    bun install --frozen-lockfile
    bun run --cwd packages/dashboard build

# Generate the man pages into ./man-pages (build-native.yml `man`).
man:
    cargo run --locked --release -p canon-cli --features man --example canon-man -- man-pages

# The corpus-size cost-shape gate on the release binary (test.yml `bench-shape`). Linux only: the script reads /proc.
bench:
    cargo build --release --locked -p canon-cli --bin canon
    python3 scripts/bench/run.py --canon {{ target }}/release/canon --grid small --out {{ target }}/bench.tsv
    python3 scripts/bench/check_shape.py {{ target }}/bench.tsv --max-factor 20

# The start cost of one call held to its limits (test.yml `offline` and `bench-shape`): `canon status --json` under callgrind in the dev and
# the release build, and the check's own tests. Needs valgrind.
start-cost:
    python3 scripts/test-start-cost.py
    cargo build --locked -p canon-cli --bin canon
    python3 scripts/start-cost.py --canon {{ target }}/debug/canon --build dev
    cargo build --release --locked -p canon-cli --bin canon
    python3 scripts/start-cost.py --canon {{ target }}/release/canon --build release

# Install the checker canon is held to: the pre-built `@monotide/atip-check` (atip repo, `atip check`) from the lockfile in `tools/atip-check/`, which pins its
# version and the sha512 of its platform packages. The CI job `atip` runs the same command.
atip-install:
    cd tools/atip-check && bun install --frozen-lockfile

# atip check L2 --static on the committed self-description spec and fixture (no binary build): what PR CI's `atip-pr` runs. Needs the checker: `just atip-install`.
atip-static:
    {{ atip_bin }} check --level L2 --static --spec docs/cli/canon.cli.json --fixture crates/canon-cli/tests/atip/canon.fixture.json

# atip check on the canon binary, interface checks only (seconds): L2, at the contract the fixture declares. Needs the checker: `just atip-install`.
atip:
    cargo build --locked -p canon-cli
    {{ atip_bin }} check --bin {{ target }}/debug/canon --level L2 --jobs 4 --fixture crates/canon-cli/tests/atip/canon.fixture.json
# The same with `--deep` (declaration against behaviour: 4.5 minutes on GitHub's runner, 13 to 17 on the build sandbox, with checker 0.9.0 at 0.52): what CI's `atip` job runs; run it once before a release.
atip-deep:
    cargo build --locked -p canon-cli
    {{ atip_bin }} check --bin {{ target }}/debug/canon --level L2 --jobs 4 --deep --fixture crates/canon-cli/tests/atip/canon.fixture.json

# Every CI check.
ci: release-check lint test test-callers gate launcher platformer atip-deep
