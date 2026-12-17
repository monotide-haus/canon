---
kind: feature
touches: [deletion, contact]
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
    reason: "the decisions and assumptions name the fields and commands they rest on"
  - rule: "prose.length"
    section: "brief"
    reason: "the first half of a breaking format cutover (guillotine #936, #946): six behaviors, each with its codes and its consumers"
  - rule: "prose.length"
    section: "intent"
    reason: "one bullet per gap the design names; each states today's behavior"
  - rule: "prose.length"
    section: "outcome"
    reason: "one bullet per breaking behavior; each states a condition and a result"
  - rule: "prose.length"
    section: "detail"
    reason: "the values, codes and decision tables are spelled out so the implementer can check them off"
  - rule: "prose.length"
    section: "acceptance"
    reason: "one scenario with a failure path per behavior of each flow"
  - rule: "prose.length"
    section: "questions"
    reason: "each decision and assumption carries the fact it rests on"
  - rule: "prose.sentence-length"
    section: "detail"
    reason: "the Code map lines list the files of each flow in one sentence each"
---
# canon 0.58a: record envelope, decision provenance, verification and validation

Source: nas:forca-storage/projects/pelago/2026-12-13-forca-pelago-integration/final-review/registry/canon-format.md (sha256 1941e7d1, historian review passed), sections 5 to 7; pelago GOAL 15.2 item 14; guillotine #936 (split into 0.58a and 0.58b, D1 to D3 decided, authority for the breaking schema changes of 0.58a), #938 (provisional approval for round 4 and Q1/Q2 recommendations), #946 (`preservation_event`, former F4 of the earlier brief, moved to 0.58b so all four PREMIS events sit on 0.58b's atomic journal and approval records), #764 and #768.

## Intent

A canon record says which kind and generation it is, when it was written and by whom. Today's git-tier filename ends in eight hex characters of Canon's own canonical JSON (12 hex characters for namespaced overlays), which catches body edits that leave the filename unchanged, while authenticity of authorship and authority comes from repository history and approval provenance. Several provenance and interoperability gaps remain:

- A record carries no self-describing digest in its body computed by a published canonicalization standard (RFC 8785 JCS); filename hashes depend on Canon's internal canonical JSON and do not travel with a record outside its path.
- A record does not say under what authority it was written: the approved policy, a delegation, or a human's own decision.
- When an agent records a human's decision, canon keeps the words and the tool. Where the human said them is optional, and for a brief it sits in a side file without the words.
- An approval does not say what the approver meant by it (approval, review, authorship or responsibility).
- Evidence has one verdict for two questions: was it built as specified, and does it serve its real user.
- The record kinds and how stable each one is exist only in canon's source; no generated list tells another tool what canon writes.
- A finding locates its target with free text, and many refusals put a flag spelling in `error.field`, which the atip/2 contract defines as a JSON Pointer into the input document.

## Desired outcome

==**Every record canon 0.58a writes carries its own content digest and the authority it was written under.**== Relayed human decisions carry their source, approvals their meaning. Evidence judges verification and validation apart.

