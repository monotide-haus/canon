Feature: context capability
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:context-capability
  @case:edge
  @context.capability.01
  Scenario: The authoring surface answers in full even when the corpus it describes is broken
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a corpus a sibling format check proves carries real violations
    When the capability query is run against that same corpus
    Then it exits zero, because it is a capability question and not a validation one
    And the outline leads with the capability version a consumer reads to detect surface growth
    And every registered record kind, every enum domain, every join key and the per-kind CEL section are all present

  @subject:context-capability
  @case:edge
  @context.capability.02
  Scenario: A repo with no canon state at all still resolves the whole surface
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a directory carrying no manifest, no policy file and no ledger
    When the surface is resolved against it
    Then every registered kind still appears, and the enum domains and join keys are still populated
    And only the policy section degrades, to documented defaults plus a diagnostic
    And nothing about the absence is reported as a failure

  @subject:context-capability
  @case:edge
  @context.capability.03
  Scenario: Two resolutions of an unchanged repo are byte-identical
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repo whose policy declares both a flat requirement and a CEL-routed one
    When the surface is resolved and rendered twice with nothing changed in between
    Then the two renderings are byte-identical
    And the outline is therefore diffable as a record of repo state, not a timestamped report

  @subject:context-capability
  @case:happy
  @context.capability.04
  Scenario: The machine form and the human form name exactly the same surface
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given one resolved authoring surface
    When it is rendered as JSON and as the default outline
    Then every kind, enum domain and join key named in the JSON also appears by name in the outline
    And the JSON flag selects a renderer, never a resolution input

  @subject:context-capability
  @case:happy
  @context.capability.05
  Scenario: Kinds and enum domains come from the one shared registry, never a second hand-kept list
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a fresh independent walk of the schema registry performed alongside the resolution
    When the resolved kinds, their envelope fields, their partition templates and their enum domains are compared against that walk
    Then they are identical, name for name and field for field
    And there is no seam through which a caller could hand the resolver a different registry

  @subject:context-capability
  @case:happy
  @context.capability.06
  Scenario: The CEL binding surface is exactly what a policy expression is checked against
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given the per-kind CEL section of a resolved surface
    When it is compared against a fresh independent bindings walk over the same registry
    Then the CEL section covers the same kind set as the kinds section
    And each kind's referenceable fields and allowlisted functions match that walk
    And an author reading the surface can never be told a field the validator would reject

  @subject:context-capability
  @case:edge
  @context.capability.07
  Scenario: Run from a subdirectory it surfaces the repo root's policy, not a local absence of one
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repo root carrying a manifest and a policy file that requires human trust at p1
    And a nested subdirectory carrying neither
    When the capability query is run from that subdirectory with no explicit repo flag
    Then the nearest ancestor manifest is resolved as the project root
    And the root's own policy loads cleanly and its p1 requirement surfaces, rather than degrading to a default

  @subject:context-capability
  @case:happy
  @context.capability.08
  Scenario: The typed vocabulary index is the vocabulary's own resolved snapshot
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repo carrying a declared vocabulary package
    When the surface is resolved and its vocabulary section compared against a fresh independent snapshot resolution
    Then the directives, enums and evidence kinds are identical
    And the surface projects no second independent view of the vocabulary

  @subject:context-capability
  @case:edge
  @context.capability.09
  Scenario: An absent vocabulary directory resolves an empty index rather than failing
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repo with no vocabulary directory at all
    When the surface is resolved
    Then the vocabulary index holds no directives and no evidence kinds
    And the resolution still returns a surface rather than failing

  @subject:context-capability
  @case:happy
  @context.capability.10
  Scenario: The policy surface exposes resolved effect-aware risk tiers
  # canon: {"schema":1,"at":"2026-10-01T00:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a policy declaring rank, paths, effects, and minimum human approvals
    When the capability surface is resolved as JSON and outline
    Then risk_tiers carries the same resolved values in both forms
    And an absent risk_tiers section is an empty no-op

  # canon: {"schema":1,"at":"2026-10-08T14:02:45Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.11
  Scenario: A malformed coverage policy reads as invalid, never as not enforced
    Given a policy whose rule case-missing lists a required case that is not a kebab-case slug
    When the capability surface is resolved
    Then the policy section names the wrong option of case-missing and the offending value
    And the policy is reported unclean rather than as a repository that never opted in

  # canon: {"schema":1,"at":"2026-10-10T15:35:48Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.capability.12
  Scenario: The outline opens with a pointer to status and leaves the JSON surface unchanged
    Given a repository whose policy enforces spec coverage
    When the capability outline is printed
    Then its first line points to status, followed by a blank line and the capability version
    And the JSON surface carries the same sections under the same capability version, the commands and families included, and the header adds no field

  # canon: {"schema":1,"at":"2026-10-10T15:35:48Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.13
  Scenario: The outline header warns when no policy makes the gate enforce coverage
    Given a repository with a manifest but no policy file
    When the capability outline is printed
    Then its second line warns that the gate requires no evidence, failure cases or review here
    And the schema outline follows after a blank line

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.capability.14
  Scenario: One concept has one flag spelling across every command
    Given the whole command tree as `canon schema --json` and `canon schema <command> --json` show it
    When every visible flag of every command is read
    Then no two flags differ only by an -id suffix
    And change, project, subject, actor, scenario, session and run each appear only as --<name>, and no option ends in -id

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.capability.15
  Scenario: A --kind value never carries the _record suffix
    Given the --kind options of query, export and purge
    When their accepted values are listed by `canon schema <command> --json`
    Then every value is a record kind without the _record suffix, so the evidence kind is evidence
    And the record's own kind field and the ledger directories spell it the same way, evidence

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.16
  Scenario: A removed flag spelling is a usage error whose hint names the flag that replaced it
    Given a repo with a change and a brief
    When `canon scenarios create --id demo.login.01 --title A --json` runs with the id-suffixed spelling of the change option, the spelling 0.30 took and 0.31 removed
    Then it exits 2 with the INPUT_INVALID error, the field the spelling typed, `expected` listing `--change`, and a hint
    And nothing runs, and the spelling joined to its value by an equals sign and the spelling missing its value are refused the same way
    And `--change <slug>` runs, and the JSON envelope carries no meta.deprecated

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.17
  Scenario: A removed --kind value is a usage error whose expected names the value that replaced it
    Given a repo with a change
    When `canon query --kind review_record --json` runs
    Then it exits 2 with the INPUT_INVALID error, a hint, field `/kind`, and `expected` naming `--kind review`
    And query, export and purge refuse review_record, evidence_record, finding_record and run_record the same way, `--kind evidence` runs, and an unknown value gets no `--kind` in `expected`

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.capability.18
  Scenario: Help and schema show only the one name, with no deprecated field
    Given the help of a command that renamed a flag, and of query
    When the help and `canon schema <command> --json` are read
    Then they show --change and the kinds without the _record suffix, and none of the removed spellings
    And no option of any command ends in -id
    And no option carries deprecatedAliases or deprecatedValues

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:edge
  @context.capability.19
  Scenario: A token after -- or the value of an option is never read as a removed spelling
    Given a command line that carries a removed spelling only after `--`, or as the value of another option
    When the command runs
    Then it runs, and no INPUT_INVALID refusal lists the replacement of a removed spelling in `expected`
    And the same spelling as a flag, with a space or an equals sign, is refused

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.20
  Scenario: A removed spelling is refused only on the commands that renamed it
    Given a command that never had the old spelling as a flag
    When it runs with that spelling
    Then it is an INPUT_INVALID refusal (reason UNKNOWN_ARGUMENT) that lists no replacement in `expected`
    And on a command that renamed it, the refusal lists the replacement in `expected` even when the flag lacks its value

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.21
  Scenario: A scenario batch element with a removed key name refuses the batch and names the key to use
    Given a JSON array for `canon scenarios create --input` whose second element uses the key subjectId, changeId or projectId that the id-suffixed options made
    When the batch runs
    Then it exits 2 with INPUT_INVALID and writes nothing, the first element included
    And the error's field points at the element and the key, as `/1/subjectId`, `expected` lists the valid keys, the key without Id among them, and `suggestions` names it first
    And an array using the keys subject, project and change is written

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:failure
  @context.capability.22
  Scenario: A checker over the command tree reports a concept spelled two ways
    Given a list of commands whose flags include both --change and its id-suffixed spelling
    When the one-name checker runs over it
    Then it reports two problems for the split
    And an option that ends in -id and a --kind value ending in _record are each reported as one problem

  # canon: {"schema":1,"at":"2026-10-18T15:07:37Z","actor":{"agent_id":"canon"}}
  @subject:context-capability
  @case:happy
  @context.capability.23
  Scenario: Gate promote tallies the staged kinds by the names --kind takes
    Given a staged evidence record and a staged finding
    When `canon gate promote` runs
    Then its tally reads `evidence=1, finding=1`, the names `canon query --kind` takes
    And with nothing staged, the line that lists the promotable kinds uses the same names

  # canon: {"schema":1,"at":"2026-10-22T04:48:34Z","actor":{"agent_id":"canon-impl-027"}}
  @subject:context-capability
  @case:edge
  @context.capability.24
  Scenario: A command that needs canon state refuses without a canon.yaml, and the ones that run without it still do
    Given a directory with no canon.yaml in it or above it
    When a command that reads or records repository state runs there, such as status, query, finding list, report build or subject new
    Then it exits 2 with CONFIG_REQUIRED and writes nothing
    And init, schema, context, regime show and retrieve still run there, and init creates the canon.yaml the others look for

  # canon: {"schema":1,"at":"2026-10-22T04:48:48Z","actor":{"agent_id":"canon-impl-027"}}
  @subject:context-capability
  @case:edge
  @context.capability.25
  Scenario: The schema reports no --repo default, because an absent --repo means the nearest canon.yaml, not the literal dot
    Given a command that acts on a repository
    When canon schema <command> --json lists its options
    Then --repo has no default, and its help says an absent --repo is the nearest ancestor directory with a canon.yaml
    And init is the one exception: it sets up the directory it is given, which defaults to the current one

  # canon: {"schema":1,"at":"2026-10-22T04:49:11Z","actor":{"agent_id":"canon-impl-027"}}
  @subject:context-capability
  @case:edge
  @context.capability.26
  Scenario: A command declared read leaves the repo tree as it found it, or names the cache it writes
    Given a scratch repository holding a subject, a change, a scenario, evidence, a review and a finding, with a scenario index that is out of date
    When every command the schema declares effect read runs in it, with its example and the other reads that used to write
    Then the file tree, ignored files included, and git status are the same afterwards
    And the only exception is a path the command's effectNote names, which is gitignored and never committed

  # canon: {"schema":1,"at":"2026-10-23T11:48:18Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.27
  Scenario: The schema of an operation is the node of the checked-in command spec
    Given the command spec checked in at docs/cli/canon.cli.json, whose specVersion is 4
    When canon schema is run for every operation of that spec
    Then each answer's data is the spec's operation document, field for field
    And the bare listing names exactly the spec's operations and no other

  # canon: {"schema":1,"at":"2026-10-23T11:48:50Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.29
  Scenario: A success is the envelope ok, data and meta
    Given a repository set up with canon init
    When status, schema, context and skills get run with --json
    Then each exits 0 and prints one document whose only keys are ok, data and meta, with ok true
    And meta names the operation, a major.minor schema version, the canon version and the repository context

  # canon: {"schema":1,"at":"2026-10-23T11:49:05Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.30
  Scenario: A failure is an error object with a code, a message, a hint and a retryable flag
    Given a repository with a change whose brief is still the template
    When a command is refused, given an argument it cannot take, or finds blockers, each with --json
    Then the document is ok false with an error carrying a registered code, a message, a hint object and retryable
    And an INPUT_INVALID names the pointer of the argument it refused in field, and its hint text holds a call that works
    And a refusal carries no data, while a failing check keeps its report in data
    And canon schema --error explains each code that was printed

  # canon: {"schema":1,"at":"2026-10-23T11:49:15Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:edge
  @context.capability.31
  Scenario: In JSON mode a warning is carried in meta.warnings and stderr stays empty
    Given a repository and a role value no policy or default names
    When a record is written with that role and --json, and again without --json
    Then with --json the command exits 0, stderr is empty and the warning is in meta.warnings
    And without --json the same warning is on stderr

  # canon: {"schema":1,"at":"2026-10-23T11:49:29Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.32
  Scenario: In JSON mode a failure leaves stderr empty, even one the parse or the removed-spelling table refused
    Given an argument the parse refuses, a removed spelling, an unknown command, a refused read, a missing repo flag target and a directory with no canon.yaml
    When each runs with --json, wherever the flag sits in the argv
    Then each exits 2 with stderr empty and one document on stdout that is ok false with an error code
    And the same refusal without --json goes to stderr and leaves stdout empty

  # canon: {"schema":1,"at":"2026-10-23T11:49:47Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.33
  Scenario: Exit 0 is ok, exit 1 is the command's finding and exit 2 is a refusal
    Given a repository holding a change whose brief has blockers, and a corpus with a format violation
    When status, format, briefs check, gate check and a refused call are run
    Then status exits 0, and format, briefs check and a gate check that examined nothing exit 1 with their finding in data
    And a usage error or an unknown change exits 2

  # canon: {"schema":1,"at":"2026-10-23T11:49:58Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.34
  Scenario: A usage error is exit 2 and its hint is a call that parses
    Given a repository holding a subject and a change
    When commands are run with an unknown option or a value outside its set
    Then each exits 2 with the INPUT_INVALID error and a hint containing a working call
    And the call in the hint, followed by --help, parses and exits 0

  # canon: {"schema":1,"at":"2026-10-23T11:50:10Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.35
  Scenario: A removed leaf is an unknown operation whose hint names the leaf that replaced it
    Given the 0.27 leaves evidence vault, gate task, subject status, learn promote, review add, regime-key and divergence status
    When each is run with --json
    Then each exits 2 with OPERATION_NOT_FOUND, no field, and the 0.28 spelling in expected
    And the hint text names the leaf that replaced it, and that leaf parses as written
    And nothing was run, so the repository is unchanged

  # canon: {"schema":1,"at":"2026-10-23T11:50:24Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.36
  Scenario: A removed option is a usage error whose hint names the option that replaced it
    Given the 0.27 options format --check, query --canon-yaml, retrieve -k, init --check-config and evidence add --kind audit
    When each is run with --json
    Then each exits 2 with the INPUT_INVALID error and the pointer of the removed option in field
    And the hint names the option that replaced it, which the command takes
    And nothing was run, so the repository is unchanged

  # canon: {"schema":1,"at":"2026-10-23T11:50:40Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.37
  Scenario: A bare group is a usage error whose hint names the leaf to run
    Given canon report, which ran bare in 0.27, and a group that never did
    When each is run bare with --json
    Then each exits 2 with the OPERATION_REQUIRED error and stderr empty
    And the hint of report names the leaf to run, canon report build, and that leaf parses as written
    And the other group is still the ordinary refusal with a hint and the operations it has

  # canon: {"schema":1,"at":"2026-10-23T11:51:05Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.38
  Scenario: Context lists every command, filtered to the role that asks
    Given the generated command spec and a repository with no canon.yaml
    When canon context is run with no role, and again as each of planner, implementer, reviewer and orchestrator
    Then the commands section lists every leaf of the spec, each with its effect and roles
    And each role's run lists exactly the leaves that role may use

  # canon: {"schema":1,"at":"2026-10-23T11:51:23Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.39
  Scenario: Context names the kinds users see, evidence included, and every artifact family
    Given the record kinds and artifact families the model registers
    When canon context is run
    Then its kinds are every record kind under the one name every surface uses, evidence included, and its cel section names the same kinds
    And its families are every artifact family in order, and the capability version is 6
    And every closed --kind value of query and export is one of those kinds, and purge's closed values are two of those kinds

  # canon: {"schema":1,"at":"2026-10-23T11:51:38Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.40
  Scenario: Context refuses an unknown field with exit 2
    Given a directory with no canon.yaml
    When canon context is run with --fields naming a section that does not exist, with --json and without
    Then it exits 2 and, with --json, names INPUT_INVALID with field /fields
    And the named sections that do exist are the only keys canon context returns when --fields lists them

  # canon: {"schema":1,"at":"2026-10-23T11:51:50Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:happy
  @context.capability.41
  Scenario: Completion prints a script for each supported shell
    Given a directory with no canon.yaml
    When canon completion is run for bash, zsh and fish
    Then each exits 0 and prints a script that names canon and completes its own command
    And with --json the document carries the shell and the same script, and stderr is empty

  # canon: {"schema":1,"at":"2026-10-23T11:52:01Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.42
  Scenario: Completion refuses a shell it does not know
    Given a directory with no canon.yaml
    When canon completion is run with a shell it does not support, or with none
    Then each exits 2
    And a supported shell still runs with --as given, because completion needs no repo

  # canon: {"schema":1,"at":"2026-10-23T11:52:25Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:edge
  @context.capability.43
  Scenario: An unknown role value runs and warns with the closest known role
    Given a repository whose policy names the custom role auditor
    When a record is written with --role reviwer, with --role zzzzzzzz, and with --role reviewer and auditor
    Then the misspelt role runs and the warning names the closest known role, reviewer
    And a role with nothing close runs and warns without a suggestion
    And a known role and a policy-named role run with no warning

  # canon: {"schema":1,"at":"2026-10-23T11:53:03Z","actor":{"agent_id":"canon-impl-028","role":"implementer"}}
  @subject:context-capability
  @case:failure
  @context.capability.44
  Scenario: An unknown CANON_ROLE value is refused with ROLE_INVALID by status, while schema and context are never failed by it
    Given CANON_ROLE set to a value that is not a role
    When canon status runs, and canon schema and canon context run, and canon status runs with --as naming a valid role
    Then status exits 2 with ROLE_INVALID, naming the value, and with stderr empty under --json
    And schema and context still exit 0, never filtered or failed by the variable, and context names the value in meta.warnings
    And the flag wins over the variable, and an unknown --as value is a usage error

  # canon: {"schema":1,"at":"2026-10-26T11:42:44Z","actor":{"agent_id":"impl-030-sb-f4","role":"implementer","session_id":"sb-f4-2026-10-26"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-30-spec-backfill.F4
  @context.capability.45
  Scenario: A brief that is not there, or no change to pick, is refused with exit 2
    Given a repo with a subject and no change, and then two changes that each have a brief
    When canon briefs get runs with no change, canon briefs approve runs with no change in the first repo state and with two changes, and canon briefs get runs with the change nope
    Then briefs get with no change is INPUT_INVALID at /id, briefs approve is BRIEF_REQUIRED in the first state and CHANGE_REQUIRED with two changes, and briefs get nope is BRIEF_NOT_FOUND naming .canon/changes/nope/brief.md, each at exit 2
    And no file in the repo changed

  # canon: {"schema":1,"at":"2026-10-26T11:42:45Z","actor":{"agent_id":"impl-030-sb-f4","role":"implementer","session_id":"sb-f4-2026-10-26"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-30-spec-backfill.F4
  @context.capability.46
  Scenario: Schema of an unknown command or a leaf with a sub-path is refused with OPERATION_NOT_FOUND and exit 2
    Given a canon repo
    When canon schema runs with the command nope, and with a leaf command followed by extra path words
    Then each exits 2 with OPERATION_NOT_FOUND, the first naming nope
    And no file in the repo changed

  # canon: {"schema":1,"at":"2026-10-27T13:10:01Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-31-cli-ids.F1
  @context.capability.47
  Scenario: Every id option is the bare noun and runs, writing the record the old spelling wrote
    Given the fourteen options that took an id in 0.30, now spelled --actor, --session, --project, --change, --run, --task, --subject, --scenario, --skill, --parent-run, --evaluator, --review, --plugin and --contradicting-trajectory
    When the fixture's record-writing commands run in the current spelling with the same ID values as the 0.30 run
    Then the stored records keep their IDs and their id-suffixed keys, and no option of any command ends in -id

  # canon: {"schema":1,"at":"2026-10-27T13:10:11Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F1
  @context.capability.48
  Scenario: The id-suffixed spelling of an option on the same line exits 2 and the ledger is unchanged
    Given a repo with a change and a ledger, and a line that ran with the bare spelling
    When the same line runs with the 0.30 id-suffixed spelling of one option, such as the change
    Then it exits 2 with the INPUT_INVALID error and writes nothing, so the ledger and the working tree are as they were
    And the hint is the line with the bare spelling

  # canon: {"schema":1,"at":"2026-10-27T13:10:18Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F2
  @context.capability.49
  Scenario: Every removed id spelling is an unknown argument naming the bare spelling, in the space and equals forms and with its value missing
    Given every row of the removed-spellings table that is an id option, one command of its scope at a time
    When the command runs with the id-suffixed spelling and a value, with the spelling joined to its value by an equals sign, and with the spelling and no value
    Then each exits 2 with INPUT_INVALID, reason UNKNOWN_ARGUMENT, the field the pointer of the spelling typed, and expected lists the option that replaced it
    And the hint text shows the typed line with the bare spelling, and nothing is written

  # canon: {"schema":1,"at":"2026-10-27T13:10:30Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:edge
  @flow:canon-0-31-cli-ids.F2
  @context.capability.50
  Scenario: A token after -- or an option's value is never read as an old id spelling, and a command that never had it gets the ordinary error
    Given a command line that carries an id-suffixed spelling only after `--` or as the value of another option, and a command that never had that spelling
    When the lines run
    Then the first runs without a usage error about a removed spelling
    And the command that never had the spelling gets the ordinary unknown-argument error, naming the spelling as the field
    And `canon runs create --task add-login#1` runs to the command's own check (TASK_NOT_FOUND), the spelling 0.28 removed being valid again

  # canon: {"schema":1,"at":"2026-10-27T13:10:37Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F2
  @context.capability.51
  Scenario: A line with several old id spellings is refused once and its hint line runs as printed
    Given a line of one command that carries several id-suffixed spellings, one of them as `--name=value` and one that was moved to an operand in 0.28
    When it runs
    Then it is refused once, the field the pointer of the first spelling in the line
    And the hint text is the whole line with every id-suffixed spelling replaced, the 0.28 operand move included
    And running the hint line exactly as printed exits 0 and writes the records the first line meant

  # canon: {"schema":1,"at":"2026-10-27T13:10:51Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-31-cli-ids.F3
  @context.capability.52
  Scenario: An input document keyed by the bare option names writes what the flags write
    Given a leaf that takes --input and the same invocation spelled as flags
    When the document uses the camelCase of the bare option names, singular for a repeatable option, and the flags run on a second repo
    Then both write the same bytes once times, ULIDs and digests are masked
    And the report JSON and the stored record keep the keys they had in 0.30

  # canon: {"schema":1,"at":"2026-10-27T13:11:03Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F3
  @context.capability.53
  Scenario: A batch whose second element keeps an old Id key is refused naming that element's key, and writes nothing
    Given a JSON array for `canon scenarios create --input` whose second element names the scenario's subject with the key the id-suffixed option made
    When the batch runs
    Then it exits 2 with INPUT_INVALID and the field points at that element's key, as `/1/` and the key
    And expected lists the valid keys, `suggestions` names the key without Id, and the first element is not written either

  # canon: {"schema":1,"at":"2026-10-27T13:11:14Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F4
  @context.capability.54
  Scenario: With two spec roots a missing --project is refused in the new spelling
    Given a repo that configures two spec roots
    When `canon features create` runs without --project
    Then it exits 2 with SPEC_ROOT_REQUIRED and nothing is written
    And the message and the hint name the argument project

  # canon: {"schema":1,"at":"2026-10-27T13:11:30Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F4
  @context.capability.55
  Scenario: An unknown --project root and an unknown finding --review are refused naming the new options
    Given a repo with one spec root, and a committed change
    When `canon evidence add` names a root that is not configured with --project, and `canon findings create` names a review the ledger does not hold with --review
    Then the first exits 2 with SPEC_ROOT_NOT_FOUND, the field /project and a hint naming the argument project with the one configured root, as before the rename
    And the second is refused with the field /review, and neither writes anything

  # canon: {"schema":1,"at":"2026-10-27T13:12:22Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:edge
  @flow:canon-0-31-cli-ids.F4
  @context.capability.56
  Scenario: Every command line canon generates uses the bare spelling and parses against the spec
    Given the next steps turned into command lines by ATIP-0034 4, the error hints, the status suggestions, the gate violations' remedies, and the examples of the schema and the help
    When each command line is parsed against the spec
    Then it parses, and it contains no option that ends in -id
    And a placeholder or an ellipsis stays where it was

  # canon: {"schema":1,"at":"2026-10-27T13:14:10Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:happy
  @flow:canon-0-31-cli-ids.F5
  @context.capability.57
  Scenario: The schema shows no option ending in -id, and every command line in the skills and the website parses
    Given `canon schema <command> --json` for every command, the skills and the website's command pages
    When the options and every command line in the text are read
    Then no option ends in -id, and every command line parses against the spec

  # canon: {"schema":1,"at":"2026-10-27T13:14:41Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F5
  @context.capability.58
  Scenario: The one-name checker reports an -id option and a concept spelled two ways, and a skill that keeps the old spelling fails the parse check
    Given a command tree whose commands carry both --change and its id-suffixed spelling, and a skill text that still holds an id-suffixed actor option
    When the one-name checker runs over the tree, and the generated-command parse check runs over the skill
    Then the checker reports three problems: the two spellings of the concept and each option that ends in -id
    And the parse check fails on the skill line

  # canon: {"schema":1,"at":"2026-10-27T13:15:00Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:edge
  @flow:canon-0-31-cli-ids.F5
  @context.capability.59
  Scenario: The spec corpus names no id option spelling and canon format passes
    Given the spec corpus of this repo and the platformer example
    When every step is read for an option that ends in -id
    Then none is found, and canon format passes on both corpora

  # canon: {"schema":1,"at":"2026-10-27T13:16:15Z","actor":{"agent_id":"impl-031-ids","role":"implementer","session_id":"ids-2026-10-27"}}
  @subject:context-capability
  @case:failure
  @flow:canon-0-31-cli-ids.F5
  @context.capability.60
  Scenario: A rewritten scenario without a new review is reported by gate check as an unreviewed promotion
    Given a scenario with evidence and a review, whose step text is then rewritten
    When canon gate check runs before the scenario is reviewed again
    Then it reports an unreviewed-promotion for the scenario and exits 1
    And after new evidence and a review from another session it is clean
