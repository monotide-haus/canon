---
kind: feature
touches: []
---
# A brief approval never approves a changed policy

Source: a follow-up of the web approval of 0.63.0; [every risky action has accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval).

## Intent

A person who approves a brief is shown the brief and not the policy. Today an approval typed on the command line, or relayed by an agent, also approves a policy that changed since its approval, and says so only afterwards. The policy is what the gate grades against, so a changed one needs an answer of its own.

This replaces one row of the approved change canon-0-61-policy-approval-keep: in the table of its flow F2, the row of a changed policy, "co-approve, as today", and with it the sentence that a repeat on a changed policy still writes the approval. It is a changed behaviour of a stable command and is listed in the changelog under Changed.

## Desired outcome

==**A policy that changed since its approval is never approved along with a brief, on any path: only the policy approve command of canon approves it.**==

- The brief is approved all the same. The answer and the printed line say that the policy is not approved and name the command that approves it, and the answer's policyApproved is false.
- A policy that was never approved is still approved with the first brief on the command line, as today. The web page holds it back, as in 0.63.0.
- An approval of the current policy stays untouched, and a delegated approval never touches the policy, as today.
- Every text of canon that says one answer approves the brief and the policy says it of the first approval only.

## User flow

- F1: A brief is approved while the policy has changed since its approval, and the policy stays as it is until a person approves it itself.
- F2: The first brief of a repository whose policy was never approved is approved, and on the command line the policy is approved with it, as today.

## Step detail

### F1 A changed policy waits for its own approval

Step 1: A person approves a brief, directly or through a relaying agent, on the command line or on the local dashboard. The brief is approved and the policy approval on record is not written. The printed line says that the policy changed since its approval and was not approved, and names the command. The answer carries the same as a warning. Where guarded policy settings differ, they are named as today.

Step 2 (failure): The same approval repeated changes nothing and reports the brief as unchanged, with the same note on the policy. Until a person approves the policy, the gate stays closed, and several briefs approved in one call leave the policy alone as one does.

### F2 The first approval

Step 1: A repository has no approval record for its policy. A typed or relayed approval approves the brief and the policy in the name of the brief's approver, and says so, as today. A click on the web page approves the brief alone.

Step 2 (failure): A crash between the two records is reconciled by the next run into one of each, as today. A policy whose guarded settings hold it back is not approved, and the line names the settings, as today.

## Acceptance

- F1: after an approved policy gets one more comment line, a direct approval, a relayed one, one of two briefs at once and one on the dashboard each approve the brief, leave the policy approval record byte for byte as it was, answer policyApproved false and name the command. A repeat reports unchanged. The gate still fails over the policy.
- F1 (failure): with the policy approve command run afterwards, the gate passes over the policy, so the note names a way that works.
- F2: with no approval record, a direct approval writes it with the brief's approver and prints that it did; the crash cases of the approved change still pass unchanged; a click on the web writes none.
- Tests that change: in the approved change, the fifth scenario of the approval records loses its changed-policy half, which now asserts that nothing is approved. Its other scenarios stay as they are.

## Questions and assumptions

1. Assumption: the dashboard of a local folder counts as a path of its own and follows the same rule; its notice says that the policy is not approved.
2. Assumption: no field is added to the answer. The note travels as a warning, so scripts that read the answer keep working.
3. Assumption: a repository that relied on brief approvals to renew its policy now has a person run the policy approve command once after each change.

## Out of scope

- The first approval of a policy, which stays as it is on the command line.
- What the policy approve command does, and the format of the approval record.
- A web page for approving the policy.

Approved: journey 2026-12-24T02:24:51Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJXSGNZ467E1VMVWTBQC8SF)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJXSGNZ467E1VMVWTBQC8SF) (code tree 667f6cbc5fa6aa69ac0fdccf3ae0a7de4457a3ec) (brief sha256:707700cae4eef393956ec2108942690c16e2e78c19729778f6634cfd406702fe)
