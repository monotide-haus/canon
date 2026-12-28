Feature: milestones state
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.01
  Scenario: A milestone's items are planned, in progress and done, and the six states add up
    Given a milestone that names three items
    When they are built, put off and dropped one after another
    Then it is planned, then in_progress, then done, and the six numbers always add up to three

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.state.02
  Scenario: Nothing named and dropped items alone are not done
    Given a milestone that names nothing, and one whose items are only dropped or have nothing to build
    When canon judges them
    Then neither is done, and the first says there is nothing to count

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.03
  Scenario: A section counts everything below it but scenarios
    Given a section with sections and a scenario below it
    When a milestone names the section
    Then the section and the sections below are counted and the scenario only when it is named itself

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.state.04
  Scenario: A named item that went is followed, and one that is gone makes the state unknown
    Given a milestone that names items which were renamed, split or renamed and then dropped
    When canon judges it, and then one that names an id nothing has
    Then the new items are counted, and the unknown id makes the state unknown

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.state.05
  Scenario: What was not read makes the state unknown and stays out of the sum
    Given a milestone that names an item of another repository, or a source that does not read
    When canon judges it
    Then the state is unknown, the answer names what was not read, and the sum holds the rest

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.06
  Scenario: Works and chains are done when all that were not withdrawn are closed
    Given a milestone that names open, closed and withdrawn works and a chain
    When canon judges it
    Then withdrawn works are not counted, it is done when all others are closed, and an id no work has makes it unknown

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.state.07
  Scenario: A chain that is no work is passed over unless it may be one elsewhere
    Given a milestone with a chain that no work ever had and a release
    When every repository was read, and then one was not
    Then the release is counted, and then the state is unknown

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.08
  Scenario: The first thing a milestone names is what is counted
    Given milestones that name several kinds of things
    When canon judges them
    Then items win over works, works over subjects and changes, those over a release, and a tag that cannot be read makes the state unknown

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.09
  Scenario: A blocked work is named beside the state
    Given an open work that waits
    When a milestone counts it
    Then the work is named as blocked beside the state

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.10
  Scenario: Items that are built, put off and dropped move the milestone to done
    Given a milestone that names a section
    When its items are worked on, built, put off and dropped, and a built one is opened again
    Then the state goes planned, in_progress, done, in_progress, with the works and lines it stands on

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.state.11
  Scenario: A deferral whose day has passed leaves the item open
    Given an item that was put off until a day that has passed
    When a milestone counts it
    Then it is open again

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.state.12
  Scenario: A renamed or split item is counted without a change of the roadmap
    Given a milestone whose item is gone from the files
    When no line says where it went, and then one says it was split
    Then the state is unknown, and then both parts are counted without a change of the roadmap

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.state.13
  Scenario: The end of a way is the item that was dropped, and a circle has none
    Given a way that ends in a dropped item, and two lines that lead back to each other
    When the end of the way is asked for
    Then the first gives the dropped item and the second none

  # canon: {"schema":1,"at":"2026-12-26T04:56:21Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.state.14
  Scenario: A work nobody looked at since the item changed is named until somebody does
    Given a milestone that counts an item a finished work built, and one that counts that work
    When the item is marked as changed, and somebody then looks at it for the work
    Then each milestone names the work as not looked at since, and then no longer

  # canon: {"schema":1,"at":"2026-12-26T05:06:54Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.state.15
  Scenario: An open work of a repository that is not read makes an items milestone unknown
    Given a server with a built item of a milestone that an open work of another repository is about
    When the caller may not read that repository
    Then the state is unknown, and only the number of repositories not read is said

  # canon: {"schema":1,"at":"2026-12-26T05:06:55Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.state.16
  Scenario: A works milestone names its work after the item it is about was split
    Given a milestone that counts a finished work
    When the item the work is about is split into two
    Then the work is named as not looked at since
