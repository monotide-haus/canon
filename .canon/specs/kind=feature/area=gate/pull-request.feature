Feature: gate pull-request
  # canon: {"schema":1,"at":"2026-12-28T06:48:12Z","actor":{"agent_id":"pr-reads"}}

  # canon: {"schema":1,"at":"2026-12-28T06:48:12Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.01
  Scenario: The check of a pull request opens no record of a change of another subject and answers as a read of every record does
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:13Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.02
  Scenario: Ten times the records of other changes leave the number of record files the check opens as it was
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:14Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.03
  Scenario: The check opens no other change's record where the scenario index lags the feature files
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:15Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.04
  Scenario: Evidence of a linked change altered after the index was built blocks the check as it does without an index
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:16Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.05
  Scenario: A workflow version nobody can find blocks the check when another change's record names it
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:17Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-71-pull-request-reads.F2
  @gate.pull-request.06
  Scenario: The counts of the check are of the linked changes and those of gate check of every change
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:18Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F2
  @gate.pull-request.07
  Scenario: Records written at once on a change that is not linked are told by gate check alone
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:18Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.08
  Scenario: A record of the ledger that does not read blocks the check unless its name says another change's
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:19Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.09
  Scenario: An archived record that does not read blocks the check of the change it is of
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:20Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.10
  Scenario: An archived record of another change that does not read blocks the check whose range brings it in
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:21Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.11
  Scenario: An archived record of another change that does not read is left to gate check without a range
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T06:48:22Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.12
  Scenario: A misnamed finding and archived evidence that does not read block every pull request
    Given a step
