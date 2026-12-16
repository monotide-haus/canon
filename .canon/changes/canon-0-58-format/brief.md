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
    reason: "the first half of a breaking format cutover (guillotine #936): seven behaviors, each with its codes and its consumers"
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

Source: nas:forca-storage/projects/pelago/2026-12-13-forca-pelago-integration/final-review/registry/canon-format.md (sha256 1941e7d1, historian review passed), sections 5 to 7; pelago GOAL 15.2 item 14; guillotine #936 (split into 0.58a and 0.58b, D1 to D3 decided, authority for the breaking schema changes of 0.58a), #764 and #768.

## Intent

A canon record says which kind and generation it is, when it was written and by whom. Nothing else about it can be checked or traced:

- A reader cannot confirm that a record is the one that was written. The record holds no digest of itself; the file name ends in eight hex characters of a canonical JSON that no published standard defines.
- A record does not say under what authority it was written: the approved policy, a delegation, or a human's own decision.
- When an agent records a human's decision, canon keeps the words and the tool. Where the human said them is optional, and for a brief it sits in a side file without the words.
- An approval does not say what the approver meant by it (approval, review, authorship or responsibility).
- Evidence has one verdict for two questions: was it built as specified, and does it serve its real user.
- Preservation actions on the records leave no record: a policy taking effect, a signature being checked.
- The record kinds and how stable each one is exist only in canon's source; no generated list tells another tool what canon writes.
- A finding locates its target with free text, and many refusals put a flag spelling in `error.field`, which the atip/2 contract defines as a JSON Pointer into the input document.

## Desired outcome

==**Every record canon 0.58a writes carries its own content digest and the authority it was written under.**== Relayed human decisions carry their source, approvals their meaning. Evidence judges verification and validation apart. Policy and signature actions are recorded as PREMIS events.

