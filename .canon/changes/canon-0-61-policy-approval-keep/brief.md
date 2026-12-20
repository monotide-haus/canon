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

Source: `monotide-haus/canon#324` (2026-12-20). Seen in `rhodeve/benthos`: `.canon/policy.approval.json` held a human approval (approver `journey`, guillotine #1024) of policy digest `sha256:9fb766ee…`. Approving another change's brief with `canon briefs approve --approver secretariat` rewrote the file with `approved_by`, `on_behalf_of` and `quoted_from` set to `secretariat`, although the policy had not changed. The owner reverted it twice by hand. Base `861189e9a`. Files read: `crates/canon-cli/src/brief_approve.rs` (`write_one`, the `policy_current` and `co_approve_policy` conditions), `crates/canon-cli/src/policy_approval.rs` (`approval_state`, `matching_approval_with_quote`, `plan_policy_approval_target`), `.canon/specs/kind=feature/area=format/approvals.feature`.

## Intent

`canon briefs approve` also approves the policy when the policy is not already approved by the same answer. Today "already approved" means an approval record whose approver, note, relay and quote all equal the current call's. So a brief approved by anyone else, on a policy whose approval still matches its digest, replaces the policy approval with the new approver. The policy approval then names someone who never answered for the policy, and a human approval is silently downgraded. Only a person approves a canon policy, so a brief approval must never move the policy approval away from the person who gave it.

## Desired outcome

==**When `.canon/policy.approval.json` already approves the current policy digest, `canon briefs approve` writes only the brief approval and leaves the policy approval file byte for byte unchanged, whoever approves the brief.**==

- A brief approval still co-approves the policy when the policy has no approval or its approval names another digest, as today.
- `canon policy approve` is unchanged: a person who approves the policy again on purpose still replaces the record.

## User flow

- F1: A person approves a brief on a repository whose policy approval matches the current policy, and canon keeps the policy approval.
- F2: A person approves a brief on a repository whose policy is unapproved or changed, and canon co-approves the policy as today.

## Step detail

### F1 The policy approval is kept

Step 1: `briefs approve` reads the policy approval state (`approval_state`). When it is `Approved` (the record's `policy_digest` equals the current policy digest), the policy needs nothing from this call: no policy approval target is planned, and the op journal holds only the brief's targets.

Step 2: The result's `policyApproved` stays true, and the call's idempotency (`unchanged` on a repeat) depends only on the brief's own approval, not on whether the existing policy approval names the same approver, note, relay or quote.

Step 3: Direct, relayed and delegated approvals behave the same way. A delegated approval never writes the policy approval today and still does not.

Step 4 (failure): When the approval file exists but is unreadable (`Unreadable`), `briefs approve` refuses as today and writes nothing; it never treats an unreadable approval as approved or replaces it.

### F2 Co-approval when the policy needs it

Step 1: When the state is `Unapproved` or `Changed`, a direct or relayed brief approval co-approves the policy as today, through the op journal, with the brief approval's approver, note, relay and quote.

Step 2 (failure): A crash between the change_state record and the policy approval is reconciled by the op journal as today (`format.approvals.01`); the fix changes only whether the policy target is planned.

## Acceptance

- F1 Scenario: a repository whose policy approval names `journey` for the current digest; `canon briefs approve <other change> --approver secretariat --note "…" --actor …` writes the brief's approval, and `.canon/policy.approval.json` is byte for byte unchanged. The same holds for a relayed approval (`--relayed-via chat --relay-ref guillotine#1`) and a delegated one. A repeat of the same brief approval reports `unchanged`.
- F1 Scenario (failure path): an unreadable `.canon/policy.approval.json` makes `briefs approve` refuse as today and leaves both files unchanged.
- F2 Scenario: with no approval file, a direct brief approval writes `.canon/policy.approval.json` with the brief's approver; after `.canon/policy.yaml` changes, a relayed brief approval rewrites it for the new digest with the relay fields.
- F2 Scenario (failure path): the existing `format.approvals.01` crash-and-reconcile test passes unchanged.
- `just lint`, the touched test files, the conformance expectations and `canon gate check` on this repository pass.

## Questions and assumptions

1. Assumption: the fix does not try to tell a human approver from an agent; canon cannot. It only stops a brief approval from touching a policy approval that already covers the current digest.
2. Assumption: repositories that were already downgraded are repaired by hand, as `rhodeve/benthos` did; canon does not detect or restore an earlier approver.
3. Assumption: `canon policy approve` keeps replacing the record on purpose; it is the command a person uses to approve the policy.

## Out of scope

- Telling human approvers from agents, or refusing `--approver secretariat`.
- Any change to the policy approval file format or to `canon policy approve`.
