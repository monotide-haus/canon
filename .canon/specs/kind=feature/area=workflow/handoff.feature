Feature: workflow handoff
  # canon: {"schema":1,"at":"2026-12-16T18:53:33Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:53:33Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F10
  @workflow.handoff.01
  Scenario: The receiving step's first done with the handing step's current done is accepted
    Given a step that hands its output to a step of another workflow and a done of the handing step
    When the receiving step's first done in another change carries --from the handing event
    Then it is accepted and the event records the handing event

  # canon: {"schema":1,"at":"2026-12-16T18:53:44Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F10
  @workflow.handoff.02
  Scenario: A receiving done without --from is refused with WORKFLOW_HANDOFF_MISSING
    Given a step that receives a handoff
    When its first done in a change has no --from
    Then it is refused with WORKFLOW_HANDOFF_REQUIRED reason WORKFLOW_HANDOFF_MISSING and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:53:54Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F10
  @workflow.handoff.03
  Scenario: A --from naming an event of another step is refused with WORKFLOW_HANDOFF_WRONG_SOURCE
    Given a step that receives a handoff
    When its first done names with --from an event of a step that does not hand to it
    Then it is refused with WORKFLOW_HANDOFF_INVALID reason WORKFLOW_HANDOFF_WRONG_SOURCE and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:54:05Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F10
  @workflow.handoff.04
  Scenario: A --from naming a reopened, superseded or failed handing event is refused with WORKFLOW_HANDOFF_STALE
    Given a handing step whose done was later reopened, done again, or failed its verification
    When the receiving step's first done names that earlier event with --from
    Then it is refused with WORKFLOW_HANDOFF_STALE and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:54:16Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F10
  @workflow.handoff.05
  Scenario: workflows check refuses a handsTo to a missing workflow, step or output and a cycle of handsTo edges
    Given workflows whose handsTo names a missing workflow, step or output, or whose handsTo edges form a cycle
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming each
