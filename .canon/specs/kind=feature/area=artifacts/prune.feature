Feature: canon artifacts prune deletes the blobs no record binds
  # canon: {"schema":1,"at":"2026-11-06T05:10:29Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}

  # canon: {"schema":1,"at":"2026-11-06T05:10:48Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-38-artifacts-prune.F1
  @artifacts.prune.01
  Scenario: The preview names the blobs to delete and the blob to keep, with the reason, and writes nothing
    Given a store of three blobs: one the latest evidence binds and two no record binds
    When canon artifacts prune is run bare, with and without --json
    Then it exits 0 with committed false and reports two blobs to delete and one to keep, the kept blob with the reason latest-evidence
    And the list names the two blobs to delete, meta.next leads with the exact --commit command carrying the planDigest, and no file changed

  # canon: {"schema":1,"at":"2026-11-06T05:11:29Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F1
  @artifacts.prune.02
  Scenario: A preview with nothing to delete has an empty effects list and prints no --commit command
    Given a store whose every blob a record binds, and a repo with no blob at all
    When canon artifacts prune is run bare, and then committed with the digest it printed
    Then the preview counts no blob to delete, has an empty effects list and prints no --commit command, and its JSON meta.next leads with the commit of that empty plan
    And the commit of that digest deletes nothing and no file changed

  # canon: {"schema":1,"at":"2026-11-06T05:12:10Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:edge
  @flow:canon-0-38-artifacts-prune.F1
  @artifacts.prune.03
  Scenario: The list of blobs to delete is cut at --limit and continues by cursor while the totals count the whole
    Given a store of one bound blob and three blobs no record binds
    When canon artifacts prune --limit 2 is run, then again with the cursor, and with --all
    Then the first page lists two blobs while the totals say three, meta.page gives total 3 and a nextCursor, and meta.next leads with the commit of the whole plan and follows it with the next page
    And the second page lists the third blob with no nextCursor and the same planDigest, --all lists the three, and the commit of the first page deletes all three

  # canon: {"schema":1,"at":"2026-11-06T05:13:13Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-38-artifacts-prune.F2
  @artifacts.prune.04
  Scenario: Committing the previewed plan deletes the blobs no record binds and leaves verify and the gate answering as before
    Given a store of a latest evidence blob, a blob a superseded record bound, and two blobs no record binds
    When the digest the preview printed is committed
    Then the three blobs no latest record binds are deleted and the report counts the blobs, the bytes and the local copies
    And artifacts verify and gate check answer as before, a stale digest is refused, and the next preview has nothing to delete

  # canon: {"schema":1,"at":"2026-11-06T05:14:09Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F2
  @artifacts.prune.05
  Scenario: A repo whose records cannot be read in full deletes nothing and is refused
    Given a store with a blob no record binds, a committed evidence record that is not where its content puts it, and then a staged record that is no record
    When canon artifacts prune is run, and its earlier digest is committed
    Then each is refused with exit 2 and no blob is deleted
    And once the committed record is back, the preview reads again

  # canon: {"schema":1,"at":"2026-11-06T05:16:00Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:edge
  @flow:canon-0-38-artifacts-prune.F2
  @artifacts.prune.06
  Scenario: A blob a staged record, a superseded record or both a latest record and a current review binds is kept or deleted by the reasons that hold
    Given a superseded evidence record, the latest evidence, a current review that looked at the same report, and a record that is staged and not promoted yet, each binding its own blob
    When canon artifacts prune is run
    Then the blob of the latest evidence and the review names latest-evidence and current-review, the staged record's blob names staged, and the superseded record's blob is the only one to delete
    And after the commit the staged record promotes and artifacts verify and gate check are clean

  # canon: {"schema":1,"at":"2026-11-06T05:16:45Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F2
  @artifacts.prune.07
  Scenario: A delete that fails part-way says what was deleted, and the next preview and commit finish the rest
    Given a store of one bound blob and three blobs no record binds, and a delete that fails after the first blob is gone
    When the previewed plan is committed
    Then it exits 1 with ARTIFACTS_PRUNE_INCOMPLETE and the reason WRITE_FAILED, data.deleted says one blob was deleted and meta.next leads with canon artifacts verify
    And the old digest is PLAN_STALE, a new preview lists the two blobs that remain, its commit deletes them, and the bound blob was never touched

  # canon: {"schema":1,"at":"2026-11-06T05:17:25Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-38-artifacts-prune.F3
  @artifacts.prune.08
  Scenario: --keep-days keeps the blobs the records of that many days bind and deletes the older ones
    Given the latest evidence, a superseded record written minutes ago and a superseded record written 90 days ago, each binding its own blob
    When canon artifacts prune is run without --keep-days, with --keep-days 30 and with --keep-days 120
    Then without the option only the latest evidence's blob stays, with 30 the minutes-old record's blob stays too with the reason within-keep-days and only the 90-day-old record's blob goes, and with 120 nothing goes
    And the commit command of the preview carries --keep-days and its commit deletes exactly that blob

  # canon: {"schema":1,"at":"2026-11-06T05:18:16Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F3
  @artifacts.prune.09
  Scenario: --keep-days 0 and a negative number are refused with exit 2 and delete nothing
    Given a store with a blob no record binds
    When canon artifacts prune is run with --keep-days 0, -1, 1.5, a word and nothing, with and without --commit
    Then each exits 2, the runs without --commit with INPUT_INVALID at /keepDays, and nothing is deleted

  # canon: {"schema":1,"at":"2026-11-06T05:20:58Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F5
  @artifacts.prune.12
  Scenario: A plan whose evidence changed since its preview is refused with PLAN_STALE and nothing is deleted
    Given a preview of canon artifacts prune that printed a plan digest
    And new evidence was bound to one of the blobs the plan deletes, or a record was staged, after that preview
    When canon artifacts prune is run with --commit and the old digest
    Then it exits 2 with PLAN_STALE and no blob is deleted
    And previewing again keeps the blob the new evidence binds and prints a new digest that commits

  # canon: {"schema":1,"at":"2026-11-06T05:21:24Z","actor":{"agent_id":"impl-artifacts-prune","role":"implementer","session_id":"s-0-38-artifacts-prune"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-38-artifacts-prune.F5
  @artifacts.prune.13
  Scenario: --commit without --plan-digest is refused and nothing is deleted
    Given a store with a blob no record binds
    When canon artifacts prune is run with --commit and no --plan-digest, and with --plan-digest and no --commit
    Then each exits 2, the one without --plan-digest with INPUT_INVALID at /planDigest, and nothing is deleted

  # canon: {"schema":1,"at":"2026-11-08T06:17:13Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-39-prune-temps.F1
  @artifacts.prune.16
  Scenario: The preview lists a stale staging temp file with its bytes beside the blobs and changes no file
    Given a store of a stale temp file named .tmp-<sha>-<pid>-<nanos> written six minutes ago, a file named .tmp-x and a directory named in the staging shape
    When canon artifacts prune is run bare, with and without --json
    Then staleTemps names the one stale temp file with its bytes, no blob is to delete, and the preview offers the --commit command
    And no file changed

  # canon: {"schema":1,"at":"2026-11-08T06:17:28Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F1
  @artifacts.prune.28
  Scenario: A name that is not the staging shape, a directory of the shape and a young file are not listed and the preview has no effect
    Given a store with a file named .tmp-x, a directory named in the staging shape and a temp file written a minute ago, and no blob
    When canon artifacts prune is run bare
    Then staleTemps counts no file and lists none, and the preview has no effect
    And none of those files is deleted or changed

  # canon: {"schema":1,"at":"2026-11-08T06:17:44Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:edge
  @flow:canon-0-39-prune-temps.F1
  @artifacts.prune.25
  Scenario: The listed temp file names are cut at the limit while the totals count every stale temp file
    Given a store of 52 stale temp files
    When canon artifacts prune is run
    Then staleTemps counts 52 files while the list names 50, and the commit deletes all 52

  # canon: {"schema":1,"at":"2026-11-08T06:17:51Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-39-prune-temps.F2
  @artifacts.prune.17
  Scenario: Committing the previewed plan deletes the listed temp files with the blobs and counts them apart
    Given a store of a latest evidence blob, a blob no record binds, a stale temp file and a file named .tmp-x
    When the digest the preview printed is committed
    Then it exits 0, deleted.blobs counts the blob and deleted.staleTemps counts the temp file and its bytes apart from the blob bytes, and .tmp-x stays
    And the latest evidence blob stays, artifacts verify and gate check answer as before, and the next preview has nothing to delete
    And a repo with only a stale temp file previews it and its commit deletes it

  # canon: {"schema":1,"at":"2026-11-08T06:17:58Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F2
  @artifacts.prune.18
  Scenario: A store directory that cannot be written refuses the commit before any temp file is deleted
    Given a stale temp file, a preview that printed a plan digest, and then a store directory that cannot be written
    When the digest is committed
    Then it is refused with exit 2 and a write error before anything is deleted, and the temp file is still there
    And once the directory can be written again the same digest commits and deletes the temp file

  # canon: {"schema":1,"at":"2026-11-08T06:18:04Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F2
  @artifacts.prune.23
  Scenario: A temp file delete that fails part-way says what was deleted, and the next preview and commit finish the rest
    Given a store of two stale temp files, and a delete that fails after the first is gone
    When the previewed plan is committed
    Then it exits 1 with ARTIFACTS_PRUNE_INCOMPLETE and the reason WRITE_FAILED, data.deleted.staleTemps says one file was deleted and meta.next leads with canon artifacts verify
    And a new preview lists the one that remains, its commit deletes it and no blob was touched

  # canon: {"schema":1,"at":"2026-11-08T06:18:15Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-39-prune-temps.F3
  @artifacts.prune.19
  Scenario: A temp file written a minute ago is not in the preview and stays after a commit
    Given a store with a temp file written a minute ago, a temp file just under the floor, one stamped in the future and a stale one
    When the preview is run and its digest is committed
    Then only the stale temp file is listed and deleted, the others stay, and the next preview lists none
    And that preview has no effect

  # canon: {"schema":1,"at":"2026-11-08T06:18:21Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F3
  @artifacts.prune.29
  Scenario: A temp file stamped in the future or just under the five-minute floor is no stale file and is never deleted
    Given a store with a temp file stamped in the future and one written four and a half minutes ago
    When canon artifacts prune is run bare
    Then staleTemps counts no file, the preview has no effect and no file changed

  # canon: {"schema":1,"at":"2026-11-08T06:18:28Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-39-prune-temps.F4
  @artifacts.prune.20
  Scenario: artifacts verify counts the stale temp files, names prune, exits as the bound files say and deletes nothing
    Given a store with a latest evidence blob, a stale temp file and a temp file written a minute ago, and a store with no temp file
    When canon artifacts verify is run, with and without --json
    Then it exits 0 with problems 0, the stale temp file is counted with its bytes and the line names canon artifacts prune, and the young file is not counted
    And no file changed, and without a temp file staleTemps is 0

  # canon: {"schema":1,"at":"2026-11-08T06:18:34Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F4
  @artifacts.prune.21
  Scenario: A store directory that cannot be read leaves the temp file count unknown, never zero
    Given a store with a stale temp file whose directory cannot be read, and then a regular file where the directory belongs
    When canon artifacts verify is run
    Then it exits 0 as the bound files say and the JSON staleTemps has no files count and carries an unreadable reason
    And no count of 0 is given

  # canon: {"schema":1,"at":"2026-11-08T06:18:41Z","actor":{"agent_id":"spec-prune","role":"planner","session_id":"s-0-39-prune-temps"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-39-prune-temps.F5
  @artifacts.prune.22
  Scenario: A temp file that changed since the preview makes the plan stale, and a commit without the digest is refused
    Given a preview with two stale temp files that printed a plan digest
    When one of them is deleted, or one more is written, and canon artifacts prune is run with --commit and the old digest, and with --commit and no digest
    Then each commit with the old digest exits 2 with PLAN_STALE, the commit without a digest exits 2 with INPUT_INVALID, and every file stays
    And previewing again prints a new digest whose commit deletes the listed temp files

  # canon: {"schema":1,"at":"2026-11-23T07:20:00Z","actor":{"agent_id":"Impl46_storage.ImplDocsScenariosCI","role":"planner"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:happy
  @flow:canon-0-47-storage-local-mode.F4
  @artifacts.prune.30
  Scenario: With the local store evidence add, artifacts store and prune write and keep the plain blobs and never a .zst
    Given a repo in local mode with evidence whose artifact is bound, and a blob no record binds
    When canon evidence add, canon artifacts store and canon artifacts prune run, the last with its --commit and planDigest
    Then every blob under .canon/artifacts/sha256 is a plain file named by its digest and holding the bound bytes, and no <digest>.zst is written
    And prune deletes only the blob no record binds

  # canon: {"schema":1,"at":"2026-11-23T07:20:10Z","actor":{"agent_id":"Impl46_storage.ImplDocsScenariosCI","role":"planner"}}
  @subject:evidence-attestation
  @lane:behavior
  @case:failure
  @flow:canon-0-47-storage-local-mode.F4
  @artifacts.prune.31
  Scenario: A <digest>.zst in the blob directory is no blob: the store reads the digest as missing, verify skips it and prune does not delete it
    Given a blob directory holding a file named <digest>.zst and no plain blob of that digest, and a record that binds the digest
    When canon artifacts verify, canon gate check and canon artifacts prune run
    Then the digest is read as missing, and verify does not count the .zst as a blob
    And prune lists and deletes nothing for the .zst file
