Feature: milestones commands
  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.commands.01
  Scenario: List says each state in order and what it was counted from
    Given milestones counted by subjects, by a release and by nothing, one depending on others
    When they are listed with a limit, and one is shown
    Then each has its state and what it was counted from, the next page follows the cursor, and unfinished dependencies are named

  # canon: {"schema":1,"at":"2026-12-26T02:17:22Z","actor":{"agent_id":"canon-milestones-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.commands.02
  Scenario: A milestone that is not there and a roadmap that does not read are refused
    Given no roadmap, then a roadmap with one milestone, then a broken one
    When list and get are called
    Then the list is empty, an unknown id is refused, and the broken file is refused
