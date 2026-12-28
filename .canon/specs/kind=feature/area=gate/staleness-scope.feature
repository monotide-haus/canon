Feature: gate staleness-scope
  # canon: {"schema":1,"at":"2026-11-08T06:19:28Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}

  # canon: {"schema":1,"at":"2026-11-08T06:19:28Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F1
  @gate.staleness-scope.01
  Scenario: A directory and a glob declared as the surface go stale when a file under them changes
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:19:57Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-39-staleness-scope.F1
  @gate.staleness-scope.02
  Scenario: A glob that stops at a slash and a name at the root are not stale for a file further down
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:20:58Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F1
  @gate.staleness-scope.03
  Scenario: code.exclude, code scopes and surface refs read a pattern with a slash the same way
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:22:12Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F2
  @gate.staleness-scope.04
  Scenario: A surface that matches no file is saved with SURFACE_REF_UNMATCHED and exits 0
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:22:48Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-39-staleness-scope.F2
  @gate.staleness-scope.05
  Scenario: A surface outside the repository is still refused as INPUT_INVALID with the reason INVALID_VALUE at /surfaceRef
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:23:34Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F3
  @gate.staleness-scope.06
  Scenario: A shallow clone is counted as base_missing with the unshallow instruction, and the verdict is unchanged
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:23:59Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-39-staleness-scope.F3
  @gate.staleness-scope.07
  Scenario: A full clone has every base and gate check says nothing about unread cells
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:24:49Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F3
  @gate.staleness-scope.08
  Scenario: A base commit removed by gc is base_missing and there is no unshallow instruction
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:25:57Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F3
  @gate.staleness-scope.09
  Scenario: A ledger moved from another branch is base_not_ancestor and judged from the range
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:27:41Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F3
  @gate.staleness-scope.10
  Scenario: With no git on the PATH the cells are git_unavailable
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:27:49Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-39-staleness-scope.F4
  @gate.staleness-scope.11
  Scenario: status and gate check say the same count and reasons for the cells they could not read
    Given a step

  # canon: {"schema":1,"at":"2026-11-08T06:27:55Z","actor":{"agent_id":"spec-gitstale","role":"planner"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-39-staleness-scope.F4
  @gate.staleness-scope.12
  Scenario: When every base is read, neither gate check nor status says anything
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-70-stale-paths.F1
  @gate.staleness-scope.23
  Scenario: Both commands list a scenario whose declared surface changed, with the changed paths
    Given a subject's scenario whose evidence declares the surface `src`, committed
    When five files under `src` are edited and committed, and `canon status` and `canon gate check` run
    Then `data.subjects[].staleEvidence` of status and `data.staleEvidence` of gate check hold one `declared_surface` group with the scenario, the evidence's commit in 40 digits and all five paths
    And each text says `stale evidence` with the scenario, the commit in 8 digits, the first three paths and `… 2 more`

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-70-stale-paths.F1
  @gate.staleness-scope.24
  Scenario: Commits past the ceiling are listed with both counts and the code paths committed since
    Given `max_commits_behind: 1` of `evidence-stale` and a subject's scenario whose evidence declares no surface
    When two commits change code, one of which also changes a record of canon and a file of `code.exclude`, and `canon status` and `canon gate check` run
    Then both list one `commits_behind` group with `commitsBehind` 2, `maxCommitsBehind` 1 and the code paths alone
    And each text says `2 commits behind (max 1)`

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-70-stale-paths.F1
  @gate.staleness-scope.15
  Scenario: A scenario whose code did not move under its evidence is not listed, and with nothing stale neither answer has a list
    Given a scenario whose evidence declares `src` and one whose evidence is of the code as it stands
    When a file outside `src` is edited and committed and the second scenario is evidenced again, and `canon status` and `canon gate check` run
    Then neither answer has `staleEvidence` and neither text says `stale evidence`
    And once a file under `src` changes, only the first scenario is listed

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-70-stale-paths.F1
  @gate.staleness-scope.16
  Scenario: Under evidence-stale at warn a group says warnOnly, and under off there is none
    Given a scenario whose evidence is stale by its declared surface and by commits
    When `canon status` and `canon gate check` run under `evidence-stale: warn`
    Then each group says `warnOnly` and its text line ends with `(evidence-stale: warn)`, and the exit status is 0
    And under `evidence-stale: off` neither answer lists anything

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-70-stale-paths.F1
  @gate.staleness-scope.17
  Scenario: A scenario of no subject is listed by gate check only, and a check of a pull request lists what it judges
    Given two stale scenarios, one of a subject and one of no subject, and a change of the subject linked to a pull request
    When `canon status`, `canon gate check` and `canon gate check --pull-request` run
    Then gate check lists both scenarios and status lists the subject's alone
    And the check of the pull request lists the scenarios it judges and no other

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:happy
  @flow:canon-0-70-stale-paths.F2
  @gate.staleness-scope.18
  Scenario: After an approved chore both commands list every scenario it asks for with the changed paths, though no code scope is declared
    Given a verifying subject with three evidenced scenarios and no code scope in the policy
    When an approved chore changes one file and `canon status` and `canon gate check` run
    Then both list one `chore` group with all three scenarios, the chore change, the evidence's commit and that path
    And the violation names no changed path and gate check exits 1, as without the list

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-70-stale-paths.F2
  @gate.staleness-scope.19
  Scenario: A scenario a code scope lets go, and the scenarios of a chore nobody approved, are not listed
    Given an approved policy whose code scopes let `core.engine.01` go and a chore that nobody approved
    When the chore changes a file under `app/`, `canon status` and `canon gate check` run before its approval, and again after its approval and a further change
    Then before the approval neither answer lists anything
    And after it the lists hold the two `app` scenarios and never `core.engine.01`

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:edge
  @flow:canon-0-70-stale-paths.F2
  @gate.staleness-scope.20
  Scenario: A scoped scenario is listed with its scope and the paths inside it, also on a shipped subject whose gate is red
    Given the subject with approved code scopes and an approved chore that changed one file under `app/`
    When `canon status` and `canon gate check` run with the subject verifying, and again with the subject shipped
    Then each lists the two `app` scenarios in one group with the scope `app` and the path `app/main.rs`
    And the shipped subject whose gate is red is listed the same way

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-70-stale-paths.F3
  @gate.staleness-scope.21
  Scenario: Evidence recorded over uncommitted code is listed with changed paths unknown, never guessed paths
    Given evidence recorded while a code file was edited and not committed
    When a chore is approved and changes a file, and `canon status` and `canon gate check` run
    Then the group of those scenarios has no `paths` and its text says `changed paths unknown`
    And no path is guessed from the commit the evidence names

  # canon: {"schema":1,"at":"2026-12-28T04:29:24Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:gate-trust-spine
  @lane:behavior
  @case:failure
  @flow:canon-0-70-stale-paths.F3
  @gate.staleness-scope.22
  Scenario: Evidence that names no code tree or a commit that is gone has unknown paths, and an unread base commit stays out of the commit list
    Given a scenario whose evidence names no code tree, one whose evidence names a commit that is gone and one whose evidence names both
    When a chore is approved and changes a file, and `canon gate check` and `canon status` run
    Then the first two are listed with `changed paths unknown`
    And the commit that cannot be read is said by `STALENESS_UNRESOLVABLE` and no `commits_behind` or `declared_surface` group holds it
