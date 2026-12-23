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
    Then each malformed section gives one review-round-cap violation, and both write commands refuse with CONFIG_INVALID reason POLICY and no error.field, without writing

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
  @flow:canon-0-62-brief-contract-digest.F3
  @review.round-cap.04
  Scenario: Over-cap and backward plan rounds and unneeded or malformed escalations are refused
    Given a repository with cap 3 and a change whose brief had a contract section edited after a round-2 plan review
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

  # canon: {"schema":1,"at":"2026-12-23T00:09:28Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-4-review-cap-since.F1
  @review.round-cap.11
  Scenario: Rounds recorded before the start time never break the cap
    Given plan review rounds 4 to 7 recorded with no cap, and a policy that then caps rounds at 3
    When `reviews.since` is set to now and `canon gate check` runs
    Then the four rounds reported without the start time are no longer reported
    And a later round past the limit is reported until the start time is moved past it
    And the policy `canon init` writes has no start time

  # canon: {"schema":1,"at":"2026-12-23T00:09:29Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-4-review-cap-since.F1
  @review.round-cap.12
  Scenario: An unusable start time is one violation and refuses both writes
    Given a start time that is not a time, does not exist, has no offset, is empty or lies in the future
    When `canon gate check`, `canon reviews brief` and `canon findings create` run
    Then the gate reports one review-round-cap violation and both writes are refused with nothing written
    And editing the start time of an approved policy fails the gate until a human approves the policy again

  # canon: {"schema":1,"at":"2026-12-23T00:09:29Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-4-review-cap-since.F2
  @review.round-cap.13
  Scenario: A stage ends at the cap or one past its highest earlier round
    Given a cap of 3 and stages that reached round 2, 3 and 5 before the start time
    When findings are recorded at rounds 3, 4 and 6 of those stages
    Then each is written and the next round is refused as over the cap
    And round 7 of the last stage is written with an escalation and nothing is reported

  # canon: {"schema":1,"at":"2026-12-23T00:09:30Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-4-review-cap-since.F2
  @review.round-cap.14
  Scenario: Rounds past the limit, backward rounds and unneeded escalations are refused
    Given a cap of 3 and a stage that reached round 5 before the start time, and a new change
    When rounds 7 and 4 without escalation, round 6 with an escalation, and round 4 of the new change are recorded
    Then each is refused with nothing written, the round 7 refusal naming the limit 6
    And closing an old finding changes no limit: round 7 is still refused and round 6 is written

  # canon: {"schema":1,"at":"2026-12-23T00:09:31Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:edge
  @flow:canon-0-61-4-review-cap-since.F2
  @flow:canon-0-62-brief-contract-digest.F3
  @review.round-cap.15
  Scenario: The delegation hint and canon context follow the start time
    Given a delegated brief approval, a cap of 3 and a plan stage that reached round 5 before the start time
    When the brief's contract changes and `canon briefs get` runs, at round 6 and again at round 7
    Then the hint asks for round 6 without an escalation and for round 7 with one
    And `canon context` shows the start time beside the cap

  # canon: {"schema":1,"at":"2026-12-23T00:09:31Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:happy
  @flow:canon-0-61-4-review-cap-since.F3
  @review.round-cap.16
  Scenario: A round past the cap recorded since the start time is reported and blocks shipping
    Given a new change whose round 4 was recorded after the start time while the policy had no cap
    When the cap is restored, `canon gate check` runs and the subject is moved to shipped
    Then the gate reports that round and the move is refused for the round cap

  # canon: {"schema":1,"at":"2026-12-23T00:09:32Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:review-attestation
  @case:failure
  @flow:canon-0-61-4-review-cap-since.F3
  @review.round-cap.17
  Scenario: An unreadable old version of a finding is reported and refuses the next round
    Given a closed finding whose archived first version cannot be read
    When a start time is set, `canon gate check` runs and another finding is recorded
    Then the gate reports the change, and the write is refused as a corrupt record with nothing written
    And without a start time the cap does not read that version
