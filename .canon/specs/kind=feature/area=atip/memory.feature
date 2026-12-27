Feature: atip memory
  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-remembered-plan.F1
  @atip.memory.01
  Scenario: A preview in a session prints a commit step without a digest
    Given a session that names itself
    When it previews a destructive command
    Then the printed commit step names no digest and the answer still carries it

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-remembered-plan.F1
  @atip.memory.02
  Scenario: Without a session or on a canon server the step keeps the digest
    Given no session, or a run a canon server makes
    When a destructive command is previewed
    Then the printed commit step keeps the digest and a commit without it is refused

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-remembered-plan.F2
  @atip.memory.03
  Scenario: Commit alone carries out the plan the session was shown
    Given a session that previewed a plan
    When it runs the same command with --commit alone
    Then the plan is carried out and the answer says it was committed

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-remembered-plan.F2
  @atip.memory.04
  Scenario: A preview is committed once
    Given a plan already committed from its preview
    When the session commits with --commit alone again
    Then the call is refused and nothing changes

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-remembered-plan.F3
  @atip.memory.05
  Scenario: A new preview after a stale plan commits
    Given a commit refused because what the plan read changed
    When the session previews again and commits with --commit alone
    Then the new plan is carried out

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-remembered-plan.F3
  @atip.memory.06
  Scenario: Another session's preview does not renew a stale plan
    Given a plan shown to one session, content that changed, and a preview by another session
    When the first session commits with --commit alone
    Then it is refused as stale at /commit and nothing changes

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-63-remembered-plan.F4
  @atip.memory.07
  Scenario: Words added at the commit get the finished call
    Given a decision previewed without its words
    When the session commits it with the words and no digest
    Then it is refused with the finished call carrying the shown digest, which runs and uses up the note

  # canon: {"schema":1,"at":"2026-12-23T18:23:57Z","actor":{"agent_id":"machine-digests","session_id":"01a2a367-449b-74dc-82cc-2b14299dfbf1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-63-remembered-plan.F4
  @atip.memory.08
  Scenario: A session shown nothing gets no digest
    Given one session's preview
    When another session commits with --commit alone
    Then it is refused without a digest, and a commit with its digest given still runs
