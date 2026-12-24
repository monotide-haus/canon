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

  # canon: {"schema":1,"at":"2026-12-23T23:31:14Z","actor":{"agent_id":"machine-digests"}}
  @subject:record-format
  @case:failure
  @format.cutover.03
  Scenario: A format newer than canon knows stops every command that reads or writes records
    Given a repository whose .canon/format names a version above the one canon reads, or is there and holds no version: other text, nothing, or bytes that are no text
    When canon query, canon subjects create, canon gate check and canon migrate run against it
    Then each refuses with MIGRATION_REQUIRED and the hint to upgrade canon, and no record and no marker is written
    And canon schema, canon context and canon skills-install still run, and neither canon skills-install nor canon init writes over the marker

  # canon: {"schema":1,"at":"2026-12-23T23:31:16Z","actor":{"agent_id":"machine-digests"}}
  @subject:record-format
  @case:happy
  @format.cutover.04
  Scenario: The current format, an older one and a missing marker work as before
    Given a repository whose .canon/format reads the current version or an older one, or has no .canon/format
    When canon query and canon gate check run against it, and canon subjects create runs with the current format and with none
    Then none of them is refused for the format
