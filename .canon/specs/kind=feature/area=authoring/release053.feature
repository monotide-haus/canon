Feature: authoring release053
  # canon: {"schema":1,"at":"2026-12-08T19:32:29Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}

  # canon: {"schema":1,"at":"2026-12-08T19:32:29Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:failure
  @flow:canon-0-53.F1
  @authoring.release053.08
  Scenario: touches [deletion] and touches [] pass briefs check; an unknown value or a non-list is a frontmatter blocker and briefs approve refuses
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:35:03Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F1
  @authoring.release053.11
  Scenario: The planner and reviewer guides carry the touches rule and the changes create scaffold writes the touches key with no value
    Given a step
