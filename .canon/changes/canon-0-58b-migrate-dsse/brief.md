---
kind: feature
touches: [deletion, contact]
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
    reason: "the second half of a breaking format cutover (guillotine #936): a crash-safe migration, approval records and DSSE, each with its refusals"
  - rule: "prose.length"
    section: "intent"
    reason: "one bullet per gap that 0.58a leaves on purpose"
  - rule: "prose.length"
    section: "outcome"
    reason: "one bullet per breaking behavior"
  - rule: "prose.length"
    section: "detail"
    reason: "the journal states, recovery rules, refusal tables and payload fields are spelled out so the implementer can check them off"
  - rule: "prose.length"
    section: "acceptance"
    reason: "one scenario with a failure path per behavior of each flow"
  - rule: "prose.sentence-length"
    section: "detail"
    reason: "the Code map lines list the files of each flow in one sentence each"
---
# canon 0.58b: migrate onto the 0.58 format, approval records and DSSE signatures

Source: nas:forca-storage/projects/pelago/2026-12-13-forca-pelago-integration/final-review/registry/canon-format.md (sections 5.5 and 6); guillotine #936 (split, D1 to D3 decided), #764 (DSSE in one cutover); change `canon-0-58-format` (0.58a) for the record format this change migrates onto.

## Intent

After 0.58a, canon writes records with `digest`, `authority` and `activity`, but three things stay as 0.57 left them:

- Records written before 0.58a keep their older generation, with no digest and no authority. A reader cannot check them the way it checks new ones.
- A brief's approval is a line in the brief, and the source of a relayed approval sits in a side file (`approval-relay.json`). The approval is not a record with a digest, an authority and a meaning.
- Signed approvals (risk approvals on evidence, strategy promotion and rollback) are SSH signatures over bytes canon lays out its own way, checked by running `ssh-keygen`. They name neither the key nor the algorithm, so no verifier but canon's can check them, delos's included.

## Desired outcome

==**One crash-safe `canon migrate` moves a repository's records and approvals onto the 0.58 format, and from 0.58b on, signed approvals are Ed25519 DSSE envelopes canon checks offline.**== There is no period in which canon accepts both signature formats (guillotine #764).

- `canon migrate` rewrites every older record at the current generation with `digest` and `authority: unrecorded`. It folds every `Approved:` line and `approval-relay.json` entry into approval records and writes one `migration` event. It can stop at any point and be resumed or undone.
- A brief's approval is a `change_state` record `approved`, read by every reader that decides approval. The `Approved:` line stays as the human-readable display.
- Signed approvals are DSSE envelopes with an Ed25519 signature over the JCS payload, checked by canon in process against a JSON signer list. SSH signatures are refused.
- A repository with 0.57-format content is refused every command except the migration and its preconditions until it migrates.

Every item above is a breaking change for a tool or a person that writes canon's records or signs approvals. Step detail marks each as Breaking.

## User flow

==**Each flow names what a user sees after it.**==

1. F1 A maintainer runs canon 0.58b in a repository with 0.57-format content → every command except `canon migrate`, `canon gate promote`, `canon init-check` and the commands that need no `canon.yaml` is refused with `MIGRATION_REQUIRED`.
2. F2 The maintainer previews and commits `canon migrate` → the records and approvals are rewritten, a `migration` event lists every input and output, and every approval, review and acceptance keeps its state.
3. F3 The migration stops partway (a crash, a refusal, a kill) → the next run resumes it, `canon migrate --abort` undoes it, and either way only files and rows the run owns are touched.
4. F4 A human approves a brief, or an agent relays or delegates the approval → canon writes an approval record that every reader decides by, and the `Approved:` line shows it.
5. F5 A human signs a risk approval, a strategy promotion or a strategy rollback → canon accepts an Ed25519 DSSE signature over the JCS payload and refuses an SSH signature.

## Step detail

==**0.58b is a cutover: canon reads one record format and one signature format after it, and `canon migrate` is the one bridge.**== Names follow guillotine #768: new gate rules are `<doc>/<kebab>` in a rule list, new error codes keep atip's upper-case form, and none has a `STD` prefix or a serial number. The schema changes are those #936 decided.

### F1 Migration required

