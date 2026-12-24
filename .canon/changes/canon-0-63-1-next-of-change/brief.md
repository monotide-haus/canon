---
kind: chore
touches: []
---

# A write works out its next steps from what it touched

Source: monotide-haus/canon#374.

## Intent

After a write, canon prints the next steps of the subjects the write touched. To get them it works out the whole of `canon status` and then drops the steps of every other subject: each subject is summarised, and each warning is worked out and thrown away. In a repository with 26,000 record files a whole status takes about 5.8 s on one processor, while `evidence add` without that part takes 1.6 s. The cost falls on every write, on a laptop and on a server.

A write is to work out only what its answer shows.

## Category

infra

## Invariants

- ==**Every answer of a write stays the same.**== That covers its next steps and their order, verdicts, refusals and exit codes. It also covers the count of steps left out and the counts waiting on each role. Both counts are already taken after the steps are narrowed, so they keep their meaning.
- A step that blocks every subject is still listed: setting canon up, a repository that must be migrated, a stale or unreadable scenario index, a policy that cannot be used.
- A write that narrows to no subject, such as promoting staged records, setting canon up, an approval of several changes, works out every subject, as before. So does a write about a scenario no subject owns.
- `canon status` and its answer do not change.
- Nothing is kept from one command to the next.

## Checks

- A test in a repository with two subjects writes about a subject, a change and a scenario. ==**Only the joined subject is summarised.**== Its steps are those that a status of every subject keeps for it.
- The same test for a scenario that no subject owns: every subject is summarised.
- Time of `evidence add`, `reviews brief`, `briefs approve` and `findings create`, before and after, at 26,000 generated record files on one processor. The aim is a write under 2 s; the measured numbers are reported whether or not it is met.
- Time and peak memory of `evidence add` and `briefs approve`, before and after, in one other large repository.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Out of scope

- Loading fewer records. The steps still stand on every record of the ledger, so a write still opens records of other changes.
- Writes that narrow to no subject.
- Any cache.

Approved: journey 2026-12-24T02:28:05Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAJXXJSG1SF8NRXP53XNT51Q)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAJXXJSG1SF8NRXP53XNT51Q) (code tree e43fa62374f3080c70a20321e4c677593edb7226) (brief sha256:acd36628a698694fed4d7cd6cc3c3b1c1240d67ab394f6ea7c4938e1482c1220)
