Feature: atip release050
  # canon: {"schema":1,"at":"2026-12-05T06:16:48Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}

  # canon: {"schema":1,"at":"2026-12-05T06:16:48Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F1
  @atip.release050.01
  Scenario: A non-object element of a batch is INPUT_INVALID with reason NOT_OBJECT at its own index
    Given a canon binary and no repository
    When `canon status --json --input '[{}, 1]'` runs, and the same two elements as a newline-delimited file
    Then each is exit 2 INPUT_INVALID with reason NOT_OBJECT and field /1

  # canon: {"schema":1,"at":"2026-12-05T06:17:26Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F1
  @atip.release050.02
  Scenario: A document that is no object keeps the root pointer, an array of non-objects names each index and an empty batch is EMPTY
    Given a canon binary
    When `--input 1`, `--input '[1, 2]'` and `--input '[]'` run
    Then the first is NOT_OBJECT at "", the second NOT_OBJECT at /0 and the third INPUT_INVALID with reason EMPTY; a refused batch ran nothing

  # canon: {"schema":1,"at":"2026-12-05T06:17:51Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F2
  @atip.release050.03
  Scenario: The atip checker 0.7.0 at level L2 with --deep passes against the 0.50.0 binary and its fixture
    Given the binary built from the tree and tests/atip/canon.fixture.json
    When `atip check --level L2 --deep` of checker 0.7.0 runs with DuckDB on the path
    Then it exits 0, so L0.error-field and L2.batch pass, as every other rule that passed on 0.49.0

  # canon: {"schema":1,"at":"2026-12-05T06:18:17Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F2
  @atip.release050.04
  Scenario: A place that names the atip crate or the checker with another version than the lock fails the tests
    Given Cargo.toml, Cargo.lock, tools/atip-check/package.json, bun.lock and test.yml
    When one of them names another version of the atip crate or the checker
    Then the test over the pins fails and names the file

  # canon: {"schema":1,"at":"2026-12-05T06:18:43Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F3
  @atip.release050.05
  Scenario: A removed command is refused with a hint.operation that is one of error.expected
    Given a removed command of the 0.49.0 table
    When it runs with --json
    Then it exits 2 OPERATION_NOT_FOUND and error.hint.operation is the row's operation and an element of error.expected

  # canon: {"schema":1,"at":"2026-12-05T06:19:15Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F3
  @atip.release050.06
  Scenario: A removed command whose replacement is no operation carries no hint.operation and adds nothing to expected
    Given a removed spelling whose row has no successor, or the unknown command `nosuch-command`
    When it runs with --json
    Then error.hint carries text and no operation, and expected adds no operation

  # canon: {"schema":1,"at":"2026-12-05T06:19:53Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F4
  @atip.release050.07
  Scenario: The removed-spelling tables of the CHANGELOG and the docs are the generated ones, byte for byte, with their release columns
    Given the table in removed_028.rs and the CHANGELOG and docs pages that carry the removed-049 block
    When docs_generated renders the table
    Then each block equals the generated text byte for byte, its columns headed 0.48.1 and 0.49.0

  # canon: {"schema":1,"at":"2026-12-05T06:20:32Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F4
  @atip.release050.08
  Scenario: A row with no successor prints none and its reason and a table that differs from its file fails the check
    Given a table row whose new spelling is none, and a block edited by hand
    When the table is rendered and compared
    Then the row prints none and its reason, and the edited block fails the comparison

  # canon: {"schema":1,"at":"2026-12-05T06:21:22Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F5
  @atip.release050.09
  Scenario: A subject reports the tests and failures of the JUnit report its evidence binds and who approved its brief
    Given a subject whose scenario's evidence binds a JUnit report of 12 tests with 2 failed, and an approved brief
    When `canon status --json` runs
    Then subjects[].evidence is {tests: 12, failures: 2, runAt} and subjects[].approval has approvedBy and at

  # canon: {"schema":1,"at":"2026-12-05T06:21:49Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F5
  @atip.release050.10
  Scenario: A subject with no JUnit evidence has no evidence member and an unreadable report warns EVIDENCE_ARTIFACT_UNREADABLE once
    Given a subject with no JUnit evidence, and one whose report file is gone
    When `canon status --json` runs
    Then the first has no evidence member and the second none and one EVIDENCE_ARTIFACT_UNREADABLE in meta.warnings; status does not fail

  # canon: {"schema":1,"at":"2026-12-05T06:22:12Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F6
  @atip.release050.11
  Scenario: briefs approve --relay-ref records the ref beside the digest, not on the line, and status and the answer show it
    Given a change with a clean brief
    When it is approved with --relayed-via ask --relay-ref guillotine#169
    Then the answer's relay.ref and status's approval.relay.ref are guillotine#169, the Approved: line has no ref, approval-relay.json holds {digest, ref}, the same call again writes nothing and another ref replaces the entry

  # canon: {"schema":1,"at":"2026-12-05T06:22:31Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F6
  @atip.release050.12
  Scenario: A ref without --relayed-via, a ref with a space, a relayed approval with no ref and an approval record that cannot be written are refused and leave the brief as it was
    Given a change with a clean brief
    When --relay-ref is given without --relayed-via or with a space in it, a relayed approval of an approved brief names no ref, or the folder of the change_state records is read-only
    Then the refusals are INPUT_INVALID (CONSTRAINT, INVALID_VALUE, QUOTE_REQUIRED) and WRITE_DENIED exit 2, brief.md is as it was and the earlier ref stays; a direct approval with no ref creates no approval-relay.json and shows no relay

  # canon: {"schema":1,"at":"2026-12-05T06:22:50Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F7
  @atip.release050.13
  Scenario: The status members this release adds cost no more than 10 percent of the time status took without them, and the profile is on record
    Given this repository's .canon and the release binary before and after the new status members
    When `canon status --json` runs three times each way
    Then the median after is at most 110 percent of the median before, and the profile (files read, bytes hashed, time per stage) is on record

  # canon: {"schema":1,"at":"2026-12-05T06:23:11Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F7
  @atip.release050.14
  Scenario: A status that is slower than the limit fails the measurement and the cause is on record
    Given the same measurement
    When the median after exceeds 110 percent
    Then the measurement fails; a profile shows which stage grew

  # canon: {"schema":1,"at":"2026-12-05T06:23:34Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F8
  @atip.release050.15
  Scenario: A stable release moves a next dist-tag that ranks below latest and a dry run only judges
    Given a package whose next dist-tag is 0.48.0-rc.1 and whose latest is 0.49.0
    When the stable release's last step runs, for real and as a dry run
    Then the real run adds `npm dist-tag add <pkg>@<version> next`, the dry run only judges

  # canon: {"schema":1,"at":"2026-12-05T06:23:54Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F8
  @atip.release050.16
  Scenario: A next at or above latest or none is left alone, a failed npm lookup fails the step and the step sits after the last publish
    Given next absent, next above latest, a failed npm lookup, a move that npm refuses, and publish.yml
    When the step runs and the safety check reads the workflow
    Then no dist-tag is added for the first two, the lookup fails the step, the refused move leaves a warning with the command and the step passes, and the step is after the last publish without --tag latest

  # canon: {"schema":1,"at":"2026-12-05T06:24:15Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F9
  @atip.release050.17
  Scenario: status data.inputs is the same for the same repository state and changes with a file the run read
    Given a repository state
    When `canon status --json` runs twice and then a read file is edited
    Then data.inputs holds the sorted repository-relative files and a sha256 digest that is equal on both runs and differs after the edit; --fields inputs.digest selects it alone

  # canon: {"schema":1,"at":"2026-12-05T06:24:38Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F9
  @atip.release050.18
  Scenario: A file nothing read leaves data.inputs.digest alone and an unreadable file is not in files
    Given a file no reader opened, and a report file removed
    When `canon status --json` runs
    Then the digest is the same with the unread file added, and the removed file is not in files

  # canon: {"schema":1,"at":"2026-12-05T06:24:58Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-50-atip-0-7.F10
  @atip.release050.19
  Scenario: One always-running check passes when Test and Build Native are green or Test is filtered out
    Given a pull request whose Test and Build Native runs are green, and one that changed only documents
    When the aggregate check runs
    Then it passes for both; Test filtered out is no failure

  # canon: {"schema":1,"at":"2026-12-05T06:25:21Z","actor":{"agent_id":"Plan050","role":"implementer","session_id":"s-0-50-impl"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-50-atip-0-7.F10
  @atip.release050.20
  Scenario: A failed or cancelled run fails the check and a run that never appears fails it after the limit
    Given a pull request with a failed or cancelled run, and one whose Test run never appears
    When the aggregate check runs
    Then the first fails at once, the second waits and then fails at the limit

  # canon: {"schema":1,"at":"2026-12-28T03:31:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-70-release-order.F1
  @atip.release050.21
  Scenario: The wait ends only when an installer can get the last platform package
    Given a registry that lists the version of one package at once and that of another later, and gives its tarball later still
    When scripts/wait-npm.py waits for both
    Then it exits 0 right after the tarball of the last one is there, and asks no more for the package that was there before

  # canon: {"schema":1,"at":"2026-12-28T03:31:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-70-release-order.F1
  @atip.release050.22
  Scenario: A platform package that npm never shows fails the wait, is named, and the launcher stays unpublished
    Given a registry that does not know one of the packages, or never lists its version, or lists it and has no tarball
    When scripts/wait-npm.py waits until its time is up
    Then it exits 1, names that package and no other, and says how to go on with the release

  # canon: {"schema":1,"at":"2026-12-28T03:31:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-70-release-order.F1
  @atip.release050.23
  Scenario: A publish workflow that lets the launcher out without the wait fails the release safety check
    Given the publish workflow with the wait missing, after the launcher, before a platform package, or leaving one of them out
    When scripts/check-release-workflow-safety.py reads it
    Then it reports an error, and it reports none for the workflow as shipped

  # canon: {"schema":1,"at":"2026-12-28T03:31:17Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-70-release-order.F2
  @atip.release050.24
  Scenario: A launcher that bunx or npx installed without its package names the folder to remove
    Given the launcher without a platform package in a folder that bunx or npx makes
    When canon runs
    Then it exits 1 and says to remove that folder and run the command again

  # canon: {"schema":1,"at":"2026-12-28T03:31:18Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-70-release-order.F2
  @atip.release050.25
  Scenario: In any other install the launcher names no folder to remove
    Given the launcher without a platform package in the node_modules of an app
    When canon runs
    Then it exits 1, says to install again with optional dependencies on, and says nothing of removing
