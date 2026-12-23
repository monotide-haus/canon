Feature: ledger unread
  # canon: {"schema":1,"at":"2026-12-23T13:55:01Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T13:55:01Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-fewer-reads.F1
  @ledger.unread.01
  Scenario: A call about one change, or canon status, opens no migration record
    Given a repository whose ledger holds a migration record
    When canon briefs get, briefs check, briefs approve, evidence add, findings create, reviews brief and status run
    Then none of them opens a migration record that was there before it ran, and the gate check opens it

  # canon: {"schema":1,"at":"2026-12-23T13:55:05Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-fewer-reads.F1
  @ledger.unread.02
  Scenario: A damaged migration record changes no answer of these calls and fails the gate check
    Given a ledger whose migration record was changed after it was written, then a symlink in place of it
    When canon briefs get and status run, and then the gate check
    Then briefs get answers as with a sound record, status names no unreadable record, and the gate check fails with its message

  # canon: {"schema":1,"at":"2026-12-23T13:55:10Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:edge
  @flow:canon-0-62-2-fewer-reads.F1
  @ledger.unread.03
  Scenario: A repeated key is still recognised and an interrupted approval is still finished
    Given a promoted migration record beside an unfinished journal of the same operation, and one written under a repeat key
    When canon recovers the unfinished operation and a call names the key again
    Then the journal is cleaned without a second record and the key finds the record

  # canon: {"schema":1,"at":"2026-12-23T13:55:14Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-fewer-reads.F2
  @ledger.unread.04
  Scenario: Status opens and lists no archived record when no rule judges history
    Given a repository with archived records and no rule about history
    When canon status runs
    Then no archived record is opened and the list of files it says it read names none

  # canon: {"schema":1,"at":"2026-12-23T13:55:17Z","actor":{"agent_id":"impl-fewer-reads","role":"implementer"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-fewer-reads.F2
  @ledger.unread.05
  Scenario: A damaged archived or migration record is the gate check's to report, not status's
    Given a damaged archived record
    When canon status, gate check and artifacts prune run
    Then status prints no warning about it, the gate check fails with its message and prune deletes nothing