Breaking: canon refuses repositories that have not migrated.

- `.canon/format` is a tracked one-line file, `0.58`. `canon init` writes it, and `canon migrate --commit` writes it last. In remote mode it is part of the records copy and of the records commit `canon remote publish` sends.
- A repository needs the migration when it has no `.canon/format` and holds any 0.57-format content:
  - a record below the 0.58a generation;
  - an `Approved:` line in a brief with no approval record behind it;
  - an `approval-relay.json` file;
  - an SSH-signed approval.
  An empty repository with none of these needs no migration, and the next writing command writes `.canon/format`.
- Such a repository refuses every command except `canon migrate`, `canon gate promote`, `canon init-check` and the commands that need no `canon.yaml`. The code is `MIGRATION_REQUIRED`, naming the first such file and the hint to run `canon migrate`. `canon gate promote` stays open so staged records can be promoted before the migration; they are then migrated with the rest.

Code map: the entry gate in `crates/canon-cli/src/run/entry.rs` and `context.rs`; `crates/canon-cli/src/init.rs` for `.canon/format`; `crates/canon-cli/src/remote` for the copy.

### F2 The migration

Breaking: every older record file is rewritten, its file name changes with its content, `approval-relay.json` is retired, and SSH-signed approvals stop counting.

- The preview (`canon migrate`, writes nothing) lists the work by category, and the plan digest covers all of it:
  - records rewritten, per kind, and `progress.db` rows, per kind;
  - approval records made from `Approved:` lines, per change;
  - `approval-relay.json` entries folded, and entries that match no line;
  - SSH-signed approvals retired: the one change of state the migration makes on purpose;
  - the state before the run, by the 0.57 rules: each change's approval state and approved digest, each review that counts, each divergence acceptance that covers, and each reference of the inventory below.
- The commit is `canon migrate --commit --plan-digest <d>`. It writes approval records in humans' names, so it takes `--approver`, `--note`, `--relayed-via` and `--relay-ref` (0.58a, F2). Refusals, each writing nothing:
  - no `--plan-digest`: `INPUT_INVALID` naming `--plan-digest`;
  - the plan recomputed differs from `--plan-digest`: `PLAN_STALE`;
  - `.canon/` has uncommitted changes, untracked files included: `MIGRATION_CONFLICT`;
  - `.canon/ledger/_staging/` holds records: `MIGRATION_CONFLICT` reason `STAGED_RECORDS` (run `canon gate promote` first);
  - the remote copy holds unpublished drafts: `MIGRATION_CONFLICT` reason `REMOTE_DRAFTS`;
  - another canon process holds the write lock: `REPO_LOCK_UNAVAILABLE`.
- What the run writes:
  - each record of `.canon/ledger/` and `.canon/archive/` below the current generation, at the current generation, with `digest`, `authority: unrecorded` and, where its kind has one, `activity` derived from its fields. `unrecorded` is an authority only `canon migrate` writes. An evidence `verdict` becomes `verification`, and review and acceptance `checks` pins get the same rename;
  - each SSH-signed approval: the input file's bytes copied unchanged to `.canon/history/0.57/<its path>`, which no reader reads, and the rewritten record with `approval.retired` (that path and its raw sha256) and no signature;
  - one approval record per `Approved:` line (F4);
  - the `progress.db` rows at the current generation, in one SQLite transaction;
  - a `fixity check` event and one `migration` event. The `migration` event carries the commit's own relay (`on_behalf_of`, `quoted_from`). Its `objects` list every input with its raw sha256, every output with its `digest`, the history copies, and the content of every `approval-relay.json` entry that matched no line;
  - `.canon/format`, last.
- Each `Approved:` line becomes a `change_state` record `approved` with the line's own time, approver, words, digest and code tree, `authority: unrecorded`, `meaning: approval`, and `legacy_line` (the whole line, verbatim).
  - A `(relayed by …)` line also has `on_behalf_of`. It has `quoted_from` (source, tool, words as `exact`) only when `approval-relay.json` holds a reference for its digest; otherwise the words stay legacy text and are not presented as a quote.
  - A `(delegated to … after review …)` line keeps its `review_id`.
  - The records of one change, the new and the existing `deferred`, `dropped` and `reopened` ones, are chained with `supersedes` (F4) in the order the 0.57 rules read them, so the 0.58 reading of every change equals its 0.57 state, equal times included. No time is changed.
