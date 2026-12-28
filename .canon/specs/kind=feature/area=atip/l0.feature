Feature: ATIP L0 output contract
  # canon: {"schema":1,"at":"2026-10-31T11:35:03Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}

  # canon: {"schema":1,"at":"2026-10-31T11:35:13Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F1
  @atip.l0.01
  Scenario: status --json names the tool, its version and the contract in meta and has no canonVersion
    Given a repo with canon.yaml
    When canon status runs with --json
    Then meta holds tool canon, toolVersion equal to `canon --version`, contract atip/2 and schemaVersion, and no canonVersion

  # canon: {"schema":1,"at":"2026-10-31T11:35:16Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F1
  @atip.l0.02
  Scenario: A write with several outputs names the output the data follows in meta.output
    Given a write command that declares several outputs (brief approve, init, a batch input of a write command)
    When it runs with --json
    Then meta.output is the report name the spec file gives that output (BriefApproveReport, InitCheckReport, BatchFindingCloseReport)

  # canon: {"schema":1,"at":"2026-10-31T11:35:18Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F1
  @atip.l0.03
  Scenario: An unresolved command leaves meta.operation out and a half-resolved one names the path so far
    Given no repo
    When canon nosuch runs with --json, and canon findings nosuch runs with --json
    Then the first envelope has no meta.operation and schemaVersion 1.0, and the second has meta.operation finding

  # canon: {"schema":1,"at":"2026-10-31T11:35:21Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F1
  @atip.l0.04
  Scenario: meta.context holds only the context options, with paths relative to the working directory
    Given a repo
    When a leaf that takes --repo runs with --json from a subdirectory, and a leaf that takes no context option runs
    Then meta.context holds only repo, as a path relative to the working directory, and the second has no context

  # canon: {"schema":1,"at":"2026-10-31T11:35:24Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F2
  @atip.l0.05
  Scenario: A member with no value is absent from the envelope and the error, never null or empty
    Given a failure with no hint and no suggestions, and a success with no next step and no warning
    When canon prints each with --json
    Then the error has no hint, no field, no expected and no suggestions key, meta has no next, warnings or context key, and retryable is present

  # canon: {"schema":1,"at":"2026-10-31T11:35:27Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F2
  @atip.l0.06
  Scenario: Every envelope the suite prints passes the vendored contract schemas
    Given the conformance cases and the unit tests that print envelopes
    When each envelope is checked against the contract's envelope schema that the atip crate (a dependency from the atip repository) carries
    Then every envelope passes

  # canon: {"schema":1,"at":"2026-10-31T11:35:33Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F3
  @atip.l0.08
  Scenario: A paged list carries meta.page and a next entry for the next page, and the last page has neither
    Given more records than one page
    When canon query --kind subject --limit 1 runs with --json, then again with its cursor, to the last page
    Then meta.page has returned, total and nextCursor, meta has no hasMore, meta.next holds the same call plus --cursor, and the last page has neither nextCursor nor a cursor step

  # canon: {"schema":1,"at":"2026-10-31T11:35:36Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F3
  @atip.l0.09
  Scenario: A repeated write reports unchanged in data and the role split in data.waitingOn
    Given an evidence record already written
    When the same canon evidence add runs twice with --json under a declared role
    Then the second data.unchanged is true, meta has no unchanged, data.waitingOn holds the other roles' step counts, and a report that is a stored record carries them in meta.x-canon

  # canon: {"schema":1,"at":"2026-10-31T11:35:39Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F3
  @atip.l0.10
  Scenario: Projected and paged output carries only meta members the contract defines or x-canon
    Given a paged and a --fields listing
    When canon query --fields … --json and a page of finding list run
    Then every meta member is one the envelope schema defines or x-canon, and a stray meta key fails the envelope validation

  # canon: {"schema":1,"at":"2026-10-31T11:35:42Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F3
  @atip.l0.11
  Scenario: A cursor canon did not issue is refused with CURSOR_INVALID and exit 2
    Given a listing
    When --cursor is given a value canon never issued, or one issued for another listing
    Then it exits 2 with CURSOR_INVALID and field /cursor, and writes nothing

  # canon: {"schema":1,"at":"2026-10-31T11:35:45Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F4
  @atip.l0.12
  Scenario: Next entries are steps that carry reason and run as a command line in JSON mode
    Given a write whose next steps need no placeholder
    When it runs with --json
    Then each meta.next entry is a step with operation, arguments and reason instead of why, no argument value holding <, and x-canon with actor and role, and the step turned into a command line by ATIP-0034 4 runs

  # canon: {"schema":1,"at":"2026-10-31T11:35:48Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F4
  @atip.l0.13
  Scenario: Every warning is a coded object and every warning code is in the registry
    Given every place canon raises a warning
    When a command raises one with --json
    Then each warning is an object with a code and a message and its code is in the registry, and a test finds every warning site's code registered

  # canon: {"schema":1,"at":"2026-10-31T11:35:51Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F4
  @atip.l0.14
  Scenario: Guidance that needs a placeholder is a hint and never a next entry
    Given a next step that needs a value only the agent has
    When canon builds meta.next
    Then the step is not an entry and the same guidance is in the error hint or the report text

  # canon: {"schema":1,"at":"2026-10-31T11:35:54Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F5
  @atip.l0.15
  Scenario: An unknown command answers OPERATION_NOT_FOUND with the valid words
    Given no repo
    When canon nosuch runs with --json, and canon findings nosuch runs with --json
    Then both exit 2 with OPERATION_NOT_FOUND, expected holds the operation ids of that place, received holds the word and suggestions the nearest ones

  # canon: {"schema":1,"at":"2026-10-31T11:35:57Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F5
  @atip.l0.16
  Scenario: A bare tool or group answers OPERATION_REQUIRED with the commands of that level
    Given no repo
    When canon runs with --json and no command, and canon findings runs with --json
    Then both exit 2 with OPERATION_REQUIRED and expected holds the operation ids of that place

  # canon: {"schema":1,"at":"2026-10-31T11:36:00Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F5
  @atip.l0.17
  Scenario: An unknown option, a missing value or an unknown --fields name answers INPUT_INVALID
    Given a repo
    When canon status runs with --bogus, canon query with --kind and no value, and both with --fields naming an unknown field, each with --json
    Then each is INPUT_INVALID; the unknown option exits 2 at /bogus with meta.operation status, and the unknown field name is at /fields/0, where the refusal of query exits 2 with expected listing the selectable fields

  # canon: {"schema":1,"at":"2026-10-31T11:36:03Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F5
  @atip.l0.18
  Scenario: A text-mode error leaves stdout empty and opens stderr with the tool, the code and the message
    Given the same failing calls without --json
    When canon nosuch, canon status --bogus and a refusal from a handler run
    Then stdout is empty and the first stderr line is canon: CODE: message, with field, expected and hint on the following lines

  # canon: {"schema":1,"at":"2026-10-31T11:36:06Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.19
  Scenario: The registry holds the reserved codes with the contract's exits and none of the old names
    Given the error registry
    When the registry's rows are read
    Then PLAN_STALE, BATCH_INCOMPLETE, CURSOR_INVALID, OPERATION_REQUIRED, OPERATION_NOT_FOUND, INTERNAL and the three INPUT codes are there with the contract's exits, and no old code name is in the registry

  # canon: {"schema":1,"at":"2026-10-31T11:36:09Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.20
  Scenario: A panic answers INTERNAL with exit 1 in JSON mode, never 101
    Given a debug build and a forced panic
    When canon runs with --json
    Then stdout holds an INTERNAL envelope, the exit is 1 and never 101, and stderr is empty

  # canon: {"schema":1,"at":"2026-10-31T11:36:12Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.21
  Scenario: A closed stdout ends the process by SIGPIPE, outside the registry
    Given a reader that closes stdout
    When canon prints a long listing into it
    Then the process ends by SIGPIPE, a signal exit outside the registry, and prints no envelope

  # canon: {"schema":1,"at":"2026-10-31T11:36:15Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.22
  Scenario: --input - on a terminal is refused with STDIN_TTY
    Given a terminal on stdin
    When canon scenarios create runs with --input -
    Then it exits 2 with INPUT_INVALID, reason STDIN_TTY, and field ""

  # canon: {"schema":1,"at":"2026-10-31T11:36:18Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F7
  @atip.l0.23
  Scenario: Every error code ends in the exit its registry row's refused gives and no call site sets an exit
    Given every error code and every call site
    When the sources are scanned and the registry is read
    Then no call site overrides refused or a retryable value, no literal exit is outside 0, 1 and 2, and every registry row exits 2 when refused and 1 when not

  # canon: {"schema":1,"at":"2026-10-31T11:36:21Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F7
  @atip.l0.24
  Scenario: A target that cannot be written refuses with exit 2 before anything changes and a failure after the first write is exit 1
    Given a directory that cannot be written, and a store that fails after its first write
    When a command writes into the first, and a write fails after the first record in the second
    Then the first exits 2 with WRITE_DENIED (WRITE_INVALID when its directory is missing) and changes nothing, and the second exits 1 with WRITE_FAILED

  # canon: {"schema":1,"at":"2026-10-31T11:36:24Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F7
  @atip.l0.25
  Scenario: The thirteen checked codes are decided and the decision is in the changelog
    Given the thirteen exit-2 codes named for a failure during the work
    When each is decided as split, moved to exit 1 or kept at exit 2
    Then the CHANGELOG lists the split, moved and kept codes in one table, and the registry holds the decided exits

  # canon: {"schema":1,"at":"2026-10-31T11:36:27Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F8
  @atip.l0.26
  Scenario: The generated spec and conformance envelopes name the same ATIP/2 contract
    Given the Canon CLI and its conformance corpus
    When the generated spec and frozen envelopes are read
    Then the spec publishes ATIP/2 operation documents and schemas for an L2 CLI, and every frozen envelope names canon and the same contract version

  # canon: {"schema":1,"at":"2026-10-31T15:01:06Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F1
  @atip.l0.28
  Scenario: A failure envelope names the tool, its version and the contract in meta, even when no command resolved
    Given a repo, and a call whose command does not resolve
    When canon status --bogus and canon nosuch run with --json
    Then each failure envelope's meta holds tool canon, toolVersion, contract atip/2 and schemaVersion, and the failures keep error.retryable

  # canon: {"schema":1,"at":"2026-10-31T15:01:10Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.29
  Scenario: --input given twice or with no value is INPUT_INVALID for the command line as a whole and changes nothing
    Given a repo
    When canon scenarios create runs with --input given twice, and with --input and no value, each with --json
    Then both exit 2 with INPUT_INVALID and field "", and nothing is written

  # canon: {"schema":1,"at":"2026-10-31T15:01:13Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:edge
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.30
  Scenario: The faults of the value of --input are INPUT_INVALID with field "" and the contract's reserved reason, and a fault in the document has a pointer field and its own reason
    Given a repo
    When --input names a file that cannot be read, `-` on a terminal, an empty value, text that is not JSON, and an array given to a command that takes one object
    Then each is INPUT_INVALID with exit 2 and field "" (the document as a whole), and error.reason is UNREADABLE, STDIN_TTY, EMPTY, NOT_JSON and BATCH_UNSUPPORTED in that order; a document that breaks its Input schema is INPUT_INVALID with a pointer field and the reason UNKNOWN_ARGUMENT, CONTROL_IN_DOCUMENT or INVALID_VALUE

  # canon: {"schema":1,"at":"2026-10-31T15:01:17Z","actor":{"agent_id":"impl-atip-l0","role":"implementer","session_id":"s-0-33-atip-l0"}}
  @subject:atip-contract
  @case:happy
  @flow:canon-0-33-atip-l0.F6
  @atip.l0.31
  Scenario: Every error object canon prints passes the contract's error schema
    Given the failures of every code path the tests drive: usage, unknown command, input, cursor, refusals and a panic
    When each error object is validated against the vendored error schema
    Then every one passes, and none has an empty or null member

  # canon: {"schema":1,"at":"2026-11-04T18:27:09Z","actor":{"agent_id":"impl-flowfix-036","role":"implementer","session_id":"s-0-36-flowfix"}}
  @subject:atip-contract
  @case:failure
  @flow:canon-0-33-atip-l0.F2
  @atip.l0.32
  Scenario: The deep checker rejects a Canon envelope with null in an optional member
    Given the success and refusal requests in the Canon checker fixture
    When atip check runs its L0 envelope and no-null checks
    Then a null optional member fails the check; Canon omits optional members that have no value
