Feature: format skillscomment
  # canon: {"schema":1,"at":"2026-12-19T23:31:07Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-19T23:31:07Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-60-1-migrate-fixes.F3
  @format.skillscomment.01
  Scenario: each released two-line skills comment becomes the current two lines and nothing else in canon.yaml changes
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T23:31:22Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-60-1-migrate-fixes.F3
  @format.skillscomment.02
  Scenario: a skills comment with either line edited by hand is left byte-identical and the preview lists no rewrite
    Given a step
