Feature: ingest plans
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}

  @subject:ingest-pipelines
  @case:happy
  @ingest.plans.01
  Scenario: The planning dialects canon can import are a closed registered set
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given the registered plan dialects
    When the registry is enumerated
    Then it holds exactly one entry, superpowers
    And that is the whole set a configuration may name

  @subject:ingest-pipelines
  @case:happy
  @ingest.plans.02
  Scenario: A one-shot dialect and source override imports a corpus the configuration never named
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a change directory holding a proposal and a task list with one done and one open row
    When plans are imported naming the dialect and the source
    Then one change record and one task record per row are persisted
    And the given source is imported even though the configuration named no source at all

  @subject:ingest-pipelines
  @case:happy
  @ingest.plans.03
  Scenario: A second dialect imports end to end through the same one-shot override
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a plan document in a second dialect carrying one completed task and one unfinished task
    When it is imported
    Then querying changes returns that change with its own id and summary, in progress
    And querying tasks returns the completed one as done and the unfinished one as open

  @subject:ingest-pipelines
  @case:failure
  @ingest.plans.04
  Scenario: An unregistered dialect id is refused by name, never scanned as zero sources
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a configuration naming a dialect that is not registered
    When plans are imported
    Then the command fails
    And the error names the unknown id and lists the ids that are registered

  @subject:ingest-pipelines
  @case:failure
  @ingest.plans.05
  Scenario: A one-shot import needs both halves of the override or none
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a repository with no plan sources configured
    When a dialect is given with no source to read it from
    Then the command fails
    And the error says the two are given together, so a half-specified override never falls back to a guessed root

  @subject:ingest-pipelines
  @case:edge
  @ingest.plans.06
  Scenario: Re-importing an unchanged plan writes nothing
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a plan source imported once, whose cursor advanced
    When plans are imported again with the source unchanged
    Then zero changes and zero tasks are written and the source reports itself skipped
    And rewriting the source with byte-identical content still skips it, because the gate reads the bytes and not the modification time

  @subject:ingest-pipelines
  @case:happy
  @ingest.plans.07
  Scenario: Ticking a checkbox in the source appends the refreshed task records
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a plan source already imported with every task open
    When one checkbox is flipped and plans are imported again
    Then the source is not reported skipped
    And the refreshed task records are appended rather than dropped
    And the cursor advances past the new content

  @subject:ingest-pipelines
  @case:edge
  @ingest.plans.08
  Scenario: Two sources claiming one change id resolve to the first configured, not to two histories
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given two configured sources that each define a change under the same id
    When plans are imported
    Then exactly one change record lands, carrying the first-configured source's content
    And only the first source's tasks are imported
    And the collision is counted against the second source, never against the first

  @subject:ingest-pipelines
  @case:edge
  @ingest.plans.09
  Scenario: A repository that imports no plans says so and exits clean
  # canon: {"schema":1,"at":"2026-08-06T07:00:00.000000Z","actor":{"agent_id":"canon"}}
    Given a configuration with no plans section at all
    When plans are imported
    Then the command succeeds and its summary totals are zero changes, zero tasks, zero skipped
    And it reports zero sources, never a hardcoded default root

  # canon: {"schema":1,"at":"2026-10-10T18:33:15Z","actor":{"agent_id":"canon"}}
  @subject:ingest-pipelines
  @case:edge
  @ingest.plans.10
  Scenario: A plan source at the repository root reads only the plan docs
    Given a superpowers source rooted at the repository root beside a large node_modules tree that holds plan-named files
    When plans are imported, a file under node_modules is edited, added or made unreadable, and plans are imported again
    Then the cursor records only the plan docs and the second import reports the source skipped unchanged
    And an edit to a plan doc still re-imports the source

  # canon: {"schema":1,"at":"2026-10-12T12:00:00Z","actor":{"agent_id":"017-p2-impl"}}
  @subject:ingest-pipelines
  @case:happy
  @ingest.plans.11
  Scenario: Canon's own changes are read first with no plans entry
    Given a .canon/changes dir holding a change and a pointer brief whose brief.md carries a "Source:" line, beside a configured superpowers source holding the same change id and the pointed-at plan doc
    When plans are imported
    Then canon's own source is read first and owns the shared change id, which is counted as a duplicate against the superpowers source
    And the pointer brief is not a change, so the pointed-at change is imported from the superpowers source
    And canon's records carry the canon-plan-import-canon actor and the external ones the superpowers dialect's

  # canon: {"schema":1,"at":"2026-10-12T12:00:00Z","actor":{"agent_id":"017-p2-impl"}}
  @subject:ingest-pipelines
  @case:failure
  @ingest.plans.12
  Scenario: A plans source naming canon's own source is refused
    Given a canon.yaml whose plans sources name the canon dialect
    When plans are imported
    Then the command fails naming .canon/changes
    And nothing is imported

  # canon: {"schema":1,"at":"2026-10-27T12:05:05Z","actor":{"agent_id":"impl-031-bf","role":"implementer","session_id":"bf-2026-10-27"}}
  @subject:ingest-pipelines
  @case:edge
  @flow:canon-0-31-brief-format.F1
  @ingest.plans.13
  Scenario: The plan import's Intent summary is the first paragraph of the Intent section of a new-format brief
    Given a new-format brief with a multi-line Intent paragraph and one with an empty Intent section
    When canon ingest-plans imports them
    Then the summary is the first paragraph with whitespace normalized, and an empty Intent gives an empty summary

  # canon: {"schema":1,"at":"2026-10-26T19:30:00Z","actor":{"agent_id":"impl-030-rl","role":"implementer","session_id":"rl-fix-2026-10-26"}}
  @subject:ingest-pipelines
  @case:happy
  @flow:canon-0-30-record-links.F5
  @ingest.plans.14
  Scenario: The other commands that write progress records print the progress store location too
    Given a repo with the progress database `.canon/progress.db`
    When canon ingest-plans imports a change, whose tasks it writes to the progress database, runs create writes a run there, ingest-records runs, and canon subjects create writes a subject
    Then the text outputs of ingest-plans and runs create name the progress store path, and the --json document of ingest-plans carries it as `progressStore`
    And ingest-records, which writes no progress record, names no progress store
    And subjects create, whose record is a ledger file, names no progress store, in its text or in its --json `meta`

  # canon: {"schema":1,"at":"2026-12-27T17:21:47Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:ingest-pipelines
  @case:happy
  @flow:canon-0-69-brief-reading.F1
  @ingest.plans.15
  Scenario: A brief whose Source line is a sentence is ingested and adopted
    Given a brief whose Source line is a sentence
    When canon ingest-plans runs, then canon subjects adopt for its change
    Then the change has a record, the brief is not named as left to an external plan and the adoption succeeds

  # canon: {"schema":1,"at":"2026-12-27T17:21:48Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:ingest-pipelines
  @case:happy
  @flow:canon-0-69-brief-reading.F2
  @ingest.plans.16
  Scenario: A brief that points at a plan is left to it and named on every pass
    Given a brief whose Source line is the path of a plan that is there
    When canon ingest-plans runs twice, the second time over an unchanged source
    Then neither pass records the change and both name the brief and the plan in leftToExternalPlans, as the text answer does
    And the refused adoption names the plan and plans.sources, and once the plan folder is a source the change is imported and adopted

  # canon: {"schema":1,"at":"2026-12-27T17:21:49Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:ingest-pipelines
  @case:failure
  @flow:canon-0-69-brief-reading.F2
  @ingest.plans.17
  Scenario: A pointer to a missing plan is named, and the refused adoption says how on
    Given a brief whose Source line is the path of a .md file that is not there
    When canon ingest-plans and then canon subjects adopt run
    Then no change of canon's own is recorded and the brief is named with planExists false
    And the adoption is refused naming the path, and after the Source line is written as a sentence the change is imported and adopted

  # canon: {"schema":1,"at":"2026-12-27T17:21:50Z","actor":{"agent_id":"BriefReading","role":"planner"}}
  @subject:ingest-pipelines
  @case:failure
  @flow:canon-0-69-brief-reading.F1
  @ingest.plans.18
  Scenario: An adoption before the import is refused with a step that works
    Given a brief whose Source line is a sentence and that was not imported yet
    When canon subjects adopt runs for its change
    Then it is refused with CHANGE_NOT_FOUND naming canon ingest-plans
    And after canon ingest-plans the adoption succeeds
