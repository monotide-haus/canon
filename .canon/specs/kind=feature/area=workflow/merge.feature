Feature: workflow merge
  # canon: {"schema":1,"at":"2026-12-23T17:52:24Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}

  # canon: {"schema":1,"at":"2026-12-23T17:52:24Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-1-workflow-seq.F1
  @workflow.merge.01
  Scenario: Two clones that each record a step read the same status after a merge
    Given two clones of a change
    When each records a different step under the same number and they merge
    Then both show the same status and canon gate check says nothing about the number

  # canon: {"schema":1,"at":"2026-12-23T17:52:24Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-1-workflow-seq.F1
  @workflow.merge.02
  Scenario: A done and a skip of one step with one number leave the step done
    Given one clone that records a step done and another that skips it under the same number
    When they merge, the skip written later
    Then the step is done

  # canon: {"schema":1,"at":"2026-12-23T17:52:24Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-1-workflow-seq.F2
  @workflow.merge.03
  Scenario: A step recorded done in two clones is named with the call that records the other
    Given two clones that record one step done under the same number
    When they merge and canon workflows status and canon gate check run
    Then status names both events and the call that records the one that does not count, and the gate passes with an advisory

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-1-workflow-seq.F2
  @workflow.merge.04
  Scenario: Events of different steps with one number are named by nobody
    Given one clone that records a later step and another that records an earlier step again, under the same number
    When they merge and canon workflows status runs
    Then neither event is named and the later step is reopened

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-1-workflow-seq.F3
  @workflow.merge.05
  Scenario: A verification counts for the done its writer read and for no other
    Given a clone that records a step done and verifies it, and another that records the same step done later
    When they merge
    Then the step awaits verification and status names the verification with the call that verifies again

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-1-workflow-seq.F3
  @workflow.merge.06
  Scenario: A verification that names no done counts as it did
    Given a passing verification recorded before verifications named their done
    When canon workflows status runs
    Then the step is done

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-63-1-workflow-seq.F4
  @workflow.merge.07
  Scenario: The gate judges no done that a new round reopened
    Given a done whose artifact changed since, which fails canon gate check
    When a new round of an earlier step reopens it
    Then canon gate check raises nothing about it

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-1-workflow-seq.F4
  @workflow.merge.08
  Scenario: A counted verification by the writer of its done still fails the gate
    Given a counted verification from the actor and session of its done
    When canon gate check runs
    Then the gate fails with WORKFLOW_SELF_VERIFY

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-63-1-workflow-seq.F1
  @workflow.merge.09
  Scenario: A fail and a pass of one done with one number reopen the step in either order
    Given two clones that verify one done under the same number, one passing and one failing
    When they merge, whichever was written first
    Then the step is reopened

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-63-1-workflow-seq.F2
  @workflow.merge.10
  Scenario: Two dependent steps done again with one number are named
    Given one clone that records an earlier step again and another that records a later step again, under the same number
    When they merge and canon workflows status runs
    Then status names both events, since the time written decides which was read first

  # canon: {"schema":1,"at":"2026-12-23T17:52:25Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-63-1-workflow-seq.F2
  @workflow.merge.11
  Scenario: Of two scale judgements with one number the heavier level counts
    Given two clones that judge one change under the same number, the heavier level written first
    When they merge and canon workflows status runs
    Then the heavier level counts and both judgements are named
