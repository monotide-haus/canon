Feature: tier storage
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:tier-storage
  @case:edge
  @tier.storage.08
  Scenario: One natural key reads as one current record, the one recorded latest
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two records under one natural key recorded at different instants
    When they are folded to what is current
    Then exactly one record answers for that key
    And it is the one with the later recorded instant, whatever its digest sorts as

  @subject:tier-storage
  @case:edge
  @tier.storage.09
  Scenario: Two generations sharing an instant resolve by format generation, never by digest luck
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two records under one natural key carrying the same recorded instant
    And the stale one carries the greater digest while the fresh one carries the greater schema
    When they are folded
    Then the record of the greater schema wins
    And the digest never overrules a newer format generation, so the winner is stated by the data rather than decided by a hash

  # canon: {"schema":1,"at":"2026-10-26T11:43:32Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:happy
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.12
  Scenario: Ledger compact previews the superseded versions, then moves them to the archive on the previewed digest
    Given a ledger holding three versions of one evidence key, none yet moved to the archive
    When canon ledger compact is run bare, then with --commit and the planDigest it printed
    Then the bare run exits 0 with committed false, two superseded versions and none moved, and changes no file
    And the committed run exits 0 with committed true and two moved, leaving the newest version in the ledger and the two older ones in the archive
    And a bare run afterwards reports nothing superseded and nothing moved

  # canon: {"schema":1,"at":"2026-10-26T11:43:33Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:failure
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.13
  Scenario: Ledger compact refuses a plan that changed since its preview and a commit without a digest
    Given a preview of canon ledger compact that printed a plan digest
    And another superseded version landed after that preview
    When canon ledger compact is run with --commit and the old digest
    Then it exits 2 with PLAN_STALE and nothing moved
    And --commit without --plan-digest exits 2 naming --plan-digest and nothing moved

  # canon: {"schema":1,"at":"2026-10-26T11:43:33Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:happy
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.14
  Scenario: Export prints a redacted retention manifest and writes it to a private file on request
    Given a repo with one indexed scenario
    When canon export --kind scenario is run with --json, then with --output manifest.json, then with --dry-run
    Then the manifest names schema canon.retention.export, the kind, a record count of one and sensitive false
    And each record carries only kind, at, id and digest, so the scenario title is not exported
    And --output writes the manifest to that file with mode 0600 and exits 0, the file holding one record
    And --dry-run exits 0 with dryRun true and writes no file

  # canon: {"schema":1,"at":"2026-10-26T11:43:33Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:failure
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.15
  Scenario: Export refuses sensitive records without policy permission, an unknown kind and an unreadable bound
    Given a repo whose policy does not allow sensitive export
    When canon export is run with --include-sensitive, with an unknown --kind, or with a --before that is no timestamp
    Then the first exits 2 with RETENTION_EXPORT_DENIED naming query.allow_sensitive and writes no output file
    And the others exit 2, the kind one naming a valid kind and the bound one printing nothing on stdout
    And the tree is unchanged

  # canon: {"schema":1,"at":"2026-10-26T11:43:33Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:happy
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.16
  Scenario: Purge previews the removal set, then deletes exactly that set on the previewed digest
    Given a repo with one run before the cutoff and one after it in `.canon/progress.db`
    When canon purge --kind run --before the cutoff is run bare, then with --commit and the planDigest it printed
    Then the bare run exits 0, prints the planDigest and no record is removed
    And the committed run exits 0
    And only the record before the cutoff is gone

  # canon: {"schema":1,"at":"2026-10-26T11:43:34Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:tier-storage
  @case:failure
  @flow:canon-0-30-spec-backfill.F2
  @tier.storage.17
  Scenario: Purge refuses a stale digest, a kind outside its two, and a missing cutoff, and deletes nothing
    Given the same repo with a preview of canon purge that printed a plan digest
    When canon purge is run with --commit and that digest but a later --before, with --kind change, with no --before, or with --commit and no --plan-digest
    Then the stale digest exits 2 with PLAN_STALE
    And the other three exit 2 as usage errors, the kind one listing run and trajectory as the only kinds
    And no record was deleted and the tree is unchanged

  # canon: {"schema":1,"at":"2026-12-23T04:45:15Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F5
  @tier.storage.18
  Scenario: A review directory that cannot be listed is refused by its cause and named
    Given a ledger whose review directory may not be listed
    When a plan review and a finding are recorded, and canon gate check, canon query --kind review and canon export --kind review run
    Then export is refused with RETENTION_STORE_DENIED and the others with REPO_DENIED
    And each message names the review directory
    And canon purge over a trajectory directory that may not be listed is refused with RETENTION_STORE_DENIED naming it
    And a directory the system fails to list for another reason is REPO_UNAVAILABLE, naming it
