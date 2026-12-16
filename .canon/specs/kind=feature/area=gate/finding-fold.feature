Feature: gate finding-fold
  # canon: {"schema":1,"at":"2026-12-16T09:23:53Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-16T09:23:53Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F4
  @gate.finding-fold.01
  Scenario: two findings under one id both count: the open blocker fails the gate and the fixed one stays in the fixed-blocker list
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:24:29Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F4
  @gate.finding-fold.02
  Scenario: a delegated approval is refused with OPEN_BLOCKER naming the id when two reviewers' findings share it and one is open
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:25:26Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-57-fixes.F4
  @gate.finding-fold.03
  Scenario: a later reviewer's approve does not hide an earlier reviewer's open blocker from a delegated approval, and closing it lets the approval through
    Given a step
