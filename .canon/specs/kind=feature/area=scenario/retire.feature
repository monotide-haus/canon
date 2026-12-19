Feature: scenario retire
  # canon: {"schema":1,"at":"2026-12-18T23:18:44Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}

  # canon: {"schema":1,"at":"2026-12-18T23:18:44Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-58-scenario-lifecycle.F1
  @scenario.retire.01
  Scenario: Retire scenario into committed scenario_state, exclude from gate/flow coverage, and move out of dangling
    Given a step

  # canon: {"schema":1,"at":"2026-12-18T23:18:51Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-58-scenario-lifecycle.F1
  @scenario.retire.02
  Scenario: Refuse retiring last failure case of active surface, unknown scenario, unrelayed agent, or reusing closed id
    Given a step
