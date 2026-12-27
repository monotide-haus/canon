Feature: evidence storage
  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.01
  Scenario: A report of 1,453 scenarios is one evidence file
    Given a repository with 1,453 scenarios and one test report that covers them all
    When evidence is recorded with that report by one command
    Then the ledger has one new evidence file with 1,453 lines, each line one evidence record
    And the file lies in the folder of its month, and its name starts with the time of its first record and ends with its digest
    And evidence for one scenario alone is a file with one line

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.02
  Scenario: Evidence recorded on two branches merges without a conflict
    Given two branches that each recorded evidence, for some of the same scenarios
    When one is merged into the other
    Then git reports no conflict, and canon reads the evidence of both

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.03
  Scenario: A command that is killed leaves no part of an evidence file
    Given a command that records evidence for 300 scenarios
    When it is killed at any moment of its run
    Then every evidence file there is holds all 300 records
    And the same command run again leaves them recorded once, and the gate finds no file it cannot read

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.04
  Scenario: Reviews lie by area and findings by change
    Given a repository with a scenario and a change
    When a review of the scenario, a review of the brief of the change and a finding of the change are recorded
    Then the first lies in the folder of the area of the scenario, the second in the folder "area=-" and the finding in the folder of its change

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.05
  Scenario: A line changed by hand is refused by every read
    Given an evidence file with three records
    When one byte of one line is changed and the line is still JSON
    Then canon query, canon status and canon gate check leave the record out and count it as unreadable
    And the gate names the file and the line and fails
    And so they do when newer evidence has taken the place of the changed record

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.06
  Scenario: A record that stands in two files counts once
    Given an evidence file and a second one that holds some of the same records
    When canon query, canon status and canon gate check read them
    Then they answer as they did without the second file
    And canon migrate drops the doubled records

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.07
  Scenario: An evidence file goes to the archive when its last record is superseded
    Given an evidence file with the records of two scenarios
    When newer evidence is recorded for the first
    Then the file stays where it is with the same bytes
    And when newer evidence is recorded for the second, the file moves to the archive with the same bytes

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.08
  Scenario: Files laid out as before are refused until they are migrated
    Given a repository with one file for each evidence record
    When canon status, canon gate check, canon gate promote, canon query or canon evidence add-all runs
    Then it answers MIGRATION_REQUIRED and writes nothing
    And the hint says to run canon migrate before the main branch is merged, and to keep the files of both sides after a conflict

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.09
  Scenario: A migration changes no record and no answer
    Given a repository with evidence, reviews and findings laid out as before
    When canon migrate is committed
    Then the ledger and the archive hold the same record digests as before
    And the violations of canon gate check, the answer of canon status without its list of files, and canon query are the same
    And a second run has nothing to do

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.10
  Scenario: A branch that migrates first merges without a conflict
    Given a main branch that was migrated and a branch with files laid out as before
    When canon migrate runs on the branch and main is merged after it
    Then git reports no conflict, also when main, the branch or both had archived a review
    And after canon migrate ran once more every record of both is there once

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.11
  Scenario: A branch that merged first keeps the files of both sides and migrates
    Given a main branch that was migrated and a branch with files laid out as before
    When main is merged first and the files of both sides are kept
    Then canon migrate runs in the merge that is not committed yet
    And every record of both is there once

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.12
  Scenario: A migration that was cut off is finished or taken back
    Given a canon migrate that was cut off before, during or after its writes
    When canon status runs
    Then it answers MIGRATION_CONFLICT
    And canon migrate --abort puts every file back, one that no commit has included
    And the same canon migrate run again finishes with the same record digests

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.13
  Scenario: Staged evidence is migrated too
    Given staged evidence laid out as before
    When canon migrate is committed
    Then it is one staged file, and canon gate promote takes it

  # canon: {"schema":1,"at":"2026-12-24T11:15:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.14
  Scenario: A broken line stops the migration and every file stays
    Given records laid out as before, or beside files of the new layout, and one evidence line that was changed by hand or cut off
    When canon migrate runs, as a preview or with a plan made before the line broke
    Then it answers MIGRATION_INVALID and names the file
    And every record file is as it was
    And once the line is mended canon migrate moves the records

  # canon: {"schema":1,"at":"2026-12-24T12:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.15
  Scenario: A newest verdict that does not read stops the ship
    Given a subject whose scenario has an older faithful verdict and a newer divergent one
    When the line of the newer one is cut off, or its time, its scenario or its role is changed by hand
    Then canon subjects move to shipped is refused and names the file and the line, also with an override reason
    And once the line is mended the newest verdict decides again

  # canon: {"schema":1,"at":"2026-12-24T12:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.16
  Scenario: Nothing is decided on an older verdict
    Given evidence of the ledger with a line that does not read
    When an audit, an accepted divergence, a delegated approval, a delegated settlement or a delegated retirement is recorded
    Then it is refused with RECORD_CORRUPT and writes nothing
    And the gate of a linked pull request answers unverifiable
    And a person's own approval of a brief is recorded

  # canon: {"schema":1,"at":"2026-12-24T12:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.17
  Scenario: A clone with other line ends reads the evidence
    Given a repository that canon migrate moved, with a .canon/.gitattributes of its own
    When it is cloned with core.autocrlf set to true
    Then canon gate check finds no file it cannot read, and the lines the repository had in .canon/.gitattributes are kept
    And without the line of canon the gate says that git changed the line ends and which line to add

  # canon: {"schema":1,"at":"2026-12-24T12:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.18
  Scenario: A half-written file does not stop a migration from ending
    Given a canon migrate that was killed inside the write of one file
    When canon migrate runs again, or canon migrate --abort
    Then the migration is finished or taken back, and the half-written file is gone
    And a file of any other name that appeared meanwhile is still refused with PLAN_STALE

  # canon: {"schema":1,"at":"2026-12-24T12:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F2
  @evidence.storage.19
  Scenario: A repository without records gets the line for git with the format
    Given a repository of canon 0.63.0 that holds no evidence, review or finding
    When a command writes its first record
    Then .canon/format says 0.63.1 and .canon/.gitattributes has the line of canon
    And canon migrate adds the line whenever it is missing

  # canon: {"schema":1,"at":"2026-12-24T13:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F1
  @evidence.storage.20
  Scenario: An author's review beside a damaged line does not count
    Given evidence whose line does not read, and a review of its scenario by the evidence's actor or from its session
    When canon subjects move enters the scope that requires a review
    Then it is refused and names the damaged line, also with an override reason
    And once the line is mended it is refused because the reviewer is not independent
    And a review by another actor from another session lets the subject through

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F4
  @evidence.storage.21
  Scenario: The gate answers from summaries as it did from the originals
    Given superseded evidence with two verdicts of one moment, records without a digest, records of a task and a policy rule on the test of an attachment
    When summaries take the place of the archived files
    Then canon gate check gives the same violations and the same counts, and canon status the same answer
    And a record of a task keeps its note, and canon artifacts prune keeps the same files

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F4
  @evidence.storage.22
  Scenario: A summary somebody changed is refused
    Given a summary in the archive
    When a line of it is changed, or a summary is put into the ledger
    Then the gate names the file, and the summary counts for nothing

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F5
  @evidence.storage.23
  Scenario: A history without its originals is refused
    Given an archive with summaries
    When canon query --history asks for evidence and an original is not there or has another text
    Then it answers UPSTREAM_UNAVAILABLE and shows no record
    And with every original it shows each record as it was written, and without --history it answers as before

  # canon: {"schema":1,"at":"2026-12-24T16:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F4
  @evidence.storage.24
  Scenario: A migration leaves summaries alone
    Given an archive with a summary, and the original that came back with an old branch
    When canon migrate runs
    Then the summary has the same bytes, and each record counts once

  # canon: {"schema":1,"at":"2026-12-27T07:11:21Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-move-gaps.F4
  @evidence.storage.25
  Scenario: migrate keeps a byte-equal record under another name once
    Given a record in the archive that is byte for byte one in the ledger, under a name of another hash
    When canon migrate runs
    Then the copy is removed and counted with the doubled records
    And canon gate check reports what it reported without the copy

  # canon: {"schema":1,"at":"2026-12-27T07:11:22Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-move-gaps.F4
  @evidence.storage.26
  Scenario: A record that differs, or is the only one of its content, stays and is named
    Given a record under a wrong name whose content differs from every ledger record, and two wrongly named copies of one record
    When canon migrate runs
    Then the record that differs stays and the warning RECORD_MISNAMED names it
    And both copies stay and are named, so no content is lost
