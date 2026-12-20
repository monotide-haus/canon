Feature: review round-cap
  # canon: {"schema":1,"at":"2026-12-20T12:36:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-20T12:36:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-review-round-cap.F1
  @review.round-cap.01
  Scenario: A reviews.max_rounds cap in policy is read and enforced; without the key rounds are unlimited
    Given a repository whose .canon/policy.yaml sets reviews.max_rounds to 3, and a second one without a reviews section
    When canon gate check runs and canon reviews brief records round 3 and round 4 in each
    Then the capped repository reports no policy-keys violation, writes round 3 and refuses round 4, and the uncapped one writes round 7 as before

  # canon: {"schema":1,"at":"2026-12-20T12:37:00Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-review-round-cap.F1
  @review.round-cap.02
  Scenario: A malformed reviews section or an unparsable policy refuses both write commands and raises one violation
    Given policies holding reviews null, an empty reviews map, max_rounds 0, -1, 2.5 or "3", an unknown key under reviews, and a policy file that does not parse
    When canon gate check, canon reviews brief and canon findings create run
    Then each malformed section gives one review-round-cap violation, and both write commands refuse with CONFIG_INVALID reason POLICY without writing

  # canon: {"schema":1,"at":"2026-12-20T12:37:27Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-review-round-cap.F2
  @review.round-cap.03
  Scenario: Plan reviews at the cap are written, and an over-cap plan round is written with an escalation
    Given a repository with cap 3 and a brief whose plan stage reached round 3
    When two reviewers record round 3 on the same digest, round 4 is recorded with --escalation guillotine#1, and a plan finding names the archived round-1 plan review
    Then both round-3 reviews are written, the round-4 review stores plan.escalation with its ref and actor, the delegation hint for round 4 names --escalation, and the finding stores stage plan

  # canon: {"schema":1,"at":"2026-12-20T12:38:07Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-review-round-cap.F2
  @review.round-cap.04
  Scenario: Over-cap and backward plan rounds and unneeded or malformed escalations are refused
    Given a repository with cap 3 and a change whose brief was edited after a round-2 plan review
    When canon reviews brief records round 4 without escalation, round 1 or 2 on the new digest, round 3 with an escalation, an escalation without a cap, and the escalation "x"
    Then the commands refuse with REVIEW_ROUND_CONFLICT OVER_CAP exit 2, BACKWARD, REVIEW_ARGUMENT_INVALID ESCALATION_UNNEEDED twice and ESCALATION_SHAPE, and nothing is written

  # canon: {"schema":1,"at":"2026-12-20T12:38:28Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-review-round-cap.F3
  @review.round-cap.05
  Scenario: Findings count rounds per stage, store their stage, and keep an escalation through close
    Given a repository with cap 3 and a change whose plan stage is at round 3
    When a code-stage finding is created at round 1 with a free seq and no --review, a code-stage finding at round 4 with --escalation MEM-VIV-2612-0000-0, and that finding is closed
    Then the findings are written with stage code, the escalation is stored, the closed version keeps escalation and stage, and review-round-cap passes

  # canon: {"schema":1,"at":"2026-12-20T12:39:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-review-round-cap.F3
  @review.round-cap.06
  Scenario: Backward and over-cap finding rounds are refused, staged findings and batch order included
    Given a repository with cap 3 and write.promote manual holding a staged code-stage finding at round 2
    When findings create runs at round 1, an --input batch of round 2 then round 1 runs, round 4 runs without escalation, and an occupied seq is reused
    Then round 1 is refused with BACKWARD, the batch is refused at its second element, round 4 with OVER_CAP, and the occupied seq with FINDING_EXISTS first

  # canon: {"schema":1,"at":"2026-12-20T12:39:42Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-review-round-cap.F4
  @review.round-cap.07
  Scenario: Escalated over-cap rounds and closed changes pass review-round-cap
    Given a repository with cap 3 holding an open change with round-4 findings one of which carries an escalation, a shipped change and a dropped change with unescalated round-5 records
    When canon gate check runs
    Then review-round-cap reports nothing for any of the three changes

  # canon: {"schema":1,"at":"2026-12-20T12:40:24Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-review-round-cap.F4
  @review.round-cap.08
  Scenario: Unescalated over-cap rounds of an open change fail review-round-cap and block shipping until one later escalation covers them
    Given a repository with cap 3 holding an open change with unescalated code-stage findings at rounds 4 and 5 written before the key was set
    When canon gate check runs, canon subjects move --to shipped runs with and without a status override, a round-4 finding is attempted without and with an escalation, one escalated round-5 finding is added, and the move runs again
    Then the gate reports change#code.4 and change#code.5, the move is refused both times, the plain round-4 finding is refused with OVER_CAP and a hint that round 5 is already recorded, the escalated one with BACKWARD, the escalated round-5 finding clears both violations, the ship guard no longer reports review-round-cap, and without the key the same ledger passes

  # canon: {"schema":1,"at":"2026-12-20T12:41:30Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-review-round-cap.F5
  @review.round-cap.09
  Scenario: canon init writes reviews.max_rounds 3 into a new repository's policy
    Given an empty directory
    When canon init runs
    Then the written .canon/policy.yaml holds reviews.max_rounds 3

  # canon: {"schema":1,"at":"2026-12-20T12:41:59Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-review-round-cap.F5
  @review.round-cap.10
  Scenario: canon migrate leaves an existing policy without reviews unchanged
    Given an existing repository whose policy has no reviews section
    When canon migrate runs
    Then the policy gains no reviews section and its digest is unchanged
