Feature: gate fix-look
  # canon: {"schema":1,"at":"2026-12-26T22:38:43Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-26T22:38:44Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.01
  Scenario: New evidence alone does not ship a fix nobody else read
    Given a blocker its implementer closed fixed, and the same checks recorded again
    When canon gate check, canon status and canon subjects move read the subject
    Then the gate and the move report open-blocker, and both name the fix commit and canon reviews scenario
    And status names the review and no command that ships

  # canon: {"schema":1,"at":"2026-12-26T22:38:45Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.02
  Scenario: One review of the fix from another session settles the blocker and the subject ships
    Given a blocker closed fixed with new evidence after it
    When a reviewer of another session signs a review of one scenario
    Then the gate passes and the subject ships

  # canon: {"schema":1,"at":"2026-12-26T22:38:46Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.03
  Scenario: A review by the closer, by the session of the evidence, or from before the close is not the look
    Given a blocker closed fixed with new evidence after it
    When the reviews of the scenarios are one from before the close, one by the actor that closed and one from the session that closed
    Then the blocker still waits for one look

  # canon: {"schema":1,"at":"2026-12-26T22:38:47Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.04
  Scenario: The look and the evidence count in either order, and one look settles every blocker about its scenario
    Given two blockers closed fixed
    When a reviewer signs one review and the evidence is recorded again after it
    Then both are settled

  # canon: {"schema":1,"at":"2026-12-26T22:38:48Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.05
  Scenario: A blocker that names a scenario waits for a look at that scenario
    Given a blocker that names one scenario, closed fixed with new evidence
    When another scenario of the subject is reviewed, then the one it names
    Then only the second review settles it

  # canon: {"schema":1,"at":"2026-12-26T22:38:49Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.06
  Scenario: A reviewer who recorded no evidence and closes the blocker itself has looked
    Given an open blocker
    When a reviewer closes it fixed from its own session and the evidence is recorded again
    Then no further review is asked

  # canon: {"schema":1,"at":"2026-12-26T22:38:50Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.07
  Scenario: A close as reviewer without a session, or from the session of the evidence, is not a look
    Given two open blockers
    When one is closed fixed as reviewer with no session and one from the session that recorded the evidence
    Then both wait for one look

  # canon: {"schema":1,"at":"2026-12-26T22:38:51Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.08
  Scenario: A blocker closed before 0.68 is asked for nothing new
    Given a blocker whose closing record has no first fixed mark, with new evidence after it
    When canon gate check reads it, and it is closed again with another commit
    Then the gate passes both times once the evidence is new, and the record still has no mark

  # canon: {"schema":1,"at":"2026-12-26T22:38:52Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.09
  Scenario: A look once taken keeps counting
    Given a settled blocker
    When the scenario's text changes so its review goes stale, and the blocker is closed again with another commit and new evidence
    Then no second look at the fix is asked

  # canon: {"schema":1,"at":"2026-12-26T22:38:53Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.10
  Scenario: A review of a commit without the fix is recorded and warns
    Given a blocker closed fixed by a commit the reviewed commit does not contain
    When a reviewer signs a review of the older commit
    Then the answer has the warning REVIEW_FIX_ABSENT naming the blocker and its fix, and the review counts

  # canon: {"schema":1,"at":"2026-12-26T22:38:54Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.11
  Scenario: The same review at the same commit is written again once a blocker was closed after it
    Given a review of a scenario and a blocker closed fixed after it at the same commit
    When the same reviewer reviews it twice more
    Then the first is written and settles the blocker, and the second is unchanged

  # canon: {"schema":1,"at":"2026-12-26T22:38:55Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.12
  Scenario: Without distinct_actor the look is asked and may be the author's own
    Given a policy with distinct_actor false and a blocker closed fixed with new evidence
    When the session that closed it reviews the scenario
    Then the blocker waited before the review and is settled after it

  # canon: {"schema":1,"at":"2026-12-26T22:38:56Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.13
  Scenario: A person ships over the missing look with an override
    Given a blocker that waits for one look
    When canon subjects move runs with --override-reason
    Then the subject ships and the gate lists the blocker as waived

  # canon: {"schema":1,"at":"2026-12-26T22:38:57Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.14
  Scenario: When every scenario a blocker names is retired before anyone looked, any evidenced scenario of the subject gives the look
    Given a blocker that names one scenario, closed fixed, and that scenario retired since
    When the gate reads it, then another scenario of the subject is reviewed
    Then it waits for one look until that review

  # canon: {"schema":1,"at":"2026-12-27T02:10:01Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.15
  Scenario: Evidence the reviewer records after the look leaves the blocker settled
    Given a blocker settled by a review, and one settled by a close as reviewer
    When each reviewer then records evidence of the scenario, before and after the subject ships
    Then no blocker waits again

  # canon: {"schema":1,"at":"2026-12-27T02:10:02Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.16
  Scenario: A look keeps counting when its scenario is deleted or moves to another subject
    Given a blocker that names no scenario, settled by a review of one
    When that scenario is deleted, or its @subject tag names another subject
    Then the blocker does not wait again

  # canon: {"schema":1,"at":"2026-12-27T02:10:03Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.17
  Scenario: A blocker looked at, deferred and closed fixed again is not looked at twice
    Given a blocker closed fixed and settled by a review
    When a reviewer defers it and the implementer closes it fixed again with new evidence
    Then no second look is asked, and its first_fixed mark is the first one

  # canon: {"schema":1,"at":"2026-12-27T02:10:04Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.18
  Scenario: Evidence somebody else recorded later does not make its author an independent reviewer
    Given evidence of the implementer, superseded by evidence CI recorded, and a blocker a third session closed fixed
    When the implementer reviews the scenario
    Then the blocker still waits for one look

  # canon: {"schema":1,"at":"2026-12-27T02:10:05Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.19
  Scenario: A blocker recorded as already fixed is read by its reviewer only when the call declares the role
    Given two blockers created with --disposition fixed, one with no role and one with --role reviewer
    When canon gate check runs, then the session of the first reviews the scenario
    Then only the first waits for a look, and its own review is not that look
    And the same create again is unchanged

  # canon: {"schema":1,"at":"2026-12-27T02:10:06Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.20
  Scenario: Whoever closed the blocker again before any look has not looked
    Given a blocker one session closed fixed and another closed again with another commit
    When the second reviews the scenario, then an independent reviewer does
    Then only the second review settles it

  # canon: {"schema":1,"at":"2026-12-27T02:10:07Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.21
  Scenario: A refusal names both times when a review is from before the close, and a clock that runs behind loses no look
    Given a review recorded before the blocker was closed fixed
    When canon gate check runs
    Then the violation names the time of that review and of the close
    And a review recorded after the close settles it even when its time is earlier

  # canon: {"schema":1,"at":"2026-12-27T02:40:10Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.22
  Scenario: Whoever looked at a fix does not record the first new evidence it waits for
    Given a blocker closed fixed whose fix one session read, by a review or by closing it as the reviewer
    When that session records evidence of a scenario the blocker waits for, committed or staged
    Then canon refuses with EVIDENCE_DENIED, SELF_REVIEW, and nothing is written
    And once somebody else has recorded that evidence it may record too, and with distinct_actor false nobody is compared

  # canon: {"schema":1,"at":"2026-12-27T02:40:11Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.23
  Scenario: A settled blocker stays settled whatever evidence comes later
    Given a blocker whose fix was read and whose new evidence somebody else recorded
    When the reader's staged evidence is promoted, the reader records evidence for another subject that holds the change, or a branch with the reader's evidence is merged
    Then the blocker is settled, and a subject that shipped does not turn red

  # canon: {"schema":1,"at":"2026-12-27T02:40:12Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.24
  Scenario: A look at a fix on one branch is no look at another fix of the same blocker
    Given a blocker with one look, whose closing record came from another branch with another first close
    When canon gate check runs
    Then the blocker waits for a look at that fix

  # canon: {"schema":1,"at":"2026-12-27T02:40:13Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.25
  Scenario: Evidence that waits for promotion tells its author
    Given a blocker closed fixed, evidence of one session in staging and evidence of another in the ledger
    When the session of the staged evidence reviews the scenario
    Then the blocker still waits for a look

  # canon: {"schema":1,"at":"2026-12-27T02:40:14Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.26
  Scenario: A look an older canon moved to the archive counts
    Given a settled blocker whose look lies in the archive
    When canon gate check runs
    Then the blocker is settled

  # canon: {"schema":1,"at":"2026-12-27T02:40:30Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F1
  @gate.fix-look.27
  Scenario: A batch skips the scenario whose fix its recorder looked at and records the others
    Given a blocker of one scenario closed fixed, read by the session that records a report of two scenarios
    When it runs canon evidence add-all, then again with a report of that scenario alone
    Then the first records the other scenario, names the skipped one with its blocker and exits 0
    And the second is refused with EVIDENCE_DENIED and writes nothing
