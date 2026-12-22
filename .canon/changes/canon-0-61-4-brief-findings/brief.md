---
kind: feature
touches: []
---
# A brief-review blocker closed fixed is re-verified by a later brief review, not by new evidence

Source: `monotide-haus/canon#369` (canon 0.60.1).

## Intent

A blocker closed `fixed` stays reported until evidence recorded after the close shows the fix: for the scenarios the finding names, or, when it names none, for every evidenced scenario of each subject that holds the change. Blockers from a brief review follow the same rule, although they are about the text of the brief, which no test run verifies. On a shipped subject, fixing a draft brief turns `canon gate check` red and asks for the whole suite again with no code changed. Reviewers are pushed to record brief defects below blocker.

## Desired outcome

==**A blocker from a brief review, naming no scenario and closed `fixed`, is settled by a later approving review of the brief as it stands, and never asks for evidence. A blocker about code keeps today's rule.**==

A blocker is from a brief review when it was recorded against a plan review of the same change (`--review` names it), even one the reviewer's next review has since replaced.

## User flow

- F1: A planner closes a brief-review blocker as `fixed` and is told that a brief review is the next step.
- F2: An independent reviewer approves the brief as it stands, and the blocker is settled.
- F3: A blocker about code, or one naming scenarios, still asks for new evidence.

## Step detail

### F1 The wait names the brief review

Step 1: The planner fixes the brief and runs `canon findings close <change>_<round>_<n> --disposition fixed`, as today.

Step 2: Until a review settles it, `canon gate check` reports the finding as `open-blocker`, waiting for a brief review. The message names `canon reviews brief` for that change, by an independent reviewer, with the next round. `canon status` names the same step, and `canon subjects move` refuses a move it refuses today with the same message. None of them names a scenario or an evidence command for this finding.

Step 3 (failure): When the next round is past the policy's review round cap, the message also says the round needs `--escalation`. When a review of the brief as it stands exists but does not settle the finding, the message says why.

### F2 An approving review settles the blocker

Step 1: An independent reviewer records `canon reviews brief` with `--verdict approve` on the brief as it stands.

Step 2: The finding is settled when the latest review of that text:

- says `approve`;
- is of a later round than both the finding and the review that raised it;
- is by a reviewer and session that wrote no version of the brief, as a delegated approval requires.

It may be recorded before or after the close, because it is bound to the text it read. One such review settles every brief-review blocker of the change that this rule covers.

Step 3 (failure): When the brief changes again, the review no longer counts: the blockers are reported again and the next round is named, also after the owner approved the brief and on a shipped subject. One approving review of the new text settles them again.

Step 4 (failure): When the brief or its author records cannot be read, or the approving review cannot be read, the finding stays reported.

### F3 Code defects keep the evidence rule

Step 1: A closed blocker keeps today's rule, and no brief review settles it, when any of these holds:

- it names no plan review of the same change (it came from a scenario or change review, or names no review);
- it names scenarios, which then need new evidence, those alone, as today;
- the review it names cannot be read.

Step 2: Settling a brief-review blocker clears that finding only. Other blockers, each scenario's evidence and review, and the ship guard are judged as today.

Step 3 (failure): A reviewer who finds a code defect while reviewing a brief records it without naming the brief review, or names the affected scenarios. The reviewer guide says so.

## Acceptance

F1:

- A shipped subject has evidenced scenarios. A new change on it gets a blocker in a round 1 `revise` review; the brief is fixed and the finding closed `fixed`. `canon gate check` reports one `open-blocker` that names `canon reviews brief` and round 2, and no scenario or evidence command. `canon status` and `canon subjects move` name the same step.
- Failure: with a cap of one round, the message names `--escalation`.

F2:

- After an independent round 2 approve of the brief as it stands, `canon gate check` reports nothing for the finding, with no new evidence. The same holds when the approve was recorded before the close.
- Failure: it stays reported after an approve by an author of the brief, an approve of the finding's own round, a later `revise`, or the owner's approval alone.
- Failure: editing the brief after the approve brings the report back, naming round 3; a round 3 approve of the new text clears it.

F3:

- A blocker with no review named, and one from a scenario review, stay reported after an approving brief review until new evidence is recorded.
- A brief-review blocker naming scenario A asks evidence for A alone; an approving brief review does not clear it.

Release:

- On this repository's records, no blocker that was settled before this change is reported again.
- The changelog says that a brief-review blocker settled by evidence alone, with no approving review of the current brief, is reported again after upgrade.

## Questions and assumptions

- Assumption: a reviewer who names scenarios is asking for proof of behavior, so such a blocker keeps the evidence rule even when it came from a brief review.
- Assumption: only a brief review settles these blockers, not the owner's approval, so one rule decides them. A blocker raised in the last round the cap allows is settled by the further round the owner's escalation allows.
- Assumption: evidence already recorded no longer settles these blockers, because it says nothing about the brief. Such a repository needs one brief review.

## Out of scope

- Blockers still `open`, deferred or rejected, and findings below blocker.
- What a delegated approval requires.
- Evidence freshness and the re-verification of chores.
- Rewriting findings already recorded.
