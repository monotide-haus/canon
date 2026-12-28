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
    Then the whole source passes with its one line, its return is refused until one call says the items are back, a new item is just new, and the later loss is refused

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
    Given a section that loses a sentence and a table, sections that lose one sentence of ten and one of nine, and a milestone that stops naming an item
    When gate check --diff is run
    Then it passes, lists what a section that lost more than a tenth of its sentences and rows lost, counts what a section that lost a tenth or less lost without listing it, and tells the item the milestone names no more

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

  # canon: {"schema":1,"at":"2026-12-26T05:08:11Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.08
  Scenario: What the default branch gained since the fork is not the change's loss
    Given a branch that deletes sections and a default branch of origin that gained one since the fork
    When gate check --diff is run with two dots, with three dots, against the working tree and for a push
    Then only what the branch deleted is refused, and a push is judged from the commit before it

  # canon: {"schema":1,"at":"2026-12-26T05:08:11Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.gone.09
  Scenario: The lines of one keyed move are all read and a repeat answers them
    Given sections that get a new id
    When items replace --moved is run with an idempotency key, the gate is run, and the same call is repeated
    Then every line is read, the gate passes, and the repeat answers the same lines and writes none

  # canon: {"schema":1,"at":"2026-12-26T05:08:11Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:failure
  @flow:canon-0-66-milestones.F3
  @milestones.gone.10
  Scenario: A word that ends at no item is not said
    Given an id said to be the same as another in a branch
    When the other id is renamed once more in that branch
    Then the first id is refused because what is said of it leads to no item, until a line names one that is there

  # canon: {"schema":1,"at":"2026-12-26T05:08:11Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.11
  Scenario: A chapter that moves back passes with one call
    Given a chapter that moved to another file with its lines merged
    When a change moves it back and items replace --moved is run
    Then the refusal names the call that says the old ids are back first, and the one run writes both lines of each section

  # canon: {"schema":1,"at":"2026-12-26T05:08:11Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.12
  Scenario: A roadmap that does not read at the base costs the notice alone
    Given a roadmap that does not read at the base of the range
    When gate check --diff is run
    Then it passes and says once that the items of milestones were not compared

  # canon: {"schema":1,"at":"2026-12-26T05:18:31Z","actor":{"agent_id":"canon-gone-066"}}
  @subject:milestones
  @case:edge
  @flow:canon-0-66-milestones.F3
  @milestones.gone.13
  Scenario: A dry run of any form says the line and writes nothing
    Given a branch that takes items away
    When items replace is run with --dry-run for one item, for a dropped source and for a source that came back
    Then each says the lines it would write without an id, writes nothing, and is refused as the real call is
