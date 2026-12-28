Feature: finding settle
  # canon: {"schema":1,"at":"2026-12-23T04:45:59Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:45:59Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-62-dangling-findings.F1
  @finding.settle.01
  Scenario: A preview lists the findings whose change or review is gone
    Given one finding on a lost change, one on a lost review and one with nothing lost
    When canon findings settle previews, whole and narrowed by --missing-change or --missing-review
    Then it lists the two with their severity, disposition and missing source, narrowed to the one named
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T04:46:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F1
  @finding.settle.02
  Scenario: A present, unreferenced or unreadable source settles nothing
    Given a named change that exists, a name no finding refers to, or an unreadable review record
    When canon findings settle runs
    Then they are refused with FINDING_CONFLICT reason SOURCE_PRESENT, FINDING_NOT_FOUND and FINDING_CONFLICT reason SOURCES_UNREADABLE
    And nothing is written

  # canon: {"schema":1,"at":"2026-12-23T04:46:00Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-62-dangling-findings.F2
  @finding.settle.03
  Scenario: A commit settles the references and leaves the findings as recorded
    Given a previewed list of two findings with lost sources
    When it is committed with a reason and an approver
    Then one settlement per finding is recorded with the reason, approver, missing reference and time, and every finding record is unchanged
    And canon status counts two fewer dangling references and two settled
    And a repeated preview reports them already settled and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:46:01Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F2
  @finding.settle.04
  Scenario: A refused settlement writes nothing
    Given a previewed list
    When an implementer commits without a relayed answer, the reason is missing or blank, or the digest is of another list
    Then they are refused with ACTOR_DENIED, FINDING_REASON_REQUIRED and FINDING_CONFLICT reason PLAN_STALE and write nothing
    And the implementer's relayed answer records the approver, relay and actor

  # canon: {"schema":1,"at":"2026-12-23T04:46:01Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-62-dangling-findings.F3
  @finding.settle.05
  Scenario: Readers show settled references apart from dangling ones
    Given settled findings
    When canon status, canon findings list and canon query --kind finding run, and one finding is then closed
    Then status and query count the settled references apart from dangling ones, and findings list shows the missing id, reason and approver on a settled finding
    And closing the finding keeps it settled

  # canon: {"schema":1,"at":"2026-12-23T04:46:02Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-62-dangling-findings.F3
  @finding.settle.06
  Scenario: A policy that forbids dangling references no longer counts settled ones
    Given a policy that disallows dangling references and two findings with lost sources
    When canon gate check runs before and after they are settled
    Then it reports both before and neither after

  # canon: {"schema":1,"at":"2026-12-23T04:46:03Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F3
  @finding.settle.07
  Scenario: An open blocker still blocks after it is settled
    Given an open blocker of a subject's change whose review is lost
    When it is settled and canon gate check runs
    Then its reference is no longer dangling and the blocker is still reported

  # canon: {"schema":1,"at":"2026-12-23T04:46:03Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F4
  @finding.settle.08
  Scenario: A settlement has no effect once the source returns and covers only what it names
    Given a settled finding on a lost change
    When the change is restored, and findings are then left on newly lost sources
    Then the restored reference is neither settled nor dangling and the settlement stays on record
    And the new losses count as dangling

  # canon: {"schema":1,"at":"2026-12-23T04:46:03Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:happy
  @flow:canon-0-62-dangling-findings.F5
  @finding.settle.09
  Scenario: A delegated role settles and each settlement names the delegation
    Given an approved policy with a finding-settle entry beside a brief-approve entry of the same role
    When the orchestrator commits with --delegated
    Then each settlement names the owner, role, actor and policy digest

  # canon: {"schema":1,"at":"2026-12-23T04:46:04Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F5
  @finding.settle.10
  Scenario: An unmet delegation records no settlement
    Given no entry for the act, another role, an actor or session that wrote a listed finding, or an unapproved policy
    When a delegated settlement is committed
    Then each is refused with DELEGATION_REQUIRED, reason NO_GRANT, SELF_APPROVAL or POLICY_UNAPPROVED by its cause, and writes nothing

  # canon: {"schema":1,"at":"2026-12-23T04:46:04Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-62-dangling-findings.F5
  @finding.settle.11
  Scenario: A scoped or plan-review entry gives settling no authority
    Given a finding-settle entry with kinds, untouched, when or clean-plan-review
    When canon status, canon policy approve and a delegated settlement run
    Then status warns DELEGATION_INVALID, approve is refused with CONFIG_INVALID reason POLICY, and the settlement with NO_GRANT

  # canon: {"schema":1,"at":"2026-12-28T06:42:50Z","actor":{"agent_id":"canon-owner"}}
  @subject:finding-lifecycle
  @case:failure
  @flow:canon-0-71-missing-source-options.F1
  @finding.settle.12
  Scenario: The old option names are refused with the new ones
    Given one finding on a lost change and one on a lost review
    When canon findings settle is called with --change or --review, on the command line or in --input
    Then it is refused with INPUT_INVALID reason UNKNOWN_ARGUMENT, naming --missing-change or --missing-review
    And nothing is written
