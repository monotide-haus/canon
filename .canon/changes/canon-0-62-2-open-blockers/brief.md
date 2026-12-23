---
kind: feature
touches: []
---
# An open brief blocker holds a delegated approval until it is closed

Source: `monotide-haus/canon#370`.

## Materials

- The design this builds on, accountable approval: ARCHITECTURE.md#4-every-risky-action-has-accountable-approval

## Intent

User names: `OPEN_BLOCKER`, `BRIEF_APPROVED_OVER_REVIEW`.

An owner may let an agent approve briefs after an independent review of the current text, with no blocker open. canon looks for blockers only in the reviews of that text, so one drops out of sight:

- the brief is edited and a review approves the new text;
- the reviewer who raised it records a later review, which replaces the earlier one.

The findings list still shows it as open. Yet canon reports the brief as ready and records "no open blocker".

## Desired outcome

==**An open or deferred blocker of any brief review holds a delegated approval until it is closed as fixed or rejected.**== The refusal says how.

## User flow

1. F1 An agent asks for a delegated approval → canon finds an open blocker of an earlier review → ==**it refuses, names each such finding and writes nothing.**==
2. F2 The planner closes the finding as fixed, or a reviewer rejects it → it no longer holds → the approval goes through.
3. F3 The owner lets the agent approve on its own reading → the approval is made → canon warns about each such blocker.
4. F4 A person reads the guides and the changelog → they say which blockers hold and how one is released.

## Step detail

### F1 Which blockers hold

A blocker raised by a brief review of this change holds while it is open or deferred:

- ==**whatever its round, text or reviewer, also after a later review replaced the one that raised it;**==
- also when it is stored as from a brief review and that review can no longer be found;
- also when a damaged review record leaves its origin unknown; the refusal names the record.

Findings of scenario and code reviews, findings that name no review and findings of other changes do not count, as today. Nor does one that names a review no record holds, unless it is stored as from a brief review.

- The other conditions keep their order: canon still asks first for an approving review of the current text.
- The refusal is `OPEN_BLOCKER`. It lists every holding finding with its round and reviewer, and says whether that review read the current text.
- Status and the view of the brief report it as not ready for the same reason.
- A change with no open blocker is answered without reading replaced reviews.

### F2 The way out

The refusal and the next step canon names give both calls with the finding's id:

| Who | When | Call |
|---|---|---|
| planner | the brief now answers it | `canon findings close <id> --disposition fixed` |
| reviewer | it is wrong, or weighs less than a blocker | `canon findings close <id> --disposition rejected --reason "<why>"` |

- When the brief needs no further edit, closing is enough. The approval of the current text stands, and no new round is recorded.
- An edit of the brief needs a new review, as today.
- Deferring releases nothing.
- To lower a severity, the reviewer rejects the finding and records a new one.

### F3 Approval on the agent's own reading

This entry refuses nothing for a blocker, as today. Its warning `BRIEF_APPROVED_OVER_REVIEW` now also covers earlier texts and replaced reviews.

### F4 Guides

The review guide no longer says that findings of earlier rounds are not read. The changelog says that a brief approved before stays approved.

## Acceptance

- F1:
  - A review asks for revision with a blocker, the brief is edited, another reviewer approves. The delegated approval is refused and the brief shown as not ready. ==**Today it is approved.**==
  - The same reviewer approves the unchanged text in round two: refused. Today it is approved.
  - A deferred blocker refuses too.
  - Failure path: open blockers of a scenario review, a code review and another change do not stop the approval.
- F2:
  - The refusal holds both calls with the finding's id. Today there is no refusal.
  - Closed as fixed by the planner, or rejected by a reviewer: the same approval call succeeds with no new round.
  - Failure path: a planner's rejection is refused and the approval is still refused.
- F3:
  - The approval succeeds and warns with the finding's id. Today it warns of nothing.
  - Failure path: with the finding closed there is no warning.
- F4:
  - The guides and the changelog carry the rule.
  - Failure path: a brief approved before, with such a blocker open, passes the gate check as before.

## Questions and assumptions

- Decision: only closing releases a blocker. Rejected: a later approval closing it, since nobody answered it; a human approval releasing older ones. A human may still approve over an open blocker.
- Decision: replaced reviews count. Rejected: only current review records, which misses most blockers counted below.
- Decision: no command edits a severity.
- Assumption: a blocker closed as fixed is taken at its word, as today.
- Count from the records of two repositories on 2026-12-23. None turns red, since recorded approvals stand. "Refused" counts changes whose delegated approval the new rule would have stopped:

| Repository | Approved by delegation after a review | Refused | Refused if approved again now |
|---|---|---|---|
| canon | 46 | 1 | 1, with 7 blockers |
| pelago | 175 | 10 | 8, with 43 blockers |

## Out of scope

- Which blockers stop a subject from moving or fail the gate check.
- Proving that a blocker closed as fixed was fixed.
- Who may approve, and how many review rounds are allowed.
