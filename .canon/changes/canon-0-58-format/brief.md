---
kind: feature
touches: [deletion, contact, hands]
waive:
  - rule: "prose.code-citation"
    section: "intent"
    reason: "field names, flags, error codes, file names and standard identifiers are the spelling of the format this change redesigns"
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "field names, flags, error codes, file names and standard identifiers are the spelling of the format this change redesigns"
  - rule: "prose.code-citation"
    section: "flow"
    reason: "the flows name the commands and fields a user sees"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "the task asks for a code map per flow so the brief is buildable; field names, codes and paths are that map"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "each check names the field, code or command a reader runs and compares"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "the decisions and assumptions name the policy key, fields and commands they rest on"
  - rule: "prose.length"
    section: "brief"
    reason: "one release cuts over the whole record format (design section 5, nine behaviors) with no dual-format period, so every part ships in this one change"
  - rule: "prose.length"
    section: "intent"
    reason: "one bullet per gap the design names; each states today's behavior"
  - rule: "prose.length"
    section: "outcome"
    reason: "one bullet per breaking behavior; each states a condition and a result"
  - rule: "prose.length"
    section: "flow"
    reason: "nine flows, one per part of the cutover"
  - rule: "prose.length"
    section: "detail"
    reason: "the values, codes, decision tables and migration steps are spelled out so the implementer can check them off"
  - rule: "prose.length"
    section: "acceptance"
    reason: "one scenario with a failure path per behavior of each flow"
  - rule: "prose.length"
    section: "questions"
    reason: "each decision and assumption carries the fact it rests on, so the owner can overrule it"
  - rule: "prose.sentence-length"
    section: "detail"
    reason: "the Code map lines list the files of each flow in one sentence each"
---
# canon 0.58: format redesign

Source: nas:forca-storage/projects/pelago/2026-12-13-forca-pelago-integration/final-review/registry/canon-format.md (sha256 1941e7d1, historian review passed), sections 5 to 7; pelago GOAL 15.2 item 14; guillotine #764 and #768.

## Intent

A canon record says which kind and generation it is, when it was written and by whom. Nothing else about it can be checked or traced:

- A reader cannot confirm that a record is the one that was written. The record holds no digest of itself; the file name ends in eight hex characters of a canonical JSON that no published standard defines.
- A record does not say under what authority it was written: the approved policy, a delegation, or a human's own decision.
- When an agent records a human's decision, canon keeps the words and the tool. Where the human said them is optional, and for a brief it sits in a side file outside any record.
- An approval does not say what the approver meant by it (approval, review, authorship or responsibility).
- Evidence has one verdict for two questions: was it built as specified, and does it serve its real user.
- Preservation actions on the records leave no record: a migration that rewrites them, a policy taking effect, a signature being checked.
- A signed approval is an SSH signature over bytes canon lays out its own way, checked by running `ssh-keygen`. It names neither the key nor the algorithm, and its bytes follow no canonicalization standard, so any other verifier, delos's included, would need canon-specific SSH payload support to check it.
- The record kinds and how stable each one is exist only in canon's source; no generated list tells another tool what canon writes.
- A finding locates its target with free text, and many refusals put a flag spelling in `error.field`, which the atip/2 contract defines as a JSON Pointer into the input document.

## Desired outcome

==**Every record canon writes carries its own content digest and the authority it was written under.**== Human decisions carry their source and meaning. Evidence judges verification and validation apart. Preservation actions are recorded in PREMIS words. Signed approvals are DSSE envelopes canon checks offline.

One `canon migrate` moves a repository onto the new format, and every consumer canon knows of moves the same day.

- Every record has `digest`: `sha256:` and the SHA-256 of the record's RFC 8785 (JCS) form without that field. `canon gate check` recomputes it for every committed record.
- Every record has `authority`. Work records (reviews, evidence, findings, decisions) also have `activity`, a word from canon's own list.
- A brief approval is a decision record, no longer only a line in the brief. A record an agent writes for a human names the human (`on_behalf_of`) and where the words were said (`quoted_from`). An approval says what it means (`meaning`).
- Evidence carries exactly one judgment: `verification` or `validation`, each with the verdict values of today.
- A new record kind holds preservation events, each typed with a PREMIS 3.0 event-type label.
- A generated kind registry (`kinds.json`) lists every kind with a stability state and guards stable kinds against unrecorded breaking edits.
- Risk approvals and strategy approvals are DSSE envelopes, signed with Ed25519 over JCS bytes and checked by canon without a subprocess. An SSH signature is refused from the release on; there is no period in which canon accepts both.
- Findings can point into a record with an RFC 6901 JSON Pointer, and every refusal's `error.field` is a JSON Pointer.
- `canon migrate` raises every kind's generation by one and fills the new fields of every existing record. It writes one `migration` event.
- pelago, effectrum's tracer map and atip read the 0.58 format on the day 0.58 is published, and every repository that uses canon gets a migration notice that day.

Every item above is a breaking change for a tool that reads canon's records or output. Step detail marks each as Breaking.

## User flow

==**Each flow names what a user or a tool sees after it.**==

1. F1 An agent or a human writes any record → the record carries `digest` and `authority`, and `activity` on a work record; `canon gate check` reports a record whose digest does not match.
2. F2 A human decides about a change (approve, defer, drop, reopen), accepts a divergence or approves the policy → the decision is a record that says who decided, under what authority and with what meaning; a relayed decision names its source, or is refused.
3. F3 An implementer or a person records evidence for a scenario → the record holds a verification or a validation judgment, and the gate and `canon status` read the two by the decision table of step F3.
4. F4 canon migrates the records, applies a policy, or accepts a signature → a preservation event with its PREMIS label is written, and `canon query --kind preservation_event` lists it.
5. F5 A contributor changes a record kind → the generated kind registry changes with it, and the drift check fails while it is stale or while a stable kind changed without a recorded decision.
6. F6 A maintainer runs `canon migrate` on a repository written by 0.57 → the preview lists what changes; the commit rewrites every record at the next generation, folds the approvals into records and writes one `migration` event. Until then canon 0.58 refuses every other command there.
7. F7 A human signs a risk approval, a strategy promotion or a strategy rollback → canon accepts an Ed25519 DSSE signature over the JCS payload and refuses an SSH signature.
8. F8 A reviewer raises a finding about a field of a record, or a command refuses an argument → the location is a JSON Pointer.
9. F9 canon 0.58 is published → pelago, effectrum's tracer map and atip read the new format the same day, and each repository that uses canon has a migration issue.

