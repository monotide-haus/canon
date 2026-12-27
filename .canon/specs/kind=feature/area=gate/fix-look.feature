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
