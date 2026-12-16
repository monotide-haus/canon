Feature: workflow define
  # canon: {"schema":1,"at":"2026-12-16T18:42:38Z","actor":{"agent_id":"canon-implementer-wf"}}

  # canon: {"schema":1,"at":"2026-12-16T18:42:38Z","actor":{"agent_id":"canon-implementer-wf"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.01
  Scenario: A well-formed locked workflow passes workflows check with its counts, and a repository without workflows.root is not configured
    Given a repository whose canon.yaml sets workflows.root and holds one valid, locked workflow version
    When canon workflows check runs
    Then it exits 0 with one workflow, its step count and no problem
    And in a repository without workflows.root it says workflows are not configured and exits 0

  # canon: {"schema":1,"at":"2026-12-16T18:43:04Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.02
  Scenario: A schema violation or an unknown field fails workflows check with WORKFLOW_CHECK_FAILED and its file and pointer
    Given a workflow file with a field the schema does not know, or a schema value it does not allow
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED
    And the problem names the file and the JSON Pointer of the field itself, such as /steps/0/owner for an unknown key of the first step

  # canon: {"schema":1,"at":"2026-12-16T18:43:24Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.03
  Scenario: An id or version that does not match its path fails workflows check
    Given a workflow file whose id is not its directory name, or whose version is not its file name
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming /id or /version of that file

  # canon: {"schema":1,"at":"2026-12-16T18:43:43Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.04
  Scenario: A duplicate step id fails workflows check
    Given a workflow with two steps of one id
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming the second step's id

  # canon: {"schema":1,"at":"2026-12-16T18:44:03Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.05
  Scenario: A next or requires naming no step fails workflows check
    Given a workflow whose next or requires names a step it does not have
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming that step's next or requires

  # canon: {"schema":1,"at":"2026-12-16T18:44:23Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.06
  Scenario: A step whose next names itself fails workflows check
    Given a workflow with a step whose next names itself
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming that step's next

  # canon: {"schema":1,"at":"2026-12-16T18:44:42Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.07
  Scenario: A step not reachable from the first step fails workflows check
    Given a workflow with a step no next path from the first step reaches
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming that step

  # canon: {"schema":1,"at":"2026-12-16T18:45:02Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.08
  Scenario: A step from which no terminal step is reachable fails workflows check
    Given a workflow whose steps loop back and none leads to a terminal step
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming the next of each step that reaches no terminal step

  # canon: {"schema":1,"at":"2026-12-16T18:45:22Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.09
  Scenario: An evidence kind with no pattern in canon.yaml fails workflows check
    Given a workflow step whose evidence kind is not canon's and that workflows.patterns does not declare
    When canon workflows check runs
    Then it exits 1 with WORKFLOW_CHECK_FAILED naming the step's evidence kind
    And with the kind declared under workflows.patterns the same file passes

  # canon: {"schema":1,"at":"2026-12-16T18:45:43Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-58-workflow-step.F1
  @workflow.define.10
  Scenario: canon schema workflow and scale print the committed schemas the reference page is generated from
    Given the workflow/1 and scale/1 schemas committed in crates/canon-model/schemas
    When canon schema workflow --json and canon schema scale --json run
    Then each prints the committed schema unchanged
    And the canon-workflows skills reference page carries the tables generated from the same schemas
