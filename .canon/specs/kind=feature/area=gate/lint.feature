Feature: gate lint
  # canon: {"schema":1,"at":"2026-12-28T07:01:34Z","actor":{"agent_id":"lint-design","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-28T07:01:34Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.01
  Scenario: Each process rule answers in gate check and status by the level the policy gives it
    Given for each process rule that canon gate check asks, a repository that breaks only that rule, and an approved policy that sets the rule to each of the five levels in turn
    When canon gate check and canon status run, as text and with --json
    Then under error the gate lists it in data.violations and exits 1, and status lists it
    And under warn the gate lists it in data.warnings and exits 0, and status counts it
    And under info the text of the gate has its count and --json all of it, under hint only --json has it, and status says neither
    And under off nothing is asked and nothing is said
    And every item in --json carries its rule and level, and no rule answers a level in another way

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.02
  Scenario: A write follows the level of the rule that would refuse it
    Given for each write a process rule can refuse, a repository where only what that rule asks for is missing: a ship, a reopen, a move into a scope, evidence, a workflow step, a review round, a retired scenario and a finished task
    When the write runs with the rule at each of the five levels
    Then under error it is refused with the code of the rule and nothing is written
    And under warn it is written with a warning of the same code, needs no --override-reason and carries no advisory mark
    And under info, hint and off it is written and nothing is said

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.03
  Scenario: Each brief rule answers in briefs check and briefs approve by its level
    Given for each of the 32 brief rules that take a level, a draft that breaks only that rule, and an approved policy that sets the rule to each of the five levels in turn
    When canon briefs check runs, as text and with --json, and canon briefs approve runs
    Then under error the check exits 1 and the approval is refused, except that a coverage rule never stops the approval
    And under every lower level the check exits 0 and the brief is approved: warn is shown as text, info is a count, hint is in --json only and off is not asked
    And a finding in --json has a level and no severity, and one of the 13 rules that take no level says that it is fixed

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.04
  Scenario: Rules lowered to warn stop holding a ship and an approval, and one rule left at error still holds
    Given a subject that only lacks evidence, a second subject that also lacks a review, and a brief whose sections are out of order
    When evidence-missing and brief.section-order are set to warn, the policy is approved, both subjects are moved to shipped and the brief is approved
    Then the first subject is shipped and the brief is approved, each with a warning
    And the second subject is refused, and the refusal names the missing review alone

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F1
  @gate.lint.05
  Scenario: A policy without a lint section is judged as before
    Given a repository without a policy and one whose policy has no lint section, each with old records that break rules on both sides of the default and a finding file that does not parse
    When canon gate check, canon status, canon briefs check and a move to shipped run
    Then every rule answers at its documented default for every record, however old
    And the finding file adds no violation of a lint rule

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.06
  Scenario: A lint section with something canon does not know, or a level on what is no lint, fails the gate and is not approved
    Given policies that name an unknown rule, an unknown option, a word that is no level, an option of the wrong type and audit-missing without a rate, and policies that set a level on a tampered record, on self-verification and on a fixed brief rule
    When canon gate check and canon policy approve run on each, with advisory mode in the policy and without it
    Then the gate exits 1 with a violation that names the entry and what is allowed there
    And the approval is refused with CONFIG_INVALID and nothing is written

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.07
  Scenario: A broken record blocks under every policy, and a rule at off does not hide it
    Given a change with a finding file that does not parse, and policies that write only open-blocker, only blocker-unverified and only review-rounds at off
    When canon gate check runs under each, and under a policy that writes none of them
    Then it exits 1 and names the file under each of the first three
    And under the last it exits 1 and names the file once, as it does for a repository without a lint section

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.08
  Scenario: A rule that cannot be judged blocks at every level but off
    Given a scenario whose CI evidence cannot be compared because git gives no code tree, and a scenario with a @proof tag that is no proof level
    When canon gate check runs with ci-run and proof-level at hint, info and warn, and then at off
    Then it exits 1 and says what cannot be judged, at each of the three levels
    And at off it asks nothing about either

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.09
  Scenario: A lowered rule does not lower what a delegated approval asks for
    Given an approved policy that delegates the approval of a brief on a clean plan review and sets review-missing, open-blocker and blocker-unverified to off
    When canon briefs approve --delegated runs on a brief without a plan review, and on one whose plan review left a blocker open
    Then both approvals are refused as they are without the lint section, and nothing is written

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.10
  Scenario: The policy read-back lists every rule and gate check names each one below its default
    Given an approved policy that sets evidence-missing to off, prose.sentence-length to info and review-missing to error
    When canon policy get and canon gate check run, as text and with --json
    Then the read-back lists every rule with its level and options, the ones the policy does not write included
    And the gate says in one line that evidence-missing is off and prose.sentence-length is info, whether or not anything breaks them
    And that line does not name review-missing

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.11
  Scenario: Advisory mode lowers error to warn until its date and nothing else
    Given an approved policy with advisory mode and broken rules at error, warn, info and off
    When canon gate check runs before the end date and after it
    Then before it the rule at error is a warning whose level is warn, the others answer as their own level says, and the gate exits 0
    And after it the gate exits 1 on the rule at error alone

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F1
  @gate.lint.12
  Scenario: A scenario that names a missing subject counts once, against the rule that asked for the scope
    Given a scenario whose subject has no record, and evidence-missing and case-missing each with a scope of subject statuses
    When canon gate check runs with both at error, with both at warn, with one at warn and the other at error, and with both at error under advisory mode
    Then the scenario is one item each time, under the stricter of the two rules, or the first in the table of rules when they are equal
    And it is a violation where that rule is at error, and a warning at warn and under advisory mode
    And with neither rule written and evidence-steps alone given that scope, it is no item

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F1
  @gate.lint.13
  Scenario: A waiver of a brief is applied before the level of its rule
    Given a brief with two findings of one rule at error, and a waiver that covers the section of one of them
    When canon briefs check runs with the rule at error, at warn and at off
    Then only the finding that is not waived takes the level, and the waived one is listed as waived
    And at off the waiver is no error and is said to match nothing

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F1
  @gate.lint.14
  Scenario: The brief card of the dashboard shows the level of each finding
    Given a brief with a finding at error, one at warn, one at info and one of a fixed rule
    When a person opens the brief on the dashboard
    Then the card marks the finding that stops the approval, lists the warning and counts the one at info
    And the approve button is held only by what canon briefs approve would refuse
