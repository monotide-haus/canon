Feature: workflow extends-cover
  # canon: {"schema":1,"at":"2026-12-20T18:37:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}

  # canon: {"schema":1,"at":"2026-12-20T18:37:04Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-extends-covers-always.F1
  @workflow.extends-cover.01
  Scenario: Inherited steps settled under a child cover the parent, at any depth and through a trigger-forced level
    Given a scale level with always base@1.0.0 and a child@1.0.0 that extends base@1.0.0 and inherits its six steps, a grandchild of the child, and a level that forces base through a trigger
    When a change settles the six steps only under the child, or only under the grandchild, including a skip of a skippable step and a step whose verification roles pass on the child's track
    Then canon gate check reports nothing for base@1.0.0 and the ship guard passes, in each case

  # canon: {"schema":1,"at":"2026-12-20T18:40:35Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-extends-covers-always.F1
  @workflow.extends-cover.02
  Scenario: Coverage stops at reopened, non-skippable, hand-off, unresolved, other-version, unselected and intermediately overridden steps
    Given base@1.0.0 and child@1.0.0 as in scenario 01, a base step receiving a hand-off from a third workflow, a mid workflow overriding verify with a leaf extending it, a child extending base@1.1.0, a child whose middle level does not resolve, and a labels selector that leaves a step unselected in the child
    When the child settles all six steps and then redoes step 2, a failing verify is recorded under base after base's own done, a non-skippable step is left unselected in the child, and each other child settles the steps
    Then base steps 3 to 6 are reported incomplete with the suffix naming child@1.0.0, the failed step stays reopened for base, and the hand-off step, the unselected step, mid's overridden verify, and every step under the other-version and unresolved children stay uncovered

  # canon: {"schema":1,"at":"2026-12-20T18:41:48Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-extends-covers-always.F2
  @workflow.extends-cover.03
  Scenario: Overridden and removed parent steps are recorded under the parent after covered predecessors
    Given a child@1.0.0 that overrides verify and removes the skippable notes of base@1.0.0, with the other base steps settled under the child
    When canon workflows done records verify under base and base records notes as skipped
    Then the verify write is accepted although its predecessors were settled only under the child, and canon gate check is clean

  # canon: {"schema":1,"at":"2026-12-20T18:42:39Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-extends-covers-always.F2
  @workflow.extends-cover.04
  Scenario: Overridden and removed parent steps without parent records stay incomplete, and verify stays per track
    Given the same child with no base records for verify and notes, and only the child's done of plan
    When canon gate check runs and canon workflows verify is recorded for plan under base
    Then the gate reports exactly verify and notes of base as incomplete with no record-it-under suffix, and the verify write is refused because base's own track has no done of plan

  # canon: {"schema":1,"at":"2026-12-20T18:43:52Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-extends-covers-always.F3
  @workflow.extends-cover.05
  Scenario: Status shows coveredBy and via for covered parent steps
    Given base steps covered by child@1.0.0, a second change covered only by a grandchild, and one base step settled by a base record
    When canon workflows status runs with --json and as text
    Then each covered step carries coveredBy child@1.0.0 or grandchild@1.0.0 with the covering track's status, event and verifiedBy, the base-settled step has no coveredBy, and the text lines end with via child@1.0.0

  # canon: {"schema":1,"at":"2026-12-20T18:45:16Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-extends-covers-always.F3
  @workflow.extends-cover.06
  Scenario: A step awaiting verification on the child keeps its parent status and no coveredBy
    Given a base step whose only record is a child done awaiting verification
    When canon workflows status runs with --json
    Then the base step has no coveredBy and keeps its own base status