## Step detail

==**Each step below is one part of a single cutover release: canon 0.58 reads and writes only the new format, and `canon migrate` is the one bridge from 0.57.**== Names follow guillotine #768. A new gate rule is `<doc>/<kebab>` in a rule list (`canon-gate/record-digest-mismatch`), and the gate prints its kebab id as gate output does today. A new error code keeps atip's upper-case form. None has a `STD` prefix or a serial number.

### F1 Envelope: digest, authority, activity

Breaking: every record gains fields, and every kind's generation rises by one (F6).

- `digest` is on every record of every kind. canon computes it at write time over the JCS form of the record without `digest`. `canon gate check` recomputes it for each committed record (ledger and archive). A mismatch is the blocking ledger violation `record-digest-mismatch`, naming the file.
- File digests do not change: the eight-character name digest of each record file names the file, and a file's digest (a brief, an attachment, a review artifact) stays the SHA-256 of its raw bytes. JCS applies only to the `digest` field of a JSON record.
- `authority` is one string. canon picks the first value that applies:
  1. `decision:<source>`: a human's own decision (F2). `<source>` is the decision's `quoted_from.source` when an agent relayed it (`guillotine:768` for a guillotine answer), or `direct` when the human ran the command. Written only by the decision commands of F2.
  2. `delegation:sha256:<hex>#<role>`: an approval by the role a `delegation:` entry of the approved policy names. Written only by a delegated approval.
  3. `policy:sha256:<hex>`: the approved policy (`.canon/policy.approval.json`) in force. Every other record written under an approved policy.
  4. `unapproved-policy`: written while no approved policy matches the policy file.
  5. `unrecorded`: a record written before 0.58. Only `canon migrate` writes it.
  A value outside this grammar fails the record's read as malformed.
- `activity` is on the work-record kinds and absent elsewhere. It is the record's PROV `prov:Activity` type, in canon's own words:
  - review: `plan-review`, `change-review` or `scenario-review`;
  - evidence: `verification`, `validation` or `audit`;
  - finding: `finding-raised`, or `finding-closed` on a disposition change;
  - change_state: `approval`, `deferral`, `drop` or `reopening`.
- The kind registry (F5) carries the Dublin Core mapping bibliotheca uses when it takes in canon records: `actor` is `creator`, `at` is `created`, `quoted_from` is `source`.

Code map: `Envelope` and `RecordKind::schema_version` (`crates/canon-model/src/envelope.rs`) gain the fields and the bumped generations. The one write path that serializes a record (`crates/canon-store`, beside `partition::content_digest`) computes `digest`. JCS comes from a maintained crate (`serde_json_canonicalizer` or equal) whose RFC 8785 test vectors run in the canon-model tests. `canon-gate`'s ledger check gains `record-digest-mismatch`. The schemas in `crates/canon-model/schemas/` regenerate (`cargo xtask write`).

### F2 Human decisions as records

Breaking: the `Approved:` line stops being the approval itself, `approval-relay.json` is retired, and a relayed decision needs `--relay-ref`.

- A brief approval writes a `change_state` record with the new state `approved`, together with the `Approved:` line it writes today. The record holds:
  - `brief_digest`: the approval digest the line carries;
  - `approver`, and the words as `reason`;
  - `meaning: approval` and `activity: approval`;
  - `code_tree`, as the line carries it;
  - on a delegated approval, `review_id`: the plan review it rests on.
- Approval is read from records only. A change's latest `change_state` by the store's order (`at`, then generation, then digest) decides. `approved` with a `brief_digest` equal to the brief's digest now is an approved brief. A later `deferred`, `dropped` or `reopened`, or an edited brief, is not. The readers that decide approval read it this way: the ship guard, `canon evidence add`, `canon status`, `canon briefs get`, the gate, the dashboard and `canon briefs approve` itself.
- The `Approved:` line stays as the human-readable display (21 CFR 11.50(b)). New lines carry the meaning after the time: `Approved: <name> <time> (approval) — "<words>" …`. Lines written before 0.58 are not edited (MEM-VIV-2612-0205-7). No reader parses any `Approved:` line except `canon migrate` (F6). A line with no record behind it counts as no approval.
- canon writes the record first and the line second. If a stopped run left the record without its line, `canon briefs get` still reports the approval, `canon gate check` reports the advisory `approval-line-missing`, and the next `canon briefs approve` of the same digest writes the line.
- The three ways an approval is made, and what each record holds:

  | path | actor | authority | on_behalf_of | quoted_from |
  | --- | --- | --- | --- | --- |
  | direct: the human runs `canon briefs approve` | the human | `decision:direct` | absent | absent |
  | relayed: an agent records the human's answer (`--relayed-via`) | the agent | `decision:<source>` | the human's name | required |
  | delegated: the orchestrator approves under a `delegation:` entry | the orchestrator | `delegation:sha256:<hex>#orchestrator` | absent | absent |

