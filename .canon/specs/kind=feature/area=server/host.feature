Feature: server host
  # canon: {"schema":1,"at":"2026-12-24T02:12:53Z","actor":{"agent_id":"SrvClient","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T02:12:53Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F2
  @server.host.01
  Scenario: A write is answered when the git host has it
    Given a repository whose records live on a git host
    When an agent writes a finding
    Then the host's branch holds its commit when the answer is out
    And the same call again gets the same answer and adds nothing
    And a call without an idempotency key is refused with INPUT_INVALID

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.02
  Scenario: A push the git host refuses leaves nothing, and the repeat is recorded once
    Given a git host that refuses the next push
    When an agent writes a finding
    Then the answer is UPSTREAM_UNAVAILABLE and the folder, its history and the host are as before
    And the same call again is recorded once

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.03
  Scenario: A write nobody confirmed is there once after a restart and a repeat
    Given a push whose answer is lost, once arrived and once not, and a host that then does not answer
    When the server restarts, the host comes back and the agent repeats the call
    Then the first answer is WRITE_CONFIRMATION_TIMEOUT, another write meanwhile is UPSTREAM_UNAVAILABLE, and reads show the confirmed state
    And there is one record after the repeat

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.04
  Scenario: A push that arrives after the caller was told that nothing was written is refused
    Given a push that got no answer and is not on the host
    When the server answers that nothing was written and the push arrives afterwards
    Then the host refuses the late push
    And the repeat is recorded once

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F2
  @server.host.05
  Scenario: Ten writes at once are ten commits and share a push
    Given a push that is on its way
    When ten agents write at once
    Then the history has ten more commits in order and fewer than ten pushes were made

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F2
  @server.host.06
  Scenario: A write that canon refuses between two others takes none of them along
    Given three writes that wait for the same push
    When canon refuses one of them
    Then the other two are recorded and that one gets canon's refusal

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.07
  Scenario: A shared push has one outcome, and the repeats make each record once
    Given three writes in one push
    When the host refuses it, or its answer is lost and the host does not answer
    Then all three get the same outcome
    And after a restart and three repeats there are three records

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.host.08
  Scenario: A git host that was put back wins, and every answer says so until it is confirmed
    Given a git host that is put back by two commits
    When the server looks at it
    Then the server's records are those of the host and every answer names two missing writes and where they are kept
    And a restart, a later write and an empty volume change nothing of that
    And after the operator's confirmation no answer speaks of it and the commits are still there

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.host.09
  Scenario: An emptied branch is neither taken nor filled until the operator says so
    Given a git host whose branch was removed
    When the server looks at it and an agent writes
    Then the branch stays empty, the write is refused and reads go on
    And after canon-server publish the host has the records and writes go through

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F6
  @server.host.10
  Scenario: An empty volume is filled from the git host with every answered write
    Given a server that starts with an empty volume
    When it looks at the git host
    Then it has every record and the commits they name, byte for byte
    And a restore from a backup is refused while the host has the records

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F5
  @server.host.11
  Scenario: With the git host down reads answer and no write is taken
    Given a git host that does not answer
    When an agent reads and writes
    Then the read answers and says so, and the write is refused
    And with the host back the same write goes through and the note is gone

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F1
  @server.host.12
  Scenario: Records of another history are not taken and nothing is pushed over them
    Given a git host whose branch shares no commit with the records
    When the server looks at it
    Then neither side changes and writes are refused

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F3
  @server.host.13
  Scenario: A file under another temporary name is the same write
    Given a file that an agent put under a key
    When the same bytes come again under another temporary name and the same key
    Then the answer is the first one and nothing is written

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F2
  @server.host.14
  Scenario: A read does not wait for a push and answers without its record
    Given a write whose push takes seconds
    When an agent reads meanwhile
    Then the read is answered before the push ends and without the new record

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-records-host.F1
  @server.host.15
  Scenario: A repository served before the setting goes to the git host without an import
    Given a repository the server had before the git host was in the settings
    When the server starts with the setting
    Then the host has the same commits and no import ran
    And an import whose push is refused leaves nothing on the server

  # canon: {"schema":1,"at":"2026-12-24T02:12:54Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F4
  @server.host.16
  Scenario: A commit pushed by hand is taken when it holds records
    Given a commit somebody pushed to the records by hand
    When the server looks at the host
    Then it takes a commit that holds records, and the next write follows it
    And it takes no commit without canon.yaml, with settings that name a place outside the repository, or with a link
    And it refuses writes until the host is put right

  # canon: {"schema":1,"at":"2026-12-24T02:30:47Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.17
  Scenario: A script run again from its start makes one file and one approval
    Given a script that puts a file from a new temporary file on each run and then approves a brief under a delegation
    When the git host refuses, loses the answer or loses the push at the first or at the second command, and the script runs again from its start
    Then there is one file and one approval in the end

  # canon: {"schema":1,"at":"2026-12-24T02:30:47Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F2
  @server.host.18
  Scenario: Three thousand held commits are one branch on the git host
    Given a repository whose records name 3,000 code commits
    When its records go to the git host
    Then the host has the branches main and pins and no other ref
    And a write that names one more commit moves pins forward, and an empty volume gets every held commit back

  # canon: {"schema":1,"at":"2026-12-24T02:30:47Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-records-host.F2
  @server.host.19
  Scenario: A commit that only a bundle has is handed over and held like any other
    Given a commit that no code host has
    When the operator fetches it from a bundle into the repository's folder
    Then a record can name it, and it is on pins and on a server that starts with an empty volume

  # canon: {"schema":1,"at":"2026-12-24T02:50:22Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.host.20
  Scenario: The operator cannot end the notice while a refusing review is missing
    Given a review that refused a change and that the git host lost when it was put back
    When the operator confirms the kept commit
    Then the server refuses and names the review, and every answer still says that a write is missing
    And a delegated approval of that change waits as long, and a person's own does not
    And after a new review of that change the confirmation is taken and no answer speaks of it

  # canon: {"schema":1,"at":"2026-12-24T02:50:50Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F3
  @server.host.21
  Scenario: Whatever step fails, no answer says that a record is not there when it is
    Given a write and a step of the server that fails, once before the push and twice after the git host has taken it
    And a push that fails before or after the git host said no, with a host that cannot be asked afterwards
    And a repeat that meets a failing server while its first attempt waits for the push
    When the agent gets the answer and repeats the call
    Then the answer says that nothing was written only when the host does not have the record
    And there is one record after the repeat

  # canon: {"schema":1,"at":"2026-12-24T02:57:12Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F4
  @server.host.22
  Scenario: The operator's command beside the live server takes no write away
    Given agents who write while their push is on its way
    When the operator runs canon-server publish on the same data folder again and again
    Then every write that was answered as done is on the git host, once

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.23
  Scenario: An attached file is on the git host before its record
    Given a repository with `attachments: lfs` whose records live on a git host
    When an agent attaches a video of up to 25 MiB and a picture to evidence
    Then the host's file store has both files, byte for byte, and the commit of the record holds pointers
    And the server serves the files themselves, after a restart too

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.24
  Scenario: A file the git host does not take leaves no record and takes no other write along
    Given a git host whose file store refuses a file, or does not answer
    When an agent attaches a file while others write
    Then the write is refused with UPSTREAM_UNAVAILABLE and nothing of it is on the host or the server
    And the writes beside it are recorded
    And the same command run again when the host takes files records it once

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.25
  Scenario: A push that fails after its file arrived leaves no record, and the repeat is recorded once
    Given a git host that takes the file and refuses the push
    When an agent attaches a file to evidence, and runs the same command again
    Then the first answer says that nothing was written and the second write is there once

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.26
  Scenario: An empty volume gets the attached files back from the git host
    Given records with attached files on a git host
    When a server starts with an empty volume
    Then it has every file, byte for byte, and the gate's answer is as before

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.27
  Scenario: A file the git host has lost is named, and publish puts it right from either side
    Given a git host whose file store lost a file that a record names
    When a server starts with an empty volume
    Then the records are served, the log names the file, and the gate says that the file is not there
    And once a server that has the file runs canon-server publish, the host has it again
    And canon-server publish on the server without it fetches it

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.28
  Scenario: A git host that was put back keeps the files of the missing writes
    Given a git host that comes back from an older state, its file store too
    When the server takes the older records
    Then the files of the writes that are missing are on the host beside the kept commits

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.29
  Scenario: The credential of the git host reaches its file store alone and shows nowhere
    Given a product whose own settings of git LFS name another address
    When a file is attached
    Then the file goes to the git host of the server's settings, and nobody else is asked
    And the secret is in no file of the repository's folder, no error and no log

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.30
  Scenario: A pointer without its file is not taken as an attachment
    Given an agent whose checkout holds a git LFS pointer in place of the picture
    When it attaches that file
    Then the write is refused as not valid and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.host.31
  Scenario: A file that only failed to arrive is not called lost
    Given a git host that lost one attached file and does not send another one it has
    When a server starts on an empty volume
    Then it asks a second time and says that the host cannot be reached, and names no file as lost
    And once the host sends the file only the lost one is named

  # canon: {"schema":1,"at":"2026-12-24T17:05:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-records-host.F5
  @server.host.32
  Scenario: A fill that was cut off is done again from its start
    Given a server that is killed while it fills an empty volume from the git host
    When a server starts on that volume
    Then the repository is not there until it is whole
    And after the next look it has every record and every held commit

  # canon: {"schema":1,"at":"2026-12-27T07:11:17Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-move-gaps.F1
  @server.host.37
  Scenario: An empty volume answers that the records are being fetched until they are there
    Given a repository whose records live on a git host, and a server that starts on an empty volume
    When a call comes while the records are still being fetched
    Then it is answered with a retryable 503, UPSTREAM_UNAVAILABLE, reason RECORDS_FETCHING, and names no import
    And an import of it is refused, because the git host has its records
    And once the records are there the same call is answered

  # canon: {"schema":1,"at":"2026-12-27T07:11:18Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-move-gaps.F1
  @server.host.38
  Scenario: A fetch that fails says so, and a name the settings lack stays unknown
    Given a server whose git host does not answer, on an empty volume
    When a call comes
    Then it is answered with a retryable 503, reason RECORDS_FETCH_FAILED, and the server's look at the git host fails with the cause
    And a name that records.repositories does not have is REPOSITORY_NOT_FOUND