0.58a is the first of two releases (guillotine #936). It changes what canon writes and reads from now on. Records written before it stay as they are, readable at their own generation, until 0.58b's `canon migrate` rewrites them and moves signatures to DSSE.

- Every new record has `digest`: `sha256:` and the SHA-256 of the record's RFC 8785 (JCS) form without that field. `canon gate check` recomputes it for every record that carries one.
- Every new record has `authority`. Work records (reviews, evidence, findings, change decisions) also have `activity`, a word from canon's own list.
- A relayed human decision names the human (`on_behalf_of`) and where the words were said (`quoted_from`), or is refused. An approval says what it means (`meaning`).
- Evidence carries exactly one judgment: `verification` or `validation`, each with the verdict values of today.
- A new record kind holds preservation events, each typed with a PREMIS 3.0 event-type label.
- A generated kind registry (`kinds.json`) lists every kind with a stability state and guards stable kinds against breaking edits that name no owner decision.
- Findings can point into a record with an RFC 6901 JSON Pointer, and every refusal's `error.field` is a JSON Pointer.
- pelago, effectrum's tracer map and atip read the 0.58a format on the day 0.58a is published.

Every item above is a breaking change for a tool that reads canon's records or output. Step detail marks each as Breaking.

## User flow

==**Each flow names what a user or a tool sees after it.**==

1. F1 An agent or a human writes any record → the record carries `digest` and `authority`, and `activity` on a work record; `canon gate check` reports a record whose digest does not match.
2. F2 A human's decision is relayed by an agent (a brief or policy approval, a defer, drop or reopen, a divergence acceptance, a migrate commit) → the record names the human, the source and the exact words, and the approval its meaning; without a source the command is refused.
3. F3 An implementer or a person records evidence for a scenario → the record holds a verification or a validation judgment, and the gate and `canon status` read the two by the decision table of step F3.
4. F4 A policy is approved or a signed approval is accepted → a preservation event with its PREMIS label is written, and `canon query --kind preservation_event` lists it.
5. F5 A contributor changes a record kind → the generated kind registry changes with it, and the drift check fails while it is stale or while a stable kind changed without a new owner decision.
6. F6 A reviewer raises a finding about a field of a record, or a command refuses an argument → the location is a JSON Pointer.
7. F7 canon 0.58a is published → pelago, effectrum's tracer map and atip read the new format the same day, and each repository that uses canon has an upgrade issue.

## Step detail

==**0.58a changes what canon writes and reads from now on; it rewrites no existing record.**== A record keeps the generation it was written at, and canon reads each generation as it was defined. Names follow guillotine #768: a new gate rule is `<doc>/<kebab>` in a rule list (`canon-gate/record-digest-mismatch`), and the gate prints its kebab id as gate output does today. A new error code keeps atip's upper-case form. None has a `STD` prefix or a serial number.

### F1 Envelope: digest, authority, activity

Breaking: every kind's generation rises by one (Task, Change, Review, Finding to 3; every other kind to 2), and a record at the new generation carries the new fields.

- `digest` is on every record canon writes. canon computes it at write time over the JCS form of the record without `digest`. A record at the new generation without `digest` fails its read as malformed. An older-generation record has none and reads as before.
- `canon gate check` recomputes `digest` for every committed record that carries one (ledger and archive). A mismatch is the blocking ledger violation `record-digest-mismatch`, naming the file.
- File digests do not change. The eight-character name digest of each record file names the file. The digest of an attachment or a review artifact stays the SHA-256 of its raw bytes. A brief's approval digest stays as today: the SHA-256 of the brief without its `Approved:` lines, trailing white space normalized. JCS applies only to the `digest` field of a JSON record.
- `authority` is one string. canon picks the first value that applies:
  1. `decision:<source>`: a human's own decision (F2). `<source>` is the decision's `quoted_from.source` when an agent relayed it (`guillotine:936` for a guillotine answer), or `direct` when the human ran the command. Written only by the decision commands of F2.
  2. `delegation:sha256:<hex>#<role>`: a delegated approval by the role a `delegation:` entry of the approved policy names.
  3. `policy:sha256:<hex>`: the approved policy (`.canon/policy.approval.json`) in force. Every other record written under an approved policy.
  4. `unapproved-policy`: written while no approved policy matches the policy file.
  A value outside this grammar fails the record's read as malformed. Records of older generations have no `authority`.
- `activity` is on the work-record kinds at the new generation and absent elsewhere. It is the record's PROV `prov:Activity` type, in canon's own words:
  - review: `plan-review`, `change-review` or `scenario-review`;
  - evidence: `verification`, `validation` or `audit`;
  - finding: `finding-raised`, or `finding-closed` on a disposition change;
  - change_state: `deferral`, `drop` or `reopening`.
- The kind registry (F5) carries the Dublin Core mapping bibliotheca uses when it takes in canon records: `actor` is `creator`, `at` is `created`, `quoted_from` is `source`.

Code map: `Envelope` and `RecordKind::schema_version` (`crates/canon-model/src/envelope.rs`) gain the fields and the bumped generations, with the bump-rule doc updated. The one write path that serializes a record (`crates/canon-store`, beside `partition::content_digest`) computes `digest`. JCS comes from a maintained crate (`serde_json_canonicalizer` or equal) whose RFC 8785 test vectors run in the canon-model tests. `canon-gate`'s ledger check gains `record-digest-mismatch`. The schemas in `crates/canon-model/schemas/` regenerate (`cargo xtask write`).

### F2 Relayed decisions: on_behalf_of, quoted_from, meaning

Breaking: a relayed decision needs `--relay-ref`, and `approval-relay.json` and `.canon/policy.approval.json` gain fields.

- A decision an agent records for a human (`--relayed-via`) needs `--relay-ref <source>` and non-blank words (`--note` or `--reason`). That covers:
  - `canon briefs approve`;
  - `canon policy approve`;
  - `canon changes defer`, `drop` and `reopen`;
  - `canon divergences accept`;
  - `canon migrate --commit`.
  Without `--relay-ref` the command is refused with `INPUT_INVALID` reason `QUOTE_REQUIRED`. A source outside the grammar below is refused with reason `QUOTE_INVALID`, and blank words with reason `QUOTE_REQUIRED`. Each refusal writes nothing.
- `quoted_from` has `source` (where the human said it: `buzz:<message id>`, `guillotine:<n>`, `session:<session id>#<turn>`, or an https URL), `via` (the question tool), `exact` (the words as given), and `prefix` and `suffix` (W3C Web Annotation TextQuoteSelector), absent unless known.
- Where each relayed decision keeps it:

  | decision | `on_behalf_of` (the human's name) and `quoted_from` live in |
  | --- | --- |
  | `canon changes defer`, `drop`, `reopen` | the `change_state` record |
  | `canon divergences accept` | the divergence record's acceptance |
  | `canon briefs approve` | the change's `approval-relay.json` entry for the approval digest, which gains `on_behalf_of`, `via` and `exact` beside `ref` (`ref` is the source) |
  | `canon policy approve` | `.canon/policy.approval.json`, which gains `on_behalf_of` and `quoted_from` |
  | `canon migrate --commit` that re-binds `Approved:` lines | the `approval-relay.json` entry of each re-bound approval digest, as for `canon briefs approve` |

  The `relay` object these carry today (the recording agent's role, actor and tool) stays.
- On read, a record or file at the 0.58a format with `on_behalf_of` and no well-formed `quoted_from` (a source in the grammar, non-blank `exact`) is malformed. Older records and entries read as they were written.
- `meaning` is a closed set: `approval`, `review`, `authorship`, `responsibility`. `.canon/policy.approval.json` gains `meaning: approval`. A new `Approved:` line shows the meaning after the time: `Approved: <name> <time> (approval) — "<words>" …`, the human-readable display of 21 CFR 11.50(b); the `(approval)` mark is outside the approval digest like the relay mark. Lines written before 0.58a are not edited (MEM-VIV-2612-0205-7).
- A brief's approval is still decided by its `Approved:` line, as today. Approval records that replace the line are 0.58b's.
- canon writes the decision's record or file and then its event (F4), if it has one. Both are idempotent for the same decision, so a rerun after a stop completes the pair without writing a second copy.

Code map: `ChangeState`, `DivergenceStatus::Accepted` and `ApprovalRelay` (`crates/canon-model/src/records.rs`); `files/approval.rs` (`ApprovalRelayEntry`, `PolicyApproval`) and the regenerated `approval-relay.schema.json` and `policy-approval.schema.json`; `relay.rs`, `brief_approve.rs`, `approval_relay.rs`, `policy_approval.rs`, `change_state.rs`, the divergence accept path and `migrate.rs`'s relay guard in `crates/canon-cli/src`; the `Approved:` line writer in `brief_approve.rs`.

### F3 Evidence: verification and validation

Breaking: `verdict` and `--verdict` are replaced for new records, and `canon status` moves to `statusVersion` 5.

- A new evidence record carries exactly one of `verification` or `validation`. Each takes `faithful`, `not_applicable` or `divergent`. Verification asks whether the work matches its scenario and specification: test runs at any proof level, audits included. Validation asks whether it serves its real user on a real device: a person's check, a device run.
- An evidence record of the older generation reads its `verdict` as a verification with the same value: that is what the generation meant. A review's or divergence acceptance's `checks` pin of the older generation reads the same way, so every review that counts today still counts.
- `canon evidence add` and `add-all` take `--verification <verdict>` in place of `--verdict`, with today's rules: derived from a bound `--report` when absent, refused as `faithful` over a failed or skipped case, and `faithful` by default with no report. `add-all` keeps choosing its scenarios from the bound report cases.
- `canon evidence add` takes `--validation <verdict>` for a validation record; `--artifact` may bind its files. `--validation` with `--verification` or with `--report`, and `--validation` on `add-all`, are refused with `INPUT_INVALID` and write nothing.
- `canon evidence audit` writes `verification` with `activity: audit`, as its `verdict` today.
- Decision table (guillotine #936, D2). A judgment's latest record is per scenario, role and judgment kind, by the store's order (`at`, then generation, then digest), as today's latest evidence is per scenario and role.
  - Verification is read across roles exactly as today's verdict is: the same code path, with the field renamed.
  - Validation: the scenario reads divergent when any role's latest validation is `divergent`.
  - Audit records (`activity: audit`) are read only by the audit check, as today. They never supersede a scenario's verification and never count as one.

  | latest verification of the scenario | latest validation, any role | the gate and `canon status` read the scenario as |
  | --- | --- | --- |
  | none | any | as today with no evidence (uncovered) |
  | as today's latest verdict | none, `faithful` or `not_applicable` in every role | exactly as today's verdict reads |
  | as today's latest verdict | `divergent` in at least one role | divergent, as today's divergent verdict reads |

  An accepted divergence covers a divergent judgment of either kind. New pins (`checks`) record `verification` or `validation` with the verdict, so a pin matches the same judgment kind only. Covering a divergent validation, the acceptance lapses at its expiry or when a newer validation of that scenario and role is recorded, as it does for verification today. Staleness rules do not change. A validation is never required by default.
- `canon status` subjects keep `evidenced` and `divergent` (divergent by the table) and gain `validated`: the scenarios with at least one role whose latest validation is `faithful` and no role whose latest validation is `divergent`. `statusVersion` becomes 5.
- `canon gate check` reports three ALCOA+ items for evidence:
  - Original: a record's `digest` matches where it has one. A record bound to a report or to artifacts also has each attachment's sha256 match. A record bound to no file passes on its digest alone and is counted as `no bound source` in the summary. A bound JUnit, Cucumber or Swift Testing report keeps today's parser and case binding.
  - Complete: the scenarios in scope with no verification. That is the existing coverage report, named so.
  - Consistent: a latest judgment that differs from the judgment it superseded (same scenario, role, judgment kind and code tree). It is reported as the advisory `evidence-inconsistent`.
  The existing coverage and attachment checks keep their codes and severities.
- A finding's `file_ref` (`path:start-end`) also stores a TextQuoteSelector of the cited lines: `exact` is the lines' text, `prefix` and `suffix` up to 32 characters around them, read from the file when the finding is written. A `file_ref` whose file or lines cannot be read is refused with `INPUT_INVALID` reason `FILE_REF_UNREADABLE`.

Code map: `EvidenceVerdict`, `EvidenceRecord`, `CheckPin` and `DivergenceStatus::Accepted` (`records.rs`); `crates/canon-cli/src/cli/evidence.rs`, `evidence.rs`, `evidence_attach.rs`; the verdict readers in `canon-gate` (`spec_coverage.rs`, `checkbox.rs`, `ledger.rs`, `staleness.rs`, `coverage.rs`, `risk.rs`, `audit.rs`) and `canon-store/src/archive.rs`; `crates/canon-cli/src/status.rs` (`STATUS_VERSION`); `Finding` (`records.rs`) and `crates/canon-cli/src/finding.rs`.

### F4 Preservation events

Breaking: a new record kind, `preservation_event`, the fourteenth.

- A preservation event has `event_type`, `outcome`, `detail` (one line) and `objects`, with the envelope. `objects` lists what it acted on, each with its key or path and its digest. Its key derives from the operation it records (the policy digest and approval time; the signed record's key), so a rerun of the same operation finds the event already written.
- `event_type` is a closed set of PREMIS 3.0 event-type labels, written as LOC spells them (`id.loc.gov/vocabulary/preservation/eventType`):

  | canon action | label (LOC code) | written by |
  | --- | --- | --- |
  | a record file is created | `creation` (cre) | not written; every record's `at` and `actor` state it |
  | a digest is computed | `message digest calculation` (mes) | not written; every record's `digest` states it |
  | a digest is checked again | `fixity check` (fix) | 0.58b's `canon migrate`; `canon gate check` checks read-only and writes none |
  | an approval is signed | `digital signature generation` (dsg) | not written: canon never signs |
  | a signature is checked | `digital signature validation` (dig) | `canon evidence add`, `canon strategies promote` and `canon strategies rollback`, when they accept a signed approval |
  | records are migrated | `migration` (mig) | 0.58b's `canon migrate` |
  | a record is redacted | `redaction` (red) | not written: canon has no redaction |
  | a policy takes effect | `policy assignment` (poa) | `canon policy approve`, and `canon briefs approve` when it approves the policy |

- An event is written only by a run that writes the operation it records. A refused run writes no event: its refusal is the record of the failure. `outcome` is therefore `success` in 0.58a; the field keeps `failure` for a later writer. Preview runs, `canon gate check` and every read write no event.
- `canon gate check` reports the advisory `preservation-event-missing` for a policy approval or an accepted signed approval written by 0.58a without its event; rerunning the same command writes it.
- Work events (reviews, evidence judgments, findings, change decisions) are never preservation events; they keep their kinds and carry `activity` (F1). PREMIS `validation` and `deaccession` are not used for them.
- `canon query --kind preservation_event` lists the events, and `canon context` lists the kind.

Code map: a new `RecordKind::PreservationEvent` with its struct, `CanonRecord` impl, schema export, `crate::layout` template and a well-formed fixture (state-model skill); `canon-store` writes it; `policy_approval.rs`, `brief_approve.rs`, `evidence.rs` and `learn.rs` in `crates/canon-cli/src` write it.

### F5 Kind registry and stability states

- `cargo xtask write` generates `crates/canon-model/schemas/kinds.json`. Each record kind has one entry with the fields of the archive repository's `kinds.json`: `id` (the wire name), `name`, `state`, `tier` (`canonical`), `house` (`canon(canon-owner)`) and `schema` (`{repo, path}` of the kind's schema file). canon adds:
  - `generation`: the kind's current generation;
  - `schema_digest`: the SHA-256 of its schema file;
  - `decision`: the owner's recorded decision behind the kind's last incompatible change; `guillotine:936` for every kind 0.58a changes;
  - for `preservation_event`, the PREMIS mapping of F4.
  The file also carries the Dublin Core mapping of F1.
- `state` uses the five words of the numbering agreement: `draft`, `candidate`, `stable`, `deprecated`, `withdrawn`. Every kind 0.57 writes is `stable`, `preservation_event` is `candidate`, and the retired `session` and `event` kinds are `withdrawn` with no schema. A change's own states (proposed, in progress, completed, archived) are work states and do not change.
- `cargo xtask check-generated` and the canon-model drift test fail on a stale `kinds.json`.
- A stability test reads every release tag (`v*`) reachable from HEAD with git: each release's `kinds.json`, or, for a release that has none, its schema files.
  - A kind that was `stable` in any release stays protected, whatever its state now.
  - When such a kind's schema differs from the latest release's, its `decision` must name a decision that no earlier release recorded for that kind. Otherwise the test fails, bumped generation or not, and committing a regenerated schema with the registry does not pass.
  - For 0.58a, the baseline is 0.57's schema files, and every changed kind names `guillotine:936`.
  - A test cannot prove that a decision is the owner's: `decision` names a guillotine number or a team-memory id, and the release review checks it.

Code map: `crates/canon-model/src/gen.rs` and `schema_export.rs`; `xtask`.

### F6 Locations as JSON Pointers

Breaking: `error.field` values change for every refusal that names a flag today.

- `canon findings create` takes `--pointer <record path>#<json pointer>`: the path of a committed record and an RFC 6901 pointer. The finding stores both and the target record's `digest` when it has one. A pointer that does not resolve in that record is refused with `INPUT_INVALID` reason `POINTER_UNRESOLVED`.
- A refusal or a warning about one argument or one member of the input document sets `field` to the JSON Pointer of that member in the `--input` document. That is the argument's camelCase key (`/session` for `--session`), the index for a batch item (`/2/session`), and the path into a nested value, each token escaped by RFC 6901 (`~0` for `~`, `~1` for `/`). Warnings follow the same rule. A refusal about no single member leaves `field` absent. No refusal names a flag spelling there.

Code map: the 69 `.field("--…")` calls and the `.field(flag)` calls in `crates/canon-cli/src` move to `atip::pointer`; `Finding` and `crates/canon-cli/src/finding.rs` for `--pointer`.

### F7 Consumers and repositories on the same day

- Every known reader and writer of canon's format, with its check and owner:

  | consumer | what it reads or writes | effect of 0.58a | check before publication | owner |
  | --- | --- | --- | --- | --- |
  | pelago status tool | `canon query --kind evidence` (`verdict`, `schema`, `actor.role`), `canon status` | breaks: `verdict`, `statusVersion` | its tests pass on evidence and status fixtures written by the 0.58a build: `verification`, `validation`, `statusVersion` 5 | pelago-owner |
  | effectrum tracer map (`map collect`) | `canon status` subject counts, `canon query` of evidence and reviews, pinned version | breaks: pin, `statusVersion`, evidence fields | pins 0.58a and `statusVersion` 5; its tests decode status, evidence and review output of the 0.58a build; usage lines of `status.schema.json` revised (Buzz d04beb80) | effectrum-owner |
  | atip status collector | `canon status`, a digest over the `.canon/` files, pinned version | breaks: pin, `statusVersion` | pins 0.58a and `statusVersion` 5; its digest is recomputed on a repository that 0.58a wrote to | atip-owner |
  | lots product board | each repository's `status.json` (schemaVersion 3) that the tracer map writes | none while the tracer map keeps `status.json` at 3 | its tests pass on a `status.json` the 0.58a tracer map wrote | lots-owner |
  | lots guillotine | a brief's body and approval digest | none: neither changes | told; no pull request | lots-owner |
  | pelago `design.json` generator (named in the breaking-change register) | no canon output: pelago's tools hold no canon reader besides the status tool | none | pelago-owner confirms in the pelago pull request | pelago-owner |
  | evidence writers in every repository (CI `canon evidence add-all --from-ci` with reports, agents) | `canon evidence add`, `add-all` | none for report-derived verdicts; `--verdict` is refused | no script in the 25 repositories passes `--verdict` (searched) | each repository's owner |

- Delivery is coordinated. The three pull requests are reviewed with their checks green against the 0.58a build before canon publishes, and they merge on the day canon publishes. Each of them pins its canon version, so until it merges it keeps reading 0.57 without breaking. canon-owner records each merge in canon's release pull request. A consumer that cannot merge that day is named there, with its owner and date.
- On the day of release, canon-owner opens one `forca issue create` per repository that has a `canon.yaml`, naming the Breaking items. The list is the union of the breaking-change register's 22 repositories and the repositories with `canon.yaml` in the owner's workspace (25 today: 3d-oshiz-lab, agent-catalog, agent-governance, agent-memory, archive, atip, benthos, canon, effectrum, forca, intranet, kino, lots, lute, nabom-log, oshiz-qa, pelago-site, pelago, pelgram, pit-wall, pixel-forge, quire, rhei-ui, sprix, vivid-ui).
- canon's release notes carry a `Breaking` section listing every Breaking item above, and say that 0.58b rewrites older records and moves signatures to DSSE.

## Acceptance

==**Each scenario runs against a canon 0.58a build in a scratch repository, and each failure path leaves the repository's files byte for byte unchanged unless it says otherwise.**==

- F1 Scenario: a record written by any command carries a `digest` equal to the SHA-256 of its JCS form without `digest`. The JCS implementation passes the RFC 8785 test vectors. Failure path: a committed record with one changed byte fails `canon gate check` with `record-digest-mismatch` naming the file.
- F1 Scenario: an evidence record written under the approved policy carries `authority: policy:sha256:<the approved digest>` and `activity: verification`. Failure path: with the policy file edited after approval, the same command writes `authority: unapproved-policy`.
- F1 Scenario: a repository with 0.57 records passes `canon gate check` as before, and its older records read unchanged. Failure path: a record at the new generation without `digest` fails its read as malformed.
- F1 Scenario: a brief's approval digest is the same before and after 0.58a, and an attachment's sha256 is that of its raw bytes. Failure path: an edit to a brief after approval still makes the approval stale.
- F2 Scenario: a relayed `canon briefs approve` writes the `approval-relay.json` entry with `ref`, `on_behalf_of`, `via` and `exact`, and an `Approved:` line with `(approval)`. Failure path: the same call without `--relay-ref` is refused with `INPUT_INVALID` reason `QUOTE_REQUIRED`.
- F2 Scenario: relayed `canon changes defer`, `drop` and `reopen` each write a `change_state` record with `on_behalf_of`, `authority: decision:<source>` and `quoted_from`. Failure path: each of them without `--relay-ref`, with blank words, or with `--relay-ref not-a-source` is refused with `QUOTE_REQUIRED` or `QUOTE_INVALID` and writes nothing.
- F2 Scenario: relayed `canon divergences accept`, `canon policy approve` and `canon migrate --commit` keep the source and words where the F2 table says. Failure path: each without `--relay-ref` is refused with `QUOTE_REQUIRED`.
- F2 Scenario: a direct `canon policy approve` writes `meaning: approval` and `authority` is not relayed. Failure path: a committed 0.58a `change_state` record with `on_behalf_of` and no `quoted_from` fails its read as malformed.
- F3 Scenario: `canon evidence add --verification faithful` writes `verification: faithful`. Failure path: `--verification faithful` over a bound report with a failed case is refused.
- F3 Scenario: `canon evidence add` with a bound report whose case failed and no flag writes `verification: divergent`. Failure path: `--verdict` is refused as an unknown argument.
- F3 Scenario: `canon evidence add --validation faithful --artifact <file>` writes a validation, and `canon status` counts it in `validated`. Failure path: `--validation` with `--report`, or on `add-all`, is refused with `INPUT_INVALID`.
- F3 Scenario: one role's latest validation is divergent and another role's is faithful. The scenario reads as divergent in the gate and in `canon status`, and is not counted in `validated`. Failure path: an accepted divergence covering that validation lapses when a newer validation of that role is recorded.
- F3 Scenario: an older-generation evidence record with `verdict: faithful` reads as a faithful verification, and a review pinned to it still counts. Failure path: an audit record with `verification: divergent` leaves the scenario's own verification as it was.
- F3 Scenario: a record bound to no file is counted as `no bound source` in the ALCOA+ summary. Failure path: a latest verification that differs from the one it superseded on the same code tree is reported as `evidence-inconsistent`.
- F3 Scenario: a finding with `--file-ref path:3-4` stores the two lines as `exact`. Failure path: a `--file-ref` to a missing file is refused with `FILE_REF_UNREADABLE`.
- F4 Scenario: `canon policy approve` writes one `policy assignment` event with the policy file's digest, and so does `canon briefs approve` when it approves the policy. `canon query --kind preservation_event` lists them. Failure path: a refused `canon policy approve` writes no event.
- F4 Scenario: an accepted risk approval, strategy promotion and strategy rollback each write one `digital signature validation` event. Failure path: each refused one writes no event, and an `event_type` outside the closed set fails the record's read as malformed.
- F4 Scenario: a run stopped after the policy approval and before its event leaves `preservation-event-missing` in `canon gate check`, and a rerun writes the one event. Failure path: a second rerun writes no second event.
- F5 Scenario: `kinds.json` lists the fourteen kinds and the two withdrawn ones with their states, schema digests and `guillotine:936`, and `cargo xtask check-generated` passes. Failure path: a field is added to the `review` schema and committed with the regenerated schema and `kinds.json`, keeping a decision an earlier release recorded. The stability test fails, with or without a generation bump.
- F6 Scenario: `canon findings create --pointer <record>#/verification` stores the pointer and the target's digest. Failure path: a pointer that does not resolve is refused with `POINTER_UNRESOLVED`.
- F6 Scenario: a refusal for `--session` has `field` `/session`, and the same refusal for the third item of an `--input` batch has `/2/session`. A refusal about a nested key `a/b` has `~1` in its pointer. Failure path: a refusal about no single argument has no `field`, and a warning about `--session` has `field` `/session`.
- F7 Scenario: the pelago, effectrum and atip pull requests pass their checks against the 0.58a build's output. The lots board tests pass on a `status.json` the 0.58a tracer map wrote. Failure path: a consumer that has not merged keeps working on its pinned 0.57, and canon's release pull request names it with its owner and date.

## Questions and assumptions

Decided by the owner in guillotine #936:

- Split: 0.58a (this change) and 0.58b (`canon-0-58b-migrate-dsse`: the migration journal, approval records, SSH to DSSE).
- D1: canon 0.58 does not sign brief or policy approvals. They stay unsigned and are trusted by path: direct by repository write access, relayed by the openable `quoted_from` source, delegated by the approved policy's `delegation:` entry and its plan review.
- D2: the decision table of step F3.
- D3: the key fingerprint spelling, used by 0.58b.
- #936 is the recorded decision for every breaking schema change of 0.58a (the `decision` of F5).

Assumptions:

- Older-generation records stay as they are in 0.58a and are read by their generation's rules. canon has always read records by generation, so this adds no second write path. 0.58b's `canon migrate` rewrites them.
- Existing evidence reads as verification only. A validation cannot be inferred from a free-text class.
- None of the 25 repositories sets `storage.mode: remote`; 0.58a changes nothing about remote mode beyond the records it writes.
- `canon purge` writes no preservation event. The design's event table has no deletion row, and purge keeps its access-audit line.

Question for the archive owner, after release (design section 6 step 6): move archive's rule ids to the `<doc>/<kebab>` form. canon has no `STD-` ids, so guillotine #768 changes no existing canon id.

## Out of scope

- 0.58b (`canon-0-58b-migrate-dsse`): rewriting older records to the current generation with `digest` and `authority`, approval records that replace the `Approved:` line, retiring `approval-relay.json`, the migration journal and its recovery, SSH signatures to DSSE, and `migration` and `fixity check` events.
- Signing brief and policy approvals (D1).
- canon's own rule registry (design section 4) and the `STD-` ids of other repositories; the archive repository's rule ids.
- Writing `creation`, `message digest calculation`, `digital signature generation` or `redaction` events, and events from read-only commands.
- Line citations on evidence records; findings carry them (F3).
- A PROV or PREMIS export format; `activity` and `event_type` carry the vocabulary.
- Requiring a validation by default (D2).
- ISO 15489 and ISO 23081 clause citations; canon follows their outline only (MEM-VIV-2612-1458-0).

## Materials

- The owner's words: "캐논쪾은 그.. 내가 규격, 스탠다드 관련 조사도 시켰었거든? 그것까지 생각해서 캐논의 포맷을 재설계할 필요가 있음." (pelago GOAL 15.2 item 14, 2026-12-14); "구입은 하지 않아. 엄격하게 지키려는건 아니야. 최대한 맞추려고 할뿐." (MEM-VIV-2612-1458-0); guillotine #764 "DSSE로 옮김" (MEM-VIV-2612-1472-2); guillotine #768 (rule names); guillotine #936, option "split" (relayed by the main session, 2026-12-17).
- Design: `final-review/registry/canon-format.md`, its historian review, and the breaking-change register `final-review/registry/breaking-changes/canon-owner.md`.
- Team memory: MEM-VIV-2612-0205-7 (approved briefs are never edited), MEM-VIV-2612-0211-6 (approval digest read at approval time), MEM-VIV-2612-0999-4 (delegated brief approval), MEM-VIV-2612-0769-7 (reviewer session id).
- Standards read: the LOC PREMIS event-type labels and codes of F4, read from `id.loc.gov` on 2026-12-16; RFC 8785; RFC 6901; atip 0.8 `error.field`.
- Consumers read: pelago `tools/status/canon.ts`, effectrum `tools/tracer/src/map/canon.rs`, atip `scripts/status.ts`, lots `apps/products/src/domain/status.ts` and `apps/guillotine/src/contract.ts`; pelago `tools/` has no other canon reader. Survey: `.canon/policy.yaml` and `canon.yaml` of the 25 repositories, and their scripts for `--verdict` (none).
- Earlier reviews of the combined brief (rounds 1 to 3, reviews 01M9ZKA0CSW94G1715P0RBSNQP, 01M9ZMVW4GFQ6ZACY3Y7NRQV5M, 01M9ZQARMA1WVRWN4K2VFE345B): `final-review/outsourcing/canon-owner-0-58-format-brief-review.r{1,2,3}.result.md`.
