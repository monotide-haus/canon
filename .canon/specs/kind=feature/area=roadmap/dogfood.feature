Feature: roadmap dogfood
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F4
  @roadmap.dogfood.01
  Scenario: Repository spec/roadmap.json and spec/status.json pass roadmap check and deterministic generator check
    Given this repository's committed spec/roadmap.json and spec/status.json
    When canon roadmap check and scripts/gen_status.py --check run
    Then both pass with roadmapHealth ok, statusHealth fresh, and zero drift

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F4
  @roadmap.dogfood.02
  Scenario: Perturbed spec/status.json or manual status in spec/roadmap.json fails dogfood checks
    Given a perturbed copy of spec/status.json or spec/roadmap.json with a manual status key
    When scripts/gen_status.py --check and canon roadmap check run
    Then both exit non-zero
