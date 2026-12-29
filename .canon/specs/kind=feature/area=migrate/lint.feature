Feature: migrate lint
  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F3
  @migrate.lint.01
  Scenario: A policy that uses every old key gives the same violations and exit status after it is migrated and approved
    Given a policy that sets every key of reviews, staleness, test_targets, spec_coverage and experimental.evidence_binding, and records that break each and one that breaks none
    When canon gate check runs under the canon before the lint section, and again after canon migrate has moved the policy with the approval of a person
    Then both list the same violations of the same subjects and give the same exit status
    And a record that was a violation before stays one, because a moved rule is not one that was just turned on

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F3
  @migrate.lint.02
  Scenario: An old key that is still in the policy fails the gate, which names canon migrate
    Given policies that each hold one of the five old keys, and one that holds an old key beside a lint section
    When canon gate check, canon policy approve and a write that a lint rule judges run
    Then the gate exits 1 with one violation that names the key and canon migrate
    And the approval and the write are refused with the same command as the way out, and nothing is written
    And no answer is taken from the old key or from the lint section beside it

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F3
  @migrate.lint.03
  Scenario: A migration that no person approved changes no file
    Given a repository whose approved policy uses old keys
    When canon migrate runs without --commit, with --commit from an agent role without the answer of a person, and with --commit and the digest of another plan
    Then the first exits 0 and the other two are refused
    And .canon/policy.yaml and its approval keep their bytes after each

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F3
  @migrate.lint.04
  Scenario: The preview shows the rules before and after, and the start time of the round cap moves to its history
    Given an approved policy with comments, reviews.since and other old keys
    When canon migrate previews, a person approves the plan with --commit, and canon migrate runs again
    Then the preview shows the new lint section and each rule with its level and options before and after
    And the committed policy has no old key, keeps every comment outside them and carries the comments canon init writes in lint, and canon policy get says that review-rounds holds since the date reviews.since had
    And one approval covers the moved policy, and the second run has nothing to do

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F3
  @migrate.lint.05
  Scenario: An old section that does not read is not migrated
    Given policies whose reviews, staleness, test_targets, spec_coverage or experimental section holds an unknown key or a wrong value
    When canon migrate runs on each
    Then it is refused, names the key and why it does not read, and guesses no value for it
    And no file is changed

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F3
  @migrate.lint.06
  Scenario: A scenario that names a missing subject is caught after a migration only where it was caught before
    Given a scenario whose subject has no record, and policies whose spec_coverage has scope with require_evidence, scope with require_review, scope alone, and require_review without scope
    When canon gate check runs under the canon before the lint section, and again after each policy is migrated with the approval of a person
    Then the scenario is a violation under the first two policies both times
    And it is none under the last two both times

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F3
  @migrate.lint.07
  Scenario: canon init writes the lint section and no old key
    Given three empty directories
    When canon init runs with the policy levels light, standard and strict, and canon status and canon gate check run
    Then each policy has a lint section with review-rounds at 3 rounds and no old key
    And status names each level, and the gate reports no problem with any of the policies

  # canon: {"schema":1,"at":"2026-12-29T00:56:26Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"lint-merge-073"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F3
  @migrate.lint.08
  Scenario: An approval line newer than the record of its change is recorded, and the policy still moves
    Given a policy with old keys and a change whose approval was folded into a record, with a later Approved line in its brief that an older canon wrote on a branch
    When canon migrate folds it and then moves the policy with the approval of a person
    Then a record of that line follows the one before with its approver, date and digest, the policy has a lint section, and a further canon migrate plans nothing

  # canon: {"schema":1,"at":"2026-12-29T00:56:28Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"lint-merge-073"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F3
  @migrate.lint.09
  Scenario: An approval line older than the record of its change writes nothing
    Given a policy with old keys and a change whose approval was folded into a record, with an earlier Approved line in its brief
    When canon migrate moves the policy with the approval of a person
    Then the change keeps its one record and the policy has a lint section

  # canon: {"schema":1,"at":"2026-12-29T01:17:08Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"lint-merge-073"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F3
  @migrate.lint.10
  Scenario: A brief that is left in the old format does not hold the move of the policy up
    Given a policy with old keys and a brief that canon migrate leaves in the old format because it already has a frontmatter
    When canon migrate and canon-server migrate run with the approval of a person
    Then the policy has a lint section, and the brief is named as kept beside the move and beside nothing to migrate

  # canon: {"schema":1,"at":"2026-12-29T01:17:08Z","actor":{"agent_id":"lint-merge","role":"planner","session_id":"lint-merge-073"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F3
  @migrate.lint.11
  Scenario: While an old key is left the gate grades no lint rule
    Given a policy with old keys over records that the default of a rule would report
    When canon gate check runs
    Then it fails with the violation that names canon migrate and lists no violation of a lint rule
