Feature: workflow diff-gate
  # canon: {"schema":1,"at":"2026-12-19T07:18:43Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:18:43Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F4
  @workflow.diff-gate.01
  Scenario: Diff-scoped gate check and conditional brief refs pass when matching rules are satisfied
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:19:49Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F4
  @workflow.diff-gate.02
  Scenario: Diff-scoped gate check and conditional brief refs fail closed on missing workflows, invalid diff ranges, or missing brief refs
    Given a step
