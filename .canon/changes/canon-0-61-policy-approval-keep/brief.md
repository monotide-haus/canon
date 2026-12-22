---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "file names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "file names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "file names, record fields and command names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the record fields they choose between"
---
# `canon briefs approve` keeps an existing approval of the same policy digest

Source: `monotide-haus/canon#324` (2026-12-20). Seen in `rhodeve/benthos`: `.canon/policy.approval.json` held a human approval (approver `journey`, guillotine #1024) of policy digest `sha256:9fb766ee…`. Approving another change's brief with `canon briefs approve --approver secretariat` rewrote the file with `approved_by`, `on_behalf_of` and `quoted_from` set to `secretariat`, although the policy had not changed. The owner reverted it twice by hand. Base `861189e9a`. Files read: `crates/canon-cli/src/brief_approve.rs` (`check_one`, `write_one`, `policy_current`, `co_approve_policy`, the text output), `crates/canon-cli/src/policy_approval.rs` (`approval_state`, `matching_approval_with_quote`, `plan_policy_approval_target`), `crates/canon-cli/src/dashboard_briefs.rs`, `crates/canon-cli/tests/record_format_058b.rs`, `crates/canon-cli/tests/status_evidence_approval.rs`, `.canon/specs/kind=feature/area=format/approvals.feature`.

## Intent

A direct or relayed `canon briefs approve` also approves the policy when the policy approval does not "match" the call. Today matching means an approval record whose approver, note, relay and quote all equal the call's (`matching_approval_with_quote`). So any brief approval with another approver or note, on a policy whose approval still covers its digest, replaces the policy approval. A human policy approval is then silently replaced by whoever approved a brief. The same happens to an approval file that does not read: it is overwritten by the brief's approver. A brief approval must not replace a policy approval that already covers the current policy, and must not erase a record it cannot read.

## Desired outcome

==**When `.canon/policy.approval.json` approves the current policy digest, `canon briefs approve` writes only the brief approval and leaves the policy approval file byte for byte unchanged, whoever approves the brief; when the file does not read, it refuses and writes nothing.**==

- A brief approval still co-approves the policy when the policy has no approval or its approval names another digest, as today. That co-approval names the brief's approver, as today.
- `canon policy approve` is unchanged: a person who approves the policy again on purpose still replaces the record.
- The CLI and the dashboard approve path behave the same, because both go through `check_one` and `write_one`.

## User flow

- F1: A person approves a brief on a repository whose policy approval covers the current policy, and canon keeps the policy approval.
- F2: A person approves a brief on a repository whose policy is unapproved or changed, and canon co-approves the policy as today.

## Step detail

### F1 The policy approval is kept

Step 1: `briefs approve` reads the policy approval state once (`approval_state`) and decides whether the policy needs a co-approval from this call:

| State | Direct or relayed call | Delegated call |
| --- | --- | --- |
| `NoPolicy` | no policy target | no policy target |
| `Approved` (digest matches) | no policy target; the file is not touched | no policy target |
| `Unapproved` | co-approve, as today | refused by the delegation check (`DELEGATION_REQUIRED`, reason `POLICY_UNAPPROVED`), as today |
| `Changed` | co-approve, as today | refused by the delegation check, as today |
| `Unreadable` | refuse (Step 4) | refused by the delegation check, as today (it runs first) |

Keys held back by `code_scopes` or `delegation` (`policy_held`) keep their current handling in the `NoPolicy`, `Approved`, `Unapproved` and `Changed` rows. In the `Unreadable` row the Step 4 refusal comes first, held keys or not.

Step 2: The same decision drives both the write pre-check in `check_one` and the journal targets in `write_one`. A call that needs no co-approval does not put `.canon/policy.approval.json` in the write pre-check, so a read-only approval file in the `Approved` state no longer refuses a brief approval.

Step 3: A repeat of the same brief approval reports `unchanged` when the brief's approval is unchanged and the policy needs no co-approval. In the `Unapproved` and `Changed` rows a repeat still writes the co-approval, as today. `matching_approval_with_quote` is not changed, because `canon policy approve` uses it.

Step 4 (failure): When the approval file exists but does not read (`Unreadable`), a direct or relayed `briefs approve` refuses and writes nothing. The code is the one the repository already uses for this file, by cause (`read_cause::policy_approval_code_of_text`): `POLICY_APPROVAL_CORRUPT` for bad JSON, a schema violation, a missing quote or an unknown format; `POLICY_APPROVAL_DENIED` when the system refuses the read; `POLICY_APPROVAL_UNAVAILABLE` for a read that a repeat may pass. The refusal carries no `error.field`: `.canon/policy.approval.json` is not part of the call's input, and ATIP-0002 1.1 keeps `field` a pointer into the input document, so the message names the file instead. A multi-id call reports the refusal per element with its code and hint, as other refusals do. The hint says to restore the file from git or have a person run `canon policy approve`. The three codes are added to the `briefs approve` codes in `schema_codes.rs`. The dashboard maps them to 409 (corrupt), 403 (denied) and 503 (unavailable). A repeat over an unreadable file refuses the same way instead of reporting `unchanged`.

Step 5: Output. When a direct or relayed call kept the policy approval, the text output says nothing about the policy (today it prints "; policy approval recorded too"). It prints that clause only when this call wrote the policy approval. A delegated call keeps its own line ("a delegated approval records no policy approval"). The JSON fields keep their meaning: `policyApproved` is true when the policy is approved after the call (kept or written; false for delegated calls and held keys, as today).

### F2 Co-approval when the policy needs it

Step 1: In the `Unapproved` and `Changed` rows, a direct or relayed brief approval co-approves the policy as today, through the op journal, with the brief approval's approver, note, relay and quote.

Step 2 (failure): A crash between the change_state record and the policy approval target is reconciled by the op journal as today. Because `format.approvals.01` crashes over an already approved policy, it no longer exercises the policy target after the fix; a new crash test on an `Unapproved` policy covers it.

## Acceptance

- F1 Scenario: a repository whose `.canon/policy.approval.json` names `journey` for the current digest. A direct approval of another change's brief by `secretariat`, a relayed approval (`--relayed-via chat --relay-ref guillotine:1` with the role and digest flags that path requires) and a delegated approval each record the brief approval and leave the policy approval file byte for byte unchanged. The direct and relayed text output prints no policy clause; the delegated one prints its own line. A repeat of the direct approval reports `unchanged`. With the approval file made read-only, the direct approval still succeeds.
- F1 Scenario (failure path): a `.canon/policy.approval.json` that is not valid JSON, and one that breaks its schema, each make a single-id direct `briefs approve` refuse with `POLICY_APPROVAL_CORRUPT` and no `error.field`, the message naming the file; the approval file, the brief and the ledger are unchanged. A repeat refuses the same way. The dashboard approve path answers 409 with the same code.
- F2 Scenario: with no approval file, a direct brief approval writes `.canon/policy.approval.json` with the brief's approver and prints the policy clause. After `.canon/policy.yaml` changes, a relayed brief approval rewrites it for the new digest with the relay fields.
- F2 Scenario (failure path): on an `Unapproved` policy, a crash injected after the change_state target and after the policy target is reconciled by the next run into one change_state record, one policy approval and the display line. The existing `format.approvals.01` test passes unchanged.
- The last step of the `format.files.11` test asserts the approval file is byte for byte unchanged.
- Docs updated: `canon/skills/reference/canon-gate.md` and `canon-subject.md` (the co-approval sentences), the module doc of `brief_approve.rs` and the `--idempotency-key` help. The `CHANGELOG` entry is written by the release commit. Regenerated: the CLI spec, the docs blocks and the conformance expectations if they change.
- `just lint`, the touched test files and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: the fix does not try to tell a human approver from an agent; canon cannot. It only stops a brief approval from touching a policy approval that covers the current digest, or one it cannot read.
2. Assumption: a changed policy is still co-approved by the brief's approver (F2), as today. Whether a brief approval should ever approve a changed policy is a separate question, left out here.
3. Assumption: repositories already downgraded are repaired by hand, as `rhodeve/benthos` did; canon does not detect or restore an earlier approver.
4. Assumption: `canon policy approve` keeps replacing the record on purpose.

## Out of scope

- Telling human approvers from agents, or refusing `--approver secretariat`.
- Stopping brief approvals from co-approving a changed policy.
- Any change to the policy approval file format or to `canon policy approve`.

Approved: journey 2026-12-21T18:49:24Z (approval) — "clean plan review: round 4 approve, no open blocker (review 01MACYPGMZXWSD3KZRWPXGD3RB)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MACYPGMZXWSD3KZRWPXGD3RB) (code tree 978a8b2e8066ebdd97520904c58968d8fbc3c506) (brief sha256:90b283627b6b746ca37daa4cba0e2b3fc813e1976f0c53af19ec8491e0568b60)
