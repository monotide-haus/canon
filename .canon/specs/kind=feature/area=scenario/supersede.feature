Feature: scenario supersede
  # canon: {"schema":1,"at":"2026-12-18T23:18:59Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}

  # canon: {"schema":1,"at":"2026-12-18T23:18:59Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-58-scenario-lifecycle.F2
  @scenario.supersede.01
  Scenario: Supersede scenario with validated active replacements and expose query and trace lineage
    Given a step

  # canon: {"schema":1,"at":"2026-12-18T23:19:06Z","actor":{"agent_id":"canon-owner","session_id":"ses_cb0ce80870bb5cd378bc7126"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-58-scenario-lifecycle.F2
  @scenario.supersede.02
  Scenario: Refuse self-supersession, undeclared or closed replacement, forked scenario_state, and supersession cycles
    Given a step
