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
    Given a step that receives a handoff, in a change that follows the handing workflow
    When its first done in the change has no --from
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

  # canon: {"schema":1,"at":"2026-12-23T13:58:35Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F6
  @workflow.handoff.06
  Scenario: A receiving step on a change outside every handing workflow is recorded without --from
    Given a step that another workflow hands to, and a change with no record of that other workflow
    When its first done in the change has no --from
    Then it is accepted

  # canon: {"schema":1,"at":"2026-12-23T13:58:35Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F6
  @workflow.handoff.07
  Scenario: A receiving step on a change that follows a handing workflow is refused without --from or with a wrong one
    Given a change that follows a workflow handing to a step
    When the step's first done has no --from, or names an outdated or wrong handover
    Then it is refused and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T13:58:35Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F7
  @workflow.handoff.08
  Scenario: A waived handing workflow asks for no --from and for none of its steps
    Given a waived trigger whose workflow hands to a step, also when two followed workflows hand to each other
    When the receiving step is recorded without --from
    Then it is accepted and gate check asks no step of the waived workflow

  # canon: {"schema":1,"at":"2026-12-23T13:58:35Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F7
  @workflow.handoff.09
  Scenario: A waiver discards no recorded step, and a scale level that also asks for the workflow keeps --from required
    Given a change that recorded the handing step before the waiver
    When the trigger is waived and the check runs
    Then the workflow's open steps stay reported with the reason
    And a scale level that also asks for the workflow keeps --from required
