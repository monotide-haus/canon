Feature: works list
  # canon: {"schema":1,"at":"2026-12-27T11:42:31Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-27T11:42:31Z","actor":{"agent_id":"canon-roadmap-068","role":"implementer"}}
  @subject:works
  @case:happy
  @flow:canon-0-68-unsearched-works.F2
  @works.list.02
  Scenario: A list picks the works opened without a search record
    Given works opened with and without a search record, one of an earlier canon and one private
    When the list is asked for the works without a search record
    Then it names them with who delivers each row, `works get` says the same, and a private work is counted only for who may read it
