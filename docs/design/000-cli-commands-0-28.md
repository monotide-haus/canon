# Canon 0.28: the per-leaf command table

0.31 update: every option that takes a record or config id is the bare noun (`--actor`, not `--actor-id`), in the options columns and in the "0.28 spelling" column of the migration tables below; the "0.27 spelling" column is as 0.27 spelled it. The 0.31 renames are in the CHANGELOG's 0.31.0 Upgrading steps.

0.47 update: `canon tier age` and `canon artifacts move` no longer exist (canon keeps every record in one local place; the CHANGELOG's 0.47 section lists what was removed). The tables below stay as the 0.28 record of those two leaves.

Status: normative draft, reviewed together with the 0.28 grammar plan (`docs/superpowers/plans/2026-10-22-canon-cli-grammar.md`, removed in 0.30; `git show 0977bce1:<path>`). This is the final table of every leaf that plan D1 promises. The spec generator (D2), the skill, the website reference and the "Removed in 0.28" hints are generated from it; an agent must be able to build any command from this table alone.

76 leaves: 29 read, 42 write, 5 destructive. A leaf is a command you can run. Every group requires a subcommand and none is runnable (D2). `help`, `-h/--help` and `-V/--version` are clap built-ins, not leaves.

Rule references: `D1`..`D12` are the plan's decisions (`D1 r1`/`r2`/`r3` are its three operand rules, `D1 Renames` its renames table), `Q1`..`Q9` its owner decisions, `O<n>` the open items at the end of this page (numbers are never reused; the decided ones are listed under "Decided in round 2").

## How to read the tables

One row per leaf. Columns: command id; operand; required options; optional options; exclusive and dependent options; effect with idempotency and roles; output; one runnable example.

**Operands** (one kind per command, context is never an operand, D1): `<X>` exactly one, required; `[<X>]` zero or one; `<X>...` one or more; `[<X>...]` zero or more. `<X>` names the kind (a concept id such as `<CHANGE_ID>`, or a placeholder); `{a,b}` after a placeholder is a closed set.

**Options**: `--name <VALUE>`; `--name <VALUE>=default`; `--name <VALUE>...` repeatable; `--name <VALUE>{a,b}` closed set; bare `--name` is a boolean that names a mode. Every option not named in a row does not exist on that leaf. "Required options" are required unconditionally; conditional requirements are in the exclusive/dependent column. T3 (D1): across leaves an option name keeps one value name, arity, meaning and value set; only `required` and the default may differ per leaf, and a leaf may declare a subset of a shared set (`purge --kind`, `gate promote --kind`).

**Shared, declared once, not repeated in the rows**

See [Shared options](cli-commands-0-28.gen.md#shared-repo-dir) (`cli-commands-0-28.json`).

**Batch output** (D2 `outputs`, D7). Every write leaf whose output is a report (all write leaves but the stream leaf `dashboard`) has a second output variant, `Batch<Name>Report`, returned when `--input` is a JSON array or NDJSON, even with one element; an object, or no `--input`, returns the ordinary `<Name>Report`. `meta.command` is the leaf id in both cases, and the batch variant has its own `meta.schemaVersion` (`"1.0"` in 0.28). `data.items[]` has one entry per input element, in order: `index` (0-based), `status` (`written`, `unchanged`, `failed` or `skipped`), and `data` (that element's ordinary report) or `error` (the ordinary error). Exits: 0 every element `written` or `unchanged`; 1 a write failed (the failing element is `failed`, later ones `skipped`, earlier ones stay written); 2 validation refused, nothing written, `error.field` an RFC 6901 JSON pointer such as `/items/2/scenarioId`. The five destructive leaves take one object only (O16). Batch examples:

See [Batch output examples](cli-commands-0-28.gen.md#batch-scenario-new) (`cli-commands-0-28.json`).

**Attribution options** (same meaning everywhere they appear): `--actor <ACTOR_ID>` is the recording actor, and every leaf that takes it and records an actor also takes `--session <SESSION_ID>` (optional; recorded as `actor.session_id`; owner decision 2026-10-23 after eval 15c; `subject move` records it with the `--reason` / `--override-reason` actor, and `strategy rollback` has no actor record, so no `--session`); default `canon` (`canon-scaffold`, env `CANON_ACTOR`, on `feature new` and `scenario new`), required where a row lists it under required options, because it then names a reviewer or signer (O9). `--role <ROLE>` (an open slug: owner decision 2026-10-23, policies may require custom roles; a value that is none of planner, implementer, reviewer, orchestrator and no role the policy names still runs and adds a `meta.warnings` line naming the closest known role) means only "the role this record is attributed to": it defaults to the role declared with `--as` / `CANON_ROLE`, and is required when none is declared (a `--role` listed as optional is conditionally required in this sense; `finding add` and `finding close` default to `reviewer`). `dispatch begin --role` is the role the run acts as, so it is attribution and keeps the name; a run's role must equal the regime's first segment. A filter by role is `--for-role` (`retrieve`), and a role inside a regime key is `--role-segment` (`regime show`). `--session <SESSION_ID>` is the recording session. `--approver <NAME>` is a human approver, one name on all five leaves that take it (D1 Renames).

**Commits** (D7b): `--rev <REV>` is the commit a record is about; any git revision (`HEAD~1`, a branch, a tag, a short sha), resolved with `git rev-parse --verify <rev>^{commit}`; default `HEAD`. Every leaf that takes `--rev`, `--resolution-rev` or `--introduced-rev` records the full sha, plus `codeTree` and `worktreeDirty` for the code it saw; uncommitted code is recorded, never refused. `codeTree` is computed the same way for the working tree and for a commit: read the files into a temporary index, remove `.canon/`, every configured `specs.roots[]` and the `code.exclude` globs, then `git write-tree`; so editing a `.feature` file or a brief never changes it, and it is never `<rev>^{tree}`. Outside git, or with no commits, a leaf that needs a commit refuses `COMMIT_REQUIRED`. `--commit` never names a commit.

**Time**: `<TIMESTAMP>` is RFC3339 or `YYYY-MM-DD` (UTC midnight) on every option (O11).

**Effect** (D2, D6): `read` changes nothing in the tree, except what `effectNote` names (T11); `write` records or rewrites state directly or stages it; `destructive` deletes or rewrites existing data and is preview-by-default. A refusal leaves the tree unchanged (D6, T12).

**Idempotency** (D10, T12): `replay-safe` a repeat is a no-op, reported `unchanged`; `content-keyed` identical content is a no-op (`unchanged`), different content under the same key is refused; `appends` every call adds a record; `once` a repeat is refused with exit 2 and changes nothing (O10).

**Roles**: the 0.27 role list of the leaf the row came from (`P` planner, `I` implementer, `R` reviewer, `O` orchestrator); a split leaf inherits its parent's roles. `human only` leaves (`brief approve`, `policy approve`, `divergence accept`) refuse every agent role with `retryable: false` and a hint addressed to the human; no flag grants them (D10). `--override-reason` is not one of them (D12).

**Output**: `report <Name>` an enveloped report (`schemaVersion` `"1.0"` in 0.28, `meta.command` the id in the first column; `Name` is the PascalCase id plus `Report`, the report schema's name in the spec; keys are camelCase, D3); `artifact <media type>` raw bytes on stdout without `--json`; `stream` a long-running stdout. Every leaf's failure is the enveloped error. Exits follow D4: 0 ok; 1 the leaf's finding, a failed check or `unverifiable`; 2 refused (usage, `CONFIG_REQUIRED`, an id or file that does not exist, unreadable input, invalid argument). A row names the leaf's exit 1 where it has one; `data` carries the report on exit 1 (D3). A generated command (`meta.next[].argv`, hints, skill text) never contains an ellipsis or an unfilled placeholder (T14).

**Value names** come from D1's placeholder list (`<DIR> <FILE> <PATH> <ID> <SHA> <N> <TIMESTAMP> <NAME> <TEXT> <URL> <KIND> <FIELDS>`), the concept ids, and the closed sets shown. Names this page adds beyond that list (`<REV>`, `<DIGEST>`, `<LIST>`, `<TAG>`, `<LEVEL>`, `<TIER>`, `<STATE>`, `<SHELL>`, `<KEY>`, `<CURSOR>`, `<CLASS>`, `<CODE>`, `<SEVERITY>`, `<DISPOSITION>`, `<RUN_OUTCOME>`, `<REVIEW_OUTCOME>`, `<RESULT>`, `<VERDICT>`, `<ROLE>`, `<CHANGE_KIND>`, `<FLOW_ID>`, `<PATH_OR_EFFECT>`, `<NAME@VERSION>`) go into `cli-vocabulary.jsonl`.

## Leaves

### Top-level leaves

See `Top-level leaves` rows starting at [`init`](cli-commands-0-28.gen.md#leaf-init) (`cli-commands-0-28.json`).

### `policy`

See `policy` rows starting at [`policy-approve`](cli-commands-0-28.gen.md#leaf-policy-approve) (`cli-commands-0-28.json`).

### `demo`

See `demo` rows starting at [`demo-init`](cli-commands-0-28.gen.md#leaf-demo-init) (`cli-commands-0-28.json`).

### `context-pack`

See `context-pack` rows starting at [`context-pack-add`](cli-commands-0-28.gen.md#leaf-context-pack-add) (`cli-commands-0-28.json`).

### `adapter`

See `adapter` rows starting at [`adapter-authorize`](cli-commands-0-28.gen.md#leaf-adapter-authorize) (`cli-commands-0-28.json`).

### `prompt`

See `prompt` rows starting at [`prompt-add`](cli-commands-0-28.gen.md#leaf-prompt-add) (`cli-commands-0-28.json`).

### `feature`

See `feature` rows starting at [`feature-new`](cli-commands-0-28.gen.md#leaf-feature-new) (`cli-commands-0-28.json`).

### `scenario`

See `scenario` rows starting at [`scenario-new`](cli-commands-0-28.gen.md#leaf-scenario-new) (`cli-commands-0-28.json`).

### `subject`

See `subject` rows starting at [`subject-new`](cli-commands-0-28.gen.md#leaf-subject-new) (`cli-commands-0-28.json`).

### `change`

See `change` rows starting at [`change-new`](cli-commands-0-28.gen.md#leaf-change-new) (`cli-commands-0-28.json`).

### `brief`

See `brief` rows starting at [`brief-show`](cli-commands-0-28.gen.md#leaf-brief-show) (`cli-commands-0-28.json`).

### `inventory`

See `inventory` rows starting at [`inventory-sync`](cli-commands-0-28.gen.md#leaf-inventory-sync) (`cli-commands-0-28.json`).

### `gate`

See `gate` rows starting at [`gate-check`](cli-commands-0-28.gen.md#leaf-gate-check) (`cli-commands-0-28.json`).

### `task`

See `task` rows starting at [`task-done`](cli-commands-0-28.gen.md#leaf-task-done) (`cli-commands-0-28.json`).

### `evidence`

See `evidence` rows starting at [`evidence-add`](cli-commands-0-28.gen.md#leaf-evidence-add) (`cli-commands-0-28.json`).

### `artifacts`

See `artifacts` rows starting at [`artifacts-verify`](cli-commands-0-28.gen.md#leaf-artifacts-verify) (`cli-commands-0-28.json`).

### `finding`

See `finding` rows starting at [`finding-add`](cli-commands-0-28.gen.md#leaf-finding-add) (`cli-commands-0-28.json`).

### `review`

See `review` rows starting at [`review-scenario`](cli-commands-0-28.gen.md#leaf-review-scenario) (`cli-commands-0-28.json`).

### `divergence`

See `divergence` rows starting at [`divergence-add`](cli-commands-0-28.gen.md#leaf-divergence-add) (`cli-commands-0-28.json`).

### `ingest`

See `ingest` rows starting at [`ingest-records`](cli-commands-0-28.gen.md#leaf-ingest-records) (`cli-commands-0-28.json`).

### `strategy`

See `strategy` rows starting at [`strategy-promote`](cli-commands-0-28.gen.md#leaf-strategy-promote) (`cli-commands-0-28.json`).

### `dispatch`

See `dispatch` rows starting at [`dispatch-begin`](cli-commands-0-28.gen.md#leaf-dispatch-begin) (`cli-commands-0-28.json`).

### `regime`

See `regime` rows starting at [`regime-show`](cli-commands-0-28.gen.md#leaf-regime-show) (`cli-commands-0-28.json`).

### `plugin`

See `plugin` rows starting at [`plugin-sync`](cli-commands-0-28.gen.md#leaf-plugin-sync) (`cli-commands-0-28.json`).

### `skills`

See `skills` rows starting at [`skills-install`](cli-commands-0-28.gen.md#leaf-skills-install) (`cli-commands-0-28.json`).

### `tier`

No leaves remain in `tier` (removed in 0.47; see the 0.47 update above and [Leaves](cli-commands-0-28.gen.md#leaf-init)).

### `ledger`

See `ledger` rows starting at [`ledger-compact`](cli-commands-0-28.gen.md#leaf-ledger-compact) (`cli-commands-0-28.json`).

### `report`

See `report` rows starting at [`report-build`](cli-commands-0-28.gen.md#leaf-report-build) (`cli-commands-0-28.json`).

## 0.27 → 0.28

Every 0.27 leaf (the 70 in `canon schema --all`, plus the runnable group `canon brief`) and every renamed or removed option. Generated into the CHANGELOG's 0.28.0 Upgrading steps, the "Removed in 0.28" table and the usage-error hints (D8): an old spelling is a usage error, exit 2, whose `error.hint` names the replacement and `error.expected` lists the valid spellings. Operands are written bare here (`C` = a change id, `S` = a scenario id).

### Commands

See [0.27 → 0.28: Commands](cli-commands-0-28.gen.md#mig-cmd-adapter-authorize-response-f-repo-d-adapter-auth) (`cli-commands-0-28.json`).

### Options and behaviours that changed on several leaves

See [0.27 → 0.28: Options and behaviours](cli-commands-0-28.gen.md#mig-opt-agent-id-reviewer-as-an-id) (`cli-commands-0-28.json`).

Kind values: `<kind>_record` stays a removed 0.24 spelling; the `evidence_record` name in `canon context` becomes `evidence` (Q6); storage paths and the record's own `kind` field keep `evidence_record`.

## Resolved questions

Every `?` in the reviewer's Appendix A and every `[GUESS]` in its flows, with the answer and the rule that decides it. "Appendix" is Appendix A of the reviewer's report, "flow" its worked flows.

See [Resolved questions](cli-commands-0-28.gen.md#resolved-q-1) (`cli-commands-0-28.json`).

## Decided in round 2

Taken from the second review round and applied to the plan (D12) and to every row above. The numbers stay reserved.

See [Decided in round 2](cli-commands-0-28.gen.md#round2-o3) (`cli-commands-0-28.json`).

## Decided by the owner (2026-10-23)

Round 2 decided O3, O4, O5, O6, O13 and O14 (next section). The owner took every remaining recommendation below as decided (O1, O2, O7–O12, O15, O16); the table already applies them.

See [Decided by the owner (2026-10-23)](cli-commands-0-28.gen.md#owner-o1) (`cli-commands-0-28.json`).
