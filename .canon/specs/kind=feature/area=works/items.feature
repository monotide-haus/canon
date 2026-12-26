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

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F4
  @works.items.04
  Scenario: A setting or a member that does not fit is refused with its place
    Given a source of headings with built_by, a source with another value of built_by, or an entry whose member is a number or a boolean
    When an agent lists the items
    Then it is refused, and the error names the file and the place

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F4
  @works.items.05
  Scenario: The scenarios an entry lists are below it
    Given a JSON source with scenarios, and an entry that lists a short id and a full one
    When an agent lists the items below the entry
    Then both scenarios are below it
    And with two roots of specs the short id is no scenario

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F4
  @works.items.06
  Scenario: An entry built by scenarios stands on their evidence alone
    Given an entry of a source built by scenarios, with a finished work and the row of a survey about it
    When its scenarios have evidence, a review and a shipped change
    Then it is built, and the work and the row are shown and are no ground
    And before that it is open

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F4
  @works.items.07
  Scenario: The last evidence of each role decides
    Given a built entry with two scenarios
    When the last evidence of one says that it differs or does not apply
    Then the entry is open, also after a work is finished on it

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F4
  @works.items.08
  Scenario: A retired scenario is left out and a successor counts for a superseded one
    Given an entry that lists a retired scenario and a superseded one
    When the others and the successor are built
    Then the entry is built, and the list names the retired one and what superseded the other

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-67-directives.F4
  @works.items.09
  Scenario: An id that is no scenario leaves the entry open and is named
    Given an entry that lists an id no scenario has
    When an agent lists the items and checks the gate
    Then the entry is open and the list names the id
    And the gate tells of it and does not fail on it

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F4
  @works.items.10
  Scenario: An entry that still lacks something is not built
    Given an entry whose scenarios are built, and a source with open_while
    When the member it names holds a text, a list or an object that is not empty
    Then the entry is not built and the list names the member
    And with the member empty it is built

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F4
  @works.items.11
  Scenario: A brief that names an entry puts its scenarios below it
    Given a brief that names an entry as source and id in its Source line or its materials
    When an agent lists the items below the entry
    Then the scenarios of the brief are below it
    And an entry of a source without built_by or scenarios gets none

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-67-directives.F4
  @works.items.12
  Scenario: Stale evidence is no ground and a test the gate only misses counts
    Given a built entry whose evidence names a test
    When the test is gone and the gate only says so
    Then the entry is built and the list names the missing test
    And once the gate refuses the evidence as stale the entry is open

  # canon: {"schema":1,"at":"2026-12-26T07:33:15Z","actor":{"agent_id":"canon-rows","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-67-directives.F4
  @works.items.13
  Scenario: Milestones, the list and a work follow without a rule of their own
    Given a milestone that names an entry built by scenarios, and a finished work on the entry
    When the scenarios of the entry are built
    Then the milestone is done and the list says that the entry is built
    And the work answers as before
