---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "detail"
    reason: "the fixes are to named functions and record fields; the citations are the contract"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "the acceptance names the record fields and command output the scenarios assert"
---
# 0.60.1 migrate fixes: two-stage preview, real preservation event time, whole skills comment rewrite

Source: monotide-haus/canon#314 (the preview shows only the scaffold stage), monotide-haus/canon#316 (preservation events carry a fabricated 2026-01-01 time), monotide-haus/canon#317 (the skills comment is rewritten half-way). Found while 15 repositories move to 0.60.0 (guillotine #1000): rhodeve/lots#582, rhodeve/agent-governance#356, KantoRegion/oshiz-qa#719, KantoRegion/effectrum#125. Base `f44d5b196`: `crates/canon-cli/src/migrate.rs`, `crates/canon-cli/src/migrate_058b.rs`, `crates/canon-cli/src/scaffold_comments.rs`.

## Intent

Every repository on canon 0.58.0 or earlier has to run `canon migrate` before canon 0.60.0 reads it, and three defects of that command showed up in the first migrations.

First, a repository that also needs scaffold steps (canon.yaml comments, `.gitignore` lines, the `AGENTS.md` block) is migrated in two runs, but the first preview lists only the scaffold steps and says nothing of the ledger stage. The owner of rhodeve/lots committed that plan, found `.canon/format` still missing and every command still refused with `MIGRATION_REQUIRED`, and learned of the second stage only by running the preview again.

Second, the two `preservation_event` records the ledger stage writes (a fixity check and the migration) carry an `at` that canon makes up: 2026-01-01T00:00:00Z plus the plan digest modulo one day. rhodeve/agent-governance migrated on 2026-12-20 and its records say 2026-01-01T17:11:51Z. These are audit records; the time of the event is their point.

Third, the two-line comment above `skills:` in canon.yaml is rewritten as two independent rows. When an owner edited the first line by hand, the first row does not match and the second still does, and the comment ends up saying "follow this list;" twice (rhodeve/agent-governance canon.yaml line 28).

## Desired outcome

==**An owner who runs `canon migrate` learns from the first preview how many runs it takes, the migration's audit records carry the time it ran, and canon.yaml comments are rewritten whole or not at all.**==

- The preview of a run that has scaffold steps and an unmigrated ledger says it is stage 1 of 2 and that the ledger stage follows once it is committed; the commit of that stage says the same and puts `canon migrate` in `meta.next`.
- The `fixity check` and `migration` preservation events carry the wall-clock time of the run that committed them. Their idempotency keys stay derived from the plan digest, so a rerun after a commit still writes nothing.
- The skills comment is one row of two lines: a file with the known two-line spelling of a release gets the current two lines, and a file with either line edited by hand keeps both lines as they are.

## User flow

1. F1 An owner runs `canon migrate --json` in a repository that needs both scaffold steps and the 0.58b ledger stage → the preview lists the scaffold steps, a step line saying this is stage 1 of 2 and naming the unmigrated item, and `meta.next` that names the commit of this plan; after `canon migrate --commit --plan-digest <d1>`, the report says the ledger stage is next and `meta.next` is `canon migrate`; the second preview shows the 0.58b plan, and its commit writes `.canon/format` = `0.58`. A repository with only one stage to do gets no stage line.
2. F2 An owner commits the 0.58b ledger stage → the two preservation events in `.canon/ledger/kind=preservation_event/` carry an `at` within the run's start and end time; running `canon migrate` again reports nothing to migrate and writes nothing.
3. F3 An owner migrates a repository whose canon.yaml holds the skills comment → the 0.49–0.52.1, 0.38–0.48.1 or 0.17–0.37.0 two-line spelling becomes the current two lines; a comment with its first or second line edited by hand is left byte-identical, and the preview lists no rewrite for it.

## Step detail

### F1 Two-stage preview

In `crate::migrate::run`, when `has_pre_058b_work` is true, ask `crate::migrate_058b::find_unmigrated_item` whether the ledger stage will be needed after this plan. When it returns an item, the preview adds one step line, "canon migrate: stage 1 of 2; after this plan is committed, run `canon migrate` again for the 0.58b ledger stage (<item>)", and the committed run adds "canon migrate: stage 1 of 2 committed; run `canon migrate` again for the 0.58b ledger stage" and sets `meta.next` to `canon migrate`. The plan digest does not change: the line is output, not part of the plan. When `find_unmigrated_item` fails to read, the preview keeps its current behaviour and the error surfaces in the second run, as it does today.

### F2 Preservation event time

`deterministic_timestamp_from_digest` goes. `build_plan` stamps both events with `Utc::now()`, taken once per run, after it has computed the plan digest, so the digest does not depend on the time; a preview builds the events and discards them, and the commit writes the ones its own run built. The idempotency keys (`fixity:<plan digest>`, `migration:<plan digest>`) and the operation ids derived from the plan digest stay. A journal resumed after a crash writes the bytes its persisted plan holds, so a resumed run keeps the time of the run that planned it. Existing tests that compare two migrations byte for byte compare everything except the two events' `at` and the record digests and file names that depend on it.

### F3 Whole skills comment

In `crate::scaffold_comments::ROWS`, the two rows for the skills comment (current first line "(`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`", current second line "follow this list; `canon skills-install --harness <name>` …") become one row whose `current` holds both lines and whose `old` holds the three two-line spellings releases wrote: 0.17.0–0.37.0, 0.38.0–0.48.1 and 0.49.0–0.52.1, each read from that release's `canon init`. A first or second line on its own no longer matches any row.

## Acceptance

- F1 Scenario: a repository with a pre-0.53 skills comment and pre-0.58b ledger records previews stage 1 with the stage line and the item; after its commit the report says the ledger stage is next and `meta.next` is `canon migrate`; the second preview lists the 0.58b plan; after its commit `.canon/format` reads `0.58`.
- F1 Scenario (failure path): a repository whose ledger is already 0.58b but whose canon.yaml has an old comment previews no stage line, and a repository with only the ledger stage to do previews the 0.58b plan with no stage line.
- F2 Scenario: committing the ledger stage writes two preservation events whose `at` lies between the times taken before and after the command, and a second `canon migrate --json` reports nothing to migrate with no file written.
- F2 Scenario (failure path): a ledger stage stopped after its journal was written and resumed with `canon migrate --commit --plan-digest <d>` writes events whose `at` is the one the journal recorded, not the resume time.
- F3 Scenario: each of the three released two-line spellings becomes the current two lines, every other byte of canon.yaml unchanged.
- F3 Scenario (failure path): the agent-governance comment (first line edited by hand, second line the 0.49–0.52.1 spelling) and a comment with only its second line edited are both left byte-identical, and the preview lists no rewrite of those lines.

## Questions and assumptions

1. Assumption: repositories already migrated keep the made-up `at` on their two events. canon does not rewrite records it wrote; a correction would be a new record kind or a new event, which is out of scope here. The release note says which repositories carry it.
2. Assumption: the release is 0.60.1, a patch: no record schema, command, option or exit code changes. The stage line is a new output line and `meta.next` value on an existing command.

## Out of scope

- Merging the two stages into one plan. The ledger stage reads what the scaffold stage writes, and the digest of a plan has to cover what it reads.
- Rewriting the `at` of events already in repositories (assumption 1).
- monotide-haus/canon#313 (`GitCall` drops `GIT_ALTERNATE_OBJECT_DIRECTORIES`).
