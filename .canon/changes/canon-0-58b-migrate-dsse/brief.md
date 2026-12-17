---
kind: feature
touches: [deletion, contact, hands]
waive:
  - rule: "prose.code-citation"
    section: "intent"
    reason: "field names, files, codes and commands are the spelling of the format this change migrates"
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "field names, files, codes and commands are the spelling of the format this change migrates"
  - rule: "prose.code-citation"
    section: "flow"
    reason: "the flows name the commands and files a user sees"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "the code map per flow and the journal, file and code names make the brief buildable"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "each check names the field, code or command a reader runs and compares"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "the assumptions name the files and commands they rest on"
  - rule: "prose.length"
    section: "brief"
    reason: "the second half of a two-release breaking format cutover: seven behaviors with recovery, DSSE envelopes and PREMIS events"
  - rule: "prose.length"
    section: "intent"
    reason: "one bullet per legacy gap this release closes"
  - rule: "prose.length"
    section: "outcome"
    reason: "one bullet per breaking behavior with its condition and result"
  - rule: "prose.length"
    section: "detail"
    reason: "the journal states, legacy fold, reference map, refusal tables and PREMIS event protocol must be explicit to build"
  - rule: "prose.length"
    section: "acceptance"
    reason: "each operation is paired with its own refusal or interruption scenario"
  - rule: "prose.length"
    section: "questions"
    reason: "each decision and assumption states the fact it rests on"
  - rule: "prose.sentence-length"
    section: "detail"
    reason: "the Code map lines list the files of each flow in one sentence each"
---
# canon 0.58b: migrate onto the 0.58 format, approval records, DSSE signatures and preservation events

Source: Canon 0.58 format redesign (second half of the two-release cutover following `canon-0-58-format` / 0.58a): record-format migration, crash-safe journaled recovery, approval records, Ed25519 DSSE signatures, and the `preservation_event` record kind for all four PREMIS events.

## Intent

After 0.58a, canon writes new records with `digest`, `authority` and `activity`, but four things stay unfinished from 0.57:

- Records written before 0.58a keep their older generation in `.canon/ledger/`, `.canon/archive/` and `progress.db`, with no `digest` and no `authority`. A reader cannot check them uniformly with new records.
- A brief's approval is a line in `brief.md`, and the source of a relayed approval sits in a side file (`approval-relay.json`). The approval is not a first-class record with a digest, an authority and a meaning.
- Signed approvals (risk approvals on evidence, strategy promotion and strategy rollback) use `ssh-keygen` SSHSIG signatures over Canon-specific structured bytes and namespaces (`canon-approval-v1`, `canon-learning-approval-v1`), checked by shelling out to `ssh-keygen`. Another verifier must implement Canon's custom payload and namespace contract, and rollback currently hashes detached signature bytes rather than storing a self-contained verifiable envelope.
- Preservation actions on records (policy assignment, digital signature validation, migration and fixity checks) leave no PREMIS event records, and emitting them without a unified journal risks partial writes or duplicates across crashes.

## Desired outcome

==**One crash-safe `canon migrate` moves a repository's records and approvals onto the 0.58 format, signed approvals become offline-verifiable Ed25519 DSSE envelopes, and all four PREMIS preservation events sit on one unified atomic journal.**== There is no dual-signature period accepting both SSH and DSSE signatures.

- `canon migrate` rewrites every ledger, archive and `progress.db` record below its kind's 0.58b generation to the current generation with `digest` and `authority` (`unrecorded` for pre-0.58a records, preserved for 0.58a records), translates every reference (`checks`, legacy `EvidencePin`, finding `pointer` and `digest`), folds `Approved:` lines and `approval-relay.json` into `change_state` approval records, inventories and retires SSH approvals across evidence and configured strategy stores, and writes `fixity check` and `migration` events.
- Every mutation is protected by an `fsync`-backed journal with before/after file and SQLite row fingerprints, pinned baseline commit and owned-only resume/abort reconciliation.
- A brief's approval is a `change_state` record `approved` chained with `supersedes`; the `Approved:` line stays as human-readable display preserving `(approval)` and conditional policy co-approval.
- Signed risk approvals, strategy promotions and strategy rollbacks are Ed25519 DSSE envelopes verified in process against a JSON signer list (`allowed-signers.schema.json`), stored durably in all three places and re-verified with full operation-binding checks by `canon gate check`. SSH signatures are refused.
- A fifteenth closed record kind, `preservation_event`, records `policy assignment`, `digital signature validation`, `migration` and `fixity check` events using one unified lock-and-journal protocol.
- A repository with unmigrated 0.57/0.58a-legacy content or an incomplete migration journal refuses ordinary commands until migration completes and publishes.

Every item above is a breaking change for tools that read or write canon records or sign approvals. Step detail marks each as Breaking.

## User flow

==**Each flow names what a user or tool sees after it.**==

1. F1 A maintainer runs canon 0.58b in a repository with unmigrated content or an unfinished migration journal → ordinary commands are refused (`MIGRATION_REQUIRED` or `MIGRATION_CONFLICT`) while only cutover and recovery commands stay open.
2. F2 The maintainer previews and commits `canon migrate` → ledger, archive, `progress.db`, approvals, references and SSH retirements are migrated, `fixity check` and `migration` events are written, and every approval, review and acceptance keeps its state.
3. F3 The migration stops partway (a crash, a refusal, a kill, or an interrupted remote publish) → the next run resumes recognized states or `canon migrate --abort` undoes owned paths and rows, refusing any unrecognized external change with `JOURNAL_MISMATCH`.
4. F4 A human approves a brief, or an agent relays or delegates the approval → canon writes an `approved` `change_state` record chained with `supersedes`, preserves conditional policy co-approval, and updates the `Approved:` display line.
5. F5 A human signs a risk approval, strategy promotion or strategy rollback → canon verifies the Ed25519 DSSE envelope in process, stores it durably in the record, re-verifies it in `canon gate check`, and refuses SSH signatures.
6. F6 A policy takes effect, a DSSE signature is validated, or a migration runs → canon writes a `preservation_event` with its PREMIS 3.0 event-type label through the unified operation journal, and `canon query --kind preservation_event` lists it.
7. F7 canon 0.58b is published → mixed-format cutover, migrated-repository compatibility, golden PAE vectors, and `kinds.json` distinct-decision stability checks pass, and release notes list every breaking contract.

## Step detail

==**0.58b is a cutover: canon reads one record format and one signature format after it, and `canon migrate` is the bridge.**== New gate rules use `<doc>/<kebab>` in a rule list, new error codes keep atip's upper-case form, and none carries a serial number.

### F1 Migration gate and cutover admission

Breaking: canon refuses repositories with unmigrated content or an unfinished migration journal across local files, `progress.db` and the remote records branch.