- `quoted_from` has `source` (where the human said it: `buzz:<message id>`, `guillotine:<n>`, `session:<session id>#<turn>`, or an https URL), `via` (the question tool), `exact` (the words as given, from `--note` or `--reason`), and `prefix` and `suffix` (W3C Web Annotation TextQuoteSelector), absent unless known. `--relay-ref` gives `source` and is required with `--relayed-via`. Without it, the command is refused with `INPUT_INVALID` reason `QUOTE_REQUIRED`; a `source` outside that grammar is refused with reason `QUOTE_INVALID`. Either refusal writes nothing.
- On read, a record with `on_behalf_of` and no well-formed `quoted_from` (a `source` in the grammar and a non-empty `exact`) is malformed. The one exception is a record `canon migrate` wrote with `authority: unrecorded` and `legacy_line` (F6).
- The same holds for every relayed human decision: `canon changes defer`, `drop` and `reopen` (their `change_state` records), `canon divergences accept` (the divergence record), `canon policy approve`, and `canon migrate --commit` (F6). The `relay` object these records carry today (the recording agent's role, actor and tool) stays.
- `approval-relay.json` is no longer written or read: its reference is the approval record's `quoted_from.source`. `canon migrate` folds each entry into its record and removes the file (F6). The schema `approval-relay.schema.json` is removed.
- `.canon/policy.approval.json` gains `meaning` (always `approval`) and, when it carries `relay`, `quoted_from`.
- `meaning` is a closed set: `approval`, `review`, `authorship`, `responsibility`. Brief and policy approvals carry `approval`.

Code map: `ChangeDecision` and `ChangeState` (`crates/canon-model/src/records.rs`); `brief_approve.rs`, `relay.rs`, `change_state.rs`, `approval_relay.rs` (removed), `policy_approval.rs`, `divergence` accept in `crates/canon-cli/src`; `files/approval.rs` in canon-model; the approval readers in `canon-gate` (`set_aside.rs`, the ship guard) and `canon-ingest` (the brief parser stops deciding approval); `status.rs` and the dashboard's briefs page.

### F3 Evidence: verification and validation

Breaking: `verdict`, `--verdict` and the `verdict` of review and divergence pins are replaced.

- An evidence record carries exactly one of `verification` or `validation`. Each takes `faithful`, `not_applicable` or `divergent`. Verification asks whether the work matches its scenario and specification: test runs at any proof level, audits included. Validation asks whether it serves its real user on a real device: a person's check, a device run.
- `canon evidence add` and `add-all` take `--verification <verdict>` in place of `--verdict`, with today's rules: derived from a bound `--report` when absent, refused as `faithful` over a failed or skipped case, `faithful` by default with no report. `add-all` keeps choosing its scenarios from the bound report cases.
- `canon evidence add` takes `--validation <verdict>` (required value) for a validation record; `--artifact` may bind its files. `--validation` with `--verification` or with `--report`, and `--validation` on `add-all`, are refused with `INPUT_INVALID` and write nothing.
- `canon evidence audit` writes `verification` with `activity: audit`, as its `verdict` today.
- Decision table. A judgment's latest record is per scenario, role and judgment kind, by the store's order (`at`, then generation, then digest), as today's latest evidence is per scenario and role.
  - Verification is read across roles exactly as today's verdict is: the same code path, with the field renamed.
  - Validation: the scenario reads divergent when any role's latest validation is `divergent`.
  - Audit records (`activity: audit`) are read only by the audit check, as today. They never supersede a scenario's verification and never count as one.

  | latest verification of the scenario | latest validation, any role | the gate and `canon status` read the scenario as |
  | --- | --- | --- |
  | none | any | as today with no evidence (uncovered) |
  | as today's latest verdict | none, `faithful` or `not_applicable` in every role | exactly as today's verdict reads |
  | as today's latest verdict | `divergent` in at least one role | divergent, as today's divergent verdict reads |

  An accepted divergence covers a divergent judgment of either kind. Its pins and a review's pins (`checks`) record `verification` or `validation` with the verdict, so a pin matches the same judgment kind only. Covering a divergent validation, the acceptance lapses at its expiry or when a newer validation of that scenario and role is recorded, as it does for verification today. Staleness rules do not change. A validation is never required by default.
- `canon status` subjects keep `evidenced` and `divergent` (divergent by the table) and gain `validated`, the number of scenarios whose latest validation is `faithful`. `statusVersion` becomes 5.
- `canon gate check` reports three ALCOA+ items for evidence:
  - Original: every evidence record's `digest` matches; each attachment's sha256 matches where the record binds files. A bound JUnit, Cucumber or Swift Testing report keeps today's parser and case binding.
  - Complete: the scenarios in scope with no verification. That is the existing coverage report, named so.
  - Consistent: a latest judgment that differs from the judgment it superseded (same scenario, role, judgment kind and code tree). It is reported as the advisory `evidence-inconsistent`.
  The existing coverage and attachment checks keep their codes and severities.
- A finding's `file_ref` (`path:start-end`) also stores a TextQuoteSelector of the cited lines: `exact` is the lines' text, `prefix` and `suffix` up to 32 characters around them, read from the file when the finding is written. A `file_ref` whose file or lines cannot be read is refused with `INPUT_INVALID` reason `FILE_REF_UNREADABLE`. Evidence records hold no line citations today; adding them is out of scope.

Code map: `EvidenceVerdict`, `EvidenceRecord`, `CheckPin` and `DivergenceStatus::Accepted` (`records.rs`); `crates/canon-cli/src/cli/evidence.rs`, `evidence.rs`, `evidence_attach.rs`; the verdict readers in `canon-gate` (`spec_coverage.rs`, `checkbox.rs`, `ledger.rs`, `staleness.rs`, `coverage.rs`, `risk.rs`, `audit.rs`) and `canon-store/src/archive.rs`; `crates/canon-cli/src/status.rs` (`STATUS_VERSION`); `Finding` (`records.rs`) and `crates/canon-cli/src/finding.rs`.

### F4 Preservation events

Breaking: a new record kind, `preservation_event`, the fourteenth.

- A preservation event has `event_type`, `outcome`, `detail` (one line) and `objects`, with the envelope. `objects` lists what it acted on, each with its key or path and its digest before and after. Its key is a ULID.
- `event_type` is a closed set of PREMIS 3.0 event-type labels, written as LOC spells them (`id.loc.gov/vocabulary/preservation/eventType`):

  | canon action | label (LOC code) | written by |
  | --- | --- | --- |
  | a record file is created | `creation` (cre) | not written; every record's `at` and `actor` state it |
  | a digest is computed | `message digest calculation` (mes) | not written; every record's `digest` states it |
  | a digest is checked again | `fixity check` (fix) | `canon migrate --commit`, before it rewrites; `canon gate check` checks digests read-only and writes no event |
  | an approval is signed | `digital signature generation` (dsg) | not written: canon never signs |
  | a signature is checked | `digital signature validation` (dig) | `canon evidence add`, `canon strategies promote` and `canon strategies rollback`, when they accept a DSSE envelope |
  | `canon migrate` rewrites records | `migration` (mig) | `canon migrate --commit` |
  | a record is redacted | `redaction` (red) | not written: canon has no redaction |
  | a policy takes effect | `policy assignment` (poa) | `canon policy approve`, and `canon briefs approve` when it approves the policy |

- An event is written in the same run as the change it describes, and only when that run writes. A refused run writes no event: its refusal is the record of the failure. `outcome` is therefore `success` in 0.58; the field keeps `failure` for a later writer. Preview runs, `canon gate check` and every read write no event.
- Work events (reviews, evidence judgments, findings, change decisions) are never preservation events; they keep their kinds and carry `activity` (F1). PREMIS `validation` and `deaccession` are not used for them.
- `canon query --kind preservation_event` lists the events, and `canon context` lists the kind.

Code map: a new `RecordKind::PreservationEvent` with its struct, `CanonRecord` impl, schema export, `crate::layout` template and a well-formed fixture (state-model skill); `canon-store` writes it; the callers named in the table write it.

### F5 Kind registry and stability states

- `cargo xtask write` generates `crates/canon-model/schemas/kinds.json`. Each record kind has one entry with the fields of the archive repository's `kinds.json`: `id` (the wire name), `name`, `state`, `tier` (`canonical`), `house` (`canon(canon-owner)`) and `schema` (`{repo, path}` of the kind's schema file). canon adds:
  - `generation`: the kind's current generation;
  - `schema_digest`: the SHA-256 of its schema file;
  - `decision`: the recorded decision behind the kind's last incompatible change (`guillotine:764` for this release);
  - for `preservation_event`, the PREMIS mapping of F4.
  The file also carries the Dublin Core mapping of F1.
