---
kind: chore
touches: []
---

# Open the archive only for the commands that judge it

Source: monotide-haus/canon#374.

## Intent

Almost every canon command opens every archived record, whatever it was asked. In canon's own repository, reading one brief opens 77,014 files, 68,152 of them archived, and holds about 1 GB of memory. Recording one finding opens the archive again after the record is written. The answers of these commands do not use what was read.

This change is the first of two. The second one reads only the named change's records inside the ledger. #374 stays open for it.

## Category

infra

## Invariants

- ==**`canon gate check` still checks every archived record, and fails on the same damage with the same message.**==
- Three commands check the whole archive: the gate check, `canon status`, which counts what is damaged, and `canon artifacts prune`, which deletes nothing while a record cannot be read.
- A rule or a guard that judges history still reads the archived evidence or reviews it judges, and only when it is asked.
- Every other command opens no archived record.
- With a damaged archive, a command outside those three answers as it does today: it never reported the damage, and it still does not refuse.
- After a write, the text output says that the record is written before canon works out the next step. JSON output stays one document.
- Nothing else changes in the output, the records, the exit codes or the options. No refusal is added.

## Checks

- ==**A count of opened files shows that reading one brief opens no archived record.**==
- The same count for recording a finding, before and after the record is written.
- The gate check reads each archived record once, not twice.
- One damaged archived record: the gate check fails, the status counts it, the prune deletes nothing, and reading a brief answers.
- The status, the gate check and the reading of a brief print the same bytes before and after, in canon's repository and in one other large repository.
- Time, memory and opened files before and after, for each measured command, are written to #374.
- Formatting, lints, the git boundary check and the tests of the store, gate and command line crates pass.

## Out of scope

- Reading only the named change's records in the ledger: the next change.
- Reading each ledger record kind once per command (#364).
- The archive's layout and what is moved into it.

Approved: journey 2026-12-22T16:19:54Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAF8E8862A71RQQN7YXJDSBC)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAF8E8862A71RQQN7YXJDSBC) (code tree eed3cde5d40a34d3e90536e7f1325a5b6f4c0e6e) (brief sha256:207705b148917b7c14e2344014b5c88be0fa179d1ae09296a005f8382515ecf7)
