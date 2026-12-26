Feature: milestones sources
  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F1
  @milestones.sources.01
  Scenario: With ids per file a name has to be unique in its own file only
    Given two design files that have headings with the same ids, in a source that says ids: file
    When the items are listed, and then one file gets the same id twice
    Then each section is its own item named after its file, a link points at the section of the file it names, and the double id is refused with both places

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F1
  @milestones.sources.02
  Scenario: A file path that cannot stand in an item id is refused with ids per file
    Given a source that says ids: file
    When a file with a space or a hash sign in its path gets a heading with an id
    Then the items are refused with the file and the line

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F1
  @milestones.sources.03
  Scenario: A star reads the list inside every entry of an outer list
    Given a JSON file with a list of screens that each have a list of states
    When the states are read with a star in the list path
    Then every state is an item, and it is below its screen only when the screens are a source too

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F1
  @milestones.sources.04
  Scenario: A list path with a star that cannot be read is refused with the place
    Given a list path with two stars or a parent setting, or one that does not fit the file
    When the items are listed
    Then each is refused with the setting or the place in the file that is wrong

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F1
  @milestones.sources.05
  Scenario: Retired ids are counted and say where they went
    Given a source that names the members of its file that keep retired ids
    When the items are read and listed
    Then the retired ids are not items, their number is said, and each names the items it went to when the file says so

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F1
  @milestones.sources.06
  Scenario: Retired ids that cannot be read and a setting on the wrong kind of source are refused
    Given retired members of the wrong shape, a retired setting on headings and ids per file on a JSON list
    When the items are listed
    Then each is refused with the place or the setting that is wrong

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F1
  @milestones.sources.07
  Scenario: The items of a commit are read with the settings of that commit
    Given a commit with item sources and a working tree whose settings have changed since
    When the items of that commit are read
    Then they are the ones its own settings and files give, and a commit without settings has no source
