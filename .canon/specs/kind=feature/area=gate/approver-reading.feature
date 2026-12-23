Feature: gate approver-reading
  # canon: {"schema":1,"at":"2026-12-22T16:30:54Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-22T16:30:54Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-3-approver-reading.F1
  @gate.approver-reading.01
  Scenario: A delegation that says requires approver-reading is a valid entry and stands once the policy is approved
    Given a policy whose delegation of the orchestrator says requires: approver-reading, approved by a human
    When canon briefs get and canon status run, and the policy is then edited without a new approval
    Then the entry shows as ready with requires approver-reading and no DELEGATION_INVALID warning, and after the edit a delegated approval is refused with DELEGATION_REQUIRED reason POLICY_UNAPPROVED

  # canon: {"schema":1,"at":"2026-12-22T16:31:05Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-3-approver-reading.F1
  @gate.approver-reading.02
  Scenario: An unknown value of requires makes the entry invalid and the message lists both values
    Given a policy whose delegation says requires: own-reading
    When canon status runs, and canon briefs approve --delegated runs
    Then one DELEGATION_INVALID warning names clean-plan-review and approver-reading, and the approval is refused with DELEGATION_REQUIRED reason NO_GRANT

  # canon: {"schema":1,"at":"2026-12-22T16:31:13Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-3-approver-reading.F2
  @gate.approver-reading.03
  Scenario: A brief with no plan review is approved in one call and evidence can then be recorded
    Given an entry that says requires: approver-reading, a clean brief with no plan review, and a scenario of the change
    When canon evidence add runs, canon briefs approve --delegated --note runs, and canon evidence add runs again
    Then the first evidence is refused with BRIEF_APPROVAL_REQUIRED, the approval succeeds, and the second evidence is recorded

  # canon: {"schema":1,"at":"2026-12-22T16:31:23Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-3-approver-reading.F2
  @gate.approver-reading.04
  Scenario: A brief whose plan review says revise or has an open blocker is approved with a warning that names it
    Given the same entry, one brief with an approving plan review, and one whose plan review says revise and has an open blocker finding
    When canon briefs approve --delegated --note runs on each
    Then the first approval has no BRIEF_APPROVED_OVER_REVIEW warning, the second has one for the revise and one that names the finding, both briefs read as approved, and the finding stays open

  # canon: {"schema":1,"at":"2026-12-22T16:31:33Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-3-approver-reading.F2
  @gate.approver-reading.05
  Scenario: Before the approval the next step is the delegated approval and no plan review
    Given the same entry and a clean brief with no plan review
    When canon status runs as the orchestrator and as the reviewer, and canon briefs get runs
    Then the orchestrator's step names the delegated approval, the reviewer has no plan review step, and canon briefs get names the step delegate and no step review

  # canon: {"schema":1,"at":"2026-12-22T16:31:44Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-3-approver-reading.F2
  @gate.approver-reading.06
  Scenario: The author by actor or by session, a call with no note and a brief outside the scope are refused and nothing is written
    Given the same entry and a brief that actor a1 wrote in session s1
    When canon briefs approve --delegated runs as a1, runs from s1, runs with no note, runs with a blank note, runs on a brief outside the entry's kinds, and runs with a note under requires: clean-plan-review
    Then they are refused with SELF_APPROVAL, SELF_APPROVAL, APPROVAL_INVALID, APPROVAL_INVALID, SCOPE_KINDS and INPUT_INVALID, and no call changes the briefs, the policy approval or the ledger

  # canon: {"schema":1,"at":"2026-12-22T16:31:55Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-3-approver-reading.F3
  @gate.approver-reading.07
  Scenario: The approval shows the words of the approver and what it rests on, and one that rests on a review reads as before
    Given a brief approved under requires: approver-reading and one approved under requires: clean-plan-review
    When canon briefs get runs on both, the Approved: line of the first is removed and the brief read again, and the same approval runs twice more
    Then the Approved: line of the first holds the approver's words, canon briefs get shows its requires approver-reading and no reviewId with and without the line, the second shows requires clean-plan-review and the review's id, and the last repeat changes nothing

  # canon: {"schema":1,"at":"2026-12-22T16:32:06Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-3-approver-reading.F3
  @flow:canon-0-62-brief-contract-digest.F2
  @flow:canon-0-62-2-approval-carries.F1
  @gate.approver-reading.08
  Scenario: A contract edit keeps an approver's reading, and a new reading covers the new text
    Given a brief approved under requires: approver-reading
    When a contract section of the brief is edited, canon briefs get runs, the author record is added, and the approver approves the new text
    Then the edited brief reads as approved and names the changed section until the new approval, and names none after it
