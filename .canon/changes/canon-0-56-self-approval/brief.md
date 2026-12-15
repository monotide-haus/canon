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

- canon keeps the brief's authors in `.canon/changes/<slug>/authors.jsonl`, one line per author record (actor, session, the brief's approval digest without its `Approved:` line, time). The file sits beside the brief, so the brief's digest does not move; in remote mode it is written as a record file.
- Two write commands add records: `canon changes create` and a new `canon briefs attribute <id>`, both taking `--actor` (or `CANON_ACTOR`) and `--session` (or a new `CANON_SESSION`), both required. `canon briefs attribute` appends a record when the brief's digest differs from the last record and writes nothing otherwise. `canon briefs check` stays read-only.
- `canon briefs approve --delegated` takes `--session` (or `CANON_SESSION`), required, and is refused with `INPUT_INVALID` without one. It refuses with `SELF_APPROVAL` when its actor or its session matches any author record of the change, naming the record; the hint says another session holding the delegated role must approve.
- When the brief's current digest has no author record, `--delegated` is refused with `UNATTRIBUTED`, and `canon briefs get <id>` and `canon status` show `UNATTRIBUTED` with the planner's next step `canon briefs attribute`. `SELF_APPROVAL` depends on the caller, so, like `SAME_ACTOR`, it shows only at approval time.
- The plan review the approval rests on must not be by an author: when the latest plan review's reviewer actor or session matches an author record, `--delegated` is refused with `SELF_REVIEW`, naming the review and the record. Otherwise an author could review their own brief and let any third session approve it.
- `--session` defaults to the harness session variable when one is set (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`), on `changes create`, `briefs attribute` and `briefs approve --delegated`; an explicit `--session` or `CANON_SESSION` that differs from it is refused with `INPUT_INVALID`, so a session cannot record under another session's id by mistake.
- An `authors.jsonl` line that does not parse (for example a merge conflict) refuses `--delegated` with `UNATTRIBUTED`, naming the line, so a lost author cannot approve.
- A human approval (no `--delegated`) is not affected.

## User flow

1. F1 A planner creates the change and edits the brief → `canon changes create` and `canon briefs attribute` record the planner as an author.
2. F2 The same actor or session tries `canon briefs approve --delegated` → refused with `SELF_APPROVAL`.
3. F3 A different session with the delegated role approves an attributed brief → the approval is written as today.

## Step detail

### F1 Authorship

Records accumulate; a later author never removes an earlier one, so every session that wrote any version of the brief is excluded from approving it. A brief edited without `canon briefs attribute` has a digest no record carries, which `UNATTRIBUTED` catches.

### F2 Refusal

The match is on actor id or session id, either one, so renaming the actor in the same session does not pass. In `delegation::check` the order is: `UNATTRIBUTED` right after the policy conditions, then `SELF_APPROVAL` (it depends on no review, so an author is told at once), then `NO_REVIEW`, `REVIEW_REVISE`, `SAME_ACTOR`, `SELF_REVIEW` and `OPEN_BLOCKER`. A refusal writes nothing.

### F3 Approval

An approver whose actor and session are both absent from the author records passes this check; the other conditions (independent review approved, no open blocker) still apply.

## Acceptance

- F1 Scenario: `canon changes create` as `a1`/`s1` writes an author record; after an edit, `canon briefs attribute` as `p2`/`s2` appends a second record and keeps `a1`/`s1`. Failure path: `canon briefs attribute` without `--session` is refused with `INPUT_INVALID` and writes nothing.
- F1 Scenario: `canon briefs attribute` on an unchanged brief writes no second record, and `canon briefs check` never writes.
- F2 Scenario: `--delegated` as `a1` in session `s9` is refused with `SELF_APPROVAL` naming the record. Failure path: actor `o2` in session `s1` is refused the same way, and `--delegated` without `--session` is refused with `INPUT_INVALID`.
- F2 Scenario: a brief edited after its last author record is refused with `UNATTRIBUTED`, and `canon briefs get` shows `UNATTRIBUTED` with `canon briefs attribute` as the next step.
- F2 Scenario: author `a1`/`s1` records the plan review that approves; `o2`/`s2` then runs `--delegated` and is refused with `SELF_REVIEW` naming the review. Failure path: the same with a review by `r3`/`s3` approves.
- F2 Scenario: with `PI_SESSION_ID=s1` set, `canon briefs attribute --session s9` is refused with `INPUT_INVALID`, and without `--session` it records `s1`. Failure path: an `authors.jsonl` line that does not parse refuses `--delegated` with `UNATTRIBUTED` naming the line.
- F3 Scenario: `o2`/`s2`, after an approving review by `r3`, approves an attributed brief. Failure path: the same call with an open blocker is refused with `OPEN_BLOCKER` as today.
- F3 Scenario: a human approval without `--delegated` is written as today with no author check.

## Questions and assumptions

- Assumption: briefs approved before this release keep their approval; the check runs only at approval time.
- Assumption: a change created before this release has no author record and is refused with `UNATTRIBUTED` until its planner runs `canon briefs attribute`.
- Assumption: session ids are as trustworthy as actor ids; canon does not prove either, the review does.
- Assumption: `DELEGATION_REQUIRED` is used instead of #242's `APPROVAL_REFUSED`, to match the other delegation refusals.

## Out of scope

- GitHub merge rules (approval on the head commit); pelago enforces that with a required review check.
- Comparing sessions in `SAME_ACTOR` (reviewer against approver).

## Materials

- Read: `crates/canon-cli/src/delegation.rs` (`check`, `REASONS`, `steps`, `SAME_ACTOR`), `crates/canon-cli/src/brief_approve.rs` (`approval_digest`, `DelegatedCall`), `crates/canon-cli/src/approval_relay.rs` (a per-change side file), `crates/canon-cli/src/cli/change.rs`, `crates/canon-cli/src/cli/brief.rs`, `crates/canon-cli/src/spec.rs` (`ENV_VARS`), `crates/canon-cli/src/remote/mod.rs` (`CLASSES`), `canon/skills/reference/canon-policy.md`.

Approved: journey 2026-12-15T07:06:34Z — "clean plan review: round 2 approve, no open blocker (review 01M9W86Q0NA0QN0NFHA04YM2V8)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01M9W86Q0NA0QN0NFHA04YM2V8) (code tree a887fde3c5c0f76c7297a67fe0ed817d3cf707e7) (brief sha256:ec8ca89e0a6fefa7ba1ed477f48fd333041a450c37e5e657eb8434bc177c4945)
