Feature: ledger compact
  # canon: {"schema":1,"at":"2026-12-16T09:25:48Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-16T09:25:48Z","actor":{"agent_id":"canon-implementer-057","role":"implementer"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-57-fixes.F4
  @ledger.compact.01
  Scenario: ledger compact keeps both findings that share an id in the ledger and still archives the older open record of a finding whose close is there
    Given a step
