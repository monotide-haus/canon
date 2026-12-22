---
kind: feature
touches: []
---

# A delegated approver approves a brief on their own reading

Source: the owner's instruction of 2026-12-22. A brief says what will be built. When its design and intent are right it is approved at once, and the independent review belongs to the finished pull request.

## Intent

A delegated approval needs a separate plan review first. A team that wants one reader for a brief must therefore run two sessions, and briefs go through review rounds before any code exists. Removing the condition from the policy does not help, because canon then treats the whole delegation as invalid.

## Desired outcome

==**A policy can say that the delegated approver's own reading is enough, and one call then approves the brief.**==

The delegation's `requires` accepts a second value, `approver-reading`. The value of today, `clean-plan-review`, keeps its meaning. A repository that changes nothing sees no difference.

## User flow

- F1: The owner puts the new value in the policy and approves the policy.
- F2: ==**The approver reads the brief and approves it in one call, with no plan review.**==
- F3: Someone looks at the approval later and sees who read it and in what words.

## Step detail

### F1 The policy

Step 1: The owner writes `requires: approver-reading` in the delegation and approves the policy, as for any policy edit.

Step 2 (failure): Any other value makes the entry invalid, as today. The message lists both values.

### F2 The approval

Step 1: The approver runs `canon briefs approve <change> --delegated --note "<their words>"`. The note is required here, because no review says what was read.

Step 2: ==**No plan review is needed, and none blocks the approval.**== When the change has one that says `revise`, or has an open blocker, the approval goes through and its answer names them as a warning.

Step 3: The scope of the delegation, the approved policy and the record of the brief's authors are judged as today.

Step 4 (failure): An actor or a session that wrote any version of the brief is refused. So is a call with no note.

Step 5: `canon status` and `canon briefs get` name the approval as the next step under this value, not a plan review.

### F3 The record

Step 1: The brief's `Approved:` line holds the approver's words, the role, the actor and the policy, and says that the approver read the brief.

Step 2: JSON answers about the approval say which of the two conditions it rests on. The review id is present only when it rests on a review.

Step 3: The guides, and the instructions canon writes for a repository's agents, describe both values.

## Acceptance

- F1: a policy with the new value is valid and stands once approved. Failure: an unknown value is invalid, and the message lists both values.
- F2: ==**a brief with no plan review is approved in one call, and evidence can then be recorded.**==
- F2: a brief whose latest plan review says `revise`, or has an open blocker, is approved with a warning that names it.
- F2: before the approval, the status names the delegated approval and no plan review.
- Failure for F2: the brief's author, by actor or by session, is refused. A call with no note is refused. A brief outside the delegation's scope is refused.
- F3: reading the brief shows the approver's words and that they read it. An approval that rests on a review reads as today.
- Failure for F3: editing the brief after the approval asks for a new approval, as today.

## Questions and assumptions

Assumed:

- open blockers stay visible in `canon gate check`, so the approval only warns about them;
- canon before this release treats the new value as invalid, so a repository upgrades first and changes its policy after;
- the owner decides which repositories change their policy.

## Out of scope

- Approving a policy, which stays with a human.
- The independent review of the finished work.
- Changing the policy of any repository.

Approved: journey 2026-12-22T16:19:04Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAF8DEB4ZNSYHE50V9ZP2NX8)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF8DEB4ZNSYHE50V9ZP2NX8) (code tree eed3cde5d40a34d3e90536e7f1325a5b6f4c0e6e) (brief sha256:4065a6fa31c3041b414f8b82c121fee1e5928d8cdeb3589ddf54f7b6c323fa7f)
