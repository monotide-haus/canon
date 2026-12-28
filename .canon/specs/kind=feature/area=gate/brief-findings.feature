Feature: gate brief-findings
  # canon: {"schema":1,"at":"2026-12-23T00:09:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-23T00:09:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-4-brief-findings.F1
  @gate.brief-findings.01
  Scenario: The gate, status and a refused subject move name the brief review that settles a fixed brief blocker
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When `canon gate check` and `canon status` run, the subject is reopened to verifying, and `canon subjects move` is asked to ship it
    Then the gate reports the blocker as open-blocker, naming `canon reviews brief` for round 2 and no scenario or evidence command
    And `canon status` names the same step before and after the reopen, and the refused ship gives the gate's message

  # canon: {"schema":1,"at":"2026-12-23T00:09:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F1
  @flow:canon-0-62-brief-contract-digest.F3
  @gate.brief-findings.02
  Scenario: A fixed brief with no author record of its current text is attributed before it is reviewed
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the blocker is closed `fixed` and a contract section of the brief was then edited without being attributed
    When `canon gate check` and `canon status` run
    Then both name `canon briefs attribute` before the round 2 `canon reviews brief`

  # canon: {"schema":1,"at":"2026-12-23T00:09:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F1
  @gate.brief-findings.03
  Scenario: Past the review round cap the wait names --escalation
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And the policy caps review rounds at 1
    When `canon gate check` runs
    Then the message says the round 2 review needs `--escalation`

  # canon: {"schema":1,"at":"2026-12-23T00:09:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.04
  Scenario: An independent approving brief review settles every fixed brief-review blocker of the change
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And two brief-review blockers of the change were closed `fixed`
    When an independent reviewer approves the brief as it stands in round 2
    Then `canon gate check` reports no open blocker, with no new evidence

  # canon: {"schema":1,"at":"2026-12-23T00:09:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.05
  Scenario: An approve recorded before the close settles the blocker too
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed, and an independent reviewer approved it in round 2
    When the blocker is then closed `fixed`
    Then `canon gate check` reports no open blocker

  # canon: {"schema":1,"at":"2026-12-23T00:09:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.06
  Scenario: A brief with no author record excludes no reviewer
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When a reviewer approves the brief in round 2 and the brief has no author record
    Then `canon gate check` reports no open blocker

  # canon: {"schema":1,"at":"2026-12-23T00:09:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.07
  Scenario: New evidence and a look at the fix settle a fixed brief blocker without an approve
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When new evidence is recorded for one of the two scenarios, then for the other
    Then the blocker stays reported after both, waiting for a brief review
    And it is no longer reported once a reviewer who did not write the fix reviews one scenario

  # canon: {"schema":1,"at":"2026-12-23T00:09:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.08
  Scenario: After the change ships, a brief edit or a later revise reopens nothing
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And an independent reviewer and the owner approved the brief, and the change shipped
    When the brief is edited and attributed, then reviewed with `revise`
    Then `canon gate check` reports no open blocker after either

  # canon: {"schema":1,"at":"2026-12-23T00:09:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.09
  Scenario: An approve by an author of the brief settles nothing
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When the brief's author approves it, then another reviewer approves it in the author's session
    Then the blocker stays reported after each, asking for a later review round

  # canon: {"schema":1,"at":"2026-12-23T00:09:19Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.10
  Scenario: An approve of the finding's own round settles nothing
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When an independent reviewer approves the brief in round 1
    Then the blocker stays reported, asking for round 2

  # canon: {"schema":1,"at":"2026-12-23T00:09:20Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.11
  Scenario: A later revise of the same text reopens the blocker
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And an independent round 2 approve settled it
    When a round 3 review of the same text says `revise`
    Then the blocker is reported again, asking for round 4

  # canon: {"schema":1,"at":"2026-12-23T00:09:20Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.12
  Scenario: The owner's approval alone settles nothing
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    When the owner approves the brief
    Then the blocker stays reported, asking for the round 2 brief review

  # canon: {"schema":1,"at":"2026-12-23T00:09:21Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @flow:canon-0-62-brief-contract-digest.F2
  @gate.brief-findings.13
  Scenario: Before the change ships, a contract edit after the approve brings the report back until a new approve
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And the brief was approved by an independent reviewer in round 2 and by the owner
    When a contract section of the brief is edited and attributed
    Then the blocker is reported again, asking for round 3
    And an independent round 3 approve of the new text settles it

  # canon: {"schema":1,"at":"2026-12-23T00:09:21Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F2
  @gate.brief-findings.14
  Scenario: A record that cannot be read stops the review from settling, and new evidence with a look at the fix still settles
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And an independent round 2 approve settled it
    When the author record holds a merge conflict marker or bytes that are not text, or the approving review or the brief cannot be read
    Then the blocker is reported again each time, and settles once the file is restored
    And with a corrupt author record, new evidence for both scenarios and a look at the fix still settle it

  # canon: {"schema":1,"at":"2026-12-23T00:09:21Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-4-brief-findings.F3
  @gate.brief-findings.15
  Scenario: A blocker that names no review waits for new evidence
    Given a shipped subject with two evidenced scenarios and a new change with a blocker that names no review
    When the blocker is closed `fixed` and an independent reviewer then approves the brief
    Then `canon gate check` keeps asking for new evidence of both scenarios
    And evidence for both and one look at the fix settle it

  # canon: {"schema":1,"at":"2026-12-23T00:09:22Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F3
  @gate.brief-findings.16
  Scenario: A blocker that names a scenario review waits for new evidence
    Given a shipped subject with two evidenced scenarios and a new change with a blocker that names a scenario review
    When the blocker is closed `fixed` and an independent reviewer then approves the brief
    Then `canon gate check` keeps asking for new evidence of both scenarios
    And evidence for both and one look at the fix settle it

  # canon: {"schema":1,"at":"2026-12-23T00:09:22Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F3
  @gate.brief-findings.17
  Scenario: A brief-review blocker that names a scenario asks for that scenario's evidence alone
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the blocker names one of the two scenarios, and is closed `fixed` on a fixed brief
    When an independent reviewer approves the brief
    Then `canon gate check` asks for new evidence of the named scenario only, as it did before the approve
    And evidence for that scenario and one review of it settle it

  # canon: {"schema":1,"at":"2026-12-23T00:09:23Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-4-brief-findings.F3
  @gate.brief-findings.18
  Scenario: When the review a blocker names cannot be read, no brief review settles it
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And an independent round 2 approve settled it
    When the review the blocker names cannot be read
    Then `canon gate check` asks for new evidence of both scenarios

  # canon: {"schema":1,"at":"2026-12-23T00:09:23Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:edge
  @flow:canon-0-61-4-brief-findings.F3
  @gate.brief-findings.19
  Scenario: A blocker that new evidence settled is never reported again
    Given a shipped subject with two evidenced and reviewed scenarios, and a new change whose brief review raised a blocker
    And the brief was fixed and attributed and the blocker closed `fixed`
    And new evidence for both scenarios and a look at the fix settled it
    When a later review says `revise`, the brief is edited without attribution, and the author record and the named review become unreadable
    Then `canon gate check` reports no open blocker after any of these

  # canon: {"schema":1,"at":"2026-12-23T04:25:21Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-62-brief-contract-digest.F2
  @gate.brief-findings.20
  Scenario: Only a contract edit reopens a settled brief finding and the approval
    Given a brief blocker settled by an approving review, and the brief approved by the owner
    When the title is changed and a Materials section added
    Then the finding stays settled and the brief stays approved
    And after Out of scope is changed the gate waits for a round 3 review and canon briefs get names Out of scope
    And with that text restored both stand again

  # canon: {"schema":1,"at":"2026-12-23T04:45:10Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-6-small-fixes.F1
  @gate.brief-findings.21
  Scenario: Where the ship is proven, an approval of an older text settles the blocker, in a shallow clone too
    Given a fixed brief blocker approved by a reviewer and the owner, its subject then shipped, and the brief edited afterwards
    When canon gate check runs with the whole history, and again in a shallow clone that holds an approval older than the ship
    Then neither reports the blocker

  # canon: {"schema":1,"at":"2026-12-23T04:45:12Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F1
  @gate.brief-findings.22
  Scenario: A ship that cannot be told is reported with its reason until an approval of the current text
    Given a fixed brief blocker, the brief edited after its approving review, its subject then shipped, and the owner's approval recorded after the ship
    When canon gate check --json runs with the whole history, and again in a shallow clone
    Then the whole history reports open-blocker with no reason, waiting for a round 3 review
    And the shallow clone reports open-blocker with the reason ship_unproven and names git fetch --unshallow
    And after an approving review of the current text the blocker is no longer reported
