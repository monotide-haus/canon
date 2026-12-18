Feature: gate finding-conflict
  # canon: {"schema":1,"at":"2026-12-18T19:16:31Z","actor":{"agent_id":"canon-scaffold"}}

  # canon: {"schema":1,"at":"2026-12-18T19:16:31Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-58-fixes.F4
  @gate.finding-conflict.01
  Scenario: Unique finding ids across open and closed transitions pass gate check cleanly
    Given an active ledger holding findings with unique (change_id, round, seq) ids including multiple disposition versions of the same finding
    When canon gate check runs
    Then canon gate check emits zero finding-id-conflict violations

  # canon: {"schema":1,"at":"2026-12-18T19:17:17Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-58-fixes.F4
  @gate.finding-conflict.02
  Scenario: Duplicate distinct findings sharing one id fail gate check with finding-id-conflict
    Given an active ledger holding two distinct findings sharing the same (change_id, round, seq) id whether open or closed
    When canon gate check runs
    Then canon gate check fails with a non-waivable finding-id-conflict violation naming the colliding id and conflicting reviewers
