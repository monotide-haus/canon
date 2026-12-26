Feature: milestones check
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.check.01
  Scenario: An id that no item and no work has is reported by roadmap check
    Given a roadmap with links.items and links.works
    When its ids are an item that went by a line and a real work, and then ids that nothing has
    Then roadmap check passes, and then reports each unknown item and work and the id that is none
