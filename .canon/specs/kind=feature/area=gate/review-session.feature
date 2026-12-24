Feature: gate review-session
  # canon: {"schema":1,"at":"2026-12-24T02:03:46Z","actor":{"agent_id":"SrvFront"}}

  # canon: {"schema":1,"at":"2026-12-24T02:03:46Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:failure
  @flow:canon-0-63-1-review-session.F1
  @gate.review-session.01
  Scenario: A delegated approval in the reviewing session is refused under another actor name
    Given a clean plan review and an entry that requires it
    When the review's session approves under another actor name, then under the reviewer's actor name, then states a session other than its harness's
    Then it is refused with SAME_SESSION on /session, then SAME_ACTOR, then INPUT_INVALID, and nothing is written

  # canon: {"schema":1,"at":"2026-12-24T02:03:49Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:failure
  @flow:canon-0-63-1-review-session.F1
  @gate.review-session.02
  Scenario: The review the approval would rest on decides, under approver-reading too
    Given a brief with an asked line and its answer, reviewed by two sessions
    When the session of the newest approving review approves, under either requirement
    Then it is refused with SAME_SESSION although an older review is another's

  # canon: {"schema":1,"at":"2026-12-24T02:03:51Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:failure
  @flow:canon-0-63-1-review-session.F2
  @gate.review-session.03
  Scenario: A review that names no session carries no delegated approval until a new one
    Given a plan review recorded without a session, as canon before 0.57 could
    When canon briefs get and canon briefs approve --delegated run, twice, then a new review is recorded
    Then they say SAME_SESSION until the new review, after which the approval is recorded

  # canon: {"schema":1,"at":"2026-12-24T02:03:54Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:happy
  @flow:canon-0-63-1-review-session.F3
  @gate.review-session.04
  Scenario: Another session approves as before
    Given a clean plan review
    When a delegate in another session approves
    Then the approval is recorded

  # canon: {"schema":1,"at":"2026-12-24T02:03:56Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:failure
  @flow:canon-0-63-1-review-session.F3
  @gate.review-session.05
  Scenario: A review of an older text still counts for nothing
    Given a clean plan review and a brief edited since
    When a delegate in another session approves
    Then it is refused with NO_REVIEW

  # canon: {"schema":1,"at":"2026-12-24T02:03:59Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:happy
  @flow:canon-0-63-1-review-session.F4
  @gate.review-session.06
  Scenario: A recorded approval is not judged again
    Given an approval recorded, and a later plan review in the approving session
    When canon briefs get and canon status run
    Then the brief stays approved

  # canon: {"schema":1,"at":"2026-12-24T02:04:01Z","actor":{"agent_id":"SrvFront"}}
  @subject:review-session
  @case:failure
  @flow:canon-0-63-1-review-session.F4
  @gate.review-session.07
  Scenario: A new delegated approval after an edit is judged by the new rule
    Given an approved brief edited and reviewed again
    When the session of that review approves it
    Then it is refused with SAME_SESSION
