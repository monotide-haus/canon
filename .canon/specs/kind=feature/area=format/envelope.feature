Feature: format envelope
  # canon: {"schema":1,"at":"2026-12-17T10:00:21Z","actor":{"agent_id":"canon-PER"}}

  # canon: {"schema":1,"at":"2026-12-17T10:00:21Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58-format.F1
  @format.envelope.01
  Scenario: Sealed closed-kind records carry JCS digest, policy authority, and per-kind activity, and older generations read unchanged across all routes
    Given a repository with approved policy and legacy generation-1 and generation-2 records
    When canon writes new closed-kind records through seal_record and reads all four closed-kind routes
    Then new records carry JCS digest, policy authority, and valid per-kind activity
    And older-generation records read unchanged and pass canon gate check

  # canon: {"schema":1,"at":"2026-12-17T10:00:52Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58-format.F1
  @format.envelope.02
  Scenario: Tampered record digest fails gate check with record-digest-mismatch, and malformed records fail with RECORD_CORRUPT across all routes
    Given committed records with a tampered body digest and malformed records across ledger, archive, _staging, and git-tier routes
    When canon gate check and read commands inspect the repository
    Then the tampered record fails with record-digest-mismatch
    And missing digest, hybrid fields, unknown generation, and invalid activity refuse with RECORD_CORRUPT and write nothing
