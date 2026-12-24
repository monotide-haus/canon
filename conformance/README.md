# canon CLI conformance corpus

This directory freezes the **external contracts** of the `canon` CLI — the
things scripts, CI jobs, git hooks, and other repositories rely on without
reading canon's source:

- **exit codes** (0 clean, 1 gate red / refusal, 2 usage error, …),
- the gate's **violation lines**,
- **refusals** on stderr (the error code, field and exit code),
- **JSON output** (`--json`).

Each case is a frozen fixture repository plus an ordered list of `canon`
invocations, each with its expected exit code, stdout, and stderr. Unit tests
pin internals; this corpus pins what a consumer actually sees.

CI enforces it through the cargo integration test
`crates/canon-cli/tests/conformance.rs`, so `cargo test --workspace` fails on
any drift.

## Layout

```
conformance/
  README.md            # this file
  regenerate.sh        # the only bless entry point
  cases/<name>/
    case.yaml          # description, env, steps
    repo/              # the fixture repository (optional), copied to a temp dir
    expected/<n>.out   # normalized stdout of step n (1-based)
    expected/<n>.err   # normalized stderr of step n (1-based)
```

`case.yaml` (unknown keys are rejected):

```yaml
description: one sentence naming the contract this case pins
env: { CANON_ACTOR: canon }       # optional; merged over the fixed base env
steps:
  - args: [gate, check]
    exit: 1
```

## How a case runs

1. Cases are **discovered, never listed**: every `cases/*/case.yaml`, in name
   order. A directory under `cases/` without a `case.yaml` is an error.
   **Zero discovered cases fails the run**, so a moved or deleted corpus
   cannot pass silently.
2. `repo/` (if present) is copied into a fresh temp dir, which is then
   `git init`ed (canon reads Git). An absent `repo/` means an empty repo.
3. Each step runs the built `canon` binary with `args`, from the temp repo,
   with a **cleared environment** plus a fixed base — `PATH` (inherited),
   `HOME` (a fresh empty temp dir), `LC_ALL=C`, `TZ=UTC` — with the case's
   `env` merged over it. No `CANON_*` variable is ever inherited.
4. The exit code must equal the step's `exit`. The normalized stdout and
   stderr are compared with `expected/<n>.out` and `expected/<n>.err` by their
   machine content: every JSON member, and every text token (codes, fields,
   commands, paths, ids, counts); the sentences a person reads (`message`,
   `hint`, a next step's `reason`, help and summary text, the words after
   `canon: CODE:`, `hint:`, `advisory:` and ` — `) are not compared.
   Both files exist for every step, empty when the stream is empty. An
   `expected/` file with no matching step is an error.
5. On mismatch the runner prints a unified diff (`-` expected, `+` actual)
   per stream and the bless command.

## Normalization rules

Outputs carry values that are legitimately non-deterministic. Exactly these
rules are applied, in this order, to both stdout and stderr; nothing else is
rewritten, so anything a consumer could parse is compared exactly:

1. The **canonicalized** temp repo path (on macOS `/private/var/...`) → `<repo>`.
2. The temp repo path **as created** (on macOS `/var/...`) → `<repo>`.
3. **RFC3339 timestamps** — `YYYY-MM-DDTHH:MM:SS`, optional `.fraction`, then
   `Z` or `±HH:MM`, standing alone (no ASCII letter/digit on either side) → `<ts>`.
4. **ULIDs** — exactly 26 Crockford base32 characters (`0-9`, `A-Z` without
   `I L O U`), the first `0`–`7`, standing alone (no ASCII letter/digit on
   either side) → `<ulid>`.
