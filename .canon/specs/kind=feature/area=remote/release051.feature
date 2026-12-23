Feature: remote release051
  # canon: {"schema":1,"at":"2026-12-06T07:21:03Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}

  # canon: {"schema":1,"at":"2026-12-06T07:21:03Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.01
  Scenario: Prepare run twice changes nothing, a lost token file is made again, and check names its six checks
    Given a local Forgejo 17.0.2 and canon-server prepared once
    When prepare runs again, the admin token file is deleted, the running server is asked for server.get and a token, prepare runs once more and a token is asked again, then check runs
    Then the users, organizations, teams and tokens are the same after the second run; with no token file server.get answers and the token request is UPSTREAM_UNAVAILABLE; once the token file is back the same server issues the token; and check passes naming its six checks

  # canon: {"schema":1,"at":"2026-12-06T07:21:20Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.02
  Scenario: Tokens.create gives each caller the account its rules name, narrowed to one repository, and refuses the rest
    Given the server, the organization acme with an owner and a member, and a stand-in OIDC issuer
    When an owner, a member, the CI of a default-branch push, of a pull request and of another owner call tokens.create
    Then the owner's path makes the repository with its defaultBranch and gets the land account, CI gets the land account only for a push to the default branch, a missing repository on the CI path is REPOSITORY_NOT_FOUND, a non-owner is OWNER_DENIED NOT_ORG_OWNER, an owner outside the list NOT_ALLOWED, a wrong audience or an expired token AUTHENTICATION_REQUIRED, and a token pushes its repository and gets 403 from another

  # canon: {"schema":1,"at":"2026-12-06T07:21:35Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.03
  Scenario: Sweep deletes a token past its expiry and git then answers 401
    Given a token of the CI account that expired an hour ago and still pushes
    When canon-server sweep runs
    Then the token is in its deleted list and the next push with it gets 401

  # canon: {"schema":1,"at":"2026-12-06T07:21:50Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.04
  Scenario: With Forgejo down the server answers UPSTREAM_UNAVAILABLE and makes nothing
    Given a prepared server whose Forgejo is stopped
    When an owner and CI call tokens.create and anyone calls server.get
    Then each is 503 UPSTREAM_UNAVAILABLE, retryable, and once Forgejo is back no repository was made

  # canon: {"schema":1,"at":"2026-12-06T07:22:07Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.05
  Scenario: Canon-server depends on none of canon-store, canon-gate or canon-cli
    Given the workspace Cargo.lock
    When the dependency graph of canon-server is walked
    Then none of the three crates is reachable

  # canon: {"schema":1,"at":"2026-12-06T07:22:21Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F1
  @remote.release051.06
  Scenario: The dependency check finds a forbidden crate behind another crate
    Given a lock file where canon-server reaches canon-store through an intermediate crate
    When the same walk runs
    Then canon-store is reported

  # canon: {"schema":1,"at":"2026-12-06T07:22:35Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F2
  @remote.release051.07
  Scenario: Enable moves the records file by file and a fresh clone works from the copy
    Given a product repository in local mode with records, an owner logged in, and commit hooks that refuse every commit
    When remote enable is previewed and committed, the move is merged, and a clone made after it writes and runs the gate
    Then the preview counts the tracked files and makes nothing, the records repository holds .canon/ file by file, the tree is clean and status says remote, the enabling folder's copy is clean again after the merge, remote get names the server and the records branch, and the fresh clone's write is pushed and its gate passes

  # canon: {"schema":1,"at":"2026-12-06T07:22:50Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F2
  @remote.release051.08
  Scenario: Enable refuses a dirty tree, a stale plan and a repository that holds other records
    Given a product repository and an owner logged in
    When enable runs with an unsaved file, with a digest from before a new product commit, and against a records repository that already has a land commit
    Then the refusals are REMOTE_WORKTREE_CONFLICT, PLAN_STALE and REPOSITORY_CONFLICT, and neither the server nor the product changes

  # canon: {"schema":1,"at":"2026-12-06T07:23:04Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F2
  @remote.release051.09
  Scenario: Enable run again after its push goes on without pushing
    Given a move whose push reached the server and whose product branch and copy are gone, as a run killed after the push leaves them
    When enable is previewed and committed again
    Then no push is made, the records default branch is unchanged and the same move branch is made

  # canon: {"schema":1,"at":"2026-12-06T07:23:19Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F2
  @remote.release051.10
  Scenario: A local merge before the move is imported, and an open branch is adopted
    Given a branch with local records opened before the move, and a record merged in local mode after the move's branch was made
    When the move is merged without tracked .canon/ and landed, then the open branch takes in main and runs remote sync --adopt
    Then the land is import and holds the locally merged record, the records branch open holds the branch's record, and .canon/ left the product index

  # canon: {"schema":1,"at":"2026-12-06T07:23:32Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F3
  @flow:canon-0-62-remote-any-worktree.F3
  @remote.release051.11
  Scenario: A write is one commit with one fetch and one push, and concurrent writers both land
    Given a repository in remote mode on the product branch feature
    When evidence add runs, runs again, runs as a batch of two, and two folders on feature write at once
    Then the first is one commit on the records branch feature with its trailers after one fetch and one push, the second is unchanged, the batch is one commit, and both concurrent records are on the branch

  # canon: {"schema":1,"at":"2026-12-06T07:23:46Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F3
  @flow:canon-0-62-remote-any-worktree.F1
  @flow:canon-0-62-remote-any-worktree.F4
  @remote.release051.12
  Scenario: Writes are refused on the default branch, offline, detached and without access
    Given a repository in remote mode
    When a write runs on main, with Forgejo down, as an unsupported operation such as ingest-records --watch, on a detached HEAD at a commit the default branch has, with a deleted token, with a read-only token and with no credential, and login, logout, remote check and exchange run without what they need
    Then they are REMOTE_BRANCH_DENIED DEFAULT_BRANCH with no request, REMOTE_UNAVAILABLE with the copy unchanged (the gate refused and the pre-commit hook passing only when advisory), REMOTE_OPERATION_UNSUPPORTED, REMOTE_BRANCH_REQUIRED, REMOTE_DENIED, REMOTE_PUSH_FAILED DENIED after one push, and REMOTE_CREDENTIAL_REQUIRED; a canon.yaml whose remote.git is not the server's git URL is CONFIG_INVALID STORAGE naming neither URL before any request to that host, remote check with the read-only token fails only its push check, login without a token or a server URL and logout without a server URL are INPUT_INVALID, and exchange outside a CI job is REMOTE_CREDENTIAL_REQUIRED

  # canon: {"schema":1,"at":"2026-12-06T07:23:58Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F3
  @remote.release051.13
  Scenario: Remote mode without its remote block is CONFIG_INVALID
    Given a repository whose canon.yaml says storage.mode remote and has no remote block
    When status, evidence add and remote get run
    Then each is CONFIG_INVALID

  # canon: {"schema":1,"at":"2026-12-06T07:24:13Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F4
  @remote.release051.14
  Scenario: Sync takes in land commits once and publish sends a hand edit once
    Given a branch feature with its records, and another branch merged and landed meanwhile
    When feature takes in main and runs remote sync twice, then a hand-edited file is published twice
    Then the records of feature stay off the default branch, the first sync is a sync commit and the second unchanged, the first publish is one publish commit and the second unchanged

  # canon: {"schema":1,"at":"2026-12-06T07:24:25Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F4
  @remote.release051.15
  Scenario: Reserved branches are refused and a draft stops the update that would overwrite it
    Given a repository moved to remote mode
    When a write runs on canon/enable-remote and on progress/x, and a sync and a branch switch would overwrite an unpublished draft
    Then the writes are REMOTE_BRANCH_DENIED RESERVED, and the sync and the switch are REMOTE_DRAFT_CONFLICT with the draft left as it was

  # canon: {"schema":1,"at":"2026-12-06T07:24:38Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F5
  @remote.release051.16
  Scenario: CI exchanges by the rules, reads its branch, and the default branch workflow passes
    Given a repository moved to remote mode and a stand-in for GitHub Actions
    When a developer runs the gate, the default branch's push job runs exchange, land and gate check, and a pull request's job runs exchange, gate check and evidence add-all
    Then the developer's verdict is the local one and needs no land, the push job gets the land account and passes, the pull request's job gets the CI account, reads and writes the records of feature, and remote check names its checks

  # canon: {"schema":1,"at":"2026-12-06T07:24:51Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F5
  @remote.release051.17
  Scenario: The gate fails each remote check by name and CI writes no evidence where it must not
    Given a repository moved to remote mode
    When CI writes evidence on the move's pull request and on a push to main, the gate runs before the land, on a tracked .canon/ file, on a forged land commit, and with Forgejo down
    Then the writes are REMOTE_BRANCH_DENIED RESERVED and DEFAULT_BRANCH, the gate fails naming remote_land, remote-tree and remote-land-integrity, and with Forgejo down it is REMOTE_UNAVAILABLE

  # canon: {"schema":1,"at":"2026-12-06T07:25:05Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F6
  @remote.release051.18
  Scenario: Land makes one land commit per merged commit for every merge style
    Given branches with records merged by a merge commit, a squash and a rebase, and a direct push
    When the default branch's job lands each and runs the gate, then runs again
    Then each has one land commit naming its product commit, merge for the three merges and empty for the push, the gate passes, the records reached main, and the second run is unchanged

  # canon: {"schema":1,"at":"2026-12-06T07:25:17Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F6
  @remote.release051.19
  Scenario: Land refuses a CI account and a conflicting merge leaves the default branch
    Given two branches that publish different versions of one file
    When a pull request's job lands with its CI account, then the second branch is landed after the first
    Then the first is REMOTE_PUSH_FAILED PROTECTED after one push, and the second is REMOTE_MERGE_FAILED naming the file with the server's default branch unchanged

  # canon: {"schema":1,"at":"2026-12-06T07:25:30Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F7
  @remote.release051.20
  Scenario: Disable puts the records back byte for byte and archive keeps the repository
    Given a repository moved to remote mode and landed
    When disable is previewed and committed, merged, and archive is previewed and committed
    Then the tracked .canon/ and the .gitignore bytes are as before the move, the server is unchanged by disable, the records repository is archived, not deleted, and logout removes the credential once

  # canon: {"schema":1,"at":"2026-12-06T07:25:42Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F7
  @flow:canon-0-62-remote-any-worktree.F5
  @remote.release051.21
  Scenario: Disable and archive refuse a stale copy, open records, an unmerged move and an unknown repository
    Given a repository in remote mode whose records branches are protected
    When disable runs with a copy behind the server and with a records branch ahead of main, that branch is then deleted by an administrator who lifts the rule and restores it, and archive runs before the move back is merged and for a repository the server lacks
    Then they are REMOTE_COPY_STALE, REMOTE_RECORDS_CONFLICT naming the branch, REMOTE_MODE_CONFLICT with writes and land going on, and REPOSITORY_NOT_FOUND

  # canon: {"schema":1,"at":"2026-12-06T07:25:55Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F8
  @remote.release051.22
  Scenario: Every writer is classified and every row names an operation
    Given the classification table of remote mode and the spec's operations
    When the operations that write are checked against the table
    Then none is missing and no row names an operation that does not exist

  # canon: {"schema":1,"at":"2026-12-06T07:26:11Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F8
  @remote.release051.23
  Scenario: Canon 0.50 refuses a repository in remote mode with CONFIG_INVALID
    Given a repository whose canon.yaml says storage.mode remote with a remote block
    When the released canon 0.50.0 runs status, evidence add and init-check
    Then each is exit 2 CONFIG_INVALID with reason STORAGE

  # canon: {"schema":1,"at":"2026-12-06T07:26:23Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.24
  Scenario: Migrate moves the progress database and only its gitignore line, and revert moves it back
    Given a 0.50 repository with a WAL-mode .canon/hot.db holding task, handoff and run rows and a .gitignore with its line among others
    When migrate is previewed, committed and run again, then migrate-revert runs after a new row
    Then the rows and contents are the same in .canon/progress.db, no hot.db file is left, only the one line changed, the second run is empty, and the revert brings hot.db back with the new row and the old line

  # canon: {"schema":1,"at":"2026-12-06T07:26:38Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.25
  Scenario: The revert restores retired rows when nothing was written and keeps new rows otherwise
    Given a WAL-mode hot.db with session and event rows and a tiers: setting from before 0.46
    When one migrate reaches the storage block and progress.db, then migrate-revert runs without and with a new row
    Then the retired rows are gone after migrate, the gitignore has no duplicate line, a second migrate is empty, the revert restores them and the setting when nothing was written, and keeps the new row and counts the dropped rows otherwise

  # canon: {"schema":1,"at":"2026-12-06T07:26:53Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.26
  Scenario: Every reader of the progress database refuses the old name and creates nothing
    Given a repository that was not migrated
    When query --kind task, search, report build and init-check run, and query --kind change, schema, briefs check and format run
    Then the first are exit 2 STORAGE_MIGRATION_REQUIRED with received .canon/hot.db, expected .canon/progress.db and hint operation migrate, no progress.db is made, and the others run

  # canon: {"schema":1,"at":"2026-12-06T07:27:10Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.27
  Scenario: Both names, a file that is no database and a held file are refused and nothing moves
    Given a repository with both files, one with a hot.db that is not a database, and one where another connection holds hot.db
    When the readers, migrate and migrate-revert run on both files, and migrate runs on the others
    Then with both files each is STORAGE_FILE_CONFLICT naming both, migrate --commit on the held file is STORAGE_UNAVAILABLE and retryable, and migrate on the file that is no database is STORAGE_CORRUPT, and nothing is moved
    And once the second file is moved aside and the first is free, migrate --commit moves it with no -wal or -shm left

  # canon: {"schema":1,"at":"2026-12-06T07:27:24Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.28
  Scenario: A clone with the new line and the old file moves only the file
    Given a second clone that pulled the new .gitignore line and still has hot.db
    When migrate is previewed and committed
    Then it moves the file without the uncommitted refusal and leaves .gitignore alone

  # canon: {"schema":1,"at":"2026-12-06T07:27:39Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.29
  Scenario: In remote mode migrate moves only the progress database and touches no gitignore
    Given a work folder in remote mode with an old hot.db
    When migrate runs, then migrate again and migrate-revert
    Then the move is the only step, exit 0, progress.db is reached and .gitignore is byte for byte the same, then both are REMOTE_OPERATION_UNSUPPORTED

  # canon: {"schema":1,"at":"2026-12-06T07:27:54Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.30
  Scenario: Remote enable with the old file is refused
    Given a repository in local mode that still has .canon/hot.db
    When remote enable runs
    Then it is STORAGE_MIGRATION_REQUIRED and nothing is sent

  # canon: {"schema":1,"at":"2026-12-06T07:28:11Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.31
  Scenario: No tracked file outside the allowlist spells a name from before 0.51
    Given every file git ls-files lists and the allowlist of history and migration files
    When the old-name pattern runs over each, skipping removed blocks and members
    Then no line outside the allowlist matches

  # canon: {"schema":1,"at":"2026-12-06T07:28:26Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.32
  Scenario: An allowlist entry that names no tracked path fails
    Given the allowlist
    When each entry is looked up among the tracked files
    Then every entry names a tracked file or directory

  # canon: {"schema":1,"at":"2026-12-06T07:28:42Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.33
  Scenario: Canon schema spells no name from before 0.51 outside removed
    Given the output of canon schema --json
    When its removed members are dropped and the pattern runs
    Then nothing matches

  # canon: {"schema":1,"at":"2026-12-06T07:29:00Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-51-remote-mode.F9
  @remote.release051.34
  Scenario: A skipped block or member does not hide the rest of the file
    Given a fixture with a removed block, a removed member and a hotStore left on purpose outside them
    When the scan runs
    Then the hotStore line is reported and the skipped text is not

  # canon: {"schema":1,"at":"2026-12-06T07:29:18Z","actor":{"agent_id":"Impl051","role":"implementer","session_id":"s-0-51-impl"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-51-remote-mode.F8
  @remote.release051.35
  Scenario: The local-mode suite passes with the network shut off
    Given the workspace test suite and a network namespace of its own, with no route out
    When cargo test --workspace runs inside it
    Then every test passes, so no local-mode command needs the network; the four tests that run canon report with a fresh HOME run outside it, because the DuckDB CLI fetches its json extension into that HOME
