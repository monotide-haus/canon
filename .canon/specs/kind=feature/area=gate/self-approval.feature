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
  @flow:canon-0-62-brief-contract-digest.F3
  @gate.self-approval.06
  Scenario: a brief with a contract section edited after its last author record is refused with UNATTRIBUTED, and canon briefs get shows UNATTRIBUTED with canon briefs attribute as the next step
    Given an approving plan review of the current digest and a contract section edited afterwards without canon briefs attribute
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

  # canon: {"schema":1,"at":"2026-12-15T13:25:36Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.10
  Scenario: briefs approve --delegated as o2 in session s2 is refused with SELF_REVIEW naming the plan review when the author a1 in session s1 recorded the approving review
    Given a change authored by a1 in session s1 whose approving plan review, round 1, was recorded by a1 in session s1, under an approved delegation to the orchestrator
    When canon briefs approve --delegated runs as actor o2 in session s2, and canon briefs get runs
    Then it is refused with DELEGATION_REQUIRED and reason SELF_REVIEW naming the review and the a1/s1 record, canon briefs get shows SELF_REVIEW with a new plan review by an independent reviewer as the next step, nothing is written, and a review by r3 in session s3 instead lets the same call approve

  # canon: {"schema":1,"at":"2026-12-15T13:26:01Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.11
  Scenario: with PI_SESSION_ID=s1 set, briefs attribute --session s9 is refused with INPUT_INVALID, and without --session it records s1
    Given a change authored by a1 in session s1 and a harness session variable PI_SESSION_ID set to s1
    When canon briefs attribute runs as actor p2 with --session s9, then without --session, and once more with PI_SESSION_ID, CLAUDE_SESSION_ID and ANTIGRAVITY_CONVERSATION_ID all set
    Then the first is refused with INPUT_INVALID and writes nothing, the second records session s1, the third records the session of PI_SESSION_ID, and a delegated approval with only the harness variable and no --session is accepted as that session

  # canon: {"schema":1,"at":"2026-12-15T13:26:26Z","actor":{"agent_id":"canon-implementer-selfapp","role":"implementer","session_id":"01a27942-95f2-74df-b6b9-9c8cb59f60fd"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-56-self-approval.F2
  @gate.self-approval.12
  Scenario: an authors.jsonl line that does not parse refuses briefs approve --delegated with UNATTRIBUTED naming the line
    Given an attributed brief whose authors.jsonl holds, besides its records, a line that does not parse, and an approving plan review by r3
    When canon briefs approve --delegated runs as actor o2 in session s2, canon briefs get runs, and canon briefs attribute runs
    Then the approval is refused with UNATTRIBUTED naming the line and the hint says to fix or remove the line in the file, canon briefs get shows UNATTRIBUTED, canon briefs attribute does not repair the line, and nothing is written by the refused call

  # canon: {"schema":1,"at":"2026-12-17T02:06:58Z","actor":{"agent_id":"canon-PER"}}
  @subject:gate-trust-spine
  @flow:canon-273-unattributed-early.F1
  @gate.self-approval.13
  Scenario: briefs check emits blocker brief.unattributed on an unattributed edit under delegation and clears after briefs attribute
    Given a step

  # canon: {"schema":1,"at":"2026-12-17T02:07:27Z","actor":{"agent_id":"canon-PER"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-273-unattributed-early.F1
  @gate.self-approval.14
  Scenario: corrupt or non-UTF-8 authors.jsonl yields brief.unattributed with repair hint and waiving brief.unattributed fails with brief.waiver-invalid
    Given a step

  # canon: {"schema":1,"at":"2026-12-17T02:07:55Z","actor":{"agent_id":"canon-PER"}}
  @subject:gate-trust-spine
  @flow:canon-273-unattributed-early.F1
  @gate.self-approval.15
  Scenario: repos without delegation, approved briefs, and human briefs approve are unaffected while --delegated keeps DELEGATION_REQUIRED UNATTRIBUTED
    Given a step

  # canon: {"schema":1,"at":"2026-12-17T02:08:22Z","actor":{"agent_id":"canon-PER"}}
  @subject:gate-trust-spine
  @flow:canon-273-unattributed-early.F2
  @gate.self-approval.16
  Scenario: reviews brief refuses an unattributed brief with BRIEF_INVALID UNATTRIBUTED and succeeds after briefs attribute
    Given a step

  # canon: {"schema":1,"at":"2026-12-17T02:08:46Z","actor":{"agent_id":"canon-PER"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-273-unattributed-early.F2
  @gate.self-approval.17
  Scenario: corrupt or non-UTF-8 authors.jsonl refuses reviews brief with repair hint while stale digest still fails RELAY_DIGEST_STALE first
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T04:45:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-6-small-fixes.F3
  @gate.self-approval.18
  Scenario: A delegated approval records the approving session
    Given a brief with an approving plan review
    When another actor in another session runs canon briefs approve --delegated
    Then the approval record stores that actor and that session

  # canon: {"schema":1,"at":"2026-12-23T04:45:14Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F3
  @gate.self-approval.19
  Scenario: The writer's session is refused under another actor name or label
    Given a brief with an approving plan review, written in a known session
    When that session approves --delegated under another actor name, and again under another session label while the harness names the writer's session
    Then the first is refused with DELEGATION_REQUIRED reason SELF_APPROVAL and the second with INPUT_INVALID
    And nothing is written
