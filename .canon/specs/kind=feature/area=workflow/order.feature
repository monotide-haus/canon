Feature: workflow order
  # canon: {"schema":1,"at":"2026-12-16T18:47:53Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:47:53Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F4
  @workflow.order.01
  Scenario: A done, skip or tag for a step whose required step is pending is refused with WORKFLOW_STEP_OUT_OF_ORDER naming that step
    Given a change whose first step is pending
    When a done of the second step, a skip of the third and a finding tagged with the fourth are recorded
    Then each is refused with WORKFLOW_STEP_CONFLICT reason WORKFLOW_STEP_OUT_OF_ORDER naming the pending step
    And nothing is written until the required steps are settled

  # canon: {"schema":1,"at":"2026-12-16T18:48:16Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F4
  @workflow.order.02
  Scenario: A done of an earlier step after a later one reopens the later steps until they are settled again
    Given a change whose first three steps are settled
    When the first step is recorded done again along the next edge back
    Then workflows status shows the second and third steps reopened
    And a reopened step is pending for requires until it is settled again

  # canon: {"schema":1,"at":"2026-12-16T18:48:32Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-58-workflow-step.F4
  @workflow.order.03
  Scenario: A step the scale level does not select satisfies requires without a skip
    Given a scale level that does not select a step and a change judged at that level
    When the step after it is recorded done without a skip
    Then it is accepted and the unselected step shows not-selected
