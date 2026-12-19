Feature: workflow trigger
  # canon: {"schema":1,"at":"2026-12-19T07:13:18Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:13:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F1
  @workflow.trigger.01
  Scenario: Path-triggered workflows require full completion or authorized waive
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:14:08Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F1
  @workflow.trigger.02
  Scenario: Invalid trigger configs and unauthorized waivers are refused fail-closed
    Given a step
