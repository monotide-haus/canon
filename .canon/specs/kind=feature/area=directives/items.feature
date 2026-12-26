Feature: directives items
  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F2
  @directives.items.01
  Scenario: A settled item is followed to what it became
    Given a directive settled into an item that is split in two
    When the first and then the second part is built
    Then it is done after the second

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F2
  @directives.items.02
  Scenario: An item whose source does not read makes the directive unknown
    Given a directive settled into an item, and one that was answered
    When the design has the id of the item twice
    Then the first is unknown with the reason and the second is still answered

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.items.03
  Scenario: A scenario counts from when its change shipped
    Given a directive settled into a scenario
    When its change ships after the line, and another shipped before it and was evidenced again
    Then the first is done and the second stays settled

  # canon: {"schema":1,"at":"2026-12-26T09:54:53Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F2
  @directives.items.04
  Scenario: No work ends a directive settled into an entry built by scenarios alone
    Given a directive settled into an entry of a source with built_by: scenarios
    When a work about the entry ends with a result
    Then the directive stays settled, and it would be done if works could build the entry

  # canon: {"schema":1,"at":"2026-12-26T11:02:15Z","actor":{"agent_id":"canon-directives-067"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F3
  @directives.items.05
  Scenario: A state that comes from items names their works and when they moved
    Given a directive settled into two items
    When works about the items open and end
    Then its line names the works its state stands on, each once, and moved when the last of them did