5. **Ledger record digests** — the 8 lowercase hex characters of a ledger
   record path `kind=<kind>/[area=<area>/|change=<change>/]<components>_<8 hex>.json`
   → `_<digest8>.json`. `kind=` must begin a path segment (text start, or
   after `/`, whitespace or a quote), `<kind>` is `[a-z0-9_.-]+`, and `.json`
   must end the filename (no following ASCII letter/digit, `_ - . / \`). A
   `name_<8 hex>.json` outside a `kind=` directory is never rewritten.
   The path of an evidence file, `kind=evidence/month=<yyyy-mm>/<time>_<8 hex>.jsonl`,
   is rewritten to exactly those words: its month, time and digest are those
   of the run.
6. **The inputs digest of `canon status`** — the 64 hex characters of
   `"inputs":{"digest":"sha256:…` → `<inputs>`. The digest covers the bytes of the
   ledger records a run read, which carry the time they were written, so it
   differs between two runs of the same case; its files are compared exactly.

7. **Short numbers of ids** — after the rules above, the first 8 hex digits of
   the SHA-256 of every ULID written under the case repo's `.canon/` → `<short>`:
   what a text answer shows of an id is as random as the id.

A plain date, a full Git SHA, a task id, or any other value is never
normalized. If a new case needs another rule, that is a change to this list
and to `conformance.rs` together, reviewed as a contract change.

## Adding a case

1. Create `cases/<name>/case.yaml` naming the one contract it pins, and the
   fixture under `cases/<name>/repo/` (hand-authored files). The root
   `.gitignore`'s unanchored patterns (`.env*`, `*.duckdb`, `target/`,
   `dist/`, `node_modules/`, …) apply inside fixtures too; confirm with
   `git status --ignored conformance/` that every fixture file is tracked.
2. Set each step's `exit` **by hand** from the contract, not from what the
   binary happens to return.
3. Run `conformance/regenerate.sh` to write `expected/`.
4. Read every written file and check it against the code that produces it.
   An expectation is derived from the real binary, never hand-typed — and
   never accepted unread.

## Blessing

```sh
conformance/regenerate.sh            # = CANON_CONFORMANCE_BLESS=1 cargo test -p canon-cli --test conformance
```

Bless mode replaces each case's `expected/*.out|*.err` with the current
normalized output instead of comparing. It does **not** touch `case.yaml`:
an exit code mismatch still fails in bless mode, and fixing it means editing
`exit:` by hand — a deliberate decision, not a side effect of re-blessing.

**A bless that changes an existing expectation is a contract change.** Review
`git diff conformance/`, and name every changed expectation in the release
notes. A bless that only adds files for a new case is not.

**Hand-built refusal fixtures are never regenerated.** Malformed records,
broken policy files, and other deliberately invalid inputs under
`cases/*/repo/` are authored by hand; no script or code path rewrites them.
Only `expected/` is ever blessed.

## Tamper suite (0.15)

Each tamper an author or agent could apply after the work was checked has a
case that turns the gate red, refuses, or (for the policy) prints an advisory:

| Tamper | Case | What a consumer sees |
|---|---|---|
| Scenario text changed after review (stale spec) | `review-pin-stale-spec` | `gate check` exit 1, `unreviewed-promotion` "its spec changed" |
| Evidence re-attested after review (stale evidence) | `review-pin-stale-evidence` | `gate check` exit 1, `unreviewed-promotion` "its evidence changed"; `subject status … shipped` exit 1 |
| Re-attest naming fewer files | `evidence-add-binds-only-named` | `evidence add` exit 0 binding only the files it names, nothing carried forward; `--drop-attachment` is refused (exit 2) |
| Refuted audit | `gate-check-audit-false-success` | `gate check` exit 1, `false-success` despite a faithful verdict |
| Indeterminate reviewer | `review-outcome-indeterminate-gap` | `gate check` exit 1, `unreviewed-promotion` "no signed review"; transition refused |
| Unavailable reviewer | `review-outcome-unavailable-gap` | as indeterminate |
| Sampled scenario with no audit | `gate-check-audit-sampled-missing` | `gate check` exit 1, `uncovered-cell` "sampled for audit" |
| Policy changed after approval | `policy-approve-changed-fails-closed` | `policy changed since approval` violation in `gate check` (exit 1); `status` still warns, exit 0 (0.22 D3) |
| Short SHA that names no commit in a finding | `finding-add-refused-unresolvable-short-sha` | `finding add` exit 2 |

A conformance fixture repository has no commits, so the resolving side of short
SHAs (`finding add/close` storing the full SHA) is pinned by
`crates/canon-cli/tests/finding.rs` instead.

## Reviews written before 0.23 pinning (`canon migrate`)

A review written before 0.23 pins evidence record files (0.15-0.22) or only
the commit it reviewed (before 0.15). The gate no longer compares either: such
a review does not count unless `canon migrate` can show it is still current and
pins it to what the evidence says. A fixture repository has no commits of its own to review against, so the
cannot-check side is the case here:

| Situation | Case | What a consumer sees |
|---|---|---|
| Pre-0.15 review, pinned commit not in the repository (fake sha) | `gate-check-unmigrated-review-needs-migrate` | `canon migrate` lists the review as `cannot check`, leaves it as it is and migrates the ledger; the review does not count |

The current and stale decisions of a migration, and the pre-0.15 reviews read
out of git history, need real commits and are pinned by
`crates/canon-cli/tests/migrate_pins.rs`.

## The version case (live stamp)

`cases/version` pins `canon --version` to the workspace version, and the
runner separately asserts that the blessed `expected/1.out` equals
`canon <CARGO_PKG_VERSION>`. A release bump without a re-bless therefore
fails with a pointed message, so the corpus is always stamped with the
version it describes.
