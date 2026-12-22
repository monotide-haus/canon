---
kind: chore
touches: []
---

# Read each record kind once per command

Source: monotide-haus/canon#364.

## Intent

In a repository with about 18,000 records, showing the status takes two minutes, nearly all of it canon's own computing. For each of the 118 subjects canon reads, copies and sorts the same records again. Every command that writes shows the next step, so it pays the same price. A batch pays it for every item and then throws the answer away. While a batch runs, everyone else who works in that repository waits.

## Category

infra

## Invariants

- ==**Every command gives the same answer as before: the same text, the same JSON, the same exit codes, the same records.**== One exception is named below.
- A command that writes and then shows the next step still sees its own write in that step.
- Records keep their order, also when two have the same time and the same name.
- An unreadable record is reported as before, by the same commands.
- The status still counts the damaged archived records, as 0.61.3 promises.
- The one exception: an item of a batch no longer carries the counts of further steps. The guide already says that an item holds its report alone.

## Checks

- ==**A count shows that showing the status, the gate check and attributing a brief each read every record kind once, however many changes and subjects there are. The count fails on the code of today.**==
- The status, the gate check, the context and the reading of briefs print the same bytes before and after, in canon's repository and in one other large repository. Only the version differs.
- The items of a batch carry no counts of further steps. The test fails on the code of today.
- Sorting gives the order of today for records that tie on the time, on the name, and on both.
- Time, processor time and memory of the status, of one write and of a batch of ten, before and after, are written to #364 with the load of the machine.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- Running a batch in one process instead of one process per item.
- Working out the next step of a write from its own subject alone.
- The compiler settings of the release.
- Where the records are stored.

Approved: journey 2026-12-22T19:31:36Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAFKP161JZ10T64W6P7GYBK6)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAFKP161JZ10T64W6P7GYBK6) (code tree 15fbe1e7ff535ebc8f70b3217dd0a35e81165c02) (brief sha256:df64927d4171d2b97ebfd60cb4f91b7bbc8773c99f43e6f023e195af976fa048)
