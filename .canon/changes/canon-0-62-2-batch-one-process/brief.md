---
kind: chore
touches: []
---

# A batch runs its items in one process

Source: monotide-haus/canon#374.

## Intent

A write that takes many items with `--input` starts a new canon for every item, and each reads all current records again. In canon's own repository that is about 9,000 record files an item, so a batch of 21 opens more than 190,000. With 0.61.2 a report on #374 measured about a minute an item; later releases made an item cheaper, but each still reads everything. One process is to run all items and read the existing records once.

## Category

infra

## Invariants

- ==**The batch answers as before: the same report, errors and exit codes, the same records written in the same order, and in remote mode the same single records commit.**==
- An item answers as a single call made at that moment: it sees what earlier items wrote, and what another command wrote between two items. A file changed since canon read it is read again.
- Nothing an item was given or said carries into the next one:
  - its arguments, actor, role, repository and repeat-protection key, and the answer kept for that key;
  - its warnings, its next steps and whether it changed anything;
  - what it read of the working tree, the history of a brief, the settings, the policy, the briefs and the workflows;
  - the records branch it visited in remote mode, and any refusal canon remembered.
- Each item passes every check of a single call, in the same order, reads no standard input and works out no next steps.
- Each item takes the write lock and gives it back, so another command can write between two items.
- A call asks git for one code tree. The code it records, and whether it differs from the last commit, are as before.
- A batch copies the last commit once. Each item reads the working files as they are then, and a new commit or changed settings copy it again.
- An item that hits a bug in canon is reported as failed with the same error, the later ones as skipped, and the earlier ones stay done.
- When the process running the items is killed or crashes, the batch command still answers, in the same way as for a bug.
- When the batch command itself is killed, no item starts after the one in progress.

## Checks

- ==**A count shows that a batch of many items starts one process for all of them. Today it starts one for each.**==
- A count shows that each record file that was in the repository before the batch is read from disk once, however many items there are. Today each item reads it again. A file written in the last few seconds may be read again, as today.
- A batch gives the same report and records as the same items run one by one:
  - all succeed, or an item in the middle fails;
  - an item needs what an earlier one wrote, such as closing a finding the batch created;
  - the batch is run a second time and reports every item unchanged;
  - items differ in actor and role, carry a repeat-protection key, or raise a warning;
  - remote mode, also when the server moved and the batch runs again.
- Another command writes a record between two items: the later item sees it.
- The process running the items is stopped by force, and one item hits a bug: the report is the one of today.
- The batch command is stopped by force: no later item is written.
- Time, peak memory and files opened of a batch of 21 items, before and after, in canon's repository and in one other large repository, are written to #374.
- Formatting, lints, the git boundary check and the whole test suite pass.

## Materials

Measured on one Linux host, a batch of 21 findings, two runs each. Before is the batch in one process with the last commit read for each item; after is one code tree a call and one kept index a batch.

- canon's repository: 40 to 42 s before, 6.1 to 6.4 s after. Peak memory 156 to 168 MB after, 141 to 157 MB for one item.
- Another large repository: 13.9 to 15 s before, 3.0 to 4.9 s after. Peak memory 121 to 129 MB after, 134 to 137 MB for one item.
- git processes: 94 for the batch, 14 for one call.

## Out of scope

- Running items at the same time, or writing all of them as one step.
- Listing the record folders only once: each item still looks for new and changed files.
- Reading only the named change's records. #374 stays open for it.
- Which records a command reads: the change that keeps unused records closed.

Approved: journey 2026-12-23T13:47:49Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MAHJ4HXBVWHHVX1JH886VKCX)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MAHJ4HXBVWHHVX1JH886VKCX) (code tree 0c9ba444e211467b0f1b5f9fdfdc3661b169d54c) (brief sha256:413614ff07257487c05df6d531dc491613f12cac72b2b237b6c73f473a0e2f3f)
