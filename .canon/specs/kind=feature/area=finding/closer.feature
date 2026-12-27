Feature: finding closer
  # canon: {"schema":1,"at":"2026-11-06T04:57:05Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}

  # canon: {"schema":1,"at":"2026-11-06T04:57:05Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-38-finding-closer.F1
  @finding.closer.01
  Scenario: An implementer or orchestrator closes a finding fixed and the record carries that role
    Given a committed open finding raised by a reviewer
    When a call that declares the implementer role, then one that declares the orchestrator role, closes it with --disposition fixed
    Then the close is recorded and the closing version's actor role is the declared role
    And the actor is the caller, and the reviewer who raised the finding is unchanged

  # canon: {"schema":1,"at":"2026-11-06T04:57:16Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F1
  @finding.closer.02
  Scenario: A role declared with --as or CANON_ROLE and a different --role is refused and writes nothing
    Given a committed open finding and a call that declares the implementer role with --as or CANON_ROLE
    When it passes --role reviewer
    Then the call is refused as FINDING_ARGUMENT_INVALID naming --role, with exit 2
    And no record is staged or committed and the finding stays open

  # canon: {"schema":1,"at":"2026-11-06T04:57:22Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F2
  @finding.closer.03
  Scenario: A call under a role other than reviewer cannot close a finding rejected or deferred
    Given a committed open blocker finding
    When a call that declares the implementer, the orchestrator or the planner role closes it with --disposition rejected, then with --disposition deferred, each with a reason
    Then each is refused with FINDING_ROLE_DENIED, exit 2, not retryable
    And the hint names --as reviewer

  # canon: {"schema":1,"at":"2026-11-06T04:57:28Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F2
  @finding.closer.04
  Scenario: After the refusal the finding is still open and its blocker still blocks the gate
    Given a committed open blocker finding on a change a subject adopts, and a refused rejected close from an implementer
    When the finding list and the gate are read
    Then the finding is still open, nothing was staged, and the blocker still blocks the gate

  # canon: {"schema":1,"at":"2026-11-06T04:57:34Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-38-finding-closer.F3
  @finding.closer.05
  Scenario: A reviewer closes a finding fixed, rejected or deferred and the record says reviewer
    Given a committed open finding
    When a call that declares the reviewer role closes it fixed, another rejected with a reason, another deferred with a reason
    Then each is closed and the closing version's actor role is reviewer

  # canon: {"schema":1,"at":"2026-11-06T04:57:39Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F3
  @finding.closer.06
  Scenario: A reviewer closing rejected without a reason is still refused
    Given a committed open finding
    When a reviewer closes it rejected without --reason
    Then the call is refused as FINDING_REASON_REQUIRED, exit 2, as before this change
    And nothing is recorded

  # canon: {"schema":1,"at":"2026-11-06T04:57:52Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-38-finding-closer.F4
  @finding.closer.07
  Scenario: A call that declares no role closes a finding as fixed and the record carries no role
    Given a committed open finding and a call that declares no role and passes no --role
    When it closes the finding with --disposition fixed
    Then the close is recorded and the closing version has no role, never reviewer

  # canon: {"schema":1,"at":"2026-11-06T04:58:07Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F4
  @finding.closer.08
  Scenario: Before a finding is closed the list names no closer
    Given a committed open finding
    When canon findings list reads it before any close
    Then the row has no closer and no closer role, in JSON

  # canon: {"schema":1,"at":"2026-11-06T04:58:20Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-38-finding-closer.F5
  @finding.closer.09
  Scenario: The list names who closed each closed finding and under which role
    Given findings closed by a reviewer, by an implementer and by a call with no role
    When canon findings list runs, in JSON and as a table
    Then each closed finding names the actor that closed it and the role, or none, and an open one names neither

  # canon: {"schema":1,"at":"2026-11-06T04:58:26Z","actor":{"agent_id":"impl-finding-closer","session_id":"s-0-38-finding-closer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-38-finding-closer.F5
  @finding.closer.10
  Scenario: A finding closed by 0.37 lists without an error as written
    Given a finding closed by canon 0.37, whose closing version has the actor canon and the role reviewer
    When canon findings list reads it
    Then it lists without an error, naming canon and reviewer as written
    And the old record's bytes are not rewritten

  # canon: {"schema":1,"at":"2026-12-26T22:39:24Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.11
  Scenario: A call that declares no role cannot close a finding rejected or deferred
    Given a committed open blocker and a call with no --as, CANON_ROLE or --role
    When it closes the finding rejected, then deferred, each with a reason
    Then each is refused with FINDING_ROLE_DENIED and nothing is written, and the blocker still blocks the gate
    And the hint names the reviewer's command and the fixed close

  # canon: {"schema":1,"at":"2026-12-26T22:39:25Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.12
  Scenario: The session that recorded the evidence cannot dismiss another session's blocker as reviewer
    Given a blocker another session raised and evidence recorded by the closing session
    When that session closes it rejected with --as reviewer, naming its session with --session and then only through the harness variable
    Then each is refused with FINDING_ROLE_DENIED and reason SELF_REVIEW, and nothing is written
    And the hint says how a reviewer started from this session names its own

  # canon: {"schema":1,"at":"2026-12-26T22:39:26Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.13
  Scenario: A reviewer of another session, a finder of the blocker, a lighter finding and a call with no session are not refused
    Given evidence recorded by one session
    When a reviewer inside that session's harness names its own session, the session closes a blocker it raised and a should-fix of another, and a reviewer with no session closes one
    Then each is closed

  # canon: {"schema":1,"at":"2026-12-26T22:39:27Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:happy
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.14
  Scenario: A fixed close needs no role and records the harness session
    Given a committed open blocker and a harness that names its session
    When a call with no role and no --session closes it fixed
    Then the close is recorded with no role and with the harness session, and its first fixed mark names both

  # canon: {"schema":1,"at":"2026-12-26T22:39:28Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.15
  Scenario: Who raised a blocker is read from the record that raised it
    Given a blocker another session raised, closed fixed by the session that recorded the evidence
    When that session closes it rejected with --as reviewer
    Then it is refused with FINDING_ROLE_DENIED

  # canon: {"schema":1,"at":"2026-12-27T02:10:08Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.16
  Scenario: A session whose evidence was superseded cannot dismiss another session's blocker
    Given evidence of one session, superseded by evidence another recorded, and a blocker a third raised
    When the first session closes it rejected with --as reviewer
    Then it is refused with FINDING_ROLE_DENIED and reason SELF_REVIEW

  # canon: {"schema":1,"at":"2026-12-27T02:40:20Z","actor":{"agent_id":"canon-findings-068","role":"implementer"}}
  @subject:seen-before-shipping
  @case:failure
  @flow:canon-0-68-seen-before-shipping.F3
  @finding.closer.17
  Scenario: A session whose evidence waits for promotion cannot dismiss a blocker another session raised
    Given a blocker another session raised, and evidence of its scenario that a session left in staging
    When that session closes the blocker as rejected with the role reviewer
    Then canon refuses with FINDING_ROLE_DENIED and nothing is written
