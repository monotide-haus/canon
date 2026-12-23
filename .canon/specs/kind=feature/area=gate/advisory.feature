Feature: gate advisory
  # canon: {"schema":1,"at":"2026-12-23T05:50:06Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T05:50:06Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F1
  @gate.advisory.01
  Scenario: An approved policy switches advisory mode on
    Given a subject with a missing review, and a policy that declares advisory with an end date 30 days ahead and a reason
    When a person runs canon policy approve, then canon status and canon gate check run
    Then status says the mode is on, until when and why
    And the gate exits 0, saying until when and why, with one warning

  # canon: {"schema":1,"at":"2026-12-23T05:50:07Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F1
  @gate.advisory.02
  Scenario: Without the key, or with it unapproved, changed or under an unreadable approval, everything blocks
    Given a subject with a missing review
    When the gate runs and the subject is moved to shipped with no advisory key, with the key never approved, with the policy edited after its approval, and with an approval file that does not read
    Then the gate exits 1 with the missing review as a violation and no warning, and the move is refused
    And with the key unapproved, changed or unreadable the gate says why the mode is off
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T05:50:07Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F5
  @gate.advisory.03
  Scenario: Past its end date the mode is off by itself
    Given an approved policy whose advisory end date was yesterday, and a subject with a missing review
    When the gate runs, the subject is moved to shipped and canon status runs
    Then the gate exits 1 with the violation and says the mode is off
    And the move is refused and status shows the mode off

  # canon: {"schema":1,"at":"2026-12-23T05:50:08Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F1
  @gate.advisory.04
  Scenario: A malformed advisory section fails the gate check and cannot be approved
    Given an advisory section that is empty, lacks a value, has a blank reason or a text that is no date, or holds an unknown key
    When canon gate check and canon policy approve run
    Then the gate exits 1 naming advisory
    And the approval is refused and no approval is recorded

  # canon: {"schema":1,"at":"2026-12-23T05:50:08Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F1
  @gate.advisory.05
  Scenario: An end date more than 30 days after the approval is not approved and has no effect
    Given a subject with a missing review and a policy whose advisory end date is more than 30 days ahead
    When canon policy approve runs, and the gate runs under an approval file that says it was approved
    Then the approval is refused and the gate exits 1 with the violation
    And a date within 30 days of today but more than 30 days after its approval leaves the mode off too

  # canon: {"schema":1,"at":"2026-12-23T05:50:08Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F1
  @gate.advisory.06
  Scenario: A brief approval never switches the mode on
    Given a policy that newly declares advisory, not yet approved
    When briefs are approved by a person, by a relayed answer, from the dashboard page and by delegation
    Then the first three record the brief approval, say that advisory is held and leave the policy approval unchanged
    And the delegated approval is refused with POLICY_UNAPPROVED, and the mode stays off
    And only canon policy approve switches it on, run by a person or with their relayed answer, not by an agent role without one

  # canon: {"schema":1,"at":"2026-12-23T05:50:09Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.07
  Scenario: A wrong role and self-verification stay refused under the mode
    Given advisory mode on and a workflow step with a role and a verification
    When the step is done under another role, and later verified by the session that did it
    Then they are refused with WORKFLOW_ROLE_MISMATCH and WORKFLOW_SELF_VERIFY
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T05:50:09Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F2
  @gate.advisory.08
  Scenario: A new violation of every class blocks by default
    Given a violation of any failure class that nothing has marked as a process problem
    When the mode decides whether it may only warn
    Then it may not, and it may only once it is marked as a process problem

  # canon: {"schema":1,"at":"2026-12-23T05:50:09Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F2
  @gate.advisory.09
  Scenario: A corrupt record fails the check beside a warned missing review
    Given advisory mode on, a subject with a missing review and a tampered record
    When canon gate check --json runs, and runs again after the record is repaired
    Then it first exits 1 with one violation and one warning for the review, counted apart
    And then exits 0 with no violation and the warning, which carries its class, message and line

  # canon: {"schema":1,"at":"2026-12-23T05:50:10Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F2
  @gate.advisory.10
  Scenario: A check that examined nothing does not pass under the mode
    Given advisory mode on in a repository with nothing to examine
    When canon gate check runs
    Then it exits 1 with UNVERIFIABLE

  # canon: {"schema":1,"at":"2026-12-23T05:50:10Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.11
  Scenario: Evidence for an unapproved brief is written, warns and is marked
    Given a subject whose brief is not approved
    When canon evidence add runs without the mode, then under it, then again
    Then it is first refused with BRIEF_APPROVAL_REQUIRED and nothing is written
    And under the mode it warns that code, and the record says until when, under which policy and past what
    And the repeat is unchanged

  # canon: {"schema":1,"at":"2026-12-23T05:50:10Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.12
  Scenario: A batch marks only the record the mode let through
    Given advisory mode on, one scenario under an unapproved brief and one under none
    When canon evidence add-all records both from one report
    Then both are written with a BRIEF_APPROVAL_REQUIRED warning and none is skipped
    And only the record of the scenario under the brief is marked

  # canon: {"schema":1,"at":"2026-12-23T05:50:11Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.13
  Scenario: An out-of-order step and records without a workflow are written and say so
    Given advisory mode on, a workflow, and a repository that requires a workflow tag on records
    When a step is done before the one it follows, and records are written without a tag
    Then each is written with a warning and marked, and a step done in order is not marked
    And canon briefs check still refuses with WORKFLOW_REQUIRED

  # canon: {"schema":1,"at":"2026-12-23T05:50:11Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.14
  Scenario: A review round past the cap is written and a backward one is refused
    Given advisory mode on and a change at its review round cap
    When a finding and a review of the next round are recorded, then a finding of an earlier round
    Then the first two are written, warn REVIEW_ROUND_CONFLICT and are marked
    And the earlier round is refused and nothing is written
    And the gate reports the rounds past the cap once the mode ends

  # canon: {"schema":1,"at":"2026-12-23T05:50:11Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.15
  Scenario: The last failure scenario of a surface is retired under the mode
    Given a surface with one happy and one failure scenario
    When the failure scenario is retired without the mode, then under it
    Then it is first refused with SCENARIO_CONFLICT
    And under the mode it warns that code and the retirement is marked

  # canon: {"schema":1,"at":"2026-12-23T05:50:12Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.16
  Scenario: A task checked without evidence says so on its line
    Given an open task with no evidence
    When canon tasks done runs without the mode, then under it
    Then it is first refused with TASK_EVIDENCE_REQUIRED and the file is unchanged
    And under the mode the task is checked, warns, and its line says advisory mode and its end date

  # canon: {"schema":1,"at":"2026-12-23T05:50:12Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.17
  Scenario: What an override reason waives is recorded as an override only
    Given advisory mode on, an unapproved brief and a subject with a missing review
    When evidence is added and the subject is shipped, each with --override-reason
    Then the records carry the override and no advisory mark

  # canon: {"schema":1,"at":"2026-12-23T05:50:12Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F4
  @gate.advisory.18
  Scenario: A ship and a reopen are made under the mode and say what was let through
    Given advisory mode on, a subject with a missing review, and a shipped subject whose brief is not approved
    When the first is moved to shipped and the second is reopened
    Then both moves succeed with a SUBJECT_APPROVAL_REQUIRED warning
    And each new subject record is marked, the shipped one naming the scenario let through

  # canon: {"schema":1,"at":"2026-12-23T05:50:13Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F4
  @gate.advisory.19
  Scenario: A refuted audit, an illegal move or a changed policy still refuses the move
    Given advisory mode on
    When a subject is moved to shipped with a refuted audit beside its missing review, from proposed, and after the policy was edited
    Then each move is refused and nothing is written
    And the changed policy is refused with POLICY_APPROVAL_STALE

  # canon: {"schema":1,"at":"2026-12-23T05:50:13Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F5
  @gate.advisory.20
  Scenario: After the end a subject shipped under the mode fails until it is reviewed
    Given a subject with a missing review that was shipped under the mode, where the gate exits 0 with a warning
    When the end date passes and the gate runs, and runs again after an independent review
    Then it first exits 1 on that scenario and no record file has changed
    And then exits 0, still listing the marked records

  # canon: {"schema":1,"at":"2026-12-23T05:50:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F5
  @gate.advisory.21
  Scenario: After the end what only the ship guard asks for is asked again
    Given a subject with no scenario that was shipped under the mode
    When the end date passes and the gate runs
    Then it exits 1 naming the subject

  # canon: {"schema":1,"at":"2026-12-23T05:50:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-advisory-mode.F5
  @gate.advisory.22
  Scenario: A skipped or unevidenced step blocks again after the end until it is done
    Given a step skipped though it may not be, or done without its evidence, under the mode
    When the gate runs before and after the end date
    Then it is a warning first and a violation after
    And once the step is done with its evidence the violation is gone

  # canon: {"schema":1,"at":"2026-12-23T05:50:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F3
  @gate.advisory.23
  Scenario: A marked record stays readable to an older canon
    Given a record written under the mode
    When it is read the way an older canon reads it, its mark an unknown member
    Then its format version is the usual one and it is accepted as a valid record

  # canon: {"schema":1,"at":"2026-12-23T05:50:15Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-advisory-mode.F5
  @gate.advisory.24
  Scenario: The last seven days list what will block after the end
    Given advisory mode on and a subject with a missing review
    When canon gate check and canon status run nine days and five days before the end date
    Then nine days before neither lists anything about the end
    And five days before both name the day blocking starts and the one item that will block
    And once the review exists the list is empty

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-62-2-review-leftovers.F4
  @gate.advisory.25
  Scenario: A policy that is no YAML document is approved with a warning
    Given a .canon/policy.yaml that does not parse as YAML
    When canon policy approve or a brief approval that covers the policy runs
    Then the policy is approved and the warning POLICY_UNREADABLE is said
    And a valid policy draws no warning

  # canon: {"schema":1,"at":"2026-12-23T15:37:22Z","actor":{"agent_id":"canon-owner-per-soo","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-2-review-leftovers.F4
  @gate.advisory.26
  Scenario: A policy that breaks its schema is refused as before
    Given a .canon/policy.yaml that parses and breaks the schema
    When canon briefs approve would approve the policy with the brief
    Then it is refused with POLICY_INVALID and nothing is written
