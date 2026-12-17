Feature: format pointer
  # canon: {"schema":1,"at":"2026-12-17T10:04:40Z","actor":{"agent_id":"canon-PER"}}

  # canon: {"schema":1,"at":"2026-12-17T10:04:40Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58-format.F5
  @format.pointer.01
  Scenario: Finding --pointer resolves RFC 6901 targets across ledger and archive, and CLI refusals emit RFC 6901 field pointers
    Given committed newest-generation records across ledger and archive and CLI calls triggering field refusals
    When canon findings create --pointer <record>#/verification and invalid CLI calls run
    Then finding pointers resolve across ledger and archive and round-trip through findings close and findings list
    And CLI error.field and warning.field values are RFC 6901 JSON Pointers with ~1/~0 escaping

  # canon: {"schema":1,"at":"2026-12-17T10:05:02Z","actor":{"agent_id":"canon-PER"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58-format.F5
  @format.pointer.02
  Scenario: Unresolved finding pointers refuse with POINTER_UNRESOLVED and legacy targets refuse with POINTER_TARGET_LEGACY
    Given a finding --pointer that does not resolve or targets an older-generation record without a JCS digest
    When canon findings create runs
    Then it refuses with POINTER_UNRESOLVED or POINTER_TARGET_LEGACY and writes nothing
