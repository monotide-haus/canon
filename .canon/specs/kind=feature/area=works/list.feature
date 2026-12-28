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

  # canon: {"schema":1,"at":"2026-12-27T17:25:59Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-69-leftover-works.F1
  @works.list.03
  Scenario: A leftover work says that it is done already
    Given a work that was handed over and that nobody holds, or one whose item is built by scenarios
    When another work delivers what the work owes on that item with the answer separately and is closed, or the change of the scenarios ships after the work was opened
    Then `works list` and `works get` say that it is done already and by what, the work stays open, and it is not said while somebody is at it

  # canon: {"schema":1,"at":"2026-12-27T17:26:00Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-69-leftover-works.F1
  @works.list.04
  Scenario: A work that is not done, or done by what one may not see, is not said to be
    Given a fix of what was built before it was opened, a work on an unbuilt item, one that split with a finished work, one that owes a release of an item whose code another delivers, and one that only a private work delivered for
    When the works are listed by who may read the private one and by who may not
    Then none of the first four is said to be done, the last is said so only to whoever may read what did it, and an item of another repository is unknown

  # canon: {"schema":1,"at":"2026-12-27T17:26:00Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-69-leftover-works.F2
  @works.list.05
  Scenario: A filter picks the leftover works alone
    Given a leftover work beside works that are closed, held or not done
    When the list is asked with `--already-done`
    Then it names the leftover alone, with what did it

  # canon: {"schema":1,"at":"2026-12-27T17:26:01Z","actor":{"agent_id":"works-planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-69-leftover-works.F2
  @works.list.06
  Scenario: The filter is empty while nothing has been delivered
    Given open works for whose items no other work has delivered what they owe since they were opened: nothing, a text where code is owed, or a row of a list at another version
    When the list is asked with `--already-done`
    Then it is empty
