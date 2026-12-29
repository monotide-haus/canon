Feature: roadmap coverage hygiene
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F3
  @roadmap.coverage-hygiene.01
  Scenario: The rules scenario-unowned and reference-dangling pass when scenarios and references are clean
    Given a repository enabling scenario-unowned and reference-dangling at error with clean records
    When canon gate check runs
    Then it exits 0 with zero violations

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F3
  @roadmap.coverage-hygiene.02
  Scenario: Unowned scenarios and non-retired dangling references fail canon gate check when policy enables them
    Given a repository with an unowned scenario or dangling finding reference
    When canon gate check runs under scenario-unowned and reference-dangling at error
    Then it fails closed with uncovered-cell and malformed-evidence violations
