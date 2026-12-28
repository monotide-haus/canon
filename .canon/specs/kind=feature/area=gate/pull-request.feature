Feature: gate pull-request
  # canon: {"schema":1,"at":"2026-12-28T06:48:12Z","actor":{"agent_id":"pr-reads"}}

  # canon: {"schema":1,"at":"2026-12-28T06:48:12Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.01
  Scenario: The check of a pull request opens no record of a change of another subject and answers as a read of every record does
    Given a repository with two changes of two subjects, each linked to a pull request of its own, with findings, reviews and evidence for both
    When `canon gate check --pull-request` is run for the first
    Then no finding and no review of the other change is opened, and of the shared folders no more files than name the first change
    And the verdict, the violations and the exit status are those of a check that reads every record, also with `--release`

  # canon: {"schema":1,"at":"2026-12-28T06:48:13Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.02
  Scenario: Ten times the records of other changes leave the number of record files the check opens as it was
    Given two such repositories, one of which holds ten times the findings of the other change and ten more records each of its evidence and its states
    When the check of the first change's pull request is run in both
    Then it opens the same number of record files of the ledger and of the archive in both

  # canon: {"schema":1,"at":"2026-12-28T06:48:14Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.03
  Scenario: The check opens no other change's record where the scenario index lags the feature files
    Given a repository whose scenario index is missing, as in a fresh clone
    When the check of the first change's pull request is run
    Then it passes and counts the two scenarios of that change
    And it opens no record of the other change

  # canon: {"schema":1,"at":"2026-12-28T06:48:15Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.04
  Scenario: Evidence of a linked change altered after the index was built blocks the check as it does without an index
    Given a repository whose check of a pull request passed and built the index
    When the evidence of the linked change is altered on disk and the check is run again
    Then it exits 1 and names the altered file
    And the same check with the index deleted gives the same answer

  # canon: {"schema":1,"at":"2026-12-28T06:48:16Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F1
  @gate.pull-request.05
  Scenario: A workflow version nobody can find blocks the check when another change's record names it
    Given a finding of another change that names a workflow version nobody can find
    When the check of a pull request that does not link that change is run, first without an index and then with one
    Then both runs exit 1 with a violation that names the version

  # canon: {"schema":1,"at":"2026-12-28T06:48:17Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-71-pull-request-reads.F2
  @gate.pull-request.06
  Scenario: The counts of the check are of the linked changes and those of gate check of every change
    Given two changes of two subjects, each linked to a pull request of its own
    When the check of each pull request and a plain `canon gate check` are run
    Then the scenarios, subjects and evidence of `meta.coverage` and `totalScenarios` and `noBoundSource` of `alcoa` of the two checks add up to those of the plain one

  # canon: {"schema":1,"at":"2026-12-28T06:48:18Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F2
  @gate.pull-request.07
  Scenario: Records written at once on a change that is not linked are told by gate check alone
    Given a change on which the same workflow step was recorded at once from two places, linked to pull request 1, and another change linked to pull request 2
    When a plain `canon gate check` and the check of each pull request are run
    Then the plain check and that of pull request 1 give the advisory `concurrent_events`
    And that of pull request 2 answers without it

  # canon: {"schema":1,"at":"2026-12-28T06:48:18Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.08
  Scenario: A record of the ledger that does not read blocks the check unless its name says another change's
    Given a finding in the ledger that does not read and whose path names another change
    When the check of each change's pull request is run
    Then the check of the pull request that does not link its change passes and does not name the file
    And the check of the one that links it exits 1 and names the file
    And a file of evidence in the ledger that does not read, whose name tells no change, makes the first check exit 1 and name it

  # canon: {"schema":1,"at":"2026-12-28T06:48:19Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.09
  Scenario: An archived record that does not read blocks the check of the change it is of
    Given a pull request whose check passes
    When an archived finding of its linked change no longer reads and the check is run again
    Then it exits 1 and names the file

  # canon: {"schema":1,"at":"2026-12-28T06:48:20Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.10
  Scenario: An archived record of another change that does not read blocks the check whose range brings it in
    Given an archived finding of another change that does not read, brought in by a commit
    When the check of a pull request is run with a `--diff` range that holds that commit
    Then it exits 1 and names the file in its reasons
    And with a later range that does not hold the commit it passes and does not name the file

  # canon: {"schema":1,"at":"2026-12-28T06:48:21Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.11
  Scenario: An archived record of another change that does not read is left to gate check without a range
    Given an archived finding of another change that does not read
    When the check of a pull request is run without `--diff`, and then a plain `canon gate check`
    Then the check of the pull request passes and does not name the file
    And the plain check exits 1 and names it

  # canon: {"schema":1,"at":"2026-12-28T06:48:22Z","actor":{"agent_id":"pr-reads"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-71-pull-request-reads.F3
  @gate.pull-request.12
  Scenario: A misnamed finding and archived evidence that does not read block every pull request
    Given a finding of another change, in the ledger or in the archive, whose file name does not hold the digest of its text
    When the check of a pull request that does not link that change is run
    Then it exits 1 and names the file
    And so it does for archived evidence of the other change that does not read
