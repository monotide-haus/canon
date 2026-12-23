---
kind: chore
touches: []
---

# Promote a record by reading its own versions alone

Source: monotide-haus/canon#374, the second of its two changes.

## Intent

Writing one record into the ledger reads every record of its kind, the archived ones too. canon does this to give the record its number and to notice that an earlier, interrupted call already wrote it. In canon's own repository one test result opens 66,592 archived files to find the few that belong to its scenario, and takes 15 to 50 seconds. A batch of 39 pays that 39 times. Everybody who works in that repository waits, and the cost grows with every release.

## Category

infra

## Invariants

- ==**Every command gives the same answer as before: the same text, the same JSON, the same exit codes, the same records with the same numbers.**==
- A call repeated after an interruption still finds what the first one wrote, also when a newer version archived it since.
- Numbers go on from the highest one ever used for the scenario and role, archived records included.
- A second record under a key that allows only one is refused as before.
- A damaged record of the same scenario, task or finding is reported as before. A damaged record of another one no longer stops the write; `canon gate check` still reports it.

## Checks

- ==**A count shows that recording one test result, one review and one finding opens the archived versions of that scenario or finding and of no other. The count fails on the code of today.**==
- The same holds for an item of a batch and for a batch that writes everything at once.
- An interrupted write is repeated after its record was archived: nothing is written twice, for each kind that is archived.
- The next number is right when the highest one is held by an archived record alone.
- Two scenarios of which one name begins with the other are never mixed up.
- Time, processor time and files opened of one test result, one review and one finding, before and after, in canon's repository and in one other large repository, are written to #374.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- What the gate check reads: it judges every archived record and goes on doing so.
- The steps a command names after a write.
- Running a batch in one process.
- Where the records are stored.

Approved: journey 2026-12-23T00:52:12Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAG5BT8YCW4S5XDQRAD4J9D2)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAG5BT8YCW4S5XDQRAD4J9D2) (code tree 350e5f83154b47c5f47219d3077e1247a00e8520) (brief sha256:72263815542cc463bf10ec204a5215201795b62b3d900243ec5ddf419740f338)
