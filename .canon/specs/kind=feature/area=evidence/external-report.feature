Feature: evidence external-report
  # canon: {"schema":1,"at":"2026-12-18T19:11:53Z","actor":{"agent_id":"canon-scaffold"}}

  # canon: {"schema":1,"at":"2026-12-18T19:11:53Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:evidence-attestation
  @case:happy
  @flow:canon-0-58-fixes.F1
  @evidence.external-report.01
  Scenario: External report outside repo stores blob and records basename only
    Given a test runner writes a JUnit XML report to a temporary directory outside the repository
    When canon evidence add and canon evidence add-all run with --report junit:<outside-path>/report.xml
    Then canon stores the report bytes in .canon/artifacts/sha256/ and records only the basename report.xml without any host directory prefix

  # canon: {"schema":1,"at":"2026-12-18T19:12:34Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:evidence-attestation
  @case:failure
  @flow:canon-0-58-fixes.F1
  @evidence.external-report.02
  Scenario: External artifacts stay denied and colliding or missing external reports refuse
    Given an out-of-repo --artifact file, a JUnit [[ATTACHMENT|...]] outside the repo, two distinct external --report files sharing a basename, and a missing external --report path
    When canon evidence add or canon evidence add-all runs against each invalid input
    Then external artifacts and attachments refuse with EVIDENCE_BINDING_DENIED, colliding external report basenames refuse with EVIDENCE_BINDING_INVALID, and missing external reports refuse with EVIDENCE_BINDING_NOT_FOUND without writing records