- `state` uses the five words of the numbering agreement: `draft`, `candidate`, `stable`, `deprecated`, `withdrawn`. Every kind 0.57 writes is `stable`, `preservation_event` is `candidate`, and the retired `session` and `event` kinds are `withdrawn` with no schema. A change's own states (proposed, in progress, completed, archived) are work states and do not change.
- `cargo xtask check-generated` and the canon-model drift test fail on a stale `kinds.json`.
- A stability test reads the baseline from the latest release tag (`v*`) reachable from HEAD, with git: that release's `kinds.json`, or, for the first release that has none, its schema files. A kind that was `stable` in any released registry stays protected, whatever its state now. The test fails when such a kind's schema digest differs from the baseline and its `decision` equals the baseline's, bumped generation or not. Committing a regenerated schema and registry together therefore does not pass. `decision` names a guillotine number or a team-memory id; the release review checks that it names a real decision of the owner (guillotine #16).

Code map: `crates/canon-model/src/gen.rs` and `schema_export.rs`; `xtask`.

### F6 canon migrate onto 0.58

Breaking: every committed record file is rewritten, and its file name changes with its content.

- In a repository holding a record below the 0.58 generation, canon 0.58 refuses every command except `canon migrate`, `canon init-check` and the commands that need no `canon.yaml`. The code is `MIGRATION_REQUIRED`, naming the first such file and the hint to run `canon migrate`. The records' generations are the format marker: a store with no record needs no migration.
- `canon migrate` reads and writes only tracked paths under `.canon/`, the rows of `.canon/progress.db`, and its own journal and lock. It refuses with `MIGRATION_CONFLICT` reason `STAGED_RECORDS` while `.canon/ledger/_staging/` holds records; `canon gate promote` first.
- The preview (`canon migrate`, writes nothing) lists the work by category, and the plan digest covers all of it:
  - records rewritten, per kind, and `progress.db` rows, per kind;
  - approval records made from `Approved:` lines, per change;
  - `approval-relay.json` entries folded, and entries that match no line;
  - SSH-signed approvals retired;
  - the review and divergence pins rewritten;
  - the state before the run, computed by the 0.57 rules: each change's approval state and approved digest, each review that counts, and each divergence acceptance that covers.
- The commit is `canon migrate --commit --plan-digest <d>`. It writes approval records in humans' names, so it takes `--approver`, `--note` and `--relayed-via` as today's relayed migrate commit does, and the new `--relay-ref` (F2). Refusals, each writing nothing:
  - `.canon/` has uncommitted changes, untracked files included, that the journal does not own: `MIGRATION_CONFLICT`;
  - another canon process holds the write lock: `REPO_LOCK_UNAVAILABLE`;
  - the plan recomputed differs from `--plan-digest`: `PLAN_STALE`;
  - the copy of a remote-mode repository holds unpublished drafts: `MIGRATION_CONFLICT` reason `REMOTE_DRAFTS`.
- The commit runs in this order, holding the write lock throughout:
  1. Journal. canon writes `.canon/migrate-0.58.json` (tracked, owned by the run) with the plan digest, the state before the run and one entry per input. Each entry holds the input path and raw sha256, the output path and `digest`, and a state: `planned`, `written` or `swapped`. Each state change is written with an atomic rename before the next file is touched. canon copies `.canon/progress.db` to `.canon/progress.db.pre-0.58`.
  2. Fixity. Every record must parse, and its file name digest must match its body. A failure refuses with `MIGRATION_INVALID` reason `FIXITY_FAILED`, listing the files; the journal is removed and nothing else was written.
  3. Write. Every output is written beside its input, then read back and checked against its `digest` before its entry becomes `written`:
     - each record of `.canon/ledger/` and `.canon/archive/` at its kind's new generation (Task, Change, Review, Finding 3; every other 0.57 kind 2), with `digest`, `authority: unrecorded` and, where its kind has one, `activity` derived from its fields;
     - an evidence `verdict` becomes `verification` with the same value. No record becomes a validation, because no record said it was one. Review and divergence `checks` pins get the same rename;
     - each SSH-signed approval: the input file's bytes are copied unchanged to `.canon/history/0.57/<its path>`, which no reader reads. The rewritten record keeps `approval.retired` (that path and the raw sha256) and no signature, so it gives no approval credit (F7). Nothing else references evidence by file path. The legacy `EvidencePin` is read only by `canon migrate`, and reviews since 0.23 pin values, so no other reference changes;
     - one approval record per `Approved:` line (below);
     - the `progress.db` rows, rewritten in one SQLite transaction;
     - the `fixity check` event, then the `migration` event. Its `objects` list every input with its sha256, every output with its `digest`, the history copies, and the content of every `approval-relay.json` entry that matched no line.
  4. Check, on the written outputs as if swapped. Every `digest` verifies, and the counts per category equal the preview's. Compared with the state before the run, every change's approval state and approved digest are the same, every review that counted still counts, every covering acceptance still covers, and every finding's `review_id` resolves. A difference refuses with `MIGRATION_INVALID` reason `APPROVAL_STATE_CHANGED` or `REFERENCE_UNRESOLVED`, naming the change or record, before anything is swapped.
  5. Swap. Each input record file and each `approval-relay.json` is removed and its entry becomes `swapped`. Then the journal is removed. `progress.db.pre-0.58` stays, ignored by git like `progress.db`, for the down path.
