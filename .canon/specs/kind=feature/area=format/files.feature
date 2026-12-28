Feature: The schemas of the files canon users write
  # canon: {"schema":1,"at":"2026-12-16T09:15:11Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}

  # canon: {"schema":1,"at":"2026-12-16T09:15:11Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F1
  @format.files.01
  Scenario: cargo xtask write writes the eight file schemas with their ids, and a hand-edited one is drift
    Given the format types in crates/canon-model/src/files
    When cargo xtask write regenerates crates/canon-model/schemas
    Then brief, canon-yaml, policy-yaml, policy-approval, approval-relay, allowed-signers, workflow and scale schemas are written, each JSON Schema 2020-12 with its permanent $id
    And a committed file schema edited by hand, or an extra schema file, is reported by the drift check that cargo xtask check-generated and the canon-model test run

  # canon: {"schema":1,"at":"2026-12-16T09:15:30Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F1
  @format.files.02
  Scenario: The policy schema's keys are the gate's known keys and the brief schema carries the template's sections
    Given the generated policy-yaml and brief schemas
    When their keys are compared with the gate's KNOWN_TOP_LEVEL_KEYS and the brief section tables
    Then the policy schema's top-level properties equal KNOWN_TOP_LEVEL_KEYS and the policy schema is closed
    And x-canon-sections lists the feature, chore and optional headings the brief template writes, in order

  # canon: {"schema":1,"at":"2026-12-16T09:15:49Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F1
  @format.files.03
  Scenario: A canon.yaml with all fifteen sections validates and every section reader reads it
    Given one canon.yaml carrying all fifteen sections with valid values
    When it is validated against canon-yaml.schema.json and read by each section's reader
    Then it has no violation and every reader reads it without error
    And a key a reader reads but the schema lacks would fail the validation

  # canon: {"schema":1,"at":"2026-12-16T09:16:06Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F2
  @format.files.04
  Scenario: A broken approval-relay.json refuses briefs approve with APPROVAL_RELAY_CORRUPT and is left as it was
    Given an approved change whose approval-relay.json holds a valid entry
    When its reference is read, and then the file is replaced by text that is not JSON, a short digest, an empty ref, an extra key or a directory
    Then the valid reference shows in canon status
    And each broken file refuses canon briefs approve with exit 2 and APPROVAL_RELAY_CORRUPT, and the file and brief.md stay byte for byte as they were

  # canon: {"schema":1,"at":"2026-12-16T09:16:25Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F2
  @format.files.05
  Scenario: With a broken approval-relay.json status warns APPROVAL_RELAY_UNREADABLE and approve without a ref refuses
    Given an approved change whose approval-relay.json breaks its schema
    When canon status runs and canon briefs approve runs without --relay-ref
    Then status answers, warns APPROVAL_RELAY_UNREADABLE naming the file and shows no reference
    And briefs approve is refused with APPROVAL_RELAY_CORRUPT and the file stays as it was

  # canon: {"schema":1,"at":"2026-12-16T09:16:43Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F3
  @format.files.06
  Scenario: A policy.approval.json that breaks its schema reads as unreadable, never as changed
    Given a policy and a policy.approval.json of its digest
    When the approval's digest has the wrong shape or approved_at is not RFC 3339
    Then the valid approval reads as approved
    And each broken one reads as unreadable with the POLICY_APPROVAL_UNREADABLE advisory, never as changed

  # canon: {"schema":1,"at":"2026-12-16T09:17:02Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F4
  @format.files.07
  Scenario: A canon.yaml value the schema does not allow is refused at entry naming its location
    Given the canon.yaml canon init writes and this repository's canon.yaml
    When a command runs on them, and then on a canon.yaml with write promote sometimes
    Then both pass the schema
    And the command is refused with exit 2, CONFIG_INVALID reason CANON_YAML, and a message naming /write/promote

  # canon: {"schema":1,"at":"2026-12-16T09:17:21Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F4
  @format.files.08
  Scenario: Unknown canon.yaml keys and bad values are refused with the reason of their section, and init-check fails its schema section
    Given a canon.yaml with the unknown top-level key langauge, a storage mode of cloud, or an unknown key inside learn
    When canon status runs on each
    Then langauge is refused with CONFIG_INVALID reason CANON_YAML and the message lists the known keys
    And the storage value is refused with reason STORAGE and the learn key with reason CANON_YAML
    And canon init-check on the langauge file fails its schema section with exit 1

  # canon: {"schema":1,"at":"2026-12-16T09:17:44Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F4
  @format.files.09
  Scenario: A removed placement key keeps its STORAGE refusal and canon migrate still runs on it
    Given a 0.16 repository whose canon.yaml holds tiers and routing
    When canon status runs, then canon migrate previews and commits
    Then status is refused with CONFIG_INVALID reason STORAGE and the hint to run canon migrate
    And migrate runs on that file, after which status runs

  # canon: {"schema":1,"at":"2026-12-16T09:18:05Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F5
  @format.files.10
  Scenario: policy approve accepts the starter policies and refuses one that breaks its schema with POLICY_INVALID
    Given each starter policy canon init writes, this repository's policy, and a policy whose staleness max_commits_behind is a word
    When canon policy approve runs on each
    Then the starter policies and this repository's are approved
    And the broken one is refused with POLICY_INVALID and policy.approval.json is not written

  # canon: {"schema":1,"at":"2026-12-16T09:18:24Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F5
  @format.files.11
  Scenario: briefs approve refuses an unapproved policy that breaks its schema and does not check an approved one
    Given a change with a clean brief and a policy whose staleness value breaks policy-yaml.schema.json
    When canon briefs approve runs by a human and relayed with a ref, and again once those policy bytes are approved
    Then both first approvals are refused with POLICY_INVALID and brief.md, policy.approval.json and approval-relay.json stay as they were
    And with the policy bytes approved already the policy is not checked and the brief is approved

  # canon: {"schema":1,"at":"2026-12-16T09:18:44Z","actor":{"agent_id":"canon-implementer-237","role":"implementer","session_id":"01a27de3-8ba7-7057-a994-efb512b4fe3d"}}
  @subject:format-corpus
  @case:failure
  @flow:canon-0-57-artifact-schemas.F6
  @format.files.12
  Scenario: briefs check judges the frontmatter by the definitions the brief schema is generated from
    Given a change whose brief frontmatter has an unknown key, an unknown touches value, or a waiver without a reason
    When canon briefs check runs on each
    Then the unknown key reports brief.frontmatter-invalid naming every key the brief schema declares
    And the unknown touches value reports brief.frontmatter-invalid and the waiver reports brief.waiver-invalid
