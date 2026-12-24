Feature: gate git-env
  # canon: {"schema":1,"at":"2026-11-09T10:11:10Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}

  # canon: {"schema":1,"at":"2026-11-09T10:11:10Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-40-git-env-allowlist.F1
  @gate.git-env.01
  Scenario: GIT_DIFF_OPTS, GIT_CONFIG_COUNT, GIT_CONFIG_PARAMETERS or GIT_TRACE in the shell does not change the id or state digest of a context pack on a dirty tree
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:12:13Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-40-git-env-allowlist.F1
  @gate.git-env.02
  Scenario: The names on the allow list reach the git child as they are, a GIT_* off the list (one git does not know too) is removed, and canon's own variables keep their values
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:12:27Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-40-git-env-allowlist.F1
  @gate.git-env.03
  Scenario: A GIT_* off the list never reaches git whatever its value, and GIT_DIR and GIT_INDEX_FILE are still removed
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:12:35Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-40-git-env-allowlist.F2
  @gate.git-env.04
  Scenario: A home gitconfig that changes the shape of a diff or status does not change the state digest or id of a dirty context pack, and the digest is that of git's plain diff with full object names and its status
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:12:42Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-40-git-env-allowlist.F2
  @gate.git-env.05
  Scenario: The same settings in the repository's own .git/config do not change the state digest or id of a dirty context pack
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:12:54Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-40-git-env-allowlist.F2
  @gate.git-env.06
  Scenario: diff.ignoreSubmodules=all does not hide a submodule update: evidence that declares the submodule as a surface is stale-evidence at gate check
    Given a step

  # canon: {"schema":1,"at":"2026-11-09T10:13:01Z","actor":{"agent_id":"Impl40_git_env","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-40-git-env-allowlist.F2
  @gate.git-env.07
  Scenario: core.autocrlf is not pinned: a CRLF file of a repository set to autocrlf=true has the code tree of HEAD and the tree is not dirty, without it the tree is dirty
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:47Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-borrowed-objects.F1
  @gate.git-env.18
  Scenario: A checkout whose base commit's objects exist only in a lent directory gets from gate check --diff what a full clone gets
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:47Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-62-2-borrowed-objects.F1
  @gate.git-env.19
  Scenario: Lending a store of more than 20,000 packed objects to a repository that holds everything changes no output, context pack id or state digest
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-borrowed-objects.F1
  @gate.git-env.10
  Scenario: Without the variable the borrowing checkout is refused by gate check --diff with GATE_DIFF_INVALID
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-borrowed-objects.F2
  @gate.git-env.11
  Scenario: With the current commit's objects lent too, a test result records the code tree of a full clone and no file appears in either object directory
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-62-2-borrowed-objects.F2
  @gate.git-env.12
  Scenario: One needed object behind the repository's alternates file and another only in the lent directory are both read
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-borrowed-objects.F2
  @gate.git-env.13
  Scenario: Taking away either the alternates file's directory or the lent one makes the command refuse, naming what git could not read
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-borrowed-objects.F3
  @gate.git-env.14
  Scenario: A missing directory listed beside the good one is skipped and the check passes
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:48Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-borrowed-objects.F3
  @gate.git-env.15
  Scenario: A variable that names only a missing directory is refused with GATE_DIFF_INVALID and the message holds its path
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:49Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-62-2-borrowed-objects.F4
  @gate.git-env.16
  Scenario: GIT_ALTERNATE_OBJECT_DIRECTORIES is one of the allowed variables and reaches the git child, after the temporary index's own directories when one is set
    Given a step

  # canon: {"schema":1,"at":"2026-12-23T13:50:49Z","actor":{"agent_id":"implementer-borrowed-objects","role":"implementer"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-62-2-borrowed-objects.F4
  @gate.git-env.17
  Scenario: A shell that points git at another repository, index or object directory changes no verdict and writes nothing there
    Given a step
