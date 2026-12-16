Feature: workflow compose
  # canon: {"schema":1,"at":"2026-12-16T18:50:25Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:50:25Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F7
  @workflow.compose.01
  Scenario: A three-layer extends chain resolves to the expected effective steps in workflows show --effective
    Given an organization workflow, a house workflow that extends it and a role workflow that extends the house's
    When canon workflows show --effective runs for the role workflow
    Then it prints the effective steps in order with the inserted, overridden and removed steps applied
    And canon workflows check passes

  # canon: {"schema":1,"at":"2026-12-16T18:50:36Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F7
  @workflow.compose.02
  Scenario: A cycle of extends fails workflows check with the cycle printed
    Given two workflows that extend each other
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED and prints the cycle

  # canon: {"schema":1,"at":"2026-12-16T18:50:46Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F7
  @workflow.compose.03
  Scenario: A duplicate id without override, an anchor or override naming no step, and a remove of a required step each fail workflows check
    Given workflows that extend another with a duplicate id without override, an anchor or override naming no step, or a remove of a step that is not skippable
    When canon workflows check runs
    Then each exits 1 with WORKFLOW_CHECK_FAILED naming the entry

  # canon: {"schema":1,"at":"2026-12-16T18:50:57Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F7
  @workflow.compose.04
  Scenario: An added step without explicit requires and next in a workflow that extends another fails workflows check
    Given a workflow that extends another and adds a step without requires or next
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming the added step
