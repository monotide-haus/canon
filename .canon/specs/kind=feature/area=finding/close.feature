Feature: finding close
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:finding-lifecycle
  @case:happy
  @finding.close.01
  Scenario: A finding raised open is closed by a commit and counted once
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a committed finding whose disposition is open
    When its disposition is moved to fixed by a commit this repository holds
    Then both the original and the transition are committed records
    And the corpus reports one finding for that key, disposition fixed
    And the superseding record carries the closer as its actor, not the reviewer

  @subject:finding-lifecycle
  @case:happy
  @finding.close.02
  Scenario: Closing changes the disposition and nothing else
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a committed finding carrying a severity a reviewer a summary and a file ref
    When it is closed
    Then every one of those fields is byte-identical on the superseding record
    And the sourced introducing commit survives unchanged
    And no command offered any way to edit them
    And the disposition, the resolution sha and the optional --reason are all a close adds

  @subject:finding-lifecycle
  @case:failure
  @finding.close.03
  Scenario: A second body that is not a transition is refused
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a committed finding at a natural key
    When a staged body moves the summary as well as the disposition
    Then promotion refuses it as two records under one identity
    And the refused body is left staged and unmodified
    And the committed corpus is unchanged

  @subject:finding-lifecycle
  @case:edge
  @finding.close.04
  Scenario: Closing to the disposition already recorded stages nothing
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a finding whose current disposition is already fixed
    When it is closed to fixed again
    Then the command succeeds and reports it unchanged
    And nothing is staged, because an identical disposition carries no new fact

  @subject:finding-lifecycle
  @case:happy
  @finding.close.05
  Scenario: A fix that did not hold is a new finding, and closing a finding to open is refused
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a committed finding whose current disposition is fixed
    When it is closed to open
    Then the command is refused as a usage error naming --disposition and the three dispositions that close a finding
    And nothing is staged or committed, and the defect that came back is raised as a new finding

  @subject:finding-lifecycle
  @case:edge
  @finding.close.06
  Scenario: The current disposition is the latest version never the first read
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a natural key carrying an open record and a later fixed record
    When the finding is read to decide what closing it would change
    Then the fixed record is what answers, through the shared supersession fold
    And a resubmission of the current disposition is refused rather than appended

  @subject:finding-lifecycle
  @case:failure
  @finding.close.07
  Scenario: Closing refuses a finding that was never committed
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a finding that is staged but not yet promoted
    When it is closed
    Then the command refuses, naming that there is no recorded disposition to move
    And the staged original is left exactly as it was

  @subject:finding-lifecycle
  @case:failure
  @finding.close.08
  Scenario: A fixed close records the closing commit, HEAD by default, and refuses a revision this repository does not hold
  # canon: {"schema":1,"at":"2026-08-05T15:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a committed finding
    When it is closed to fixed with no --resolution-rev, or with one this repo does not hold
    Then without one the close records the full sha HEAD resolves to as its resolution, and with an unheld one the command exits 2 with COMMIT_REQUIRED
    And a disposition other than fixed carrying --resolution-rev is refused with exit 2
    And neither refusal stages anything

  # canon: {"schema":1,"at":"2026-10-10T16:02:37Z","actor":{"agent_id":"canon"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.09
  Scenario: A close records the session that authored the transition, not the raiser's
    Given a finding raised with --session sess-raise and promoted
    When it is closed with --session sess-close and promoted
    Then the raised version keeps sess-raise and the transition carries sess-close

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.80
  Scenario: Closing with a short resolution revision records the full commit
    Given a committed open finding and the commit that fixed it
    When canon findings close --disposition fixed names that commit by a short --resolution-rev
    Then the staged transition records the full sha git resolved it to

  # canon: {"schema":1,"at":"2026-10-21T09:00:02Z","actor":{"agent_id":"canon-impl-0241"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.81
  Scenario: A close carries the scenarios the finding names and takes no list of its own
    Given a committed blocker raised with --scenario naming one of a subject's two evidenced scenarios
    When it is closed fixed with canon findings close, which has no --scenario
    Then the closed version carries the same scenario ids as the version it closes
    And the subject's ship refusal names that scenario only, until evidence for it is recorded after the close

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:failure
  @finding.close.82
  Scenario: Closing rejected or deferred without a reason is refused
    Given a committed open finding
    When it is closed rejected, or deferred, with no --reason
    Then the command refuses with FINDING_REASON_REQUIRED at /reason and exit 2
    And nothing is staged or committed

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.83
  Scenario: A deferred close records its reason on the closing version
    Given a committed open finding
    When it is closed deferred with a --reason that has spaces around it
    Then the closing version carries the reason without those spaces and the raised version stays without one
    And canon findings list shows the reason for that finding

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.84
  Scenario: A fixed close takes a reason but does not need one
    Given a committed open finding and the commit that fixed it
    When it is closed fixed with and without --reason
    Then both closes are admitted
    And the reason is recorded only when it was given

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:failure
  @finding.close.85
  Scenario: A blank or multi-line reason is outside the domain of a reason and refused
    Given a committed open finding
    When it is closed with a blank --reason, or one holding a line break
    Then the command refuses with INPUT_INVALID, reason INVALID_VALUE, at /reason, whatever the disposition
    And nothing is staged or committed

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:happy
  @finding.close.86
  Scenario: A staged close carrying a reason promotes under write.promote manual
    Given write.promote is manual and a committed open finding
    When it is closed rejected with --reason and canon gate promote then runs
    Then the staged close is promoted with its reason
    And a staged body that changes the reason without moving the disposition is still refused

  # canon: {"schema":1,"at":"2026-10-21T11:47:25Z","actor":{"agent_id":"canon-impl-025"}}
  @subject:finding-lifecycle
  @case:edge
  @finding.close.87
  Scenario: A finding written before reasons existed reads, lists and closes unchanged
    Given a finding record committed before reasons existed, with no reason field
    When it is read, listed and closed fixed
    Then the untouched record's JSON is byte-identical to what was committed
    And the list row shows no reason for it

  # canon: {"schema":1,"at":"2026-10-26T18:13:00Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-30-record-links.F1
  @finding.close.88
  Scenario: Closing a finding twice copies its review id and its unknown mark
    Given a committed finding that carries a review id and the unknown mark
    When it is closed fixed and then closed rejected
    Then each new version carries the same review id and the same unknown mark
    And promote accepts each as a disposition transition, because neither field is allowed to change in one

  # canon: {"schema":1,"at":"2026-10-26T18:13:10Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:finding-lifecycle
  @case:edge
  @flow:canon-0-30-record-links.F2
  @finding.close.89
  Scenario: A blocker written before 0.30 with neither field still closes twice
    Given a committed blocker written by 0.29 with neither `introduced_by` nor the unknown mark
    When it is closed fixed and then closed rejected
    Then both transitions succeed
    And the new versions carry neither field

  # canon: {"schema":1,"at":"2026-12-16T09:26:58Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-57-fixes.F5
  @finding.close.90
  Scenario: findings close of an id that names two different findings is refused with FINDING_CONFLICT reason AMBIGUOUS naming both, and nothing is written
    Given a step

  # canon: {"schema":1,"at":"2026-12-16T09:27:14Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-57-fixes.F5
  @finding.close.91
  Scenario: findings close of a finding that is open and has its own fixed close in an uncompacted ledger moves one finding as before, and a staged one is refused with reason STAGED
    Given a step
