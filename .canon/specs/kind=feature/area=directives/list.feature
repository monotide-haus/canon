Feature: directives list
  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F3
  @directives.list.01
  Scenario: Each number is answered once in the order asked
    Given numbers with one twice, and a document with 130
    When the list is asked for
    Then each has one line in order, and the document is cut into pages of 100

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F3
  @directives.list.02
  Scenario: A call without a number is refused
    Given a repository with works
    When the list is asked for with no number
    Then it is refused, since canon knows no list of directives

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F3
  @directives.list.03
  Scenario: What is left is open, settled or unknown
    Given directives in each state
    When the list is asked for with --left and with one state
    Then each shows exactly those, and a work that does not read moves the answered ones to what is left

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F3
  @directives.list.04
  Scenario: A line that does not read makes every state but in work unknown
    Given a line about a directive that is no JSON
    When the list is asked for
    Then the directive in work stays so and every other is unknown with the file as the reason

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.list.05
  Scenario: Without a server the answer names the one repository it read
    Given a repository without a server
    When the list is asked for
    Then the answer names the repository, and on a server it does not

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.list.06
  Scenario: What was not read is named once however many lines it concerns
    Given a work and a source of items that do not read, and several directives they concern
    When the directives are listed
    Then the answer names each of the two once and each line says how many concern it

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.list.07
  Scenario: A page looks only at its own lines
    Given three directives, the last of them settled into an item that does not read
    When they are listed two on a page
    Then the first page says of nothing that it was not read, and the second does

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.list.08
  Scenario: A number that holds a tilde is found by its own letters
    Given lines about a~b, a/b and c/d
    When each is asked for by its id
    Then a~b answers about a~b, c~d about c/d, and a/b is listed without an id

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F3
  @directives.list.09
  Scenario: A number no id can hold is shown in full by the list
    Given a directive with the number #41 that is settled into an item
    When directives get is called with it, and then the list the refusal names
    Then the call is refused and the list shows each item that counts
