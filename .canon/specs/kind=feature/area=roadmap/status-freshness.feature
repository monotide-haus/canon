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

  # canon: {"schema":1,"at":"2026-12-22T19:01:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-61-3-status-default.F1
  @roadmap.status-freshness.03
  Scenario: A repository that names no status file is not judged on one
    Given a repository with a valid roadmap and an unreadable spec/status.json, whose canon.yaml has no roadmap section or one without status_path
    When canon roadmap check runs
    Then it passes, with roadmapHealth ok and statusHealth disabled

  # canon: {"schema":1,"at":"2026-12-22T19:02:02Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-61-3-status-default.F1
  @roadmap.status-freshness.04
  Scenario: With no status file named, a broken roadmap still fails
    Given a canon.yaml without status_path and a roadmap that links an unknown subject
    When canon roadmap check and canon gate check run
    Then both fail on the unknown subject, and statusHealth is disabled

  # canon: {"schema":1,"at":"2026-12-22T19:02:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:happy
  @flow:canon-0-61-3-status-default.F2
  @roadmap.status-freshness.05
  Scenario: A status file that canon.yaml names is judged as before
    Given a canon.yaml whose roadmap.status_path names spec/status.json, and a fresh file there
    When canon roadmap check, canon gate check and canon status run
    Then statusHealth is fresh and all commands succeed

  # canon: {"schema":1,"at":"2026-12-22T19:02:25Z","actor":{"agent_id":"canon-owner"}}
  @subject:roadmap
  @case:failure
  @flow:canon-0-61-3-status-default.F2
  @roadmap.status-freshness.06
  Scenario: A named status file that is stale, broken or drifted fails as before
    Given a canon.yaml whose roadmap.status_path names spec/status.json, and a stale, broken or drifted file there
    When canon roadmap check and canon gate check run
    Then they fail with ROADMAP_STATUS_STALE, ROADMAP_STATUS_INVALID or ROADMAP_STATUS_DRIFT
