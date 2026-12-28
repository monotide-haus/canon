Feature: works list
  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T12:09:38Z","actor":{"agent_id":"canon-roadmap-067","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F5
  @works.list.01
  Scenario: A row says when the work moved and what stands
    Given a brought-in work with a question and a wait, and an open work
    When a question is asked and settled, a wait begins and a draft is saved
    Then each row says when the work last moved and what stands with its time, a draft moves nothing, and a wait of another tool has no time

  # canon: {"schema":1,"at":"2026-12-27T11:42:31Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F2
  @works.list.02
  Scenario: A list picks the works opened without a search record
    Given works opened with and without a search record, one of an earlier canon and one private
    When the list is asked for the works without a search record
    Then it names them with who delivers each row, `works get` says the same, and a private work is counted only for who may read it