- Each `Approved:` line becomes a `change_state` `approved` record with the line's time, approver, words, digest and code tree, `authority: unrecorded`, and `legacy_line`: the whole line, verbatim.
  - A `(relayed by …)` line also has `on_behalf_of`. It has `quoted_from` (source, tool, the words as `exact`) only when `approval-relay.json` holds a reference for its digest; otherwise the words stay as legacy text and are not presented as a quote.
  - A `(delegated to … after review …)` line keeps its `review_id`.
  - Every line becomes a record, stale ones included, and the existing `deferred`, `dropped` and `reopened` records keep their times. Step 4 catches any change whose state comes out different, including lines and decisions with equal times.
- Every identity the run creates derives from the plan digest: the ULIDs of the approval records and events, and their times. A rerun makes the same files.
- Resume. A run that finds the journal resumes its plan:
  - the journal's own outputs and removed inputs are expected changes; any other change under `.canon/`, or an input whose sha256 differs from its entry, refuses with `PLAN_STALE` reason `JOURNAL_MISMATCH`;
  - each `written` output is checked against its `digest` and rewritten if it fails, the `planned` ones are written, then the run checks and swaps;
  - with no journal and nothing at an old generation, a run finds nothing to do.
  Tests stop the run after each step and after each file of steps 3 and 5.
- `canon migrate --abort` with a journal removes every output the journal lists, restores every `swapped` input from HEAD, restores `progress.db` from its copy, and removes the journal. It is refused with `MIGRATION_CONFLICT` once the journal is gone.
- Remote mode. `canon migrate` rewrites the copy of the records. After the run, the only drafts are the run's outputs, and `canon remote publish` sends them as one records commit. A publish that fails leaves the drafts, and the next publish sends them.
- Down path:
  - during a run, or after a stop: `canon migrate --abort`;
  - after a completed run, before the git commit: `git checkout HEAD -- .canon` plus `git clean -fd -- .canon` restore the tracked files, since `.canon/` was clean when the run started; copying `progress.db.pre-0.58` back over `progress.db` restores the rows, the run's only ignored writes;
  - after the git commit: `git revert` of it, the same copy, and canon 0.57; in remote mode, also a revert of the records commit on the records branch.
  canon 0.57 does not read 0.58 records. A test runs each down path and compares the tree and the rows with the baseline.

Code map: `crates/canon-cli/src/migrate.rs` with a new step module beside `migrate_names.rs` and `migrate_pins.rs`; `migrate_briefs.rs` for the `Approved:` lines; the write lock of `canon-store`; `crates/canon-cli/src/remote` for the copy.

### F7 DSSE signatures

Breaking: SSH signatures, the `canon-approval-v1` and `canon-learning-approval-v1` namespaces, the `ssh-keygen` subprocess and the OpenSSH allowed-signers file format are removed in the same release.

- A signed approval is a DSSE envelope (DSSE 1.0.2): `payloadType`, `payload` (base64 of the payload bytes) and `signatures` (`keyid`, `sig`). The signature is Ed25519 over the DSSE pre-authentication encoding (PAE) of `payloadType` and the payload; 0.58 accepts no other algorithm.
- The payload is the JCS form of a statement. Every statement holds `signer` (the principal), `signed_at`, `meaning` and `key` (`algorithm: ed25519`, `fingerprint`). Each kind of statement keeps everything its signature binds today:

  | approval | payloadType | statement fields beyond the common four |
  | --- | --- | --- |
  | risk approval on evidence | `application/vnd.canon.risk-approval+json` | `subject`, `project`, `artifact_sha` (the evidence commit), `run`, `surface` and `effects` (sorted sets), `role` |
  | strategy promotion | `application/vnd.canon.strategy-promotion+json` | `strategy` (the candidate id), `evaluation_digest`, `approver_role` (`human`) |
  | strategy rollback | `application/vnd.canon.strategy-rollback+json` | `strategy`, `reason_digest` (sha256 of the reason) |

  `signer` and `signed_at` take the place of today's `actor` and `timestamp`.
- `canon evidence approval-payload` and `canon strategies approval-payload` print the payload, the PAE bytes to sign (base64), and the command that signs them (`openssl pkeyutl -sign -rawin -inkey <key> -in <file>`). They take `--meaning` (default `approval`). canon never reads a private key and never signs. No command prints a rollback's payload today; `canon strategies approval-payload` gains `--rollback --reason <text>` (with `--approver` and `--approval-at`) to print it.
- `--signature-file` (risk approval and rollback) and the approval file's `signature` (promotion) take the 64-byte Ed25519 signature, raw or base64. canon then checks it offline, in process:
  1. the signer list has an entry whose `principal` equals the statement's `signer` and the command's approver or actor;
  2. that entry's fingerprint equals `key.fingerprint`;
  3. the signature verifies over the PAE bytes with that entry's key.
  canon then stores the whole DSSE envelope in the record, with `keyid` set to the fingerprint, and writes the `digital signature validation` event.
