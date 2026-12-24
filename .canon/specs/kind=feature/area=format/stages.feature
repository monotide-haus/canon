Feature: format stages
  # canon: {"schema":1,"at":"2026-12-19T23:30:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-19T23:30:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-60-1-migrate-fixes.F1
  @format.stages.01
  Scenario: migrate with earlier-format steps and no 0.58 marker says a second run follows in preview and after a finished commit, with meta.next canon migrate; the second run applies the ledger stage
    Given a repository with scaffold steps of an earlier format still to take and no 0.58 format marker
    When canon migrate previews and commits the first stage, then previews and commits again
    Then the preview and the finished first commit say a second run follows, that commit's meta.next is canon migrate, and the second run applies the ledger stage and marks the repository 0.58

  # canon: {"schema":1,"at":"2026-12-19T23:30:29Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-60-1-migrate-fixes.F1
  @format.stages.02
  Scenario: no second-run line when the marker reads 0.58 or only the ledger stage is left, and a PLAN_STALE or MIGRATION_INCOMPLETE stage-1 commit keeps its own meta.next
    Given a step
