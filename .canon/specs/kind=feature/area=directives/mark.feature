Feature: directives mark
  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F2
  @directives.mark.01
  Scenario: A settled directive is done once its item is built
    Given a directive settled into a section with one below it
    When works build both
    Then it goes from settled to done and nobody writes a line for it

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.mark.02
  Scenario: An item of another repository is refused with the repository to call it in
    Given a repository with a design
    When a directive is settled into an item of another repository
    Then the call is refused as not settled here and the hint names the repository and the call

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.mark.03
  Scenario: Each word asks for what it rests on
    Given a repository with a design
    When a mark lacks its item, decision or reason, has an empty one or one of another word
    Then the call is refused and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.mark.04
  Scenario: An item that was built before is named
    Given two items, one of them built
    When a directive is settled into both and the other is built
    Then the answer names the first with the call that ends the directive, which stays settled

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.mark.05
  Scenario: The empty place of a form is no reason
    Given a reason that is only the placeholder of the printed form
    When a directive is marked with it
    Then the call is refused at the reason

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.mark.06
  Scenario: A line git would ignore is refused
    Given a repository whose .gitignore leaves the ledger out
    When a directive is marked
    Then the call is refused with the line to add, and goes through once it is there

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.mark.07
  Scenario: A repeat records nothing new
    Given a mark with a key
    When it is called again, and once as a dry run
    Then one line is there

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.mark.08
  Scenario: An item that is not there or was dropped takes no directive
    Given a design with a dropped item
    When a directive is settled into it, and into one that never was
    Then both calls are refused at the item

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.mark.09
  Scenario: Only a repository with a line about a directive is told to keep them
    Given a repository whose gitignore names the kinds of records it keeps
    When canon init-check and canon init run before there is a line about a directive and after
    Then only after is the line of the gitignore asked for and added
