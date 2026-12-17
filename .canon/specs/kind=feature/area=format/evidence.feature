Feature: format evidence
  # canon: {"schema":1,"at":"2026-12-17T10:02:31Z","actor":{"agent_id":"canon-PER"}}

  # canon: {"schema":1,"at":"2026-12-17T10:02:31Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58-format.F3
  @format.evidence.01
  Scenario: Evidence splits verification and validation per decision table, gate reports ALCOA+ summary, and ranged finding file-refs quote reviewed commits
    Given a scenario verified with --verification faithful and validated with --validation faithful and ranged --file-ref findings
    When canon status, canon gate check, and canon findings list run
    Then status reports statusVersion 5 with validated counts per the F3 decision table
    And gate check prints the ALCOA+ Original and Complete summaries and findings store verbatim file_quote

  # canon: {"schema":1,"at":"2026-12-17T10:03:05Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58-format.F3
  @format.evidence.02
  Scenario: Removed --verdict flag, mixed --verification/--validation, tampered attachments, inconsistent re-verifications, and unreadable ranged file-refs fail closed
    Given --verdict, conflicting --verification/--validation, tampered attachment bytes, inconsistent re-verification, or out-of-bounds ranged --file-ref
    When evidence add, gate check, and findings create run
    Then invalid flags refuse with exit 2, tampered attachments and inconsistent verifications fail gate check, and bad ranged file-refs refuse with FILE_REF_UNREADABLE
