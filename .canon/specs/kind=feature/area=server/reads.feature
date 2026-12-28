Feature: server reads
  # canon: {"schema":1,"at":"2026-12-28T20:27:32Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}

  # canon: {"schema":1,"at":"2026-12-28T20:27:32Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-73-server-load.F1
  @server.reads.01
  Scenario: A read of works that nothing changed starts no canon and gives the same bytes
    Given a canon server with works, one of them read and all of them listed
    When the same session reads and lists them again, as JSON and as text
    Then no canon process starts, and each answer has the bytes of the first

  # canon: {"schema":1,"at":"2026-12-28T20:27:33Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.02
  Scenario: After every write about a work the next read is what a new server would say
    Given two repositories on a canon server, and works of both that were just read
    When each write operation about works that the server offers is called once
    Then the next read and list of each work are byte for byte those of a server that keeps nothing
    And an operation the server offers and the test does not know fails the test

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.03
  Scenario: A kept answer about a private work goes to nobody who may not read it
    Given a private work that a token with the right to write has just read and listed
    When a token that only reads asks for the same, and then in the other order
    Then its answers name the work without its title, its items or its holder
    And the first token still gets all of them

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.04
  Scenario: What moves by itself ends a kept answer
    Given a kept answer that shows who holds a work and when he last called
    When the holder calls again, or stays away for longer than the works may be silent
    Then the next read starts canon and shows the new time, or that the holder is silent

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.05
  Scenario: A former holder is told of a take-over although the answer is kept
    Given a work that was taken over from a session, and an answer another session has read since
    When the former holder reads the same work
    Then his answer says who took the work over
    And neither the other session nor his next read is told so

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.06
  Scenario: A new record or a pushed branch ends a kept answer
    Given a kept answer about a work that names a branch
    When evidence is recorded in the repository, or the branch is merged on the code host and the server has fetched it
    Then the next read starts canon, and names the commit of the merge

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.07
  Scenario: Kept answers stay within their bound
    Given answers that together are larger than the server may keep
    When they are read one after the other
    Then those that were not used for the longest time are dropped, and what is kept never exceeds the bound
    And an answer that was dropped is computed again
