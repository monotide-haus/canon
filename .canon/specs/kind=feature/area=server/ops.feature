Feature: server ops
  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F3
  @server.ops.01
  Scenario: A second save from the same text is refused and names the current hash, writer and time
    Given two writers who read the same brief
    When the first saves its text and the second then saves another with the hash it had read
    Then the second save is refused (TEXT_CONFLICT) with the current hash, writer and time
    And the file holds the first writer's text

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F3
  @server.ops.02
  Scenario: A text that does not pass its check is taken back and nothing is saved
    Given a repository whose canon.yaml reads
    When a writer saves a canon.yaml or a new feature file that does not read
    Then the save is refused (TEXT_INVALID)
    And the settings are as before and no new file is left

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.ops.03
  Scenario: An approval of a digest the brief no longer has is refused
    Given a person who read a brief and noted its digest
    When the brief is saved again and the person approves the old digest
    Then the approval is refused (BRIEF_PAGE_STALE) and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F5
  @server.ops.04
  Scenario: A damaged record makes the change incomplete and a deleted one is missing
    Given an approved change
    When its approval record is damaged
    Then changes get says the approval is unreadable and complete is false, and so does changes list
    And once the record is deleted the approval is missing and the change complete
    And a change that does not exist is refused (CHANGE_NOT_FOUND)

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.ops.05
  Scenario: A link added again updates, and a pull request names the changes linked to it
    Given a change with a link to a pull request
    When the same link is added again by the same actor and then by another
    Then the change has one link, with the second actor
    And changes list for the pull request answers that change alone
    And after the link is removed the pull request has no change

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F5
  @server.ops.06
  Scenario: A change read names what was written since its approval, by whom and with which token
    Given an approved brief
    When canon.yaml is saved through a server token and a pull request is linked
    Then changes get names both under movedSinceApproval with their actor, time and the token's name

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.ops.07
  Scenario: A brief shown to one caller of a server does not stand in for another caller's digest
    Given a server, where one caller was shown a brief
    When a caller with another token or another session records a relayed approval without a digest
    Then it is refused (INPUT_INVALID)
    And the caller who was shown the brief records it

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F3
  @server.ops.08
  Scenario: A change holds files beside its brief
    Given a change
    When a file is put beside its brief
    Then files list and changes get name it and files get answers its bytes

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F3
  @server.ops.09
  Scenario: A file canon writes itself, or one that moved since it was read, is not written
    Given a change that holds a file
    When a writer puts another content expecting a new file, or puts brief.md, or a path that leaves the change
    Then it is refused (FILE_CONFLICT or FILE_INVALID) and nothing is written
    And files of a change that does not exist are refused

  # canon: {"schema":1,"at":"2026-12-23T16:37:58Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F2
  @server.ops.10
  Scenario: A person approves the text they read by its digest, in their own name
    Given a waiting brief
    When a person approves it with the digest they read
    Then the brief is approved in that person's name and briefs list shows it approved

  # canon: {"schema":1,"at":"2026-12-23T16:37:58Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F3
  @server.ops.11
  Scenario: A text saved against the hash that was read is saved once
    Given a writer who read a brief
    When it saves a new text with the hash it read and then repeats the same save
    Then the first save writes the text and the second answers unchanged

  # canon: {"schema":1,"at":"2026-12-23T16:37:58Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.ops.12
  Scenario: A link that names no pull request, branch or commit is refused
    Given a change
    When a writer links a URL that is no pull request, branch or commit, or unlinks from a change that does not exist
    Then it is refused and no link is written

  # canon: {"schema":1,"at":"2026-12-23T16:37:58Z","actor":{"agent_id":"SrvOps"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F3
  @server.ops.13
  Scenario: A text that does not exist is refused, and so is a cursor canon did not give
    Given a repository
    When a reader asks for a text that does not exist, or lists texts with a cursor canon did not give
    Then each is refused
