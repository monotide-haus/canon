---
kind: feature
touches: []
---
# Review round cap start time: `reviews.since`

Source: `monotide-haus/canon#360`.

## Intent

A repository that sets a review round cap is judged on every round of every open change, however old. In the canon repository, a cap of 3 makes `canon gate check` report 28 violations, all on rounds recorded before it had a cap. Shipping finished work clears one: 16 have no subject to ship and 11 are held back by older briefs. Otherwise old records need escalations for decisions nobody made.

## Desired outcome

==**A repository can give its cap an optional start time, and only rounds recorded at or after it can break the cap.**==

- Without a start time, everything behaves as today.
- Earlier rounds are never violations, but they still set where a stage ends.
- The write commands and `canon gate check` apply the same limit.
- No earlier record changes.

## User flow

1. F1 The owner sees old rounds fail → adds a start time and approves the policy → the old violations are gone.
2. F2 A reviewer records a round → canon compares it with the limit → it is ==**written, or refused with the limit named**==.
3. F3 Anyone runs `canon gate check` → canon applies the same limit → only rounds from the start time on are reported.

## Step detail

### F1 The start time

```yaml
reviews:
  max_rounds: 3
  since: 2026-12-22
```

- The start time is optional. The cap stays required.
- It takes what canon's time options take: a date, meaning 00:00 UTC of that day, or a date and time with `Z` or an offset.
- Other text, a day or time that does not exist, or a time later than now makes the whole `reviews` section unusable, as a bad cap does today. `canon gate check` reports one `review-round-cap` violation naming the start time. `canon reviews brief` and `canon findings create` refuse and write nothing.
- `canon init` does not write it.
- Moving it later gives every stage a new last round, from all rounds before the new time. That clears standing violations, and the write commands use it at once.
- So it is a policy edit like any other. An approved policy loses its approval until a human approves it again, directly or with their own brief approval. A delegated brief approval is refused meanwhile. If the edit is undone, rounds past the restored limit are reported.

### F2 The limit

==**In each change and stage, the limit is the larger of the cap and one past the highest round recorded before the start time.**==

- With a cap of 3, a stage with 0, 1 or 2 earlier rounds ends at round 3. One at round 3 ends at 4, and one at round 5 ends at 6. Past the limit needs `--escalation`.
- A round's time is when its record was first written. It is the writer's claim, which canon does not verify. Closing a finding does not move it. A record written at the start time itself counts.
- Round numbers never restart, and the rule against going back still sees every round.
- The limit replaces the cap in the over-cap and unneeded-escalation refusals, which say how it was reached. The delegation hint follows it, both for when to escalate and for when to stop.
- `canon context` shows the start time beside the cap. The policy schema and the policy page describe the start time and the limit.

### F3 Gate check

- A violation is a round past the limit, on an open change, that no escalation covers. Its message names the limit and the start time. Shipping is refused on it as today.
- Earlier records, old versions of findings included, are read to find the limit. One that cannot be read is reported, and the write commands refuse.

## Acceptance

==**With a cap of 3 starting `2026-12-22`, the canon repository's 28 violations are gone and rounds written since are still limited.**==

The 28 were recorded from `2026-08-01` to `2026-12-21T18:58Z`, before that start, so each is within its stage's limit.

- F1: plan rounds 4 to 7 recorded before the start time fail without it and pass with it. Moving it past a reported round clears the violation. `canon init` writes none.
- F1 failure: `soon`, `2026-02-30`, a time without an offset and tomorrow's date each give one violation and two refused writes. Editing it on an approved policy fails the gate until approval.
- F2: stages at round 2, 3 and 5 before the start time end at 3, 4 and 6. In the last, round 6 is written, then 7 with an escalation.
- F2 failure: there, round 7 without escalation is refused naming limit 6, round 4 is refused as backward, and an escalation on 6 is refused. A new change is refused at round 4. Closing an old finding changes no limit.
- F2 surfaces: for that stage, the delegation hint asks for escalation from round 7 and says to stop after 6. `canon context`, the policy schema and the policy page show the start time.
- F3: a new change's round 4, written after the start time while the policy had no cap, is reported and blocks shipping.
- F3 failure: an unreadable old version of a finding is reported, never skipped.

## Questions and assumptions

1. Assumption: a stage at the cap or past it before the start time gets one more round, then the human. A full new allowance would take a stage at 2 to 5, against the rule of three. Comparing numbers with the cap alone would stop a stage already past 3 at once.
2. Assumption: the start time needs no separate approval of its own, like the cap.
3. Assumption: a future start time is refused, because nothing would be capped while the policy looks capped.
4. Assumption: where a finding's first version is gone, the oldest one held gives its time. If that is after the start time, the old round may be reported, and an escalation is the way through.
5. Assumption: the canon repository adds the start time in a follow-up chore, on a release that has this. An older canon treats the key as unusable.

## Out of scope

- Turning the cap on in any repository.
- Reminding owners to ship finished subjects.
- Rewriting old records, and start times per change.

Approved: journey 2026-12-22T14:17:26Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAF1M70FZNWGZN9VQKBRPV9Q)" (delegated to orchestrator abyss under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF1M70FZNWGZN9VQKBRPV9Q) (code tree 2edcd2fb0ebceea09a7369f68bd5760effe2b8ad) (brief sha256:44e9217408752592e81aa0bef108723dcbec43f8382294c0d9e279e4e0896f84)