- Only the ULIDs of new records and the times of the two events derive from the plan digest, so a rerun writes the same files.
- Reference inventory. The run checks each kind of reference before and after, and every one must resolve to the same target:
  - review and acceptance `checks` pins to the scenario's latest judgments;
  - legacy `EvidencePin` keys, read only by `canon migrate`;
  - finding `review_id` to its review, finding `scenario_ids`, and finding `pointer` (`digest`, `path` and RFC 6901 JSON Pointer into a committed record, introduced by 0.58a F6): when `canon migrate` rewrites a finding's target record, it remaps in the same run the finding's stored target `digest`, `path` and JSON Pointer (e.g. `/verdict` → `/verification` when a field renames), and verifies every pointer still resolves after the run;
  - evidence `run_id` and `task_id`;
  - `change_state` and approval records to their change and brief digest.
  No record references another by file path alone without being remapped by this inventory, so renamed and rewritten files break no reference. Outside canon, atip's status digest and effectrum's `inputsDigest` cover `.canon/` files and change with the migration; both are recomputed on their next run.
- Check, before anything is removed: every `digest` verifies and the counts per category equal the preview's. Compared with the state before the run, the only difference is the SSH approval credit the preview listed. Every change's approval state and approved digest are the same, every counting review still counts, every covering acceptance still covers, and every reference resolves. Any other difference refuses with `MIGRATION_INVALID` reason `APPROVAL_STATE_CHANGED` or `REFERENCE_UNRESOLVED`. canon then rolls the run back (F3) and leaves the repository as it was.
- A record whose file name digest does not match its body is refused at the start with `MIGRATION_INVALID` reason `FIXITY_FAILED`, listing the files, before anything is written.

Code map: `crates/canon-cli/src/migrate.rs` with a new step module beside `migrate_names.rs` and `migrate_pins.rs`; `migrate_briefs.rs` for the `Approved:` lines; `crates/canon-store` for the write lock and the progress store; `crates/canon-cli/src/approval_relay.rs` (removed after the fold) and `approval-relay.schema.json` (removed).

### F3 Stop, resume, abort, down path

- The journal is `.canon/migrate/journal.json`, ignored by git, written with an atomic rename. It holds the plan digest, the state before the run, and every path and row set the run owns. Each mutation is recorded as an intent before it happens:
  - writing an output: `writing` with the output path and its `digest`, then `written` after it is read back and verified;
  - removing an input: `removing` with the input path and its raw sha256, then `removed`;
  - the `progress.db` transaction: a copy `.canon/migrate/progress.db.before` first, then `rows-written`.
- Resume. A run that finds the journal resumes its plan. For each intent it reconciles what is on disk against both sides: an output that is missing or fails its `digest` is written again, and an input still present with its sha256 is removed again. Any change under `.canon/` that the journal does not own, or an input whose sha256 differs from the journal's, refuses with `PLAN_STALE` reason `JOURNAL_MISMATCH`.
- `canon migrate --abort` with a journal reconciles each intent the other way. It removes every owned output, restores every removed input from HEAD, restores `progress.db` from its copy, and removes the journal. It touches no path the journal does not own. A refusal in the Check step runs the same rollback itself.
- After a completed run the journal stays, in state `complete`, until the next canon command that writes finds the working tree committed. While it stays, `canon migrate --abort` undoes the run the same way.
- After the migration is committed in git: `git revert` of that commit, `progress.db` restored from `.canon/migrate/progress.db.before`, and canon 0.58a. In remote mode, also a revert of the records commit on the records branch. canon 0.58a does not read 0.58b's approval records or DSSE envelopes.
- Tests inject a stop between every mutation and its journal update, and after each, for each kind of output. Resume and abort from each stop give, byte for byte, the uninterrupted result and the baseline, the `progress.db` rows included.

Code map: `crates/canon-cli/src/migrate.rs`; the journal beside the step modules; `crates/canon-store` for atomic writes.

### F4 Approval records

Breaking: approval is decided by records; the `Approved:` line is display only.

