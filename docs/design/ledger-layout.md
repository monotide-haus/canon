---
status: Accepted
---

# Ledger file naming {#record-files}

- **Scope:** the name every stored record gets, in every store: the ledger
  (`.canon/ledger`, `.canon/archive`, `.canon/ledger/_staging`), plugin
  overlay kinds (`kind=<ns.kind>/`), the sqlite `(kind, id, digest)` keys of
  `.canon/progress.db`, and the places that read a
  name back (report views, archive scoping, the conformance normalizer).
- **Change:** `canon-0-30-ledger-naming` (`.canon/changes/`), release 0.30.
- **Measured at:** `main` 0977bce1 (canon 0.29.0). Canon's own ledger and
  archive: 3,145 files. Every file matches today's code (digest suffix equals
  the content digest, `area=` matches the content's `scenario_id`). The data
  is consistent with the code; the code has no single rule.
- **Implemented:** canon 0.30.0 (`canon-0-30-ledger-naming`): rules R1–R10,
  the `canon migrate` rename/rekey steps and the old-layout read-side
  detection are in the tree.
- **Reviewed:** two independent reviews, 2026-10-26 (findings folded in
  below).

## Today

Path: `kind=<kind>/[area=<area>/]<natural_key>__<digest12>.json`, with
`natural_key` written kind by kind in `canon-store/src/partition.rs:88-162`.
Area-scoped kinds: scenario, review, divergence.

