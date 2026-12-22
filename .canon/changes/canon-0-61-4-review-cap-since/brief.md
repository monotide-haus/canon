---
kind: feature
touches: []
---
# Review round cap start time: `reviews.since`

Source: `monotide-haus/canon#360`.

## Intent

A repository that sets a review round cap is judged on every round of every open change, however old. In the canon repository, a cap of 3 makes `canon gate check` report 28 violations, all on rounds recorded before the repository had a cap. Shipping finished work clears one: 16 have no subject to ship and 11 are held back by older briefs. The other way out is to write escalations into old records for decisions nobody made.

## Desired outcome

==**A repository can give its cap an optional start time, and the cap then uses only rounds recorded at or after it.**==

- Without a start time, everything behaves as today.
- Rounds recorded earlier are never violations and use up none of the allowance.
- The write commands and `canon gate check` apply the same limit.
- No earlier record changes.

## User flow

1. F1 The owner sees the cap fail on old rounds → adds a start time to the policy and approves it → the old violations are gone.
2. F2 A reviewer records a plan review or finding → canon compares its round with the limit → it is ==**written, or refused with the limit named**==.
3. F3 Anyone runs `canon gate check` → canon applies the same limit → only rounds recorded from the start time on can be reported.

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
- Moving it later hides rounds, so it is a policy edit like any other. It voids the policy approval until a human approves again, through policy approval or their own brief approval. A delegated brief approval is refused meanwhile.
- The write commands read the edited value at once, as today. If the edit is undone, rounds past the restored limit are reported.

### F2 The limit

==**In each change and stage, the limit is the cap plus the highest round recorded before the start time, or plus 0.**==

- A round's time is when its record was first written. Closing a finding or updating its closure never moves it. A record written exactly at the start time counts.
- Round numbers continue and never restart. The rule against going back still sees every round.
- With a cap of 3, a change with no earlier rounds writes rounds 1 to 3. A stage at round 5 before the start time writes 6, 7 and 8, and round 9 needs `--escalation`.
- The limit replaces the cap everywhere: the over-cap refusal, the refusal of an unneeded escalation, and the next-round hint. Refusals name the limit and how it was reached.

### F3 Gate check

- A violation is a round past the limit, on an open change, that no escalation covers. Its message names the limit and the start time. Shipping is refused on it as today.
- Earlier records, and earlier versions of closed findings, are still read to find the limit. One that cannot be read is reported, and the write commands refuse.

## Acceptance

==**With a cap of 3 starting `2026-12-22`, the canon repository's 28 violations are gone and new rounds are still limited.**==

The 28 were recorded from `2026-08-01` to `2026-12-21T18:58Z`, all before that start.

- F1: a change with plan rounds 4 to 7 recorded before the start time fails without it and passes with it. A new policy from `canon init` has none.
- F1 failure: `soon`, `2026-02-30`, a time without an offset and tomorrow's date each give one violation and two refused writes. Editing the start time on an approved policy fails the gate until approval.
- F2: in a stage at round 5 before the start time, rounds 6 and 8 are written, then round 9 with an escalation. In a new change, rounds 1 to 3 are written.
- F2 failure: in that stage, round 9 without escalation is refused naming limit 8, round 4 is refused as backward, and an escalation on round 6 is refused. A new change is refused at round 4. Closing an old finding after the start time leaves the limit and the gate result unchanged.
- F3: in a new change, a round 4 written after the start time, while the policy had no cap, is reported and blocks shipping.
- F3 failure: an unreadable earlier version of a finding is reported, never skipped.

## Questions and assumptions

1. Assumption: an open change gets a full cap of new rounds above its old ones. Comparing raw numbers with the cap would stop it at once. Restarting at 1 would reuse numbers and break the never-back rule. So a change with rounds just before the start time can end above 3 in total.
2. Assumption: the start time needs no separate approval of its own, the same as the cap.
3. Assumption: a future start time is refused, because nothing would be capped while the policy looks capped.
4. Assumption: where a finding's first version no longer exists, the oldest version held gives its time.
5. Assumption: the canon repository adds the start time in a follow-up chore, once it runs the release that has this. An older canon treats the key as unusable.

## Out of scope

- Turning the cap on in any repository.
- Reminding owners to ship finished subjects.
- Rewriting old records, and start times per change.
