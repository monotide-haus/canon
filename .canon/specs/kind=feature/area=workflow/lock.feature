Feature: workflow lock
  # canon: {"schema":1,"at":"2026-12-16T18:45:54Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:45:54Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F2
  @workflow.lock.01
  Scenario: workflows lock appends each unlocked version once, never rewrites a line, and workflows check writes nothing
    Given a repository with one locked workflow version
    When canon workflows lock runs again, and again after a new version file is added
    Then the existing line stays byte for byte and the new version gets one line
    And canon workflows check writes nothing

  # canon: {"schema":1,"at":"2026-12-16T18:46:05Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F2
  @workflow.lock.02
  Scenario: A version with no lock line is refused by workflows check and by every command naming it, with nothing written
    Given a workflow version with no line in .canon/workflows.lock
    When canon workflows check runs, and workflows done and findings create name the version
    Then each is refused with WORKFLOW_LOCK_REQUIRED, reason WORKFLOW_UNLOCKED, exit 2
    And the ledger, the changes and the lock are unchanged

  # canon: {"schema":1,"at":"2026-12-16T18:46:16Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F2
  @workflow.lock.03
  Scenario: A locked version edited in place is refused by workflows check and by every command naming it, naming both digests
    Given a locked workflow version whose file was edited in place
    When canon workflows check runs and workflows done names the version
    Then each is refused with WORKFLOW_LOCK_CONFLICT, reason WORKFLOW_CHANGED, exit 2, naming the locked digest
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:46:26Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F2
  @workflow.lock.04
  Scenario: gate check fails when a record names a version missing from the lock or from the tree
    Given a change with a recorded workflow event
    When the version's lock line is removed, or its file is removed, and canon gate check runs
    Then the gate fails naming the workflow version