- `.canon/format` is a tracked one-line file containing `0.58`. `canon init` writes it, and `canon migrate --commit` writes it last. In remote mode, `.canon/format` is committed on the authoritative records branch as part of the journal-bound migration publish.
- Admission checks ALL three surfaces (local `.canon/` files, SQLite `progress.db`, and in remote mode the authoritative records branch):
  - If `.canon/migrate/journal.json` exists in any state other than `complete` (or exists in state `complete` in remote mode with an unpublished migration commit): ordinary commands are refused with `MIGRATION_CONFLICT` reason `MIGRATION_IN_PROGRESS`, even when `.canon/format` already exists on disk.
  - Otherwise, if `.canon/format` is absent (or on the remote records branch in remote mode does not match `0.58`) AND any surface holds unmigrated content, ordinary commands are refused with `MIGRATION_REQUIRED`, naming the first offending path or table:
    - a ledger or archive record below its kind's 0.58b current generation (including pre-0.58a records and 0.58a records of kinds bumped by 0.58b: `change_state`, `evidence`, `strategy_item`);
    - a `progress.db` row below its kind's 0.58b current generation (including a SQLite-only legacy repo);
    - a brief `Approved:` line with no backing `change_state` `approved` record (including a 0.58a repo with only current-generation records);
    - an `approval-relay.json` file;
    - an SSH-signed approval or legacy `approval_digest` in evidence records or configured strategy promotion/rollback stores (`<learn.root>/strategies`, `<learn.strategies_root>`, and `kind=strategy_item`).
  - A repository with no `.canon/format` and none of the unmigrated items above needs no migration; the next writing command writes `.canon/format` (recovery from accidental marker deletion).
- Allowed commands while gated:
  - `canon migrate` (preview, `--commit`, `--abort`, `--prune-backup`, `--restore-progress`);
  - `canon gate promote` (so staged records can be promoted before migration starts);
  - `canon remote publish` ONLY when resuming a journal-bound migration commit in remote mode (performing a single compare-and-swap push from pinned `remote_base_sha` to pinned `migration_commit_sha`, recognizing an already-pushed `migration_commit_sha` tip idempotently, refusing with `MIGRATION_CONFLICT` reason `REMOTE_DIVERGED` if the remote tip moved elsewhere, and refusing ordinary non-migration publishes while unmigrated);
  - `canon init-check` and config-free commands (`schema`, `skills`, `completion`, `--version`).
Code map: `crates/canon-cli/src/run/entry.rs` (admission gate across local files, SQLite and remote replica); `crates/canon-cli/src/init.rs` for `.canon/format`; `crates/canon-cli/src/remote/ops.rs` for journal-bound publish and remote marker checks.

### F2 The migration

Breaking: older records in ledger, archive and `progress.db` are rewritten with new digests and filenames, `approval-relay.json` is retired, brief approvals become `change_state` records, and SSH-signed approvals stop counting.

- The preview (`canon migrate`, writes nothing) computes a deterministic `planDigest` covering:
  - ledger and archive records rewritten per kind, and `progress.db` rows rewritten per kind;
  - approval records synthesized from `Approved:` lines per change, plus `approval-relay.json` entries folded and unmatched entries;
  - SSH-signed approvals retired across all three sources (evidence records, strategy promotion approvals and strategy rollback records);
  - the pre-migration baseline state under 0.57/0.58a rules: each change's effective approval state and approved digest, every counting review, every covering divergence acceptance, and every reference in the inventory below.
