---
kind: feature
touches: []
---
# Read and keep only the records a command uses

Source: `monotide-haus/canon#374`.

## Materials

- The design this builds on, the ledger and what judges it: ARCHITECTURE.md#storage-and-lifecycle

## Intent

User names: `LEDGER_RECORDS_UNREADABLE`, `OLD_LAYOUT_FOUND`, `LEDGER_UNREADABLE`.

Commands take hundreds of megabytes and read much that they never use. With 0.62.0 in canon's own repository:

| Read | Cost | Needed |
|---|---|---|
| two migration records, 39 of 50 MB of current records | a command goes from 40 to 281 MB of memory | only to report damage and, in the gate check, to match approvals |
| 68,826 archived of about 78,000 record files | `canon status` opens and lists all | status only counts damaged ones |
| the archive in the gate check | two copies of a test result, each review opened twice | one of each |

A migration record lists what a past migration or approval touched.

## Desired outcome

==**A command opens a record only when its answer depends on it, and holds it no longer than it needs it.**== Status reads what its answers are about; damage in what it does not read is the gate check's to report.

## User flow

1. F1 A person or agent reads or checks a brief, approves it, records a test result, finding or review, or runs `canon status` → canon answers → ==**no migration record is opened.**==
2. F2 They run `canon status` → canon reads the current records → the archive stays closed unless a rule has to judge history.
3. F3 They or the CI run `canon gate check` → every record is judged as today → each archived record is opened once and no record is held twice.

## Step detail

### F1 Migration records stay closed

- Apart from what F2 names, the answer, the records written, the exit code and the next steps are unchanged.
- To finish an interrupted approval, canon opens the record of that one operation.
- A call that names a repeat-protection key still searches the migration records for it.
- A repository that has not finished the 0.58 upgrade has its records read by the upgrade check, as today.

### F2 Status reports what it reads

==**Status answers change only where they report on files it no longer opens:**==

- `LEDGER_RECORDS_UNREADABLE` and `OLD_LAYOUT_FOUND` no longer count migration records or archived records. With no other damage, the warning is gone.
- A migration record or an archive that cannot be opened at all no longer makes status answer `LEDGER_UNREADABLE`, or stops the commands of F1.
- The list of files the JSON answer says it read no longer names them, so the list and its digest differ from 0.62.0. In canon's repository the list loses about 67,000 entries.
- A rule that judges history, such as one about a replaced review, still opens and lists the archived records it judges.

The gate check and artifact pruning still check every record. This reverses one decision of 0.61.3, which kept the whole archive check in status. The guide already says that status reads the current records only.

### F3 One copy in the gate check

- Verdict, messages, order and exit code are unchanged, also for a release check.
- Of a migration record the gate check keeps only what it compares approvals with.
- Of an archived test result it keeps one form. A release check may still keep the original text it judges.

## Acceptance

Each step has a count that a test holds and that fails today.

- F1:
  - In a repository that has migration records, each command of the step opens ==**none of the ones that were there before it ran.**== Today it opens all of them.
  - Failure path: with a damaged migration record these commands answer as with a sound one, and the gate check reports it with today's message. A repeated call with the same key is still recognised, and an interrupted approval is still finished.
- F2:
  - In a repository with archived records and no rule about history, status opens and lists no archived record. Today it opens and lists every one.
  - Failure path: with a damaged archived or migration record status prints no warning about it, the gate check fails with today's message and artifact pruning deletes nothing. With any other damaged current record status warns as today.
- F3:
  - In a repository where a rule asks for archived reviews, the gate check opens each archived record exactly once. Today it opens the reviews twice.
  - Once the rules have run, canon holds no second copy of an archived test result and no whole migration record. Today it holds one of each.
  - Failure path: a damaged archived record or migration record fails the check with the same message.
- Answers: in canon's repository and in one other large repository, the gate check and the reading of a brief print the same bytes before and after. Status differs only in its list of read files and that list's digest.
- Peak memory in canon's own repository as of 0.62.0, one run each on Linux:

| Command | Today | After, at most |
|---|---|---|
| reading a brief | 323 MB | 170 MB |
| `canon status` | 328 MB | 220 MB |
| `canon gate check` | 888 MB | 600 MB |

- Time, peak memory and files opened, before and after, are written to #374.

## Questions and assumptions

- Assumption: nobody acts on damaged archived or migration records from status. The gate check names them and runs in CI; neither measured repository has one today.

## Out of scope

- Running a batch of many items as one process: a change of its own.
- Reading only the named change's records among the current ones. #374 stays open for it.
- Storing the archive in fewer files (#388), a cache file or a new record format.
- What the gate check judges and which rules there are.

Approved: journey 2026-12-23T13:47:29Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHJ42W3ENSF1JXQ2AJZ0VKT)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHJ42W3ENSF1JXQ2AJZ0VKT) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:93edc347cf96f051f7c4325d96b38b537ff5832e19fcd3ab9612696d82108e9b)
