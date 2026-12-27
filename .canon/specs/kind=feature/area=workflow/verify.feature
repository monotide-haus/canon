Feature: workflow verify
  # canon: {"schema":1,"at":"2026-12-16T18:52:51Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:52:51Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F9
  @workflow.verify.01
  Scenario: A verification from another session and actor with the verifier role settles the step
    Given a step with an independent verify and a done recorded by its doer
    When another session and actor with the verifier role records a passing verify
    Then the step is done and workflows status names the verification

  # canon: {"schema":1,"at":"2026-12-16T18:53:01Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F9
  @workflow.verify.02
  Scenario: A done or verify whose workflow role is outside the step's list is refused with WORKFLOW_ROLE_MISMATCH
    Given a step that names its doer role and its verifier role
    When workflows done or workflows verify gives a workflow role outside the list, or none
    Then each is refused with WORKFLOW_ROLE_DENIED reason WORKFLOW_ROLE_MISMATCH and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:53:12Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F9
  @workflow.verify.03
  Scenario: A verification from the doer's session or actor is refused with WORKFLOW_SELF_VERIFY
    Given a step with an independent verify recorded done by an actor in a session
    When the same session, or the same actor in another session, records the verify
    Then it is refused with WORKFLOW_ROLE_DENIED reason WORKFLOW_SELF_VERIFY and nothing is written

  # canon: {"schema":1,"at":"2026-12-16T18:53:22Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F9
  @workflow.verify.04
  Scenario: A step with verify stays pending until a passing verification, and a failing one reopens it
    Given a step with verify recorded done
    When no verify, then a failing verify, then a done and a passing verify are recorded
    Then the step awaits verification, is reopened by the failure and is done after the pass
    And the next step is out of order until the step is verified

  # canon: {"schema":1,"at":"2026-12-23T04:45:16Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F6
  @workflow.verify.05
  Scenario: A second verdict of a failed round says nothing more is needed
    Given a step whose first verifier recorded a fail
    When a second verifier records a pass or a fail
    Then it is refused with WORKFLOW_STEP_CONFLICT reason WORKFLOW_STEP_OUT_OF_ORDER, the message saying the round already ended in a fail and nothing more is needed
    And the hint does not ask for the step to be recorded done, and nothing is written

  # canon: {"schema":1,"at":"2026-12-27T18:09:32Z","actor":{"agent_id":"ident-planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-69-session-origin.F1
  @workflow.verify.06
  Scenario: Declared names still pass the independence check and read as declared
    Given a step with an independent verify and no harness variable set
    When one shell records done, then verify under a new actor and a new session
    Then the verify exits 0, both records say their session was declared, and workflows status says so on the step

  # canon: {"schema":1,"at":"2026-12-27T18:09:32Z","actor":{"agent_id":"ident-planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-69-session-origin.F2
  @workflow.verify.07
  Scenario: Workflow status says a session the harness named
    Given a harness variable that names the session
    When done and verify are recorded from two such sessions, one of them also given with --session
    Then both records and workflows status say harness

  # canon: {"schema":1,"at":"2026-12-27T18:09:33Z","actor":{"agent_id":"ident-planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-69-session-origin.F2
  @workflow.verify.08
  Scenario: A record written before reads as unknown and is verified as before
    Given a done recorded before records said how their session was known
    When workflows status reads it and another session verifies it
    Then the step is read and verified as before, its done shows unknown and its record carries no origin
