Feature: workflow diff-gate
  # canon: {"schema":1,"at":"2026-12-19T07:18:43Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:18:43Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F4
  @workflow.diff-gate.01
  Scenario: Diff-scoped gate check and conditional brief refs pass when matching rules are satisfied
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:19:49Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F4
  @workflow.diff-gate.02
  Scenario: Diff-scoped gate check and conditional brief refs fail closed on missing workflows, invalid diff ranges, or missing brief refs
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:58:32Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F1
  @workflow.diff-gate.03
  Scenario: One waiver or one change with every step answers a trigger for the whole pull request, and the passing answer names the waiver
    Given two changes on one branch, one that edits a file a trigger covers and one that does not
    When a permitted role waives the trigger on one of them, or one of them records every required step
    Then gate check --diff is clean and asks the other change nothing
    And the passing answer names the trigger, the waiving change, its role and its rationale

  # canon: {"schema":1,"at":"2026-12-23T13:58:33Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F1
  @workflow.diff-gate.04
  Scenario: A trigger with no answer, or with its steps split between two changes, is reported
    Given two changes in a pull request that edits a file a trigger covers
    When neither answers it, or each records only part of the required steps
    Then gate check --diff reports the open steps of each and says one change answering is enough

  # canon: {"schema":1,"at":"2026-12-23T13:58:33Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F1
  @workflow.diff-gate.05
  Scenario: An answer older than the pull request releases no other change, and a change that lists the file answers for itself
    Given a waiver recorded before the pull request on one change
    When the pull request carries it with a new change that edits a covered file, or a change whose brief lists the file joins an answered pull request
    Then the check fails and names the change that has not answered

  # canon: {"schema":1,"at":"2026-12-23T13:58:33Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F2
  @workflow.diff-gate.06
  Scenario: A change that started nothing and lists no required file owes nothing once another change answered
    Given a repository that requires workflows and a change with no workflow record and no listed file
    When another change of the pull request answers the trigger
    Then the check is clean

  # canon: {"schema":1,"at":"2026-12-23T13:58:33Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F2
  @workflow.diff-gate.07
  Scenario: A change's own started and unfinished workflow is still reported after another change answered
    Given a change with a started and unfinished workflow of its own
    When another change of the pull request answers the trigger
    Then its own open steps are still reported and the answered requirement is not

  # canon: {"schema":1,"at":"2026-12-23T13:58:33Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F3
  @workflow.diff-gate.08
  Scenario: A merge of the default branch into the pull request adds no report
    Given a pull request branch that merged the default branch after other changes landed there
    When gate check --diff runs from the start the pull request was opened at
    Then nothing the merge brought in is reported or counted

  # canon: {"schema":1,"at":"2026-12-23T13:58:34Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F3
  @workflow.diff-gate.09
  Scenario: A finished change is not asked again, and a trigger only finished changes could answer is reported once
    Given a change finished on the default branch whose brief the pull request edits
    When the pull request edits a covered file
    Then the finished change is not asked again
    And a trigger no other change can answer is reported once, naming the finished change

  # canon: {"schema":1,"at":"2026-12-23T13:58:34Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F3
  @workflow.diff-gate.10
  Scenario: With an origin and no recorded default branch one waiver covers no other change
    Given a clone with an origin that records no default branch
    When one of two changes waives the trigger
    Then the other change is still asked and the report gives the command that records the branch

  # canon: {"schema":1,"at":"2026-12-23T13:58:34Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-2-workflow-demands.F4
  @workflow.diff-gate.11
  Scenario: A new change under the shipped subject, or the reopened subject, gives a clean check
    Given a change of a shipped subject left out of the pull request
    When a new change under the subject, or the reopened subject, records the waiver
    Then the check is clean

  # canon: {"schema":1,"at":"2026-12-23T13:58:34Z","actor":{"agent_id":"canon-owner-per-soo","role":"implementer"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-2-workflow-demands.F4
  @workflow.diff-gate.12
  Scenario: A waiver on a change of a shipped subject leaves the trigger reported and the report names the change
    Given a change of a shipped subject
    When the pull request carries its waiver
    Then the trigger stays reported and the report names the change, its subject and the two ways forward
