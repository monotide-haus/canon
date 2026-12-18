Feature: format journal
  # canon: {"schema":1,"at":"2026-12-18T03:46:30Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:46:30Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F3
  @format.journal.01
  Scenario: Injected stops across journal, file, SQLite, and remote publish boundaries resume byte-identically, and --abort, --prune-backup, and --restore-progress recover cleanly
    Given a legacy repository migrated with injected failures across journal, file write, SQLite rekey, and removal boundaries
    When canon migrate --commit resumes, or canon migrate --abort, --prune-backup, and --restore-progress run
    Then resume produces the byte-identical uninterrupted result and abort or restore recovers baseline files and owned progress.db rows cleanly

  # canon: {"schema":1,"at":"2026-12-18T03:46:59Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F3
  @format.journal.02
  Scenario: External mutations to owned or non-owned paths or SQLite rows refuse with JOURNAL_MISMATCH, and --abort after remote publish refuses with REMOTE_ALREADY_PUBLISHED
    Given an interrupted migration journal whose owned file, non-owned tracked file, or SQLite row was altered externally, or a remote migration already published
    When canon migrate --commit, --abort, or --restore-progress runs
    Then external mutations refuse with JOURNAL_MISMATCH without overwriting unknown bytes and post-publish abort refuses with REMOTE_ALREADY_PUBLISHED
