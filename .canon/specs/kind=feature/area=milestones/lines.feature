Feature: milestones lines
  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.lines.01
  Scenario: The state of an item names the line or the work it stands on
    Given items of a design with no line about them
    When one is put off, worked on, dropped and said to be back, and another is marked as nothing to build
    Then each state follows, names the line or work it stands on, and the list can be filtered by state

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.lines.02
  Scenario: A deferral whose day has passed leaves the item open
    Given an item that was put off until a day that has passed
    When the items are listed
    Then the item is open and stands on nothing

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.lines.03
  Scenario: A built item keeps what was built under a new name and is in work again with a new work
    Given an item that a finished work built
    When it gets a new name by a line and then a new work opens on it
    Then it is built under the new name and then in work, while an item said to be changed into another is open and not looked at

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.lines.04
  Scenario: Of the survey rows about an item the last one counts
    Given surveys that have a row for the same item, under its old or its new name
    When the items are listed after each survey
    Then the last row decides whether the item is built, and a row that is not applicable shows nothing built

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F2
  @milestones.lines.05
  Scenario: A section is built when every scenario right below it is proven, reviewed and shipped
    Given a section with two scenarios that have evidence in an approved change
    When they are reviewed one after the other and the change ships
    Then the section is built only when both are reviewed and shipped, and the section above it stays open

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.lines.06
  Scenario: A section that moved keeps the scenarios that link its old place
    Given a built section whose scenarios link it in its first file
    When it moves to another file, gets a new name by a line and leaves the folder of the first file
    Then it stays built by the same scenarios, which are named as not looked at once it is marked changed

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.lines.07
  Scenario: A repository without lines answers as before
    Given a repository that has said nothing about its items
    When the items are listed
    Then an item is open with no grounds and no record of lines is written

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F2
  @milestones.lines.08
  Scenario: A line that does not read is named and hides no other
    Given a good line and a broken line file
    When the items are listed
    Then the broken file is named as not compared and the good line still counts

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F2
  @milestones.lines.09
  Scenario: Opening and listing works reads no line
    Given a repository with many lines about its items
    When a work is opened, the works are listed and the items are listed
    Then only listing the items reads the lines

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F3
  @milestones.lines.10
  Scenario: A line says where an item went and a later line wins
    Given a branch that rewrites the design so that two items are gone
    When each is said to be the same as, split into or dropped for new items
    Then every line is recorded with its author and commit, and a later line wins without removing an earlier one

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.11
  Scenario: A line that nobody could follow or check is refused
    Given a branch that rewrites the design
    When a line names a missing item or an unknown id, leaves a needed value out or blank, or gives a day that has passed
    Then each call is refused and no line is written

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.12
  Scenario: A line that leads back is refused until the old item is said to be back
    Given an item said to be the same as another
    When the other one is said to be the same as the first
    Then it is refused with the call that says the first is back, and is taken after that call

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.13
  Scenario: A word about an id that went elsewhere is refused with where it went
    Given items that were renamed, changed into another, split or dropped
    When the old id is put off or marked
    Then each call is refused and says the ids it has now or that it was dropped

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F3
  @milestones.lines.14
  Scenario: A source that leaves the settings is dropped with one line
    Given a work about an item of a source that a branch takes out of the settings
    When the source is dropped with a decision
    Then one line speaks for the whole source and names the work, and an item cannot be named with it

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.15
  Scenario: Dropping a source drops only what is gone
    Given a source that is still in the settings
    When dropping it is tried, then done after it left the settings, and then it returns with another design
    Then the first call is refused, the new items are open and can be put off, and the old ones stay dropped

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.lines.16
  Scenario: A retired id hands its results on until a line says otherwise
    Given a finished work about an id that the source file has retired in favor of another
    When the items are listed, and then a line says the old id changed into a third item
    Then the named item is built first, and then it is open while the third item is not looked at

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.17
  Scenario: A repeated call with the same key records one line
    Given a call with an idempotency key that recorded a line, locally or on a server
    When the call is repeated, and then the key is used for another call
    Then the repeat answers with the first line and writes nothing, and the other call is refused

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.lines.18
  Scenario: An item that left the default branch is found where the given range begins
    Given an item that was removed by a commit on the default branch
    When a line about it is given without a range, with a wrong range and with the range that removed it
    Then only the range that removed it finds the item, and the other calls are refused

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.lines.19
  Scenario: A line that git would ignore is refused with the rule to change
    Given an ignore rule that would leave the lines out of git
    When a line is recorded
    Then it is refused and the hint names what to keep

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F4
  @milestones.lines.20
  Scenario: A changed item names who is affected until somebody looks
    Given an item with works, a scenario and a milestone about it
    When it is marked changed with a decision and the holder of its work says they looked
    Then the answer names the works, scenarios and milestones, and the work is no longer named as not looked at while the scenario still is

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F4
  @milestones.lines.21
  Scenario: Only the holder looks for a held work
    Given a changed item with a held work about it
    When somebody else says they looked for that work, or it is said for an item the work is not about
    Then both are refused, and once nobody holds the work anybody may say it

  # canon: {"schema":1,"at":"2026-12-26T07:32:00Z","actor":{"agent_id":"canon-scenarios-066","role":"implementer"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F4
  @milestones.lines.22
  Scenario: A part that keeps the id of a split item is looked at again too
    Given an item that a finished work built
    When it is split into a part that keeps its id and a new part
    Then the work is named as not looked at on both parts until somebody looks
