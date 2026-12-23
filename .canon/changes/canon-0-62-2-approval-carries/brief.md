---
kind: feature
touches: []
---
# An approval holds until its change ends

## Materials

- What an approval covers today: .canon/changes/canon-0-62-brief-contract-digest/brief.md
- Where approvals and their records are kept: ARCHITECTURE.md#storage-and-lifecycle

## Intent

User names: `BRIEF_APPROVAL_STALE`.

An approved brief is corrected while the work goes on: a number, an acceptance line, a step told more exactly. Today every such edit takes the approval away. Test results are refused, the gate check fails and the subject cannot ship until somebody reads and answers again. The questions repeat what was already answered, and the work stands still each time.

## Desired outcome

==**An approval, once given, holds until its change ends.**== A later edit is said and kept on record, and the work goes on. A person is asked again only when what they themselves agreed to has become a different scope.

## User flow

1. F1 A person or agent edits an approved brief → records test results, runs the gate check, ships or reopens → canon does it, warns that the brief changed and names the sections → ==**nobody is asked again.**==
2. F2 A person approved the brief with their own answer, and its scope is edited → the next command that needs the approval is refused as today → the person answers again, or the text is put back.

## Step detail

### F1 An edited brief goes on

==**The edit is said, not asked.**==

- The warning keeps the code `BRIEF_APPROVAL_STALE` and names the changed sections. When canon cannot say which ones changed, it says that instead, and the approval holds.
- A test result or a move of the subject recorded meanwhile carries a note: the code, the change and the changed sections. The note is optional, so canon 0.62.0 and 0.62.1 read these records.
- The gate check passes with the warning. `canon status` shows the brief as approved, with what changed, and names no step for a person because of it.
- With the approved text put back, warning and note are gone.
- A new approval stays possible at any time and covers the text as it is then.

### F2 A changed scope is asked again

- Scope is the sections User flow and Out of scope, and the kind of the brief.
- A person's own answer is one they recorded, or one an agent recorded for them after asking. An approval given under a delegation holds through every edit but one.
- That one: after the approval the brief is marked as touching a risk the delegation keeps for a person, such as a deletion or money. Then a person is asked.
- The refusal, its code and the way out are those of today.

## Acceptance

- F1:
  - Step detail is edited, once under a person's approval and once under a delegated one. ==**A test result is recorded with the warning and the note.**==
  - The gate check then exits 0 with the warning, the subject ships, and status names no step for a person.
  - After an edit of User flow under a delegated approval the same is true.
  - Failure path: when the approved text cannot be found any more, the command goes on and its warning says so.
- F2:
  - Under a person's approval, a new flow, a changed Out of scope or a changed kind is asked again. Test results and the ship are refused, as today.
  - Under a delegated approval, a deletion marked after it is refused the same way when the delegation excludes deletions.
  - Failure path: with the approved text put back the same command goes through without a warning.
- A brief that was never approved, and one whose change was reopened, are refused as today.

## Questions and assumptions

- Assumption: an edit that widens the work also changes the flows or what is out of scope.

## Out of scope

- The approval of the policy.
- The plan review a delegated approval needs, and the check that the text shown is the text approved.
- What a review of a chore covers.
- The deletion of a brief.

Approved: journey 2026-12-23T15:40:02Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAHRTKSYFPGMJBTW981AQCCK)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHRTKSYFPGMJBTW981AQCCK) (code tree df637cee74e2e2f9319e14d5b6fd731b17a74c0f) (brief sha256:78ee7c0b4448ab76c0297d7dda869339afcfef121d777267ba13213b345d0a10)
