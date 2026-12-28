Feature: directives state
  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.state.01
  Scenario: What happens last to a directive decides its state
    Given a directive that works name and lines speak of, in each order the review of the design found wrong
    When the works open, end and are withdrawn and the lines are written in that order
    Then each order gives the state a reader expects

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F2
  @directives.state.02
  Scenario: The items a directive is settled into decide by the first row that fits
    Given a directive settled into two items
    When each of the two is in work, built, put off, dropped, open or has nothing to build
    Then the directive has the state of the first row of the table that fits

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.state.03
  Scenario: A later line wins and a repository replaces its own
    Given lines about one directive in two repositories
    When one repository settles it again into another item and that item is built
    Then the replaced item no longer counts and the directive is done

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.state.04
  Scenario: A settled item keeps its time under another name
    Given a directive settled into an item that was built and then renamed
    When it is settled again into the new name
    Then it stays done

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.state.05
  Scenario: The answer tells what decides from what is only beside
    Given a part with a finished build, a study and a withdrawn work, and a finished work on the whole
    When the part is judged
    Then the build decides and the others are beside it, each with the number it names

  # canon: {"schema":1,"at":"2026-12-26T08:37:37Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.state.06
  Scenario: Of two lines of one moment the one with the later record id counts
    Given two repositories that said different things of one directive at the same moment
    When the directive is asked for
    Then the line with the later record id decides, whichever repository is read first

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F1
  @directives.state.07
  Scenario: A whole says what of its parts was not read
    Given a directive with two parts settled into an item whose source does not read
    When the whole directive is asked for
    Then it is unknown and the answer names the item once
