Feature: directives works
  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.works.01
  Scenario: A work on one part moves that part alone
    Given a directive with two parts
    When a work that names the first opens and ends with a result
    Then the first goes from open to in work to done, and the second stays open

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F1
  @directives.works.02
  Scenario: A work on the whole finishes no part
    Given a part that is open and a work on the whole directive
    When that work ends with a result
    Then the part is open with the work beside it, and the whole is not done

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F1
  @directives.works.03
  Scenario: A study, a survey or what was passed on finishes nothing
    Given finished works of each kind and one that came from another tool
    When the numbers they name are asked for
    Then only a build, a documentation or a fix that delivered makes one done, and the others are shown beside

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.works.04
  Scenario: What was opened again forgets what came before
    Given a directive that a work finished
    When a line opens it again, and then one opens the whole
    Then it is open each time, and the work is shown beside it

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F1
  @directives.works.05
  Scenario: A recorded prefix is read away and none is written
    Given a record of an earlier version with directive: before the number
    When the number is asked for, and calls give one with the prefix
    Then the record counts, and each call is refused with the number to write

  # canon: {"schema":1,"at":"2026-12-26T08:36:01Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.works.06
  Scenario: A work of no repository that has the directive as its target counts
    Given an open work for no repository with directive: and the number of a part as its target
    When it ends with a result
    Then the part goes from in work to done, and the other part stays open
