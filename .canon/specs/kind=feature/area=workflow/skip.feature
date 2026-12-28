Feature: workflow skip
  # canon: {"schema":1,"at":"2026-12-16T18:48:43Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:48:43Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F5
  @workflow.skip.01
  Scenario: A skippable step is skipped with its rationale
    Given a change whose skippable step's required steps are done
    When canon workflows skip runs with a rationale
    Then the event carries the rationale and the step shows skipped
    And the next step can be recorded done

  # canon: {"schema":1,"at":"2026-12-16T18:48:54Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F5
  @workflow.skip.02
  Scenario: A skip of a selected non-skippable step is refused, and an empty rationale is INPUT_INVALID
    Given a change whose next step is not skippable
    When canon workflows skip names it, or names a skippable step with a blank rationale
    Then the first is refused with WORKFLOW_STEP_CONFLICT reason WORKFLOW_STEP_NOT_SKIPPABLE and the second with INPUT_INVALID
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:49:08Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F5
  @workflow.skip.03
  Scenario: A done without required evidence, or with evidence that does not fit path, command, review or record, is refused
    Given steps whose evidence kinds are path, command, review and record, each required
    When canon workflows done runs without evidence, or with a path outside the tree, a blank command, a review that is no ULID or a record that is no id
    Then each is refused with WORKFLOW_EVIDENCE_INVALID reason WORKFLOW_EVIDENCE_PATTERN and nothing is written
    And a fitting value of each kind is accepted

  # canon: {"schema":1,"at":"2026-12-16T18:49:19Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F5
  @workflow.skip.04
  Scenario: A kind declared in canon.yaml workflows.patterns accepts a matching value and refuses another
    Given a step of kind ticket and canon.yaml declaring the ticket pattern under workflows.patterns
    When canon workflows done runs with a value that does not match and with one that does
    Then the first is refused with WORKFLOW_EVIDENCE_INVALID reason WORKFLOW_EVIDENCE_PATTERN
    And the second is accepted

  # canon: {"schema":1,"at":"2026-12-28T17:47:13Z","actor":{"agent_id":"workflow-files","session_id":"workflow-files-1"}}
  @subject:workflows
  @lane:behavior
  @case:failure
  @flow:canon-0-72-workflow-files.F2
  @workflow.skip.05
  Scenario: A step somebody else must verify and anyone may skip is warned of
    Given a workflow with steps that are skippable and have an independent verify, one of them locked
    When canon workflows check runs
    Then it warns WORKFLOW_SKIP_UNCHECKED once for each such step, naming the step, skippable: false and notNeededWhen
    And its exit status and the lock state of every version are as they are without the warning

  # canon: {"schema":1,"at":"2026-12-28T17:47:13Z","actor":{"agent_id":"workflow-files","session_id":"workflow-files-1"}}
  @subject:workflows
  @lane:behavior
  @case:edge
  @flow:canon-0-72-workflow-files.F2
  @workflow.skip.06
  Scenario: A step that cannot be skipped by hand, or has no independent verification, is not warned of
    Given steps that are not skippable, have no verify, or whose verify is not independent, beside one that is skippable and independently verified
    When canon workflows check runs
    Then it warns WORKFLOW_SKIP_UNCHECKED of that one alone
