Feature: server github
  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.github.01
  Scenario: The check on a pull request follows the link, the finding and the unlink
    Given an open pull request of an owner on the GitHub App, with no linked change
    When a change is linked to it, then a reviewer records a blocker, then the change is unlinked
    Then the canon check on its head commit says in turn that nothing was judged, pass, fail and that nothing was judged
    And it stays one check, which holds names of changes and scenarios and no text of a record
    And no secret is in the server's log, its data folder or a git setting

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.github.02
  Scenario: Open pull requests get their check when the server starts, with no webhook
    Given two open pull requests that GitHub lists on two pages, and a webhook that never calls
    When the server starts
    Then each head commit gets its canon check
    And a second start posts nothing again

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.github.03
  Scenario: A delivery that is unsigned, wrongly signed or too large is refused
    Given a running server with a webhook secret
    When a delivery comes with no signature, with one made by another secret, or with more than 25 MB
    Then it is answered 401, 401 and 413
    And the same delivery id is still new when GitHub sends it signed

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.github.04
  Scenario: A delivery sent twice is handled once
    Given a pull request with its canon check
    When GitHub's request to run the check again is delivered twice under one delivery id
    Then one new check is posted
    And a request under another id gets one more

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.github.05
  Scenario: A pull request no webhook spoke of is found by the next request that links it
    Given a pull request opened while the server runs, whose webhook was lost
    When a change is linked to it
    Then its head commit gets the verdict

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.github.06
  Scenario: A check GitHub does not take is posted later, and the writer does not wait
    Given GitHub answers the next two posts with an error and with a rate limit that names a time to wait
    When a change is linked to a pull request
    Then the link is answered at once
    And the check is posted later, with no call to GitHub before the named time is over

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.github.07
  Scenario: The app's manifest names the address the server takes deliveries at
    Given settings with the server's address and a webhook path of the operator's own
    When the operator prints the app's manifest with `canon-server github-app`
    Then the webhook address in it is the one the running server answers deliveries at
    And no placeholder is left in it, and the app is public

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.github.08
  Scenario: An account that is not on the app gets no check
    Given one owner on the GitHub App, one on a mirror, and a stranger who installed the public app
    When signed deliveries name the stranger's repository, one the server does not hold and one on the mirror
    Then they are answered and nothing is asked of GitHub or posted there
    And a record written for the repository on the mirror is answered as anywhere

  # canon: {"schema":1,"at":"2026-12-23T16:38:02Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.github.09
  Scenario: After an hour the server still reads GitHub, and a silent repository is read again
    Given a server that has posted a check, and a pull request opened since then of which it heard nothing
    When its access to GitHub is about to end after an hour
    Then the new pull request gets its check, and no call to GitHub was made with an ended access

  # canon: {"schema":1,"at":"2026-12-23T16:46:33Z","actor":{"agent_id":"srv-github","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.github.10
  Scenario: A link to another repository is named and does not count
    Given an open pull request, and a change whose link names the same number in another repository, as after a rename
    When the check is posted
    Then its title says that nothing was judged because the links are of another repository
    And its summary names the change and that repository
