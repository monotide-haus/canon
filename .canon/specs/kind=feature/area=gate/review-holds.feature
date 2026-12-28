Feature: gate review-holds
  # canon: {"schema":1,"at":"2026-12-26T13:10:27Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T13:10:28Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:happy
  @flow:canon-0-67-approvals.F1
  @gate.review-holds.01
  Scenario: An approving review counts for later edits once a person approved a policy that says so
    Given an entry with review_holds: later-edits, and a clean plan review of a brief edited since
    When the policy is approved and canon briefs get runs
    Then the entry is ready and names the sections that changed since the review

  # canon: {"schema":1,"at":"2026-12-26T13:10:29Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F1
  @gate.review-holds.02
  Scenario: Without the setting, or with this-text, a review of an older text counts for nothing
    Given the same review and edit under an entry with no review_holds, and under one with this-text
    When canon briefs approve --delegated runs
    Then each is refused with NO_REVIEW and nothing is written

  # canon: {"schema":1,"at":"2026-12-26T13:10:30Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F1
  @gate.review-holds.03
  Scenario: The setting gives no authority where no review is read, with an unknown value, or before a person approves it
    Given review_holds on an entry that requires approver-reading, one with an unknown value, and one added after the policy was approved
    When canon policy approve runs on the first two, and a person approves a brief under the third
    Then the first two are refused, and the third is held from the approval of the brief

  # canon: {"schema":1,"at":"2026-12-26T13:10:31Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:happy
  @flow:canon-0-67-approvals.F2
  @gate.review-holds.04
  Scenario: The approver sees what changed since the review, names the text read, and the approval records both
    Given review_holds: later-edits and a brief with two sections edited since its clean plan review
    When canon briefs approve --delegated runs without --digest, and again with the digest it named
    Then the first call names both sections, and the second records the text reviewed, the text approved and the two sections
    And canon briefs get and the approval line name the sections

  # canon: {"schema":1,"at":"2026-12-26T13:10:33Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F2
  @gate.review-holds.05
  Scenario: No approval is written before the approver was told what changed
    Given review_holds: later-edits and a brief edited since its clean plan review
    When canon briefs approve --delegated runs without --digest, alone and with another brief, and with the digest of a text edited once more
    Then the first two are refused with EDITS_UNSHOWN, the last with RELAY_DIGEST_STALE, and nothing is written

  # canon: {"schema":1,"at":"2026-12-26T13:10:34Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F2
  @gate.review-holds.06
  Scenario: An older approve does not pass over a later revise, an open blocker or an author who reviewed
    Given review_holds: later-edits and a brief edited since an approving review
    When a later review says revise, or a blocker is open, or the reviewer wrote the edit
    Then the delegated approval is refused for that reason

  # canon: {"schema":1,"at":"2026-12-26T13:10:36Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:happy
  @flow:canon-0-67-approvals.F3
  @gate.review-holds.07
  Scenario: A deleting line the review read does not ask for another review when its section changes
    Given review_holds: later-edits and a reviewed brief whose Step detail has a line about deleting
    When another line of Step detail is edited and the approver names the text read
    Then the approval is recorded

  # canon: {"schema":1,"at":"2026-12-26T13:10:37Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F3
  @gate.review-holds.08
  Scenario: An edit that adds a deletion, spending or contact waits for a new review
    Given review_holds: later-edits and a clean plan review
    When a risk is added to touches, or touches is taken away, or a line about deleting or contacting is added
    Then the delegated approval is refused with EDITS_NEED_REVIEW naming it, and a new review of the text clears it

  # canon: {"schema":1,"at":"2026-12-26T13:10:38Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F3
  @gate.review-holds.09
  Scenario: A risk the review read is not released by dropping it from an edited brief
    Given an entry with untouched: [deletion] and review_holds: later-edits, and a brief reviewed with touches: [deletion]
    When the brief drops the value and a section is edited
    Then the delegated approval is refused with SCOPE_UNTOUCHED

  # canon: {"schema":1,"at":"2026-12-26T13:10:40Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F3
  @gate.review-holds.10
  Scenario: A review from before the setting cannot say which deleting lines it read
    Given a plan review recorded before the entry had review_holds: later-edits, of a brief with a line about deleting
    When that section is edited
    Then the delegated approval is refused with EDITS_NEED_REVIEW, and one with another section edited is not

  # canon: {"schema":1,"at":"2026-12-26T13:10:41Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:happy
  @flow:canon-0-67-approvals.F4
  @gate.review-holds.11
  Scenario: A blocker an approving review settled stays settled through later edits
    Given review_holds: later-edits, a blocker of a plan review closed as fixed and a later approving review
    When the brief is edited and canon gate check runs
    Then the blocker holds nothing up

  # canon: {"schema":1,"at":"2026-12-26T13:10:42Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:failure
  @flow:canon-0-67-approvals.F4
  @gate.review-holds.12
  Scenario: The gate asks for a review again without the setting, and when the edit adds a risk
    Given the same settled blocker
    When the brief is edited under a policy without the setting, or an edit adds a line about deleting
    Then canon gate check reports the open blocker and asks for the next round

  # canon: {"schema":1,"at":"2026-12-26T13:10:43Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:edge
  @flow:canon-0-67-approvals.F2
  @gate.review-holds.13
  Scenario: Without the setting a review and an approval are recorded in the shape they had
    Given an entry with no review_holds and a brief with a line about deleting
    When it is reviewed and approved under the delegation
    Then neither record has a member that is new in 0.67

  # canon: {"schema":1,"at":"2026-12-26T13:10:45Z","actor":{"agent_id":"canon-approvals-067","role":"implementer"}}
  @subject:approval-edits
  @case:edge
  @flow:canon-0-67-approvals.F2
  @gate.review-holds.14
  Scenario: A server judges the edits as a folder does
    Given a served repository whose entry has review_holds: later-edits
    When a brief edited since its review is approved without and with the digest
    Then the first call is refused with EDITS_UNSHOWN and the second is recorded
