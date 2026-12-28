Feature: workflow trigger
  # canon: {"schema":1,"at":"2026-12-19T07:13:18Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:13:18Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F1
  @workflow.trigger.01
  Scenario: Path-triggered workflows require full completion or authorized waive
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:14:08Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F1
  @workflow.trigger.02
  Scenario: Invalid trigger configs and unauthorized waivers are refused fail-closed
    Given a step

  # canon: {"schema":1,"at":"2026-12-28T02:15:26Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-70-waiver-reason.F1
  @workflow.trigger.03
  Scenario: A trigger that declares waive_reasons passes the workflow check
    Given a canon.yaml trigger that declares waive_reasons "copy-only" and "revert"
    When canon workflows check runs
    Then it exits 0

  # canon: {"schema":1,"at":"2026-12-28T02:15:27Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-70-waiver-reason.F1
  @workflow.trigger.04
  Scenario: A repeated or misshapen reason name is a configuration error
    Given a canon.yaml trigger whose waive_reasons repeats a name, and one whose name is not shaped like a trigger id
    When canon workflows check runs with each
    Then each exits 2 with CONFIG_INVALID naming the entry
    And an empty waive_reasons list asks a waiver for no reason

  # canon: {"schema":1,"at":"2026-12-28T02:15:27Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-70-waiver-reason.F2
  @workflow.trigger.05
  Scenario: A waiver names a reason of its trigger, and status and a --diff check show it
    Given a trigger that declares waive_reasons and a pull request that touches its files
    When a permitted role waives it with --waive-reason "copy-only", once also with --dry-run and once as a batch input with waiveReason
    Then the dry run writes nothing and the event carries waive_reason "copy-only"
    And canon workflows status shows the reason
    And canon gate check --diff passes and names the reason among the requirements met by a waiver, in text and in data.waivedRequirements[].reason

  # canon: {"schema":1,"at":"2026-12-28T02:15:28Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-70-waiver-reason.F2
  @workflow.trigger.06
  Scenario: A missing, unlisted or unasked reason is refused and nothing is written
    Given a trigger that declares waive_reasons and one that declares none
    When the first is waived without --waive-reason or with a name outside its list, and the second with one, each with and without --dry-run
    Then each exits 2 with INPUT_INVALID, MISSING_ARGUMENT for the absent reason and INVALID_VALUE for the others
    And the message names the reasons that may be picked, or says the trigger declares no waive_reasons
    And no workflow_event is written
    And the second trigger is waived without the option as before

  # canon: {"schema":1,"at":"2026-12-28T02:15:29Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-70-waiver-reason.F2
  @workflow.trigger.07
  Scenario: A waiver written before the reasons were declared still answers, as reason not named
    Given a waiver recorded while its trigger declared no waive_reasons
    When the trigger then declares them and canon gate check --diff runs on the pull request
    Then the gate passes, the waiver still answers the trigger and its line says "reason not named"
    And canon workflows status says "reason not named" for it

  # canon: {"schema":1,"at":"2026-12-28T02:15:29Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-70-waiver-reason.F3
  @workflow.trigger.08
  Scenario: A withdrawn waiver is counted by no check, its record is kept, and a new waiver answers
    Given a change of a shipped subject waived for good and for one pull request
    When canon workflows unwaive runs with --dry-run and then for real
    Then the dry run writes nothing, and the real run adds one event whose data.withdrawn lists both waivers
    And the waiver record files hold the same bytes
    And canon gate check, canon gate check --diff and canon status ask for the workflow again, a second change that leaned on the waiver included
    And a waiver recorded afterwards makes the check pass again
    And where a scale judgement is required, past changes whose only waiver was recorded by mistake and withdrawn leave the verdict and the advisory of unjudged changes as they were before the waiver

  # canon: {"schema":1,"at":"2026-12-28T02:15:30Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-70-waiver-reason.F3
  @workflow.trigger.09
  Scenario: Withdrawing a waiver of a renamed trigger or a role no longer permitted clears the gate
    Given a gate check that fails on a waiver of a trigger that was renamed, and on one by a role the trigger no longer permits
    When each is withdrawn with canon workflows unwaive, naming the trigger the record names
    Then canon gate check passes and the records are still there

  # canon: {"schema":1,"at":"2026-12-28T02:15:30Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-70-waiver-reason.F3
  @workflow.trigger.10
  Scenario: Withdrawing where no waiver stands writes nothing, and an unknown trigger or change is refused
    Given a declared trigger with no waiver on a change
    When canon workflows unwaive runs on it
    Then it exits 0, writes nothing and data.withdrawn is empty, also a second time after a withdrawal
    And a trigger that is neither declared nor named by a waiver of the change exits 2 with WORKFLOW_TRIGGER_UNKNOWN
    And an unknown change exits 2 with CHANGE_NOT_FOUND, and a blank --rationale is refused, with nothing written

  # canon: {"schema":1,"at":"2026-12-28T02:15:31Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-70-waiver-reason.F4
  @workflow.trigger.11
  Scenario: workflows status says which waiver stands on which reason and what was withdrawn
    Given a change with a waiver that names a reason, one for one pull request, and a withdrawn one
    When canon workflows status runs, as text and with --json
    Then the waivers lines name trigger, role, reason, rationale and whether it is for one pull request
    And the withdrawn one says who withdrew it, when and why, and data.waivers[] holds the same
    And a change with no waiver gets no waivers line

  # canon: {"schema":1,"at":"2026-12-28T02:15:32Z","actor":{"agent_id":"canon-scaffold"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-70-waiver-reason.F4
  @workflow.trigger.12
  Scenario: A waiver without a listed reason is counted and the gate's verdict does not read the reason
    Given a waiver that names a reason its trigger no longer lists
    When canon gate check --diff runs
    Then the verdict and exit status are those of any permitted waiver and the line shows the recorded reason
    And a withdrawn waiver is not named among the requirements met by a waiver
