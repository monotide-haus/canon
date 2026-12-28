Feature: milestones notices
  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:happy
  @flow:canon-0-66-milestones.F5
  @milestones.notices.01
  Scenario: A replaced decision without a record is shown and blocks nothing
    Given a brief whose decisions it replaces hold a line with no record and one with nothing after the colon
    When it is checked, read and approved
    Then each of those lines is shown to whoever reviews and approves
    And the approval is recorded and its record keeps the lines

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:failure
  @flow:canon-0-66-milestones.F5
  @milestones.notices.02
  Scenario: Recorded replacements are approved with nothing said
    Given a brief whose replaced decisions each name a record and the answer then
    When it is read and approved
    Then no line is shown and the record of the approval keeps none

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:failure
  @flow:canon-0-66-milestones.F5
  @milestones.notices.03
  Scenario: A hand-over names what its brief lacks and is made
    Given a hand-over brief without some of Next, Facts, Changes and References
    When the work is handed over
    Then the answer names what is missing or empty and the work is handed over
    And a brief that has all four, as headings or front-matter members, is answered with nothing more

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:happy
  @flow:canon-0-66-milestones.F4
  @milestones.notices.04
  Scenario: The holder of a changed item hears once until it looked
    Given a held work about an item that was marked changed
    When its holder calls its next commands
    Then the first answer tells it and the later ones do not
    And the work shows the item as not looked at until the holder says it looked, which saving a draft does not

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:happy
  @flow:canon-0-66-milestones.F4
  @milestones.notices.05
  Scenario: The holder of a dropped item hears once
    Given a held work about an item that was dropped
    When its holder calls its next commands
    Then the first answer tells it what was decided and the later ones do not

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:failure
  @flow:canon-0-66-milestones.F4
  @milestones.notices.06
  Scenario: Two holders of two works each hear once and nobody else hears
    Given two held works about one changed item and a third about another item
    When each holder calls twice
    Then each of the two hears once of its own work and the third hears nothing

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:happy
  @flow:canon-0-66-milestones.F4
  @milestones.notices.07
  Scenario: A server tells once, also who works in another repository
    Given a server, with a work recorded in one repository about an item of another
    When the item is marked changed in its repository
    Then the holder hears once with its next answer

  # canon: {"schema":1,"at":"2026-12-26T02:15:45Z","actor":{"agent_id":"Notices"}}
  @case:failure
  @flow:canon-0-66-milestones.F4
  @milestones.notices.08
  Scenario: A repository that says nothing of items hears nothing
    Given a repository without a line about an item
    When a holder reads its work
    Then the answer has no notice and no item that was not looked at

  # canon: {"schema":1,"at":"2026-12-26T04:36:39Z","actor":{"agent_id":"Notices"}}
  @case:edge
  @flow:canon-0-66-milestones.F4
  @milestones.notices.09
  Scenario: A database of an earlier build gets what it lacks and the holder hears
    Given a works database that an earlier build of the same version left without the notes of what was told
    When an item of a held work is marked changed and its holder calls
    Then the database is made whole and the holder is told
