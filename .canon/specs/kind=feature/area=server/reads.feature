Feature: server reads
  # canon: {"schema":1,"at":"2026-12-28T20:27:32Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}

  # canon: {"schema":1,"at":"2026-12-28T20:27:32Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-73-server-load.F1
  @server.reads.01
  Scenario: A read of a work that nothing changed starts no canon and gives the same bytes
    Given a canon server with a work that was just read
    When the same session and another one read it again, as JSON and as text
    Then no canon process starts, and each answer has the bytes of the first
    And neither a work about something else nor a new finding changes that

  # canon: {"schema":1,"at":"2026-12-28T20:27:33Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.02
  Scenario: After every write about a work the next read is what a new server would say
    Given two repositories on a canon server, and works of both that were just read
    When each write operation about works that the server offers is called once
    Then the next read of each work is byte for byte that of a server that has just started
    And an operation the server offers and the test does not know fails the test

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.03
  Scenario: A kept answer about a private work goes to nobody who may not read it
    Given a private work that a token with the right to write has just read
    When a token that only reads asks for the same, and then in the other order
    Then its answers name the work without its title, its items or its holder
    And the first token still gets all of them

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.04
  Scenario: A kept answer shows the last call of the holder and his silence as they are at that second
    Given a kept answer that shows who holds a work and when he last called
    When the holder calls again, or stays away for longer than the works may be silent
    Then the next read shows the new time without a run of canon, or that he is silent
    And it is byte for byte what a server that has just started says at that second

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.05
  Scenario: A session is told what waits for it although the answer is kept
    Given a work that was taken over from a session, and an answer another session has read since
    When the former holder reads the same work
    Then his answer says who took the work over
    And neither the other session nor his next read is told so
    And a holder is told in the same way that an item of his work means something else now

  # canon: {"schema":1,"at":"2026-12-28T20:27:34Z","actor":{"agent_id":"server-reads","role":"planner","session_id":"server-reads-1"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.06
  Scenario: A merged branch ends a kept answer
    Given a kept answer about a work that names a branch
    When the branch is merged on the code host and the server has fetched it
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

  # canon: {"schema":1,"at":"2026-12-29T02:25:16Z","actor":{"agent_id":"server-reads","role":"planner"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-73-server-load.F1
  @server.reads.08
  Scenario: Records no run of the server wrote end every kept answer
    Given kept answers about two works, and a session that has been told all that waited for it
    When another process takes one of the works over from that session, in the same records
    Then the next read of the other work starts canon, and tells the session who took over
    And every answer is that of a server that has just started

  # canon: {"schema":1,"at":"2026-12-29T02:25:16Z","actor":{"agent_id":"server-reads","role":"planner"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.09
  Scenario: A kept answer ends when time alone can change it
    Given an answer kept late on a day
    When the day ends in UTC and nothing else moved
    Then the next read starts canon
    And an answer that a policy judged by the age of a record is not kept at all

  # canon: {"schema":1,"at":"2026-12-29T02:25:16Z","actor":{"agent_id":"server-reads","role":"planner"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-73-server-load.F1
  @server.reads.10
  Scenario: A dry run and a refused write leave the kept answers
    Given a kept answer that a session has read
    When the same session previews a write, and tries one that is refused
    Then its next read gets the kept answer, and no canon process starts
