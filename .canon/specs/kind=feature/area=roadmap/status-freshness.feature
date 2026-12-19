Feature: roadmap status freshness
  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-60-roadmap-gates.F2
  @roadmap.status-freshness.01
  Scenario: Status v3 passes fresh across exact HEAD, status-only ancestor, and squash-merge HEAD commits
    Given a repository with valid spec/status.json matching one of the three freshness conditions
    When canon roadmap check, canon gate check, and canon status run
    Then statusHealth is fresh and all commands succeed

  # canon: {"schema":1,"at":"2026-12-19T13:12:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-60-roadmap-gates.F2
  @roadmap.status-freshness.02
  Scenario: Stale, broken, drifted, or misconfigured status fails canon roadmap check and gate check
    Given a repository with stale, malformed, drifted status.json or invalid roadmap config
    When canon roadmap check and canon gate check run
    Then they fail closed with ROADMAP_STATUS_STALE, ROADMAP_STATUS_INVALID, or ROADMAP_STATUS_DRIFT
