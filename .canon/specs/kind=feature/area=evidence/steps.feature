Feature: evidence knows the steps it was recorded for
  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.01
  Scenario: A new title, description, tag or layout leaves the evidence of a scenario valid
    Given a scenario with evidence, whose record holds a digest of its steps
    When its title, description, tags, indentation, line ends and table alignment change
    Then canon gate check reports no stale-evidence

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.02
  Scenario: A changed step, Background, table or example is stale-evidence that a new review does not clear
    Given a reviewed scenario with evidence
    When its steps change and another session reviews it again
    Then canon gate check reports stale-evidence with reason steps_changed, naming the scenario, the time of the evidence and canon evidence add
    And canon subjects move to shipped is refused, with --override-reason too

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.03
  Scenario: Evidence of the new steps ships without another review
    Given a scenario whose changed steps were reviewed again
    When evidence with the same verdict is added
    Then canon subjects move to shipped succeeds

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.04
  Scenario: Steps set back to what they were make the evidence hold again
    Given a scenario whose changed step made its evidence stale
    When the step is set back
    Then canon gate check reports no stale-evidence

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.05
  Scenario: staleness.mode off does not switch off evidence of other steps
    Given staleness.mode off and a scenario with evidence
    When a step of it changes
    Then canon gate check reports stale-evidence

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.06
  Scenario: Evidence recorded without a digest is judged as before
    Given evidence that holds no digest of its steps
    When a step of its scenario changes
    Then canon gate check reports no stale-evidence

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.07
  Scenario: Evidence about a named commit holds the steps of that commit
    Given a step changed since the last commit
    When evidence is added with --rev naming that commit
    Then canon gate check reports stale-evidence until the step is as the commit has it

  # canon: {"schema":1,"at":"2026-12-27T01:00:00Z","actor":{"agent_id":"impl-seen-evidence","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.08
  Scenario: status names the evidence to record and not the ship command
    Given a verifying subject whose scenario has a changed step
    When canon status runs
    Then the next step is canon evidence add of that scenario
    And no next step moves the subject to shipped

  # canon: {"schema":1,"at":"2026-12-27T02:10:09Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.09
  Scenario: Only a scenario spec_coverage requires evidence of turns canon gate check red
    Given evidence of a scenario whose step changed since
    When spec_coverage.scope leaves out the status of its subject, or exclude_lanes names its lane
    Then canon gate check reports no stale-evidence and the ship guard still refuses

  # canon: {"schema":1,"at":"2026-12-27T02:10:10Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.10
  Scenario: Evidence about a commit that has no readable text of the scenario is of the text as it stands
    Given a commit from before the scenario was written, and one whose .feature file is not UTF-8
    When canon evidence add or add-all names the commit with --rev
    Then the evidence is recorded and canon gate check reports no stale-evidence
    And a step changed after that makes it stale-evidence

  # canon: {"schema":1,"at":"2026-12-27T04:20:00Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @lane:behavior
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F2
  @evidence.steps.11
  Scenario: A canon server takes the steps from its records and not from a copy left in the product's commit
    Given a product commit that still holds an older text of the scenario
    When evidence is added on the server with --rev naming that commit
    Then canon gate check reports no stale-evidence
