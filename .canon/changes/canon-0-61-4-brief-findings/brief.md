---
kind: feature
touches: []
---
# A brief review also settles a brief-review blocker closed fixed

Source: `monotide-haus/canon#369` (canon 0.60.1).

## Intent

A blocker closed `fixed` stays reported until newer evidence covers the scenarios it names or, naming none, every evidenced one of each subject holding the change. That includes brief-review blockers, though no test verifies text. On a shipped subject, fixing a draft brief turns `canon gate check` red and demands the whole suite, no code changed.

## Desired outcome

==**A blocker from a brief review, naming no scenario and closed `fixed`, is settled by new evidence, as today, or by a later approving brief review. Every other blocker keeps today's rule.**==

A blocker is from a brief review when its `--review` names a `canon reviews brief` record of the same change, even one its reviewer's next review replaced. Canon judges by where it was recorded, not by what it says.

## User flow

- F1: A planner closes a brief-review blocker as `fixed` and is told that a brief review is next.
- F2: ==**An independent reviewer approves the brief, and the blocker is settled.**==
- F3: Any other blocker still asks for new evidence.

## Step detail

### F1 The wait names the brief review

Step 1: The planner fixes the brief and runs `canon findings close <change>_<round>_<n> --disposition fixed`.

Step 2: Until settled, `canon gate check` reports the finding as `open-blocker`, waiting for a brief review. The message names `canon reviews brief`, the next round and an independent reviewer. If no author record carries the current brief, it first names the planner's `canon briefs attribute`, without which the review is refused. `canon status` names the same steps; a refused `canon subjects move` gives the gate's message. No message names a scenario or evidence command.

Step 3 (failure): Past the review round cap, the message says the next round needs `--escalation`. If a review of the current brief does not settle the finding, it says why.

### F2 An approving review settles the blocker

Step 1: The reviewer records `canon reviews brief --verdict approve` on the current brief.

Step 2: ==**The latest brief review of that text settles the finding when it:**==

- says `approve`;
- is of a later round than both the finding and the review that raised it;
- is by a reviewer and session that had written no version of the brief.

The review may be recorded before or after the close. One review settles all such blockers of the change. A brief with no author record excludes no reviewer.

Step 3: Before the change ships, a brief edit or a later `revise` reopens a finding only a review settled, even after owner approval. One approving review of the current text settles it again.

Step 4: A change has shipped when `canon changes drop` refuses it as shipped. Then any approve meeting Step 2's conditions, even of an older text, settles the finding; later edits and reviews change nothing.

Step 5 (failure): An unreadable or corrupt author record or approving review, or before shipping an unreadable brief, stops a review from settling; new evidence still does.

### F3 Other blockers keep the evidence rule

Step 1: No brief review settles a closed blocker if any of these holds:

- it names no brief review of the same change;
- it names scenarios: only those already evidenced need new evidence, as today;
- the review it names cannot be read.

Step 2: Settling brief-review blockers clears nothing else: other blockers, scenario evidence and reviews, and the ship guard are judged as today.

Step 3 (failure): A reviewer finding a code defect in a brief review records it without naming that review, or names the affected scenarios. The reviewer guide says so, and that a brief-text defect names no scenario.

## Acceptance

F1:

- A new change on a shipped subject with evidenced scenarios gets a blocker in a round 1 `revise` brief review; the brief is fixed and attributed, the finding closed `fixed`. `canon gate check` reports one `open-blocker` naming `canon reviews brief` and round 2, and no scenario or evidence command. `canon status` and a refused `canon subjects move` name the same step.
- Failure: with the fixed brief unattributed, both name `canon briefs attribute` first.
- Failure: with a cap of one round, the message names `--escalation`.

F2:

- ==**After an independent round 2 approve of the brief as it stands, `canon gate check` reports nothing for the finding, with no new evidence.**== The same holds for an approve recorded before the close, or on a brief with no author record.
- New evidence clears it with no approve.
- After the change ships, a brief edit or a `revise` brings no report back.
- Failure: without new evidence it stays reported after an author's approve, an approve of the finding's own round, a later `revise`, or the owner's approval alone.
- Failure: before shipping, a brief edit after the approve brings the report back, naming round 3; a round 3 approve of the new text clears it.

F3:

- A blocker naming no review, or a scenario review, stays reported after an approving brief review until new evidence.
- A brief-review blocker naming evidenced scenario A asks evidence for A alone, approve or not.

Release: upgrading adds no `open-blocker` report to any repository.

## Questions and assumptions

- Naming scenarios asks for proof of behavior, so such a blocker keeps the evidence rule.
- The owner's approval settles nothing. Past the round cap, the owner's escalation allows a further round.
- Edits reopen before shipping: `canon gate check` asks for no brief approval, so nothing else catches a returning defect.
- A change adopted into an already shipped subject ships only when that subject ships again.

## Out of scope

- Blockers still `open`, deferred or rejected, and findings below blocker.
- What a delegated approval requires.
- Evidence freshness and the re-verification of chores.
- Rewriting findings already recorded.

Approved: journey 2026-12-22T16:20:23Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAF8B0P24ZPQVEGMMV32ZET4)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF8B0P24ZPQVEGMMV32ZET4) (code tree 2edcd2fb0ebceea09a7369f68bd5760effe2b8ad) (brief sha256:fa4198f442e64d33950b87a0739da815ec8dde671e39a749e98a0a8920adbbe5)
