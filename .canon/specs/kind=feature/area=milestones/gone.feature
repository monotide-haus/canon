Feature: milestones gone
  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}

  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F3
  @milestones.gone.01
  Scenario: A deleted section is refused until a line says where it went
    Given a design with a section and a branch that deletes it
    When gate check --diff is run over the branch, and again after the section is said to be the same, changed, split or dropped
    Then it is refused with the four forms left blank, a blank form is refused, and each filled one passes with the number of ids that stayed

  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.gone.02
  Scenario: A gone id is refused on another item and is said to be back for once
    Given an id that was dropped by a line
    When a later change puts it on an item, says once that it came back, and removes it again
    Then the first use is refused until it is said, and the second removal needs a new line

  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.gone.03
  Scenario: A source that leaves the settings needs one line, which speaks for no later loss
    Given a source of items that a branch takes out of the settings
    When one line drops the source, the source is configured again and then loses an item
    Then the whole source passes with its one line, and the later loss is refused

  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:happy
  @flow:canon-0-66-milestones.F3
  @milestones.gone.04
  Scenario: Moved sections pass with one call and a section in two places is left
    Given sections that get a new id and a section that then stands in two places
    When items replace --moved is run with --dry-run and without it
    Then the sections with one place get a same line each, nothing is written by the dry run, and the other is left and named

  # canon: {"schema":1,"at":"2026-12-26T03:13:05Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.05
  Scenario: Lost sentences and unnamed milestone items are told and refuse nothing
    Given a section that loses a sentence and a table and a milestone that stops naming an item
    When gate check --diff is run
    Then it passes, and tells the sentences and rows that no item file has and the item the milestone names no more

  # canon: {"schema":1,"at":"2026-12-26T03:13:06Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.gone.06
  Scenario: A missing base fails, and a source that does not read there is named
    Given a range whose base commit is missing, and a source that does not read at the base or at the head
    When gate check --diff is run
    Then the missing commit fails, the source unread at the base is named and passed over, the one unread at the head fails, and a retired id needs no line and is no other item's

  # canon: {"schema":1,"at":"2026-12-26T03:13:06Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.07
  Scenario: The change that first names a source has nothing gone
    Given a change that writes items.sources for the first time
    When gate check --diff is run
    Then nothing is gone and nothing is said of the items
