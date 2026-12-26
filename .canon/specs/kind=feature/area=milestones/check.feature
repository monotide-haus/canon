Feature: milestones check
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.check.01
  Scenario: An id that no item and no work has is reported by roadmap check
    Given a roadmap with links.items and links.works
    When its ids are an item that went by a line and a real work, and then item ids that nothing has
    Then roadmap check passes, and then reports each unknown item and the id that is none

  # canon: {"schema":1,"at":"2026-12-26T05:06:57Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.check.02
  Scenario: An item id whose line leads to nothing or in a circle is reported
    Given ids that lines lead to a dropped item, to an item that is gone, and in a circle
    When roadmap check looks them up
    Then it reports the gone one and the circle, and not the dropped one

  # canon: {"schema":1,"at":"2026-12-26T05:06:57Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.check.03
  Scenario: A work id is called none only where every repository is read
    Given a roadmap that names a work id that the repository does not have
    When roadmap check runs without a server, and on a server that reads every repository
    Then the first lists it as not checked and the second reports it
