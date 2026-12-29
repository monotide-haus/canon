Feature: canon migrate
  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.migrate.01
  Scenario: A repo canon 0.16 set up moves onto the 0.17 layout: a preview, then the commit of that plan
    Given a git repo canon 0.16 set up: its corpus under specs/features/kind=feature/, an install lock and a gitignore missing canon's newer lines
    When canon migrate runs without --commit
    Then it previews the moves, the canon.yaml and gitignore edits, names the command that commits the plan, and writes nothing
    When canon migrate --commit --plan-digest <the previewed digest> runs
    Then the corpus is at .canon/specs/kind=feature/ by git mv and canon.yaml names root .canon/specs with former_roots [specs], every other byte kept
    And skills.providers holds the lock's providers and the missing gitignore lines are added
    And a second run changes nothing

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.migrate.02
  Scenario: A spec root other than the repo-level specs only drops its features level
    Given a repo outside git whose CRLF canon.yaml names a spec root game/specs still holding features/kind=feature/
    When canon migrate is committed with the digest of its preview
    Then the corpus moves to game/specs/kind=feature/ with a plain rename and the emptied features/ directory is removed
    And other files in the root stay, and canon.yaml is byte-identical

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.03
  Scenario: Uncommitted changes under a path migrate moves refuse the migration
    Given a repo on the 0.16 layout with an edited and an untracked feature file under specs/features/kind=feature/
    When canon migrate runs
    Then it exits 2 with MIGRATION_CONFLICT naming the uncommitted paths
    And nothing moves, canon.yaml is unchanged and no index is written

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.04
  Scenario: A destination that already exists refuses the migration
    Given a repo on the 0.16 layout that already holds .canon/specs/kind=feature/
    When canon migrate runs
    Then it exits 2 with MIGRATION_INVALID and nothing moves

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.migrate.07
  Scenario: Reviews pinned before the move stay current after the spec root moves into .canon
    Given the rule review-missing at error and a review written before 0.15 pinned to a commit where the scenario sat under specs/
    When canon migrate is committed and moves the root to .canon/specs
    Then canon.yaml names root .canon/specs with former_roots [specs], and gate check, which was red before, passes

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.08
  Scenario: A canon.yaml migrate cannot edit with every other byte kept is refused
    Given a repo on the 0.16 layout whose specs section is a flow-style mapping
    When canon migrate runs
    Then it exits 2 with CONFIG_INVALID
    And nothing moves and canon.yaml is unchanged

  # canon: {"schema":1,"at":"2026-10-12T12:49:07Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.09
  Scenario: A migrate run that stopped before writing canon.yaml is finished by the next run
    Given a repo canon 0.16 set up, and a committed canon migrate run whose canon.yaml write fails after the corpus moved
    Then that run exits 1 with MIGRATION_INCOMPLETE, and canon.yaml is byte-identical, never half-written
    When canon migrate is committed again
    Then it writes root .canon/specs with former_roots [specs] although the corpus is already at .canon/specs
    And a third run leaves canon.yaml as it is

  # canon: {"schema":1,"at":"2026-10-21T16:36:09Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.migrate.13
  Scenario: migrate adds the missing managed gitignore lines to an existing block and a second run adds none
    Given a repo whose gitignore already holds canon's block without the scenario archive, dashboard-snapshot and learn lines
    When canon migrate is committed, and again
    Then the first run adds the missing lines once each and keeps every other byte of the gitignore
    And the second run adds none

  # canon: {"schema":1,"at":"2026-10-21T17:24:55Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.14
  Scenario: migrate adds only the missing line when its managed comment is kept
    Given a gitignore that kept a managed comment but lost the line under it
    When canon migrate is committed, and again
    Then the first run writes only the missing line, directly under its comment, and no comment twice
    And the second run changes nothing

  # canon: {"schema":1,"at":"2026-10-23T11:48:21Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.migrate.15
  Scenario: canon migrate previews by default, commits only with the digest of that plan, and writes nothing before
    Given a repo canon 0.16 set up
    When canon migrate runs with --json
    Then it exits 0 with data.committed false, a planDigest, and effects listing each write, and the first next step is canon migrate --commit --plan-digest with that digest
    And the tree is byte-identical afterwards
    And canon migrate --commit --plan-digest with that digest exits 0 with data.committed true and the corpus moved
    And the 0.27 spellings --dry-run, --commit alone and --plan-digest alone are usage errors that exit 2

  # canon: {"schema":1,"at":"2026-10-23T11:48:36Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.migrate.16
  Scenario: A commit whose plan digest no longer matches the repo is refused PLAN_STALE and writes nothing
    Given a repo whose migrate preview gave a digest, and the repo changed afterwards so the plan differs
    When canon migrate --commit --plan-digest runs with the old digest
    Then it exits 2 with PLAN_STALE and nothing is written
    And a fresh preview gives a new digest that commits

  # canon: {"schema":1,"at":"2026-10-23T11:48:42Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.migrate.17
  Scenario: The preview lists every review record the commit rewrites
    Given a repo with two legacy review records and no scenario index built
    When canon migrate previews, then is committed with the digest
    Then the preview exits 0, writes nothing and lists one rewrite effect per review record, naming the file it replaces and the file that takes its place
    And after the commit the review files that were removed are exactly the ones the preview named

  # canon: {"schema":1,"at":"2026-10-23T11:48:48Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.migrate.18
  Scenario: migrate rewrites a 0.27 setup of hooks, scripts and skill and backs up what it replaces
    Given a repo set up by canon 0.27: the skill with its reference files in the Claude and Codex projections, canon gate task hook entries in both settings files, a retrieve hook script copy and the install lock
    When canon migrate previews, then is committed with the digest
    Then the preview lists each settings file, the script copy, the skill files, the reference files to remove and the lock as effects, and writes nothing
    And the commit replaces canon gate task with canon tasks done in each settings file, keeps the other hook entries, regenerates the scripts, projects the stub in place of the skill and drops the reference files
    And every rewritten or removed file is kept with its original bytes in one directory under .canon/migrate-backup
    And a second run lists no effect, makes no new backup and leaves the tree untouched

  # canon: {"schema":1,"at":"2026-10-23T11:48:54Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.migrate.19
  Scenario: A 0.27 setup that is not migrated yet is detected and migrate is named first
    Given a repo set up by canon 0.27 that has not been migrated
    When canon status, canon gate check and canon context run with --json
    Then each puts canon migrate --json first in meta.next and warns that canon migrate is needed
    And a hook entry that still calls canon gate task is enough to be detected
    And after the migration is committed neither status nor context names canon migrate

  # canon: {"schema":1,"at":"2026-10-27T12:04:50Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-31-brief-format.F5
  @authoring.migrate.20
  Scenario: A preview of the brief rewrite writes nothing and lists the approvals it re-binds
    Given a repo whose briefs are in the 0.30 format, two of them approved
    When canon migrate runs without --commit
    Then the working tree is byte-identical afterwards, the report says it is not committed, and its effects hold a rebind for each approved brief
    And the plan's steps name a brief file and the digest its Approved: line holds now, and the report carries a sha256 plan digest

  # canon: {"schema":1,"at":"2026-10-27T12:04:51Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-31-brief-format.F5
  @authoring.migrate.21
  Scenario: A preview refuses uncommitted briefs and names the briefs it will not re-bind
    Given a git repo whose old brief has an uncommitted edit, a brief edited after its approval, and a brief whose marker role differs from the table
    When canon migrate runs
    Then the uncommitted brief is refused with MIGRATION_CONFLICT and its file is left as it was
    And the edited brief and the role-mismatched brief are named as not re-bound, the role-mismatched one with its marker role

  # canon: {"schema":1,"at":"2026-10-27T12:04:52Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-31-brief-format.F6
  @flow:canon-0-62-brief-contract-digest.F4
  @authoring.migrate.22
  Scenario: Committing the plan rewrites every brief, keeps approved briefs approved and leaves the prose, and repeated runs end with nothing to do
    Given a repo with approved and unapproved 0.30 briefs, feature and chore, with waivers, Korean headings and a review pinned to a chore
    When canon migrate --commit with the plan digest runs, and then runs again
    Then every brief is in the 0.31 format with no HTML comment, the approved ones read approved with no BRIEF_APPROVAL_STALE, and their blockers and advisories, waivers included, are as before except for line numbers
    And the prose outside comments and headings is byte-identical, the Approved: line keeps its approver, time and words, and the chore review is a new version pinned to the new digest, recording what it read, with every other field as before
    And after the result is committed, a second run may fold the old approval lines into records, and the run after it has no effects

  # canon: {"schema":1,"at":"2026-10-27T12:04:53Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-31-brief-format.F6
  @authoring.migrate.23
  Scenario: A changed plan digest is refused with nothing written, and a brief edited after its approval stays changed
    Given a plan previewed and then a brief changed
    When canon migrate --commit runs with the old digest
    Then it is refused with PLAN_STALE and nothing is written
    And a brief edited after its approval is rewritten and still reads BRIEF_APPROVAL_STALE

  # canon: {"schema":1,"at":"2026-10-27T12:04:55Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-31-brief-format.F6
  @authoring.migrate.24
  Scenario: A plan that re-binds an approval or a review pin is human-only to commit, and one that re-binds nothing is not
    Given a plan that re-binds an Approved: line and one that re-binds nothing
    When canon migrate --commit runs as planner and as orchestrator
    Then the re-binding plan is refused with ACTOR_DENIED, exit 2, and the tree is unchanged
    And the plan that re-binds nothing is run by the orchestrator, and a preview is open to a planner

  # canon: {"schema":1,"at":"2026-10-27T12:04:56Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-31-brief-format.F6
  @authoring.migrate.25
  Scenario: Revert restores briefs, reviews and digests byte for byte, refuses when a file changed since, and a stopped run is finished by the next
    Given a migrated repo, and a repo where the run stopped after some briefs
    When canon migrate --revert runs, and canon migrate runs again
    Then the revert restores the old briefs, the old digests and the old reviews byte for byte
    And a revert is refused naming the file when a brief, an approval or a review version changed since the migrate, and writes nothing
    And the next run finishes a stopped one, and the revert then restores every original

  # canon: {"schema":1,"at":"2026-12-23T00:09:24Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-4-migrate-truth.F1
  @authoring.migrate.26
  Scenario: A clone lacking history is refused until the named commands complete it
    Given a shallow, a one-branch and a blob-filtered clone that lack the commit old reviews were made at
    When `canon migrate` previews in each
    Then each is refused with no file changed, naming the scenarios and the git commands for that clone and saying a fresh full clone works
    And after those commands each preview lists the same reviews as a full clone

  # canon: {"schema":1,"at":"2026-12-23T00:09:25Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F1
  @authoring.migrate.27
  Scenario: A tree-filtered clone is refused even with the plan digest of a full clone
    Given a tree-filtered clone and the plan digest a full clone previewed
    When `canon migrate` is previewed, then committed with that digest
    Then both are refused and the preview names `git fetch --refetch --no-filter origin`
    And after that command the preview lists the same reviews as a full clone

  # canon: {"schema":1,"at":"2026-12-23T00:09:25Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:edge
  @flow:canon-0-61-4-migrate-truth.F1
  @authoring.migrate.28
  Scenario: Without a full remote the refusal gives a way through that leaves the reviews unchecked
    Given a shallow clone with no remote, and a clone whose remote is itself shallow
    When `canon migrate` is run, and run again after the named git commands
    Then it is refused both times, the hint saying to move the checkout's `.git` out of the checkout
    And with `.git` moved out, the run lists every old review as cannot check and rewrites none
    And once `.git` is back, `canon gate check` still reports the scenario as unreviewed

  # canon: {"schema":1,"at":"2026-12-23T00:09:26Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-4-migrate-truth.F2
  @authoring.migrate.29
  Scenario: A full clone pins only the unchanged old review and lists the rest
    Given a full clone with three old reviews: one of an unchanged scenario, one of a changed scenario and one of a commit nobody has
    When `canon migrate` is previewed and committed
    Then the preview, as text and JSON, lists the other two with scenario, reviewer, time and reason, and names `git fetch <remote> <commit>` for the missing commit
    And only the unchanged review is pinned and counts, and the others are left as they were
    And a later run lists the same two again

  # canon: {"schema":1,"at":"2026-12-23T00:09:26Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F2
  @authoring.migrate.30
  Scenario: A shallow clone is not refused for history that decides nothing
    Given shallow clones that hold every reviewed commit they must read, or where newer evidence or another current review settles the answer
    When `canon migrate` previews
    Then none is refused, and each preview lists the old reviews it leaves with their reason

  # canon: {"schema":1,"at":"2026-12-23T00:09:26Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-61-4-migrate-truth.F5
  @authoring.migrate.31
  Scenario: The commit before a migration lists a wrongly pinned review
    Given a migrated repository where a review of a changed scenario was pinned without being checked, so it counts
    When `canon migrate` previews in a worktree of the commit before the migration
    Then the preview lists that review as scenario changed
    And a new review by the same reviewer takes its place as the one the gate judges

  # canon: {"schema":1,"at":"2026-12-23T00:09:27Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F5
  @authoring.migrate.32
  Scenario: An incomplete clone's preview of the commit before a migration is refused
    Given a migrated repository cloned without the reviewed history
    When `canon migrate` previews in a worktree of the commit before the migration
    Then it is refused instead of answering

  # canon: {"schema":1,"at":"2026-12-28T14:45:00Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-61-4-migrate-truth.F5
  @authoring.migrate.33
  Scenario: Old records that came in later move beside an approval no line repeats
    Given a repository whose change was approved in a record, its brief without an `Approved:` line, and a record of the old format merged from a branch
    When `canon migrate` previews and is committed
    Then the record moves
    And the change is approved as before, instead of the migration being rolled back with `APPROVAL_STATE_CHANGED`
