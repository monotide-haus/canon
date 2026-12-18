Feature: format cutover
  # canon: {"schema":1,"at":"2026-12-18T03:44:31Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:44:31Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F1
  @format.cutover.01
  Scenario: Fresh init writes .canon/format, clean repos self-heal a missing marker, and unmigrated repos refuse ordinary commands with MIGRATION_REQUIRED while keeping cutover commands open
    Given a fresh canon init repository, a clean repository missing .canon/format, a legacy 0.57 repository, and a SQLite-only legacy progress.db repository
    When canon status, canon subjects create, canon gate promote, and canon migrate run against each repository
    Then fresh init writes .canon/format 0.58 and clean repos recreate .canon/format on the next write
    And unmigrated repositories refuse ordinary commands with MIGRATION_REQUIRED while keeping gate promote and migrate open

  # canon: {"schema":1,"at":"2026-12-18T03:45:00Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F1
  @format.cutover.02
  Scenario: Unfinished migration journals and unpublished remote migration commits refuse ordinary commands with MIGRATION_CONFLICT MIGRATION_IN_PROGRESS even with .canon/format present
    Given a repository with .canon/format present alongside an unfinished or publish_pending .canon/migrate/journal.json
    When canon status runs against the repository
    Then canon refuses with MIGRATION_CONFLICT reason MIGRATION_IN_PROGRESS
