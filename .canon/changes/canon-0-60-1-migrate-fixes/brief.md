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

- The preview of a run that has earlier-format steps to do while `.canon/format` does not read `0.58` says that a second run follows once it is committed, for the ledger; the successful commit of that run says the same and puts `canon migrate` in `meta.next`.
- The `fixity check` and `migration` preservation events carry the wall-clock time of the run that built the committed plan. Their idempotency keys stay derived from the plan digest.
- The skills comment is one row of two lines: a file with the known two-line spelling of a release gets the current two lines, and a file with either line edited by hand keeps both lines as they are.

## User flow

1. F1 An owner runs `canon migrate --json` in a repository that needs earlier-format steps and has no `.canon/format` reading `0.58` → the preview lists those steps and one step line saying a second `canon migrate` follows for the ledger once this plan is committed; after `canon migrate --commit --plan-digest <d1>` succeeds, the report says the same and `meta.next` is `canon migrate`; the second preview shows the 0.58b plan (or reports nothing to migrate when the ledger needs nothing), and its commit writes `.canon/format` = `0.58`. The same holds in remote mode, where the first run moves the progress database. A run with no earlier-format step, or in a repository whose `.canon/format` already reads `0.58`, gets no such line.
2. F2 An owner commits the 0.58b ledger stage → the two preservation events in `.canon/ledger/kind=preservation_event/` carry an `at` within the run's start and end time; running `canon migrate` again reports nothing to migrate and writes nothing.
3. F3 An owner migrates a repository whose canon.yaml holds the skills comment → the 0.49–0.52.2, 0.38–0.48.1 or 0.17–0.37.0 two-line spelling becomes the current two lines; a comment with its first or second line edited by hand is left byte-identical, and the preview lists no rewrite for it.

## Step detail

### F1 Two-stage preview

The condition is read once, before the plan: `crate::migrate::run` has earlier-format work (`has_pre_058b_work`, or in remote mode a progress-database move) and `crate::migrate_058b::read_format_marker` (the copy root's marker in remote mode) does not read `0.58`. The marker is used and not `find_unmigrated_item`, because the earlier steps move and rename the very files that function would scan; the line therefore says a second run follows, and the second run is the one that says whether the ledger needs anything. In a preview the line goes into `steps`: "canon migrate: after this plan is committed, run `canon migrate` again; it migrates the ledger to format 0.58 when it needs it". A commit that finishes adds the same line to the report the success path prints (the envelope `rebuild_index` emits in local mode, `run_remote`'s in remote mode) and sets `meta.next` to `canon migrate`; an exit with `MIGRATION_INCOMPLETE` or any refusal carries neither. The text output prints the same line. The plan digest does not change: the line is output, not part of the plan.

### F2 Preservation event time

`deterministic_timestamp_from_digest` goes, and the comments that call the events deterministic are corrected. `build_plan` stamps both events with `Utc::now()`, taken once per run, after it has computed the plan digest, so the digest does not depend on the time; a preview builds the events and discards them, and the commit writes the ones its own run built. The idempotency keys (`fixity:<plan digest>`, `migration:<plan digest>`) and the operation ids derived from the plan digest stay. `execute_plan` saves the plan's write bytes, the events included, to `.canon/migrate/plan.json` before it writes anything, and a resumed run writes those bytes without building the plan again, so a resumed run keeps the time of the run that planned it. A rerun after a finished commit writes nothing because `find_unmigrated_item` finds nothing left, as before.

### F3 Whole skills comment

In `crate::scaffold_comments::ROWS`, the two rows for the skills comment (current first line "(`[]` for none). `canon skills-install`, `canon skills-check` and `canon skills-doctor`", current second line "follow this list; `canon skills-install --harness <name>` …") become one row whose `current` holds both lines and whose `old` holds the three two-line spellings releases wrote: 0.17.0–0.37.0, 0.38.0–0.48.1 and 0.49.0–0.52.2, each read from that release's `canon init`. A first or second line on its own no longer matches any row.

