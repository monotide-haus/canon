---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "tags, flags, policy keys and violation reasons are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "tags, flags, policy keys and violation reasons are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "tags, flags, policy keys and violation reasons are the spelling of what this change adds"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
---
# Evidence says where it ran, and live-proof scenarios close only on live evidence

Source: journey via secretariat, 2026-12-15 (thread 002c7b3d, messages 4835e731 and d93428fc: an omp adapter merged in pelago on tests that ran against a fake frame and an in-memory store, and failed on every real omp run). canon `7e38a2252` `crates/canon-cli/src/evidence.rs`, `crates/canon-gate/src/policy.rs` (`spec_coverage`), `crates/canon-gate/src/ci_run.rs`.

## Intent

canon records what class a piece of evidence is, which report cases it binds, and whether a CI run produced it. It does not record where the code under test ran: against fakes inside a package, against a real stack started for the test, or on the real server or device a person uses. A scenario that only a real run can prove therefore closes on a package test. That is how an adapter whose tests used a fake frame and a memory store was merged as verified and then failed against the real program. A team needs to say which scenarios need a real run and have the gate hold them open until one is recorded.

## Desired outcome

==**A scenario tagged `@proof:live` counts as covered only when its newest evidence was recorded with `--proof live` and names the environment it ran in.**==

- Scenarios take a third tag axis beside `@lane` and `@case`: `@proof:package`, `@proof:stack` or `@proof:live`. The values come from vocab like the other axes, and a repo may replace the set. A scenario with no `@proof` tag is `package`.
- `canon evidence add` and `canon evidence add-all` take `--proof <package|stack|live>`, default `package`. `--proof live` requires `--environment <text>`, one line naming the host or device and the build it ran (for example `gift-amd64b, serve image sha256:…`). The record stores both.
- `canon gate check` reports `uncovered-cell` with reason `live_proof_missing` for a `@proof:live` scenario whose newest evidence is not `live`, and `stack_proof_missing` for a `@proof:stack` scenario whose newest evidence is `package`. Live evidence also satisfies `stack`.
- `spec_coverage.require_proof` in `.canon/policy.yaml` turns this on, with `scope` (subject statuses, default `[verifying, shipped]`) and `mode` (`require` default, or `warn` for advisories only). Absent, nothing changes from 0.55.
- `canon status` and `canon subjects get` show, per subject, how many `@proof:live` scenarios are still waiting for live evidence.

## User flow

1. F1 A planner tags a scenario `@proof:live` → the gate holds it open while only package evidence exists.
2. F2 Someone runs the scenario on the real server or device and records `canon evidence add --proof live --environment …` → the gate counts it.
3. F3 A team turns the check on in `.canon/policy.yaml` with `mode: warn` first → the gate lists the scenarios that would fail and still passes.

## Step detail

### F1 Tagging

The tag axis is read the way `@lane` is: from the scenario's tags at `canon inventory sync`, refused at the scaffold when the value is outside the set in force, and shown by `canon context`.

### F2 Recording

`--environment` is free text but required and one line. A `--proof live` record without it is refused with `EVIDENCE_ARGUMENT_INVALID`, field `--environment`. `canon evidence add-all --from-ci` records `package` unless `--proof` is given, so a CI run cannot claim live proof by default.

### F3 Policy

`require_proof` follows `require_ci_run`'s shape: `{}` means every default. A malformed section is an `uncovered-cell` violation naming the allowed keys, so a typo fails closed. Changing the policy needs `canon policy approve`, as today.

## Acceptance

- F1 Scenario: with `require_proof: {}`, a verifying subject's `@proof:live` scenario whose only evidence is `package` makes `canon gate check` report `uncovered-cell` reason `live_proof_missing`. Failure path: the same scenario with live evidence passes.
- F1 Scenario: a `@proof:stack` scenario with live evidence passes, and with package evidence reports `stack_proof_missing`.
- F2 Scenario: `canon evidence add --proof live` with no `--environment` is refused with field `--environment`. Failure path: `--proof sometimes` is refused as outside the set.
- F2 Scenario: `canon evidence add-all --from-ci` with no `--proof` records `package`.
- F3 Scenario: `require_proof: { mode: warn }` lists the cell as an advisory and exits 0. Failure path: `require_proof: { mode: maybe }` fails the gate naming the allowed values.
- F3 Scenario: with no `require_proof` section, a `@proof:live` scenario with package evidence passes as in 0.55.

## Questions and assumptions

- Assumption: three values are enough; `stack` is a real database or service started for the test (Docker, `initdb`), `live` is the installation a person uses.
- Assumption: canon does not check that `--environment` is true; the reviewer of the scenario does, and an independent review is still required.
- Assumption: a newer `package` record after a `live` one reopens a `@proof:live` scenario, because the newest record is what the gate reads.

## Out of scope

- Proving where a run happened (attestation of the host); the record says, the reviewer checks.
- Review freshness after code changes and refusing self-approval (#242): a separate change in the same release.
- The brief design-reference lint: a separate change in the same release.

## Materials

- Read: `crates/canon-cli/src/evidence.rs` (record fields, `--class`), `crates/canon-gate/src/ci_run.rs` (the `require_ci_run` check this mirrors), `crates/canon-gate/src/policy.rs` (`spec_coverage` parsing), `canon/skills/reference/canon-authoring.md` (lanes), `canon-policy.md`, `canon-gate.md`.
