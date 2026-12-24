---
kind: feature
touches: []
---
# A delegated approval waits for every open blocker of the change

Source: `monotide-haus/canon#370`.

## Materials

| sentence of the design (place) | this brief | difference and why |
|---|---|---|
| "a risky effect MUST have the policy-required accountable approval before it is treated as complete; a field declaration alone MUST NOT be described as enforcement." ([Accountable approval](ARCHITECTURE.md#4-every-risky-action-has-accountable-approval)) | F1 | none: the approval says there is no open blocker; this makes that true. |

Counted on 24 December 2026 from the records of this repository and two others: 20 of 497 delegated approvals were given while a blocker of a plan review of the same change was open, 18 (13 briefs) in one repository and one in each of the others. For 17 of them a blocker is still open. Those approvals stand.

## Intent

User names: `briefs approve --delegated`, `briefs get`, `findings close`, `OPEN_BLOCKER`.

An approval by delegation records that no blocker is open. It counts only the blockers of reviews that read the contract as it is now. After an edit of the contract and one approving review of the new text, an older blocker no longer counts, although nobody closed it or said why.

## Desired outcome

==**A delegated approval waits until every blocker of every plan review of the change is closed.**==

## User flow

1. F1 An approver approves by delegation while a blocker of an earlier review is open → ==**canon refuses with `OPEN_BLOCKER` and names it.**==
2. F2 The author fixes what the blocker says and closes it, or a reviewer rejects it → the approval goes through.

## Step detail

### F1 What holds an approval

- A blocker of any plan review of the change counts until it is closed as fixed or rejected. A deferred one still counts.
- The refusal names each one, also when its review read an older text. `briefs get` says the same before anyone approves.
- A finding about the scenarios or the code does not count, as today.
- ==**An approval already given stands, and one that holds through a later edit is not asked again.**== Only an approval that is asked for later meets an old blocker.
- Where the delegation asks for the approver's own reading, open blockers only warn, as today, older ones too.

### F2 What the author does

- For each named finding: fix what it says and run `findings close <id> --disposition fixed`, or a reviewer closes it as rejected with a reason.
- Closing changes no text of the brief, so a standing approving review still counts. An edit of the contract needs a new review, as today.

## Acceptance

- F1: an earlier review left a blocker open, the contract was edited and another reviewer approved the new text. The approval is refused and names the finding, and `briefs get` says not ready. ==**Today it is approved.**==
- F1: the same with the blocker deferred is refused.
- F1 failure path: a blocker of a code review of the change does not hold the approval.
- F1 failure path: under the approver's own reading it approves and warns.
- F2: after the blocker is closed as fixed, the same call approves with no further review.
- F2 failure path: closing only one of two open blockers leaves the approval refused.

## Questions and assumptions

- Decision: no new way to lower a blocker. A reviewer rejects it with a reason and records a finding of a lower severity. Rejected: a command that changes a severity, since a recorded finding is never edited.
- Assumption: a blocker that a person once approved over also counts at a later delegated approval of the same change.

## Out of scope

- Whether a blocker closed as fixed was really fixed.
- Approvals by a person.

Approved: journey 2026-12-23T17:37:16Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHZA119CS06Z046GCSKQ8GT)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHZA119CS06Z046GCSKQ8GT) (code tree 97b39810d0add8e838f60233f291a59dba3f76bc) (brief sha256:4ad88900d196e149f33bfc276a29d258e45e81057d97f736d3d711a9bf33fbb7)
