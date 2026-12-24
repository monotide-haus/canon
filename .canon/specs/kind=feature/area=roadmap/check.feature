Feature: roadmap check
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F1
  @roadmap.check.01
  Scenario: Valid spec/roadmap.json v2 passes canon roadmap check with roadmapHealth ok
    Given a repository with roadmap config and valid v2 spec/roadmap.json
    When canon roadmap check runs
    Then it exits 0 with roadmapHealth ok

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F1
  @roadmap.check.02
  Scenario: Manual status, cyclic dependsOn, unknown links, and missing required roadmap fail closed
    Given a repository with invalid or missing required spec/roadmap.json
    When canon roadmap check runs
    Then it fails closed with structured roadmap violation codes
