Feature: server code
  # canon: {"schema":1,"at":"2026-12-23T16:37:44Z","actor":{"agent_id":"SrvCode","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-23T16:37:44Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.01
  Scenario: Two commits are judged apart at the same time with no product file on disk
    Given a server's folder with the records and no product file, and evidence recorded on the first of two pushed commits
    When the pull request is judged at both commits at the same time
    Then the first passes and the second fails with stale-evidence, and each answer names its commit
    And no product file was written

  # canon: {"schema":1,"at":"2026-12-23T16:37:47Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F4
  @server.code.02
  Scenario: A commit argument that differs from the server's is refused
    Given a server's folder with two pushed commits
    When the gate is asked about a commit with --rev
    Then that commit is judged
    When --rev names another commit than the environment does
    Then the check is refused with INPUT_INVALID

  # canon: {"schema":1,"at":"2026-12-23T16:37:51Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F4
  @server.code.03
  Scenario: A commit the server lacks is unverifiable and a squashed one is judged
    Given a pull request with a linked change
    When it is judged at a commit the server does not have
    Then the verdict is unverifiable, the check fails and the reason names the commit
    When it is judged at a commit that a squash merge left out of the default branch
    Then the verdict is pass

  # canon: {"schema":1,"at":"2026-12-23T16:37:54Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F4
  @server.code.04
  Scenario: Evidence on a commit the server does not have is warned about and not stale
    Given evidence whose commit the server does not have
    When the pull request is judged
    Then the verdict is pass, and the gate warns that the evidence of that scenario could not be checked, base_missing

  # canon: {"schema":1,"at":"2026-12-23T16:37:57Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.05
  Scenario: Saved settings are no code and the code tree id is the one of local mode
    Given evidence recorded in a clone and a server's folder whose canon.yaml was edited afterwards
    When the pull request is judged at the commit of the evidence
    Then the verdict is pass
    And evidence recorded on the server at that commit carries the same commit and code tree id as the clone's

  # canon: {"schema":1,"at":"2026-12-23T16:38:01Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.06
  Scenario: A cited line is read from the commit under review
    Given a file whose first line differs between two commits and is not on disk
    When a finding cites that line at each commit
    Then each finding quotes the line of its own commit

  # canon: {"schema":1,"at":"2026-12-23T16:38:04Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.07
  Scenario: Another change's gap does not show on a pull request
    Given a finished change linked to one pull request and an unfinished change linked to another
    When the first pull request is judged
    Then the verdict is pass and nothing of the unfinished change is named
    When the second pull request is judged
    Then the verdict is fail and only that change's gap is named

  # canon: {"schema":1,"at":"2026-12-23T16:38:07Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F4
  @server.code.08
  Scenario: A linked change that cannot be read is unverifiable
    Given a linked change whose links or whose finding is damaged
    When the pull request is judged
    Then the verdict is unverifiable with a reason, and neither pass nor none

  # canon: {"schema":1,"at":"2026-12-23T16:38:10Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.09
  Scenario: What moved since the approval is named and so is an unlinked change
    Given an approved change that was linked, and a setting saved after the approval
    When its pull request is judged
    Then the answer names the link and the setting with who wrote them
    When the change is unlinked and the pull request is judged again
    Then the verdict is none, nothing was judged, and the answer names the unlinked change

  # canon: {"schema":1,"at":"2026-12-23T16:38:13Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:edge
  @flow:canon-0-63-server.F4
  @server.code.10
  Scenario: The gate in a clone answers as before
    Given a clone with the product checked out and no commit named
    When the gate is run without the new arguments
    Then the answer has no verdict, commit, reasons or pull request member

  # canon: {"schema":1,"at":"2026-12-23T16:44:43Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:happy
  @flow:canon-0-63-server.F4
  @server.code.11
  Scenario: A link to another repository's pull request is named and not judged
    Given an unfinished change linked to a pull request of another repository with the same number
    When the pull request of this repository is judged
    Then the verdict is about the change linked to it only
    And the answer lists the other link as not counted, also when nothing was judged

  # canon: {"schema":1,"at":"2026-12-23T16:44:47Z","actor":{"agent_id":"SrvCode","role":"implementer"}}
  @subject:remote-mode
  @lane:behavior
  @case:failure
  @flow:canon-0-63-server.F4
  @server.code.12
  Scenario: A bare number that two repositories carry is refused
    Given two changes linked to pull requests with one number in two repositories
    When the gate is asked about the bare number
    Then the check is refused with INPUT_INVALID and names both repositories

  # canon: {"schema":1,"at":"2026-12-27T17:15:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-69-plan-tasks-on-server.F1
  @server.code.13
  Scenario: Evidence for a task of a plan document is recorded on a server
    Given a repository on a server whose plan document lies in the product's commit and not on the server
    When evidence is added for a task of that plan about that commit
    Then the evidence is recorded, as in a checkout
    And "tasks done" gives the answer it gives in a checkout

  # canon: {"schema":1,"at":"2026-12-27T17:15:14Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-69-plan-tasks-on-server.F1
  @server.code.14
  Scenario: A task is not found in a commit without its plan document
    Given the same repository and a commit older than the plan document
    When evidence is added for a task of that plan about the older commit
    Then it is refused with TASK_NOT_FOUND and nothing is recorded
