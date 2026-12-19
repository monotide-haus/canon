Feature: workflow artifact
  # canon: {"schema":1,"at":"2026-12-19T07:16:38Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-19T07:16:38Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-59-workflow-gates.F3
  @workflow.artifact.01
  Scenario: Artifact workflow evidence hashes existing JSON or YAML files and verifies requiredKeys on done and verify
    Given a step

  # canon: {"schema":1,"at":"2026-12-19T07:17:44Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-59-workflow-gates.F3
  @workflow.artifact.02
  Scenario: Missing, escaping, malformed, or tampered artifact evidence is refused at write and gate time
    Given a step
