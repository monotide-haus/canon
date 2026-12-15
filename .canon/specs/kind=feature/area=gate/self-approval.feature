Feature: gate self-approval
  # canon: {"schema":1,"at":"2026-12-15T11:34:02Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}

  # canon: {"schema":1,"at":"2026-12-15T11:34:02Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-56-self-approval.F1
  @gate.self-approval.01
  Scenario: canon changes create as a1/s1 writes an author record; after an edit canon briefs attribute as p2/s2 appends a second record and keeps a1/s1
    Given a repository with a subject and no change
    When canon changes create runs as actor a1 in session s1, the brief is edited, and canon briefs attribute runs as actor p2 in session s2
    Then .canon/changes/<slug>/authors.jsonl holds the record of a1/s1 and, after the second call, a second record of p2/s2 with the new digest, and the first record is unchanged

  # canon: {"schema":1,"at":"2026-12-15T11:34:23Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F1
  @gate.self-approval.02
  Scenario: canon briefs attribute and canon changes create without --session are refused with INPUT_INVALID and write nothing
    Given a change with an author record and an edited brief
    When canon briefs attribute runs without --session and without CANON_SESSION, and canon changes create runs without --session
    Then both are refused with INPUT_INVALID, authors.jsonl is unchanged and the second call creates no change

  # canon: {"schema":1,"at":"2026-12-15T11:34:44Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-56-self-approval.F1
  @gate.self-approval.03
  Scenario: canon briefs attribute on an unchanged brief writes no second record, and canon briefs check never writes
    Given a change whose last author record carries the brief's current digest
    When canon briefs attribute runs again and canon briefs check runs
    Then no second record is written, the second call is reported unchanged, and canon briefs check leaves authors.jsonl and the tree as they were

  # canon: {"schema":1,"at":"2026-12-15T11:35:04Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.04
  Scenario: briefs approve --delegated as a1 in session s9 is refused with SELF_APPROVAL naming the author record
    Given a change authored by a1 in session s1 with an approving plan review by r3, under an approved delegation to the orchestrator
    When canon briefs approve --delegated runs as actor a1 in session s9
    Then it is refused with DELEGATION_REQUIRED and reason SELF_APPROVAL, the message names the a1/s1 record, and nothing is written

  # canon: {"schema":1,"at":"2026-12-15T11:35:25Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.05
  Scenario: briefs approve --delegated as o2 in session s1 is refused with SELF_APPROVAL, and without --session with INPUT_INVALID
    Given the same change authored by a1 in session s1
    When canon briefs approve --delegated runs as actor o2 in session s1, and then as actor o2 without --session
    Then the first is refused with SELF_APPROVAL on the session match and the second with INPUT_INVALID, and nothing is written

  # canon: {"schema":1,"at":"2026-12-15T11:35:45Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.06
  Scenario: a brief edited after its last author record is refused with UNATTRIBUTED, and canon briefs get shows UNATTRIBUTED with canon briefs attribute as the next step
    Given an approving plan review of the current digest and a brief edited afterwards without canon briefs attribute
    When canon briefs approve --delegated runs, and canon briefs get runs
    Then the approval is refused with UNATTRIBUTED before NO_REVIEW is read, and canon briefs get shows UNATTRIBUTED with the next step canon briefs attribute

  # canon: {"schema":1,"at":"2026-12-15T11:36:06Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-56-self-approval.F3
  @gate.self-approval.07
  Scenario: o2 in session s2 approves an attributed brief with --delegated after an approving plan review by r3
    Given an attributed brief authored by a1 in session s1 with an approving plan review by r3
    When canon briefs approve --delegated runs as actor o2 in session s2
    Then the approval is written as before with the delegated marker, and its digest is unchanged by the author file

  # canon: {"schema":1,"at":"2026-12-15T11:36:29Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F3
  @gate.self-approval.08
  Scenario: the same delegated approval with an open blocker finding is refused with OPEN_BLOCKER
    Given the same attributed brief with an open blocker finding on the approving review
    When canon briefs approve --delegated runs as actor o2 in session s2
    Then it is refused with DELEGATION_REQUIRED and reason OPEN_BLOCKER as before, and nothing is written

  # canon: {"schema":1,"at":"2026-12-15T11:36:50Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-56-self-approval.F3
  @gate.self-approval.09
  Scenario: a human approval without --delegated is written as before with no author check
    Given an attributed brief and a human approver who is also the author's actor and session
    When canon briefs approve runs without --delegated
    Then the approval line is written as before and no author record is read
