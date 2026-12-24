Feature: format approvals
  # canon: {"schema":1,"at":"2026-12-18T03:47:26Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:47:26Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F4
  @format.approvals.01
  Scenario: Direct, relayed, and delegated briefs approve write supersedes-chained change_state approved records, preserve conditional policy co-approval, and reconcile crashes via the op-journal
    Given a change brief approved via direct, relayed, or delegated canon briefs approve including an injected crash before the display line
    When canon briefs approve runs and reconciles through the op-journal
    Then authoritative supersedes-chained change_state approved records and conditional policy co-approval are written and display lines are repaired without appending a second approval record

  # canon: {"schema":1,"at":"2026-12-18T03:47:56Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F4
  @format.approvals.02
  Scenario: Hand-added Approved lines count as unapproved, forked or cyclic supersedes chains fail gate check with change-state-fork, and on_behalf_of without quoted_from fails as RECORD_MALFORMED
    Given a hand-added Approved line without a change_state record, a forked or cyclic supersedes chain, and a change_state carrying on_behalf_of without quoted_from
    When canon status, canon gate check, and canon query inspect the repository
    Then the hand-added line counts as unapproved, the forked chain fails with change-state-fork, and the unquoted relay record fails as RECORD_MALFORMED

  # canon: {"schema":1,"at":"2026-12-21T12:45:46Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-policy-approval-keep.F1
  @format.approvals.03
  Scenario: A direct, relayed or delegated brief approval on an approved policy leaves the policy approval file byte for byte unchanged and prints no policy clause
    Given a repository whose .canon/policy.approval.json approves the current policy digest by journey
    When secretariat approves another change's brief directly, relayed, delegated, repeated, and with the approval file read-only
    Then each brief approval is recorded, the policy approval file is byte for byte unchanged, the direct and relayed output print no policy clause, and the repeat reports unchanged

  # canon: {"schema":1,"at":"2026-12-21T12:51:12Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-policy-approval-keep.F1
  @flow:canon-0-61-6-small-fixes.F4
  @format.approvals.04
  Scenario: A brief approval, delegated or not, is refused by the cause when the policy approval file does not read, and writes nothing
    Given a .canon/policy.approval.json that is not valid JSON, one that breaks its schema, and one this user may not read
    When a single-id direct canon briefs approve runs, again and with two ids, and a delegated approval on a policy that declares delegation
    Then the invalid files refuse with POLICY_APPROVAL_CORRUPT and no error.field, naming the file, every entry of the two-id call hinting to restore it, and the delegated call with the same code
    And the unreadable file refuses with POLICY_APPROVAL_DENIED, the hint naming read permission and not canon policy approve
    And through the dashboard approve path an invalid file answers 409 with POLICY_APPROVAL_CORRUPT, several briefs with the restore hint
    And the approval file, the brief and the ledger are unchanged

  # canon: {"schema":1,"at":"2026-12-21T12:55:50Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-policy-approval-keep.F2
  @flow:canon-0-63-1-policy-alone.F2
  @format.approvals.05
  Scenario: A brief approval approves a never-approved policy with the brief approval's approver and note
    Given a repository with no policy approval file
    When a direct canon briefs approve runs
    Then the approval file is written for the current digest with the brief approval's approver and note and the output prints the policy clause

  # canon: {"schema":1,"at":"2026-12-21T13:05:19Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-policy-approval-keep.F2
  @flow:canon-0-63-1-policy-alone.F2
  @format.approvals.06
  Scenario: A crash after the change_state target or after the policy target on an unapproved policy is reconciled into one change_state record, one policy approval and the display line
    Given a repository whose policy is unapproved
    When canon briefs approve crashes after the change_state target and after the policy target, and runs again
    Then the op journal reconciles into one change_state record, one policy approval and the display line, and format.approvals.01 passes unchanged

  # canon: {"schema":1,"at":"2026-12-23T04:45:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-6-small-fixes.F4
  @format.approvals.07
  Scenario: With read permission restored the approval on file is used
    Given a policy approval file that may not be read, so canon briefs approve is refused with POLICY_APPROVAL_DENIED
    When read permission is restored and the approval is run again
    Then it succeeds and the policy approval file is byte for byte unchanged

  # canon: {"schema":1,"at":"2026-12-23T04:45:15Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F4
  @format.approvals.08
  Scenario: An unreadable approval file is answered alike and no reader advises a new approval
    Given an approved policy whose approval file may not be read
    When canon subjects move to shipped, canon briefs approve direct and delegated, canon gate check and canon policy get run
    Then the three commands refuse with POLICY_APPROVAL_DENIED and the same hint to restore read permission
    And the gate and policy get name read permission too, and none of them says to run canon policy approve

  # canon: {"schema":1,"at":"2026-12-24T02:25:52Z","actor":{"agent_id":"SrvWeb","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-63-1-policy-alone.F1
  @format.approvals.09
  Scenario: A brief approval leaves a changed policy unapproved and says so, however it is given
    Given a policy approved by a person and changed since
    When canon briefs approve runs directly, relayed, over two briefs at once, and through the dashboard approve path
    Then each brief is approved and the policy approval file is byte for byte unchanged
    And the printed line says that the policy needs its own approval and names the command in the form the caller can run
    And the JSON answer has policyApproved false and the warning POLICY_CHANGED_SINCE_APPROVAL

  # canon: {"schema":1,"at":"2026-12-24T02:25:54Z","actor":{"agent_id":"SrvWeb","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-63-1-policy-alone.F1
  @format.approvals.10
  Scenario: A repeated brief approval leaves a changed policy, and canon policy approve is what approves it
    Given a brief approved after its policy changed
    When the same approval runs again, and then canon gate check
    Then it reports unchanged, the policy approval file is still the earlier one and the gate fails over the policy
    And after canon policy approve the gate no longer names the policy
