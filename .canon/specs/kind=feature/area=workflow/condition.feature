Feature: workflow condition
  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-2-workflow-conditions.F1
  @workflow.condition.01
  Scenario: A step done in place of others settles them with nothing to record
    Given a workflow whose screen steps name a step that replaces them
    When that step is recorded done
    Then the replaced steps show not needed, the check asks none of them and no other event is written

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-2-workflow-conditions.F1
  @workflow.condition.02
  Scenario: Both paths recorded ask the whole path
    Given a change that records one step of each path, in either order
    When canon gate check --change runs
    Then the second done warns and every step of the replaced path is asked

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-2-workflow-conditions.F2
  @workflow.condition.03
  Scenario: A step every receipt leaves out is asked again when the redone review says otherwise
    Given a step conditional on a key of an earlier step that two roles verify with receipts
    When both receipts hold the value, and later the step is done again with a differing receipt
    Then it is not needed, then needed again

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-2-workflow-conditions.F2
  @workflow.condition.04
  Scenario: A differing receipt refuses the skip and the check asks for the step
    Given one receipt of two holding another value
    When its skip is recorded
    Then the skip is refused naming that event and nothing is written, and a skip written while a step was not needed settles nothing once it is needed

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-2-workflow-conditions.F3
  @workflow.condition.05
  Scenario: A condition over a step with a role is warned about and passes
    Given a condition that can leave out a step with a role
    When canon workflows check runs
    Then it warns and passes

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-2-workflow-conditions.F3
  @workflow.condition.06
  Scenario: A condition that cannot be answered is reported at its pointer
    Given conditions naming an unknown step, a step with its own condition, a key without a value or a key no receipt must hold
    When canon workflows check runs
    Then each is reported at its pointer

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-2-workflow-conditions.F4
  @workflow.condition.07
  Scenario: Status names the event that decided a step is not needed
    Given a step not needed
    When canon workflows status runs
    Then it names the done that decided it

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-2-workflow-conditions.F4
  @workflow.condition.08
  Scenario: A step not needed is never counted as done
    Given a change that took the path the named step replaces
    When canon workflows status runs
    Then the named step shows not needed, not done, and has no event of its own

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-2-workflow-conditions.F5
  @workflow.condition.09
  Scenario: A waiver for one pull request serves the pull request that adds it
    Given a change with a waiver recorded with --one-pr
    When gate check --diff reads the range that adds it, and then a range that edits none of the files
    Then both pass

  # canon: {"schema":1,"at":"2026-12-23T19:30:00Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-2-workflow-conditions.F5
  @workflow.condition.10
  Scenario: A waiver for one pull request answers no later one that edits those files
    Given a waiver recorded with --one-pr in an earlier pull request
    When a later one edits those files
    Then every step is asked and the report says the waiver covered only its own pull request
