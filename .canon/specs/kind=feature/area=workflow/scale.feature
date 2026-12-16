Feature: workflow scale
  # canon: {"schema":1,"at":"2026-12-16T18:51:08Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:51:08Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.01
  Scenario: A judgement at or above the forced level is recorded and selects its workflows and steps
    Given a scale file with levels and a change
    When canon workflows judge records a level at or above the level its answers force
    Then a judge event with the level and the answers is written
    And workflows status prints the level, the answers and who judged

  # canon: {"schema":1,"at":"2026-12-16T18:51:30Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.02
  Scenario: A judgement below the level its answers force is refused with WORKFLOW_SCALE_TOO_LOW naming the criteria
    Given a scale file whose heavier level is forced by an answer
    When canon workflows judge records a lighter level with that answer
    Then it is refused with WORKFLOW_SCALE_INVALID reason WORKFLOW_SCALE_TOO_LOW naming the criterion
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:51:45Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.03
  Scenario: A judgement that misses a criterion is refused
    Given a scale file with criteria
    When canon workflows judge leaves a criterion unanswered
    Then it is refused naming the missing criterion and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:52:01Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.04
  Scenario: Raising the level makes the steps it newly selects pending
    Given a change judged at a level that does not select a step
    When it is judged again at a level that selects the step
    Then the step is pending and the next step is out of order until it is settled

  # canon: {"schema":1,"at":"2026-12-16T18:52:22Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.05
  Scenario: With required mode and a scale file, a change's first record without a judgement is refused with WORKFLOW_SCALE_REQUIRED
    Given workflows.required true and a scale file
    When a change's first workflow event or tag comes before any judgement
    Then it is refused with WORKFLOW_SCALE_REQUIRED and nothing is written
    And after a judgement the same call is accepted

  # canon: {"schema":1,"at":"2026-12-16T18:52:40Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.06
  Scenario: workflows check refuses a scale file whose criterion changes text or type or whose threshold decreases
    Given a scale file whose criterion changes its text or its answer type between levels, or whose threshold decreases
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming the criterion

  # canon: {"schema":1,"at":"2026-12-16T20:34:43Z","actor":{"agent_id":"canon-implementer-wf"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F8
  @workflow.scale.07
  Scenario: An unlocked or edited scale file is refused by workflows check and workflows judge
    Given a locked scale file that was then edited in place, or a new scale version canon.yaml names before it is locked
    When canon workflows check and canon workflows judge run
    Then the edited file is refused with WORKFLOW_LOCK_CONFLICT reason WORKFLOW_CHANGED and the unlocked one with WORKFLOW_LOCK_REQUIRED reason WORKFLOW_UNLOCKED, exit 2
    And a refused judgement writes nothing, and after canon workflows lock the judgement is accepted
