Feature: ATIP 1.1 contract
  # canon: {"schema":1,"at":"2026-11-01T07:25:19Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}

  # canon: {"schema":1,"at":"2026-11-01T07:25:36Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-34-atip-1-1.F1
  @atip.contract11.01
  Scenario: Every envelope declares contract atip/2 and the contractVersion canon declares (2.0 since 0.49), and a registry answer names its kind
    Given a repo with canon.yaml
    When canon status --json, canon nosuch --json, canon schema --errors --json and canon schema --json run
    Then every meta holds contract atip/2 and the declared contractVersion and passes the contract envelope schema; the errors answer has data.kind errors and the declared meta.schemaVersion

  # canon: {"schema":1,"at":"2026-11-01T07:33:57Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-34-atip-1-1.F2
  @atip.contract11.03
  Scenario: Each --input fault carries the contract's reserved reason under INPUT_INVALID or INPUT_TOO_LARGE and no x-canon
    Given a repo
    When --input names a missing file, is empty, holds text that is not JSON, names a file holding 42, is `-` on a terminal, and is an array given to a command that takes one object; and a document with an unknown key, a control key, a wrong type and a non-object batch item; and a file over 8 MiB and a batch of 10001 items
    Then each is INPUT_INVALID (INPUT_TOO_LARGE for the last two) with error.reason UNREADABLE, EMPTY, NOT_JSON, NOT_OBJECT, STDIN_TTY, BATCH_UNSUPPORTED, UNKNOWN_ARGUMENT, CONTROL_IN_DOCUMENT, INVALID_VALUE, NOT_OBJECT, TOO_MANY_BYTES and TOO_MANY_ITEMS, no error carries x-canon, and the registry lists each reason under its code
    And NOT_OBJECT names the document root with field "" for a document that is no object, and "/<index>" for a non-object batch item

  # canon: {"schema":1,"at":"2026-11-01T07:34:00Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F2
  @atip.contract11.04
  Scenario: A reason that is not registered under its code, or an INPUT_INVALID without a reason, fails the tests
    Given the registry and the conformance corpus
    When a test emits a reason that the registry does not hold under the code, and the corpus is read for INPUT_INVALID and INPUT_TOO_LARGE errors
    Then the unregistered reason fails in a debug build, every input error the corpus froze has a registered reason

  # canon: {"schema":1,"at":"2026-11-01T07:34:03Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-34-atip-1-1.F3
  @atip.contract11.05
  Scenario: The warning registry answers schema --warnings and --warning with the same entries, and a warning-only code leaves the error registry
    Given a repo
    When canon schema --warnings --json runs, then canon schema --warning CODE --json for each code, and canon schema --errors --json
    Then the entries of the two answers are equal, every row validates against the warning entry schema, data.kind is warnings and warning, meta.schemaVersion is 1.6, and a code that is only a warning is in --warnings and not in --errors

  # canon: {"schema":1,"at":"2026-11-01T07:34:06Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F3
  @atip.contract11.06
  Scenario: An unknown warning code, a warning-only code given to --error, an unknown error code and two registry options together are INPUT_INVALID
    Given a repo
    When --warning NOSUCH, --error with a warning-only code, --error NOSUCH, and two of path, --errors, --error, --warnings and --warning together run with --json
    Then each exits 2 with INPUT_INVALID; the field is /warning, /error, /error and the pointer of the first option given; the warning-only code's hint text is canon schema --warning CODE --json

  # canon: {"schema":1,"at":"2026-11-01T07:34:09Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-34-atip-1-1.F3
  @atip.contract11.07
  Scenario: Every code in meta.warnings is in a registry, and a code that is both a warning and an error has one meaning in both
    Given the sources and a repo that makes status warn
    When the warning sites are scanned and status runs with --json
    Then every code in meta.warnings and at a warning site is in the warning registry, a code that is only a warning is not in the error registry, and a code in both has the same meaning in both

  # canon: {"schema":1,"at":"2026-11-01T07:34:12Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-34-atip-1-1.F4
  @atip.contract11.08
  Scenario: A value the caller sent, empty or not, is never repeated
    Given a repo
    When canon findings create runs with --change given as an empty string, as --change= and as --change with no value, and again with no --change
    Then the empty string is INPUT_INVALID at /change, --change= is refused at /change, the missing --change is INPUT_INVALID, --change with no value is INPUT_INVALID with reason SYNTAX at "", and none carries a received member

  # canon: {"schema":1,"at":"2026-11-01T07:34:15Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-34-atip-1-1.F4
  @atip.contract11.09
  Scenario: An INPUT_INVALID that cannot name its argument has no field and the hint text canon schema command --json
    Given a repo
    When an INPUT_INVALID that cannot name its argument is raised under a command and with no command resolved
    Then its hint text is canon schema COMMAND --json, and canon schema --json when no command resolved, and the error has no field

  # canon: {"schema":1,"at":"2026-11-01T07:34:18Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F4
  @atip.contract11.10
  Scenario: Every hint the corpus froze and every hint the binary prints is a hint object whose text is a command line, a template or prose, and a retrieve with no scope is not prose that starts with canon
    Given the conformance corpus and the binary's answers for a bare group and for a bad option
    When every hint is read and canon retrieve runs with no scope argument
    Then each hint is an object of the closed hint union, a hint text that starts with canon is one command line of canon's tree with UPPER_CASE placeholders, a prose hint text never starts with canon, and the retrieve with no scope is INPUT_INVALID with the reason CONSTRAINT at /regime, which the constraint refuses without a hint

  # canon: {"schema":1,"at":"2026-11-01T07:34:21Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-34-atip-1-1.F5
  @atip.contract11.11
  Scenario: An option after a group word and no command is OPERATION_REQUIRED, a tool-wide option and an unknown one alike
    Given a repo
    When canon findings --repo . --json, canon findings --as planner --json and canon findings --bogus --json run, and canon findings --repo . list runs
    Then the first two exit 2 with OPERATION_REQUIRED and expected the commands of findings, the third is OPERATION_REQUIRED too, and the fourth runs list with --repo .

  # canon: {"schema":1,"at":"2026-11-01T07:34:24Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-34-atip-1-1.F6
  @atip.contract11.12
  Scenario: The dashboard, the launcher and the dogfood trace check keep reading when a document has members and enum strings they do not know
    Given an envelope with members and enum strings from a later minor: contractVersion 2.9, an unknown error reason, an unknown finding severity, an unknown approval outcome
    When the dashboard, the npm launcher and the dogfood trace check read it
    Then each keeps reading what it knows, skips only the item with the enum string it does not know, and the launcher passes the document through with the binary's exit status

  # canon: {"schema":1,"at":"2026-11-01T10:53:28Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F4
  @atip.contract11.14
  Scenario: A trace or search that refuses leaves the repository as it was: no index directory or file is written
    Given a repo with a finding and no index, and a repo whose index is fresh or stale
    When canon trace is given an id no record says, a sha prefix no record has, an operand with no shape, and canon search is given an empty text
    Then each exits 2 with TRACE_NOT_FOUND, TRACE_CONFLICT or INPUT_INVALID with reason INVALID_VALUE (the operand with no shape and the empty text), no file under the repo changes, and no index directory or file appears; a fresh or stale index stays as it was, and a trace that answers still writes the index

  # canon: {"schema":1,"at":"2026-11-01T13:29:54Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F4
  @atip.contract11.15
  Scenario: A refusal, or a read, leaves the repository as it was, .git included: the code tree is computed in a scratch object directory
    Given a git repo whose work tree has an untracked code file, and the commands that read or refuse run in it
    When the code tree is computed, and each read leaf is given an id or a value it refuses
    Then every refusal exits 2 with its code and no file in the work tree or under .git is added, removed or changed (the index file and logs aside), and the code tree is the same id twice

  # canon: {"schema":1,"at":"2026-11-01T19:32:28Z","actor":{"agent_id":"impl-atip-1-1","role":"implementer","session_id":"s-0-34-atip-1-1"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F5
  @atip.contract11.16
  Scenario: A group given an option and no command is asked for the command, and --as with no value is refused for the value
    Given a repo
    When canon findings --bogus --json, canon findings --repo --json, canon findings --as --json and canon skills --repo . get canon --json run
    Then the first two exit 2 with OPERATION_REQUIRED and no field, the third exits 2 with INPUT_INVALID, reason INVALID_VALUE, at "" with no received member, and the fourth is INPUT_INVALID at /repo

  # canon: {"schema":1,"at":"2026-11-05T09:00:00Z","actor":{"agent_id":"impl-flowfix-036","role":"implementer","session_id":"s-0-36-flowfix-2"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-34-atip-1-1.F1
  @atip.contract11.17
  Scenario: An envelope with contractVersion and no contract, with contractVersion 1.0 or with another contract fails the envelope schema, whether a success, a refusal or a registry answer
    Given the envelopes of canon status, canon nosuch and canon schema --errors
    When meta.contract is removed, meta.contractVersion is set to 1.0 and meta.contract is set to atip/2, each in turn
    Then the shipped envelopes pass the contract envelope schema and carry contract atip/2 and the contractVersion canon declares, and each broken envelope fails the schema
