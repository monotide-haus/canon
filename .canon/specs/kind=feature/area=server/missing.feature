Feature: server missing
  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F4
  @server.missing.01
  Scenario: The list names each missing write and marks what could stop a change
    Given a git host that was put back by two writes, a review that asked for a revision and an open blocker
    When an agent runs `canon records missing`
    Then it lists both writes with their records and names the commit the server keeps them in
    And the review and the blocker are marked and wait to be written again

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F4
  @server.missing.02
  Scenario: Only a newer record of the same kind closes an open one
    Given a missing review that refused a brief and a missing blocker
    When another finding and a review of another change are written
    Then both still wait to be written again
    And a new review of that brief and the same finding close them

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.missing.03
  Scenario: A note that cannot be read fails the list and the gate
    Given a commit the server keeps whose note does not say what it holds
    When an agent runs `canon records missing` and `canon gate check`
    Then the list is refused and the gate is unverifiable
    And neither says that nothing is missing

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.missing.04
  Scenario: The gate stops the touched change and judges another as usual
    Given a missing review that refused a change
    When the gate judges that change and another one
    Then the first is unverifiable and says why, who ends it and which command shows the list
    And the other passes

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.missing.05
  Scenario: A missing change of the policy stops every change
    Given a missing edit of the policy
    When the gate judges any change
    Then it is unverifiable

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.missing.06
  Scenario: A link that only a missing write holds still stops its pull request
    Given a change whose link to a pull request is among the missing writes
    When the gate judges that pull request
    Then it is unverifiable and names the change
    And it does not answer that no change is linked

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F4
  @server.missing.07
  Scenario: The reads say how many writes are missing and where they are kept until the operator has settled it
    Given a git host that was put back by two writes
    When an agent runs `canon status` or reads a change
    Then the answer has the number of writes and the commit that keeps them
    And after the operator's confirmation no answer speaks of it

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F4
  @server.missing.08
  Scenario: Where nothing is missing no answer speaks of it
    Given a repository whose records were never put back
    When an agent lists the missing records, reads and asks the gate
    Then the list is empty and the other answers are as before
    And where no server is, tags of that name in a repository change no answer

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F4
  @server.missing.09
  Scenario: Each time the host was put back is settled on its own
    Given a git host that was put back twice
    When the operator has confirmed the first
    Then only the second is listed and stops its change

  # canon: {"schema":1,"at":"2026-12-24T02:22:57Z","actor":{"agent_id":"RecordsMissing","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F4
  @server.missing.10
  Scenario: A closed change holds nothing back and a missing drop does
    Given a missing drop of one change and a missing refusal of another
    When the other change is dropped
    Then only the missing drop waits to be written again
