Feature: gate plan-session
  # canon: {"schema":1,"at":"2026-12-16T09:20:51Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-16T09:20:51Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-57-fixes.F2
  @gate.plan-session.01
  Scenario: reviews brief without --session records the harness session of the reviewer
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:21:09Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F2
  @gate.plan-session.02
  Scenario: a plan review recorded by an author's session under another actor id is refused to a delegated approval as SELF_REVIEW naming the session
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:21:28Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F2
  @gate.plan-session.03
  Scenario: reviews brief with no session, or a --session that differs from the harness's, is refused with INPUT_INVALID and writes no review
    Given a step
