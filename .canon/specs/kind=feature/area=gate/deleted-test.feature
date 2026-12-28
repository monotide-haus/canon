Feature: gate deleted-test
  # canon: {"schema":1,"at":"2026-12-25T17:02:24Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}

  # canon: {"schema":1,"at":"2026-12-25T17:02:24Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-66-deleted-tests.F1
  @gate.deleted-test.01
  Scenario: A test named by name only that was deleted or renamed is listed under missing_tests and the check passes
    Given a step

  # canon: {"schema":1,"at":"2026-12-25T17:02:25Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-66-deleted-tests.F1
  @gate.deleted-test.02
  Scenario: What canon cannot look up is counted under untold_tests, never fails and is never read as found
    Given a step

  # canon: {"schema":1,"at":"2026-12-25T17:02:26Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-66-deleted-tests.F1
  @gate.deleted-test.03
  Scenario: A Rust test renamed by adding to its name, behind a record that names its file, is listed under missing_tests
    Given a step

  # canon: {"schema":1,"at":"2026-12-25T17:02:26Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-66-deleted-tests.F2
  @gate.deleted-test.04
  Scenario: Under test_targets.mode require a missing test is stale-evidence
    Given a step

  # canon: {"schema":1,"at":"2026-12-25T17:02:27Z","actor":{"agent_id":"canon-deleted-tests","session_id":"01a2ae1d-7e1c-7797-90df-19c467802dd5"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-66-deleted-tests.F2
  @gate.deleted-test.05
  Scenario: A test_targets value canon does not know fails the check
    Given a step
