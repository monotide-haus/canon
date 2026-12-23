Feature: atip schema: the L1 self-description documents
  # canon: {"schema":1,"at":"2026-11-01T09:32:51Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}

  # canon: {"schema":1,"at":"2026-11-01T09:33:08Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F1
  @atip.schemadoc.01
  Scenario: The schema tree is a tree document at level L2 that lists every group and command once, a group before its commands, and --as filters while CANON_ROLE does not
    Given a built canon and no environment
    When canon schema --json runs twice, then with --as reviewer, and with CANON_ROLE=reviewer
    Then data.kind is tree and level is L2; the groups and commands appear once each with a group before its commands and no entry has path or kind command; meta.schemaVersion and contractVersion are the declared contract version; the two plain answers are byte-equal; --as keeps only the reviewer commands and their groups and the tree names the role in x-canon.as; every tree, filtered or not, says the two forms of x-canon.roles once in x-canon.rolesForm and the unfiltered trees have no other x-canon member; each command entry carries x-canon.roles as all or an array of role names; CANON_ROLE changes nothing

  # canon: {"schema":1,"at":"2026-11-01T09:33:12Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F1
  @atip.schemadoc.02
  Scenario: schema answers from an empty directory with no environment and writes nothing
    Given an empty directory with an empty HOME and no environment
    When canon schema --json, schema finding --json, schema finding close --json and schema --errors --json run there
    Then each answers ok with an empty stderr and the directory and HOME are still empty

  # canon: {"schema":1,"at":"2026-11-01T09:33:15Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F2
  @flow:canon-0-62-dangling-findings.F1
  @atip.schemadoc.03
  Scenario: A collection document lists its operations, and an operation is named by its id
    Given a built canon
    When canon schema findings --json, canon schema findings.close --json and canon schema findings close --json run
    Then the collection lists findings.close, findings.create, findings.list and findings.settle, and the id answers the operation
    And the two words are refused with INPUT_INVALID reason UNKNOWN_ARGUMENT, hinting findings.close
    And every collection of the tree answers with the operations the tree lists under it

  # canon: {"schema":1,"at":"2026-11-01T09:33:18Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F2
  @atip.schemadoc.04
  Scenario: An unknown path is OPERATION_NOT_FOUND with the valid words, overlapping selectors are INPUT_INVALID and a bare group is OPERATION_REQUIRED
    Given a built canon
    When canon schema finding nosuch, schema finding clos, schema finding --errors, schema --errors --warnings and finding --json run
    Then the unknown path is exit 2 OPERATION_NOT_FOUND with expected the commands of finding and close suggested for the misspelling; the overlapping selectors are INPUT_INVALID; the bare group is OPERATION_REQUIRED

  # canon: {"schema":1,"at":"2026-11-01T09:33:21Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F3
  @atip.schemadoc.05
  Scenario: Every argument has a valueType, a typed default and cli.env where they apply, and --help prints the defaults the document holds
    Given the operation documents of every operation
    When each argument is read, and every [default: X] of every --help is compared with the document
    Then every argument has a valueType, a typed default (round is integer, --max-artifact-mib defaults to 25, --limit to 100) and cli.env CANON_ACTOR on actor, and no name ends in Id; the help defaults equal the document defaults and one argument name keeps one valueType

  # canon: {"schema":1,"at":"2026-11-01T09:33:25Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F3
  @atip.schemadoc.06
  Scenario: An argument with a value parser of canon's own and no table entry fails the generation, and a default that does not parse as its type fails it too
    Given a clap command with an argument whose value parser is canon's own and a default that does not parse as its type
    When the projection builds its option document
    Then a parser with no table entry and a default that is not its type each fail with a message naming the argument, and a table entry makes the first pass

  # canon: {"schema":1,"at":"2026-11-01T09:33:28Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F4
  @atip.schemadoc.07
  Scenario: Every command document lists the codes of its features, names outputs that resolve in its schemas, and briefs.approve has three distinct outputs
    Given the command documents of every command
    When their errors, outputs and schemas are read and each document is checked against the contract schema and the rules of ATIP-0022 5 and 7
    Then the declaration lists INPUT_INVALID, INPUT_CONFLICT and INPUT_TOO_LARGE for the input commands, CURSOR_INVALID for the paging ones and PLAN_STALE for the committing ones, and the operation document omits those implied codes; every schemaRef resolves in the --schemas answer and compiles; briefs.approve has three outputs with distinct refs, one of them the batch

  # canon: {"schema":1,"at":"2026-11-01T09:33:31Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F4
  @atip.schemadoc.08
  Scenario: A ref that does not resolve, a schema that does not compile, a shared schemaRef and a missing reserved code are each found
    Given a command document with a dangling schemaRef, one with a schema that does not compile, one with two outputs sharing a ref and one without a reserved code
    When the rules are applied to each
    Then each is reported by name

  # canon: {"schema":1,"at":"2026-11-01T09:33:34Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F5
  @atip.schemadoc.09
  Scenario: The Input schema of every operation has no transport flag and each example is an input document that passes it
    Given the operations of the catalog
    When the Input schema of each --schemas answer and every example are read
    Then additionalProperties is false, no property is json or input, and every example is an input document that passes Input and the operation's constraints and holds no placeholder

  # canon: {"schema":1,"at":"2026-11-01T09:33:38Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F5
  @atip.schemadoc.10
  Scenario: An example that does not parse, one with a placeholder, a fragment with required and an example the fragment refuses are each found
    Given examples that do not parse, that hold a placeholder, a fragment with required, an open fragment and an example the fragment refuses
    When the checks are applied to each
    Then each is reported, an integer written as a JSON number is accepted, and an integer written as a numeric string is reported

  # canon: {"schema":1,"at":"2026-11-01T09:33:41Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F6
  @atip.schemadoc.11
  Scenario: The first line of the help of the root, every group and every command points at schema
    Given a built canon
    When the --help of the root, of finding, of finding close and of schema, and help finding run
    Then the first line of each names "canon schema --json"

  # canon: {"schema":1,"at":"2026-11-01T09:33:44Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-atip-schema-doc"}}
  @subject:atip-schema
  @case:failure
  @flow:canon-0-34-atip-schema-doc.F6
  @atip.schemadoc.12
  Scenario: The deep checker rejects help without the schema pointer
    Given the built Canon binary
    When atip check runs its L1 help-line check
    Then help is conformant only if its first line points to canon schema --json

  # canon: {"schema":1,"at":"2026-11-01T09:33:47Z","actor":{"agent_id":"impl-schema-doc","role":"implementer","session_id":"s-0-34-schema-doc"}}
  @subject:atip-schema
  @case:happy
  @flow:canon-0-34-atip-schema-doc.F7
  @atip.schemadoc.13
  Scenario: The checked-in spec holds the tree and, for every command, the document canon schema answers
    Given the checked-in spec file
    When canon schema <command> --json runs for every command
    Then the file says the declared contractVersion and holds the 1.4-form tree and, for each command, the document the answer carries, and under schemas the --schemas answer of each command, each equal in every field but the prose; the tree defines each shared option once and every 1.4 rule of the form holds
