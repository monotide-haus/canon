Feature: milestones works
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.works.01
  Scenario: A work of a repository that is not read makes the state unknown
    Given a server with a milestone that names a work of another repository
    When the caller may read that repository, and then may not
    Then the work is counted, then the state is unknown and roadmap check does not call the id none

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.works.02
  Scenario: A chain is the brought-in work that had its number
    Given a work brought in with a former id, and a chain nobody brought in
    When a milestone names both chains
    Then the brought-in work is counted and the other chain is passed over

  # canon: {"schema":1,"at":"2026-12-26T03:13:21Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.works.03
  Scenario: A work another one blocks is named until that is settled
    Given a milestone that counts an open work
    When another work records that it blocks it, and settles that
    Then the work is named as blocked beside the state, and then no longer

  # canon: {"schema":1,"at":"2026-12-26T05:06:56Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.works.04
  Scenario: A work that one of another repository blocks is named
    Given a server with a milestone that counts an open work
    When a work of another repository records that it blocks it
    Then the work is named as blocked
