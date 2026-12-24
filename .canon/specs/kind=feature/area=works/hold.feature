Feature: works hold
  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.01
  Scenario: Of two claims at once one holds
    Given an open work that nobody holds
    When two agents claim it at the same time
    Then one holds it, and the other is refused with the name of the holder

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F3
  @works.hold.02
  Scenario: A save after the hand-over is refused
    Given a work that was handed over, and a draft the receiver saved
    When the former holder saves with the earlier number
    Then it is refused, and the receiver's draft is unchanged

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F3
  @works.hold.03
  Scenario: The receiver goes on from the draft and the rows left
    Given a work with a list, a saved draft and some rows done
    When its holder hands it over with a brief and the receiver claims it
    Then the receiver gets the brief, the draft and the rows left
    And the number of the hold is higher than before

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F3
  @works.hold.04
  Scenario: The end of a session frees what it holds
    Given a session that holds two works, and another session that holds one
    When the client says that the first session has ended
    Then its two works can be claimed, and each says that the hold ended with the session
    And the work of the other session is still held

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.05
  Scenario: A silent hold is free for another, and its holder goes on when back first
    Given a hold whose session made no call for longer than the setting
    When another agent claims the work
    Then that agent holds it with a higher number, and a save of the former holder is refused
    And when the former holder saves before anybody claimed it, it goes on with its number

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F3
  @works.hold.06
  Scenario: A work written down without the server opens once
    Given a work an agent opened while the server was stopped, kept on the machine
    When the server runs again and the client sends it twice
    Then the work is open once, with the id it had on the machine

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F3
  @works.hold.07
  Scenario: A draft that comes too late stays on the machine
    Given a holder who saved a draft while the server was stopped, and another agent who took over the work after it ran again
    When the draft is sent
    Then it is refused, and it is still on the machine
    And the draft of the new holder is unchanged

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.08
  Scenario: Without a server a hold is known in this folder alone
    Given a repository without a server
    When an agent claims a work
    Then it holds the work, and the answer says that the hold is known in this folder alone
    And a private work is refused there

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.09
  Scenario: A lost database is read again from the records
    Given works that were opened, answered, handed over, put to a person as a question, and closed
    When the database is deleted and the server starts again
    Then every one of these events is shown as before
    And the next hold has a higher number than any in the records

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:happy
  @flow:canon-0-64-works.F3
  @works.hold.10
  Scenario: A question to a person ends with its answer
    Given a work with a question to a person
    When the answer is written on the work
    Then the work shows the question with its answer, and waits for nothing
    And the same holds for something it waited for and a work it blocked

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.11
  Scenario: Claims and drafts make no record
    Given an open work
    When an agent claims it, saves ten drafts and lets it go
    Then the repository's records have the same last commit as before

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:edge
  @flow:canon-0-64-works.F3
  @works.hold.12
  Scenario: A live hold is taken over with a reason
    Given a work held by a session that called canon a minute ago
    When another agent takes it over with a reason
    Then that agent holds it with a higher number, and the reason is in the records
    And the next answer to the former holder says who took the work over and why

  # canon: {"schema":1,"at":"2026-12-24T22:43:31Z","actor":{"agent_id":"canon-planner-064","role":"planner"}}
  @subject:works
  @case:failure
  @flow:canon-0-64-works.F3
  @works.hold.13
  Scenario: A live hold is not taken over without a reason
    Given a work held by a session that called canon a minute ago
    When another agent takes it over without a reason
    Then it is refused, and the holder, the number and the records are unchanged
