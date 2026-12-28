Feature: server store
  # canon: {"schema":1,"at":"2026-12-23T16:38:02Z","actor":{"agent_id":"canon-server-store","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T16:38:02Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.store.01
  Scenario: A write is one commit that names its writer
    Given a repository on the server
    When daily commands write scenarios, evidence, reviews, findings and changes
    Then each write raises the revision by one, and the history names the actor, the token, the session and the code commit
    And every file canon wrote is in the history or on the one list of files that are left out

  # canon: {"schema":1,"at":"2026-12-23T16:38:05Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.store.02
  Scenario: A write that fails leaves nothing
    Given a write that wrote a record, half of another file and a wrong canon.yaml, and removed a record
    When the command fails
    Then every file of the repository has the bytes it had, the uploaded report is gone and the gate answers as before
    And the same write sent again is recorded once

  # canon: {"schema":1,"at":"2026-12-23T16:38:08Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.store.03
  Scenario: A canon killed at any moment leaves nothing
    Given a command that is killed after 0 to 150 milliseconds
    When the server takes the repository back
    Then no file has changed and the gate answers as before

  # canon: {"schema":1,"at":"2026-12-23T16:38:11Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.store.04
  Scenario: A server killed in a write starts again as if the write never was
    Given a server process that dies in the middle of a write
    When the repository is read again, before or after the server starts anew
    Then the answer is that of the last finished write

  # canon: {"schema":1,"at":"2026-12-23T16:38:14Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.store.05
  Scenario: Reads during writes all succeed
    Given twelve writes one after another
    When sixty gate checks run beside them
    Then every one of them answers as it would alone

  # canon: {"schema":1,"at":"2026-12-23T16:38:17Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.store.06
  Scenario: A file of a request cannot lie among the records or outside the repository
    Given a request with a file named by an absolute path, a path with two dots, or a path among the records
    When it is sent
    Then it is refused, the command does not run and nothing of the request stays

  # canon: {"schema":1,"at":"2026-12-23T16:38:20Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F1
  @server.store.07
  Scenario: Two repositories do not wait for each other
    Given a write that runs in one repository
    When a write starts in another
    Then both run at the same time

  # canon: {"schema":1,"at":"2026-12-23T16:38:23Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F4
  @server.store.08
  Scenario: A commit is fetched when it is named, and a force-push does not remove it
    Given a commit of a pull request the server does not have
    When a request names it
    Then the server fetches it, also when no branch holds it any more
    And it stays after the pull request is pushed over and git has cleaned up

  # canon: {"schema":1,"at":"2026-12-23T16:38:27Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.store.09
  Scenario: GitHub can say that a commit does not exist and a mirror cannot
    Given a commit id that no code host has
    When a request names it
    Then for code from GitHub the answer is that there is no such commit
    And for code from a mirror the answer is that nobody can say, because a mirror may lag

  # canon: {"schema":1,"at":"2026-12-23T16:38:30Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F4
  @server.store.10
  Scenario: With the code host down a new commit is unreachable and a known one is found
    Given a code host that does not answer
    When a request names a commit the server never had, and one it has
    Then the first is unreachable, never found and never absent
    And the second is found

  # canon: {"schema":1,"at":"2026-12-23T16:38:33Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.11
  Scenario: The secret of the code host shows nowhere
    Given a mirror behind a user name and a secret
    When the server imports from it, fetches from it and is refused by it
    Then the secret is in no command line, address, setting, log or error, and no temporary file with it stays

  # canon: {"schema":1,"at":"2026-12-23T16:38:36Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.store.12
  Scenario: Moving in, out and back from a backup keeps every byte
    Given a repository of about 70 record files whose reviewed commit is not on its main branch
    When it is imported, exported, backed up and restored on another server without a code host
    Then every file has the same bytes, the commits the records name are there, and the restored repository takes writes

  # canon: {"schema":1,"at":"2026-12-23T16:38:39Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.13
  Scenario: A second import and an owner not in the settings are refused
    Given a repository the server has
    When it is imported or restored again, or a repository of an owner that is not in the settings is imported
    Then each is refused, and what the server has is unchanged

  # canon: {"schema":1,"at":"2026-12-23T16:38:42Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.14
  Scenario: A backup never replaces one whose records the repository does not have
    Given a backup with writes that a newly imported repository lacks
    When the next backup runs
    Then the new one is written and the old one is kept beside it

  # canon: {"schema":1,"at":"2026-12-23T16:38:45Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.15
  Scenario: An import from the old git host names the branches it would leave behind
    Given a records repository of the old remote mode with a branch that never landed
    When it is imported
    Then the import is refused and names the branch with its number of records and files
    And when the operator gives the branch up by name, the import runs, its history entry says what was left, and the old host is as it was

  # canon: {"schema":1,"at":"2026-12-23T16:38:49Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-server.F6
  @server.store.16
  Scenario: An import brings every commit the records name and lists those that are nowhere
    Given records that name a commit no branch holds any more and one that was never pushed
    When the repository is imported
    Then the first is on the server and the second is listed with the record that names it

  # canon: {"schema":1,"at":"2026-12-23T16:44:03Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-server.F1
  @server.store.17
  Scenario: Two writers at once are both kept, and the second is judged on what the first left
    Given pairs of writers in one repository, each pair with the same finding number
    When all of them write at the same moment
    Then of two different texts the first is kept, and the second writer is refused because the record of the first is there
    And of two equal texts one record is kept, and the second writer is told that nothing changed

  # canon: {"schema":1,"at":"2026-12-23T16:44:07Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.18
  Scenario: An import that was cut off can run again and holds every record
    Given an import whose server dies before the records are on the disk
    When the server starts again
    Then it does not have the repository
    And the same import runs and holds every record

  # canon: {"schema":1,"at":"2026-12-23T16:57:04Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.19
  Scenario: The credential of a code host goes to no other host
    Given settings that name the address of the code host
    When that host sends the server on to another host
    Then the credential goes to the first host only

  # canon: {"schema":1,"at":"2026-12-23T18:44:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-server.F6
  @server.store.20
  Scenario: An import brings the scale and the schemas the workflows name
    Given a repository whose scale file and evidence schema lie outside the workflow folder and outside .canon
    When it is imported
    Then the server has both files with the same bytes
    And a change of it is judged on the server

  # canon: {"schema":1,"at":"2026-12-23T19:45:22Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-server.F6
  @server.store.21
  Scenario: An imported repository needs no inventory sync
    Given a repository that was imported and nothing else
    When the bytes of an approval are asked for
    Then canon gives them, because the import built the scenario index
    And it does so after a write that broke off and on a server that has the repository from a backup

  # canon: {"schema":1,"at":"2026-12-23T19:45:22Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.22
  Scenario: An import whose scenarios cannot be indexed says why and leaves nothing
    Given a commit with a scenario that canon refuses to index
    When it is imported
    Then the import is refused and names the scenario
    And the server has nothing of the repository, and a good commit is imported after it

  # canon: {"schema":1,"at":"2026-12-24T00:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-server.F6
  @server.store.23
  Scenario: An import names the branches whose records it did not take
    Given a repository with a branch whose records never landed, one that is merely behind and one that landed as a squash
    When its default branch is imported
    Then the import runs, and its answer names the first branch only, with its number of files and the changes they belong to
    And one line of the answer warns of it

  # canon: {"schema":1,"at":"2026-12-24T03:03:25Z","actor":{"agent_id":"SrvClient","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F1
  @server.store.24
  Scenario: A write that was committed is never answered as not written
    Given a write whose record was committed
    When a step after the commit fails
    Then the write is answered as done with its revision
    And the next request finds the record

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F2
  @server.store.26
  Scenario: A repository of an older canon is moved in one commit
    Given a repository on the server whose records are laid out as before
    When a command is run on it
    Then canon answers MIGRATION_REQUIRED and names canon-server migrate
    And canon-server migrate moves the records in one commit, with the same record digests and the same answer of the gate
    And a second run changes nothing

  # canon: {"schema":1,"at":"2026-12-24T09:30:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:edge
  @flow:canon-0-63-1-evidence-storage.F2
  @server.store.25
  Scenario: An import moves the records of an older canon before its first commit
    Given a commit whose records are laid out as before
    When it is imported
    Then the first commit of the records has them in the new layout, with the same record digests
    And the commits the records name are fetched

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-63-1-evidence-storage.F3
  @server.store.27
  Scenario: An import brings the attached files that lie in git LFS
    Given a product repository whose attached files are pointers into git LFS
    When it is imported
    Then the server has the files, each with the hash its pointer names
    And an export, and a restore from a backup, hold the same bytes

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.store.28
  Scenario: An import names the attached files that are nowhere
    Given a product repository with a pointer whose file its host does not have
    When it is imported
    Then the import is refused, names the file, and the server has nothing of the repository

  # canon: {"schema":1,"at":"2026-12-24T13:00:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-1-evidence-storage.F3
  @server.store.29
  Scenario: Two backups at once leave whole files, and a restore checks each
    Given attached files in git LFS
    When the hourly backup and an operator's own run at the same time
    Then both end well and every file in the backup has the hash of its name
    And a file that was cut is written again by the next backup
    And a restore from a file with other bytes is refused, names it, and leaves nothing on the server

  # canon: {"schema":1,"at":"2026-12-24T17:05:00Z","actor":{"agent_id":"canon-server-store","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-63-server.F6
  @server.store.30
  Scenario: An import takes no link among the records
    Given a commit with a symbolic link below .canon or as the workflow folder
    When it is imported
    Then the import is refused and names the link
    And the server has nothing of the repository

  # canon: {"schema":1,"at":"2026-12-27T02:12:34Z","actor":{"agent_id":"vocab-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-import-vocabulary.F1
  @server.store.31
  Scenario: An import takes the vocabulary profile and an export gives it back
    Given a repository with canon.project.yaml and the vocabulary plugin it activates
    When it is imported
    Then the answer counts canon.project.yaml among the files
    And the server refuses a domain outside the vocabulary
    And an export gives canon.project.yaml back in the same bytes
    And a file of a request cannot lie at canon.project.yaml

  # canon: {"schema":1,"at":"2026-12-27T02:12:35Z","actor":{"agent_id":"vocab-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-import-vocabulary.F1
  @server.store.32
  Scenario: A vocabulary folder outside .canon is taken, and a plan folder left in the product is named
    Given a canon.project.yaml whose vocabDir lies outside .canon, and a plan folder that canon.yaml names
    When the repository is imported
    Then the plugins of that folder are read on the server
    And the answer names the plan folder in leftInProduct with its number of files

  # canon: {"schema":1,"at":"2026-12-27T02:12:35Z","actor":{"agent_id":"vocab-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-import-vocabulary.F1
  @server.store.33
  Scenario: An import refuses a vocabulary folder outside the repository
    Given a canon.project.yaml whose vocabDir leads outside the repository, or is the repository itself
    When it is imported
    Then the import is refused and names vocabDir
    And the server has nothing of the repository

  # canon: {"schema":1,"at":"2026-12-27T02:12:36Z","actor":{"agent_id":"vocab-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-import-vocabulary.F2
  @server.store.34
  Scenario: A repository imported without its profile is put right with texts put
    Given a repository the server has with its plugin folder and without canon.project.yaml
    When the file is saved with texts put, expecting none
    Then the next call refuses a domain outside the vocabulary
    And texts list names canon.project.yaml

  # canon: {"schema":1,"at":"2026-12-27T02:12:36Z","actor":{"agent_id":"vocab-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-import-vocabulary.F2
  @server.store.35
  Scenario: A profile that does not pass the check is refused and taken back
    Given a repository the server has
    When texts put saves a canon.project.yaml that activates a plugin the records do not have, or names a folder outside the repository
    Then the save is refused with TEXT_INVALID
    And the records are as before

  # canon: {"schema":1,"at":"2026-12-27T07:11:23Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-move-gaps.F4
  @server.store.36
  Scenario: An import keeps a doubled record under another name once and names one that differs
    Given a product repository with a doubled record under another name, and a wrongly named record that differs
    When it is imported
    Then the doubled one is kept once and counted, and the answer names the one that differs
