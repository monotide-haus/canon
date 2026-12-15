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

- Scenarios take a third tag axis beside `@lane` and `@case`: `@proof:package`, `@proof:stack` or `@proof:live`. The set is closed and ordered `package < stack < live`; a repo cannot replace it, because the order, the default and the `live`-only rules depend on it. A scenario with no `@proof` tag is `package`.
- `canon evidence add` and `canon evidence add-all` take `--proof <package|stack|live>`, default `package`. `--proof live` requires `--environment <text>`, one line naming the host or device and the build it ran (for example `gift-amd64b, serve image sha256:…`). The record stores both.
- `canon gate check` reports `uncovered-cell` with reason `live_proof_missing` for a `@proof:live` scenario whose newest evidence is not `live`, and `stack_proof_missing` for a `@proof:stack` scenario whose newest evidence is `package`. Live evidence also satisfies `stack`.
- Like `require_ci_run`, the check judges only in-scope scenarios outside `spec_coverage.exclude_lanes` that already have declared evidence; an audit record is ignored, and a scenario with no evidence belongs to `require_evidence`. Under `mode: require`, `canon subjects move <id> --to shipped` applies the same decision when `shipped` is in `scope`, and `--override-reason` does not waive it.
- `spec_coverage.require_proof` in `.canon/policy.yaml` turns this on, with `scope` (subject statuses, default `[verifying, shipped]`) and `mode` (`require` default, or `warn` for advisories only). Absent, nothing changes from 0.55.
- `canon status` and `canon subjects get` show, per subject, how many `@proof:live` scenarios are still waiting for live evidence.

## User flow

1. F1 A planner tags a scenario `@proof:live` → the gate holds it open while only package evidence exists.
2. F2 Someone runs the scenario on the real server or device and records `canon evidence add --proof live --environment …` → the gate counts it.
3. F3 A team turns the check on in `.canon/policy.yaml` with `mode: warn` first → the gate lists the scenarios that would fail and still passes.

## Step detail

### F1 Tagging

The tag is read from the scenario's tags at `canon inventory sync`, refused at the scaffold when the value is outside `package|stack|live`, and shown by `canon context`.

### F2 Recording

`--environment` is free text, required for `--proof live`, non-empty and one line. A `--proof live` record without it is refused with `EVIDENCE_ARGUMENT_REQUIRED`, field `--environment`; a blank or multi-line value is refused with `EVIDENCE_ARGUMENT_INVALID`. `--environment` on a `package` or `stack` record is refused with `EVIDENCE_ARGUMENT_CONFLICT`, and so are both flags on `canon evidence audit`. `canon evidence add-all --from-ci` records `package` unless `--proof` is given, so a CI run cannot claim live proof by default.

### F3 Policy

`require_proof` sits under `spec_coverage` like `require_ci_run`: `{}` means `scope: [verifying, shipped]` and `mode: require`. `mode` accepts `require` or `warn`; omitting the section turns the check off. Under `mode: warn`, `canon gate check` emits one `proof_missing` advisory per scenario in `advisories[]`, shaped like `stale_evidence`, and exits 0. A malformed `require_proof` poisons `spec_coverage` and reports `uncovered-cell spec_coverage` naming the allowed keys or values, so a typo fails closed. When `require_ci_run` and `require_proof` both cover a scenario, its newest record must satisfy both (a CI job on the live host records `--from-ci --proof live --environment …`), or the repo separates them by `scope` or `exclude_lanes`. Changing the policy needs `canon policy approve`, as today.

## Acceptance

- F1 Scenario: with `require_proof: {}`, a verifying subject's `@proof:live` scenario with live evidence passes `canon gate check`. Failure path: the same scenario whose only evidence is `package` reports `uncovered-cell` reason `live_proof_missing`.
- F1 Scenario: `@proof:live` on a scenario passes the scaffold. Failure path: `@proof:bogus` is refused at the scaffold as outside `package|stack|live`.
- F1 Scenario: under `mode: require` with `shipped` in scope, `canon subjects move --to shipped` of a subject with a `live_proof_missing` scenario is refused, and `--override-reason` does not waive it.
- F1 Scenario: a `@proof:stack` scenario with live evidence passes, and with package evidence reports `stack_proof_missing`.
- F2 Scenario: `canon evidence add --proof live --environment "gift-amd64b, serve image sha256:abc"` records both fields. Failure path: with no `--environment` it is refused with `EVIDENCE_ARGUMENT_REQUIRED`; a multi-line value with `EVIDENCE_ARGUMENT_INVALID`; `--proof sometimes` as outside the set.
- F2 Scenario: `canon evidence add-all --from-ci` with no `--proof` records `package`.
- F3 Scenario: `require_proof: { mode: warn }` lists the cell as an advisory and exits 0. Failure path: `require_proof: { mode: maybe }` fails the gate naming the allowed values.
- F3 Scenario: with no `require_proof` section, a `@proof:live` scenario with package evidence passes as in 0.55.

## Questions and assumptions

- Assumption: three values are enough; `stack` is a real database or service started for the test (Docker, `initdb`), `live` is the installation a person uses.
- Assumption: canon does not check that `--environment` is true; the reviewer of the scenario does, and an independent review is still required.
- Assumption: a newer `package` record after a `live` one reopens a `@proof:live` scenario, because the newest declared record is what the gate reads, as for `require_ci_run`. Teams keep `@proof:live` scenario ids out of package-only `add-all` reports, or record live proof again after the batch.

## Out of scope

- Proving where a run happened (attestation of the host); the record says, the reviewer checks.
- Review freshness after code changes and refusing self-approval (#242): a separate change in the same release.
- The brief design-reference lint: a separate change in the same release.

## Materials

- Read: `crates/canon-cli/src/evidence.rs` (record fields, `--class`), `crates/canon-gate/src/ci_run.rs` (the `require_ci_run` check this mirrors), `crates/canon-gate/src/policy.rs` (`spec_coverage` parsing), `canon/skills/reference/canon-authoring.md` (lanes), `canon-policy.md`, `canon-gate.md`.

Approved: journey 2026-12-15T06:51:06Z — "clean plan review: round 2 approve, no open blocker (review 01M9W74SGMJK5TXYYGN0NC5DBE)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9W74SGMJK5TXYYGN0NC5DBE) (code tree a887fde3c5c0f76c7297a67fe0ed817d3cf707e7) (brief sha256:a1c40cddbca148303f90572158dcb328ed709f42b7afe849abb1127d31b070c9)
