Feature: policy expressions
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:policy-expressions
  @case:failure
  @policy.expressions.01
  Scenario: A misspelled field is refused at write time and the refusal names what was expected
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given an expression bound to the task record kind
    When it references a field the kind never declares
    Then compilation fails with exactly one diagnostic, an undeclared field
    And the diagnostic names the offending field and lists the fields that were expected
    And the author is never left guessing which identifier was wrong

  @subject:policy-expressions
  @case:failure
  @policy.expressions.02
  Scenario: A function outside the allowlist is refused, named
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given an expression bound to a record kind
    When it calls a function the binding set does not allowlist
    Then compilation fails with an unknown-function diagnostic carrying that function's name
    And the expression language stays closed rather than inheriting whatever the host CEL runtime offers

  @subject:policy-expressions
  @case:failure
  @policy.expressions.03
  Scenario: An incompatible comparison is refused at write time, not at evaluation
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a field whose type the schema resolves statically
    When an expression compares it against a literal of an incompatible type
    Then compilation fails with an operator type mismatch naming the operator
    And the mismatch is caught when the policy is written, never deferred to the run that needed the verdict

  @subject:policy-expressions
  @case:edge
  @policy.expressions.04
  Scenario: A field whose shape is genuinely unknown stays deferred rather than over-rejected
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a record field that resolves to open JSON, so its inner shape is unknowable at write time
    When an expression selects a member off that field
    Then compilation accepts it, deferring the question to evaluation
    And the write-time checker refuses only what it can prove wrong

  @subject:policy-expressions
  @case:happy
  @policy.expressions.05
  Scenario: The flat form and the expression form of a policy section resolve the same answer
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given one repo whose policy states its trust requirements as flat values
    And a second repo stating the equivalent requirements as bound expressions
    When both are resolved against every verdict a record can carry
    Then the resolved requirement is identical between the two at every one of them
    And an expression is a way of writing a requirement, never a second policy semantics

  @subject:policy-expressions
  @case:failure
  @policy.expressions.06
  Scenario: One unusable expression is dropped with a diagnostic and its siblings still resolve
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy section carrying a flat requirement beside a bound expression that cannot compile
    When the policy is resolved
    Then the unusable entry is dropped and recorded as a diagnostic
    And every other entry in the same section still resolves
    And a single bad predicate never silences the whole policy

  @subject:policy-expressions
  @case:edge
  @policy.expressions.07
  Scenario: An absent optional section resolves to its documented default, not a poisoned value
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy file that declares trust requirements and nothing else
    When it is resolved
    Then the optional coverage section resolves as absent
    And absence is distinguishable from a section that was present and broken

  @subject:policy-expressions
  @case:failure
  @policy.expressions.08
  Scenario: A misspelled key inside an opt-in section poisons it rather than being ignored
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy file whose coverage section spells one of its keys wrong
    When it is resolved
    Then the section resolves as invalid, not as its default
    And the typo can never quietly disable a requirement the author believed they had turned on

  @subject:policy-expressions
  @case:failure
  @policy.expressions.09
  Scenario: A poisoned section does not discard the rest of the file
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy file carrying a valid trust requirement and a coverage section with an illegal value
    When it is resolved
    Then the coverage section resolves as invalid
    And the trust requirement beside it survives unchanged
    And the failure is scoped to the section that caused it

  @subject:policy-expressions
  @case:happy
  @policy.expressions.10
  Scenario: Risk tiers remain declarative and do not extend the closed CEL profile
  # canon: {"schema":1,"at":"2026-10-01T00:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy with path and effect matchers under risk_tiers
    When the policy is resolved
    Then rank selects the highest matching tier
    And malformed tier entries produce explicit diagnostics and are not enabled
    And the risk_tiers section remains declarative, adding no CEL expression or InvalidPredicate diagnostic

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:policy-expressions
  @case:happy
  @policy.expressions.30
  Scenario: Approving the policy records its digest, approver, time and note
    Given a repository with a .canon/policy.yaml
    When a human runs canon policy approve --approver <who> --note <text>
    Then .canon/policy.approval.json records the sha256 of the policy bytes, the approver, the time and the note
    And the success line says the file was written directly, with nothing to promote
    And neither canon's .gitignore nor the one canon init writes ignores the approval file

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:policy-expressions
  @case:failure
  @policy.expressions.31
  Scenario: Approving a repo with no policy is refused
    Given a repository with no .canon/policy.yaml
    When canon policy approve runs
    Then it is refused with exit 2
    And no approval file is written

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:policy-expressions
  @case:edge
  @policy.expressions.32
  Scenario: The gate advises on an unapproved policy and fails on one changed since its approval
    Given a repository with a policy
    When canon status and canon gate check run before any approval, after an approval, and after the policy changes
    Then status warns that the policy is not approved, then says nothing, then warns that it changed since its approval
    And gate check exits 0, 0 and 1, and its violation names both digests

  # canon: {"schema":1,"at":"2026-10-26T11:43:35Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:policy-expressions
  @case:happy
  @flow:canon-0-30-spec-backfill.F3
  @policy.expressions.33
  Scenario: Policy show reports the policy digest and whether its approval holds, no longer holds, or is absent
    Given a repo whose .canon/policy.yaml no human has approved
    When canon policy get is run, with and without --json
    Then it exits 0 with state unapproved, the policy path, a sha256 policyDigest and no approver
    And once the human has approved it, state is approved and the approver, time, note and approved digest are shown, the approved digest equal to the policy digest
    And once the policy is edited after the approval, state is changed, the policy digest follows the new bytes, the approved digest keeps the old ones and the human form shows approval: changed
    And a repo with no policy file shows state none and no digest
    And policy show writes nothing

  # canon: {"schema":1,"at":"2026-10-26T11:43:35Z","actor":{"agent_id":"impl-030-sb-f2","role":"implementer","session_id":"sb-f2-2026-10-26"}}
  @subject:policy-expressions
  @case:failure
  @flow:canon-0-30-spec-backfill.F3
  @policy.expressions.34
  Scenario: Policy show outside a configured repo is refused with CONFIG_REQUIRED
    Given a directory with no canon.yaml in it or in any parent
    When canon policy get is run, with and without --json
    Then it exits 2 with CONFIG_REQUIRED and field /repo
    And nothing was written