0.58a is the first of two releases (guillotine #936, #946). It changes what canon writes and reads from now on. Existing records stay readable at their own generation, and the existing layout-and-rebind `canon migrate` command stays runnable in 0.58a. Release 0.58b extends `canon migrate` to rewrite older records and retire `approval-relay.json`, adds the `preservation_event` kind on one atomic journal, replaces `Approved:` lines with approval records, and moves signatures to DSSE.

- Every new closed-kind record has `digest`: `sha256:` and the SHA-256 of the record's RFC 8785 (JCS) form without that field. `digest` is a portable consistency check (not an authenticity proof: authorship and authority rest on repository history and approval provenance). Existing filename-digest verification stays in force, and `canon gate check` also recomputes `digest` for every record that carries one.
- Every new record has `authority`. Work records (reviews, evidence, findings, change decisions) also have `activity`, a word from canon's own list.
- A relayed human decision names the human (`on_behalf_of`) and where the words were said (`quoted_from`), or is refused. An approval says what it means (`meaning`).
- Evidence carries exactly one judgment: `verification` or `validation`, each with the verdict values of today.
- A generated kind registry (`kinds.json`) lists every kind with a stability state and guards stable kinds against breaking edits that name no owner decision.
- Findings can point into a record with an RFC 6901 JSON Pointer, and every refusal's `error.field` is a JSON Pointer.
- pelago, effectrum's tracer map, atip and lots guillotine verify compatibility with the 0.58a format before publication, and the consumer pull requests merge on the day 0.58a is published.

Every item above is a breaking change for a tool that reads canon's records or output. Step detail marks each as Breaking.

## User flow

==**Each flow names what a user or a tool sees after it.**==

1. F1 An agent or a human writes any record → the record carries `digest` and `authority`, and `activity` on a work record; `canon gate check` reports a record whose digest does not match.
2. F2 A human's decision is relayed by an agent (a brief or policy approval, a defer, drop or reopen, a divergence acceptance, a migrate commit) → the record names the human, the source and the exact words, and the approval its meaning; without a source the command is refused.
3. F3 An implementer or a person records evidence for a scenario → the record holds a verification or a validation judgment, and the gate and `canon status` read the two by the decision table of step F3.
4. F4 A contributor changes a record kind → the generated kind registry changes with it, and the drift check fails while it is stale or while a stable kind changed without a new owner decision.
5. F5 A reviewer raises a finding about a field of a record, or a command refuses an argument → the location is a JSON Pointer.
6. F6 canon 0.58a is published → pelago, effectrum, atip and lots guillotine pass their checks before publication. Relay and finding writers are audited, and each repository gets an upgrade issue.

## Step detail

==**0.58a changes what canon writes and reads from now on; it rewrites no existing record.**== A record keeps the generation it was written at, and canon reads each generation as it was defined. Names follow guillotine #768: a new gate rule is `<doc>/<kebab>` in a rule list (`canon-gate/record-digest-mismatch`), and the gate prints its kebab id as gate output does today. A new error code keeps atip's upper-case form. None has a `STD` prefix or a serial number.

### F1 Envelope: digest, authority, activity

Breaking: every existing kind's generation rises by one (Task, Change, Review, Finding to 3; every other kind to 2), and a record at the new generation carries the new fields.

- Every store route that writes or reads a closed `RecordKind` uses one shared sealing helper (`seal_record`) and one shared strict generation-dispatch validator (`validate_record`) in `canon-store`. That covers all four closed-kind layouts: the ledger partition (`partition.rs`), `_staging`, the archive (`archive.rs`, including typed archive evidence), and git-tier standard/unarchived routes (`git_tier.rs`: `plan_write`, `write_unarchived`, `Tier::write`, `scan_kind_where`). canon writes only the newest generation of each kind and reads every generation it ever wrote for it, each by that generation's own rules:
  - Task, Change, Review and Finding: generations 1 and 2 read as today, and 3 is new;
  - every other existing kind: generation 1 reads as today, and 2 is new;
- Namespaced overlay records (`git_tier.rs`: `write_namespaced`, `plan_namespaced`, `scan_namespaced_kind`) stay outside the closed `RecordKind` generation table: they keep their flat layout, body-`kind` match, and 12-hex filename content-digest verification, and `write_namespaced` neither strips nor invents closed-kind fields (`authority`, `activity`). If a namespaced overlay record carries a `digest` field, `scan_namespaced_kind` verifies its JCS `digest` too and reports a mismatch as `record-digest-mismatch`.
- The newest generation of every closed kind requires `digest` and `authority`, and `activity` where the kind has one. An older generation must carry none of the fields 0.58a adds (`digest`, `authority`, `activity`, `verification`, `validation`, `file_quote`, `pointer`, the format-2 provenance of F2).
- A record at a generation canon never wrote for its kind, an older-generation record carrying a new field, or a newest-generation record missing one fails its read on every closed-kind route (partition, `_staging`, archive, and git-tier unarchived). Commands report it as `RECORD_MALFORMED` with the reason `UNKNOWN_GENERATION`, `HYBRID_FIELDS` or `DIGEST_MISSING`, naming the file, and write nothing. `canon gate check` reports it as the blocking ledger violation `record-malformed`.
- `digest` is sealed by `seal_record` on every closed-kind record canon writes, computed at write time over the JCS form of the record without `digest`. `digest` is a self-describing consistency check; it does not establish authorship or authenticate authority (repository history and approval provenance do; per D1, brief and policy approvals stay unsigned, while risk and strategy approvals move from SSH to DSSE signatures in 0.58b).
- `canon gate check` retains existing filename-digest verification and recomputes `digest` for every committed record that carries one (ledger, archive, git-tier closed kinds, and namespaced overlays that carry `digest`). A mismatch is the blocking ledger violation `record-digest-mismatch`, naming the file.
- File names and digests:
  - the eight-character name digest of a closed-kind record file (and the 12-character name digest of a namespaced overlay) is computed and verified as today, over the whole record body, `digest` included; the fold's last tie-break stays that same body digest;
  - the digest of an attachment or a review artifact stays the SHA-256 of its raw bytes;
  - a brief's approval digest stays as today in both existing helpers: the Approved-stripped byte hash in `canon-ingest/src/markdown.rs` and the normalized approval-request digest in `brief_approve.rs`;
  - JCS applies only to the `digest` field of a JSON record.
- `authority` is one string on every newest-generation record. canon picks the first value that applies:
  1. `decision:<source>`: a human's own decision (F2). `<source>` is the decision's `quoted_from.source` when an agent relayed it (`guillotine:936` for a guillotine answer), or `direct` when the human ran the command. Written only by the decision commands of F2.
  2. `delegation:sha256:<hex>#<role>`: a record written under a `delegation:` entry of the approved policy, by the role it names.
  3. `policy:sha256:<hex>`: the approved policy (`.canon/policy.approval.json`) in force. Every other record written under an approved policy.
  4. `unapproved-policy`: written while no approved policy matches the policy file.
  A value outside this grammar fails the record's read as malformed.
- A brief approval writes no record in 0.58a, so its authority stays where it is today, on the `Approved:` line and beside it:
  - direct: a line with no mark;
  - relayed: the ` (relayed by …)` mark and the format-2 `approval-relay.json` entry of F2;
  - delegated: the ` (delegated to …)` mark, under the approved policy's `delegation:` entry.
  A delegated brief approval never approves the policy, as today: the policy is approved only by `canon policy approve` or by a human's own or relayed `canon briefs approve`, and never while its `code_scopes` or `delegation` differ from the last approved policy.
- `activity` is on the work-record kinds at the new generation and absent elsewhere. It is the record's PROV `prov:Activity` type, in canon's own words. Each writer path maps to exactly one value:
  - review: `plan-review` (`canon reviews brief`), `change-review` (`canon reviews change`), `scenario-review` (`canon reviews scenario`); these are every review canon writes;
  - evidence: `verification` (`evidence add` and `add-all` with a verification), `validation` (`evidence add --validation`), `audit` (`evidence audit`);
  - finding: `finding-raised` (`findings create`), `finding-closed` (`findings close`);
  - change_state: `deferral`, `drop` or `reopening` (`changes defer`, `drop`, `reopen`).
  Divergence records carry none in 0.58a. A new writer path of a work-record kind needs its own value, added in the change that adds the path.
- The kind registry (F4) carries the Dublin Core mapping bibliotheca uses when it takes in canon records: `actor` is `creator`, `at` is `created`, `quoted_from` is `source`.

Code map: `Envelope` and `RecordKind::schema_version` (`crates/canon-model/src/envelope.rs`) gain the fields and the bumped generations, with the bump-rule doc updated. `crates/canon-store` adds shared `seal_record` and `validate_record` helpers called across `partition.rs` (`validate_body`, `content_digest`), `archive.rs` (`classify_evidence` and archive scan/write), and `git_tier.rs` (`plan_write`, `write_unarchived`, `scan_kind_where`), plus optional JCS `digest` checking in `scan_namespaced_kind`.

JCS comes from a maintained crate (`serde_json_canonicalizer` or equal) whose RFC 8785 test vectors run in the canon-model tests. `canon-gate`'s ledger check gains `record-digest-mismatch` and `record-malformed`. The policy hold of a delegated approval is `policy_plan` in `brief_approve.rs`. The schemas in `crates/canon-model/schemas/` regenerate (`cargo xtask write`).

### F2 Relayed decisions: on_behalf_of, quoted_from, meaning

Breaking: a relayed decision needs `--relay-ref`, and `approval-relay.json` and `.canon/policy.approval.json` gain fields.

- A decision an agent records for a human (`--relayed-via`) needs `--relay-ref <source>` and non-blank words (`--note` or `--reason`). That covers:
  - `canon briefs approve`;
  - `canon policy approve`;
  - `canon changes defer`, `drop` and `reopen`;
  - `canon divergences accept`;
  - the existing layout-and-rebind `canon migrate --commit` (when it re-binds `Approved:` lines in 0.58a; 0.58b's record-format migration later retires `approval-relay.json` in favor of approval records).
  Without `--relay-ref` (or `relayRef` in `--input`) the command is refused with `INPUT_INVALID` reason `QUOTE_REQUIRED`. A source outside the grammar below is refused with reason `QUOTE_INVALID`, and blank words with reason `QUOTE_REQUIRED`. Each refusal writes nothing.
- `quoted_from` has:
  - `source`, where the human said it, one of: `buzz:<message id>` (8 to 64 lowercase hex characters), `guillotine:<n>` (a positive decimal number), `session:<session id>#<turn>` (a session id that `canon_model::SessionId::parse` accepts, as `--session` is checked today, then a positive decimal number), or an absolute `https://` URL without white space;
  - `via`, the question tool;
  - `exact`, the words as given, stored verbatim, never blank;
  - `prefix` and `suffix` (W3C Web Annotation TextQuoteSelector), absent unless known.
- Where each relayed decision keeps it:

  | decision | `on_behalf_of` (the human's name) and `quoted_from` live in |
  | --- | --- |
  | `canon changes defer`, `drop`, `reopen` | the `change_state` record |
  | `canon divergences accept` | the divergence record's acceptance |
  | `canon briefs approve` | the change's `approval-relay.json` entry (format 2, below) |
  | `canon policy approve` | `.canon/policy.approval.json` (format 2, below) |
  | existing `canon migrate --commit` (0.58a layout/rebind path) | the `approval-relay.json` entry of each re-bound approval, as for `canon briefs approve` (retired in 0.58b when approval records replace the sidecar) |

  The existing relay provenance stays where each command keeps it today: the `relay` object (the recording agent's role, actor and tool) on `change_state`, divergence acceptance and `.canon/policy.approval.json`, and the `(relayed by …)` actor and tool marker on the brief's `Approved:` line (while `approval-relay.json` keeps its sidecar entries).
- The two files get a versioned shape:
  - an `approval-relay.json` entry written by 0.58a has `format: 2`, the approval `digest`, `approved_at` (the time on its `Approved:` line), `on_behalf_of` and `quoted_from`. One entry per digest and approval time, so two approvals of one brief text keep two entries. An entry with no `format` is a 0.57 entry: its `ref` reads as a source with no words, and it is never presented as a quote;
  - `.canon/policy.approval.json` written by 0.58a has `format: 2`, `meaning: approval` and, when relayed, `on_behalf_of` and `quoted_from`. A file with no `format` reads as 0.57 wrote it.
- On read, a format-2 entry or file, or a new-generation record, with `on_behalf_of` and no well-formed `quoted_from` is malformed (`RECORD_MALFORMED` reason `QUOTE_MISSING`). Older records and entries read as they were written.
- `meaning` is a closed set: `approval`, `review`, `authorship`, `responsibility`. A new `Approved:` line shows the meaning after the time: `Approved: <name> <time> (approval) — "<words>" …`, the human-readable display of 21 CFR 11.50(b); the `(approval)` mark is outside the approval digest like the relay mark. Lines written before 0.58a are not edited (MEM-VIV-2612-0205-7). `approved_at` (`crates/canon-cli/src/brief.rs`) is updated to strip an optional trailing `(<meaning>)` token (from the closed set above) before the ` — ` em dash before parsing `<time>`, so both pre-0.58a lines and 0.58a lines return the exact timestamp for `approval_in` (reopening comparison via `reopened_since`) and `approval-relay.json` lookup (`digest` + `approved_at`).
- A brief's approval is still decided by its `Approved:` line, as today. Approval records that replace the line are 0.58b's.
- The `Approved:` line and its `approval-relay.json` entry are a pair, keyed by `(digest, approved_at)`. Relayed `canon briefs approve` always writes `approval-relay.json` atomically (temp file + rename) first, then updates `brief.md` atomically second:
  - if `approval-relay.json` breaks its schema, refuse with `RECORD_MALFORMED` and write nothing;
  - if `brief.md` already has a current (post-reopen) relayed `Approved:` line matching the caller's `(digest, approver, note, relay, tree)` and `approval-relay.json` has a matching entry for `(digest, approved_at)`: when that entry's `on_behalf_of` and `quoted_from` (`source`, `via`, `exact`) equal the caller's inputs, report unchanged; when they differ (for example a different `--relay-ref`), refuse with `INPUT_INVALID` reason `APPROVAL_PROVENANCE_CONFLICT` and write nothing so a rerun never overwrites or attaches another decision's provenance;
  - if `brief.md` has a current 0.58a relayed `Approved:` line (carrying `(approval)` and `(relayed by …)`) with no matching entry for `(digest, approved_at)` in `approval-relay.json`, refuse with `RECORD_MALFORMED` reason `QUOTE_MISSING` and write nothing (because the `Approved:` line does not carry `quoted_from.source`, a caller cannot prove a newly supplied `--relay-ref` belongs to that earlier approval);
  - if `brief.md` has no current valid `Approved:` line (absent or predating `reopened_since`), check `approval-relay.json` for an unpaired format-2 entry whose `approved_at` is strictly later than `reopened_since` (if any) and strictly later than any existing `Approved:` line's `approved_at`, and whose `(digest, on_behalf_of, quoted_from.{source, via, exact})` equals the caller's inputs: when found, reuse that entry's `approved_at` and write only the missing `Approved:` line (no duplicate entry); otherwise draw a fresh `approved_at`, write the format-2 entry to `approval-relay.json` first, and then write the `Approved:` line to `brief.md`.

Code map: `ChangeState`, `DivergenceStatus::Accepted` and `ApprovalRelay` (`crates/canon-model/src/records.rs`); `files/approval.rs` (`ApprovalRelayEntry`, `PolicyApproval`) and the regenerated `approval-relay.schema.json` and `policy-approval.schema.json`; `brief.rs` (`approved_at`, `approval_of`, `approval_in`), `relay.rs`, `brief_approve.rs`, `approval_relay.rs`, `policy_approval.rs`, `change_state.rs`, the divergence accept path and `migrate.rs`'s relay guard in `crates/canon-cli/src`; the `Approved:` line writer in `brief_approve.rs`.

### F3 Evidence: verification and validation

Breaking: `verdict` and `--verdict` are replaced for new records, and `canon status` moves to `statusVersion` 5.

- A new evidence record carries exactly one of `verification` or `validation`. Each takes `faithful`, `not_applicable` or `divergent`. Verification asks whether the work matches its scenario and specification: test runs at any proof level, audits included. Validation asks whether it serves its real user on a real device: a person's check, a device run.
- An evidence record of the older generation reads its `verdict` as a verification with the same value: that is what the generation meant. A review's or divergence acceptance's `checks` pin of the older generation reads the same way, so every review that counts today still counts.
- `canon evidence add` and `add-all` take `--verification <verdict>` in place of `--verdict`, with today's rules: derived from a bound `--report` when absent, refused as `faithful` over a failed or skipped case, and `faithful` by default with no report. `add-all` keeps choosing its scenarios from the bound report cases. `add-all --from-ci` refuses an explicit `--verification` before any write, as it refuses `--verdict` today, and keeps deriving every verdict from the reports.
- `canon evidence add` takes `--validation <verdict>` for a validation record; `--artifact` may bind its files. `--validation` with `--verification` or with `--report`, and `--validation` on `add-all`, are refused with `INPUT_INVALID` and write nothing.
- `canon evidence audit` writes `verification` with `activity: audit`, as its `verdict` today.
- Decision table (guillotine #936, D2). A judgment's latest record is per scenario, role and judgment kind, by the store's order (`at`, then generation, then digest), as today's latest evidence is per scenario and role.
  - Verification is read across roles exactly as today's verdict is: the same code path, with the field renamed.
  - Validation: the scenario reads divergent when any role's latest validation is `divergent` and not covered.
  - An older-generation evidence record is an audit when it carries the audit payload, as `EvidenceRecord` tells it today; a newest-generation one when its `activity` is `audit`. Audits are read only by the audit check, as today. They never supersede a scenario's verification and never count as one.

  | latest verification of the scenario | latest validation, any role | the gate and `canon status` read the scenario as |
  | --- | --- | --- |
  | none | any | as today with no evidence (uncovered); a validation alone never covers a scenario and never makes it divergent |
  | as today's latest verdict | none, `faithful` or `not_applicable` in every role | exactly as today's verdict reads |
  | as today's latest verdict | `divergent` in at least one role, not covered | divergent, as today's divergent verdict reads |

  `canon divergences accept` accepts a divergent validation even when the scenario has no verification yet, recording an acceptance pin keyed by project, scenario, role and judgment kind (`validation`). Per the decision table, while the scenario has no verification it still reads uncovered (never `divergent`, `validated` or `accepted`-as-covered); once a verification is later recorded, an unexpired matching acceptance covers that divergent validation. An accepted divergence covers one divergent judgment (a verification or a validation of one role), so the scenario reads divergent while any divergent latest judgment of any role or kind is not covered.

  The fold, the archive and promotion key acceptances by project, scenario, role and judgment kind, and the latest acceptance per key is chosen by the store's order. An older-generation acceptance has no role or kind: it keys as a verification acceptance covering every role, as today's acceptance covers the scenario.

  New pins (`checks`) record `verification` or `validation` with the verdict, so a pin matches the same judgment kind only. Covering a divergent validation, the acceptance lapses at its expiry or when a newer validation of that scenario and role is recorded, as it does for verification today. Staleness rules do not change. A validation is never required by default.
- `canon status` subjects keep `evidenced`, `divergent` (divergent by the table) and `accepted` (unchanged: counting only scenarios with a verification whose divergences are covered), and gain `validated`: the scenarios that have a verification, have at least one role whose latest validation is `faithful`, and have no role whose latest validation is `divergent` (so a scenario with no verification is never counted in `validated`, matching the decision table above); a `not_applicable` validation neither adds nor blocks. `statusVersion` becomes 5.
- `canon gate check` reports three ALCOA+ items for evidence:
  - Original, reported per record in four groups: bound to a report (its report attachment's sha256 must match, as the attachment check requires today); bound to artifacts only (each sha256 must match); bound to no file (passes on its `digest` and is counted as `no bound source`); older generation with no `digest` (counted as `no digest`, checked by its file name digest as today). A mismatch in the first two groups is the existing attachment violation. A bound JUnit, Cucumber or Swift Testing report keeps today's parser and case binding.
  - Complete: the scenarios in scope with no verification. When `spec_coverage` is configured in `policy.yaml`, this matches the existing coverage report; when `spec_coverage` is omitted (`coverage_off_scenarios`), ALCOA+ `Complete` still reports the count of `latest_scenarios` with no verification as informational summary output without activating `spec_coverage` violations or changing the gate's exit code.
  - Consistent: a latest judgment that differs from the judgment it superseded (same scenario, role, judgment kind and code tree). It is reported as the advisory `evidence-inconsistent`.
  The existing coverage and attachment checks keep their codes and severities.
- A finding's `file_ref` preserves today's contract for plain paths (existing, deleted or missing files) and adds `file_quote` for ranged citations (`path:L` or `path:start-end`):
  - plain path (`path`, no `:line`/`:start-end`), including a finding about a deleted or missing file: accepted as today with `file_quote` omitted;
  - ranged citation (`path:L` or `path:start-end`): resolved against the finding's bound reviewed revision (`--reviewed-rev`, default `HEAD`; reading from the working tree when `--reviewed-rev` is omitted and the file is locally modified or untracked) to store `file_quote` (`exact` for the cited lines, `prefix` and `suffix` up to 32 characters around them). A ranged citation whose file does not exist at the bound revision or whose line range is out of bounds is refused with `INPUT_INVALID` reason `FILE_REF_UNREADABLE` and writes nothing; to cite lines of a deleted file from an earlier revision, the caller passes `--reviewed-rev <rev>` or cites the plain path without line numbers.
  - `file_ref`, `file_quote` and `pointer` all round-trip across `canon findings create`, `canon findings close` and `canon findings list`.

Code map: `EvidenceVerdict`, `EvidenceRecord`, `CheckPin` and `DivergenceStatus::Accepted` (`records.rs`); `crates/canon-cli/src/cli/evidence.rs`, `evidence.rs`, `evidence_attach.rs`; the verdict readers in `canon-gate` (`spec_coverage.rs`, `checkbox.rs`, `ledger.rs`, `staleness.rs`, `coverage.rs`, `risk.rs`, `audit.rs`) and `canon-store/src/archive.rs`; `crates/canon-cli/src/status.rs` (`STATUS_VERSION`); `Finding` (`records.rs`) and `crates/canon-cli/src/finding.rs`.

### F4 Kind registry and stability states

- `cargo xtask write` generates `crates/canon-model/schemas/kinds.json`. Each record kind has one entry with the fields of the archive repository's `kinds.json`: `id` (the wire name), `name`, `state`, `tier` (`canonical`), `house` (`canon(canon-owner)`) and `schema` (`{repo, path}` of the kind's schema file). canon adds:
  - `generation`: the kind's current generation;
  - `schema_digest`: the SHA-256 of its schema file;
  - `decision`: the owner's recorded decision behind the kind's last incompatible change; `guillotine:936` for every kind 0.58a changes.
  The file also carries the Dublin Core mapping of F1.
- `state` uses the five words of the numbering agreement: `draft`, `candidate`, `stable`, `deprecated`, `withdrawn`. Every kind 0.57 writes (the thirteen closed kinds) is `stable`, and the retired `session` and `event` kinds are `withdrawn` with no schema. A change's own states (proposed, in progress, completed, archived) are work states and do not change.
- `cargo xtask check-generated` and the canon-model drift test fail on a stale `kinds.json`.
- A stability test reads every release tag (`v*`) reachable from HEAD with git: each release's `kinds.json`, or, for a release that has none, its schema files.
  - A kind that was `stable` in any release stays protected, whatever its state now and even if a later release removed it.
  - The baseline of a protected kind is the most recent release that published its schema. The automated stability test checks structural compatibility in both directions:
    - *Reader compatibility (accepted shapes)*: a schema change is incompatible if it can reject any record the baseline accepted (a field removed or renamed, a field made required, a type or enum narrowed, a field's type changed, or the kind removed).
    - *Writer compatibility (emitted shapes)*: a schema change is incompatible if it lets canon emit values a strict baseline consumer cannot decode (for example, adding a new variant to an existing closed enum, widening a typed field's shape, or adding a property to an object whose baseline schema forbids additional properties with `additionalProperties: false`).
    A changed description, a property reordering, or an added optional field whose type is self-contained on an open object (one whose baseline schema does not set `additionalProperties: false`) is structurally compatible.
  - Semantic compatibility — changes in field meaning that leave JSON Schema shapes identical (for example, redefining `faithful`, changing timestamp timezone semantics, or reversing a boolean's polarity) — cannot be decided by schema diff alone and is checked explicitly during release review with the owner decision.
  - An incompatible structural change needs a `decision` that no earlier release recorded for that kind. Otherwise the test fails, bumped generation or not, and committing a regenerated schema with the registry does not pass.
  - For 0.58a, the baseline is 0.57's schema files, and every changed kind names `guillotine:936`.
  - A test cannot prove that a decision is the owner's or that it covers the change. `decision` names a guillotine number or a team-memory id, and the release review checks both semantic compatibility and that the decision covers each incompatible change it is named for.

Code map: `crates/canon-model/src/gen.rs` and `schema_export.rs`; `xtask`.

### F5 Locations as JSON Pointers

Breaking: `error.field` values change for every refusal that names a flag today, and findings gain `--pointer`.

- `canon findings create` takes `--pointer <record path>#<json pointer>`: a committed record at its kind's newest generation, and an RFC 6901 pointer into it. The finding stores the target's `digest`, the pointer, and the path as written. Readers resolve the target by its `digest` across the ledger and the archive, so archiving the target does not break the pointer.
  - Migration contract with 0.58b: a migration that rewrites a target record must remap, in the same run, the `digest`, `path`, and `pointer` (when field names change, e.g. `/verdict` → `/verification`) of every finding pointing at it. Before 0.58a's `--pointer` contract ships, the 0.58b brief (`canon-0-58b-migrate-dsse`) must record finding digest and JSON Pointer remapping in its reference inventory and migration contract, and 0.58b must test end-to-end remapping across `canon migrate`.
  - A pointer that does not resolve in that record is refused with `INPUT_INVALID` reason `POINTER_UNRESOLVED`.
  - A target at an older generation, which has no `digest`, is refused with reason `POINTER_TARGET_LEGACY`.
  - `canon findings close` copies the pointer (and `file_quote`) as it copies `file_ref` today, and `canon findings list` outputs all three.
- A refusal or a warning about one argument or one member of the input document sets `field` to the JSON Pointer of that member in the `--input` document. That is the argument's camelCase key (`/session` for `--session`), the index for a batch item (`/2/session`), and the path into a nested value, each token escaped by RFC 6901 (`~0` for `~`, `~1` for `/`). Warnings follow the same rule.
- A refusal about no single member leaves `field` absent, and no refusal names a flag spelling there. A test walks every argument rule `canon schema` publishes and checks that each of its refusals sets `field` this way.

Code map: the 69 `.field("--…")` calls and the `.field(flag)` calls in `crates/canon-cli/src` move to `atip::pointer`; `Finding` and `crates/canon-cli/src/finding.rs` for `--pointer`.

### F6 Consumers and repositories on the same day

- The contracts 0.58a changes, all listed under `Breaking` in the release notes:
  - CLI: `--verdict` replaced by `--verification` and `--validation`; `--relay-ref` required with `--relayed-via`; `canon findings create --pointer`; ranged `--file-ref path:L` / `path:start-end` resolved against the bound reviewed revision and refused with `FILE_REF_UNREADABLE` when missing or out of bounds (plain paths unchanged);
  - `--input` keys: `verdict` replaced by `verification` and `validation`; `pointer` added; `relayRef` required on relayed inputs;
  - records: the envelope fields, evidence judgments, review and acceptance `checks` pins, `file_quote` and `pointer` on findings;
  - files: `approval-relay.json` and `.canon/policy.approval.json` format 2, the `(approval)` mark on new `Approved:` lines in brief bodies, the new `kinds.json`;
  - output: `canon status` `statusVersion` 5 with `validated`, and `error.field` as a JSON Pointer on refusals and on `meta.warnings`.
- Every known reader and writer of canon's format, with its check and owner:

  | consumer | what it reads or writes | effect of 0.58a | check before publication | owner |
  | --- | --- | --- | --- | --- |
  | pelago status tool | `canon query --kind evidence` (`verdict`, `schema`, `actor.role`), `canon status` | breaks: `verdict`, `statusVersion` | its tests pass on query and status output of a 0.58a build over a repository holding both 0.57 and 0.58a records (`verdict` at the older generation, `verification` and `validation` at the new) | pelago-owner |
  | effectrum tracer map (`map collect`) | `canon status` subject counts, `canon query` of evidence and reviews, pinned version | breaks: pin, `statusVersion`, evidence fields | pins 0.58a and `statusVersion` 5; its tests decode status, evidence and review output of a 0.58a build over that mixed repository; usage lines of `status.schema.json` revised (Buzz d04beb80) | effectrum-owner |
  | atip status collector | `canon status`, a digest over the `.canon/` files, pinned version | breaks: pin, `statusVersion` | pins 0.58a and `statusVersion` 5; its digest is recomputed on a repository that 0.58a wrote to | atip-owner |
  | lots product board | each repository's `status.json` (schemaVersion 3) that the tracer map writes | none while the tracer map keeps `status.json` at 3 | its tests pass on a `status.json` the 0.58a tracer map wrote | lots-owner |
  | lots guillotine | a brief's body (`canon briefs get --body`) and approval digest | new `Approved:` lines carry `(approval)`; the digest does not change | its contract tests (`apps/guillotine/src/contract.ts`) pass on both pre-0.58a and 0.58a brief bodies with `(approval)` lines; PR opened if code changes are needed, else passing test receipt recorded in 0.58a release PR | lots-owner |
  | relay and finding writers (scripts, CI, agent skills/templates across the 25 repositories) | `--relayed-via` on the five F2 commands, `canon findings create --file-ref` | `--relayed-via` now requires `--relay-ref` and non-blank words; ranged `--file-ref` must resolve at the bound revision | all 25 repositories' scripts, workflows and skills (`canon/skills/`, `forca`, `agent-catalog`) audited before publication: `--relayed-via` callers pass `--relay-ref` (or are updated/retired), and `--file-ref` callers conform to plain-path or valid-range rules | canon-owner + repo owners |
  | readers of `.canon/` files directly | atip's digest (above); no other reader was found in the 25 repositories | none beyond atip | as atip | each repository's owner |
  | pelago `design.json` generator (named in the breaking-change register) | no canon output: pelago's tools hold no canon reader besides the status tool | none | pelago-owner confirms in the pelago pull request | pelago-owner |
  | evidence writers in every repository (CI `canon evidence add-all --from-ci` with reports, agents) | `canon evidence add`, `add-all` | none for report-derived verdicts; `--verdict` is refused | no script in the 25 repositories passes `--verdict` (searched) | each repository's owner |

- Delivery is coordinated, and canon 0.58a is not published until all four consumer checks pass (pelago, effectrum and atip pull requests green on the mixed-repository output and approved ready to merge, plus lots guillotine contract tests green on 0.58a `Approved:` lines) and the relay/finding caller audit is complete with every incompatible caller updated or explicitly retired. Consumer pull requests merge on the day canon publishes, and canon's release pull request records each merge and check receipt.
- A release with a consumer missing needs an exception decision. The owner answers it on a guillotine ticket, the channel of #936. It is a decision, not hands-on work, so the normal path and the exception path both run without a human's hands.
- On the day of release, the canon owner agent (canon-owner, or any maintainer acting in that role; no step needs the human) opens one `forca issue create` per repository that has a `canon.yaml`, naming the Breaking items. The list is the union of the breaking-change register's 22 repositories and the repositories with `canon.yaml` in the owner's workspace (25 today: 3d-oshiz-lab, agent-catalog, agent-governance, agent-memory, archive, atip, benthos, canon, effectrum, forca, intranet, kino, lots, lute, nabom-log, oshiz-qa, pelago-site, pelago, pelgram, pit-wall, pixel-forge, quire, rhei-ui, sprix, vivid-ui).
- canon's release notes carry a `Breaking` section listing every Breaking item above, and say that 0.58b rewrites older records and moves signatures to DSSE.

## Acceptance

==**Each scenario runs against a canon 0.58a build in a scratch repository, and each failure path leaves the repository's files byte for byte unchanged unless it says otherwise.**==

- F1 Scenario: a record written by any command through `seal_record` carries a `digest` equal to the SHA-256 of its JCS form without `digest`, alongside its existing filename digest. The JCS implementation passes the RFC 8785 test vectors. Failure path: a committed record whose `detail` text is edited (keeping valid JSON, with or without updating the filename) fails `canon gate check` with `record-digest-mismatch` naming the file.
- F1 Scenario: an evidence record written under the approved policy carries `authority: policy:sha256:<the approved digest>` and `activity: verification`. Failure path: with the policy file edited after approval, the same command writes `authority: unapproved-policy` (while `canon gate check` still fails closed on the unapproved policy mismatch).
- F1 Scenario: older generation-1 and generation-2 records sit across ledger, archive, `_staging` and git-tier unarchived routes. The repository passes `canon gate check`, and every route reads unchanged. Failure path: across all four routes, three malformed records fail with `RECORD_MALFORMED` and write nothing. They are a newest record missing `digest` (`DIGEST_MISSING`), an older record with `digest` (`HYBRID_FIELDS`), and a generation-4 Review (`UNKNOWN_GENERATION`).
- F1 Scenario: valid namespaced overlay records written by `write_namespaced` pass `scan_namespaced_kind` unchanged. Failure path: a tampered overlay body fails filename-digest verification, and an overlay carrying a mismatched JCS `digest` reports `record-digest-mismatch`.
- F1 Scenario: each writer path of the `activity` table writes its value. A record's file name and its place among records with equal `at` come from today's name-hash and fold algorithms applied to its new body. Failure path: a record with an `activity` outside the table fails its read as malformed.
- F1 Scenario: a delegated `canon briefs approve` writes the ` (delegated to …)` line and records no policy approval. Failure path: with the policy's `delegation` changed since its last approval, a human's own `canon briefs approve` leaves the policy unapproved and names the held key.
- F1 Scenario: a brief's approval digest matches before and after 0.58a in `canon-ingest/src/markdown.rs` and `brief_approve.rs`. An attachment's sha256 stays that of its raw bytes. Failure path: an edit to a brief after approval still makes the approval stale.
- F2 Scenario: a relayed `canon briefs approve` writes a format-2 `approval-relay.json` entry with `digest`, `approved_at`, `on_behalf_of` and `quoted_from`. Its `Approved:` line carries `(approval)`. `approved_at`, `approval_in` (reopening before vs after approval) and `approval-relay.json` lookup all succeed on both pre-0.58a lines (without `(approval)`) and 0.58a lines (with `(approval)`). A second approval of the same brief text after a reopen keeps two entries, and a 0.57 entry reads with its `ref` as a source with no words. Failure path: the same call is refused and writes nothing without `--relay-ref` (`QUOTE_REQUIRED`), with blank words (`QUOTE_REQUIRED`), or with `--relay-ref not-a-source` (`QUOTE_INVALID`).
- F2 Scenario: entry-first crash recovery completes cleanly without misattributing provenance. Stop a relayed approval after its format-2 `approval-relay.json` entry and before its `Approved:` line. A same-inputs rerun reuses `approved_at` and writes the line once without duplicating the entry, even after an earlier reopened approval for the same digest. Retrying with different relay inputs (`--relay-ref` or `--note`) does not reuse the unpaired entry and writes its own entry and line. Failure path: a 0.58a relayed `Approved:` line missing its sidecar refuses with `RECORD_MALFORMED` (`QUOTE_MISSING`). A rerun over an already-paired approval with a different `--relay-ref` refuses with `INPUT_INVALID` (`APPROVAL_PROVENANCE_CONFLICT`). A relay file breaking its schema refuses with `RECORD_MALFORMED`. Each refusal writes nothing.
- F2 Scenario: relayed `canon changes defer`, `drop` and `reopen` each write a `change_state` record with `on_behalf_of`, `authority: decision:<source>` and `quoted_from`. Failure path: each of them without `--relay-ref`, with blank words, or with `--relay-ref not-a-source` is refused with `QUOTE_REQUIRED` or `QUOTE_INVALID` and writes nothing.
- F2 Scenario: relayed `canon divergences accept`, `canon policy approve` and the existing layout/rebind `canon migrate --commit` (re-binding an `Approved:` line in 0.58a) keep the source and words where the F2 table says. Failure path: each without `--relay-ref`, with blank words, or with `--relay-ref not-a-source` is refused with `QUOTE_REQUIRED` or `QUOTE_INVALID` and writes nothing. A `session:` source whose id `SessionId::parse` refuses is `QUOTE_INVALID`.
- F2 Scenario: a direct `canon policy approve` writes `meaning: approval` and `authority` is not relayed. Failure path: a committed 0.58a `change_state` record with `on_behalf_of` and no `quoted_from` fails its read as malformed.
- F3 Scenario: `canon evidence add --verification faithful` writes `verification: faithful`. Failure path: `--verification faithful` over a bound report with a failed case is refused.
- F3 Scenario: `canon evidence add` with a bound report whose case failed and no flag writes `verification: divergent`, and `add-all --from-ci` derives every verification from the reports. Failure path: `--verdict` is refused as an unknown argument, and `add-all --from-ci --verification faithful` is refused before any write.
- F3 Scenario: on a scenario that already has a faithful verification, `canon evidence add --validation faithful --artifact <file>` writes a validation, and `canon status` counts it in `validated`. Failure path: `--validation` with `--verification`, with `--report`, or on `add-all`, is refused with `INPUT_INVALID` and writes nothing.
- F3 Scenario: take a scenario with a faithful verification. When its roles' latest validations are all `not_applicable`, it is not counted in `validated`; with one `faithful` and one `not_applicable`, it is counted. Failure path: a scenario with a faithful verification and only `not_applicable` validations reads exactly as its verification reads.
- F3 Scenario: a scenario with no verification and a divergent validation reads uncovered. `canon divergences accept` records a validation acceptance pin while the scenario still reads uncovered. Once a verification is later added, that unexpired acceptance covers the divergent validation. Failure path: a validation-only scenario is never counted in `divergent`, `validated` or `accepted`.
- F3 Scenario: on a scenario with a faithful verification, one role's latest validation is divergent and another role's is faithful. The scenario reads as divergent in the gate and in `canon status`, and is not counted in `validated`. Failure path: an accepted divergence covering that validation lapses when a newer validation of that role is recorded.
- F3 Scenario: one role's latest verification and latest validation are both divergent, and one accepted divergence covers the validation; the scenario reads divergent. Accepting the verification too makes it read as accepted, and it still does after the records are archived and promoted. Failure path: an acceptance pinned to the verification does not cover the validation.
- F3 Scenario: an older-generation evidence record with `verdict: faithful` reads as a faithful verification, and a review pinned to it still counts. An older-generation acceptance still covers its scenario's divergent verification in every role. Failure path: an older-generation audit record, told by its audit payload, does not supersede a newer ordinary verification.
- F3 Scenario: the ALCOA+ summary counts report-bound, artifact-only, unbound and older-generation evidence records in their four groups. It reports `Complete` both with `spec_coverage` enabled and with `spec_coverage` omitted, exiting 0 without activating coverage violations. Failure path: a report-bound or artifact-only record whose file changed by one byte fails with the attachment violation. A latest verification that differs from the one it superseded on the same code tree is reported as `evidence-inconsistent`.
- F3 Scenario: a finding with `--file-ref path:3-4` resolves against the bound reviewed revision and stores `file_quote.exact`. With `--reviewed-rev <old>`, it quotes lines from an earlier commit of a later-deleted file. A plain `--file-ref missing.rs` without line numbers succeeds with no `file_quote`. `file_ref`, `file_quote` and `pointer` round-trip through `findings close` and `findings list`. Failure path: a ranged `--file-ref` to a file missing at the bound revision or with out-of-bounds lines is refused with `FILE_REF_UNREADABLE` and writes nothing.
- F4 Scenario: `kinds.json` lists the thirteen closed kinds and the two withdrawn ones with their states, schema digests and `guillotine:936`, and `cargo xtask check-generated` passes. A changed description or an added self-contained optional field on an open baseline object passes the stability test. Failure path: reusing an earlier decision fails the stability test when making a field required in `review`, adding a closed-enum variant, or adding a property to a closed object (`additionalProperties: false`). That failure holds with or without a generation bump, and removing a kind that was stable in an older release also fails.
- F5 Scenario: `canon findings create --pointer <record>#/verification` stores the pointer and the target's digest, resolves across ledger and archive, and round-trips through `findings close` and `findings list`. The 0.58b brief records finding digest and pointer remapping in its reference inventory before 0.58a's pointer contract ships. Failure path: a pointer that does not resolve is refused with `POINTER_UNRESOLVED`, and a pointer into an older-generation record with `POINTER_TARGET_LEGACY`.
- F5 Scenario: a refusal for `--session` has `field` `/session`, and the same refusal for the third item of an `--input` batch has `/2/session`. A refusal about a nested key `a/b` has `~1` in its pointer. Failure path: a refusal about no single argument has no `field`, and a warning about `--session` has `field` `/session`.
- F6 Scenario: the pelago, effectrum and atip pull requests pass their checks on mixed 0.57 and 0.58a repository output. The lots board tests pass on a `status.json` written by the 0.58a tracer map. The lots guillotine contract tests pass on pre-0.58a and 0.58a `(approval)` brief bodies, and the 25-repository relay and finding caller audit is green. Failure path: any missing consumer check or unaudited incompatible caller causes the release checklist to refuse publication until the owner records an exception decision.

## Questions and assumptions

Decided by the owner in guillotine #936:

- Split: this change is 0.58a. Release 0.58b is `canon-0-58b-migrate-dsse`, which covers the migration journal, approval records, SSH to DSSE, and (per guillotine #946) the `preservation_event` record kind for all four PREMIS events.
- D1: canon 0.58 does not sign brief or policy approvals. They stay unsigned and are trusted by path: direct by repository write access, relayed by the openable `quoted_from` source, delegated by the approved policy's `delegation:` entry and its plan review.
- D2: the decision table of step F3.
- D3: the key fingerprint spelling, used by 0.58b.
- #936 is the recorded decision for every breaking schema change of 0.58a, recorded in F4's `decision` field.
- #946 (decided by the owner, 2026-12-17, option `move-f4`): moves `preservation_event` (former F4 of the earlier brief) into 0.58b so all four PREMIS events (`policy assignment`, `digital signature validation`, `migration`, `fixity check`) sit on 0.58b's single atomic journal and approval records without a temporary 0.58a witness protocol.

Assumptions:

- Older-generation records stay as they are in 0.58a and are read by their generation's rules. Existing typed readers already accept some generation-1 and generation-2 shapes; 0.58a makes strict generation dispatch uniform across all partition, archive and git-tier routes without adding a second write path. 0.58b's `canon migrate` rewrites older records.
- Existing evidence reads as verification only. A validation cannot be inferred from a free-text class.
- 0.58a changes nothing in remote mode beyond the records it writes; a remote copy carries the new records and files as it carries every other. A remote-mode fixture runs the F1 and F2 scenarios.
- Design §5.2 citations (Q2 below) was provisionally approved in guillotine #938 pending final owner confirmation; implementation follows the recommendation (TextQuoteSelector on findings only) unless overturned. (Q1 from #938, covering which PREMIS events canon writes, moves to 0.58b with `preservation_event` per guillotine #946.)

Questions, provisionally decided in guillotine #938 and subject to owner confirmation:

- Q2 Do evidence records carry line citations as findings do? Recommended, provisionally approved in #938: no. Evidence keeps its report and artifact bindings, which pin the source bytes by sha256. The alternative is a `file_quote` on evidence as on findings.

Question for the archive owner, after release, from design section 6 step 6: move archive's rule ids to the `<doc>/<kebab>` form. canon has no `STD-` ids, so guillotine #768 changes no existing canon id.

## Out of scope

- 0.58b (`canon-0-58b-migrate-dsse`): rewriting older records to the current generation with `digest` and `authority`, approval records that replace the `Approved:` line, retiring `approval-relay.json`, the migration journal and its recovery, SSH signatures to DSSE, and the `preservation_event` record kind with all four PREMIS events (`policy assignment`, `digital signature validation`, `migration` and `fixity check`, moved from 0.58a by guillotine #946).
- Signing brief and policy approvals (D1).
- canon's own rule registry (design section 4) and the `STD-` ids of other repositories; the archive repository's rule ids.
- Line citations on evidence records, unless the owner's answer to Q2 says otherwise; findings carry them (F3).
- A PROV export format; `activity` carries the vocabulary.
- Requiring a validation by default (D2).
- ISO 15489 and ISO 23081 clause citations; canon follows their outline only (MEM-VIV-2612-1458-0).

## Materials

- The owner's words: "캐논쪾은 그.. 내가 규격, 스탠다드 관련 조사도 시켰었거든? 그것까지 생각해서 캐논의 포맷을 재설계할 필요가 있음." (pelago GOAL 15.2 item 14, 2026-12-14); "구입은 하지 않아. 엄격하게 지키려는건 아니야. 최대한 맞추려고 할뿐." (MEM-VIV-2612-1458-0); guillotine #764 "DSSE로 옮김" (MEM-VIV-2612-1472-2); guillotine #768 (rule names); guillotine #936, option "split" (relayed by the main session, 2026-12-17); guillotine #946, option "move-f4" (decided by the owner, 2026-12-17).
- Design: `final-review/registry/canon-format.md`, its historian review, and the breaking-change register `final-review/registry/breaking-changes/canon-owner.md`.
- Team memory: MEM-VIV-2612-0205-7 (approved briefs are never edited), MEM-VIV-2612-0211-6 (approval digest read at approval time), MEM-VIV-2612-0999-4 (delegated brief approval), MEM-VIV-2612-0769-7 (reviewer session id).
- Standards read: RFC 8785; RFC 6901; atip 0.8 `error.field`.
- Consumers read: pelago `tools/status/canon.ts`, effectrum `tools/tracer/src/map/canon.rs`, atip `scripts/status.ts`, lots `apps/products/src/domain/status.ts` and `apps/guillotine/src/contract.ts`; pelago `tools/` has no other canon reader. Survey: `.canon/policy.yaml` and `canon.yaml` of the 25 repositories, and their scripts for `--verdict` (none).
- Earlier reviews of the combined brief (rounds 1 to 3, reviews 01M9ZKA0CSW94G1715P0RBSNQP, 01M9ZMVW4GFQ6ZACY3Y7NRQV5M, 01M9ZQARMA1WVRWN4K2VFE345B): `final-review/outsourcing/canon-owner-0-58-format-brief-review.r{1,2,3}.result.md`.

Approved: journey 2026-12-17T03:23:36Z — "clean plan review: round 9 approve, no open blocker (review 01MA102QEE5NF27EBB9DYAPGVY)" (delegated to orchestrator secretariat-SEN under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA102QEE5NF27EBB9DYAPGVY) (code tree fb0ad37d940a25fe0bbadc81cb790ab4b540efd4) (brief sha256:a4963d4a75bd964ef17438c14f6fa3d0610bf1429c599bf5a41a6d49d0630188)