## Acceptance

- F1 Scenario: a repository with a pre-0.53 skills comment and pre-0.58b ledger records previews the earlier-format steps with the second-run line, in JSON `steps` and in the text output; after a commit that finishes, the report carries the line and `meta.next` is `canon migrate`; the second preview lists the 0.58b plan; after its commit `.canon/format` reads `0.58`. In remote mode, a run that moves the progress database previews and reports the same line.
- F1 Scenario (failure path): a repository whose `.canon/format` already reads `0.58` but whose canon.yaml has an old comment previews no second-run line; a repository with only the ledger stage to do previews the 0.58b plan with no second-run line; a stage-1 commit refused with `PLAN_STALE`, or stopped with `MIGRATION_INCOMPLETE`, has no second-run line in its report, and its `meta.next` is the one 0.60.0 gives today (for `PLAN_STALE`, `migrate` with the reason to plan it again; for `MIGRATION_INCOMPLETE`, what `incomplete::read_status` names), never the second-run reason.
- F2 Scenario: committing the ledger stage writes two preservation events whose `at` lies between the times taken before and after the command, and a second `canon migrate --json` reports nothing to migrate with no file written.
- F2 Scenario (failure path): a ledger stage stopped after `.canon/migrate/plan.json` and its journal were written (the `CANON_TEST_FAIL_MIGRATE_AT` hook) and resumed with `canon migrate --commit --plan-digest <d>` writes events whose `at` is the one in the persisted plan, earlier than the resume.
- F3 Scenario: each of the three released two-line spellings becomes the current two lines, every other byte of canon.yaml unchanged.
- F3 Scenario (failure path): the agent-governance comment (first line edited by hand, second line the 0.49–0.52.2 spelling) and a comment with only its second line edited are both left byte-identical, and the preview lists no rewrite of those lines.

## Questions and assumptions

1. Assumption: repositories already migrated keep the made-up `at` on their two events, and repositories whose skills comment 0.60.0 already garbled (rhodeve/agent-governance canon.yaml line 28) keep it. canon does not rewrite records it wrote, and the garbled comment is a hand edit away; the release note names both and says to fix that canon.yaml line by hand.
2. Assumption: the release is 0.60.1, a patch: no record schema, command, option or exit code changes. The second-run line is a new output line and `meta.next` value on an existing command.
3. Assumption: the events' time is when the committing run built its plan, moments before it writes; the migration event therefore predates the writes it records by the length of the run. Two clones that migrate the same state now write two event files with different names under the same idempotency key, where they used to write one identical file; nothing reads `idempotency_key` to dedupe, and a repository migrates once, on one branch.
4. Assumption: the second-run line and `meta.next` do not depend on whether the ledger needs work. A repository with earlier-format steps and no pre-0.58b record is told a second run follows, and that run reports nothing to migrate; telling it costs one run, while not telling it is what #314 reported.

## Out of scope

- Merging the two stages into one plan. The ledger stage reads what the scaffold stage writes, and the digest of a plan has to cover what it reads.
- Rewriting the `at` of events already in repositories (assumption 1).
- monotide-haus/canon#313 (`GitCall` drops `GIT_ALTERNATE_OBJECT_DIRECTORIES`).
- Folded approvals from an `Approved:` line without a date, which `parse_legacy_approved_line` stamps with the Unix epoch. No migrated repository so far had one; it gets its own issue.

Approved: journey 2026-12-19T23:29:32Z (approval) — "clean plan review: round 3 approve, no open blocker (review 01MA8A5725G0TQ3CEKATTG22MM)" (delegated to orchestrator delegated-orchestrator-1 under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA8A5725G0TQ3CEKATTG22MM) (code tree de85bf19db2d81904d5589323016e725dce82841) (brief sha256:61e1fb99595ba55eb9fbda79aebe1a46dd0a36e3aac96f6129fc5cb869d05249)
