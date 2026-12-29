Feature: server import
  # canon: {"schema":1,"at":"2026-12-28T20:27:35Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}

  # canon: {"schema":1,"at":"2026-12-28T20:27:35Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-73-server-load.F3
  @server.import.01
  Scenario: An import asks for the commits its evidence names many at a time
    Given a repository whose records name 300 commits that no branch holds
    When it is imported
    Then every commit is there, and the code host was asked at most five times for objects

  # canon: {"schema":1,"at":"2026-12-28T20:27:35Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F3
  @server.import.02
  Scenario: A commit the code host lacks costs one more question and no other commit
    Given 300 named commits, two of which the code host does not have
    When the repository is imported
    Then the other 298 are there, and missingCommits names the two with a file each
    And there is at most one more question for each of the two

  # canon: {"schema":1,"at":"2026-12-28T20:27:35Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F3
  @server.import.03
  Scenario: A token that runs out during an import is replaced
    Given a code host that refuses a token after some requests, and an app that has a new one by then
    When a repository is imported
    Then the import ends with every commit
    And no error, setting or argument holds a token

  # canon: {"schema":1,"at":"2026-12-28T20:27:35Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F3
  @server.import.04
  Scenario: An import that breaks leaves no repository
    Given a code host that stops to answer while the named commits are fetched
    When the repository is imported
    Then the import fails, and the server has no repository and no part of one
    And the same import passes once the host answers

  # canon: {"schema":1,"at":"2026-12-29T02:25:16Z","actor":{"agent_id":"server-reads","role":"planner"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F3
  @server.import.05
  Scenario: A code host that does not say which commit it lacks is asked for fewer
    Given 300 named commits, two of which the code host does not have, and a refusal that names neither
    When the repository is imported
    Then the other 298 are there, and missingCommits names the two
    And each of the two costs no more questions than halving 256 commits down to one takes