- `canon briefs approve` writes a `change_state` record `approved` with `brief_digest`, approver, words, `meaning: approval`, `activity: approval`, `code_tree` and, delegated, `review_id`. Its `authority` and provenance follow 0.58a: direct, relayed with `on_behalf_of` and `quoted_from`, or delegated with `delegation:…`. Then it writes the `Approved:` line. If a stop leaves the record without its line, the approval stands; `canon gate check` reports the advisory `approval-line-missing`, and the next `canon briefs approve` of the digest writes the line.
- Every `change_state` record carries `supersedes`: the digest of the change's current record, or nothing for the first. The current state is the record no other supersedes, and writers hold the write lock, so the chain has one head. Two heads, or a `supersedes` that names no record of the change, is the blocking ledger violation `change-state-fork`.
- A change is approved when its current record is `approved` with a `brief_digest` equal to the brief's digest now. The readers that decide approval read it this way: the ship guard, `canon evidence add`, `canon status`, `canon briefs get`, the gate, the dashboard and `canon briefs approve`. An `Approved:` line with no record behind it counts as no approval.
- On read, a record with `on_behalf_of` and no well-formed `quoted_from` is malformed, except a migrated record with `authority: unrecorded` and `legacy_line`.

Code map: `ChangeDecision` and `ChangeState` (`crates/canon-model/src/records.rs`); `brief_approve.rs`, `change_state.rs` and `status.rs` in `crates/canon-cli/src`; the approval readers in `canon-gate` (`set_aside.rs`, the ship guard) and `canon-ingest` (the brief parser stops deciding approval); the dashboard's briefs page.

### F5 DSSE signatures

Breaking: SSH signatures, the `canon-approval-v1` and `canon-learning-approval-v1` namespaces, the `ssh-keygen` subprocess and the OpenSSH allowed-signers format are removed in this release.

- A signed approval is a DSSE envelope (DSSE 1.0.2): `payloadType`, `payload` (base64) and `signatures` (`keyid`, `sig`). The signature is Ed25519 over the DSSE pre-authentication encoding (PAE) of `payloadType` and the payload; no other algorithm is accepted.
- The payload is the JCS form of a statement. Every statement holds `signer` (the principal), `signed_at`, `meaning` and `key` (`algorithm: ed25519`, `fingerprint`), and keeps everything its signature binds today:

  | approval | payloadType | fields beyond the common four |
  | --- | --- | --- |
  | risk approval on evidence | `application/vnd.canon.risk-approval+json` | `subject`, `project`, `artifact_sha`, `run`, `surface` and `effects` (sorted sets), `role` |
  | strategy promotion | `application/vnd.canon.strategy-promotion+json` | `strategy`, `evaluation_digest`, `approver_role` (`human`) |
  | strategy rollback | `application/vnd.canon.strategy-rollback+json` | `strategy`, `reason_digest` |

- Only `meaning: approval` authorizes. Another meaning is refused at intake for all three, with the reason `MEANING_NOT_AUTHORIZING`.
- `canon evidence approval-payload` and `canon strategies approval-payload` print the payload, the PAE bytes (base64) and the signing command (`openssl pkeyutl -sign -rawin -inkey <key> -in <file>`). They take `--meaning` (default `approval`). `canon strategies approval-payload` gains `--rollback --reason <text>` for a rollback, which no command prints today. canon never reads a private key and never signs.
- `--signature-file` (risk approval, rollback) and the approval file's `signature` (promotion) take the 64-byte Ed25519 signature, raw or base64. canon checks it offline, in process, then stores the whole envelope in the record with `keyid` set to the fingerprint, and writes the `digital signature validation` event. The checks:
  1. the signer list has an entry whose `principal` equals the statement's `signer` and the command's approver or actor;
  2. that entry's fingerprint equals `key.fingerprint`;
  3. the signature verifies over the PAE bytes with that entry's key.
