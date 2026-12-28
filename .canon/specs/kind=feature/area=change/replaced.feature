Feature: change replaced
  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:happy
  @flow:canon-0-69-replaced-change.F1
  @change.replaced.01
  Scenario: One command shows on both changes that one replaced the other, and no verdict moves
    Given two approved changes a and b, and evidence of a scenario of a
    When an agent runs canon changes link a --replaced-by b with a reason
    Then canon changes get a and changes list show b under replacedBy, and b shows a under replaces
    And the brief and the approval of a are unchanged and canon gate check answers as before
    And the same words again write nothing, and new grounds update the one record

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:happy
  @flow:canon-0-69-replaced-change.F1
  @change.replaced.02
  Scenario: status shows both sides and names the drop command for a person
    Given an approved change a that an agent recorded as replaced by b
    When canon status runs
    Then the subject shows both sides and names canon changes drop a as a person's decision
    And no next step is added, and once a person dropped a no command is named

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:failure
  @flow:canon-0-69-replaced-change.F1
  @change.replaced.03
  Scenario: An unknown change, the change itself and a circle are refused and nothing is written
    Given a replaced by b and b replaced by c
    When an agent names a change that is not there, the change itself, or a change that would close a circle
    Then each call is refused, with CHANGE_NOT_FOUND, CHANGE_CONFLICT SELF_REPLACE and CHANGE_CONFLICT CYCLE
    And no links file and no line of the log of writes changes

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:edge
  @flow:canon-0-69-replaced-change.F1
  @change.replaced.04
  Scenario: On a server the same command records it and the gate of a pull request judges as before
    Given a server folder with a change linked to a pull request
    When the replacement is recorded with the commit of the call
    Then canon changes get shows it on both changes
    And canon gate check --pull-request gives the same verdict, changes and violations as before

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:happy
  @flow:canon-0-69-replaced-change.F2
  @change.replaced.05
  Scenario: Taking it off removes it from both sides, and a second time writes nothing
    Given a change recorded as replaced by two others
    When canon changes unlink names one of them with --replaced-by
    Then it is gone from both sides and the other stays
    And taking off one that is not recorded writes nothing

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:failure
  @flow:canon-0-69-replaced-change.F2
  @change.replaced.06
  Scenario: A link names one target and a replacement its grounds, or nothing is written
    Given an approved change
    When link or unlink names neither target or both, or a replacement has no reason, or a URL has one
    Then each call is refused as INPUT_INVALID with reason CONSTRAINT and nothing is written

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:happy
  @flow:canon-0-69-replaced-change.F3
  @change.replaced.07
  Scenario: A wording edit after the approval warns under its own code
    Given an approved change
    When a step is reworded and evidence add runs
    Then the evidence is recorded with the warning BRIEF_APPROVAL_CARRIED and no BRIEF_APPROVAL_STALE

  # canon: {"schema":1,"at":"2026-12-27T20:11:58Z","actor":{"agent_id":"replaced-change"}}
  @subject:subject-lifecycle
  @case:failure
  @flow:canon-0-69-replaced-change.F3
  @change.replaced.08
  Scenario: An edited user flow is still refused as a stale approval
    Given an approved change whose step was reworded
    When its user flow is edited and evidence add runs
    Then it exits 2 with BRIEF_APPROVAL_STALE and warns nothing
    And with the flow put back the evidence is recorded with BRIEF_APPROVAL_CARRIED
