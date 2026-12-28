Feature: authoring init
  # canon: {"schema":1,"at":"2026-10-10T15:34:47Z","actor":{"agent_id":"canon"}}

  # canon: {"schema":1,"at":"2026-10-10T15:34:47Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.01
  Scenario: A fresh init writes the config, a starter policy, the AGENTS.md block and commented plans examples
    Given an empty directory
    When canon init runs in it
    Then canon.yaml's plans section configures no source and shows a commented superpowers example naming .canon/changes as canon's own changes dir
    And .canon/policy.yaml turns spec_coverage on with require_evidence, require_cases [failure] and require_review
    And the policy says a human approves it, and so does the init output
    And AGENTS.md holds the canon block, which points at canon status

  # canon: {"schema":1,"at":"2026-10-10T15:34:47Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.02
  Scenario: The AGENTS.md block is appended to an existing file without touching its text
    Given an AGENTS.md with the project's own text and no canon block
    When canon init runs
    Then the original text is kept byte for byte
    And the canon block is appended after a blank line, between its markers

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.03
  Scenario: A rerun keeps canon.yaml and the policy and refreshes only the AGENTS.md block
    Given a repo with canon.yaml, a hand-written policy and an AGENTS.md whose canon block is stale
    When canon init runs again
    Then it exits 0 and says canon.yaml is left unchanged
    And canon.yaml and the policy are byte-identical
    And only the text between the canon markers is replaced
    And a further rerun reports the block current and changes no byte

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.04
  Scenario: An AGENTS.md whose canon block has no end marker is refused and nothing is written
    Given an AGENTS.md with a canon begin marker and no end marker after it
    When canon init runs
    Then it exits 2 naming the missing end marker
    And neither canon.yaml nor any other file is written
    And AGENTS.md is byte-identical

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.05
  Scenario: A rerun with nothing to refresh leaves canon.yaml alone and reports unchanged
    Given a repo that already has canon.yaml
    When canon init runs with --no-agents-md
    Then there is nothing left to refresh, so it exits 0 and, with --json, reports data.unchanged
    And canon.yaml is byte-identical and no AGENTS.md is written

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.06
  Scenario: The starter policy loads clean and holds an unevidenced scenario to account
    Given the starter policy that canon init writes
    When the gate's policy loader resolves it
    Then it reports zero diagnostics, the unknown-key check included
    And on a fresh init, with nothing to examine, the gate exits 1 as unverifiable and reports no violation
    And once an unevidenced scenario is indexed the gate is red naming it, with no coverage-off advisory

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.07
  Scenario: The opt-out flags skip the AGENTS.md block and the starter policy
    Given an empty directory
    When canon init runs with --no-agents-md and --no-policy
    Then canon.yaml is written
    And neither AGENTS.md nor .canon/policy.yaml exists

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.08
  Scenario: An existing policy is never overwritten
    Given a fresh directory that already has a .canon/policy.yaml
    When canon init runs
    Then the policy is byte-identical and the output says it was left unchanged

  # canon: {"schema":1,"at":"2026-10-10T15:34:48Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.09
  Scenario: Plan import is clean on a fresh init
    Given a fresh canon init with other top-level directories present
    When canon ingest-plans runs
    Then it exits 0 with no source read and nothing imported

  # canon: {"schema":1,"at":"2026-10-10T15:51:40Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.10
  Scenario: A duplicate or unmatched AGENTS.md marker is refused and nothing changes
    Given an AGENTS.md with two canon begin marker lines and one end marker line
    When canon init runs, in a fresh repo or as a rerun
    Then it exits 2 naming how many begin and end markers it found
    And AGENTS.md, canon.yaml and .canon are exactly as they were

  # canon: {"schema":1,"at":"2026-10-10T15:51:40Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.11
  Scenario: Markers inside a code fence are text, not the canon block
    Given an AGENTS.md whose only canon markers sit inside a fenced code block
    When canon init runs
    Then the fenced sample is kept byte for byte and the canon block is appended after it
    And a rerun finds the block current and changes no byte

  # canon: {"schema":1,"at":"2026-10-10T19:28:02Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.80
  Scenario: Init names the command that approves its starter policy
    Given an empty repository
    When canon init writes the starter policy
    Then its output says a human approves the policy with `canon policy approve --approver <who>`
    And the starter policy file says a human approves it

  # canon: {"schema":1,"at":"2026-10-11T14:43:35Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.30
  Scenario: Default init writes the strict starter policy under a level line
    Given an empty repository
    When canon init runs without a policy level
    Then .canon/policy.yaml opens with the line "# canon policy level: strict"
    And every byte after that line is the starter policy canon 0.15 wrote: evidence, a failure case per surface and independent review
    And canon status reports the level as strict

  # canon: {"schema":1,"at":"2026-10-11T14:43:36Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.31
  Scenario: A light starter policy requires evidence only
    Given an empty repository
    When canon init runs with the light policy level
    Then .canon/policy.yaml opens with the light level line and requires evidence on every scenario
    And the failure-case and review requirements are present only as commented lines, and the policy names canon policy approve for a human's approval of the edit
    And the gate does not ask a golden-path-only surface for a failure case
    And canon status reports the level as light

  # canon: {"schema":1,"at":"2026-10-11T14:43:36Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.32
  Scenario: A standard starter policy adds a failure case per surface
    Given an empty repository
    When canon init runs with the standard policy level
    Then .canon/policy.yaml opens with the standard level line and requires evidence and a failure case per feature surface
    And the review requirement is present only as commented lines under a `# strict:` line
    And canon status reports the level as standard

  # canon: {"schema":1,"at":"2026-10-11T14:43:36Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.33
  Scenario: An unknown policy level is refused and nothing is written
    Given an empty repository
    When canon init runs with a policy level that is not light, standard or strict
    Then it exits 2 naming the accepted levels
    And it writes no canon.yaml and no .canon directory

  # canon: {"schema":1,"at":"2026-10-11T14:43:36Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.34
  Scenario: A policy level together with no-policy is refused
    Given an empty repository
    When canon init runs with a policy level and the no-policy flag together
    Then it exits 2 naming --no-policy
    And it writes no canon.yaml and no .canon directory

  # canon: {"schema":1,"at":"2026-10-11T15:01:54Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.70
  Scenario: A fresh init followed by a query leaves git status clean
    Given a git repository freshly initialized with canon init and committed
    When a query reads the ledger and appends to the access audit log
    Then the init gitignore covers .canon/audit/
    And git status reports nothing untracked

  # canon: {"schema":1,"at":"2026-10-11T15:01:54Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.71
  Scenario: The scenario index a writer rebuilds stays out of git
    Given a repository initialized with canon init whose feature file is committed
    When a writing command rebuilds the stale scenario index
    Then the init gitignore covers .canon/ledger/kind=scenario/
    And git status reports nothing untracked

  # canon: {"schema":1,"at":"2026-10-11T15:45:13Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.72
  Scenario: The scenario index lock stays out of git
    Given a repository initialized with canon init whose feature file is committed
    When a writing command refreshes the stale scenario index and takes the index lock
    Then the init gitignore covers .canon/scenario-index.lock
    And git status reports nothing untracked

  # canon: {"schema":1,"at":"2026-10-12T10:34:27Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.81
  Scenario: A fresh repo authors, indexes and gates its scenarios under .canon/specs
    Given a repository initialized with canon init
    Then its canon.yaml names the spec root .canon/specs
    When canon scenarios create writes a scenario for an area and surface
    Then the file is .canon/specs/kind=feature/area=<area>/<surface>.feature and canon format finds it clean
    And canon gate check grades it from the specs without writing an index record, failing until the scenario is evidenced, the evidence write indexes it, and the next canon gate check is clean

  # canon: {"schema":1,"at":"2026-10-12T10:34:27Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.82
  Scenario: The .canon/specs corpus is never ignored by git
    Given a repository initialized with canon init with a scenario written under .canon/specs
    When git is asked whether the feature file is ignored
    Then neither the gitignore canon init writes nor canon's own gitignore ignores it
    And git status lists it as untracked, ready to commit

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.90
  Scenario: Without a terminal init installs the skill for the detected harnesses only
    Given an empty repository holding an .omp directory and an .agents directory, and a skill source
    When canon init runs with no terminal and neither --harness nor --no-harness
    Then it installs the canon skill for omp only and says where
    And canon.yaml ends with `skills: { providers: [omp] }` and the install lock records omp only
    And canon init-check passes the skills section and canon skills-doctor reports providers omp and healthy

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.91
  Scenario: --harness codex answers without a prompt and installs only the agents projection
    Given an empty repository holding a .claude directory, and a skill source
    When canon init runs with --harness codex
    Then only .agents/skills/canon is projected and nothing is written under .claude or .codex
    And canon.yaml records `providers: [codex]`, and the policy and AGENTS.md are written as before
    And a rerun with --harness claude exits 0 and projects nothing more

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.92
  Scenario: A repository with no harness directory gets no skill and is told how to choose
    Given an empty repository with no .claude, .codex, .omp or .pi directory
    When canon init runs with no terminal and neither --harness nor --no-harness
    Then it exits 0, installs nothing and writes no install lock
    And its output names `canon skills-install --no-harness`
    And canon.yaml carries the skills section only as a commented example, which init --check reports as not configured

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.93
  Scenario: An explicit empty harness choice is recorded
    Given an empty repository holding a .claude directory
    When canon init runs with --no-harness, and with an empty --harness
    Then canon.yaml records `providers: []` and nothing is installed for --no-harness, and the empty --harness is refused with exit 2 and writes nothing (`canon-0-38-provider-option`: a name is one of the four)
    And canon skills-check exits 0 reporting no providers

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.94
  Scenario: An unknown harness in --harness is refused before anything is written
    Given an empty repository
    When canon init runs with --harness naming a harness canon does not know
    Then it exits 2 with INPUT_INVALID at /harness and the four accepted names as `expected` (the `possibleValues` of the option, `canon-0-38-provider-option`), and the value is the `received` of the envelope
    And the repository is still empty

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.95
  Scenario: A missing skill source override keeps the recorded choice and names the install to run
    Given an empty repository holding a .pi directory, and CANON_SKILLS_SOURCE naming a directory that does not exist
    When canon init runs with no terminal and neither --harness nor --no-harness
    Then it records `providers: [pi]` in canon.yaml, installs nothing and exits 1 with INIT_INCOMPLETE whose reason is SKILLS_SOURCE_NOT_FOUND
    And canon skills-install, run without the override, projects pi from canon.yaml with the stub the binary carries

  # canon: {"schema":1,"at":"2026-10-12T10:31:30Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:happy
  @authoring.init.96
  Scenario: On a terminal init asks nothing and takes the detected harnesses, as it does off one
    Given detected .claude and .omp directories, neither --harness nor --no-harness, and canon run with a terminal on stdin and stderr
    When init runs
    Then it waits for no answer and succeeds
    And it installs the canon skill for claude and omp and records them as skills.providers

  # canon: {"schema":1,"at":"2026-10-12T11:44:52Z","actor":{"agent_id":"canon"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.97
  Scenario: Init re-run on an existing repo adds the canon gitignore lines it lacks
    Given a repo whose canon.yaml exists and whose gitignore lacks canon lines added since it was set up
    When canon init runs again
    Then it adds each missing canon gitignore line once, and keeps the existing gitignore lines and canon.yaml byte-identical
    And with --no-agents-md it only adds the lines, and with none missing that run exits 0

  # canon: {"schema":1,"at":"2026-10-21T16:35:52Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.98
  Scenario: The derived directories dashboard and report write stay out of git in a freshly initialized repo
    Given a git repository freshly initialized with canon init and committed
    When canon dashboard writes its snapshot, and report and learn write their default directories
    Then the init gitignore covers .canon/dashboard-snapshot/ and .canon/learn/
    And git status reports nothing untracked

  # canon: {"schema":1,"at":"2026-10-21T16:36:00Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:failure
  @authoring.init.99
  Scenario: init-check warns about a missing managed gitignore line and names the fix
    Given a repo whose gitignore lacks one of the lines canon init manages
    When init-check runs
    Then it prints a [WARN] gitignore line naming the missing entries and the fix, canon migrate
    And it exits 0, because a missing ignore line is not a config failure
    And a repo that is neither a git checkout nor has a gitignore draws no such line

  # canon: {"schema":1,"at":"2026-10-21T17:24:48Z","actor":{"agent_id":"canon-impl-026"}}
  @subject:authoring-scaffold
  @case:edge
  @authoring.init.100
  Scenario: A scenario edit and an index refresh leave only the edited feature in git status
    Given a git repository freshly initialized with canon init, with a committed feature file holding one scenario
    When canon inventory sync indexes the scenario, the scenario is edited, and canon inventory sync runs again
    Then the init gitignore covers .canon/archive/kind=scenario/, where the superseded index version went, which no reader needs from git
    And git status reports only the edited feature file

  # canon: {"schema":1,"at":"2026-10-26T18:13:24Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-30-record-links.F5
  @authoring.init.101
  Scenario: init --check shows the storage mode and where the progress database is
    Given a canon.yaml with the storage block of canon init and the progress database `.canon/progress.db`
    When canon init-check is run
    Then a `storage` line names the mode and the attachments, and a `progress-store` line names `.canon/progress.db`
    And --json carries the same lines in `sections`

  # canon: {"schema":1,"at":"2026-10-26T18:13:26Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-2026-10-26"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-30-record-links.F5
  @authoring.init.102
  Scenario: init --check fails a progress database it cannot open
    Given a repo whose `.canon/progress.db` exists but is not a database, and another where a directory stands at that path
    When canon init-check is run on each
    Then each fails `progress-store` and exits 1

  # canon: {"schema":1,"at":"2026-12-01T14:30:00Z","actor":{"agent_id":"Impl47Storage","role":"implementer"}}
  @subject:authoring-scaffold
  @case:happy
  @flow:canon-0-47-storage-local-mode.F9
  @authoring.init.103
  Scenario: The canon block of AGENTS.md names the delegated approval, from init and from migrate
    Given an empty repo, and an AGENTS.md whose canon block is an older one
    When canon init is run, and canon migrate --commit is run on the older file
    Then the block between the markers holds canon briefs approve, --delegated, canon reviews brief, delegation: and blocker in both

  # canon: {"schema":1,"at":"2026-12-01T14:30:00Z","actor":{"agent_id":"Impl47Storage","role":"implementer"}}
  @subject:authoring-scaffold
  @case:failure
  @flow:canon-0-47-storage-local-mode.F9
  @authoring.init.104
  Scenario: Only the marked block is rewritten and a file without markers gets no block from migrate
    Given an AGENTS.md without canon markers, and one with the markers between the owner text
    When canon migrate is previewed on the first and canon init is run on the second
    Then the first file stays as it was
    And the lines outside the markers stay byte for byte in the second

  # canon: {"schema":1,"at":"2026-12-27T07:11:20Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-68-move-gaps.F3
  @authoring.init.105
  Scenario: The block init writes is as Markdown formatters leave it
    Given a repository with no canon block in AGENTS.md, or with the block of an earlier canon
    When canon init writes the block
    Then a blank line stands after the begin marker, where Prettier and oxfmt put one
    And a second init changes nothing

  # canon: {"schema":1,"at":"2026-12-27T07:11:21Z","actor":{"agent_id":"gaps-planner-068","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-68-move-gaps.F3
  @authoring.init.106
  Scenario: Rewriting an old block leaves every byte outside it
    Given an AGENTS.md with text before and after an old canon block
    When canon init rewrites the block
    Then every byte outside the markers stays

  # canon: {"schema":1,"at":"2026-12-28T03:26:22Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:happy
  @flow:canon-0-70-moved-checkout.F1
  @authoring.init.107
  Scenario: What an old checkout left stops no command once the records are on a server
    Given a checkout whose canon.yaml points at a canon server and that still holds, one at a time, a record file named by canon 0.29, a relay file of before format 0.58, an evidence file of canon 0.62, the progress database of canon 0.50 and a format no canon knows
    When canon init, canon skills-check and canon init-check run
    Then each exits 0 and the file is as it was

  # canon: {"schema":1,"at":"2026-12-28T03:26:22Z","actor":{"agent_id":"canon-owner","role":"planner"}}
  @subject:remote-mode
  @case:failure
  @flow:canon-0-70-moved-checkout.F2
  @authoring.init.108
  Scenario: A checkout that holds its records is still told to migrate, also when only the environment names a server
    Given a checkout with a local canon.yaml and a relay file of before format 0.58 or an evidence file of canon 0.62
    When canon init runs, with and without CANON_SERVER and CANON_REPOSITORY
    Then each exits 2 with MIGRATION_REQUIRED and AGENTS.md is not written
