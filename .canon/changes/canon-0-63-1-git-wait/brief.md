---
kind: chore
---

# canon sleeps while a git process ends

Source: a profile of 0.63.0-rc.1 with 26,000 generated record files on one CPU. Design: [One way to run git](ARCHITECTURE.md).

## Intent

canon runs git as a child process and reads its output on two threads. When git has closed its output but has not ended yet, canon asks again and again whether it ended, without a pause. On one CPU this holds the CPU that git needs to end, about 2 ms for each call. `canon status` made 1,090 git calls in the measured repository and lost 2.2 of its 6.3 seconds this way. On more CPUs it burns one of them.

## Category

refactor

## Invariants

- ==**Every command prints and records what it did before.**==
- A git call past its deadline is stopped, also when git closed its output and hangs.
- A git call past its output limit is stopped.
- A process that git started and that keeps the output open is not waited for.

What changes: after the output is closed canon sleeps before it asks again, 50 microseconds the first time and twice as long each time, up to 2 ms.

## Checks

- ==**A child that closes its output and ends half a second later is asked fewer than 1,000 times.**== Without the pause it is many thousand times.
- A child that closes its output and hangs is stopped at the deadline.
- The scenarios of the git boundary stay green.
- `canon status` with 26,000 record files on one CPU is measured before and after, and the answers are compared byte for byte.

## Out of scope

- Fewer git calls.

Approved: journey 2026-12-24T02:36:02Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJYAR7Z0VZWEJRV1D71F9ZM)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJYAR7Z0VZWEJRV1D71F9ZM) (code tree 211bbfbcd1f10859a3e486b87f13969ea51967c8) (brief sha256:b0ae58f64ed3a3650e0fe07b1d0528df1eca95de6fc5d021cd723397e91b7a60)
