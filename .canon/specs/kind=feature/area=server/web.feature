Feature: server web
  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.web.01
  Scenario: A host token made while the server runs reads and writes within its scope
    Given a running server
    When the operator makes a token for a host with the scope `acme/*` and an agent sends it on a read and on a write of a repository of that owner
    Then both are answered, with no restart in between

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.web.02
  Scenario: A missing, unknown, read-only or out-of-scope token is refused
    Given a running server
    When a request of a repository comes with no token, with one the server never made, with one of another scope or with a read-only one on a write
    Then it is refused with 401 or 403 and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F2
  @server.web.03
  Scenario: A listed person approves a brief by one click on its page
    Given a brief that waits for approval and a person on the approvers list who is signed on
    When the person opens its change's page and clicks approve
    Then the approval stands in the brief in that person's listed name, for the text the page showed
    And the page says who approved

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.web.04
  Scenario: No other click and no agent approves in a person's name
    Given a brief that waits for approval
    When the click comes with no or another origin, from a person not listed, for another text or as a read, or an agent asks to approve with its own token and no answer of a person to pass on
    Then it is refused and the brief is unchanged

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.web.05
  Scenario: A sign-on token is taken only on the web pages and only when it verifies
    Given a server with a sign-on
    When a request of the web pages comes with no token, with only the e-mail header, or with a token that is expired, unsigned, of another audience, issuer or key, a CI job's or an agent's
    Then it is refused with 401 and says which of missing, expired or invalid it is
    And a sign-on token sent to a repository's operations instead of the web pages is refused too

  # canon: {"schema":1,"at":"2026-12-23T16:41:02Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F2
  @server.web.06
  Scenario: A change's page shows the brief whole and its open findings, on a phone too
    Given a brief with words before its first flow step and an open finding
    When its change's page is opened on a screen 375 pixels wide
    Then the brief reads whole, the finding shows with its 8-character number and nothing scrolls sideways

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.web.07
  Scenario: A person who may not approve sees no button to approve
    Given a person who is signed on and not on the approvers list
    When they open the page of a change that waits for approval
    Then the page says it waits for an approver and has no button that approves

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.web.08
  Scenario: A brief changed since the page was opened asks to reload
    Given a change's page that was opened before its brief was edited
    When the person clicks approve
    Then nothing is approved and the page asks to reload

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F2
  @server.web.09
  Scenario: An expired sign-on loads the page again
    Given a change's page whose sign-on expired
    When the page asks the server for its content
    Then the page loads again, through the sign-on

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.web.10
  Scenario: A CI job reads its own repository with GitHub's identity token
    Given a CI job with GitHub's identity token for a repository the server holds
    When it reads that repository, adds evidence for a scenario with its report and asks the gate
    Then each is answered
    And the same question from a job of another repository is refused with 403

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.web.11
  Scenario: A CI job is refused elsewhere and writes nothing but evidence
    Given a CI job with GitHub's identity token for a repository the server holds
    When it tries another write, or a token of another repository or of an owner the server does not serve reads it
    Then it is refused with 403 and nothing is written

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.web.12
  Scenario: The operator makes host tokens, which are kept hashed with their scope
    Given a server's data folder
    When the operator makes several tokens at once, one of them read-only, and lists them
    Then every token is listed with its name and scope and never with its value
    And the server keeps no token's value

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.web.13
  Scenario: A token of no scope or of an owner not served is refused
    Given a server that serves one owner
    When the operator asks for a token with no scope, with a scope of another owner, with `*` beside another entry or with a name in use
    Then no token is made and the command exits 2

  # canon: {"schema":1,"at":"2026-12-23T16:41:03Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.web.14
  Scenario: An approvers file that does not read stops the server without showing an entry
    Given an approvers file with an entry that has no name
    When the server is started
    Then it does not start and names the entry by its position, never by its value

  # canon: {"schema":1,"at":"2026-12-23T16:44:06Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.web.15
  Scenario: A token signed with an issuer's new key is taken and one of the removed key is refused, with no restart
    Given a running server that has taken a token of its issuer
    When the issuer replaces its published key with one of a new key id and the server reads the keys again
    Then a token signed with the new key is accepted and one signed with the removed key is refused, with no restart

  # canon: {"schema":1,"at":"2026-12-23T16:44:06Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.web.16
  Scenario: An issuer whose keys cannot be read fails its own callers and delays no other
    Given a sign-on whose key address is closed or never answers
    When a person signs on while an agent and a CI job send requests
    Then the person is refused with UPSTREAM_UNAVAILABLE
    And the others are answered without waiting for that address

  # canon: {"schema":1,"at":"2026-12-23T16:44:06Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.web.17
  Scenario: A CI identity token that does not verify is refused without echoing a claim
    Given a server that takes CI identity tokens
    When one arrives that is expired, unsigned, without an expiry, for another audience, from another issuer or wrongly signed
    Then it is refused with AUTHENTICATION_REQUIRED, as expired or else as invalid
    And the refusal repeats no claim of the token

  # canon: {"schema":1,"at":"2026-12-23T16:47:11Z","actor":{"agent_id":"srv-web","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.web.18
  Scenario: A revoked token is refused at once, with no restart and no wait
    Given a running server and an agent whose token it has just accepted
    When the operator revokes that token
    Then the very next request with it is refused with 401, with no restart and no wait
    And other tokens work as before

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F3
  @server.web.19
  Scenario: The approval page shows a picture and plays a video in place
    Given a change with a picture and a video, among its files and attached to its evidence
    When a person opens its page on a phone
    Then each is there under its name, the video with its controls, and nothing on the page moves when they load
    And one that cannot be shown says so, and both fade in where they stand

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F3
  @server.web.20
  Scenario: A part of a file is answered as a part
    Given an attached video
    When a browser asks for a range of its bytes
    Then the server answers 206 with those bytes and where they lie in the whole
    And a range past the end is answered 416 with the size, and a request without a range with the whole file

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.web.21
  Scenario: A file that no person wrote runs no script on the server's pages
    Given an attached file that is a web page or a drawing with a script, under any name
    When a person opens its address
    Then the browser saves it or shows it as plain text, and is told to run nothing of it
    And a file of a repository the person may not read is not found

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F3
  @server.web.22
  Scenario: Videos that nobody reads on do not stop a write
    Given as many videos on their way to browsers as the server sends at a time, each of them paused
    When an agent writes a record
    Then the record is written, and a page still loads
    And one more video is refused as unavailable until another one is closed

  # canon: {"schema":1,"at":"2026-12-29T13:20:55Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:web-specs-scenarios.F1
  @server.web.23
  Scenario: Repository web header navigates between Briefs, Specs and Scenarios
    Given a signed-in reader on a served repository's web page
    When the reader switches between Briefs, Specs and Scenarios in the top navigation
    Then each address loads its view and marks the active section as the current page

  # canon: {"schema":1,"at":"2026-12-29T13:20:58Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:web-specs-scenarios.F2
  @server.web.24
  Scenario: Specs web API and page list feature files and render full spec source
    Given a served repository with feature specification files
    When a signed-in reader lists specs and opens one by its identifier
    Then only feature files are listed and the spec reader shows the full source, digest and size

  # canon: {"schema":1,"at":"2026-12-29T13:20:59Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:web-specs-scenarios.F2
  @server.web.25
  Scenario: Non-feature spec requests return 404 and markup renders literally as plain text
    Given a served repository with settings texts and a feature file containing script markup
    When a reader requests a settings text or an unknown id through the specs endpoint, or opens the feature file at 375 px
    Then non-feature and unknown requests return 404 and markup renders literally as text with no horizontal overflow

  # canon: {"schema":1,"at":"2026-12-29T13:21:00Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:web-specs-scenarios.F3
  @server.web.26
  Scenario: Scenarios web API and page show subject coverage, filter scenarios and expand steps
    Given a served repository with subjects and scenarios
    When a signed-in reader opens the Scenarios view, filters by case or subject and expands a scenario
    Then subject coverage counts appear, matching scenarios stay visible and the scenario steps expand in order

  # canon: {"schema":1,"at":"2026-12-29T13:21:00Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:web-specs-scenarios.F3
  @server.web.27
  Scenario: Empty scenario filter shows an empty state with a reset action
    Given a signed-in reader on the Scenarios page
    When the reader types a filter that matches no scenario
    Then an empty message with a reset action appears and resetting restores all active scenarios

  # canon: {"schema":1,"at":"2026-12-29T13:21:01Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:web-specs-scenarios.F4
  @server.web.28
  Scenario: Unauthenticated, out-of-scope and non-read requests to specs and scenarios are refused
    Given a running server with sign-on
    When requests reach the specs or scenarios endpoints without a valid token, for another repository or with POST
    Then the server refuses them with 401, 404 or 405 respectively and writes nothing
