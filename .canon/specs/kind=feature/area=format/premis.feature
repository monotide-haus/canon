Feature: format premis
  # canon: {"schema":1,"at":"2026-12-18T03:49:24Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:49:24Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F6
  @format.premis.01
  Scenario: All four PREMIS 3.0 preservation events emit through the unified op-journal, query cleanly, reconcile mid-write crashes without duplication, and deduplicate by idempotency key
    Given emitters for policy assignment, digital signature validation, migration, and fixity check with idempotency keys and injected post-promote crashes
    When the emitters, canon gate promote, canon query --kind preservation_event, and canon context run
    Then all four PREMIS event types emit, query, reconcile without duplicates, deduplicate repeats by idempotency key, and publish PREMIS mappings in context

  # canon: {"schema":1,"at":"2026-12-18T03:49:55Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F6
  @format.premis.02
  Scenario: Refused runs emit no preservation event, lock contention returns REPO_LOCK_UNAVAILABLE, corrupt partial outputs fail with JOURNAL_MISMATCH, invalid event types fail read, and missing events report preservation-event-missing
    Given a refused policy approval, a tampered partial op-journal output, an invalid preservation_event event_type, and a durable output missing its preservation_event
    When canon policy approve, canon gate promote, canon query, and canon gate check run
    Then refused runs write no event, tampered partial outputs fail with JOURNAL_MISMATCH, invalid event types fail with RECORD_CORRUPT, and missing events report preservation-event-missing
