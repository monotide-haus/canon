Feature: review release053
  # canon: {"schema":1,"at":"2026-12-08T19:19:35Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}

  # canon: {"schema":1,"at":"2026-12-08T19:19:35Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F2
  @review.release053.01
  Scenario: A chore brief under kinds [chore] is approved with a delegated line shaped as an unscoped one; a feature brief is refused with SCOPE_KINDS and nothing is written
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:25:56Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:failure
  @flow:canon-0-53.F2
  @review.release053.02
  Scenario: Under untouched a brief declaring touches [] is approved; no touches key is SCOPE_UNDECLARED and touches holding a listed value is SCOPE_UNTOUCHED
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:28:32Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:failure
  @flow:canon-0-53.F2
  @review.release053.03
  Scenario: A when over the subject of the change approves a brief of that subject; another subject, a missing Change record, a non-bool value and an error are SCOPE_WHEN
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:29:07Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F2
  @review.release053.04
  Scenario: An entry with no scope key approves any brief with the line of 0.52.1; when several keys fail only the first is the reason
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:29:42Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F2
  @review.release053.05
  Scenario: briefs get and status judge each entry on its own scope: ready inside, the reason outside, a delegated step only inside
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:30:33Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F1
  @review.release053.06
  Scenario: A changed scope is POLICY_UNAPPROVED until a human approves the policy; a human brief approval holds delegation back
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:31:41Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:failure
  @flow:canon-0-53.F1
  @review.release053.07
  Scenario: Valid kinds, untouched and when make a valid entry; unknown values, empty lists and a bad when make an invalid entry with no grant
    Given a step

  # canon: {"schema":1,"at":"2026-12-08T19:36:00Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:happy
  @flow:canon-0-53.F2
  @flow:canon-0-62-brief-contract-digest.F1
  @review.release053.12
  Scenario: Declaring touches on an old brief keeps its digest and plan review, but the delegation waits for a review that read it
    Given a delegation with a scope, and a brief that declares no touches, approved by a plan review and refused with SCOPE_UNDECLARED
    When touches: [] is added to the brief
    Then its digest is unchanged and the delegated approval is still refused with SCOPE_UNDECLARED
    And after a new approving plan review the delegated approval goes through

  # canon: {"schema":1,"at":"2026-12-08T19:37:08Z","actor":{"agent_id":"Impl053","role":"implementer","session_id":"s-0-53-impl"}}
  @subject:release-053
  @case:failure
  @flow:canon-0-53.F2
  @review.release053.13
  Scenario: A brief refused for its scope is approved by a human with a human line, and the delegated call is still outside the scope
    Given a step
