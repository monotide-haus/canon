---
kind: feature
touches: []
---
# A brief-review blocker closed fixed is re-verified by a later brief review, not by new evidence

Source: `monotide-haus/canon#369` (canon 0.60.1).

## Intent

A blocker closed `fixed` stays reported until evidence recorded after the close covers the scenarios it names or, if it names none, every evidenced scenario of each subject holding the change. Brief-review blockers follow the same rule, though no test run verifies the brief's text. On a shipped subject, fixing a draft brief turns `canon gate check` red and demands the whole suite again, no code changed. Reviewers are pushed to record brief defects below blocker.

## Desired outcome

==**A blocker from a brief review, naming no scenario and closed `fixed`, is settled by a later approving review of the brief as it stands, and never asks for evidence. A blocker about code keeps today's rule.**==

A blocker is from a brief review when its `--review` names a `canon reviews brief` record of the same change. A record replaced by that reviewer's next review still counts.

## User flow

- F1: A planner closes a brief-review blocker as `fixed` and is told that a brief review is the next step.
- F2: ==**An independent reviewer approves the brief as it stands, and the blocker is settled.**==
- F3: A blocker about code, or one naming scenarios, still asks for new evidence.

## Step detail

### F1 The wait names the brief review

Step 1: The planner fixes the brief and runs `canon findings close <change>_<round>_<n> --disposition fixed`, as today.

Step 2: Until settled, `canon gate check` reports the finding as `open-blocker`, waiting for a brief review. The message names `canon reviews brief` for that change, by an independent reviewer, with the next round. `canon status` names the same step. A move that `canon subjects move` refuses today stays refused, with the gate's message. None of these names a scenario or evidence command for it.

Step 3 (failure): If the next round is past the policy's review round cap, the message also says it needs `--escalation`. If a review of the current brief does not settle the finding, the message says why.

### F2 An approving review settles the blocker

Step 1: An independent reviewer records `canon reviews brief --verdict approve` on the current brief.

Step 2: ==**The latest brief review of that text settles the finding when it:**==

- says `approve`;
- is of a later round than both the finding and the review that raised it;
- is by a reviewer and session that wrote no version of the brief, as a delegated approval requires.

Bound to the text it read, that review may be recorded before or after the close. One such review settles all the change's brief-review blockers this rule covers.

Step 3 (failure): When the brief changes again, the review no longer counts. The blockers are reported again, naming the next round, even after owner approval and on shipped subjects. One approving review of the new text settles them again.

Step 4 (failure): An unreadable brief, author record or approving review leaves the finding reported.

### F3 Code defects keep the evidence rule

Step 1: A closed blocker keeps today's rule, and no brief review settles it, if any of these holds:

- it names no brief review of the same change (it came from a scenario or change review, or names none);
- it names scenarios: those alone need new evidence, as today;
- the review it names cannot be read.

Step 2: Settling brief-review blockers clears nothing else: other blockers, each scenario's evidence and review, and the ship guard are judged as today.

Step 3 (failure): A reviewer finding a code defect in a brief review records it without naming that review, or names the affected scenarios. The reviewer guide says so.

## Acceptance

F1:

- A new change on a shipped subject with evidenced scenarios gets a blocker in a round 1 `revise` brief review; the brief is fixed and the finding closed `fixed`. `canon gate check` reports one `open-blocker` that names `canon reviews brief` and round 2, and no scenario or evidence command. `canon status` and a refused `canon subjects move` name the same step.
- Failure: with a cap of one round, the message names `--escalation`.

F2:

- ==**After an independent round 2 approve of the brief as it stands, `canon gate check` reports nothing for the finding, with no new evidence.**== The same holds for an approve recorded before the close.
- Failure: it stays reported after an approve by an author of the brief, an approve of the finding's own round, a later `revise`, or the owner's approval alone.
- Failure: editing the brief after the approve brings the report back, naming round 3; a round 3 approve of the new text clears it.

F3:

- A blocker naming no review, and one from a scenario review, stay reported after an approving brief review until new evidence is recorded.
- A brief-review blocker naming scenario A asks evidence for A alone; an approving brief review does not clear it.

Release:

- No blocker already settled in this repository's records is reported again.
- The changelog says a brief-review blocker settled by evidence alone, with no approving review of the current brief, is reported again after upgrade.

## Questions and assumptions

- Assumption: a reviewer naming scenarios wants proof of behavior, so even a brief-review blocker naming them keeps the evidence rule.
- Assumption: only a brief review, not the owner's approval, settles these blockers, so one rule decides them. One raised in the cap's last round is settled by the further round the owner's escalation allows.
- Assumption: evidence already recorded no longer settles these blockers, as it says nothing about the brief. A repository relying on it needs one brief review.

## Out of scope

- Blockers still `open`, deferred or rejected, and findings below blocker.
- What a delegated approval requires.
- Evidence freshness and the re-verification of chores.
- Rewriting findings already recorded.
