Feature: workflow branches
  # canon: {"schema":1,"at":"2026-12-22T13:56:30Z","actor":{"agent_id":"GuardsTests"}}

  # canon: {"schema":1,"at":"2026-12-22T13:56:36Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.01
  Scenario: Two required separate branches are refused and nothing is locked
    Given an unlocked workflow whose step splits into two separate branches, each with a step that is not skippable
    When `canon workflows check` runs
    Then it fails with exit 1, naming the splitting step, both branches and their required steps
    And `canon workflows lock` leaves the lock file unchanged

  # canon: {"schema":1,"at":"2026-12-22T14:01:56Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.02
  Scenario: A way back does not excuse a branch that can also end
    Given two required branches, one with a way back to the splitting step and an end of its own, or both with a way back to the same earlier step
    When `canon workflows check` runs
    Then it is refused the same way

  # canon: {"schema":1,"at":"2026-12-22T14:02:04Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.03
  Scenario: A wholly skippable branch passes and locks
    Given a split whose one branch is wholly skippable
    When `canon workflows lock` and `canon workflows check` run
    Then the version locks and nothing is reported
    And the same split with one required step left in that branch is refused

  # canon: {"schema":1,"at":"2026-12-22T14:02:16Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.04
  Scenario: A loop and a repair step that only leads back pass
    Given a split that leads to an earlier step, to a required repair step that only leads back, and to an end
    When `canon workflows lock` runs
    Then the version locks and nothing is reported
    And the repair step given an end of its own is refused as a second branch

  # canon: {"schema":1,"at":"2026-12-22T14:02:24Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.05
  Scenario: Required branches that join later pass
    Given two required branches that join at a later step
    When `canon workflows lock` runs
    Then the version locks and nothing is reported
    And the same branches ending apart are refused

  # canon: {"schema":1,"at":"2026-12-22T14:02:32Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.06
  Scenario: An extending workflow that creates the shape is refused
    Given a locked workflow without the shape
    When a workflow that extends it adds a second required branch, or makes the skippable branch of an inherited split required
    Then `canon workflows check` refuses the extending version and `canon workflows lock` locks nothing

  # canon: {"schema":1,"at":"2026-12-22T14:02:40Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.07
  Scenario: An extending workflow that makes a branch skippable passes
    Given a version locked with two required separate branches
    When a workflow that extends it makes one branch skippable
    Then the extending version locks
    And `canon workflows check` passes and warns about the parent only

  # canon: {"schema":1,"at":"2026-12-22T14:02:48Z","actor":{"agent_id":"GuardsTests"}}
  @subject:workflows
  @case:edge
  @flow:canon-0-61-2-cli-guards.F1
  @workflow.branches.08
  Scenario: A version locked in the shape is warned about and stays in use
    Given a version already locked with two required separate branches
    When `canon workflows check` runs
    Then it exits 0 and warns `WORKFLOW_BRANCHES_REQUIRED` with the same names
    And a step of that version is still recorded done
    And a new version file with a skippable branch locks
