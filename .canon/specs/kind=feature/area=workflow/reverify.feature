Feature: workflow reverify
  # canon: {"schema":1,"at":"2026-12-22T06:15:30Z","actor":{"agent_id":"canon-impl-328"}}

  # canon: {"schema":1,"at":"2026-12-22T06:15:30Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.01
  Scenario: A default-mode step verified again after its artifact changed leaves no stale-evidence on the earlier pass
    Given a step that records an artifact on each verification, verifier roles role-a and role-b, and default mode; role-a verified it with a pass on receipt D1
    When the receipt changes to D2 and role-a verifies the step again with a pass on D2
    Then canon gate check reports neither stale-evidence nor malformed-evidence for the step, because the first pass is superseded

  # canon: {"schema":1,"at":"2026-12-22T06:16:16Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.02
  Scenario: An artifact that changes after the counted pass is stale-evidence on that pass only
    Given the step and passes of scenario 01
    When the receipt changes to D3 without a new verify
    Then canon gate check reports stale-evidence on the second verify event and not on the first

  # canon: {"schema":1,"at":"2026-12-22T06:17:00Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.03
  Scenario: An artifact that loses a required key after the counted pass is malformed-evidence on that pass only
    Given the step and passes of scenario 01
    When the receipt loses the key the step requires
    Then canon gate check reports malformed-evidence on the second verify event and not on the first

  # canon: {"schema":1,"at":"2026-12-22T06:17:31Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.04
  Scenario: Under the default mode a later pass of another role supersedes the earlier role's pass
    Given the default-mode step, role-a passed on receipt D1 and the receipt then changed to D2
    When role-b passes from another session on D2
    Then canon gate check reports nothing for role-a's event and nothing for role-b's, and reports stale-evidence on role-b's event only once the receipt changes again

  # canon: {"schema":1,"at":"2026-12-22T06:18:03Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.05
  Scenario: Under verify.mode all a role verifying again replaces its own earlier pass and no other
    Given the step with verify.mode all, role-a passed on artifact a1 and role-b on artifact b1 from their own sessions, then a1 changed
    When role-a passes again on a1 from a third session
    Then canon gate check reports nothing for either of role-a's events or for role-b's event

  # canon: {"schema":1,"at":"2026-12-22T06:18:37Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.06
  Scenario: Under verify.mode all another role's pass is still re-checked and is stale-evidence when its artifact changes
    Given the ledger of scenario 05
    When b1 changes
    Then canon gate check reports stale-evidence on role-b's event only, because the latest pass of each role still counts

  # canon: {"schema":1,"at":"2026-12-22T06:19:12Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.07
  Scenario: Under the default mode the latest pass counts whatever workflow role each pass carries, an absent role included
    Given a default-mode step whose ledger holds a pass with workflow role x on receipt D1, the receipt changed to D2, then a later pass with no workflow role on D2
    When canon gate check runs, and again after the receipt changes to D3
    Then the first run reports no stale-evidence, the second reports it on the pass with no role only, because under the default mode the latest pass counts whatever its role

  # canon: {"schema":1,"at":"2026-12-22T06:19:55Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.08
  Scenario: A superseded pass recorded by the session that marked the step done is still a WORKFLOW_SELF_VERIFY
    Given a step marked done in session S, a passing verify recorded in session S by a hand-built event the write path refuses, and a later verify from another session
    When canon gate check runs
    Then it reports WORKFLOW_SELF_VERIFY on the hand-built event although the later pass supersedes it, and nothing on the later pass

  # canon: {"schema":1,"at":"2026-12-22T06:20:29Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.09
  Scenario: canon gate check --diff with --change gives the same answers as the plain gate check
    Given the ledgers of scenarios 01 and 02 committed, with a base commit before the step
    When canon gate check --diff <base>..HEAD --change <change> runs, before and after the receipt changes
    Then it reports the same violations as canon gate check --change <change> in both cases

  # canon: {"schema":1,"at":"2026-12-22T06:21:02Z","actor":{"agent_id":"canon-impl-328"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-61-1-reverify-supersedes.F1
  @workflow.reverify.10
  Scenario: A failing verify or a new done clears the counted passes as before
    Given a step with a pass on receipt D1 that went stale after the receipt changed
    When a failing verify is recorded, then the step is done again, passes on D2, the receipt changes to D3 and the step is done once more
    Then the first pass is not reported after the failing verify, the second pass is stale-evidence while it counts, and it is not reported after the new done
