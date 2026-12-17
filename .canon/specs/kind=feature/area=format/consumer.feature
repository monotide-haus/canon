Feature: format consumer
  # canon: {"schema":1,"at":"2026-12-17T10:05:52Z","actor":{"agent_id":"canon-PER"}}

  # canon: {"schema":1,"at":"2026-12-17T10:05:52Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58-format.F6
  @format.consumer.01
  Scenario: Mixed 0.57 and 0.58a repositories pass status, query, and brief-digest checks and shipped docs pass the caller audit
    Given a mixed 0.57 and 0.58a repository fixture and all shipped skills, docs, and CHANGELOG
    When canon status, canon query, brief-digest checks, and the caller audit run
    Then all mixed-generation reads succeed and CHANGELOG documents all 0.58a Breaking changes

  # canon: {"schema":1,"at":"2026-12-17T10:06:26Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58-format.F6
  @format.consumer.02
  Scenario: Stale --verdict references or broken mixed-generation reads fail the release audit
    Given a skill or doc referencing removed --verdict on evidence add or a corrupted mixed-generation record
    When the release audit and canon read checks run
    Then stale --verdict references and broken mixed-generation reads fail the check
