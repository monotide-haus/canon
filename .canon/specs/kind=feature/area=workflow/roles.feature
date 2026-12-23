Feature: workflow roles
  # canon: {"schema":1,"at":"2026-12-23T04:25:26Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:25:26Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F1
  @workflow.roles.01
  Scenario: show --effective prints every role rule with the version it comes from
    Given a workflow version with roles and separate, and a child that narrows one rule and adds a group
    When the versions are locked and checked and canon workflows show <child> --effective runs
    Then the JSON lists every rule and group with the version that defines it, and the text form names that version beside the rules

  # canon: {"schema":1,"at":"2026-12-23T04:25:27Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F1
  @workflow.roles.02
  Scenario: workflows check refuses a malformed role rule at its place in the file
    Given versions with an unknown role name or canon role, an empty rule or list, a bad expression, a one-role group, a repeated or unknown group member, or a child whose allowed canon roles share none with its parent
    When canon workflows check runs
    Then it fails with WORKFLOW_CHECK_FAILED, pointing at the malformed entry

  # canon: {"schema":1,"at":"2026-12-23T04:25:28Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F1
  @workflow.roles.03
  Scenario: A child cannot add a name to a role list that holds a ruled role
    Given a child version whose override adds or renames a role on a step or its verification that holds a ruled role
    When canon workflows check runs
    Then it fails, pointing at that list
    And an override that only takes names off passes

  # canon: {"schema":1,"at":"2026-12-23T04:25:29Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F1
  @workflow.roles.04
  Scenario: Removing a step and adding it again does not loosen its rule
    Given a child that removes a step and adds it again with another role or with none, in one version or across two
    When canon workflows check runs
    Then it fails, pointing at the added step
    And adding it again with a role the parent step listed passes

  # canon: {"schema":1,"at":"2026-12-23T04:25:31Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.05
  Scenario: A coordinator cannot record the implementer's step
    Given a locked version that says only the implementer canon role may write the implementer workflow role
    When a caller declared as orchestrator runs canon workflows done as implementer, with or without --dry-run
    Then it exits 2 with WORKFLOW_ROLE_DENIED, reason WORKFLOW_WRITER_MISMATCH, naming the rule, its version and the declaration
    And the hint gives the implementer's command keeping the evidence, and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T04:25:32Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.06
  Scenario: Writers that fit the rules record a step and its verification
    Given a locked version with role rules
    When fitting writers record done and verify, after a dry run of the first write
    Then every write succeeds, the dry run writes nothing and canon gate check reports no role violation

  # canon: {"schema":1,"at":"2026-12-23T04:25:33Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.07
  Scenario: A verifier outside the actor pattern is refused
    Given a recorded step whose verifying role must match an actor pattern
    When an actor that does not match it as a whole id runs canon workflows verify
    Then it is refused naming the pattern, the suggested command keeps the result, and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T04:25:34Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.08
  Scenario: One actor or session cannot hold two separated roles
    Given a coordinator declared as implementer who recorded the build step, not yet verified, under rules that separate implementer from owner
    When the same actor or the same session records an owner's step
    Then it is refused with WORKFLOW_ROLE_SEPARATION naming the earlier event, the version, the actor and the session
    And another actor and session records it

  # canon: {"schema":1,"at":"2026-12-23T04:25:34Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.09
  Scenario: A child version that leaves out its parent's rule still refuses
    Given a child version that does not repeat the rules of the version it extends
    When a caller the parent rule excludes records a step under the child
    Then it is refused naming the parent version, the suggested command names the child, and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T04:25:35Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.10
  Scenario: Replaced and reopened records hold no role
    Given a coordinator whose own earlier record of a step is replaced by one of its writes and reopened by another
    When it records again in the other separated role
    Then both writes succeed, the second names the step it reopens, and canon gate check reports no separation violation

  # canon: {"schema":1,"at":"2026-12-23T04:25:35Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.11
  Scenario: Under verify mode all every role's current pass counts
    Given a step that two separated roles must both verify
    When one actor verifies as the first and then as the second, from another session
    Then the second is refused naming the first event
    And once another actor's pass replaces the first, the second is accepted and the step is done

  # canon: {"schema":1,"at":"2026-12-23T04:25:36Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F3
  @workflow.roles.12
  Scenario: Recording one side again removes a separation conflict
    Given one actor that recorded both roles under a version without rules, so canon gate check is silent
    When another writer records under a version that separates them
    Then the write succeeds and names the conflict with its command, and canon gate check reports it with both events, the command, the actor and the session
    And after another actor records the later step again the conflict is gone

  # canon: {"schema":1,"at":"2026-12-23T04:25:36Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F3
  @workflow.roles.13
  Scenario: A conflict with a verification asks for the verification again
    Given one actor that both recorded and verified a step in two roles that a later write separates
    When that write reports the conflict
    Then it asks to record the verification again, keeping its result, and reopens nothing
    And after another writer verifies, canon gate check reports no separation violation

  # canon: {"schema":1,"at":"2026-12-23T04:25:37Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F3
  @workflow.roles.14
  Scenario: The gate reports a stored record that breaks a rule, but not for deferred or dropped changes
    Given a stored done event whose writer does not fit the rule of its version
    When canon gate check runs
    Then it reports one violation naming the event, the version and the replacing command, and recording the step again removes it
    And once the change is deferred or dropped it is not reported

  # canon: {"schema":1,"at":"2026-12-23T04:25:38Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F3
  @workflow.roles.15
  Scenario: A record that breaks a role rule blocks the move to shipped
    Given a verifying subject with every step settled, one of them by a writer the rule excludes
    When the subject is moved to shipped
    Then the move exits 2 naming WORKFLOW_WRITER_MISMATCH and the event
    And after a permitted writer records the step again, and the steps it reopens are redone, the subject ships

  # canon: {"schema":1,"at":"2026-12-23T04:25:38Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.16
  Scenario: A change with no record under a ruled version behaves as before
    Given a repository holding a ruled version and a plain one
    When one actor records both roles under the plain version, twice over
    Then each write reports only the event and the step, workflows status lists only the plain version and canon gate check reports nothing

  # canon: {"schema":1,"at":"2026-12-23T04:25:39Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-role-binding.F2
  @workflow.roles.17
  Scenario: The suggested command of a refused write keeps its handoff
    Given a step that receives a handoff, so the refused write carries --from
    When a writer the rule excludes records it
    Then the suggested command keeps --from with the same event
    And a permitted writer records the step with it
