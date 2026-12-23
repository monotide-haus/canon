Feature: atip claim 2.0: canon declares atip/2 2.0 CLI L2: the command spellings of command-table.md, named arguments, steps, refusals and the catalog (canon-0-49-atip-2)
  # canon: {"schema":1,"at":"2026-12-03T12:03:44Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}

  # canon: {"schema":1,"at":"2026-12-03T12:03:44Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F1
  @flow:canon-0-62-workflow-retire.F1
  @atip.claim20.01
  Scenario: canon schema --json lists exactly the approved command table and the operations added since, 110 operations in 19 collections and 6 singletons
    Given command-table.md and the operations added by later approved changes, findings settle and workflows retire among them
    When canon schema --json is read
    Then the tree's operation ids, collections and singletons are exactly those, 110 operations, 19 collections and 6 singletons

  # canon: {"schema":1,"at":"2026-12-03T12:04:03Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F1
  @atip.claim20.02
  Scenario: Each of the 50 changed command spellings and each old option is refused with exit 2, OPERATION_NOT_FOUND or INPUT_INVALID UNKNOWN_ARGUMENT, a hint whose operation is the table's new one, and a work tree left as it was
    Given a repository and a copy of its files, and the removed-spellings table with the 50 changed command spellings, the three options that became operations and the old options of F2
    When each old spelling is called once with --json
    Then each exits 2 with OPERATION_NOT_FOUND for a command word or INPUT_INVALID with reason UNKNOWN_ARGUMENT for an option, error.hint.operation is the new operation of the table with its arguments and the required ones it cannot fill in missing, and the files are byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:04:19Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F1
  @atip.claim20.03
  Scenario: canon briefs get approve and canon changes create --id approve are INPUT_INVALID at /id with exit 2, canon briefs alone is OPERATION_REQUIRED, and nothing is written
    Given a repository with a change whose brief is approved, and a copy of its files
    When canon briefs get approve, canon briefs check approve, canon runs end diff, canon changes create --id approve and canon briefs are called with --json
    Then the first four exit 2 with INPUT_INVALID at /id, canon briefs exits 2 with OPERATION_REQUIRED, meta.operation briefs and the operation ids of briefs in expected, and the files are byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:04:37Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F2
  @atip.claim20.04
  Scenario: Every operation takes --input and answers the same data for argv and for the document, a document with repo and as passes, search x --top 3 answers at most three hits and no meta.page
    Given a repository holding changes, findings and indexed specs
    When each operation is called once with its arguments on argv and once with the same arguments in an --input document, a document also gives repo and as planner, and search x --top 3 is called
    Then each pair answers the same data, the document with repo and as is not refused and answers meta.context.as planner, and the search answers at most three hits and no meta.page

  # canon: {"schema":1,"at":"2026-12-03T12:04:53Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F2
  @atip.claim20.05
  Scenario: A batch answer's data holds only items, and unchanged, waitingOn and nextOmitted are in meta.x-canon
    Given a write operation that takes a batch and a batch whose second element repeats the first
    When the batch is run with --input and --json
    Then data holds items only, one per element in order with its status, the second item is unchanged, and unchanged, waitingOn and nextOmitted are in meta.x-canon and not in data

  # canon: {"schema":1,"at":"2026-12-03T12:05:08Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F2
  @atip.claim20.06
  Scenario: {"operands":["a"]} is UNKNOWN_ARGUMENT at /operands, {"round":"1"} INVALID_VALUE at /round, {"limit":5} CONTROL_IN_DOCUMENT at /limit, and search --limit 3, gate install-hooks --timeout 30 and artifacts verify --full are UNKNOWN_ARGUMENT, writing nothing
    Given a repository and a copy of its files
    When findings create gets a document with operands ["a"], one with round "1" and one with limit 5, and search x --limit 3, gate install-hooks --timeout 30 and artifacts verify --full are called
    Then the documents are INPUT_INVALID with UNKNOWN_ARGUMENT at /operands, INVALID_VALUE at /round and CONTROL_IN_DOCUMENT at /limit, the three command lines are INPUT_INVALID with UNKNOWN_ARGUMENT, each exits 2, and the files are byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:05:22Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F3
  @atip.claim20.07
  Scenario: Every success envelope has meta.operation and no meta.command, --as planner answers meta.context.as planner, and every meta.next entry passes the step schema and runs as a command line
    Given a repository where status, context and a paged list have next steps to give
    When every success envelope the suite prints is read, and status --as planner --json is called
    Then each has meta.operation and no meta.command, meta.context.as is planner, and each meta.next entry passes the step schema and, turned into a command line by the rules of ATIP-0034 4, runs

  # canon: {"schema":1,"at":"2026-12-03T12:05:32Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F3
  @atip.claim20.08
  Scenario: The items of findings.list and divergences.list carry id and --limit 1 answers meta.page.nextCursor, the eight create answers carry id, and prompts get reviewer@v1 answers 0.48's show data plus id
    Given a repository with two findings, two divergences and the bundled prompt reviewer@v1
    When findings list, divergences list, each with and without --limit 1, the eight create operations and prompts get reviewer@v1 are called with --json
    Then every list item has an id, a --limit 1 answer has meta.page.nextCursor, every create answer has the created item's id, and the prompts get data is 0.48's prompt show data with id reviewer@v1 added

  # canon: {"schema":1,"at":"2026-12-03T12:05:40Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F3
  @atip.claim20.09
  Scenario: A cursor issued for other arguments is CURSOR_INVALID at /cursor with exit 2 and writes nothing
    Given a cursor from findings list --limit 1 and a copy of the repository's files
    When findings list is called with that cursor and another filter
    Then it exits 2 with CURSOR_INVALID at /cursor, and the files are byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:05:46Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F4
  @atip.claim20.10
  Scenario: Every failure envelope's error.refused equals its registry entry and the exit follows it, error.field starts with / or is empty, and expected of an unknown or missing argument lists every argument of the operation
    Given the error registry and every failure envelope the suite prints
    When each envelope's code is looked up in the registry, and an unknown option and a missing required argument are given to an operation
    Then error.refused equals the registry entry's refused, the exit is 2 when refused and 1 when not, every error.field starts with / or is "", and expected of both refusals lists every argument name of the operation

  # canon: {"schema":1,"at":"2026-12-03T12:05:52Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F4
  @atip.claim20.11
  Scenario: The registry has no USAGE, UNKNOWN_COMMAND, COMMAND_REQUIRED and no exit member, verdict true on the eleven verdict codes only, the 224 remaining codes keep 0.48's exit, canon briefs --json names meta.operation briefs and canon nosuch --json has none
    Given canon schema --errors --json of 0.49 and of 0.48
    When the two registries are compared and canon briefs --json and canon nosuch --json are called
    Then 0.49 has no USAGE, UNKNOWN_COMMAND, COMMAND_REQUIRED and no exit member, verdict true stands on the eleven verdict codes of the brief only, the 224 codes both hold keep 0.48's exit, the briefs refusal has meta.operation briefs and the nosuch refusal has no meta.operation

  # canon: {"schema":1,"at":"2026-12-03T12:05:59Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F4
  @atip.claim20.12
  Scenario: A refusal envelope that carries data fails the envelope test
    Given the envelope test and a refusal envelope that carries data
    When the test reads the envelope
    Then it fails and names the data member

  # canon: {"schema":1,"at":"2026-12-03T12:06:07Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F5
  @atip.claim20.13
  Scenario: Every answer of canon schema passes the catalog schema, schema --as reviewer lists the reviewer's operations only, and the regenerated spec's tree, operations and errors equal the binary's answers
    Given the catalog schema of atip 0.4.1 and the generated spec docs/cli/canon.cli.json made again from the binary
    When every answer of canon schema is read, schema --as reviewer --json is read, and the spec's tree, operations and errors are compared with the binary's answers
    Then each answer passes the catalog schema, the reviewer's tree lists only operations the reviewer role runs, and the spec's three parts equal the answers

  # canon: {"schema":1,"at":"2026-12-03T12:06:14Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F5
  @atip.claim20.14
  Scenario: skills list --json answers 26 items, --limit 1 answers meta.page.nextCursor, and skills get succeeds for each id
    Given no repository and an empty environment
    When canon skills list --json, canon skills list --limit 1 --json and canon skills get <ID> for each listed id are called
    Then the list has 26 items each with id and description, the --limit 1 answer has meta.page.nextCursor, and each get succeeds with its guide

  # canon: {"schema":1,"at":"2026-12-03T12:06:20Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F5
  @atip.claim20.15
  Scenario: briefs get --help --json and canon --version --json are INPUT_INVALID with field "", skills get nosuch is SKILL_NOT_FOUND at /id, and schema evidence add exits 2
    Given a repository and a copy of its files
    When canon briefs get --help --json, canon --version --json, canon skills get nosuch --json and canon schema evidence add --json are called
    Then the first two are INPUT_INVALID with field "" and a hint object, skills get nosuch is SKILL_NOT_FOUND at /id with the guide ids in expected, schema evidence add exits 2 with a hint naming evidence.add, and the files are byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:06:27Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F6
  @atip.claim20.16
  Scenario: Before migrate on a 0.48 repository status --json puts migrate first in meta.next and warns of the retrieve hook, which exits 0 silently; after the commit the hook gives guidance, AGENTS.md outside its markers is byte-identical and a second migrate has nothing to change
    Given two copies made with 0.48: a new repository after init, gate install-hooks and skills install, and the canon repository at 0.48
    When status --json and the installed retrieve hook run before migrate, then migrate previews and commits with the plan digest, the hook runs on the same input and migrate runs again
    Then before the commit meta.next[0].operation is migrate, a warning names the retrieve hook and the hook exits 0 printing nothing; after it the hook prints guidance, the AGENTS.md lines outside the markers are byte-identical, and the second migrate has nothing to change

  # canon: {"schema":1,"at":"2026-12-03T12:06:34Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F6
  @atip.claim20.17
  Scenario: canon migrate-revert after a migrate leaves every file byte-identical to before the migrate
    Given a 0.48 repository and a copy of its files
    When migrate commits with its plan digest and canon migrate-revert runs
    Then every file is byte-identical to the copy

  # canon: {"schema":1,"at":"2026-12-03T12:06:41Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F6
  @atip.claim20.18
  Scenario: A hook line holding canon task done add-login#2 or canon brief show without an operand is listed by the preview and left as it was
    Given a 0.48 repository whose .claude/settings.json holds a hook line canon task done add-login#2 and a hook line canon brief show with no operand
    When migrate previews and commits with its plan digest
    Then the preview lists both lines as left for the user, and after the commit both lines are as they were while the hook lines whose command word alone changes carry the new spelling

  # canon: {"schema":1,"at":"2026-12-03T12:06:49Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:happy
  @flow:canon-0-49-atip-2.F7
  @atip.claim20.19
  Scenario: The CI's atip check --level L2 --deep passes with checker 0.5.1 and the new fixture, Cargo.lock holds no git atip, and the declaration constant, the fixture and the CI line name atip/2 and L2
    Given the checked-out tree with the CI workflow, the fixture, Cargo.lock and canon's declaration constant
    When the CI line atip check --bin target/debug/canon --level L2 --jobs 4 --deep --fixture … runs with @journeykit/atip-check 0.5.1, and the declaration test reads the three
    Then the check reports ATIP 2.0 CLI L2 met with no MUST failed, Cargo.lock holds atip 0.4.1 from crates.io and no git source, and the constant, the fixture and the CI line all name atip/2 and L2

  # canon: {"schema":1,"at":"2026-12-03T12:06:56Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F7
  @atip.claim20.20
  Scenario: A declaration constant, fixture or CI line that still says atip/1 fails the declaration test, and a fixture of the 0.4 form makes the checker fail with FIXTURE_INVALID
    Given the declaration test with a constant, a fixture and a CI line seeded one at a time to say atip/1, and the fixture rewritten in the 0.4 form
    When the declaration test runs on each seeded copy and the checker runs with the 0.4-form fixture
    Then the test fails naming the part that says atip/1, and the checker exits with FIXTURE_INVALID

  # canon: {"schema":1,"at":"2026-12-03T15:58:06Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F3
  @atip.claim20.21
  Scenario: A paged artifacts prune preview puts the commit step at meta.next[0] and the next page at meta.next[1], and an answer whose meta.next[0] is not the commit step fails the order test
    Given a repository with three blobs no record binds, and the order test with a preview answer whose two steps are swapped
    When canon artifacts prune --limit 1 --json runs and the order test reads its answer and the swapped one
    Then meta.next[0] is artifacts.prune with commit true and the planDigest of the preview and meta.next[1] is artifacts.prune with the cursor of meta.page.nextCursor and limit 1; the test passes the preview and fails the swapped answer, naming meta.next[0]

  # canon: {"schema":1,"at":"2026-12-04T11:02:10Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F6
  @atip.claim20.22
  Scenario: A file the migrate preview named changes before the commit, and the commit with the old plan digest is PLAN_STALE with nothing written
    Given a 0.48 repository and the plan digest of its migrate preview
    When AGENTS.md gains a line and migrate --commit runs with that digest
    Then it exits 2 with PLAN_STALE and every file is as it was before the commit

  # canon: {"schema":1,"at":"2026-12-04T11:02:18Z","actor":{"agent_id":"impl-0-49","role":"implementer","session_id":"s-0-49-impl"}}
  @subject:atip-contract
  @lane:behavior
  @case:failure
  @flow:canon-0-49-atip-2.F6
  @atip.claim20.23
  Scenario: AGENTS.md markers that are not one ordered pair keep the canon block as it is, the preview says why, and the rest of the repository still moves
    Given a 0.48 repository whose AGENTS.md holds a second begin marker
    When migrate previews and commits with its plan digest
    Then the preview names the markers it found and says the block is left as it is, and after the commit AGENTS.md is byte-identical while the retrieve hook script is the 0.49 one
