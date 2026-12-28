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

  # canon: {"schema":1,"at":"2026-12-28T07:47:08Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.03
  Scenario: A batch that closes a whole surface is written in any order
    Given a surface with two happy scenarios and one failure scenario
    When the three are retired, or superseded by scenarios of another surface, in one batch that names the failure scenario first
    Then all three are written
    And the preview of the same batch passes and writes nothing
    And a batch that leaves a failure scenario on the surface passes in any order

  # canon: {"schema":1,"at":"2026-12-28T07:47:09Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.04
  Scenario: A batch that would leave a surface without its failure case closes nothing, whatever its order
    Given a surface with two happy scenarios and one failure scenario
    When a batch retires or supersedes the failure scenario and one happy scenario, in either order
    Then it is refused with SCENARIO_CONFLICT, reason MISSING_REQUIRED_CASE, at the place of the failure scenario
    And nothing is closed
    And the preview gives the same refusal
    And the same call for the failure scenario alone is refused as before

  # canon: {"schema":1,"at":"2026-12-28T07:47:10Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.05
  Scenario: One refused element of a batch leaves every element unwritten, whatever refused it
    Given a batch that closes a whole surface and whose last element names a scenario that does not exist
    When the batch runs
    Then it is refused with that element's own code at its place
    And no element before it is written
    And the preview gives the same refusal
