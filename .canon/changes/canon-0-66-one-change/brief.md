---
kind: feature
touches: []
waive:
  - rule: prose.length
    section: brief
    reason: "the Materials table sets the design beside the brief row by row, and five flow steps each need their failure path"
---

# A command about one change opens that change's records

Source: `monotide-haus/canon#374`.

## Materials

| The design says | Where | This brief | The difference, and why |
|---|---|---|---|
| "evidence, findings, and strategies are written to the git-backed ledger" | [Storage and lifecycle](ARCHITECTURE.md#storage-and-lifecycle) | The records stay the only source. A derived index beside them notes what each file is about. | A new derived file. The design has none for the ledger, because every read loads it whole. |
| "SQLite was rejected for the records. canon's checks read these files, so its judge would have to be rewritten." | [Server storage](docs/design/server.md#server-storage) | The index only says which files to open. The checks read the files. | None: the index holds no record and judges nothing. |
| "The records win. The database learns of a recorded event only by reading the committed record" | [One database](docs/design/plan-graph.md#works-database) | The index is filled only by reading record files. Each call compares the state of every file. | Noted per file and kept as JSON, not SQLite: one call reads all of it and nothing queries it. |
| "A write is committed before it is answered. After a failed or killed write the folder goes back to the last commit" | [Server storage](docs/design/server.md#server-storage) | The index is not part of the records' history, a push or a backup. | None: the server already leaves `.canon/index/` out. |
| "one file for each command that records it, one record a line" | [File naming](docs/design/ledger-layout.md#record-names) | The index finds a change's lines of evidence by what they say. | The name of such a file no longer says which change its lines are about. |
| "The code is read from git at the commit the request names. No product file is checked out" | [Server storage](docs/design/server.md#server-storage) | The `.feature` files are files of the records folder and are compared like records. | None: they are not read from a commit. |

The issue also asks that `status` reads only what changed. This brief does not: `status` judges everything.

## Intent

User names: `changes get`, `briefs get`, `briefs check`, `findings close`, `findings create`, `workflows status`, `reviews brief`, `status`, `gate check`, `meta.next`, `.canon/index/`, `.feature`, `git checkout`.

A command that names one change opens every record of the repository. In canon's own repository `changes get` opens more than 10,000 files to answer about a few dozen. The cost grows with every change that was ever made, on a laptop and on a server.

## Desired outcome

==**A command about one change opens that change's records and a few fixed files, returns within one second, and answers as before.**== A write also opens the records of the subjects its change belongs to.

## User flow

1. F1 A person or agent sees a change to judge → reads it with `changes get` → becomes informed of the whole change, ==**while no other change's record is opened.**==
2. F2 The planner sees a brief in work → runs `briefs get` or `briefs check` → becomes informed of the same findings and next steps as before.
3. F3 The implementer sees an open finding → closes it with `findings close` → becomes sure the close was judged on every record that can refuse it.
4. F4 An agent sees a change under a workflow → asks `workflows status` → becomes informed of where each step stands.
5. F5 A reviewer sees a change to review → records `reviews brief` or `findings create` → becomes informed of the next steps, worked out from the change's subjects.

## Step detail

### F1 Reading a change

- A call opens the record files of the change, of the scenarios tagged with its flow steps, and of the subjects that list it. It opens the change's folder and a fixed few files besides. Listing files and asking their state does not count, and neither does what git opens for itself.
- The index lies in `.canon/index/`, which git ignores. It is built by the first call that needs it and can be deleted at any time.
- Every call compares each record file and `.feature` file with what the index noted. A file that was added, edited, replaced or deleted is read by that call.
- A file that does not read is never noted. Every call opens it again, so it is reported, or refuses the command, as before.
- The first call in a new clone, after an upgrade of canon or after a rewrite of the whole folder opens every record file once.
- An index that another version of canon wrote, or that does not read, is built again. One that cannot be written changes no answer.
- Two calls at once each write a whole index, and the later one stays.
- On a server the index lies in the repository's folder. A rollback keeps it. A file that a restore of older records or a refill writes is read again. After a restore from a backup there is no index, and the first call builds it.
- The code trees git computes are kept beside the index. With uncommitted code, git reads only the files that may differ from `HEAD`. A state computed before is answered from the file. Where the differing files cannot be told, git reads the whole working tree as before.

### F2 The brief

- The brief is judged on the same records as a read of the change.
- The warning about briefs in an old format still names every such brief.

### F3 Closing a finding

- A damaged finding of any change still refuses the close.
- The next steps follow the rule of F5.

### F4 Workflow standing

- Records that carry a workflow tag are found through the index, the archived ones included.

### F5 Plan reviews and findings

- The round, the finding's number and the review it names are decided on the same records as before. A damaged record that refuses today still refuses.
- ==**The next steps are worked out from the records of the subjects the change belongs to.**== They are the same steps as before, those that block every subject included.

## Acceptance

==**Each step has a count of opened files that a test holds and that fails today.**==

- F1:
  - `changes get` opens no record of another change; a test with two changes counts this.
  - Failure path: a record added after the index was built is in the next answer. A damaged record is reported as before. A damaged or unwritable index changes no answer.
- F2:
  - `briefs get` and `briefs check` open no record of another change.
  - Failure path: another change's old brief is still named, and a damaged record answers as before.
- F3:
  - `findings close` opens no readable finding of another change.
  - Failure path: a damaged finding of another change refuses the close with the same message.
- F4:
  - `workflows status` opens no tagged record of another change.
  - Failure path: a damaged record refuses or is reported as before.
- F5:
  - Both commands open records of the change and of its subjects only.
  - The next steps equal today's for a change that belongs to two subjects, for a subject with many changes, and with a step that blocks every subject.
  - Failure path: a damaged record that refuses the write today refuses it, and nothing is written.
- Answers: each read command of F1, F2 and F4 prints the same bytes as before, as text and with `--json`. That holds for every change of canon's repository and of a generated one with 26,000 record files.
- Time: in both repositories each command of the flow returns within one second once indexed.
- Measured, `changes get`, canon's and generated, load 6 to 8: clean 0.4 and 0.8 s. One edit: 0.7 and 1.3 s, CPU 0.4 and 0.9. 200 edits: 0.7 and 2.5 s, CPU 0.5 and 1.6. At 200 the generated one misses.
- At 26,000 record files outside the archive, reading and rewriting the index takes at most 0.2 seconds.
- Time, memory and opened files, before and after, go to #374.

## Questions and assumptions

- Assumption: a file whose length, times and identity all stay the same was not changed. A file changed less than two seconds ago is read again anyway.
- Assumption: opening every record once in the first call is acceptable.
- Assumption: a write may open the records of the change's subjects, more than the change's own.
- Assumption: the generated repository stands for a large one. It copies a few changes canon made, under other ids, and archives half of its records.

## Out of scope

- `evidence add`, `reviews scenario`, `reviews change`, `briefs approve`, `workflows done` and `workflows verify`: a brief of their own, after the steps above ran on real repositories. #374 stays open for them.
- `status`, `gate check`, `changes list` and `briefs list`: they read everything.
- A resident process, changes to the server's own code, the works commands.
- A record's format or path.
- What git reads for its own answers.

Approved: journey 2026-12-26T05:44:15Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MARDR4G50ER4CHWBVSJAH1A5)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MARDR4G50ER4CHWBVSJAH1A5) (code tree 61e5ca945d7db8404875672fed080afad4d9b61b) (brief sha256:a40cd2bf157d9301c90ed3b79a1018a9ad24ac2a0db530fa023d6d8be3c5fbf3)
