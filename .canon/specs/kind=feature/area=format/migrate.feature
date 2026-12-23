Feature: format migrate
  # canon: {"schema":1,"at":"2026-12-18T03:45:28Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:45:28Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F2
  @format.migrate.01
  Scenario: Deterministic preview and commit upgrade legacy records, translate references transitively, fold Approved lines and approval-relay.json, retire SSH approvals, and emit fixity check and migration events
    Given a legacy 0.57 repository with older-generation ledger, archive, and SQLite records, references, Approved lines, approval-relay.json, and SSH approvals
    When canon migrate previews deterministically and commits with --plan-digest
    Then all legacy records upgrade with JCS digests, references remap transitively, approvals fold into change_state supersedes chains, SSH approvals retire preserving visibility, and fixity check and migration events are written
    And canon gate check exits 0 and a second canon migrate run is a no-op

  # canon: {"schema":1,"at":"2026-12-18T03:45:58Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F2
  @format.migrate.02
  Scenario: Invalid plans, dirty .canon trees, staged records, bad relay quotes, fixity failures, missing quotes, unresolved references, and retired SSH approvals fail closed without corrupting state
    Given migration runs with missing or stale planDigest, dirty .canon files, staged records, malformed relay quotes, bad pre-migration digests, or retired SSH approvals under risk policy
    When canon migrate --commit and canon gate check run
    Then each invalid migration refuses with its exact error code and reason writing nothing
    And retired SSH approvals count zero credit with approval-signature-retired

  # canon: {"schema":1,"at":"2026-12-22T14:13:58Z","actor":{"agent_id":"MigrateOutputs","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-4-migrate-truth.F3
  @format.migrate.03
  Scenario: The migration record names every record file the run wrote or rewrote, at the digest on disk, and not its own two events
    Given a repository one ledger migration behind, with a review that pins an evidence record the run upgrades and findings that only point at records it rewrites
    When canon migrate commits the ledger migration
    Then each entry of the migration record's output list names a record file on disk with that file's digest
    And every record file the run wrote or rewrote is listed, the findings it rewrote only for their pointers included
    And no version the run replaced, and neither of its two event records, is listed

  # canon: {"schema":1,"at":"2026-12-22T14:14:11Z","actor":{"agent_id":"MigrateOutputs","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F3
  @format.migrate.04
  Scenario: A record file git ignores is migrated but neither listed nor counted
    Given a repository one ledger migration behind, whose git ignore rules leave out a record file waiting to be migrated and the history copies
    When canon migrate commits the ledger migration
    Then the ignored record is upgraded on disk
    And the output list matches the files on disk and names no ignored file
    And no list of the migration record names the ignored history copy
    And the record counts what the same repository without the ignored record counts

  # canon: {"schema":1,"at":"2026-12-22T14:14:20Z","actor":{"agent_id":"MigrateOutputs","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F3
  @format.migrate.05
  Scenario: A stopped and resumed migration records the same list as an unbroken one
    Given a ledger migration with ignored record files that stopped part way
    When canon migrate commits the same plan again and resumes it
    Then the output list equals the one an unbroken run records
    And it matches the files and digests on disk and names no ignored file

  # canon: {"schema":1,"at":"2026-12-22T14:14:30Z","actor":{"agent_id":"MigrateOutputs","role":"implementer"}}
  @subject:record-format
  @case:edge
  @flow:canon-0-61-4-migrate-truth.F3
  @format.migrate.06
  Scenario: In remote mode the records repository decides which files are ignored
    Given a remote-mode repository whose product repository ignores all of .canon/ and whose records repository ignores only the scenario index records
    When canon migrate commits the ledger migration
    Then the output list names every record file the run wrote or rewrote that the records repository keeps, each committed there
    And it names no file the records repository ignores
