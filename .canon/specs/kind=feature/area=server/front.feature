Feature: server front
  # canon: {"schema":1,"at":"2026-12-23T16:40:35Z","actor":{"agent_id":"builder"}}

  # canon: {"schema":1,"at":"2026-12-23T16:40:35Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.01
  Scenario: Each daily command over HTTP answers as it does in the repository's folder
    Given a repository the server holds and the same records in a folder
    When an agent reads status, reads and checks a brief, records a review, approves with a person's relayed answer, raises and closes a finding, adds evidence with an uploaded report and marks a workflow step done over HTTP
    Then each answer is the one the same command gives in the folder

  # canon: {"schema":1,"at":"2026-12-23T16:40:35Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.02
  Scenario: The run form carries what the command prints
    Given a repository the server holds
    When a read asks for the run form in text and in JSON
    Then the answer holds the exit status and the exact output of the command

  # canon: {"schema":1,"at":"2026-12-23T16:40:35Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.03
  Scenario: A repeated key adds nothing and another input under it conflicts
    Given a write made with an idempotency key
    When the same request is sent again, then another input under the same key
    Then the first repeat adds nothing and answers the same
    And the other input is refused as a conflict

  # canon: {"schema":1,"at":"2026-12-23T16:40:35Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.04
  Scenario: An unknown repository or route is not found
    Given a running server
    When a call names a repository the server does not hold, or a route it does not serve
    Then it is answered as not found

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.05
  Scenario: The interface description leaves out the arguments of one machine
    Given a repository the server holds
    When its OpenAPI document is read
    Then no operation takes a repository folder, a role override or a branch
    And a write names its idempotency key

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.06
  Scenario: A body over the limit is refused before it is read
    Given a running server
    When a request declares a body over the limit and sends none of it
    Then it is refused at once as too large

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.07
  Scenario: An upload unused for a day is gone and naming it is refused
    Given an uploaded file
    When a day passes without a call using it and then a call names it
    Then the upload is gone and the call is refused with nothing recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.08
  Scenario: No call reads or places a file of the server's
    Given a running server
    When a call names an absolute path, a path out of the repository, a records file or a file it did not upload
    Then it is refused and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.09
  Scenario: Token, scope and role are checked alike in both forms
    Given tokens of different scopes
    When a write is made without a token, with a token for other repositories, with a read-only token, without a role or without an actor, in both answer forms
    Then each is refused with the same status and code in both forms and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.front.10
  Scenario: No agent call records a person's own answer
    Given an agent's token
    When it calls any command that records a person's answer, with a person's name, signature or approval, or without one
    Then no direct answer of a person is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F2
  @server.front.11
  Scenario: An agent passes on a person's answer to approve a brief
    Given a brief that waits for approval
    When an agent sends a person's answer with where it was given
    Then the brief is approved in that person's name

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.front.12
  Scenario: A person's sign-on approves nothing outside the web pages
    Given a person's sign-on token
    When it is sent to a repository route to approve a brief
    Then it is refused and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-server.F2
  @server.front.13
  Scenario: A waiver made by an agent names the agent and no approver
    Given a change a workflow trigger asks for
    When an agent waives it under a role the trigger names
    Then the record names the agent and no approver

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.front.14
  Scenario: The gate answers whoever asks with the verdict of the folder
    Given a repository the server holds
    When a gate check is asked over HTTP
    Then the answer is the verdict the same command gives in the folder

  # canon: {"schema":1,"at":"2026-12-23T16:40:36Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.front.15
  Scenario: A failing gate is never answered as a pass
    Given a scenario that has no evidence, or an open blocker finding under a policy that asks for review
    When a gate check is asked over HTTP
    Then it is answered as a failure and never as a pass

  # canon: {"schema":1,"at":"2026-12-23T16:40:37Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.16
  Scenario: A killed or broken command is a server failure and keeps nothing
    Given a command that does not answer in time, is killed or prints no answer
    When a read or a write is made
    Then the answer is a server failure, never an empty success
    And nothing of a part-done write is kept

  # canon: {"schema":1,"at":"2026-12-23T16:40:37Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.17
  Scenario: A command sees nothing of the server's environment and no answer names its folder
    Given a server with variables of its own in its environment
    When a command is run for a call
    Then it sees only what the call gives it
    And no answer names the folder the server keeps the records in

  # canon: {"schema":1,"at":"2026-12-23T16:40:37Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.18
  Scenario: Two reads run together
    Given a read that is still running
    When a second read arrives
    Then both are answered

  # canon: {"schema":1,"at":"2026-12-23T16:40:37Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.front.19
  Scenario: The server takes its own tokens and writes no secret to its log
    Given a server started from its settings with a token it made
    When calls are made with that token
    Then they are answered
    And each writes one log line that holds no token and no query text
    And the line names the caller's token by its name, and the repository

  # canon: {"schema":1,"at":"2026-12-23T16:44:56Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.front.20
  Scenario: A record about code names a commit the code host has
    Given a repository the server holds
    When a review, a finding or evidence is written without a commit, or with a commit the code host does not have
    Then each is refused, the first as missing its commit and the second as not found
    And nothing is recorded
    And while the code host does not answer, a record naming a commit the server does not have yet is refused as unavailable, with nothing recorded

  # canon: {"schema":1,"at":"2026-12-23T16:44:56Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.front.21
  Scenario: A gate check is asked about the repository of its route only
    Given a repository the server holds
    When a gate check names a pull request by its number, its repository and number or its address
    Then canon is asked about that pull request of the route's repository
    And one that names another repository is refused without running

  # canon: {"schema":1,"at":"2026-12-23T16:51:07Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.front.22
  Scenario: A canon with other operations than the server's stops it before it listens
    Given a canon binary whose operations are not the server's
    When the server is started
    Then it stops before it listens, naming both versions and what each side alone has
    And the check that needs no settings refuses it the same way, and passes the canon it was built with

  # canon: {"schema":1,"at":"2026-12-23T18:35:29Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.23
  Scenario: A list is paged and a previewed write is committed over HTTP
    Given a repository the server holds and the same records in a folder
    When a list is read a page at a time and whole, and a write is previewed and then committed with the preview's digest over HTTP
    Then each page is the one the same command gives in the folder
    And the preview records nothing, and the commit records what it listed

  # canon: {"schema":1,"at":"2026-12-23T18:43:00Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.24
  Scenario: Every served operation answers its schema example as the folder does
    Given a repository that holds the records the schema examples speak of
    When every operation the server serves is called over HTTP with its schema example, lists also a page at a time and previewed writes also committed
    Then each answer is the one the same command gives in the folder
    And an operation the server does not serve, or whose example it refuses, is named with its reason

  # canon: {"schema":1,"at":"2026-12-23T20:24:06Z","actor":{"agent_id":"builder"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.front.25
  Scenario: A review of a brief that names no commit takes the default branch's tip
    Given a repository the server holds
    When a brief is reviewed, and a finding of that review recorded, without naming a commit
    Then both are recorded on the tip of the default branch as the server has it, and each answer names that commit as the default branch's
    And the record says the server filled the commit in, to a person and in JSON, after a close and in an export too
    And a named commit wins
    And a scenario review, and a finding of one, that names no commit is refused as missing its commit, with no offer of the default branch's tip
