Feature: roadmap coverage hygiene
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F3
  @roadmap.coverage-hygiene.01
  Scenario: Policy disallow_unowned and disallow_dangling_references pass when scenarios and references are clean
    Given a repository enabling disallow_unowned and disallow_dangling_references with clean records
    When canon gate check runs
    Then it exits 0 with zero violations

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F3
  @roadmap.coverage-hygiene.02
  Scenario: Unowned scenarios and non-retired dangling references fail canon gate check when policy enables them
    Given a repository with an unowned scenario or dangling finding reference
    When canon gate check runs under disallow_unowned and disallow_dangling_references
    Then it fails closed with uncovered-cell and malformed-evidence violations