- Commit inputs and refusals (all refusals write nothing):
  - Direct human commit: `canon migrate --commit --plan-digest <d>` requires no `--approver`, `--note`, `--actor` or `--relay-ref`, and records `authority: decision:direct` on the `migration` event.
  - Relayed agent commit (`--relayed-via <tool>`): requires `--approver`, non-blank `--note`, `--actor` and `--relay-ref <source>` (inherited from 0.58a's neutral source grammar, new relative to 0.57). Missing `--relay-ref` or blank `--note` refuses with `INPUT_INVALID` reason `QUOTE_REQUIRED`, and a malformed source refuses with `QUOTE_INVALID`.
  - Operational refusals: missing `--plan-digest` (`INPUT_INVALID` `/planDigest`); stale plan (`PLAN_STALE`); uncommitted or untracked files under `.canon/` (`MIGRATION_CONFLICT`); records in `.canon/ledger/_staging/` (`MIGRATION_CONFLICT` reason `STAGED_RECORDS`); unpublished remote drafts (`MIGRATION_CONFLICT` reason `REMOTE_DRAFTS`); another process holding `PLAN_LOCK` (`REPO_LOCK_UNAVAILABLE`).
- Fixity pre-check: before any write, `canon migrate` verifies every existing file using its own generation's digest rule (legacy typed/filename digest for pre-0.58a records per `migrate_names.rs`, plus RFC 8785 JCS `digest` for 0.58a records). Any mismatch refuses with `MIGRATION_INVALID` reason `FIXITY_FAILED`, listing the bad files, and writes nothing.
- What `--commit` writes:
  - every record in `.canon/ledger/` and `.canon/archive/` below its kind's 0.58b current generation rewritten at the current generation:
    - pre-0.58a records gain `digest`, `authority: unrecorded` (an authority only `canon migrate` may write) and `activity` derived from their fields; evidence `verdict` becomes `verification` and review/acceptance `checks` pins rename accordingly;
    - 0.58a records of kinds bumped by 0.58b (`change_state`, `evidence`, `strategy_item`) preserve their existing 0.58a `authority`, `activity`, `on_behalf_of` and `quoted_from`, gain 0.58b fields (including rebuilt `supersedes` chains on `change_state` and retired SSH metadata where present), and receive freshly computed JCS `digest` and filenames;
  - SSH-signed approval inventory and retirement across all three sources (enumerating configured `LearnConfig` roots `<learn.root>/strategies` and `<learn.strategies_root>` from `canon.yaml`, not only default paths, and strictly preserving source visibility so gitignored or local-only files are NEVER copied into git-tracked history):
    1. evidence risk approvals (`.canon/ledger/kind=evidence/` and `.canon/archive/kind=evidence/`, git-tracked): original file bytes copied unchanged to tracked `.canon/history/0.57/<rel-path>` (never read by normal readers), rewritten record carries `approval.retired: { history_path, raw_sha256 }` and no signature;
    2. strategy promotion approvals (`<learn.root>/strategies`, `<learn.strategies_root>` active git-tier strategy files, and `kind=strategy_item`): where inline or referenced SSH approval files exist in the repo, classify each source file by git visibility — git-tracked files copy original bytes to tracked `.canon/history/0.57/<rel-path>` (`approval.retired: { history_path, raw_sha256 }`), while gitignored or local-only files copy original bytes ONLY to gitignored `.canon/learn/history/0.57/<rel-path>` with their `local_history_path` and `raw_sha256` recorded ONLY in gitignored local metadata (`.canon/learn/history/0.57/manifest.json`), while tracked records carry ONLY `approval.retired: { local_only: true }` (redacting private paths and raw fingerprints from tracked records and published events); where git-tier strategy frontmatter or the strategy store holds only `approval_digest` without detached signature bytes in the repo, record `approval.retired: { legacy_approval_digest, bytes_unavailable: true }`;
    3. strategy rollback records (`<learn.root>/strategies`, `<learn.strategies_root>` and `StrategyItem` / `RollbackRecord`): where legacy rollback stored only `approval_digest` without detached signature bytes in the repo, record `approval.retired: { legacy_approval_digest, bytes_unavailable: true }` (and if any gitignored local bytes exist, preserve local-only visibility as above) so every retirement is accounted for in both the preview and the `migration` event;
  - one `change_state` `approved` record per `Approved:` line, retiring `approval-relay.json`;
  - `progress.db` rows below their kind's 0.58b generation rewritten to the current generation in one SQLite transaction;
  - one `fixity check` event and one `migration` event (F6), where `migration` carries the commit's authority/relay and lists every tracked input sha256, output digest, tracked history copy, unavailable-bytes retirement digest, unmatched `approval-relay.json` entry, and a redacted `local_only_retired_count` for gitignored/local-only retirements (never emitting private local paths or raw sha256 fingerprints in the published event);
  - `.canon/format` last.
- Deterministic legacy approval fold, relay provenance and tie precedence (preserving exact 0.57/0.58a state):
  - If `approval-relay.json` exists and breaks `approval-relay.schema.json`, refuse migration with `MIGRATION_INVALID` reason `RECORD_MALFORMED` and write nothing.
  - Each `Approved:` line in `brief.md` becomes a `change_state` `approved` record carrying its original `at`, `approver`, `words`, `brief_digest`, `code_tree`, `authority: unrecorded`, `meaning: approval`, `activity: approval`, `legacy_line` (verbatim) and `review_id` (when delegated):
    - for a 0.58a relayed `Approved:` line (carrying `(approval)` and `(relayed by …)`): match its format-2 `approval-relay.json` entry by `(digest, approved_at)` and copy `on_behalf_of` and `quoted_from`; if that entry is absent or its `on_behalf_of`/`quoted_from` is malformed, refuse migration with `MIGRATION_INVALID` reason `QUOTE_MISSING` and write nothing;
    - for a pre-0.58a (0.57) relayed `Approved:` line (without `(approval)`): match any format-1 `approval-relay.json` entry by `digest` and store its `ref` as legacy source-only metadata (`legacy_relay_ref`) alongside `relay`, leaving `on_behalf_of` and `quoted_from` absent so a source-only 0.57 entry is never fabricated into a quote;
    - unmatched `approval-relay.json` entries are recorded in the `migration` event and retired with the sidecar.
  - Effective line selection and `supersedes` chain order (never altering timestamps): partition a change's `Approved:` lines into `selected` (the single line returned by `canon_ingest::markdown::field(text, "Approved:")`) and `historical` (every other `Approved:` line in file order). Place all `historical` lines strictly BEFORE `selected` in the `supersedes` chain (keeping each record's original `at` verbatim; even if a later-in-file historical line carried a later timestamp than `selected`, placing it before `selected` in `supersedes` ensures it never becomes the chain head because F4 determines the head solely by the `supersedes` chain, not by sorting `at`).
  - Order `selected` against the change's existing `deferred`/`dropped`/`reopened` records by `at` ascending with exact tie rules:
    - `approved` vs `reopened` at equal `at`: `approved` precedes `reopened` in `supersedes` (matching `brief_approve.rs`'s `predates_reopening` rule that an approval at `<= reopened_since` is void, leaving `reopened` as head);
    - `approved` vs `deferred` or `dropped` at equal `at`: `approved` precedes `deferred`/`dropped` in `supersedes` (matching `set_aside.rs`, leaving the closed state as head);
    - a stale-digest `Approved:` line stays as head with its older `brief_digest`, which F4 reads as unapproved because `brief_digest != current brief digest`.
  - Chain every record of the change (including existing 0.58a `change_state` records) with `supersedes` in this deterministic order; the resulting head matches 0.57/0.58a for every legitimate combination and tie.
- Only newly generated ULIDs and the two preservation-event timestamps derive deterministically from `planDigest`, so a clean rerun produces byte-identical outputs.
- Reference inventory, transitive rewrite closure and full `old_to_new` translation map:
  - During planning and rewrite, `canon migrate` builds a complete map from every rewritten record's `(old_path, old_key, old_digest)` to `(new_path, new_key, new_digest)` plus field renames (`/verdict` → `/verification`).
  - Transitive closure over dependent referrers: whenever rewriting any target record changes its path or JCS `digest`, every dependent record referencing it — including a current-generation (0.58a) `finding` whose `pointer` targets the rewritten record, or a downstream `finding` whose `pointer` targets that remapped `finding` — is added to the rewrite set, remapped, given its new JCS `digest` and filename, and added to `old_to_new`. Planning resolves this dependency graph in topological order until a fixed point where no record references an old `(path, key, digest)` (refusing any reference cycle with `MIGRATION_INVALID` reason `REFERENCE_UNRESOLVED`), and includes every transitively rewritten record in `planDigest`, preview counts, and the F3 journal owned-path manifest before any write begins.
  - It translates all four reference classes in the same run:
    1. review and divergence-acceptance `checks` pins (renaming `verdict` → `verification`), plus legacy `EvidencePin` `(key, digest)` entries reconciled through `old_to_new` into current `checks` pins;
    2. finding `review_id`, `scenario_ids`, AND 0.58a F5 finding `pointer` (`path`, target `digest` and RFC 6901 JSON Pointer e.g. `/verdict` → `/verification`, including transitive finding-to-finding chains);
    3. evidence `run_id` and `task_id`;
    4. `change_state` and approval records to their change, `brief_digest` and `supersedes` digest.
  - Before removing any input, `canon migrate` verifies every output `digest`, category counts, translated reference target and post-migration state equivalence (only the previewed SSH retirement credit may drop). Any state mismatch refuses with `MIGRATION_INVALID` reason `APPROVAL_STATE_CHANGED`; any unresolved, cyclic or ambiguous reference refuses with `MIGRATION_INVALID` reason `REFERENCE_UNRESOLVED`. Either refusal triggers automatic rollback (F3).
Code map: `crates/canon-cli/src/migrate.rs`, `migrate_names.rs`, `migrate_pins.rs`, `migrate_briefs.rs`; `crates/canon-store` (`file_lock.rs`, `atomic.rs`, `sqlite_tier.rs`); `crates/canon-cli/src/approval_relay.rs` and `approval-relay.schema.json` (retired after fold).

### F3 Crash-safe journal, resume, abort and down path

- The journal is `.canon/migrate/journal.json` (gitignored). Every journal update and every owned file write uses `write_atomic` (recording the deepest pre-existing ancestor directory before `create_dir_all`, then `fsync(tmp)`, atomic rename, and `sync_dir` on the leaf AND every newly created directory up to and including that pre-existing ancestor), and every owned file removal calls parent `sync_dir`, BEFORE advancing the journal state (`pending` → `written` / `removed`) or marking the journal `complete`.
- The journal pins: `plan_digest`, `baseline_commit` (exact `HEAD` SHA at start), `baseline_tree` (`.canon/` tracked tree SHA at `baseline_commit`), `remote_base_sha` and `migration_commit_sha` (in remote mode, pinned before pushing), and every owned path (including transitively rewritten referrers) and SQLite row intent:
  - file create/rewrite intent: `before_sha256` (`absent` or existing sha256) and `after_sha256`, transitioning `pending` → `written` after durable write, ancestor `sync_dir` and read-back verification;
  - file removal intent: `before_sha256` and `after_sha256: removed`, transitioning `pending` → `removed` after unlink and parent `sync_dir`;
  - SQLite `progress.db` intent: before opening the transaction, write and `fsync` `.canon/migrate/progress.db.before` (with ancestor `sync_dir`) and record `sqlite_migrating` with sorted owned before-row fingerprints (`(kind, id, digest, row_sha256)`) and planned after-row fingerprints; after commit, record `sqlite_written`;
  - remote publish intent (remote mode): build `migration_commit_sha` on top of `remote_base_sha`, record `publish_pending` with both SHAs durably in the journal BEFORE pushing, then perform a single compare-and-swap push (never rebasing onto a newer remote tip as `remote/write.rs::land_paths` does). On resume of `publish_pending` (via `canon migrate --commit` or `canon remote publish`), inspect the remote records branch tip: if it equals `remote_base_sha`, push `migration_commit_sha`; if it already equals `migration_commit_sha` (crash after push succeeded and before local acknowledgement), advance the local records ref to `migration_commit_sha` and mark `complete` idempotently; if it equals anything else, refuse with `MIGRATION_CONFLICT` reason `REMOTE_DIVERGED`.
- Strict resume reconciliation: when `canon migrate --commit` finds an unfinished journal, it classifies every path under `.canon/` into three disjoint sets:
  1. migration control & gitignored runtime paths (`.canon/migrate/` — the journal itself, `progress.db.before` and `ops/` — plus gitignored local runtime files such as `progress.db-wal`, `progress.db-shm`, `scenario-index.lock`, and non-owned gitignored local stores under `.canon/learn/`): excluded from the `baseline_tree` unchanged check so the migration's own journal and backup never trigger false mismatches;
  2. journal-owned paths and owned SQLite rows: every owned file and row must match EITHER its recorded before-state OR its recorded after-state (if before-state, apply the mutation; if after-state, treat as already applied);
  3. non-owned tracked/unignored paths under `.canon/` (such as `.canon/policy.yaml`, `.canon/specs/`, and untouched records): must match `baseline_tree` unchanged, with no unexpected untracked non-ignored files under `.canon/`.
  Any modified non-owned tracked path, unexpected untracked non-ignored file under `.canon/`, or owned file/SQLite row matching NEITHER before-state NOR after-state refuses with `PLAN_STALE` reason `JOURNAL_MISMATCH` and writes nothing (never overwriting unknown bytes).
- Strict `--abort` rollback: `canon migrate --abort` runs the same three-set reconciliation (verifying non-owned tracked paths match `baseline_tree` and owned files/rows match recognized before/after states, excluding migration control paths under `.canon/migrate/`, else `JOURNAL_MISMATCH`). In remote mode with `publish_pending`, `--abort` first checks the remote records tip: if remote tip already equals `migration_commit_sha`, abort is no longer valid and refuses with `MIGRATION_CONFLICT` reason `REMOTE_ALREADY_PUBLISHED` (the operator must finish local acknowledgement via `canon remote publish` and then use git revert + `--restore-progress`); if remote tip still equals `remote_base_sha`, abort proceeds. Rollback removes owned created files (with `sync_dir`), restores owned removed/rewritten files from `baseline_commit` via `write_atomic` (never moving `HEAD`), restores ONLY owned rows in `progress.db` from `.canon/migrate/progress.db.before` inside one SQLite transaction (preserving unrelated rows added later), and removes the journal. An automatic Check-step rollback runs the same routine.
- Backup retention and post-commit down path:
  - After completion, `.canon/migrate/journal.json` (`state: complete`) is cleared automatically by the next writing command once `HEAD` has advanced past `baseline_commit` with `.canon/format` committed (and remote published, if remote). While `HEAD == baseline_commit` (uncommitted, and not remotely published), `canon migrate --abort` still rolls back cleanly.
  - `.canon/migrate/progress.db.before` and its row-manifest remain retained until `canon migrate --prune-backup` is run. After the migration commit is reverted in git (`git revert <migration commit>`), `canon migrate --restore-progress` checks that no intervening writes modified owned `progress.db` rows since the migration commit (refusing with `JOURNAL_MISMATCH` if they did) and restores only the owned pre-migration rows so canon 0.58a can resume cleanly.
- Tests inject stops before and after every journal write, file mutation, SQLite transaction and remote push/acknowledgement, verifying byte-identical resume and baseline-identical abort across files, `progress.db` rows and remote tips.

Code map: `crates/canon-cli/src/migrate.rs` (journal module); `crates/canon-store/src/atomic.rs` (`write_atomic` with `fsync` + dir sync) and `sqlite_tier.rs`.

### F4 Approval records

Breaking: brief approval is decided solely by `change_state` `approved` records; the `Approved:` line is human-readable display only.

- `canon briefs approve` writes a `change_state` record `approved` carrying `brief_digest`, `approver`, `words`, `meaning: approval`, `activity: approval`, `code_tree`, optional `review_id` (delegated), and 0.58a provenance (`authority`, plus `on_behalf_of` and `quoted_from` when relayed).
- Conditional policy co-approval is preserved identically to 0.57/0.58a (`policy_plan` in `brief_approve.rs`): direct and relayed `canon briefs approve` co-approve `.canon/policy.yaml` (and emit its `policy assignment` event via F6) unless `code_scopes` or `delegation` changed since the last approved policy; delegated `canon briefs approve` never approves the policy.
- Crash-safe multi-output write order (`briefs approve` with optional policy co-approval and `Approved:` display line): under `PLAN_LOCK`, record the full intended output manifest in `.canon/migrate/ops/<operation_id>.json` (covering the `change_state` `approved` record, the conditional `.canon/policy.approval.json` + staged `policy assignment` event when `policy_plan` approves the policy, and the `Approved:` display line in 0.58a's 21 CFR 11.50(b) format `Approved: <name> <time> (approval) — "<words>" …`), then write in order: (1) `change_state` `approved` record, (2) conditional `.canon/policy.approval.json`, (3) `Approved:` display line in `brief.md`, (4) once every output (including the display line) is durable, promote the staged `policy assignment` event (when policy was co-approved) and clear the op-journal (matching F6 Steps 2–3). If a crash stops after (1), the brief approval stands, `canon gate check` reports advisory `approval-line-missing` (and `preservation-event-missing` if step (2) was pending), and F6 Step 0 or rerunning `canon briefs approve` reconciles from the op-journal — completing any pending policy co-approval and repairing ONLY the missing display line BEFORE promoting the staged `policy assignment` event, without writing a second `change_state` record or advancing the `supersedes` chain.
- Every `change_state` record carries `supersedes`: the digest of the change's current head record, or absent for the first. Writers hold `PLAN_LOCK`, so each change forms one linear chain. Two heads, a missing `supersedes` target, or a cycle in `supersedes` is the blocking ledger violation `change-state-fork`.
- A change is approved if and only if the unique head of its `supersedes` chain is `approved` with `brief_digest` equal to the brief's current digest. All approval readers (ship guard, `canon evidence add`, `canon status`, `canon briefs get`, `canon gate check`, dashboard, `canon briefs approve`) read this record; a hand-added `Approved:` line with no backing record counts as unapproved.
- On read, a `change_state` record carrying `on_behalf_of` without a well-formed `quoted_from` fails as `RECORD_MALFORMED` (`QUOTE_MISSING`) with no migration exemption (migrated 0.57 relayed lines keep `relay` and optional `legacy_relay_ref` without `on_behalf_of`; migrated 0.58a relayed lines carry verified `on_behalf_of` and `quoted_from`).

Code map: `ChangeDecision` and `ChangeState` (`crates/canon-model/src/records.rs`); `brief_approve.rs`, `change_state.rs`, `status.rs` in `crates/canon-cli/src`; `canon-gate` (`set_aside.rs`, ship guard); `canon-ingest` (brief parser stops deciding approval); dashboard briefs page.

### F5 DSSE signatures

Breaking: SSHSIG signatures, `canon-approval-v1`, `canon-learning-approval-v1`, the `ssh-keygen` subprocess, and the OpenSSH allowed-signers text format are removed.

- A signed approval is a DSSE 1.0.2 envelope (`payloadType`, base64 `payload`, `signatures: [{ keyid, sig }]`). Signatures are Ed25519 over the DSSE Pre-Authentication Encoding (PAE) of `payloadType` and `payload`; no other algorithm is accepted.
- The `payload` is the RFC 8785 (JCS) encoding of a statement carrying four common fields — `signer` (principal), `signed_at` (RFC 3339 UTC timestamp from `--approved-at` / `approved_at`), `meaning` (`approval` authorizes; any other meaning refuses with `MEANING_NOT_AUTHORIZING`), `key: { algorithm: "ed25519", fingerprint }` — plus exact legacy-equivalent bindings and durable storage locations:

  | approval | `payloadType` | statement fields (replacing legacy namespace bytes) | durable envelope location (re-verified by `canon gate check`) |
  | --- | --- | --- | --- |
  | risk approval (`canon evidence add`) | `application/vnd.canon.risk-approval+json` | `subject`, `project`, `artifact_sha`, `run`, `surface`, `effects` (sorted sets), `role` (replaces `canon-approval-v1`) | `EvidenceRecord.approval.envelope` (`.canon/ledger/kind=evidence/`) |
  | strategy promotion (`canon strategies promote`) | `application/vnd.canon.strategy-promotion+json` | `strategy` (`candidate_strategy_id`), `evaluation_digest`, `approver_role` (`human`) (replaces `canon-learning-approval-v1`) | `StrategyItem.promotion_approval.envelope` (`.canon/ledger/kind=strategy_item/`, digest echoed in promoted strategy frontmatter) |
  | strategy rollback (`canon strategies rollback`) | `application/vnd.canon.strategy-rollback+json` | `strategy` (`strategy_id`), `reason_digest` (`sha256` of `--reason`) (replaces `canon-learning-approval-v1` rollback bytes) | `StrategyItem.rollback.envelope` (`.canon/ledger/kind=strategy_item/`, replacing the signature-only hash) |

- Payload printers: `canon evidence approval-payload` and `canon strategies approval-payload` (extended with `--rollback --reason <text>`) print the JCS statement, base64 PAE bytes and an example signing command (`openssl pkeyutl -sign -rawin -inkey <key> -in <file>`). They take `--meaning` (default `approval`), `--signer`, `--signed-at` and `--fingerprint`. Canon never reads a private key and never signs.
- Signer list: the file named by `approval.allowed_signers` in `.canon/policy.yaml` is now JSON validated by `allowed-signers.schema.json`: entries of `principal`, `algorithm: "ed25519"` and `public_key` (base64 SubjectPublicKeyInfo DER). The fingerprint is `sha256:` followed by the lowercase hex SHA-256 of that DER (D3).
- Signature intake (`--signature-file` on risk approval/rollback, `signature` in promotion approval file): accepts 64-byte raw Ed25519 bytes or standard base64 decoding to 64 bytes. Canon verifies: (1) signer list has an entry whose `principal` equals `signer` and the command's `--actor`/`--approver`; (2) `key.fingerprint` equals that entry's SPKI DER fingerprint; (3) Ed25519 signature verifies over the PAE bytes. On acceptance, Canon stores the full envelope durably with `keyid = fingerprint` and emits a `digital signature validation` preservation event via F6's atomic operation journal.
- `canon gate check` enumerates ALL three durable envelope locations (`EvidenceRecord.approval.envelope`, `StrategyItem.promotion_approval.envelope`, `StrategyItem.rollback.envelope`) and runs full offline verification against `approval.allowed_signers` for every stored envelope:
  1. verify DSSE envelope structure, base64 decoding and exact `payloadType` for its storage location (failure → blocking `approval-envelope-malformed`);
  2. parse the JCS `payload` into the location's typed statement, verify `meaning == "approval"`, `signatures[0].keyid == payload.key.fingerprint`, `payload.key.algorithm == "ed25519"`, and `approval.allowed_signers` lists `payload.signer` with that SPKI DER fingerprint;
  3. verify the Ed25519 signature over `DSSEv1` PAE(`payloadType`, `payload`);
  4. verify all operation bindings against the enclosing record (preventing envelope transplant):
     - risk approval (`risk.rs`): `payload.signer == approval.approver`, `payload.signed_at == approval.at`, `payload.role == "human"`, `payload.subject`, `payload.project`, `payload.artifact_sha`, `payload.run`, and normalized `payload.surface`/`payload.effects` match the enclosing `EvidenceRecord` and git-derived surfaces;
     - strategy promotion: `payload.strategy == strategy_id`, `payload.evaluation_digest` matches the promotion's evaluation digest, `payload.approver_role == "human"`, and `payload.signer == promotion_approval.approver`;
     - strategy rollback: `payload.strategy == strategy_id`, `payload.reason_digest == sha256(rollback.reason)`, and `payload.signer == rollback.actor`.
  - a retired SSH approval counts zero credit and reports advisory `approval-signature-retired`;
  - any signature, signer, key, meaning, or operation-binding failure fails closed as blocking `approval-signature-invalid`;
  - any corrupt or non-conforming stored DSSE envelope fails closed as blocking `approval-envelope-malformed`.
- Refusals (each writes nothing; deliberate code alignments relative to 0.57 are marked *aligned* or *new reason*):

  | condition | risk approval | strategy rollback | strategy promotion |
  | --- | --- | --- | --- |
  | armored SSH signature | `EVIDENCE_APPROVAL_INVALID` (`SSH_SIGNATURE_RETIRED`) | `STRATEGY_SIGNATURE_INVALID` (`SSH_SIGNATURE_RETIRED`) | `STRATEGY_PROMOTION_INVALID` (`SSH_SIGNATURE_RETIRED`, *new reason*) |
  | no signer list configured | `EVIDENCE_APPROVAL_INVALID` (`VERIFIER_REQUIRED`, *aligned*) | `STRATEGY_VERIFIER_REQUIRED` | `STRATEGY_PROMOTION_INVALID` (`VERIFIER_REQUIRED`, *new reason*) |
  | signer list unreadable (OS error) | `CONFIG_DENIED` / `CONFIG_UNAVAILABLE` (*aligned*) | `CONFIG_DENIED` / `CONFIG_UNAVAILABLE` | `CONFIG_DENIED` / `CONFIG_UNAVAILABLE` (*aligned*) |
  | signer list not JSON or breaks schema | `CONFIG_INVALID` (`POLICY`, *aligned*) | `CONFIG_INVALID` (`POLICY`) | `CONFIG_INVALID` (`POLICY`, *aligned*) |
  | empty signature input | `EVIDENCE_APPROVAL_INVALID` (`SIGNATURE_REQUIRED`, *aligned*) | `STRATEGY_SIGNATURE_REQUIRED` | `STRATEGY_PROMOTION_INVALID` (`SIGNATURE_REQUIRED`, *new reason*) |
  | malformed base64 or wrong byte length (≠ 64B) | `EVIDENCE_APPROVAL_INVALID` (`SIGNATURE_MALFORMED`, *new reason*) | `STRATEGY_SIGNATURE_INVALID` (`SIGNATURE_MALFORMED`, *new reason*) | `STRATEGY_PROMOTION_INVALID` (`SIGNATURE_MALFORMED`, *new reason*) |
  | signer not listed or fingerprint mismatch | `EVIDENCE_APPROVAL_INVALID` (`SIGNER_DENIED`, *aligned*) | `STRATEGY_SIGNER_DENIED` | `STRATEGY_PROMOTION_INVALID` (`SIGNER_DENIED`, *new reason*) |
  | signature fails verify or wrong algorithm | `EVIDENCE_APPROVAL_INVALID` (`SIGNATURE_MISMATCH`) | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_PROMOTION_INVALID` (`SIGNATURE_INVALID`, *new reason*) |
  | `meaning` other than `approval` | `EVIDENCE_APPROVAL_INVALID` (`MEANING_NOT_AUTHORIZING`) | `STRATEGY_SIGNATURE_INVALID` (`MEANING_NOT_AUTHORIZING`) | `STRATEGY_PROMOTION_INVALID` (`MEANING_NOT_AUTHORIZING`, *new reason*) |

- Golden tests pin the PAE bytes of one statement of each kind. Public Sigstore (Fulcio, Rekor) is not used.

Code map: `crates/canon-model/src/approval.rs` (DSSE statements, PAE, envelope); `crates/canon-gate/src/approval.rs` (in-process Ed25519 verifier replacing `ssh-keygen`), `risk.rs`, `policy.rs` (JSON signer list); `crates/canon-cli/src/evidence.rs`, `learn.rs` (`rollback_refusal`, `approval-payload` rollback branch); `crates/canon-learn/src/promotion/{evaluation.rs,promote.rs,rollback.rs}`; `EvidenceApproval` and `StrategyItem` (`records.rs`); `crates/canon-cli/src/cli_error.rs`.

### F6 Preservation events on the unified operation journal

Breaking: a fifteenth closed record kind, `preservation_event` (generation 1, `candidate` in `kinds.json`), records all four PREMIS 3.0 preservation events under one atomic lock-and-journal protocol.

- A `preservation_event` record carries the 0.58a envelope (`digest`, `authority`, `schema: 1`) plus `event_type`, `outcome` (`success`; `failure` reserved for future writers), `detail` (one line), `objects` (each `{ ref, digest }`), `operation_id` (ULID) and optional `idempotency_key`.
- `event_type` is a closed set of PREMIS 3.0 event-type labels (`id.loc.gov/vocabulary/preservation/eventType`):

  | canon action | PREMIS label (LOC code) | written by |
  | --- | --- | --- |
  | policy takes effect | `policy assignment` (poa) | `canon policy approve`, and `canon briefs approve` when it co-approves the policy |
  | DSSE signature validated | `digital signature validation` (dig) | `canon evidence add` (risk approval), `canon strategies promote`, `canon strategies rollback` |
  | records migrated | `migration` (mig) | `canon migrate --commit` |
  | fixity verified before migration | `fixity check` (fix) | `canon migrate --commit` |

  Work events (reviews, evidence judgments, findings, change decisions) stay in their own kinds with `activity` (0.58a F1). `creation`, `message digest calculation`, `digital signature generation`, `redaction`, read-only commands (`canon gate check`) and refused runs write no `preservation_event`.
- Unified lock-and-journal protocol across all five non-migrate emitters (`canon policy approve`, `canon briefs approve` co-approving policy, `canon evidence add` risk approval, `canon strategies promote`, `canon strategies rollback`) and `canon gate promote`:
  - Every emitter and `canon gate promote` acquires `PLAN_LOCK` (`Holds::Always`); contending callers fail fast with `REPO_LOCK_UNAVAILABLE` and write nothing.
  - Step 0 (reconcile prior crashes before any no-op check or new write): scan `.canon/migrate/ops/`, `.canon/ledger/_staging/kind=preservation_event/`, and promoted `.canon/ledger/kind=preservation_event/` (matching by `operation_id`). Every op-journal `.canon/migrate/ops/<operation_id>.json` stores the complete self-contained replay payload for each target (not hashes alone: exact target file bytes or parquet/SQLite mutation payload, plus both `before_sha256` and `after_sha256`) across all outputs — including multi-output operations (`strategies promote`: `StrategyItem` ledger record + parquet strategy store + `<learn.strategies_root>` active markdown file; `strategies rollback`: `StrategyItem` ledger record + parquet lifecycle/demotion + `<learn.strategies_root>` `rolled_back` markdown file; `briefs approve` with policy co-approval: `change_state` `approved` + `.canon/policy.approval.json` + `brief.md` display line):
    - if ALL durable outputs in the op-journal match their `after_sha256` AND a promoted `preservation_event` with that `operation_id` ALREADY exists (crash after promotion and before op-journal deletion): remove any leftover staged duplicate and remove `.canon/migrate/ops/<operation_id>.json` (with `sync_dir`) without promoting a second event;
    - if ALL durable outputs match their `after_sha256` and the event is still staged: promote the staged `preservation_event` to `.canon/ledger/kind=preservation_event/` and remove `.canon/migrate/ops/<operation_id>.json` (with `sync_dir`);
    - if SOME durable outputs match `after_sha256` and the rest still match `before_sha256` (crash mid-multi-output write): replay the remaining target payloads from the op-journal via `write_atomic` (with ancestor `sync_dir`), verify every target matches `after_sha256`, and ONLY then promote the staged `preservation_event` (if not already promoted) and remove the op-journal;
    - if NO durable output matches `after_sha256` (all still at `before_sha256`) and no event was promoted: discard the orphaned staged `preservation_event` and op-journal with a warning;
    - if any target matches NEITHER `before_sha256` NOR `after_sha256`: refuse with `PLAN_STALE` reason `JOURNAL_MISMATCH` and write nothing.
  - Step 1 (idempotency & stage): if `--idempotency-key <key>` matches an already-promoted `preservation_event`, return unchanged without writing a second event. Otherwise draw a fresh `operation_id`, stage the `preservation_event` in `.canon/ledger/_staging/`, and `write_atomic` (with ancestor `sync_dir`) the complete self-contained target replay manifest (`before_sha256`, `after_sha256`, and replay payloads) to `.canon/migrate/ops/<operation_id>.json` (for policy approvals this also guarantees a superseding approval never erases an unpromoted earlier approval's witness).
  - Step 2 (write all durable outputs): apply every target in the manifest via `write_atomic` (with ancestor `sync_dir`) and SQLite/parquet commit carrying `operation_id`.
  - Step 3 (promote & clean): once every target is durable, promote the staged `preservation_event` to `.canon/ledger/kind=preservation_event/` and remove `.canon/migrate/ops/<operation_id>.json` (with `sync_dir`).
- `canon migrate --commit` writes its `fixity check` and `migration` events inside F3's migration journal.
- `canon gate check` verifies every durable output carrying an `operation_id` and any remaining `.canon/migrate/ops/` witness has a promoted `preservation_event`; any missing event is reported as advisory `preservation-event-missing`.
- `canon query --kind preservation_event` lists the events, and `canon context` and `kinds.json` publish the kind (including its PREMIS mapping).

Code map: `RecordKind::PreservationEvent` (`crates/canon-model/src/envelope.rs`, `records.rs`, `layout.rs`, `gen.rs`, `schema_export.rs`); `crates/canon-cli/src/write_lock.rs` (`PLAN_LOCK`); `policy_approval.rs`, `brief_approve.rs`, `evidence.rs`, `learn.rs`, `migrate.rs`, `gate.rs`.

### F7 Consumer compatibility, kind registry and release checklist

- Contracts changed in 0.58b, listed under `Breaking` in release notes:
  - admission gate: `MIGRATION_REQUIRED` on unmigrated repos, `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`) on unfinished journals;
  - storage & digests: `.canon/format` (`0.58`), rewritten record filenames/digests, retired `approval-relay.json`, `.canon/history/0.57/` SSH originals, `preservation_event` (15th closed kind);
  - approvals: `change_state` `approved` with `supersedes` replaces `Approved:` lines as approval authority;
  - signatures: Ed25519 DSSE envelopes and `allowed-signers.schema.json` replace SSHSIG and OpenSSH allowed-signers text; structured refusal codes/reasons per F5 table.
- Schema stability authority in `kinds.json` (0.58a F4): every stable kind whose schema changes incompatibly in 0.58b (`change_state`, `evidence`, `strategy_item`) carries a new 0.58b decision reference distinct from 0.58a's `pr:262`, and `preservation_event` enters as `candidate` with its PREMIS mapping. `cargo xtask check-generated` and the git-tag stability test enforce this before release.
- Consumer compatibility classes verified before publication:
  - status and query readers (`canon status`, `canon query`): verified against both an unmigrated repo (`MIGRATION_REQUIRED`) and a migrated 0.58b repo (`change_state` `approved`, `preservation_event`, zero legacy generations);
  - `.canon/` digest/hash consumers: verified to recompute cleanly after `canon migrate` path/digest churn;
  - brief-body readers: verified on 0.58b `(approval)` display lines and display-only repair;
  - offline DSSE verifiers: verified against golden PAE vectors and `allowed-signers.schema.json` SPKI DER fingerprints;
  - shipped skills, docs and examples (`canon/skills/`, `docs/cli/canon.cli.json`, `packages/website/`): updated and audited for zero SSH/legacy instructions.

## Acceptance

==**Each scenario runs against a canon 0.58b build in a scratch repository, pairing one operation with its own refusal or interruption path.**==

- F1 Scenario: `canon status` in a 0.57-format repo, a 0.58a repo with unmigrated `Approved:` lines, `approval-relay.json` or 0.58a-generation `change_state`/`evidence`/`strategy_item` records, or a SQLite-only legacy `progress.db` repo refuses with `MIGRATION_REQUIRED`, while `canon gate promote` runs. Failure path: with `.canon/format` present alongside an unfinished `.canon/migrate/journal.json`, ordinary commands refuse with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`).
- F1 Scenario: a fresh `canon init` writes `.canon/format`, and deleting `.canon/format` from an already-migrated repo with no legacy content lets the next writing command recreate it without migration. Failure path: in remote mode with an unpublished migration commit, ordinary commands stay refused, `canon remote publish` recognizes an already-pushed `migration_commit_sha` tip idempotently, and refuses with `REMOTE_DIVERGED` if the remote records branch moved elsewhere.
- F2 Scenario: preview (`canon migrate`) prints category counts and `planDigest` writing nothing; direct `canon migrate --commit --plan-digest <d>` writes `authority: decision:direct`, and relayed `--relayed-via` writes `on_behalf_of` and `quoted_from` on the `migration` event; afterwards `canon gate check` exits 0 and a second run is a no-op. Failure path: missing `--plan-digest` (`INPUT_INVALID`), changed repo (`PLAN_STALE`), dirty `.canon/` (`MIGRATION_CONFLICT`), staged records (`STAGED_RECORDS`), remote drafts (`REMOTE_DRAFTS`), held lock (`REPO_LOCK_UNAVAILABLE`), missing/bad `--relay-ref` (`QUOTE_REQUIRED`/`QUOTE_INVALID`), or a bad pre-migration file digest (`FIXITY_FAILED`) each refuse and write nothing.
- F2 Scenario: all four reference classes — `checks` pins, legacy `EvidencePin`, finding `pointer` (`path`, `digest`, `/verdict` → `/verification`, including transitive chains where a current-generation finding points to a rewritten 0.58a record and another finding points to that finding), and `run_id`/`task_id`/`supersedes` — remap to a fixed point through `old_to_new` and resolve after `canon migrate`. Failure path: an unresolved, cyclic or ambiguous translated reference refuses with `MIGRATION_INVALID` (`REFERENCE_UNRESOLVED`) and automatically rolls back to the baseline.
- F2 Scenario: legacy approval fold preserves exact state across multiple `Approved:` lines (including a later-in-file non-selected line with a later timestamp placed before `selected` in `supersedes`), stale digest, `approved` tied with `reopened`/`deferred`/`dropped` at the same second, 0.58a format-2 `(digest, approved_at)` relay entries, and 0.57 source-only relay entries (`legacy_relay_ref`, no fabricated quote). Failure path: a 0.58a relayed `Approved:` line missing its format-2 relay entry refuses with `MIGRATION_INVALID` (`QUOTE_MISSING`), a corrupt `approval-relay.json` refuses with `RECORD_MALFORMED`, and a post-migration reading diverging from pre-migration state refuses with `APPROVAL_STATE_CHANGED` and rolls back cleanly.
- F2 Scenario: SSH approvals across evidence risk approvals, configured strategy promotion stores (`<learn.root>/strategies` and `<learn.strategies_root>`, preserving source visibility so git-tracked bytes copy to `.canon/history/0.57/` while gitignored/local-only bytes copy only to gitignored `.canon/learn/history/0.57/` and digest-only frontmatter records `bytes_unavailable: true`), and digest-only strategy rollbacks are inventoried and retired. Failure path: gitignored SSH files never appear in tracked `.canon/history/0.57/`, and where policy requires risk/strategy approval credit, retiring an SSH approval leaves `approval-signature-retired` and causes `canon gate check` to fail closed until re-signed with DSSE.
- F3 Scenario: stopping `canon migrate --commit` before and after each durable journal write, `write_atomic` (syncing newly created directories up to the pre-existing ancestor), SQLite transaction and remote push/acknowledgement resumes to the uninterrupted result byte for byte while tolerating unchanged baseline non-owned paths and migration control files under `.canon/migrate/`. Failure path: hand-modifying an owned file, owned `progress.db` row, or non-owned tracked `.canon/` file to unrecognized bytes between stop and resume refuses with `PLAN_STALE` (`JOURNAL_MISMATCH`) and writes nothing.
- F3 Scenario: `canon migrate --abort` from any injected stop or before git commit (and before remote publication) restores removed files from pinned `baseline_commit` (even if `HEAD` moved) and restores only owned `progress.db` rows while keeping unrelated rows, `.canon/migrate/` control paths and untracked files outside `.canon/` intact. Failure path: `--abort` with no journal refuses (`MIGRATION_CONFLICT`), `--abort` after `migration_commit_sha` already landed on the remote records branch refuses (`REMOTE_ALREADY_PUBLISHED`), and post-commit `git revert` + `--restore-progress` refuses (`JOURNAL_MISMATCH`) if intervening writes modified owned `progress.db` rows.
- F4 Scenario: direct, relayed and delegated `canon briefs approve` write `change_state` `approved` records chained by `supersedes`, display `(approval)` on `Approved:`, preserve conditional policy co-approval (`policy_plan`), and reconcile crashes between record write, policy co-approval and display line via the op-journal without appending a second approval record. Failure path: a hand-added `Approved:` line counts as unapproved; two heads, a missing `supersedes` target, or a `supersedes` cycle fails `canon gate check` with `change-state-fork`; any `on_behalf_of` record missing `quoted_from` fails as `RECORD_MALFORMED` (`QUOTE_MISSING`).
- F5 Scenario: Ed25519 DSSE risk approvals, strategy promotions and strategy rollbacks (signed over `approval-payload` PAE bytes, raw or base64 64-byte signatures) verify in process, store durable envelopes in their ledger records, pass full `canon gate check` re-verification (payload, meaning, signer/key, signature, and operation bindings), and match golden PAE vectors. Failure path: every row of the F5 refusal table for all three commands returns its exact code and reason writing nothing, a transplanted valid envelope from another subject/strategy/commit or with non-authorizing meaning fails `canon gate check` with `approval-signature-invalid`, and a corrupt envelope fails with `approval-envelope-malformed`.
- F6 Scenario: all four PREMIS events (`policy assignment`, `digital signature validation`, `migration`, `fixity check`) are emitted and listed by `canon query --kind preservation_event`; stopping any single- or multi-output emitter (`strategies promote`, `strategies rollback`, `briefs approve` with policy co-approval) mid-write replays the remaining target payloads from the op-journal in Step 0 before promoting the event, stopping after event promotion and before op-journal deletion cleans up idempotently without duplicating the event, and `--idempotency-key` prevents duplicate events while superseding policy approvals preserve earlier witnesses. Failure path: a refused run writes no event, a contending caller gets `REPO_LOCK_UNAVAILABLE`, a partial output with unrecognized bytes fails with `JOURNAL_MISMATCH` without promoting a success event, an invalid `event_type` fails read as malformed, and a missing event reports `preservation-event-missing`.
- F7 Scenario: `kinds.json` lists fifteen closed kinds (`preservation_event` as `candidate` with PREMIS mapping) and assigns a distinct 0.58b decision reference to every 0.58b-changed stable kind; mixed-cutover, migrated-repo, and skills/docs audits pass. Failure path: reusing 0.58a's decision reference for a 0.58b incompatible schema change fails the stability test.

## Questions and assumptions

Decided:

- Split: 0.58a (`canon-0-58-format`) ships the envelope, relayed provenance, evidence split, `kinds.json` and JSON Pointers; 0.58b (`canon-0-58b-migrate-dsse`) ships `canon migrate`, crash-safe recovery, approval records, Ed25519 DSSE signatures, and `preservation_event` (all four PREMIS events on one atomic journal).
- D1: brief and policy approvals stay unsigned and trusted by path (direct, relayed `quoted_from`, or delegated plan review).
- D3: Ed25519 SPKI DER `sha256:<hex>` fingerprint as DSSE `keyid`.
- Single signature cutover: no dual SSH + DSSE acceptance period.

Assumptions:

- Signers generate Ed25519 keys with standard tooling (such as OpenSSL `pkeyutl -sign -rawin`); `ssh-keygen` produces SSHSIG blobs, which this release retires.
- 0.58a ships first; this change builds on 0.58a's envelope, neutral `quoted_from.source` grammar, `kinds.json` and finding `--pointer` contract.

Questions:

- None open for scope; the exact 0.58b decision reference recorded in `kinds.json` is set to this change's PR reference (`pr:<N>`) once the PR is opened.

## Out of scope

- The 0.58a record envelope, relayed-decision provenance, verification/validation split, base `kinds.json` and JSON Pointer locations (delivered in `canon-0-58-format`).
- Signing brief and policy approvals (D1).
- Deleting `.canon/history/0.57/` automatically; a later change may prune archived SSH originals once no audit needs them.
- Writing `creation`, `message digest calculation`, `digital signature generation` or `redaction` events, read-only events, or `outcome: failure` events.
- Public Sigstore (Fulcio, Rekor) integration.

## Materials

- Approved 0.58a brief: `.canon/changes/canon-0-58-format/brief.md`.
- Standards read: DSSE protocol 1.0.2 (`github.com/secure-systems-lab/dsse/protocol.md`), RFC 8785 (JCS), RFC 6901 (JSON Pointer), LOC PREMIS 3.0 event-type vocabulary (`id.loc.gov/vocabulary/preservation/eventType`), 21 CFR 11.50(b).
- Repository sources audited: `crates/canon-model/src/{approval.rs,envelope.rs,records.rs,layout.rs}`; `crates/canon-gate/src/{approval.rs,risk.rs,policy.rs,set_aside.rs}`; `crates/canon-store/src/{atomic.rs,file_lock.rs,sqlite_tier.rs,storage.rs}`; `crates/canon-learn/src/promotion/{evaluation.rs,promote.rs,rollback.rs}`; `crates/canon-cli/src/{run/entry.rs,migrate.rs,migrate_names.rs,migrate_pins.rs,migrate_briefs.rs,brief_approve.rs,change_state.rs,evidence.rs,learn.rs,cli_error.rs,remote/ops.rs}`.

Approved: journey 2026-12-17T09:50:27Z — "clean plan review: round 5 approve, no open blocker (review 01MA1PDCA8SZCVT51KZFSXEB7N)" (delegated to orchestrator secretariat-CRAB under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA1PDCA8SZCVT51KZFSXEB7N) (code tree d1f95cf197f2f3a245b8669f09a6c386894c8d9e) (brief sha256:090f7e265bc835366ef5518f4114120ad24a026b0841b2bbd5ef364bcdfc844a)
