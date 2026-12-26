Feature: gate persons-approval
  # canon: {"schema":1,"at":"2026-12-26T13:10:28Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T13:10:46Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:happy
  @flow:canon-0-67-approvals.F5
  @gate.persons-approval.01
  Scenario: A person approves again over their own approval and over a delegated one
    Given a brief a person approved, and one approved under a delegation
    When a person approves each with other words
    Then each approval line holds the new answer

  # canon: {"schema":1,"at":"2026-12-26T13:10:47Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F5
  @gate.persons-approval.02
  Scenario: A delegated approval over a person's own that still stands is refused and names it
    Given a brief a person approved, with Step detail edited since, and a clean plan review of the edited text
    When canon briefs approve --delegated runs on it, alone and with another brief
    Then it is refused with PERSON_APPROVED naming the person, and nothing is written for either brief

  # canon: {"schema":1,"at":"2026-12-26T13:10:47Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F5
  @gate.persons-approval.03
  Scenario: An answer an agent relayed is the person's own and is not replaced either
    Given a brief whose approval an agent recorded for a person
    When canon briefs approve --delegated runs
    Then it is refused with PERSON_APPROVED naming the person

  # canon: {"schema":1,"at":"2026-12-26T13:10:48Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:edge
  @flow:canon-0-67-approvals.F5
  @gate.persons-approval.04
  Scenario: A change deferred and reopened takes a delegated approval
    Given a brief a person approved, whose change was deferred and reopened since
    When a clean plan review is recorded and canon briefs approve --delegated runs
    Then the approval is recorded
