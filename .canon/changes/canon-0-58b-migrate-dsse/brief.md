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

- `canon migrate` rewrites every older ledger, archive and `progress.db` record to the current generation with `digest` and `authority: unrecorded`, translates every reference (`checks`, legacy `EvidencePin`, finding `pointer` and `digest`), folds `Approved:` lines and `approval-relay.json` into `change_state` approval records, inventories and retires SSH approvals across evidence and strategies, and writes `fixity check` and `migration` events.
- Every mutation is protected by an `fsync`-backed journal with before/after file and SQLite row fingerprints, pinned baseline commit and owned-only resume/abort reconciliation.
- A brief's approval is a `change_state` record `approved` chained with `supersedes`; the `Approved:` line stays as human-readable display preserving `(approval)` and conditional policy co-approval.
- Signed risk approvals, strategy promotions and strategy rollbacks are Ed25519 DSSE envelopes verified in process against a JSON signer list (`allowed-signers.schema.json`), stored durably in all three places and re-verified by `canon gate check`. SSH signatures are refused.
- A fourteenth closed record kind, `preservation_event`, records `policy assignment`, `digital signature validation`, `migration` and `fixity check` events using one unified lock-and-journal protocol.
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
    - a ledger or archive record below the 0.58a generation;
    - a `progress.db` row below the 0.58a generation (including a SQLite-only legacy repo);
    - a brief `Approved:` line with no backing `change_state` `approved` record (including a 0.58a repo with only current-generation records);
    - an `approval-relay.json` file;
    - an SSH-signed approval in evidence records or strategy promotion/rollback stores.
  - A repository with no `.canon/format` and none of the unmigrated items above needs no migration; the next writing command writes `.canon/format` (recovery from accidental marker deletion).
