Feature: gate staleness off
  # canon: {"schema":1,"at":"2026-12-14T13:36:52Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-14T13:36:52Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F1
  @gate.staleness-off.01
  Scenario: Under mode off a stale-by-commits cell is not reported and the gate passes with no git on the PATH

  # canon: {"schema":1,"at":"2026-12-14T13:37:09Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.02
  Scenario: The same repository with mode absent reports stale-evidence

  # canon: {"schema":1,"at":"2026-12-14T13:37:26Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.03
  Scenario: Under mode off a bound file whose bytes are gone still reports stale-evidence

  # canon: {"schema":1,"at":"2026-12-14T13:37:44Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F1
  @gate.staleness-off.04
  Scenario: Under mode off status in a depth-1 clone prints no STALENESS_UNRESOLVABLE

  # canon: {"schema":1,"at":"2026-12-14T13:38:01Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.05
  Scenario: Under mode off an approval made before a commit that changed its paths does not count

  # canon: {"schema":1,"at":"2026-12-14T13:38:18Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F2
  @gate.staleness-off.06
  Scenario: Under mode warn the same approval still fails the gate through the risk check

  # canon: {"schema":1,"at":"2026-12-14T13:38:36Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F2
  @gate.staleness-off.07
  Scenario: Under mode warn the gate exits 0 and one stale_evidence advisory holds the cell

  # canon: {"schema":1,"at":"2026-12-14T13:38:54Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F2
  @gate.staleness-off.08
  Scenario: Under mode warn a missing bound file still fails the gate

  # canon: {"schema":1,"at":"2026-12-14T13:39:04Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F3
  @gate.staleness-off.09
  Scenario: A mode that is not off, warn or require and an unknown key under staleness each fail the gate with an uncovered-cell violation

  # canon: {"schema":1,"at":"2026-12-14T13:39:14Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F3
  @gate.staleness-off.10
  Scenario: canon context prints the staleness mode