- The signer list is the file `approval.allowed_signers` names, now JSON with the committed schema `allowed-signers.schema.json`: entries of `principal`, `algorithm: ed25519` and `public_key` (base64 SubjectPublicKeyInfo DER). The fingerprint is `sha256:` and the hex SHA-256 of that DER (guillotine #936, D3).
- `canon gate check` verifies every stored envelope again, as it re-verifies risk approvals today. A retired SSH-signed approval counts zero and is reported as `approval-signature-retired`.
- Refusals keep today's codes, and each writes nothing:

  | condition | risk approval | strategy rollback | strategy promotion |
  | --- | --- | --- | --- |
  | armored SSH signature | `EVIDENCE_APPROVAL_INVALID` reason `SSH_SIGNATURE_RETIRED` | `STRATEGY_SIGNATURE_INVALID` reason `SSH_SIGNATURE_RETIRED` | `STRATEGY_PROMOTION_INVALID` reason `SSH_SIGNATURE_RETIRED` |
  | no signer list configured | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_VERIFIER_REQUIRED` | `STRATEGY_PROMOTION_INVALID` reason `VERIFIER_REQUIRED` |
  | signer not listed, or fingerprint mismatch | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_SIGNER_DENIED` | `STRATEGY_PROMOTION_INVALID` reason `SIGNER_DENIED` |
  | signature does not verify, or another algorithm | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_PROMOTION_INVALID` reason `SIGNATURE_INVALID` |
  | a meaning other than `approval` | `EVIDENCE_APPROVAL_INVALID` reason `MEANING_NOT_AUTHORIZING` | `STRATEGY_SIGNATURE_INVALID` reason `MEANING_NOT_AUTHORIZING` | `STRATEGY_PROMOTION_INVALID` reason `MEANING_NOT_AUTHORIZING` |
  | signer list not JSON or breaks its schema | `CONFIG_INVALID` reason `POLICY` | `CONFIG_INVALID` reason `POLICY` | `CONFIG_INVALID` reason `POLICY` |

- Golden tests pin the PAE bytes of one statement of each kind. Public Sigstore (Fulcio, Rekor) is not used.

Code map: `crates/canon-model/src/approval.rs` (statements and PAE); `crates/canon-gate/src/approval.rs` (the `ssh-keygen` verifier, replaced by an in-process Ed25519 verifier from a maintained crate), `risk.rs` and `policy.rs` (the signer file); `crates/canon-cli/src/evidence.rs` and `learn.rs` (`rollback_refusal`); `crates/canon-learn/src/promotion/evaluation.rs`, `promote.rs` and `rollback.rs`; `EvidenceApproval` (`records.rs`); the code tables in `crates/canon-cli/src/cli_error.rs`.

## Acceptance

==**Each scenario runs against a canon 0.58b build in a scratch repository.**== Each failure path leaves the repository's files and `progress.db` rows as they were unless it says otherwise.

- F1 Scenario: `canon status` in a 0.57-format repository is refused with `MIGRATION_REQUIRED`, and `canon gate promote` runs. Failure path: a repository with an `approval-relay.json` and no records is refused the same way.
- F1 Scenario: a fresh `canon init` writes `.canon/format`, and its commands run. Failure path: removing `.canon/format` from a migrated repository with no 0.57-format content needs no migration, and the next writing command writes it again.
- F2 Scenario: on a 0.58a copy of this repository, preview lists counts per category and `--commit` applies them. Afterwards `canon gate check` exits 0, every digest verifies, every approval, review and acceptance holds, and a second run is a no-op. Failure path: a record whose name digest mismatches its body refuses with `FIXITY_FAILED` before any write.
- F2 Scenario: a 0.58a finding with `--pointer` targeting a record rewritten by `canon migrate` has its `digest`, `path` and JSON Pointer remapped and resolves after the run. Failure path: a remapped pointer that fails to resolve refuses with `REFERENCE_UNRESOLVED` and rolls back.
- F2 Scenario: four approval fixtures keep their state: several `Approved:` lines in one brief, a stale digest, a reopened change, and an approval line and a deferral with equal times. Failure path: a fixture built so that its 0.58 reading would differ refuses with `APPROVAL_STATE_CHANGED`, and the repository is as before.
- F2 Scenario: an SSH-signed evidence record's original bytes are under `.canon/history/0.57/` with the raw sha256 the `migration` event lists. The rewritten record gives no approval credit. Failure path: an `approval-relay.json` entry that matches no `Approved:` line is listed in the preview and its content appears in the `migration` event.
- F2 Scenario: a relayed migrate commit writes its `on_behalf_of` and `quoted_from` on the `migration` event. Failure path: `--commit` without `--plan-digest`, with staged records, with an uncommitted file under `.canon/`, or with remote drafts is refused with its listed code and writes nothing.
- F3 Scenario: a stop injected between each mutation and its journal update, and after each, is resumed to the uninterrupted result byte for byte. Failure path: a file under `.canon/` changed by hand between the stop and the resume refuses with `JOURNAL_MISMATCH`.
- F3 Scenario: `canon migrate --abort` restores the baseline from each injected stop, and after a completed run before the git commit. An untracked file the run does not own stays in place. Failure path: `canon migrate --abort` with no journal is refused with `MIGRATION_CONFLICT`.
- F3 Scenario: the git down path (revert, `progress.db` copy, canon 0.58a) restores the baseline. Failure path: a remote-mode fixture whose publish failed is finished by the next `canon remote publish`, and unpublished drafts refuse the migration with `REMOTE_DRAFTS`.
- F4 Scenario: a direct, a relayed and a delegated `canon briefs approve` each write an approval record that `canon briefs get` reports, with the provenance of the 0.58a table. Failure path: an `Approved:` line added by hand with no record counts as no approval.
- F4 Scenario: defer, reopen and approve chain with `supersedes`, and the current state is the head. Failure path: a second record superseding the same digest is reported as `change-state-fork`.
- F4 Scenario: a stop between the approval record and its line leaves the change approved and `approval-line-missing` in the gate. Failure path: a committed record with `on_behalf_of` and no `quoted_from`, not migrated, fails its read as malformed.
- F5 Scenario: a risk approval, a strategy promotion and a strategy rollback, each signed with an Ed25519 key over the printed PAE bytes, are accepted. Each stores the envelope with the fingerprint as `keyid` and writes one `digital signature validation` event. Failure path: each row of the F5 refusal table, for each of the three, returns its code and reason and writes nothing.
- F5 Scenario: the golden PAE bytes of each statement kind match, and the gate re-verifies the stored envelopes. Failure path: a stored envelope edited by one byte fails the gate's re-verification.

## Questions and assumptions

Decided in guillotine #936: the split; D1 (brief and policy approvals unsigned, trusted by path); D3 (the fingerprint spelling of F5).

Assumptions:

- Signers make Ed25519 keys with OpenSSL. `ssh-keygen` cannot make a raw Ed25519 signature over arbitrary bytes; its signatures are SSHSIG blobs, the format this change retires. No `.canon/policy.yaml` of the 25 repositories sets `approval.allowed_signers`, so no signed approval counts today and no live signer moves.
- None of the 25 repositories uses remote mode; F3's remote path is tested on a fixture.
- 0.58a ships first; this change assumes its record format, `quoted_from` and preservation events.
- Each repository's owner runs the migration after the issue canon-owner opens on release day (the 25 repositories of 0.58a's list).

## Out of scope

- The record envelope, relayed-decision provenance, the evidence split, the preservation-event kind, `kinds.json` and JSON Pointer locations: 0.58a.
- Signing brief and policy approvals (D1).
- Deleting `.canon/history/0.57/`; a later change may, once no one needs the SSH originals.

## Materials

- guillotine #936 (option "split", relayed by the main session, 2026-12-17); guillotine #764 "DSSE로 옮김" (MEM-VIV-2612-1472-2).
- Design: `final-review/registry/canon-format.md` sections 5.5 and 6; the breaking-change register `final-review/registry/breaking-changes/canon-owner.md`.
- The combined brief's review rounds 1 to 3 (`final-review/outsourcing/canon-owner-0-58-format-brief-review.r{1,2,3}.result.md`); this brief carries the fixes for the migration and signature findings of round 3 (3_1 to 3_4, 3_6 to 3_8, 3_17, 3_18) and round 2 (2_13).
- Standards read: DSSE protocol 1.0.2 (`github.com/secure-systems-lab/dsse/protocol.md`), RFC 8785.
- Team memory: MEM-VIV-2612-0205-7 (approved briefs are never edited), MEM-VIV-2612-0211-6 (approval digest read at approval time).
