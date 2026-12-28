Feature: directives parts
  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F1
  @directives.parts.01
  Scenario: A part ends in a slash and a count from one
    Given numbers of many forms
    When each is read
    Then only one that ends in a slash and a count from one is a part of the number before it

  # canon: {"schema":1,"at":"2026-12-26T08:00:12Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F1
  @directives.parts.02
  Scenario: A number with a prefix is refused with the number to write
    Given a number given as directive:41
    When an argument takes it
    Then it is refused and the hint has the number alone