- The signer list is the file `approval.allowed_signers` names, now a JSON document with the committed schema `allowed-signers.schema.json`. Each entry has `principal`, `algorithm: ed25519` and `public_key` (base64 SubjectPublicKeyInfo DER). The fingerprint is `sha256:` and the hex SHA-256 of that DER.
- `canon gate check` verifies every stored envelope again, as it re-verifies risk approvals today, and counts a risk approval only when `meaning` is `approval`. A stored SSH-signed approval counts zero and is reported as `approval-signature-retired`.
- Refusals keep today's codes, and each writes nothing:

  | condition | risk approval (`canon evidence add`) | strategy rollback | strategy promotion |
  | --- | --- | --- | --- |
  | armored SSH signature | `EVIDENCE_APPROVAL_INVALID` reason `SSH_SIGNATURE_RETIRED` | `STRATEGY_SIGNATURE_INVALID` reason `SSH_SIGNATURE_RETIRED` | `STRATEGY_PROMOTION_INVALID` reason `SSH_SIGNATURE_RETIRED` |
  | no signer list configured | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_VERIFIER_REQUIRED` | `STRATEGY_PROMOTION_INVALID` reason `VERIFIER_REQUIRED` |
  | signer not in the list, or fingerprint mismatch | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_SIGNER_DENIED` | `STRATEGY_PROMOTION_INVALID` reason `SIGNER_DENIED` |
  | signature does not verify, or another algorithm | `EVIDENCE_APPROVAL_INVALID` reason `SIGNATURE_MISMATCH` | `STRATEGY_SIGNATURE_INVALID` | `STRATEGY_PROMOTION_INVALID` reason `SIGNATURE_INVALID` |
  | signer list file not JSON or breaks its schema | `CONFIG_INVALID` reason `POLICY` | `CONFIG_INVALID` reason `POLICY` | `CONFIG_INVALID` reason `POLICY` |

- Golden tests pin the PAE bytes of one statement of each kind.
- Public Sigstore (Fulcio, Rekor) is not used.

Code map: `crates/canon-model/src/approval.rs` (statements and PAE), `crates/canon-gate/src/approval.rs` (the `ssh-keygen` verifier, replaced by an in-process Ed25519 verifier from a maintained crate) and `risk.rs`, `crates/canon-gate/src/policy.rs` (`allowed_signers_path`, the signer file), `crates/canon-cli/src/evidence.rs` and `learn.rs` (`rollback_refusal`), `crates/canon-learn/src/promotion/evaluation.rs`, `promote.rs` and `rollback.rs`, `EvidenceApproval` (`records.rs`), the code tables in `crates/canon-cli/src/cli_error.rs`.

### F8 Locations as JSON Pointers

Breaking: `error.field` values change for every refusal that names a flag today.

- `canon findings create` takes `--pointer <record path>#<json pointer>`: the path of a committed record and an RFC 6901 pointer. The finding stores both and the target record's `digest`. A pointer that does not resolve in that record is refused with `INPUT_INVALID` reason `POINTER_UNRESOLVED`.
- A refusal or a warning about one argument or one member of the input document sets `field` to the JSON Pointer of that member in the `--input` document. That is the argument's camelCase key (`/session` for `--session`), the index for a batch item (`/2/session`), and the path into a nested value, each token escaped by RFC 6901 (`~0` for `~`, `~1` for `/`). Warnings follow the same rule. A refusal about no single member leaves `field` absent. No refusal names a flag spelling there.

Code map: the 69 `.field("--…")` calls and the `.field(flag)` calls in `crates/canon-cli/src` move to `atip::pointer`; `Finding` and `crates/canon-cli/src/finding.rs` for `--pointer`.

### F9 Consumers and repositories on the same day

- Every reader and writer of canon's format that is known, with its check and owner:

  | consumer | what it reads or writes | effect of 0.58 | check before publication | owner |
  | --- | --- | --- | --- | --- |
  | pelago status tool | `canon query --kind evidence`, `canon status` | breaks: `verdict`, `statusVersion` | pull request reads `verification` and `validation` and `statusVersion` 5 | pelago-owner |
  | effectrum tracer map (`map collect`) | `canon status`, `canon query` of evidence and reviews, pinned version | breaks: pin, `statusVersion` | pull request pins 0.58 and `statusVersion` 5, and revises the usage lines of `status.schema.json` (Buzz d04beb80) | effectrum-owner |
  | atip status collector | `canon status`, digests of `.canon/` files, pinned version | breaks: pin, file digests | pull request pins 0.58 and `statusVersion` 5 | atip-owner |
  | lots product board | each repository's `status.json` (schemaVersion 3) that the tracer map writes | none while the tracer map keeps `status.json` at 3 | board tests run on a `status.json` the 0.58 tracer map wrote | lots-owner |
  | lots guillotine | a brief's body and approval digest | none | told; no pull request | lots-owner |
  | pelago `design.json` generator (named in the breaking-change register) | no canon record or output: its tools hold no canon reader besides the status tool | none | pelago-owner confirms in the pelago pull request | pelago-owner |
  | evidence writers in every repository (CI `canon evidence add-all --from-ci` with reports, agents) | `canon evidence add`, `add-all` | none for report-derived verdicts; `--verdict` is refused | no script in the 25 repositories passes `--verdict` (searched) | each repository's owner |

- canon 0.58 is published only when the three pull requests are reviewed and ready to merge the day it is published, and the lots-owner and pelago-owner confirmations are recorded in canon's release pull request.
- On the day of release, canon-owner opens one `forca issue create` per repository that has a `canon.yaml`, naming `canon migrate` and the Breaking items. The list is the union of the breaking-change register's 22 repositories and the repositories with `canon.yaml` in the owner's workspace (25 today: 3d-oshiz-lab, agent-catalog, agent-governance, agent-memory, archive, atip, benthos, canon, effectrum, forca, intranet, kino, lots, lute, nabom-log, oshiz-qa, pelago-site, pelago, pelgram, pit-wall, pixel-forge, quire, rhei-ui, sprix, vivid-ui). Each issue's owner runs the migration.
- canon's release notes carry a `Breaking` section listing every Breaking item above and the `canon migrate` step.

## Acceptance

==**Each scenario runs against a canon 0.58 build in a scratch repository, and each failure path leaves the repository's files byte for byte unchanged unless it says otherwise.**==

