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
  @format.approvals.04
  Scenario: A direct brief approval refuses with POLICY_APPROVAL_CORRUPT naming the file and writes nothing when the policy approval file is not valid JSON or breaks its schema
    Given a .canon/policy.approval.json that is not valid JSON, and one that breaks its schema
    When a single-id direct canon briefs approve runs, again, and through the dashboard approve path
    Then each refuses with POLICY_APPROVAL_CORRUPT and no error.field, the message naming the file (the dashboard with 409) and the approval file, the brief and the ledger are unchanged

  # canon: {"schema":1,"at":"2026-12-21T12:55:50Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-policy-approval-keep.F2
  @format.approvals.05
  Scenario: A brief approval co-approves an unapproved or changed policy with the brief approval's approver, note and relay fields
    Given a repository with no policy approval file, and one whose .canon/policy.yaml changed after its approval
    When a direct and then a relayed canon briefs approve run
    Then the approval file is written for the current digest with the brief approval's approver and relay fields and the output prints the policy clause

  # canon: {"schema":1,"at":"2026-12-21T13:05:19Z","actor":{"agent_id":"canon-owner","role":"planner","session_id":"ses_0f16c844a5d5661f26f85870"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-policy-approval-keep.F2
  @format.approvals.06
  Scenario: A crash after the change_state target or after the policy target on an unapproved policy is reconciled into one change_state record, one policy approval and the display line
    Given a repository whose policy is unapproved
    When canon briefs approve crashes after the change_state target and after the policy target, and runs again
    Then the op journal reconciles into one change_state record, one policy approval and the display line, and format.approvals.01 passes unchanged
