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

  # canon: {"schema":1,"at":"2026-12-28T08:49:31Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:edge
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.06
  Scenario: Elements that spell one repository two ways are judged together
    Given a surface with a happy and a failure scenario, and a batch whose second element names the repository by another spelling of its path
    When the two elements close the two scenarios, the failure scenario first
    Then both are written
    And when the two elements give one scenario two different decisions, the batch is refused with reason ALREADY_CLOSED at the second and nothing is written

  # canon: {"schema":1,"at":"2026-12-28T08:49:32Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.07
  Scenario: An element whose records cannot be judged here stops the batch before anything is written
    Given a retirement batch whose first element is of a folder and whose second names a repository with a remote block that cannot be read, or whose records are on a canon server
    When the batch runs
    Then it is refused at the second element, with the code of the unreadable block, or with INPUT_INVALID and reason CONSTRAINT for a folder mixed with a server
    And nothing is written in the first element's repository
    And a batch over two folders writes in neither when one element is refused, and in both when every element passes

  # canon: {"schema":1,"at":"2026-12-28T08:49:33Z","actor":{"agent_id":"impl-scenario-ids"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-71-scenario-ids.F2
  @scenario.retire.08
  Scenario: A refused batch leaves no lock file and no line in git's exclude file
    Given a repository that holds no write lock file and whose git exclude file does not name one
    When a retirement batch is refused
    Then there is still no lock file
    And the git exclude file is what it was
