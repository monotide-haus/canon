Feature: review session-guard
  # canon: {"schema":1,"at":"2026-12-18T19:15:01Z","actor":{"agent_id":"canon-scaffold"}}

  # canon: {"schema":1,"at":"2026-12-18T19:15:01Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-58-fixes.F3
  @review.session-guard.01
  Scenario: Harness session auto-resolution on evidence and independent signed scenario and change reviews
    Given a repository with evidence recorded under a harness session environment variable and an independent reviewer with a distinct session
    When canon evidence add or add-all runs without --session and canon reviews scenario or reviews change runs from an independent session
    Then evidence records actor.session_id automatically from the harness variable and independent signed reviews succeed and pass canon gate check

  # canon: {"schema":1,"at":"2026-12-18T19:15:44Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-58-fixes.F3
  @review.session-guard.02
  Scenario: Signed reviews refuse missing session, same session, and harness mismatch at write time
    Given a repository with scenario or change evidence and a caller attempting a signed review with no session, the same session as the evidence or brief author, or a --session conflicting with the harness variable
    When canon reviews scenario or canon reviews change runs
    Then missing session refuses with REVIEW_DENIED SESSION_REQUIRED, same session refuses with REVIEW_DENIED SELF_REVIEW, and harness mismatch refuses with INPUT_INVALID VALIDATOR without writing records
