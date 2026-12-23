Feature: workflow unjudged
  # canon: {"schema":1,"at":"2026-12-23T04:45:16Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:45:16Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-6-small-fixes.F7
  @workflow.unjudged.01
  Scenario: The workflow guide names the changes the gate judges
    Given a built canon
    When canon skills get canon-workflows runs
    Then the guide names the change given with --change, the governing changes of shipped subjects and those in the --diff range

  # canon: {"schema":1,"at":"2026-12-23T04:45:17Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:happy
  @flow:canon-0-61-6-small-fixes.F7
  @workflow.unjudged.02
  Scenario: A plain gate check names the open change it did not judge
    Given an open change with a step waiting for verification
    When canon gate check runs without --change, as text and with --json
    Then one advisory line names the change as not judged
    And the gate exits 0 with no violation

  # canon: {"schema":1,"at":"2026-12-23T04:45:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:gate-trust-spine
  @case:failure
  @flow:canon-0-61-6-small-fixes.F7
  @workflow.unjudged.03
  Scenario: No unjudged line with --change or once every step is settled
    Given an open change with a step waiting for verification
    When canon gate check --change runs for it, and later a plain gate check once every step is settled
    Then neither prints the unjudged advisory, and the --change run exits 1
