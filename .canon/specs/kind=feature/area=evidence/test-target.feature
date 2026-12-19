Feature: evidence test-target
  # canon: {"schema":1,"at":"2026-12-18T23:19:13Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}

  # canon: {"schema":1,"at":"2026-12-18T23:19:13Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-58-scenario-lifecycle.F3
  @evidence.test-target.01
  Scenario: Bind report or explicit --test-file with verified specific test_symbol and keep gate clean while intact or closed
    Given a step

  # canon: {"schema":1,"at":"2026-12-18T23:19:20Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-58-scenario-lifecycle.F3
  @evidence.test-target.02
  Scenario: Fail gate with stale-evidence when bound test file or symbol is deleted or renamed and refuse invalid --test-file
    Given a step