- F1 Scenario: a record written by any command carries a `digest` equal to the SHA-256 of its JCS form without `digest`. The JCS implementation passes the RFC 8785 test vectors. Failure path: a committed record with one changed byte fails `canon gate check` with `record-digest-mismatch` naming the file.
- F1 Scenario: an evidence record written under the approved policy carries `authority: policy:sha256:<the approved digest>` and `activity: verification`. Failure path: with the policy file edited after approval, the same command writes `authority: unapproved-policy`.
- F2 Scenario: a direct `canon briefs approve` writes a `change_state` record `approved` whose `brief_digest` equals the digest `canon briefs get --body` printed. `canon briefs get` then reports `state: approved`. Failure path: an `Approved:` line added by hand with no record counts as no approval.
- F2 Scenario: a relayed approval carries `on_behalf_of`, `authority: decision:<source>` and `quoted_from` with the `--relay-ref` source and the note as `exact`. Failure path: `--relayed-via` without `--relay-ref` is refused with `INPUT_INVALID` reason `QUOTE_REQUIRED`. That holds for `briefs approve`, `changes defer`, `divergences accept` and `policy approve` alike. A `--relay-ref` of `not a source` is refused with `QUOTE_INVALID`.
- F2 Scenario: a delegated approval carries `authority: delegation:sha256:<policy digest>#orchestrator`, its `review_id` and no `on_behalf_of`. Failure path: editing the brief afterwards makes `canon briefs get` report the approval stale, and the ship guard refuses.
- F2 Scenario: `canon changes defer` after an approval makes the brief unapproved, and after `reopen` it stays unapproved until a new approval. Failure path: `canon evidence add` for a scenario tagged for the change is refused while it is unapproved.
- F2 Scenario: a run stopped between the approval record and the `Approved:` line leaves the change approved, and `canon gate check` reports `approval-line-missing`. Failure path: a committed `change_state` record with `on_behalf_of` and no `quoted_from` fails its read as malformed.
- F3 Scenario: `canon evidence add --verification faithful` writes `verification: faithful`. Failure path: `--verification faithful` over a bound report with a failed case is refused.
- F3 Scenario: `canon evidence add` with a bound report whose case failed and no flag writes `verification: divergent`. Failure path: `--verdict` is refused as an unknown argument.
- F3 Scenario: `canon evidence add --validation faithful --artifact <file>` writes a validation, and `canon status` counts it in `validated`. Failure path: `--validation` with `--report`, or on `add-all`, is refused with `INPUT_INVALID`.
- F3 Scenario: a scenario whose latest verification is faithful reads as divergent when one role's latest validation is divergent and another role's is faithful. Failure path: an accepted divergence covering that validation lapses when a newer validation of that role is recorded, and the scenario reads by the newer one.
- F3 Scenario: an audit record with `verification: divergent` leaves the scenario's own verification as it was. Failure path: a latest verification that differs from the one it superseded on the same code tree is reported as `evidence-inconsistent`.
- F3 Scenario: a finding with `--file-ref path:3-4` stores the two lines as `exact`. Failure path: a `--file-ref` to a missing file is refused with `FILE_REF_UNREADABLE`.
- F4 Scenario: `canon policy approve` writes one `policy assignment` event with the policy file's digest, and so does `canon briefs approve` when it approves the policy with a brief. `canon query --kind preservation_event` lists them. Failure path: a refused `canon policy approve` writes no event.
- F4 Scenario: an accepted risk approval, strategy promotion and strategy rollback each write one `digital signature validation` event naming the key's fingerprint. Failure path: each refused one writes no event, and an `event_type` outside the closed set fails the record's read as malformed.
- F4 Scenario: `canon migrate --commit` writes one `fixity check` and one `migration` event. Failure path: the preview, `canon gate check` and `canon query` write no event.
- F5 Scenario: `kinds.json` lists the fourteen kinds and the two withdrawn ones with their states and schema digests, and `cargo xtask check-generated` passes. Failure path: a field is added to the `review` schema and committed with the regenerated schema and `kinds.json`, `decision` unchanged. The stability test fails against the release baseline, with or without a generation bump.
- F6 Scenario: on a copy of this repository at 0.57, `canon migrate` previews the counts per category and `--commit` applies them. Afterwards `canon gate check` exits 0, every digest verifies, every review that counted still counts, and `canon briefs get` reports the same state for every change. A second run finds nothing to do. Failure path: a record whose name digest does not match its body refuses the commit with `MIGRATION_INVALID` reason `FIXITY_FAILED`, and nothing is written.
- F6 Scenario: four approval fixtures keep their approval state. They hold several `Approved:` lines in one brief, a stale digest, a reopened change, and an approval line and a deferral with equal times. Failure path: a fixture whose state would change refuses with `APPROVAL_STATE_CHANGED` before anything is swapped.
- F6 Scenario: a run stopped after each step, and after each file of steps 3 and 5, is finished by the next run. The result is byte for byte the result of an uninterrupted run. Failure path: a file under `.canon/` changed by hand between the stop and the resume refuses with `PLAN_STALE` reason `JOURNAL_MISMATCH`.
- F6 Scenario: `canon status` on a 0.57 repository is refused with `MIGRATION_REQUIRED`. Failure path: `canon migrate --commit` with an uncommitted file under `.canon/`, or with staged records, is refused with `MIGRATION_CONFLICT` and writes nothing.
- F6 Scenario: an SSH-signed evidence record's original bytes are under `.canon/history/0.57/` with the raw sha256 the migration event lists. The rewritten record gives no approval credit. Failure path: an `approval-relay.json` entry that matches no `Approved:` line is listed in the preview and its content appears in the migration event.
- F6 Scenario: `canon migrate --abort` after a stop in step 5, and each down path of step F6, restore the tracked tree to the baseline. Failure path: `canon migrate --abort` with no journal is refused with `MIGRATION_CONFLICT`.
- F6 Scenario: in a remote-mode fixture, the migration followed by `canon remote publish` sends one records commit, and a failed publish is finished by the next. Failure path: unpublished drafts refuse the migration with reason `REMOTE_DRAFTS`.
- F7 Scenario: a risk approval signed with an Ed25519 key over the printed PAE bytes is accepted. The record holds a DSSE envelope whose `keyid` is the key's fingerprint, and the gate counts the approval. Failure path: an armored SSH signature is refused with `EVIDENCE_APPROVAL_INVALID` reason `SSH_SIGNATURE_RETIRED`.
- F7 Scenario: a strategy promotion and a strategy rollback, each signed the same way, are accepted. Failure path: each refusal row of the F7 table, for each of the three approvals, returns its listed code and reason and writes nothing.
- F7 Scenario: the golden PAE bytes of each statement kind match. Failure path: a risk approval signed with `meaning: review` is stored but counts zero in the gate.
- F8 Scenario: `canon findings create --pointer <record>#/verification` stores the pointer and the target's digest. Failure path: a pointer that does not resolve is refused with `POINTER_UNRESOLVED`.
- F8 Scenario: a refusal for `--session` has `field` `/session`, and the same refusal for the third item of an `--input` batch has `/2/session`. A refusal about a nested key `a/b` has `~1` in its pointer. Failure path: a refusal about no single argument has no `field`, and a warning about `--session` has `field` `/session`.
- F9 Scenario: the pelago, effectrum and atip pull requests pass their own checks against a canon 0.58 build. The lots board tests pass on a `status.json` the 0.58 tracer map wrote, and the migration issues are open in each listed repository. Failure path: if one of the three pull requests is not ready or a confirmation is missing, canon 0.58 is not published.

