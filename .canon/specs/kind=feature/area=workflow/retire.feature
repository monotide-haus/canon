Feature: workflow retire
  # canon: {"schema":1,"at":"2026-12-23T04:45:44Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:45:44Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.01
  Scenario: A previewed retirement records one event per change
    Given two changes with steps recorded under delivery@1.3.0
    When canon workflows retire names them for delivery@1.4.0, then commits with the plan digest, a rationale and an approver
    Then the preview lists each change with its open old steps and writes nothing
    And the commit records one retire event per change with the successor, rationale, approver, session and time, and changes no earlier record

  # canon: {"schema":1,"at":"2026-12-23T04:45:45Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.02
  Scenario: A successor that is not a newer version of the same id is refused
    Given a change that follows delivery@1.3.0
    When retire names the same version, an older one or another workflow as successor
    Then each is refused with WORKFLOW_RETIRE_CONFLICT reason WORKFLOW_RETIRE_NOT_NEWER and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:45Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.03
  Scenario: A change that does not follow the version, or retired it, refuses the whole call
    Given two changes, only the first of which follows delivery@1.3.0
    When both are retired in one call, previewed or committed
    Then it is refused with WORKFLOW_RETIRE_NOT_FOLLOWED naming the second, and nothing is written
    And retiring a change a second time is refused the same way

  # canon: {"schema":1,"at":"2026-12-23T04:45:46Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.04
  Scenario: A version the scale level always follows cannot be retired
    Given a change judged to a level that always follows delivery@1.3.0
    When it is retired
    Then it is refused with WORKFLOW_RETIRE_STILL_REQUIRED naming the level and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.05
  Scenario: A version an unwaived trigger requires cannot be retired
    Given a change whose brief touches paths of an unwaived trigger that requires delivery@1.3.0
    When it is retired
    Then it is refused with WORKFLOW_RETIRE_STILL_REQUIRED naming the trigger and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.06
  Scenario: The brief's workflow tag holds the version until a new approval changes it
    Given an approved brief tagged workflow delivery@1.3.0
    When the change is retired, then its tag is changed to 1.4.0, the brief approved again and the retirement repeated
    Then the first call is refused with WORKFLOW_RETIRE_STILL_REQUIRED naming the tag
    And the second succeeds and the gate asks for the 1.4.0 steps alone

  # canon: {"schema":1,"at":"2026-12-23T04:45:48Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.07
  Scenario: An unknown, unlocked or changed successor is refused as elsewhere
    Given a successor that does not exist, one not locked, and one edited after its lock
    When retire names each
    Then they are refused with WORKFLOW_NOT_FOUND, WORKFLOW_LOCK_REQUIRED and WORKFLOW_LOCK_CONFLICT and write nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:48Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.08
  Scenario: An agent role retires only with a person's relayed answer
    Given a previewed retirement
    When an implementer commits it naming an approver, without and then with the relay options
    Then the first is refused with ACTOR_DENIED and writes nothing
    And the second records the approver, the relay and the relaying actor

  # canon: {"schema":1,"at":"2026-12-23T04:45:49Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.09
  Scenario: A blank or missing rationale is refused
    Given a previewed retirement
    When it is committed with a blank rationale or none
    Then each is refused with INPUT_INVALID and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:50Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.10
  Scenario: A stale plan digest records nothing
    Given a previewed retirement and then another old-version step recorded
    When the old digest is committed
    Then it is refused with WORKFLOW_RETIRE_CONFLICT reason PLAN_STALE and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:51Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F2
  @workflow.retire.11
  Scenario: After retiring, the gate asks only for the newer version and status shows the retirement
    Given a change with open steps under both versions
    When it is retired and canon gate check and canon workflows status run
    Then the gate asks for no 1.3.0 step and only the open 1.4.0 step, and is clean once that is done
    And status shows the retirement with successor, rationale, approver, actor and session, and the old events remain

  # canon: {"schema":1,"at":"2026-12-23T04:45:53Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F2
  @workflow.retire.12
  Scenario: Judging the change to a level that names the old version brings its steps back
    Given a retired version
    When the change is judged again to a level that always follows it
    Then the gate asks for its open steps again, status marks it as asked again, and its steps can be recorded

  # canon: {"schema":1,"at":"2026-12-23T04:45:54Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F3
  @workflow.retire.13
  Scenario: Nothing is recorded under a retired version
    Given a change that retired delivery@1.3.0
    When done, skip, verify, a tagged finding and a tagged review name it
    Then each is refused with WORKFLOW_RETIRE_CONFLICT reason WORKFLOW_RETIRED and writes nothing
    And done, a finding and a review tagged with 1.4.0 succeed

  # canon: {"schema":1,"at":"2026-12-23T04:45:55Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F3
  @workflow.retire.14
  Scenario: Old-version records merged from another branch do not revive it
    Given an old-version step recorded on another branch while this one retired the version
    When the branches are merged
    Then the record is kept and the gate asks for the 1.4.0 steps alone

  # canon: {"schema":1,"at":"2026-12-23T04:45:56Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F4
  @workflow.retire.15
  Scenario: A delegated role retires and each event names the delegation
    Given an approved policy with a workflow-retire entry beside a brief-approve entry of the same role
    When the orchestrator commits a retirement of two changes with --delegated
    Then each event names the owner, role, actor, policy digest and session

  # canon: {"schema":1,"at":"2026-12-23T04:45:57Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F4
  @workflow.retire.16
  Scenario: An unmet delegation records nothing
    Given no entry for the act, another role, an actor or session that recorded the old work, a change outside the entry's scope, or an unapproved policy
    When a delegated retirement is committed
    Then each is refused with DELEGATION_REQUIRED, reason NO_GRANT, SELF_APPROVAL, SCOPE_KINDS or POLICY_UNAPPROVED by its cause, and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:45:58Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F4
  @workflow.retire.17
  Scenario: A clean-plan-review condition gives retiring no authority
    Given a workflow-retire entry that requires clean-plan-review
    When canon status, canon policy approve and a delegated retirement run
    Then status warns DELEGATION_INVALID, approve is refused with CONFIG_INVALID reason POLICY, and the retirement with NO_GRANT

  # canon: {"schema":1,"at":"2026-12-23T04:45:58Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.18
  Scenario: A change of a shipped subject retires an old version
    Given a change whose steps under delivery@1.3.0 are done and whose subject is shipped
    When it is previewed and retired for delivery@1.4.0
    Then the retirement is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:45:59Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F1
  @workflow.retire.19
  Scenario: A tag edited but not approved does not release the version
    Given an approved brief tagged delivery@1.3.0
    When the tag is changed to 1.4.0 or removed without a new approval, and the change is retired
    Then each is refused with WORKFLOW_RETIRE_STILL_REQUIRED and writes nothing
    And after the edit to 1.4.0 the message names the version as approved

  # canon: {"schema":1,"at":"2026-12-23T06:18:31Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-workflow-retire.F2
  @workflow.retire.20
  Scenario: The records of a retired version hold no role under the newer version's rules
    Given a change where one writer recorded both roles under a version without rules
    And a newer version that keeps the two roles apart
    When that writer records a role of the newer version before the older one is retired
    Then the call is refused with WORKFLOW_ROLE_SEPARATION
    When the older version is retired, another writer has recorded one role and that writer records the other
    Then the call succeeds and canon gate check --change reports nothing for the change
    And a writer who holds one of the roles under the newer version is still refused the other

  # canon: {"schema":1,"at":"2026-12-23T15:37:21Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-review-leftovers.F1
  @workflow.retire.21
  Scenario: A record refused for a retired version that a trigger requires names touches and the waiver
    Given a change that retired delivery@1.3.0 in a repository whose trigger requires that version
    When a step is recorded under the retired version
    Then it is refused with WORKFLOW_RETIRE_CONFLICT reason WORKFLOW_RETIRED
    And the message names the brief's touches and the waiver of the trigger

  # canon: {"schema":1,"at":"2026-12-23T15:37:21Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-review-leftovers.F1
  @workflow.retire.22
  Scenario: A retired version that no trigger requires is refused as before
    Given a change that retired a version no trigger requires
    When a step is recorded under the retired version
    Then it is refused with WORKFLOW_RETIRED and names the successor
    And nothing is written
