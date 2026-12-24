Feature: workflow event
  # canon: {"schema":1,"at":"2026-12-16T18:46:37Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:46:37Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.01
  Scenario: workflows done and skip write workflow_event records carrying change, workflow, step, event, actor, session and a per-change sequence
    Given a change and a locked workflow
    When canon workflows done runs for two steps and canon workflows skip for a third
    Then three workflow_event records are written with the change, the workflow, the step, the event, the actor and the session
    And they carry the sequence numbers 1, 2 and 3 and the evidence and rationale given

  # canon: {"schema":1,"at":"2026-12-16T18:46:48Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.02
  Scenario: evidence add, add-all, reviews brief, scenario and change, findings create and close store their --workflow and --step tag, and a tag never settles a step
    Given a change and a locked workflow
    When evidence add, evidence add-all, findings create, findings close, reviews brief and reviews scenario run with --workflow and --step
    Then every record they write carries the workflow and the step
    And no workflow event is written and the step stays pending

  # canon: {"schema":1,"at":"2026-12-16T18:46:58Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.03
  Scenario: An unknown workflow, version or step is refused by each tagged command and each event writer with nothing written
    Given a change and a locked workflow
    When workflows done, skip and verify, evidence add, evidence add-all, findings create, findings close, reviews brief, reviews scenario and reviews change name an unknown version, an unknown workflow or an unknown step
    Then each is refused with exit 2, WORKFLOW_NOT_FOUND reason WORKFLOW_UNKNOWN or WORKFLOW_STEP_NOT_FOUND reason WORKFLOW_STEP_UNKNOWN
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:47:09Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.04
  Scenario: Two events of one change with one sequence number are both read and fail nothing
    Given a change whose first event was recorded in two checkouts
    When both event files are in the ledger and canon gate check runs
    Then the gate passes, naming in an advisory the record that does not count

  # canon: {"schema":1,"at":"2026-12-16T18:47:19Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.05
  Scenario: A brief's workflow and step frontmatter keys are checked by briefs check, and an unknown one is refused
    Given a brief whose frontmatter names workflow and step
    When canon briefs check runs with an unknown step, an unknown version and a defined step
    Then the unknown step is refused with WORKFLOW_STEP_NOT_FOUND and the unknown version with WORKFLOW_NOT_FOUND
    And the defined step passes

  # canon: {"schema":1,"at":"2026-12-16T18:47:30Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F3
  @workflow.event.06
  Scenario: status, subjects get and workflows status print a change's events and tags
    Given an approved change with a done event and a tagged finding
    When canon workflows status, canon status and canon subjects get run
    Then workflows status lists the event and the tag
    And the JSON of status and subjects get carries each step of the workflow with its state, and the event and tag counts

  # canon: {"schema":1,"at":"2026-12-23T13:58:34Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F5
  @workflow.event.07
  Scenario: A waiver or a scale judgement says at once what it will not do
    Given a change of a shipped subject with a recorded step of a required workflow
    When a permitted role waives the trigger or the scale level is judged
    Then the record is written with warnings that say when it counts, that a waiver answers for the whole pull request, and that started workflows stay asked

  # canon: {"schema":1,"at":"2026-12-23T13:58:35Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F5
  @workflow.event.08
  Scenario: A refused waiver writes and warns nothing, and an unshipped change gets no shipped-subject warning
    Given a change of a subject that is not shipped
    When a waiver is refused, or a waiver is recorded
    Then a refused waiver writes and warns nothing, and no shipped-subject warning is given
