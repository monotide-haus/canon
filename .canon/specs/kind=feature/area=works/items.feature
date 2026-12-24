Feature: works items
  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F1
  @works.items.01
  Scenario: Headings with an id are items and the others are counted
    Given items.sources in canon.yaml names a design with three headings that have an id and two that have none, and a JSON list of four screens
    When an agent lists the items
    Then the three headings, the four screens and the scenarios are items
    And the answer says that two headings have no id, and the design is unchanged

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F1
  @works.items.02
  Scenario: One id on two items is refused with both places
    Given a design in which two headings have the same id
    When an agent lists the items
    Then it is refused, and the error names both places

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F1
  @works.items.03
  Scenario: A scenario is below the design section its brief links
    Given a brief that links a design section with an id, and a scenario of a flow step of that brief
    When an agent lists the items below that section
    Then the scenario is among them