## Questions and assumptions

Decisions for the owner. This brief departs from the reviewed design on D1 and settles D2 and D3, so a human approves it; it is not approved by delegation.

- D1 Brief and policy approvals are not signed in 0.58. The design (section 5.5) has the signed approval record decide. Relayed and delegated approvals are recorded by agents, who hold no key of the human, so a signature would need a step only the human can do on every brief. In 0.58 the approval is an unsigned record, trusted by path (F2 table): direct by repository write access as today; relayed by an openable `quoted_from` source a reader compares with `exact`; delegated by the approved policy's `delegation:` entry and the independent plan review it names. Approving this brief accepts D1. Requiring the human's signature on brief approvals would be a later change.
- D2 The gate reads validation by the decision table of step F3: a divergent validation blocks like a divergent verdict, and nothing else changes. Approving this brief accepts the table. A policy key that requires validation is a later change.
- D3 The key fingerprint is `sha256:` and the hex SHA-256 of the SubjectPublicKeyInfo DER. The design asks for delos's release-signing notation, but no delos repository or document names one today. Approving this brief fixes this spelling for 0.58; if delos later picks another, delos follows canon's or a later change aligns both.

Assumptions:

- The brief approval record is a `change_state` record with a new state `approved` rather than a new kind, because it is a human decision about a change and the latest one decides, as for defer, drop and reopen.
- Signers use Ed25519 keys made with OpenSSL. `ssh-keygen` cannot make a raw Ed25519 signature over arbitrary bytes: its signatures are SSHSIG blobs, the format this change retires. In none of the 25 repositories does `.canon/policy.yaml` set `approval.allowed_signers`, so no signed approval counts anywhere today, and the signer file changes format with no live signer to move.
- Existing evidence becomes verification only. A validation cannot be inferred from a free-text class.
- None of the 25 repositories sets `storage.mode: remote`. F6's remote path is built and tested on a fixture.
- `canon purge` writes no preservation event in 0.58. The design's event table has no deletion row. Purge keeps its access-audit line.
- The PREMIS writers are those of the F4 table: `fixity check` from `canon migrate` only, `digital signature validation` from the three signature intakes, `migration`, and `policy assignment`. `canon gate check` checks digests and signatures read-only and records no event.

Question for the archive owner, after release (design section 6 step 6): move archive's rule ids to the `<doc>/<kebab>` form. canon has no `STD-` ids, so guillotine #768 changes no existing canon id.

## Out of scope

- Signing brief and policy approvals (D1).
- canon's own rule registry (design section 4: `id`, `rule`, `source`, `check`, `priority`, `scope`, `fix`, `retired` with SKOS labels): a separate change. This change only follows its naming rule for the codes it adds.
- Moving the 148 `STD-` ids of other repositories to the new rule names; the registry's naming document owns that table. The archive repository's rule ids.
- Writing `creation`, `message digest calculation`, `digital signature generation`, `redaction` or deletion events, and fixity or signature events from read-only commands.
- Line citations with TextQuoteSelector on evidence records; findings carry them (F3).
- A PROV or PREMIS export format; `activity` and `event_type` carry the vocabulary.
- Requiring a validation by default (D2).
- ISO 15489 and ISO 23081 clause citations; canon follows their outline only (MEM-VIV-2612-1458-0).

## Materials

- The owner's words: "캐논쪾은 그.. 내가 규격, 스탠다드 관련 조사도 시켰었거든? 그것까지 생각해서 캐논의 포맷을 재설계할 필요가 있음." (pelago GOAL 15.2 item 14, 2026-12-14); "구입은 하지 않아. 엄격하게 지키려는건 아니야. 최대한 맞추려고 할뿐." (MEM-VIV-2612-1458-0); guillotine #764 "DSSE로 옮김" (MEM-VIV-2612-1472-2, MEM-VIV-2612-1473-3); guillotine #768 (rule names, design section 7).
- Design: `final-review/registry/canon-format.md` and its historian review `canon-format.review-historian-r1.md`; the breaking-change register `final-review/registry/breaking-changes/canon-owner.md`.
- Team memory: MEM-VIV-2612-0205-7 (approved briefs are never edited), MEM-VIV-2612-0211-6 (approval digest read at approval time), MEM-VIV-2612-0999-4 (delegated brief approval), MEM-VIV-2612-0769-7 (reviewer session id).
- Standards read: DSSE protocol 1.0.2 (`github.com/secure-systems-lab/dsse/protocol.md`); the LOC PREMIS event-type labels and codes of F4, read from `id.loc.gov` on 2026-12-16; RFC 8785; RFC 6901; atip 0.8 `error.field` (a JSON Pointer into the input document).
- Consumers read: pelago `tools/status/canon.ts`, effectrum `tools/tracer/src/map/canon.rs`, atip `scripts/status.ts`, lots `apps/guillotine/src/contract.ts`. Signer and remote-mode survey: `.canon/policy.yaml` and `canon.yaml` of the 25 repositories (21 local clones, 4 read on GitHub).
- Round 1 review: `final-review/outsourcing/canon-owner-0-58-format-brief-review.r1.result.md` (review 01M9ZKA0CSW94G1715P0RBSNQP). Round 2 review: `canon-owner-0-58-format-brief-review.r2.result.md` beside it (review 01M9ZMVW4GFQ6ZACY3Y7NRQV5M).
- Readers inventory searched: lots `apps/products/src/domain/status.ts` (reads `status.json`), pelago `tools/` (no canon reader besides `tools/status`), scripts and workflows of the 25 repositories for `--verdict` (none).
- Searched with nothing found: `forca lost-tech` (DSSE, signature envelope); delos release-signing notation (team memory, final-review, KantoRegion code search).
