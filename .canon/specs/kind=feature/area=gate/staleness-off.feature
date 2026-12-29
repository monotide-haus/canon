Feature: gate staleness off
  # canon: {"schema":1,"at":"2026-12-14T13:36:52Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}

  # canon: {"schema":1,"at":"2026-12-14T13:36:52Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F1
  @gate.staleness-off.01
  Scenario: Under mode off a stale-by-commits cell is not reported and the gate passes with no git on the PATH
    Given a repository whose green evidence is two commits behind HEAD with max_commits_behind 1 and a surface that a later commit changed, and evidence-stale at off
    When canon gate check runs with no git on the PATH
    Then no stale-evidence violation is reported and the gate exits 0

  # canon: {"schema":1,"at":"2026-12-14T13:37:09Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.02
  Scenario: The same repository with mode absent reports stale-evidence
    Given the repository of the off scenario with evidence-stale at error or absent
    When canon gate check runs
    Then it reports a stale-evidence violation for the cell and exits 1

  # canon: {"schema":1,"at":"2026-12-14T13:37:26Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.03
  Scenario: Under mode off a bound file whose bytes are gone still reports stale-evidence
    Given evidence-stale at off and evidence that binds a file whose bytes are gone from the artifact store
    When canon gate check runs
    Then it reports stale-evidence for the cell and exits 1

  # canon: {"schema":1,"at":"2026-12-14T13:37:44Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F1
  @gate.staleness-off.04
  Scenario: Under mode off status in a depth-1 clone prints no STALENESS_UNRESOLVABLE
    Given a depth-1 clone of a repository with green evidence and evidence-stale at off
    When canon status runs
    Then no STALENESS_UNRESOLVABLE warning is printed

  # canon: {"schema":1,"at":"2026-12-14T13:38:01Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F1
  @gate.staleness-off.05
  Scenario: Under mode off an approval made before a commit that changed its paths does not count
    Given risk_tiers declared, two signed approvals of src/auth, a later commit that changed src/auth, and evidence-stale at off
    When canon gate check runs
    Then the gate exits 1 with an uncovered-cell violation from the risk tier and no stale-evidence violation

  # canon: {"schema":1,"at":"2026-12-14T13:38:18Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F2
  @gate.staleness-off.06
  Scenario: Under mode warn the same approval still fails the gate through the risk check
    Given the repository of the off risk scenario with evidence-stale at warn
    When canon gate check runs
    Then the gate exits 1 with the same uncovered-cell violation from the risk tier

  # canon: {"schema":1,"at":"2026-12-14T13:38:36Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F2
  @gate.staleness-off.07
  Scenario: Under mode warn the gate exits 0 and one stale_evidence advisory holds the cell
    Given the repository of the first off scenario with evidence-stale at warn
    When canon gate check runs
    Then the gate exits 0 and advisories holds one stale_evidence item for the cell

  # canon: {"schema":1,"at":"2026-12-14T13:38:54Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F2
  @gate.staleness-off.08
  Scenario: Under mode warn a missing bound file still fails the gate
    Given evidence-stale at warn and evidence that binds a file whose bytes are gone
    When canon gate check runs
    Then it still reports stale-evidence and exits 1

  # canon: {"schema":1,"at":"2026-12-14T13:39:04Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:failure
  @flow:canon-staleness-off.F3
  @gate.staleness-off.09
  Scenario: A level that is none of the five and an unknown option of evidence-stale each fail the gate with an uncovered-cell violation
    Given evidence-stale at sometimes, and separately evidence-stale at off with the option enabled
    When canon gate check runs
    Then each fails with an uncovered-cell violation naming the allowed values or keys

  # canon: {"schema":1,"at":"2026-12-14T13:39:14Z","actor":{"agent_id":"impl-staleness","role":"implementer"}}
  @subject:release-staleness-off
  @lane:behavior
  @case:happy
  @flow:canon-staleness-off.F3
  @gate.staleness-off.10
  Scenario: canon context prints the level of evidence-stale
    Given evidence-stale at warn in policy.yaml
    When canon context runs
    Then the evidence-stale line and the JSON policy.lint.rules say warn
