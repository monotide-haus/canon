Feature: format eventtime
  # canon: {"schema":1,"at":"2026-12-19T23:30:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-19T23:30:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-60-1-migrate-fixes.F2
  @format.eventtime.01
  Scenario: the ledger stage stamps both preservation events with the time of the run and a rerun writes nothing
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T23:30:54Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-60-1-migrate-fixes.F2
  @format.eventtime.02
  Scenario: a ledger stage resumed from its persisted plan writes the events with the planning run's time, not the resume time
    Given a step
