Feature: workflow required
  # canon: {"schema":1,"at":"2026-12-16T18:49:29Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}

  # canon: {"schema":1,"at":"2026-12-16T18:49:29Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F6
  @workflow.required.01
  Scenario: With workflows.required true, every untagged evidence, review or finding write is refused with WORKFLOW_REQUIRED and nothing is written
    Given canon.yaml with workflows.required true
    When evidence add, evidence add-all, findings create, findings close, reviews brief, reviews scenario, reviews change and briefs check of an unapproved brief run without workflow and step
    Then each is refused with WORKFLOW_REQUIRED, exit 2, and nothing is written
    And the same evidence with a tag is written

  # canon: {"schema":1,"at":"2026-12-16T18:49:51Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-58-workflow-step.F6
  @workflow.required.02
  Scenario: Without workflows.required, an untagged record is written as in 0.57
    Given canon.yaml without workflows.required
    When evidence add runs without workflow and step
    Then the record is written without workflow and step keys, as in 0.57

  # canon: {"schema":1,"at":"2026-12-16T18:50:14Z","actor":{"agent_id":"canon-implementer-wf","session_id":"wf058-impl"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-58-workflow-step.F6
  @workflow.required.03
  Scenario: An unknown key in the canon.yaml workflows section is CONFIG_INVALID
    Given a canon.yaml workflows section with a key it does not have
    When canon status or canon workflows check runs
    Then it is refused with CONFIG_INVALID
