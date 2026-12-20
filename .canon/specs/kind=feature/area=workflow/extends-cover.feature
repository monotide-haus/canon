Feature: workflow extends-cover
  # canon: {"schema":1,"at":"2026-12-20T18:37:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-20T18:37:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-extends-covers-always.F1
  @workflow.extends-cover.01
  Scenario: Inherited steps settled under a child cover the parent, at any depth and through a trigger-forced level
    Given a step
