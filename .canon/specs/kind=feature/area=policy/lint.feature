Feature: policy lint
  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F2
  @policy.lint.01
  Scenario: Turning on the round cap leaves the rounds recorded before the approval alone
    Given a change with five plan review rounds in a repository without review-rounds
    When review-rounds is set to error with max_rounds 3, a person approves the policy and canon gate check runs
    Then the gate has no violation and one line says how many earlier records review-rounds passed over
    And the fourth round of a change started afterwards is refused with REVIEW_ROUND_CONFLICT and nothing is written

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F2
  @policy.lint.02
  Scenario: Tightening a rule hides no violation that already stood and adds none for earlier records
    Given an approved limit of 300 commits for evidence-stale, evidence 310 commits behind and evidence 250 commits behind
    When the limit is set to 200 and approved, and the policy is then approved again after a change to another rule
    Then after each approval the evidence 310 commits behind is still a violation and the evidence 250 commits behind is not one
    And evidence recorded after the limit of 200 was approved is a violation once it is 201 commits behind

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F2
  @policy.lint.03
  Scenario: An approval records only what changed and asks the person for no date
    Given an approved policy with two lint rules, lint.exclude_lanes and risk_routing
    When one rule is changed and approved, lint.exclude_lanes and risk_routing are changed and approved, and the policy is approved again with only a comment changed
    Then the first approval adds that rule with its new value and the time of the approval, the second adds the two keys, and the third adds nothing
    And canon policy get shows since when each rule has its present value

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-72-lint.F2
  @policy.lint.04
  Scenario: A loosened rule is loose at once, for earlier records too
    Given a violation of evidence-missing at error and evidence 250 commits behind an approved limit of 200
    When evidence-missing is set to warn, the limit is set to 300 and a person approves the policy
    Then the first is a warning and the second is nothing, and the gate exits 0

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F2
  @policy.lint.05
  Scenario: Under a policy nobody ever approved, a rule that is turned on refuses new writes and judges no earlier record
    Given a policy without any approval that sets review-rounds to error with max_rounds 3, and a change with five rounds recorded before
    When canon gate check runs, and round 4 of another change is recorded after its round 3
    Then the gate has no violation of review-rounds and says that the policy is not approved
    And round 4 is refused and nothing is written

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F2
  @policy.lint.06
  Scenario: A rule about a state looks at the time of the record that made the state
    Given a subject without evidence that moved to verifying before evidence-missing was given a scope of verifying, one that moved after it, evidence recorded before test-missing was raised to error whose test is gone, and such evidence recorded after it
    When canon gate check runs, and runs again after the scenario index is built again
    Then both times only the later subject and the later evidence are violations
    And moving the earlier subject to building and to verifying again makes it one too

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F2
  @policy.lint.07
  Scenario: A stage that had reached the cap before it was turned on may take one more round
    Given a cap of 3 approved after one change had reached round 3 and another round 5
    When the next round of each is recorded, and then the one after it
    Then round 4 and round 6 are written, and round 5 of the first and round 7 of the second are refused

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F2
  @policy.lint.08
  Scenario: Asking about more lanes or more risks does not reach earlier records
    Given records that lint.exclude_lanes left out and records that no entry of risk_routing named
    When the lane is removed from lint.exclude_lanes, a risk that needs a role is added to risk_routing and a person approves the policy
    Then canon gate check has no violation for the earlier records and counts them as passed over
    And the same records written after the approval are violations

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-72-lint.F2
  @policy.lint.09
  Scenario: A rule that a later canon adds judges only records written since its release
    Given a rule with a release date and a default of warn, which the policy does not write, and one record that breaks it before that date and one after it
    When canon gate check runs
    Then only the later record is a warning and the gate exits 0

  # canon: {"schema":1,"at":"2026-12-28T07:01:35Z","actor":{"agent_id":"lint-design","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-72-lint.F2
  @policy.lint.10
  Scenario: An approval whose history does not read never passes for one without a history
    Given an approved policy whose approval file has a history step with an unknown rule, a value of the wrong type, a step without a time or steps out of order
    When canon gate check and a write that a lint rule judges run
    Then the gate exits 1 and says that the approval of the policy does not read
    And the write is refused and nothing is written
