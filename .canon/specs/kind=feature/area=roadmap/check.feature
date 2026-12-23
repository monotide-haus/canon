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

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-atip-check-018.F3
  @roadmap.check.03
  Scenario: A configured roadmap with no file fails roadmap check and not the gate
    Given canon.yaml configures a roadmap whose file is missing, without require_present
    When canon roadmap check and canon gate check run
    Then roadmap check fails with ROADMAP_MISSING and the gate names the file in an advisory without failing on it

  # canon: {"schema":1,"at":"2026-12-23T18:06:10Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-atip-check-018.F3
  @roadmap.check.04
  Scenario: Without a roadmap section roadmap check passes
    Given canon.yaml without a roadmap section
    When canon roadmap check runs
    Then it answers ok
