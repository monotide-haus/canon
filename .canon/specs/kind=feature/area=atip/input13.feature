Feature: atip input 1.3: step 3, batch order, integers, next page, empty arrays and several problems of --input
  # canon: {"schema":1,"at":"2026-11-04T01:06:17Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}

  # canon: {"schema":1,"at":"2026-11-04T01:06:26Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:happy
  @flow:canon-0-36-input-1-3.F1
  @atip.input13.01
  Scenario: A document supplies the required arguments and argv gives only the id: the call passes, an argv value equal to the document's merges, and an argv integer is digits with an optional minus sign
    Given a repository with change add-login and three open findings
    When canon findings close add-login_1_1 runs with the document {"disposition":"deferred","reason":"..."} as --input, findings create runs with --round 1 beside a document that says round 1 and the other required arguments, and again with --round 01 and with --round +1 beside that document
    Then the first two calls pass, the finding is deferred and the equal round merges; --round 01 and --round +1 are INPUT_INVALID with reason INVALID_VALUE at /round (an argv integer is `-?(0|[1-9][0-9]*)`, ATIP-0033 2.3), and nothing is written by them

  # canon: {"schema":1,"at":"2026-11-04T01:06:41Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F1
  @atip.input13.02
  Scenario: An argument of argv that differs from the document after normalisation is INPUT_CONFLICT at the key's pointer, and nothing is written
    Given the same repository and a findings create document with round 1
    When canon findings create runs with --round 2 and that document, and canon findings close runs with another id than its document's id
    Then each is exit 2 INPUT_CONFLICT with field /round or /id (the document pointer), and the repository is byte-identical afterwards

  # canon: {"schema":1,"at":"2026-11-04T01:06:48Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F1
  @atip.input13.03
  Scenario: Argv is read alone at step 3: an unknown option or a malformed value is refused at its pointer though the document is fine, what neither gives is missing after the merge, and the merged call is checked as one call
    Given a document that is valid, a document missing seq, and a document with round 0
    When canon findings create runs with an unknown option, with --severity nope, and with those documents
    Then the unknown option is INPUT_INVALID UNKNOWN_ARGUMENT at its pointer and the bad value INPUT_INVALID INVALID_VALUE at /severity though the document is fine, the missing seq is INPUT_INVALID MISSING_ARGUMENT at /seq after the merge, round 0 has the answer of --round 0 on argv (INVALID_VALUE at /round), and nothing is written

  # canon: {"schema":1,"at":"2026-11-04T01:06:57Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F2
  @atip.input13.04
  Scenario: A batch whose last item is wrongly typed runs none of the items and answers exit 2 at /<last>/..., and a conflict in the last item is the same
    Given a batch of three findings create items whose last has round "x"
    When the batch runs, and again with --round on argv that differs from the second item's round
    Then it is exit 2 INPUT_INVALID INVALID_VALUE at /2/round (INPUT_CONFLICT at /1/round for the second), with no data, and the earlier items did not run

  # canon: {"schema":1,"at":"2026-11-04T01:07:08Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F2
  @atip.input13.05
  Scenario: An item that fails when it runs is BATCH_INCOMPLETE at /<index> with exit 1, the later items are skipped, and the failed item's code is a refusal (exit 2) that left no effect of that item
    Given a batch of three finding close items whose second names a finding that does not exist
    When the batch runs
    Then it is exit 1 BATCH_INCOMPLETE at /1, the statuses are written, failed, skipped, the failed item's code is a refusal of the registry (refused, exit 2) and has no effect, and the third item did not run

  # canon: {"schema":1,"at":"2026-11-04T01:07:21Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:edge
  @flow:canon-0-36-input-1-3.F2
  @atip.input13.06
  Scenario: The report has one entry per submitted item in the order submitted, with written, unchanged, failed and skipped items all listed
    Given batches of finding close items in each outcome
    When they run
    Then every submitted item has one entry in the order submitted: written, unchanged, failed and skipped

  # canon: {"schema":1,"at":"2026-11-04T01:07:30Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F3
  @atip.input13.07
  Scenario: The largest safe integer passes the integer check and 9007199254740992 and 9007199254740993 are INPUT_INVALID at the value's pointer, with the value as written and the repository unchanged; digits in a string are no number
    Given finding add documents whose round is 9007199254740991, 9007199254740992, 9007199254740993 and -9007199254740992, as numbers and as digit strings, and a batch item with seq 9007199254740993
    When each runs as --input
    Then the largest is not refused as out of range (the argument's own domain judges it), the others as numbers are INPUT_INVALID INVALID_VALUE at /round (/1/seq in the batch) with received the value as written, the same digits as a string are INVALID_VALUE at /round too, and the repository is byte-identical afterwards

  # canon: {"schema":1,"at":"2026-11-04T01:07:40Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F3
  @atip.input13.08
  Scenario: Argv refuses the same integers beyond the range with the usual INPUT_INVALID at the option, and the largest safe integer gets an INPUT_INVALID at the option too
    Given finding add calls with --round 9007199254740991, 9007199254740992 and 9007199254740993, and with --round=-9007199254740993
    When each runs
    Then the others are the usual INPUT_INVALID at /round naming the range, the largest is an INPUT_INVALID at /round too, and nothing is written

  # canon: {"schema":1,"at":"2026-11-04T01:07:49Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:happy
  @flow:canon-0-36-input-1-3.F4
  @atip.input13.09
  Scenario: The next page is the meta.next arguments as given, and changing only --limit, --all or --fields still continues the listing
    Given a listing of three findings with --limit 1
    When the next page runs with the arguments of meta.next as they are, with --limit 2, with --all and with --fields summary
    Then each continues from the same place and returns the findings after the first

  # canon: {"schema":1,"at":"2026-11-04T01:07:58Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F4
  @atip.input13.10
  Scenario: A changed filter, an explicit default, or a changed CANON_ROLE is CURSOR_INVALID ARGUMENTS_CHANGED at /cursor and writes nothing
    Given a first page of finding list and the meta.next arguments
    When the call adds --open, names another change, adds the explicit default --repo ., or runs with CANON_ROLE set, dropped or changed
    Then each is exit 2 CURSOR_INVALID ARGUMENTS_CHANGED with field /cursor, and the repository is byte-identical afterwards

  # canon: {"schema":1,"at":"2026-11-04T01:08:06Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F5
  @atip.input13.11
  Scenario: A repeatable argument given as [] behaves like an omitted argument
    Given an evidence request about an unknown scenario
    When evidence add runs with artifact [] and with artifact omitted, both alone and as a batch item
    Then both forms give the same refusal for the unknown scenario and neither writes anything

  # canon: {"schema":1,"at":"2026-11-04T01:08:14Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F5
  @atip.input13.12
  Scenario: [] for an argument that is not repeatable is refused the same way, operands included
    Given every operation that takes --input and one argument of it that is not repeatable, an operand among them
    When canon runs the operation with a document that gives its required arguments and that argument with the value []
    Then each is exit 2 INPUT_INVALID reason INVALID_VALUE with field the argument's pointer and nothing is written

  # canon: {"schema":1,"at":"2026-11-04T01:08:22Z","actor":{"agent_id":"impl-help-json","role":"implementer","session_id":"s-0-36-help-json"}}
  @subject:atip-input
  @case:failure
  @flow:canon-0-36-input-1-3.F6
  @atip.input13.13
  Scenario: With several problems field is the first details entry and details lists them with the unknown key first and the values in the order of the document, in a batch with the index in each pointer; one problem has no details
    Given finding add documents with two or three wrong keys in either order, one batch item with two wrong keys, and one with a single wrong key
    When each runs as --input
    Then field is the first error.details entry and the details list every problem (with the item's index in a batch), and a single problem has no details
