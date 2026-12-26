Feature: milestones reader
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.reader.01
  Scenario: The two new members of a milestone are optional
    Given a roadmap with a milestone that has links.items and links.works and one that has neither
    When canon reads it
    Then both milestones read, in their order, and the absent members name nothing

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.reader.02
  Scenario: A roadmap that does not read says why
    Given a roadmap of another schema version, or with links.items that is no list
    When canon reads it
    Then the read fails and says what does not read
