Feature: server client
  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.01
  Scenario: A review written in one empty folder is read in another, with no git on either side
    Given two empty folders that name the same server and repository, and no git on PATH
    When a review is written in the first
    Then the second reads it at once
    And both folders are still empty

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.02
  Scenario: A command prints on a server what it prints in local mode
    Given the same records in a local folder and on a server
    When the daily commands run in both, as text and as JSON
    Then the output and the exit code are the same

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.03
  Scenario: A write whose answer was lost adds nothing when it is repeated
    Given a write that the server saved but whose answer never arrived
    When the same command runs again
    Then it answers with the first result
    And the record is there once

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.04
  Scenario: Each thing that keeps a command from its server has a code of its own
    Given a folder that names a server and a repository
    When there is no token or a wrong one
    Then the command is refused with AUTHENTICATION_REQUIRED
    When the repository is unknown, the server speaks another interface version, or it cannot be reached
    Then the code is REPOSITORY_NOT_FOUND, REMOTE_SERVER_UNSUPPORTED or REMOTE_UNAVAILABLE
    And nothing is written in the folder

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.05
  Scenario: The server comes from the options, else the environment, else the pointer in canon.yaml
    Given a folder below a canon.yaml whose remote block names a server and a repository
    When a command runs with neither option nor variable
    Then it works on that repository
    When CANON_REPOSITORY names another repository
    Then that one is asked
    When --repository is given as well
    Then the option wins

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.06
  Scenario: The files a command names go with it
    Given a file in the current folder and one outside it
    When evidence is added with both as artifacts
    Then the record on the server holds both
    And no other file of the repository changes

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.07
  Scenario: A batch is recorded element by element
    Given a batch of two findings
    When it is sent to a server
    Then the answer lists both
    And both are recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:01Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.08
  Scenario: A token is kept per server, for its owner alone, until logout
    Given a login on two servers
    When the credentials file is read
    Then it holds one token for each server, only its owner may read it, and no answer showed a token
    When the first server is logged out
    Then only the second token is left

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F7
  @server.client.09
  Scenario: A folder that still holds the old copy is refused and left as it is
    Given a folder of the old remote mode whose copy holds a record that was never sent
    When a command that reads or writes records runs in it, with or without a server named
    Then it is refused with REMOTE_COPY_CONFLICT, which says where the records are and how to import them
    And no file in the folder changes
    And skills-install, skills-check, skills-doctor and init-check, which touch no record, are not stopped by the copy
    And a repository with a pointer whose .canon/ is committed in its own git holds no old copy, and commands run there

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F7
  @server.client.10
  Scenario: A command of the old remote mode is refused and names what replaces it
    Given a script that still runs the commands for copies, records branches and landing
    When one of them runs
    Then it fails with an error that names the replacement

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F7
  @server.client.11
  Scenario: A folder works by its pointer once the old copy is out of it
    Given a folder with a pointer to a server and an old copy, which is refused
    When the copy is moved elsewhere
    Then the same command answers from the server
    And no copy is made again

  # canon: {"schema":1,"at":"2026-12-23T16:40:02Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.12
  Scenario: A credentials file canon did not write is refused and kept
    Given a credentials file that does not read
    When a login, a logout or a command on a server runs
    Then it is refused with REMOTE_CREDENTIALS_INVALID, without showing what the file holds
    And the file is as it was

  # canon: {"schema":1,"at":"2026-12-23T16:44:38Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F7
  @server.client.13
  Scenario: A canon.yaml that still asks for the old remote mode is refused
    Given a canon.yaml with storage.mode remote and no copy in the folder
    When a command that reads or writes records runs
    Then it is refused with CONFIG_INVALID, which says what to write in place of the old settings
    And nothing is written in the folder

  # canon: {"schema":1,"at":"2026-12-23T18:57:14Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.14
  Scenario: Who the environment names is who writes on a server
    Given CANON_ACTOR and CANON_SESSION, and a folder that names a server
    When a brief review, a finding, evidence or a subject is written without naming an actor
    Then the record on the server names that actor and session, and so does each element of a batch
    And an actor named on the command line is recorded in place of the variable's
    And with neither, the command is refused and the refusal names CANON_ACTOR

  # canon: {"schema":1,"at":"2026-12-23T20:34:11Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.15
  Scenario: Every operation works from an empty folder
    Given an empty folder without git, and a server that holds the records the schema examples speak of
    When every operation the server runs is called there with its schema example
    Then each answer and exit status is the one the same command gives in the server's folder, and the folder stays as it was
    And no refusal, warning or next step asks for git, a file of a folder or a command that works on one
    And neither do the violations of a repository whose policy, settings, tags and evidence the gate refuses
    And only a record about one commit asks for that commit's name
    And an operation that is neither run by the server nor listed with the reason fails the check

  # canon: {"schema":1,"at":"2026-12-24T00:40:56Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.16
  Scenario: A repository that points to a server gets instructions that are true there
    Given a canon.yaml that points to a server, and an AGENTS.md with the canon block of local mode
    When canon init runs, once and again
    Then the block says how to work on a server in the words of the storage guide, and names the brief as a text of the server
    And the text around the block stays, and the second run changes nothing
    And init adds no .gitignore line and no lock file

  # canon: {"schema":1,"at":"2026-12-24T00:41:00Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F1
  @server.client.17
  Scenario: A read asks for neither a role nor an actor
    Given a server and a valid token
    When a read is sent without a role and an actor
    Then it is answered, and status shows the next steps of every role
    And the access log names the token, or the actor when the read names one
    And a role that does not exist is refused with ROLE_INVALID, for a read too
    And a write without a role or an actor is refused, and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-24T00:41:03Z","actor":{"agent_id":"SrvClient","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F1
  @server.client.18
  Scenario: A server that takes a call and never answers is given up after a stated time
    Given a server that accepts a call and does not answer
    When a command runs on it
    Then it fails with REMOTE_UNAVAILABLE, which says how long canon waited, and the call is not sent again
    And every call waits 150 seconds, longer than the server lets one run

  # canon: {"schema":1,"at":"2026-12-27T18:09:35Z","actor":{"agent_id":"ident-planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-69-session-origin.F3
  @server.client.19
  Scenario: A canon server records how the client knew the session
    Given a client of a canon server, once with a session it declares and once with one its harness names
    When it records reviews
    Then the server holds declared for the first and harness for the second

  # canon: {"schema":1,"at":"2026-12-27T18:09:35Z","actor":{"agent_id":"ident-planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-69-session-origin.F3
  @server.client.20
  Scenario: A call that does not say how it knew the session records no origin
    Given a call that says its session in the session header and not how it knew it, or says something else
    When the served canon records a review
    Then the review is written and carries no origin
