Feature: works search
  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F1
  @works.search.01
  Scenario: Every repository answers each word with a line
    Given a server that knows twenty repositories, three of them with a work that has the word
    When an agent runs canon works search with two words
    Then the answer has twenty lines for each word
    And a repository without a match has a line that says so

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F1
  @works.search.02
  Scenario: A repository that cannot be read has a line that says so
    Given a server that knows twenty repositories, one of which cannot be read
    When an agent runs canon works search
    Then the answer has twenty lines, and the line of that repository says it was not read
    And the lines of the others are as they are without the failure

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F1
  @works.search.03
  Scenario: The result named as current is shown first
    Given an item with two finished results, the older one named as the current one
    When an agent searches for that item
    Then the current result is the first one shown, with a place to open it

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F1
  @works.search.04
  Scenario: A repository the token does not cover is counted and not shown
    Given a token for two of three repositories, and a work with the word in the third
    When its holder searches for the word
    Then two repositories have a line, and one line says how many the token does not cover
    And nothing of the third repository's name or work is in the answer

  # canon: {"schema":1,"at":"2026-12-24T22:43:30Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F1
  @works.search.05
  Scenario: A word of two characters is found
    Given a work whose title has a Korean word of two characters
    When an agent searches for that word
    Then the work is in the answer