- Allowed commands while gated:
  - `canon migrate` (preview, `--commit`, `--abort`, `--prune-backup`, `--restore-progress`);
  - `canon gate promote` (so staged records can be promoted before migration starts);
  - `canon remote publish` ONLY when resuming a journal-bound migration commit in remote mode (refused with `MIGRATION_CONFLICT` reason `REMOTE_DIVERGED` if the remote records branch moved away from the journal's pinned `remote_base_sha`, and refused for ordinary non-migration publishes while unmigrated);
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
  - every pre-0.58a record in `.canon/ledger/` and `.canon/archive/` rewritten at the current generation with `digest`, `authority: unrecorded` (an authority only `canon migrate` may write) and `activity` derived from its fields; evidence `verdict` becomes `verification` and review/acceptance `checks` pins rename accordingly;
  - SSH-signed approval inventory and retirement across all three sources:
    1. evidence risk approvals (`.canon/ledger/kind=evidence/` and `.canon/archive/kind=evidence/`): original file bytes copied unchanged to `.canon/history/0.57/<rel-path>` (never read by normal readers), rewritten record carries `approval.retired: { history_path, raw_sha256 }` and no signature;
    2. strategy promotion approvals (`.canon/learn/strategies/` and active git-tier strategy files): where inline or referenced SSH approval files exist in the repo, copy original bytes to `.canon/history/0.57/<rel-path>` and record `approval.retired: { history_path, raw_sha256 }`;
    3. strategy rollback records (`StrategyItem` / `RollbackRecord`): where legacy rollback stored only `approval_digest` without detached signature bytes in the repo, record `approval.retired: { legacy_approval_digest, bytes_unavailable: true }` so the retirement is accounted for in both the preview and the `migration` event;
  - one `change_state` `approved` record per `Approved:` line, retiring `approval-relay.json`;
  - `progress.db` rows rewritten to the current generation in one SQLite transaction;
  - one `fixity check` event and one `migration` event (F6), where `migration` carries the commit's authority/relay and lists every input sha256, output digest, history copy, unavailable-bytes retirement digest and unmatched `approval-relay.json` entry;
  - `.canon/format` last.
- Deterministic legacy approval selector and tie precedence (preserving exact 0.57/0.58a state):
  - Each `Approved:` line in `brief.md` becomes a `change_state` `approved` record carrying its original `at`, `approver`, `words`, `brief_digest`, `code_tree`, `authority: unrecorded`, `meaning: approval`, `activity: approval`, `legacy_line` (verbatim), plus `on_behalf_of`/`quoted_from` (when a matching `approval-relay.json` entry exists; otherwise relayed words stay legacy text and are never presented as a quote) and `review_id` (when delegated).
  - Effective line selection: the single line returned by `brief_approve::field(text, "Approved:")` is the selected line; any earlier non-selected `Approved:` lines are chained strictly BEFORE the selected line as historical entries so they never become the chain head.
  - Chronological fold and equal-timestamp tie rules: sort a change's existing `deferred`/`dropped`/`reopened` records and synthesized `approved` records by `at` ascending (never altering timestamps). When two records share the same timestamp:
    - `approved` vs `reopened`: `approved` sorts BEFORE `reopened` (matching `brief_approve.rs`'s `predates_reopening` rule that an approval at `<= reopened_since` is void, leaving `reopened` as head);
    - `approved` vs `deferred` or `dropped`: `approved` sorts BEFORE `deferred`/`dropped` (matching `set_aside.rs`, leaving the closed state as head);
    - two `approved` lines with equal `at`: non-selected line sorts BEFORE the selected line;
    - a stale-digest `Approved:` line stays as head with its older `brief_digest`, which F4 reads as unapproved because `brief_digest != current brief digest`.
  - Chain every record of the change with `supersedes` in this deterministic order; the resulting head matches 0.57/0.58a for every legitimate combination and tie.
- Only newly generated ULIDs and the two preservation-event timestamps derive deterministically from `planDigest`, so a clean rerun produces byte-identical outputs.
- Reference inventory and full `old_to_new` translation map:
  - During rewrite, `canon migrate` builds a complete map from every rewritten record's `(old_path, old_key, old_digest)` to `(new_path, new_key, new_digest)` plus field renames (`/verdict` → `/verification`).
  - It translates all four reference classes in the same run:
    1. review and divergence-acceptance `checks` pins (renaming `verdict` → `verification`), plus legacy `EvidencePin` `(key, digest)` entries reconciled through `old_to_new` into current `checks` pins;
    2. finding `review_id`, `scenario_ids`, AND 0.58a F5 finding `pointer` (`path`, target `digest` and RFC 6901 JSON Pointer e.g. `/verdict` → `/verification`);
    3. evidence `run_id` and `task_id`;
    4. `change_state` and approval records to their change, `brief_digest` and `supersedes` digest.
  - Before removing any input, `canon migrate` verifies every output `digest`, category counts, translated reference target and post-migration state equivalence (only the previewed SSH retirement credit may drop). Any state mismatch refuses with `MIGRATION_INVALID` reason `APPROVAL_STATE_CHANGED`; any unresolved or ambiguous reference refuses with `MIGRATION_INVALID` reason `REFERENCE_UNRESOLVED`. Either refusal triggers automatic rollback (F3).

Code map: `crates/canon-cli/src/migrate.rs`, `migrate_names.rs`, `migrate_pins.rs`, `migrate_briefs.rs`; `crates/canon-store` (`file_lock.rs`, `atomic.rs`, `sqlite_tier.rs`); `crates/canon-cli/src/approval_relay.rs` and `approval-relay.schema.json` (retired after fold).

### F3 Crash-safe journal, resume, abort and down path

- The journal is `.canon/migrate/journal.json` (gitignored). Every journal update is written to a temp file, `fsync`'d, atomically renamed into place, and its parent directory `fsync`'d BEFORE the corresponding mutation begins.
- The journal pins: `plan_digest`, `baseline_commit` (exact `HEAD` SHA at start), `baseline_tree` (`.canon/` tree SHA at `baseline_commit`), `remote_base_sha` (in remote mode), and every owned path and SQLite row intent:
  - file create/rewrite intent: `before_sha256` (`absent` or existing sha256) and `after_sha256`, transitioning `pending` → `written` after read-back verification;
  - file removal intent: `before_sha256` and `after_sha256: removed`, transitioning `pending` → `removed`;
  - SQLite `progress.db` intent: before opening the transaction, write and `fsync` `.canon/migrate/progress.db.before` and record `sqlite_migrating` with sorted owned before-row fingerprints (`(kind, id, digest, row_sha256)`) and planned after-row fingerprints; after commit, record `sqlite_written`;
  - remote publish intent (remote mode): `publish_pending` with the local records commit SHA until `canon remote publish` advances the remote records branch to match, then `complete`.
- Strict resume reconciliation: when `canon migrate --commit` finds an unfinished journal, it checks every owned file and every owned SQLite row against BOTH its recorded before-state and after-state. If an item matches its before-state, the mutation is applied; if it matches its after-state, it is already done. Any file under `.canon/` outside the journal, or any owned file or SQLite row matching NEITHER before-state NOR after-state, refuses with `PLAN_STALE` reason `JOURNAL_MISMATCH` and writes nothing (never overwriting unknown bytes).
- Strict `--abort` rollback: `canon migrate --abort` verifies all owned files and rows match recognized before/after states (else `JOURNAL_MISMATCH`), removes owned created files, restores owned removed/rewritten files from `baseline_commit` (never moving `HEAD`), and restores ONLY owned rows in `progress.db` from `.canon/migrate/progress.db.before` inside one SQLite transaction (preserving any unrelated rows added later), then removes the journal. An automatic Check-step rollback runs the same routine.
- Backup retention and post-commit down path:
  - After completion, `.canon/migrate/journal.json` (`state: complete`) is cleared automatically by the next writing command once `HEAD` has advanced past `baseline_commit` with `.canon/format` committed (and remote published, if remote). While `HEAD == baseline_commit` (uncommitted), `canon migrate --abort` still rolls back cleanly.
  - `.canon/migrate/progress.db.before` and its row-manifest remain retained until `canon migrate --prune-backup` is run. After the migration commit is reverted in git (`git revert <migration commit>`), `canon migrate --restore-progress` checks that no intervening writes modified owned `progress.db` rows since the migration commit (refusing with `JOURNAL_MISMATCH` if they did) and restores only the owned pre-migration rows so canon 0.58a can resume cleanly.
- Tests inject stops before and after every journal write, file mutation, SQLite transaction and remote publish, verifying byte-identical resume and baseline-identical abort across files and `progress.db` rows.

Code map: `crates/canon-cli/src/migrate.rs` (journal module); `crates/canon-store/src/atomic.rs` (`write_atomic` with `fsync` + dir sync) and `sqlite_tier.rs`.

### F4 Approval records

Breaking: brief approval is decided solely by `change_state` `approved` records; the `Approved:` line is human-readable display only.

- `canon briefs approve` writes a `change_state` record `approved` carrying `brief_digest`, `approver`, `words`, `meaning: approval`, `activity: approval`, `code_tree`, optional `review_id` (delegated), and 0.58a provenance (`authority`, plus `on_behalf_of` and `quoted_from` when relayed).
- Conditional policy co-approval is preserved identically to 0.57/0.58a (`policy_plan` in `brief_approve.rs`): direct and relayed `canon briefs approve` co-approve `.canon/policy.yaml` (and emit its `policy assignment` event via F6) unless `code_scopes` or `delegation` changed since the last approved policy; delegated `canon briefs approve` never approves the policy.
- After writing the approval record, `canon briefs approve` writes the `Approved:` display line in 0.58a's 21 CFR 11.50(b) format showing approver, UTC timestamp and meaning (`Approved: <name> <time> (approval) — "<words>" …`). If a crash stops between writing the record and updating `brief.md`, the approval still stands, `canon gate check` reports advisory `approval-line-missing`, and rerunning `canon briefs approve` repairs ONLY the missing display line without writing a second `change_state` record or advancing the `supersedes` chain.
- Every `change_state` record carries `supersedes`: the digest of the change's current head record, or absent for the first. Writers hold `PLAN_LOCK`, so each change forms one linear chain. Two heads, a missing `supersedes` target, or a cycle in `supersedes` is the blocking ledger violation `change-state-fork`.
- A change is approved if and only if its head `change_state` record is `approved` with `brief_digest` equal to the brief's current digest. All approval readers (ship guard, `canon evidence add`, `canon status`, `canon briefs get`, `canon gate check`, dashboard, `canon briefs approve`) read this record; a hand-added `Approved:` line with no backing record counts as unapproved.
- On read, a `change_state` record with `on_behalf_of` and no well-formed `quoted_from` is `RECORD_MALFORMED` (`QUOTE_MISSING`), except a migrated record with `authority: unrecorded` and `legacy_line`.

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
- `canon gate check` enumerates ALL three durable envelope locations (evidence risk approvals, strategy promotion approvals and strategy rollback records) and re-verifies every stored envelope offline against `approval.allowed_signers`:
  - a retired SSH approval counts zero credit and reports advisory `approval-signature-retired`;
  - a tampered or unverifiable DSSE envelope fails closed as blocking `approval-signature-invalid`;
  - a corrupt or non-conforming stored DSSE envelope fails closed as blocking `approval-envelope-malformed`.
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

Breaking: a fourteenth closed record kind, `preservation_event` (generation 1, `candidate` in `kinds.json`), records all four PREMIS 3.0 preservation events under one atomic lock-and-journal protocol.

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
  - Step 0 (reconcile prior crashes before any no-op check or new write): scan `.canon/migrate/ops/` and `.canon/ledger/_staging/kind=preservation_event/`. For each staged `preservation_event` with `operation_id`, if its durable output record carrying that `operation_id` exists (`.canon/policy.approval.json`, `EvidenceRecord.approval`, `StrategyItem.promotion_approval`, `StrategyItem.rollback`, or a matching op-journal witness in `.canon/migrate/ops/<operation_id>.json`), promote the event to `.canon/ledger/kind=preservation_event/` and remove the transient op-journal file once promoted; if no durable output or op-witness exists, discard the orphaned staged event with a warning.
  - Step 1 (idempotency & stage): if `--idempotency-key <key>` matches an already-promoted `preservation_event`, return unchanged without writing a second event. Otherwise draw a fresh `operation_id` and stage the `preservation_event` in `.canon/ledger/_staging/`.
  - Step 2 (write durable output + op witness): write the durable output carrying `operation_id` (and for policy approvals, `fsync` `.canon/migrate/ops/<operation_id>.json` so a superseding policy approval never erases an unpromoted earlier approval's witness).
  - Step 3 (promote & clean): promote the staged `preservation_event` to `.canon/ledger/kind=preservation_event/` and remove `.canon/migrate/ops/<operation_id>.json`.
- `canon migrate --commit` writes its `fixity check` and `migration` events inside F3's migration journal.
- `canon gate check` verifies every durable output carrying an `operation_id` and any remaining `.canon/migrate/ops/` witness has a promoted `preservation_event`; any missing event is reported as advisory `preservation-event-missing`.
- `canon query --kind preservation_event` lists the events, and `canon context` and `kinds.json` publish the kind (including its PREMIS mapping).

Code map: `RecordKind::PreservationEvent` (`crates/canon-model/src/envelope.rs`, `records.rs`, `layout.rs`, `gen.rs`, `schema_export.rs`); `crates/canon-cli/src/write_lock.rs` (`PLAN_LOCK`); `policy_approval.rs`, `brief_approve.rs`, `evidence.rs`, `learn.rs`, `migrate.rs`, `gate.rs`.

### F7 Consumer compatibility, kind registry and release checklist

- Contracts changed in 0.58b, listed under `Breaking` in release notes:
  - admission gate: `MIGRATION_REQUIRED` on unmigrated repos, `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`) on unfinished journals;
  - storage & digests: `.canon/format` (`0.58`), rewritten record filenames/digests, retired `approval-relay.json`, `.canon/history/0.57/` SSH originals, `preservation_event` (14th closed kind);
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

- F1 Scenario: `canon status` in a 0.57-format repo, a 0.58a repo with only unmigrated `Approved:` lines or `approval-relay.json`, or a SQLite-only legacy `progress.db` repo refuses with `MIGRATION_REQUIRED`, while `canon gate promote` runs. Failure path: with `.canon/format` present alongside an unfinished `.canon/migrate/journal.json`, ordinary commands refuse with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`).
- F1 Scenario: a fresh `canon init` writes `.canon/format`, and deleting `.canon/format` from an already-migrated repo with no legacy content lets the next writing command recreate it without migration. Failure path: in remote mode with an unpublished migration commit, ordinary commands stay refused and `canon remote publish` refuses with `REMOTE_DIVERGED` if the remote records branch moved from `remote_base_sha`.
- F2 Scenario: preview (`canon migrate`) prints category counts and `planDigest` writing nothing; direct `canon migrate --commit --plan-digest <d>` writes `authority: decision:direct`, and relayed `--relayed-via` writes `on_behalf_of` and `quoted_from` on the `migration` event; afterwards `canon gate check` exits 0 and a second run is a no-op. Failure path: missing `--plan-digest` (`INPUT_INVALID`), changed repo (`PLAN_STALE`), dirty `.canon/` (`MIGRATION_CONFLICT`), staged records (`STAGED_RECORDS`), remote drafts (`REMOTE_DRAFTS`), held lock (`REPO_LOCK_UNAVAILABLE`), missing/bad `--relay-ref` (`QUOTE_REQUIRED`/`QUOTE_INVALID`), or a bad pre-migration file digest (`FIXITY_FAILED`) each refuse and write nothing.
- F2 Scenario: all four reference classes — `checks` pins, legacy `EvidencePin`, finding `pointer` (`path`, `digest`, `/verdict` → `/verification`), and `run_id`/`task_id`/`supersedes` — remap through `old_to_new` and resolve after `canon migrate`. Failure path: an unresolved or ambiguous translated reference refuses with `MIGRATION_INVALID` (`REFERENCE_UNRESOLVED`) and automatically rolls back to the baseline.
- F2 Scenario: legacy approval fold preserves exact state across multiple `Approved:` lines, stale digest, `approved` tied with `reopened` at the same second (stays unapproved), and `approved` tied with `deferred`/`dropped` at the same second (stays closed). Failure path: a seeded fixture whose post-migration reading diverges from its pre-migration state refuses with `MIGRATION_INVALID` (`APPROVAL_STATE_CHANGED`) and rolls back cleanly.
- F2 Scenario: SSH approvals across evidence risk approvals, strategy promotion approvals and strategy rollback records are inventoried and retired (copying in-repo bytes to `.canon/history/0.57/` and recording `bytes_unavailable: true` for digest-only rollbacks). Failure path: where policy requires risk/strategy approval credit, retiring an SSH approval leaves `approval-signature-retired` and causes `canon gate check` to fail closed until re-signed with DSSE.
- F3 Scenario: stopping `canon migrate --commit` before and after each journal write, file mutation, SQLite transaction and remote publish resumes to the uninterrupted result byte for byte. Failure path: hand-modifying an owned file or owned `progress.db` row to unrecognized bytes between stop and resume refuses with `PLAN_STALE` (`JOURNAL_MISMATCH`) and writes nothing.
- F3 Scenario: `canon migrate --abort` from any injected stop or before git commit restores removed files from pinned `baseline_commit` (even if `HEAD` moved) and restores only owned `progress.db` rows while keeping unrelated rows and untracked files intact. Failure path: `--abort` with no journal refuses (`MIGRATION_CONFLICT`), and post-commit `git revert` + `--restore-progress` refuses (`JOURNAL_MISMATCH`) if intervening writes modified owned `progress.db` rows.
- F4 Scenario: direct, relayed and delegated `canon briefs approve` write `change_state` `approved` records chained by `supersedes`, display `(approval)` on `Approved:`, preserve conditional policy co-approval (`policy_plan`), and repair a missing display line without appending a second approval record. Failure path: a hand-added `Approved:` line counts as unapproved; two heads, a missing `supersedes` target, or a `supersedes` cycle fails `canon gate check` with `change-state-fork`; an unmigrated `on_behalf_of` record missing `quoted_from` fails as `RECORD_MALFORMED` (`QUOTE_MISSING`).
- F5 Scenario: Ed25519 DSSE risk approvals, strategy promotions and strategy rollbacks (signed over `approval-payload` PAE bytes, raw or base64 64-byte signatures) verify in process, store durable envelopes in their ledger records, pass `canon gate check` re-verification, and match golden PAE vectors. Failure path: every row of the F5 refusal table for all three commands returns its exact code and reason writing nothing, and a tampered or corrupt stored envelope fails `canon gate check` with `approval-signature-invalid` or `approval-envelope-malformed`.
- F6 Scenario: all four PREMIS events (`policy assignment`, `digital signature validation`, `migration`, `fixity check`) are emitted and listed by `canon query --kind preservation_event`; stopping any emitter after Step 1 or Step 2 recovers via Step 0 or `canon gate promote`, and `--idempotency-key` prevents duplicate events while superseding policy approvals preserve earlier witnesses. Failure path: a refused run writes no event, a contending caller gets `REPO_LOCK_UNAVAILABLE`, an invalid `event_type` fails read as malformed, and a missing event reports `preservation-event-missing`.
- F7 Scenario: `kinds.json` lists fourteen closed kinds (`preservation_event` as `candidate` with PREMIS mapping) and assigns a distinct 0.58b decision reference to every 0.58b-changed stable kind; mixed-cutover, migrated-repo, and skills/docs audits pass. Failure path: reusing 0.58a's decision reference for a 0.58b incompatible schema change fails the stability test.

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
