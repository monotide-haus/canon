---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "rule ids, error codes, reason names and commands are the exact contract of this change"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "rule ids, error codes, reason names and commands are the exact contract of this change"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "rule ids, error codes, reason names and commands are the exact contract of this change"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the exact commands and reason codes they decide"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "each acceptance item covers an independent flow or failure path"
---
# Catch unattributed briefs in briefs check and reviews brief

Source: monotide-haus/canon#273; `.canon/changes/canon-0-56-self-approval/brief.md`; `crates/canon-cli/src/authors.rs`; `crates/canon-cli/src/brief_check.rs`; `crates/canon-cli/src/brief_approve.rs`; `crates/canon-cli/src/review.rs`; `crates/canon-cli/src/cli_error.rs`.

## Intent

When a planner edits a brief after creating the change and omits author attribution, the check passes and an independent reviewer records a plan review. The missing author record surfaces only later when the orchestrator tries delegated approval and is refused. Catching the gap during brief checks and refusing unattributed plan reviews stops wasted review rounds.

## Desired outcome

==**An unattributed brief is blocked by `canon briefs check` under a delegated policy and refused by `canon reviews brief` before any plan review is recorded.**==

- Under a non-empty `delegation:` policy, `briefs check` emits non-waivable blocker `brief.unattributed` on an unapproved brief when `authors.jsonl` is unreadable, corrupt, or misses the current digest.
- Frontmatter `waive` entries targeting `brief.unattributed` fail with `brief.waiver-invalid`.
- Non-delegated repos, approved briefs, and human `briefs approve --approver` stay unaffected; `approval_blockers` excludes `brief.unattributed`, preserving `DELEGATION_REQUIRED` reason `UNATTRIBUTED`.
- `reviews brief` exits 2 with `BRIEF_INVALID` reason `UNATTRIBUTED` and writes nothing on unreadable, corrupt, or missing attribution. `UNATTRIBUTED` is registered in `BRIEF_INVALID_REASONS`, `tests/atip_reasons.rs`, and `canon.cli.json`.

## User flow

1. F1 ==**A planner edits a brief in a delegated repo and runs the check → an unattributed blocker stops progress until authorship is recorded.**==
2. F2 A reviewer attempts a plan review on an unattributed brief → canon refuses and writes nothing until authorship is recorded.

## Step detail

### F1 Early blocker in briefs check

==**`brief_check::check_text` emits blocker `brief.unattributed` at line 1 when an unapproved, non-legacy brief in a delegated repo lacks a valid author record.**==

Update `authors::read` to treat only `NotFound` as absent and surface other read errors (including invalid UTF-8) via `read_error`. On `read_error` or `bad_line`, `brief_check::check_text` and `delegation::check` emit a file-repair hint, never `briefs attribute`. Otherwise when `!authors::carries(&records.list, &digest)`, `brief_check::check_text` names the digest and hints `canon briefs attribute <change> --actor <planner id> --session <its session>`. Reject `brief.unattributed` in `apply_waivers` with `brief.waiver-invalid`, and exclude it in `brief_approve::approval_blockers` alongside `COVERAGE_RULES`.

### F2 Refusal in reviews brief

In `review::run_brief`, verify `--digest` matches `approval_digest(&text)` (`RELAY_DIGEST_STALE`) first, then read `authors::read(&repo, &checked.change)`. On `read_error` or `bad_line`, emit `BRIEF_INVALID` reason `UNATTRIBUTED` naming the file/line and repair hint and exit 2. When `!authors::carries(&records.list, &digest)`, emit `BRIEF_INVALID` reason `UNATTRIBUTED` naming the digest and `canon briefs attribute` hint and exit 2. Register `UNATTRIBUTED` in `BRIEF_INVALID_REASONS` (`cli_error.rs`), add its audit row in `tests/atip_reasons.rs`, and regenerate `docs/cli/canon.cli.json`.

## Acceptance

- F1 Scenario: in a delegated repo, editing `brief.md` makes `briefs check` exit 1 with `brief.unattributed` and a `canon briefs attribute` hint; attributing clears it to 0 blockers.
- F1 Failure path: invalid UTF-8 or a corrupt line in `authors.jsonl` yields `brief.unattributed` with a repair hint (not `briefs attribute`); waiving `brief.unattributed` yields `brief.waiver-invalid`.
- F1 Scenario: repos without `delegation:` and approved briefs emit no `brief.unattributed`; human `briefs approve --approver` succeeds without `authors.jsonl`, and `--delegated` still returns `DELEGATION_REQUIRED` reason `UNATTRIBUTED`.
- F2 Scenario: `canon reviews brief` on an unattributed brief exits 2 with `BRIEF_INVALID` reason `UNATTRIBUTED` and writes nothing; after `canon briefs attribute`, `reviews brief` records the review.
- F2 Failure path: invalid UTF-8 or a corrupt line refuses `reviews brief` with `BRIEF_INVALID` reason `UNATTRIBUTED` and a repair hint; stale `--digest` still refuses `RELAY_DIGEST_STALE` first, and `atip_reasons` passes.

## Questions and assumptions

- Assumption: `canon briefs check` enforces `brief.unattributed` only when `.canon/policy.yaml` has a non-empty `delegation:` section, keeping human-only repos unaffected.
- Assumption: `canon reviews brief` always requires a current author record because `canon changes create` writes `authors.jsonl` and plan reviews serve delegated approval.
- Assumption: `BRIEF_INVALID` reason `UNATTRIBUTED` fits `reviews brief` under `atip/2` `<SUBJECT>_<CONDITION>` without overloading `DELEGATION_REQUIRED`.

## Out of scope

- Auto-writing `authors.jsonl` during `canon briefs check`.
- Changing `SELF_APPROVAL` or `SELF_REVIEW` checks in `delegation.rs`.

## Materials

- Read: `.canon/changes/canon-0-56-self-approval/brief.md`, `crates/canon-cli/src/authors.rs`, `crates/canon-cli/src/brief_check.rs`, `crates/canon-cli/src/brief_approve.rs`, `crates/canon-cli/src/review.rs`, `crates/canon-cli/src/delegation.rs`, `crates/canon-cli/src/cli_error.rs`, `crates/canon-cli/tests/self_approval.rs`.

Approved: journey 2026-12-17T02:02:06Z — "clean plan review: round 2 approve, no open blocker (review 01MA0VK0RBXPS46HA76DF1K89H)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA0VK0RBXPS46HA76DF1K89H) (code tree ad75ceedecfbb04984e79fa3b8922637d825f68b) (brief sha256:731261238f096764f12ffa68caba48b4b7c097bc3fb8d9494277ef80a8c0be89)
