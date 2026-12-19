Feature: workflow verify-all
  # canon: {"schema":1,"at":"2026-12-19T07:14:58Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:14:58Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F2
  @workflow.verify-all.01
  Scenario: Multi-verifier mode all settles only after every role passes from distinct sessions and reopens on fail
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:15:47Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F2
  @workflow.verify-all.02
  Scenario: Cross-role session reuse or missing session under verify.mode all is refused at write and gate time
    Given a step
