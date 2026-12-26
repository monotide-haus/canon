Feature: directives server
  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F2
  @directives.server.01
  Scenario: Items of two repositories count together
    Given a directive settled into an item in each of two repositories
    When one is built and then the other
    Then it is settled and then done, wherever it is asked

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F1
  @directives.server.02
  Scenario: A work of another repository counts
    Given a work of one repository that names a directive and an item of the other
    When it opens and ends
    Then both directives are in work and then done

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F3
  @directives.server.03
  Scenario: A repository that was not read makes it unknown and left
    Given a server that cannot read one of two repositories
    When what is left is asked for
    Then the answered and the unknown numbers are unknown with the name of the repository

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:failure
  @flow:canon-0-67-directives.F3
  @directives.server.04
  Scenario: A closed repository counts only where it names the number
    Given a repository the caller may not read that names some numbers
    When those and others are asked for
    Then the named ones are unknown with a count, the others are not, and the repository is not named

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.server.05
  Scenario: A private work counts for whoever may write there
    Given a private work that names a directive
    When it is asked for by one who may write there and one who may not
    Then the first sees it in work, and the second sees open and one work not counted

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:happy
  @flow:canon-0-67-directives.F3
  @directives.server.06
  Scenario: What another repository settled is read before the answer
    Given a server of two repositories
    When one settles a directive into its item and a work of the other builds it
    Then the answer in the other follows each step at once

  # canon: {"schema":1,"at":"2026-12-26T08:00:13Z","actor":{"agent_id":"canon-directives-067","role":"implementer"}}
  @subject:directives
  @case:edge
  @flow:canon-0-67-directives.F3
  @directives.server.07
  Scenario: Only a repository with a settled line is read again for other records
    Given a repository without a settled line, and then with one
    When a record that is no work is written there
    Then it is read again only once a line settles a directive
