Feature: format compat
  # canon: {"schema":1,"at":"2026-12-18T03:50:25Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-18T03:50:25Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:happy
  @flow:canon-0-58b-migrate-dsse.F7
  @flow:canon-0-62-dangling-findings.F2
  @format.compat.01
  Scenario: Seventeen closed record kinds, with preservation_event as candidate and no kind 0.58b changed still under its 0.58a decision, and shipped skills pass the zero-SSH audit
    Given the record kind registry and shipped canon/skills reference docs
    When kind registry checks and the zero-SSH skills audit run
    Then there are seventeen closed kinds with preservation_event as candidate and PREMIS codes, and change_state, evidence and strategy_item are stable and name a later decision than the one of 0.58a
    And shipped skills contain zero retired ssh-keygen or legacy SSH namespace references

  # canon: {"schema":1,"at":"2026-12-18T03:50:58Z","actor":{"agent_id":"canon-impl-058b","role":"implementer"}}
  @subject:record-format
  @case:failure
  @flow:canon-0-58b-migrate-dsse.F7
  @format.compat.02
  Scenario: Reusing 0.58a decision reference for an incompatible 0.58b schema change fails the kind_stability check
    Given an incompatible schema change on a stable record kind whose decision reference stays unchanged from 0.58a
    When check_schema_compatibility runs
    Then the stability check reports the incompatible schema change and fails
