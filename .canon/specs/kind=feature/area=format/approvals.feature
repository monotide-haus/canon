Feature: format approvals
  # canon: {"schema":1,"at":"2026-12-18T03:47:26Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:47:26Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F4
  @format.approvals.01
  Scenario: Direct, relayed, and delegated briefs approve write supersedes-chained change_state approved records, preserve conditional policy co-approval, and reconcile crashes via the op-journal
    Given a change brief approved via direct, relayed, or delegated canon briefs approve including an injected crash before the display line
    When canon briefs approve runs and reconciles through the op-journal
    Then authoritative supersedes-chained change_state approved records and conditional policy co-approval are written and display lines are repaired without appending a second approval record

  # canon: {"schema":1,"at":"2026-12-18T03:47:56Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F4
  @format.approvals.02
  Scenario: Hand-added Approved lines count as unapproved, forked or cyclic supersedes chains fail gate check with change-state-fork, and on_behalf_of without quoted_from fails as RECORD_MALFORMED
    Given a hand-added Approved line without a change_state record, a forked or cyclic supersedes chain, and a change_state carrying on_behalf_of without quoted_from
    When canon status, canon gate check, and canon query inspect the repository
    Then the hand-added line counts as unapproved, the forked chain fails with change-state-fork, and the unquoted relay record fails as RECORD_MALFORMED
