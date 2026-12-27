Feature: server archive
  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.01
  Scenario: Old evidence goes to the lake and a summary stays
    Given evidence files in the archive, some of them there for longer than keepDays
    When the server sends old evidence
    Then the lake has each record of the old files once, with the text it had
    And one commit puts a summary in the place of each file, and the gate answers as before
    And evidence in force, younger files, reviews and findings stay as they are

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.02
  Scenario: A server killed at any step loses no record and sends none twice
    Given a server that is killed in the middle of a part, after the last part, before the commit, in it and after it
    When the server starts again and sends old evidence
    Then every original is in the lake once, and the repository has each record as an original or a summary
    And the gate answers as before

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.03
  Scenario: A lake that does not answer changes nothing
    Given a lake that fails, or gives back fewer records, a record twice or another text
    When the server sends old evidence
    Then the records in git stay as they are, and the error says which
    And reads and writes of the repository go on, and the next run sends all of it

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.04
  Scenario: Nobody waits for the upload
    Given a run that is sending records
    When a client writes and another one reads
    Then both are answered before the run is done, and the run is not disturbed

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.05
  Scenario: Two runs at once send a record once
    Given a run that is sending records
    When another run starts on the same data, or another server is faster in the lake
    Then the first is refused, and the second looks again before it adds

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.06
  Scenario: The address and the keys are in no argument, environment, log or error
    Given a DuckDB that repeats what it was told in its error
    When a run fails
    Then the error has the step and the cause in words of the server
    And the arguments and the environment of DuckDB have none of the secrets, and no text of a record is in its script

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.07
  Scenario: A record somebody changed is not sent
    Given an archived file whose record does not have its digest, or that canon refuses for another reason, or that is not named as its bytes say
    When the server sends old evidence
    Then that file stays and the report names it, and the others go
    And the gate gives the same violations as before

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F5
  @server.archive.08
  Scenario: The history shows a moved record as it was written
    Given a repository whose old evidence was moved
    When canon query --history asks for evidence, also from a time on
    Then the answer is the one from before the move, byte for byte
    And nothing of the fetched records stays on the disk

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F5
  @server.archive.09
  Scenario: A history with the lake down is refused
    Given a repository whose old evidence was moved
    When the lake does not answer, or is busy for too long, or four other queries have its records on the volume
    Then canon query --history answers UPSTREAM_UNAVAILABLE and no record
    And the same query without --history, and the history of other kinds, answer as before

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.10
  Scenario: Without the setting nothing changes
    Given a server whose settings have no archive
    When evidence is superseded and the history is asked for
    Then no DuckDB runs, the data folder has no new file and the archive has the originals

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.11
  Scenario: A lost lake is filled again from the history
    Given a lake that lost its records after a move
    When the operator runs canon-server archive with --refill
    Then the lake has each original once, and the repository has no new commit
    And a summary that is not as canon wrote it stops the run, which names it

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F4
  @server.archive.12
  Scenario: Records on a git host are moved in a commit the host has
    Given a repository whose records live on a git host
    When the server sends old evidence and the host does not take the commit
    Then the originals stay, and the next run puts the summaries on the host

  # canon: {"schema":1,"at":"2026-12-27T20:52:23Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-69-archive-retry.F1
  @server.archive.13
  Scenario: A run that failed is tried again and is not the run of the day
    Given a lake whose catalogue does not answer when the server starts
    When it answers a little later
    Then the server sends the old evidence without being asked, each record once
    And only the run that succeeded is noted as the run of the day
