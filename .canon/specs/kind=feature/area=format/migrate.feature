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