See the per-kind pre-0.30 paths in [Today](ledger-layout.gen.md#today-change) (`ledger-layout.json`).

### What is inconsistent

1. **Project scope.** Scenario, review and divergence start with
   `project_id`; evidence carries it and leaves it out.
2. **Which key.** Evidence names do not say which id they hold; `unscoped`
   is a fourth form; only the change review marks its key (`change-<id>`).
3. **Area.** Three kinds take `area=`; evidence with a scenario does not; a
   change review goes into a fake area `change`.
4. **Separators.** `__` everywhere except event (`-`).
5. **Number widths.** 4, 6 and 10 digits.
6. **Escaping.** Only session and strategy_item escape, and only `/`.
7. **Kind spelling.** `evidence_record` on disk and in records; `evidence`
   on the CLI. Every other kind is a bare noun.
8. **`area=` does nothing.** No reader selects by it; it costs a validation
   path and the change-review special case.
9. **Names are read back in places that assume today's shape:** report
   views extract the digest with `__([0-9a-f]{12})\.json$` and filter
   `kind = 'evidence_record'`; archive scoping parses stems; overlay keys are
   split on `__`; the conformance normalizer matches `__<12 hex>.json`.

## Rule {#record-names}

```
kind=<kind>/<component>_<component>…_<digest8>.json
```

Token cost, measured with `o200k_base` over the 3,145 paths: 28.5 tokens per
path; the 12-hex digest is 25%, the review's 40-hex pin 23%, `area=` 4%. A
separator costs 1 token as `_` or `__`; a 10-digit padded number 4, a small
plain number 1. Example: today's review path is 48 tokens, the new one 18.

- **R1. One directory level:** `kind=<kind>/`. No `area=` (decided
  2026-10-26: a directory level exists only in trees people author, i.e.
  `specs/kind=feature/area=<area>/`; an area's source is always the scenario
  id's first segment, which the name carries).
  **Changed in 0.63.1** (`canon-0-63-1-evidence-storage`): the rule was made
  for 3,145 files. Three kinds have one folder more, below which the name is
  as R2 to R7 say, but for evidence:
  - Evidence: `month=<yyyy-mm>/<time>_<digest8>.jsonl`, one file for each
    command that records it, one record a line. `<time>` is that of the oldest
    record in UTC, and the digest is of the file's bytes. A file is never
    edited. It moves to the archive when each of its lines is superseded.
    A server that sent an archived file to its lake leaves
    `<time>_<digest8>.summary.jsonl` in its place, one line for each record
    without `evidence` and `evidence_note`. Its `<digest8>` is of the
    summary's own bytes, and the `digest` in a line is the original's. A
    summary is read as archived records are, and only in the archive.
  - Reviews: `area=<area>/`, the first segment of the scenario id, and
    `area=-` for a review that names no scenario.
  - Findings: `change=<change>/`: more than half of them name no scenario.

  Every read holds a file against its name. A line that does not read but
  says which scenario it is of still supersedes the older ones, so no older
  verdict comes back in its place, and no evidence file moves to the archive
  until it is mended; a line that names no scenario or is no JSON supersedes
  nothing. The gate reports each by file and line. One that says no time that
  reads counts as the newest. While any evidence of the ledger does not read,
  no command decides on a verdict: a subject does not ship, and an audit, an
  accepted divergence and a delegated decision are refused.

  The name holds the file to its bytes, so git must not change them:
  `.canon/.gitattributes` has the line `*.jsonl -text`. canon does not read
  other line ends as its own; the gate says which line is missing.
- **R2. Components are typed, escaping happens only at the path.** A table
  in `canon-model`, next to `RecordKind`, gives each kind's components as
  typed values (below). Folds, query output, cursors and error messages use
  the typed components; only the path builder escapes and joins them. A
  kind whose schema has `project_id` starts with it; an absent optional
  `project_id` is `-`.
- **R3. Alternative keys are tagged** with the field they hold: `scenario`,
  `change`, `task`, `run`. Evidence precedence is today's: `task`, then
  `scenario`, then `run`. Evidence with none is refused by the model.
- **R4. Separator:** one `_`. Ids of kebab/dot grammars never contain `_`;
  free-text ids are escaped (R6).
- **R5. Integers:** plain decimal, no padding. Nothing orders by name:
  every place that orders records sorts by body fields, then by the typed
  components in table order, then by the body digest (today
  the store's query sorts by `at` only, keeping scan order for ties, and
  promote breaks ties by staging scan order; both get explicit tie-breaks).
  Records that share every body sort field may come out in a different order
  than in 0.29; canon's ledger has 16 evidence records sharing one `at`.
- **R6. Canonical text, then escape.** A typed component is written in its
  canonical lowercase form (a ULID such as `RunId` is case-insensitive
  Crockford, so it is written lowercase and stays 26 characters). A
  free-text component (regime key segment, work id) has every
  byte outside `[a-z0-9.-]` (uppercase and `_` included) replaced by `+` and
  two lowercase hex digits; a typed id with such a character (a task id's
  `#`) is escaped the same way. `+` is chosen because a path and a URL leave
  it as is (they percent-encode `%` and `~`); the key is the same string in
  the ledger and in sqlite, and names are safe on case-insensitive file systems.
  Reversible. A name over 200 bytes replaces its free-text component with
  `h` and the first 16 hex digits of that value's SHA-256; the value stays in
  the body.
- **R7. Digest:** `_<digest8>` last, the first 8 hex digits of SHA-256 over
  the canonical JSON (sorted keys, compact, UTF-8). No seed: every body
  carries its own `at`. 8 hex = 2^32 values; the measured maximum is 9 files
  under one key (ledger + archive), collision chance about 1e-8
  (n²/2^33). A collision is never silent in any store: the ledger refuses
  an existing path and a ledger path that the archive holds with different
  bytes; sqlite compares canonical JSON on a key conflict instead of
  `DO NOTHING`. A batch write
  runs in one transaction, so a collision leaves no row of that batch.
- **R8. Kind names are bare nouns:** `evidence_record` → `evidence` in the
  directory, the record's `kind` field, the schema, the Rust variant,
  report views. The kind value is in the
  body, so evidence digests change.
- **R9. Read side:** a file whose path is not the one R1–R7 compute is a
  layout violation. Old-rule files get their own violation code whose hint
  is `canon migrate`; a `canon.yaml` with an old `routing:` or `aging:` key
  is refused whole (`CONFIG_INVALID`, reason `STORAGE`), and its line points
  to `canon migrate`. Before migration,
  read commands warn and write commands refuse with the same hint, so no
  new-rule file is written next to old ones.
- **R10. Name parsers take the digest from the body**, never from the name:
  report views compute it from the record body; archive scoping uses the
  typed components; overlay validation matches typed components.

### Component table

See the typed components per kind in [Component table](ledger-layout.gen.md#component-change) (`ledger-layout.json`).

The review's 40-hex `pin` leaves the name: it is in the body, and the digest
separates two reviews of the same target.

### Examples

See before-and-after paths in [Examples](ledger-layout.gen.md#example-evidence) (`ledger-layout.json`).

(The evidence digest is recomputed because R8 changes the body.)

### Why each part is there

See the role and measured counts for each path segment in [Why each part is there](ledger-layout.gen.md#part-kind) (`ledger-layout.json`).

A sequence number would not separate concurrent branches (both pick the same
next number), and a timestamp costs more tokens than 8 hex digits.

## User-visible text that changes

Specified as scenarios in the change, since they are output:

- `canon query`'s ID column and its cursor tokens (a 0.29 cursor is refused
  with a hint to start over).
- `FINDING_EXISTS` and promote refusal messages that quote a key.
- `canon export` / `canon purge` manifest ids.
- Every write's "wrote/staged <path>" line.
- `--kind` values are unchanged (`evidence` already).

## Migration

`canon migrate` (preview, then `--commit --plan-digest`):

1. **Refuses** while a moved path has uncommitted changes, or while
   `_staging` holds the trace of an interrupted promote (a committed record
   whose `staging_id` is the 12-hex digest of a staged body). Other staged
   records are moved like the ledger.
2. **Records the old world first:** for every evidence file, its 0.29 key
   (task id, then scenario id, then run id; no project, no tag), its 12-hex
   digest and its old body go into the plan. The pre-0.23 review re-pinning
   then judges legacy pins (81 in canon's ledger) against this record with a
   frozen copy of the 0.29 key and digest functions, which restores
   `kind: "evidence_record"` before hashing.
3. **Renames** before every other existing migrate step (the re-pinning and
   the final `inventory sync` read through the store, which no longer returns
   old-rule files).
4. **Rewrites `canon.yaml`**: since 0.47 it replaces the old `tiers:`,
   `routing:`, `aging:` and `artifact_store:` blocks with `storage:` (see
   `canon-storage`).
5. **Moves** ledger, archive, staging and overlay files with `git mv`; rewrites
   evidence bodies (kind value) and recomputes their digests.
6. **Rekeys** sqlite rows (`progress.db`) through the same plan.
7. **Rewrites `.gitignore`** negations that name a renamed kind directory
   (`!.canon/ledger/kind=evidence_record/`), or reports them when it cannot.
8. **Backs up** by whole-tree snapshot before a committed migrate:
   `.canon/migrate-backup/<stamp>/{tree-manifest.json,.snapshot/}` holds
   `canon.yaml`, `.gitignore`, `AGENTS.md`, `.canon/` (`progress.db` included), spec
   roots, openspec changes, hook and skill paths, and the git index entries.
   `canon migrate-revert [--backup DIR]` previews the undo. Run `canon migrate-revert
   --commit --plan-digest D` to restore the snapshot and undo the moves and `git mv`s.
   The undo needs the local backup under `.canon/migrate-backup/`. The directory
   is git-ignored and carries its own `.gitignore`.
9. Running it again reports nothing to move.

Path references inside records stay as strings: free-text `file_ref`s
(about 20) and plan links, as in the plans cutover. 0.23+ review pins hold
no paths.

Conformance: every case whose expected output changes is regenerated and
reviewed (about 30 cases print a digest-suffixed path; 69 fixture
`canon.yaml`s and 41 fixture `kind=evidence_record` ledgers change); the
normalizer's `__<12 hex>.json` pattern changes with them.

## Open questions

- **Q1. Drop `area=`:** decided, yes.
- **Q2. Kind spelling:** decided, `evidence`.
- **Q3. Release:** decided, 0.30.
- **Q4. Keyless evidence:** proposed refused by the model.
- **Q5. Phasing.** canon's own planner rule cuts a migration into expand
  (readers accept both), migrate, contract, one change each. This design
  is one change: only `canon migrate` reads old names, as in the 0.27→0.28
  cut. It needs the human's explicit waiver of the phasing rule.
