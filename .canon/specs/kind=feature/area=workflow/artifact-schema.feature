Feature: workflow artifact-schema
  # canon: {"schema":1,"at":"2026-12-23T04:45:34Z","actor":{"agent_id":"canon-owner"}}

  # canon: {"schema":1,"at":"2026-12-23T04:45:34Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-artifact-schema.F1
  @workflow.artifact-schema.01
  Scenario: A version that names a schema checks and locks with it
    Given a workflow version whose artifact step and verification name a JSON Schema
    When canon workflows check, lock and show --effective run
    Then check reports no problem, the lock holds a line for the version and for each named schema, and show prints the schema path

  # canon: {"schema":1,"at":"2026-12-23T04:45:35Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F1
  @workflow.artifact-schema.02
  Scenario: A schema edited after the lock is a changed version
    Given a locked version whose schema file then changes by one byte
    When canon workflows check, lock and done, and canon gate check run
    Then each reports WORKFLOW_CHANGED, check and lock as WORKFLOW_LOCK_CONFLICT naming the schema file, and the gate naming it too
    And no record and no new lock line is written

  # canon: {"schema":1,"at":"2026-12-23T04:45:36Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F1
  @workflow.artifact-schema.03
  Scenario: A schema removed after the lock is a changed version
    Given a locked version whose schema file is then removed
    When canon workflows done and canon gate check run
    Then done is refused with WORKFLOW_LOCK_CONFLICT reason WORKFLOW_CHANGED naming the file, and the gate reports WORKFLOW_CHANGED

  # canon: {"schema":1,"at":"2026-12-23T04:45:37Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F1
  @workflow.artifact-schema.04
  Scenario: A wrong schema name or file is a problem at its field and locks nothing
    Given a schema on a kind that is not artifact, an absolute, escaping or missing path, a file that is not a 2020-12 JSON Schema, or one that refers outside itself
    When canon workflows check and canon workflows lock run
    Then both are refused with WORKFLOW_CHECK_FAILED, the problem at that step's evidence schema field
    And lock writes no line for the version

  # canon: {"schema":1,"at":"2026-12-23T04:45:39Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F2
  @workflow.artifact-schema.05
  Scenario: done refuses an artifact that does not match, at its place, and records a matching one
    Given a step whose schema requires rubric.version 1.4.0 or later
    When canon workflows done names a 1.3.0 receipt, with and without --dry-run, and then a 1.4.0 receipt
    Then the 1.3.0 receipt is refused with WORKFLOW_EVIDENCE_INVALID reason WORKFLOW_EVIDENCE_SCHEMA naming /rubric/version, and nothing is recorded
    And the 1.4.0 receipt is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:45:40Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-artifact-schema.F2
  @workflow.artifact-schema.06
  Scenario: A YAML receipt is held to the schema and to requiredKeys
    Given a step with a schema and requiredKeys
    When done names a YAML receipt with an old version, one lacking a required key, and one with both right
    Then the first two are refused with WORKFLOW_EVIDENCE_SCHEMA naming the place or the key, and the third is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:45:41Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F2
  @workflow.artifact-schema.07
  Scenario: verify refuses a mismatching artifact with a pass or a fail
    Given a step recorded done, whose verification names the schema
    When canon workflows verify gives a mismatching artifact with result pass and with result fail
    Then both are refused with WORKFLOW_EVIDENCE_SCHEMA naming /rubric/version and nothing is recorded
    And a matching artifact verifies

  # canon: {"schema":1,"at":"2026-12-23T04:45:41Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F2
  @workflow.artifact-schema.08
  Scenario: An artifact that is neither JSON nor YAML is refused
    Given a step with a schema
    When done names an artifact that does not parse
    Then it is refused with WORKFLOW_EVIDENCE_SCHEMA and nothing is recorded

  # canon: {"schema":1,"at":"2026-12-23T04:45:41Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F3
  @workflow.artifact-schema.09
  Scenario: The gate reports a recorded artifact that does not match
    Given a done record written by hand with the right digest of a mismatching receipt
    When canon gate check runs
    Then it reports malformed-evidence naming /rubric/version, and no stale-evidence

  # canon: {"schema":1,"at":"2026-12-23T04:45:42Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:failure
  @flow:canon-0-62-artifact-schema.F3
  @workflow.artifact-schema.10
  Scenario: A receipt that changed and still matches is stale evidence
    Given a recorded matching receipt on a clean gate
    When the file changes to another matching content
    Then the gate reports stale-evidence and no malformed-evidence

  # canon: {"schema":1,"at":"2026-12-23T04:45:44Z","actor":{"agent_id":"canon-owner"}}
  @subject:workflows
  @case:happy
  @flow:canon-0-62-artifact-schema.F3
  @workflow.artifact-schema.11
  Scenario: A workflow with no schema behaves as before
    Given a locked artifact step that names no schema
    When it is locked, shown, recorded with a plain text file and gated
    Then the lock holds one line for the version, show prints no schema, the record is accepted and the gate is clean
