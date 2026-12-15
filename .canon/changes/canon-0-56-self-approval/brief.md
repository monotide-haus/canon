---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "flags, reason codes and record names are the spelling of what this change adds"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the items are independent; no single one is the key"
---
# A delegated approval refuses the brief's own author

Source: monotide-haus/canon#242 (pelago `shelf-records-capture`, approved with `--delegated` by its author, vivident-b2b/pelago@4fe7de47; forca `registry-commands`, where the author recorded a delegated approval locally and withdrew it, 2026-12-15). canon `7e38a2252` `crates/canon-cli/src/delegation.rs` (`check`, `SAME_ACTOR`), `crates/canon-cli/src/brief_approve.rs`.

## Intent

A delegation lets an agent approve a brief after another session reviewed it, so that two parties stand behind the approval: the reviewer and the approver. canon checks today that the reviewer is not the approver, but not that the approver is not the author. An owner that wrote its own brief can switch to the orchestrator role and approve it, and canon accepts it; that happened in pelago and nearly in forca on the same day. The author must be a third party to the approval, and canon must know who the author was to refuse.

## Desired outcome

==**`canon briefs approve --delegated` is refused with `DELEGATION_REQUIRED` reason `SELF_APPROVAL` when the approving actor or session wrote the brief.**==

- canon records who wrote a brief: `canon changes create` and every `canon briefs check` that runs under the planner role and finds the brief text changed since the last record append an author record (actor, session, digest, time) to the change. A brief has one or more authors.
- `canon briefs approve --delegated` takes the approving session from `--session` or the harness session variable, as other records do, and refuses when the actor or the session matches any author record of the change.
- The refusal names the author record it matched and the hint says another session with the delegated role must approve.
- `canon briefs get <id>` and `canon status` show `SELF_APPROVAL` as the reason a delegated approval is not ready, like the other reasons.
- A human approval (no `--delegated`) is not affected.

## User flow

1. F1 A planner writes a brief → canon records it as an author.
2. F2 The same actor or session tries `canon briefs approve --delegated` → refused with `SELF_APPROVAL`.
3. F3 A different session with the delegated role approves → the approval is written as today.

## Step detail

### F1 Authorship

The record is written to the change's ledger, not the brief, so the brief's digest does not move. A `canon briefs check` that finds the same digest as the last author record writes nothing. A brief changed by a tool other than canon is attributed at the next planner `canon briefs check`; until one runs, the approval is refused with `UNATTRIBUTED` so an unrecorded edit cannot slip past.

### F2 Refusal

The match is on actor id or session id, either one. The check runs with the other delegation conditions, after `SAME_ACTOR`, and writes nothing when it refuses.

### F3 Approval

An approver whose actor and session are both absent from the author records passes this check; the other conditions (independent review approved, no open blocker) still apply.

## Acceptance

- F1 Scenario: `canon changes create` as planner `a1` in session `s1` writes an author record for `a1`/`s1`. Failure path: a planner `canon briefs check` on an unchanged brief writes no second record.
- F2 Scenario: `--delegated` as actor `a1` is refused with `SELF_APPROVAL` naming the record. Failure path: actor `o2` in session `s1` is refused the same way.
- F2 Scenario: a brief edited outside canon after the last author record is refused with `UNATTRIBUTED` until a planner `canon briefs check` runs.
- F3 Scenario: actor `o2` in session `s2`, after an approving review by `r3`, approves. Failure path: the same call with an open blocker is refused with `OPEN_BLOCKER` as today.
- F3 Scenario: a human approval by the brief's author's operator, without `--delegated`, is written as today.

## Questions and assumptions

- Assumption: briefs approved before this release keep their approval; the check runs only at approval time.
- Assumption: session ids are as trustworthy as actor ids; canon does not prove either, the review does.
- Assumption: a change with no author record (created before this release) is attributed at its first planner `canon briefs check`, and `UNATTRIBUTED` covers it until then.

## Out of scope

- GitHub merge rules (approval on the head commit); pelago enforces that with a required review check.
- Refusing the author as the plan reviewer; `canon reviews brief` by the author is a separate question.

## Materials

- Read: `crates/canon-cli/src/delegation.rs` (`check`, `unmet`, `SAME_ACTOR`), `crates/canon-cli/src/brief_approve.rs` (`DelegatedCall`), `crates/canon-cli/src/brief_check.rs` (where the planner check runs), `canon/skills/reference/canon-policy.md` (delegation).
