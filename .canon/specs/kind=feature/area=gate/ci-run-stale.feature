Feature: CI-run-based evidence staleness
  # canon: {"schema":1,"at":"2026-12-29T10:10:11Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-29T10:10:36Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-74-ci-run-staleness.F1
  @gate.ci-run-stale.01
  Scenario: canon ci-runs add combines JUnit shards into one ci_run and archives runs past keep without touching evidence or reviews
    Given a repository with existing passing scenario evidence and four JUnit shard files
    When canon ci-runs add --report ... --from-ci records seven default-branch runs with default keep 5
    Then each call writes one combined ci_run record with all four shard cases
    And five runs remain in kind=ci_run while two older runs move to .canon/archive/kind=ci_run
    And existing evidence and review records stay unchanged

  # canon: {"schema":1,"at":"2026-12-29T10:10:39Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-74-ci-run-staleness.F1
  @gate.ci-run-stale.02
  Scenario: canon ci-runs add refuses pull_request events, unknown commits, malformed JUnit, and empty reports without writing
    Given a repository with no ci_run records
    When canon ci-runs add is invoked on a pull_request event, an unknown --rev commit, malformed JUnit XML, or no --report
    Then each call exits 2 with CI_RUN_PR_CONFLICT, COMMIT_REQUIRED, EVIDENCE_BINDING_INVALID, or INPUT_INVALID respectively
    And zero ci_run records are written to the ledger

  # canon: {"schema":1,"at":"2026-12-29T10:10:40Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-74-ci-run-staleness.F2
  @gate.ci-run-stale.03
  Scenario: Passing bound tests in the latest default-branch ci_run keep evidence fresh past max_commits_behind across gate, status, and server
    Given a repository with ci-run-stale active, evidence-stale max_commits_behind 2, and passing bound-test evidence five code commits behind HEAD
    When a default-branch ci_run at HEAD records the bound test as passed (or a renamed test carrying the scenario id)
    Then canon gate check, canon status, and single-record standing_alone report zero stale violations

  # canon: {"schema":1,"at":"2026-12-29T10:10:41Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-74-ci-run-staleness.F2
  @gate.ci-run-stale.04
  Scenario: Failed, skipped, or missing bound tests report stale by name, aged runs emit one ci_run_stale, and absent runs emit one ci_run_missing advisory
    Given a repository with ci-run-stale active and passing bound-test evidence
    When no ci_run exists yet, or the latest default-branch ci_run fails, skips, or omits the bound test, or ages past max_run_age_days after code changes
    Then absent ci_run emits one non-blocking ci_run_missing advisory without failing scenarios
    And failed, skipped, or missing bound tests report stale naming the test case
    And an aged run after code changes emits one repository-level ci_run_stale finding

  # canon: {"schema":1,"at":"2026-12-29T10:10:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-74-ci-run-staleness.F3
  @gate.ci-run-stale.05
  Scenario: ci-run-stale defaults to warn with exit 0 and blocks with exit 1 once raised to error in an approved policy
    Given a repository whose latest default-branch ci_run fails a bound test
    When ci-run-stale is at its default warn level
    Then canon gate check exits 0 with an advisory
    When ci-run-stale is raised to error in an approved policy and a subsequent ci_run fails the test
    Then canon gate check exits 1 with a stale-evidence violation naming the failing test

  # canon: {"schema":1,"at":"2026-12-29T10:10:43Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-74-ci-run-staleness.F3
  @gate.ci-run-stale.06
  Scenario: Non-test evidence without surface_ref emits a non-blocking warning and becomes stale only when a declared surface_ref path changes
    Given a repository with ci-run-stale at error, a passing default-branch ci_run, and non-test passing evidence
    When the evidence has no surface_ref
    Then canon gate check exits 0 and emits a non-blocking no_test_case advisory
    When the evidence declares a surface_ref path and a later commit modifies that path
    Then canon gate check exits 1 reporting the scenario as stale
