---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "flags, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "flags, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "flags, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "the assumptions name the error codes and wire names they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the four fixes are independent; no single item is the key"
---
# 0.58 fixes: external report paths, finding resolution SHA update, review session independence, and duplicate finding gate check

Source: monotide-haus/canon#297 (external temp JUnit XML report paths), monotide-haus/canon#288 (updating `resolution_sha` after squash-merge), monotide-haus/canon#293 (preventing same-session subagent sign-offs on scenario and change reviews), monotide-haus/canon#287 and monotide-haus/canon#290 (reporting duplicate finding ids in `canon gate check`). Base `72e7e31d5`: `crates/canon-cli/src/evidence_attach.rs`, `crates/canon-cli/src/finding.rs`, `crates/canon-model/src/records.rs`, `crates/canon-cli/src/review.rs`, `crates/canon-cli/src/authors.rs`, `crates/canon-cli/src/cli/evidence.rs`, `crates/canon-cli/src/cli/review.rs`, `crates/canon-gate/src/review_gate.rs`, `crates/canon-gate/src/failure_class.rs`.

## Intent

Four operational gaps surfaced across active repositories using canon. First, `canon evidence add` and `canon evidence add-all` refuse `--report <format>:<path>` whenever the test-runner report sits in a temporary directory outside the repository, forcing teams to write transient XML/JSON reports inside the git worktree even though canon parses the file and copies its bytes into `.canon/artifacts/sha256/`. Second, `canon findings close <id> --disposition fixed --resolution-rev <sha>` treats a re-close of an already-fixed finding as an unchanged no-op and ignores the new commit, leaving findings pinned to unreachable branch head commits after a pull request is squash-merged or rebased. Third, `canon evidence add|add-all` and `canon reviews scenario|change` ignore `CANON_SESSION` and the harness session environment variables (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`), and `canon reviews scenario|change` accepts signed reviews without checking session independence at write time, allowing a subagent spawned by the authoring session to sign off scenarios without an independent session. Fourth, while `canon findings create` and `canon findings close` already guard against colliding `<change>_<round>_<seq>` finding ids, `canon gate check` stays green when two merged branches leave distinct findings sharing one id in the active ledger.

## Desired outcome

==**External test reports bind safely without leaking host paths, fixed findings accept squash-merge SHA updates, scenario and change reviews enforce session independence at write time, and `canon gate check` flags duplicate finding ids.**==

- `canon evidence add` and `canon evidence add-all` accept `--report <format>:<path>` from outside the repository; canon hashes and copies the report bytes into `.canon/artifacts/sha256/<sha256>` and records only the report file basename (never a host-local absolute path) in `CiReport.path`, refusing distinct external reports in one invocation that collide on the same basename (`EVIDENCE_BINDING_INVALID`). In-repository `--report` paths keep their repository-relative path, and `--artifact` and in-report `[[ATTACHMENT|...]]` stay confined to the repository (`EVIDENCE_BINDING_DENIED` outside).
- `canon findings close <id> --disposition fixed --resolution-rev <sha>` on an already-`fixed` finding writes a new version with the updated `resolution_sha` (and `resolution_code_tree` / `resolution_worktree_dirty`) and archives the earlier record whenever `--resolution-rev` resolves to a commit different from the stored `resolution_sha`. When `resolution_code_tree` matches the earlier `fixed` version (for example, a squash-merge or rebase of the same fix), the new record preserves the earlier close timestamp in an additive `fixed_at` field so `fixed_blockers` in `canon gate check` keeps existing post-fix evidence valid; when `resolution_code_tree` differs, the close timestamp advances to the new close so fresh re-verification evidence is required. Omitting `--resolution-rev` or resolving the same commit remains an idempotent no-op (`unchanged: true`). `Finding::is_disposition_transition_of` admits `Fixed(old_sha) -> Fixed(new_sha)` when `old_sha != new_sha` and `identity_key()` matches.
- `canon evidence add`, `canon evidence add-all`, `canon reviews scenario`, and `canon reviews change` wire `--session` to `CANON_SESSION` and automatically read `PI_SESSION_ID`, `CLAUDE_SESSION_ID`, and `ANTIGRAVITY_CONVERSATION_ID` (refusing an explicit `--session` or `CANON_SESSION` that conflicts with the active harness variable via `INPUT_INVALID` / `VALIDATOR`). When recording any signed `reviews scenario` or `reviews change` (`args.outcome.is_signed()`), canon unconditionally refuses with `REVIEW_DENIED` (`SESSION_REQUIRED`) when the reviewer carries no session at all, and refuses with `REVIEW_DENIED` (`SELF_REVIEW`) when the reviewer session matches any evidence or change-author session, writing nothing.
- `canon gate check` inspects active ledger findings and emits a non-waivable `finding-id-conflict` violation whenever two or more distinct findings (different `Finding::identity_key()`) share the same `(change_id, round, seq)` id, naming the conflicting reviewers and record files.

## User flow

1. F1 An agent runs tests writing JUnit/Cucumber/Swift-Testing output to a temporary directory outside the repository and runs `canon evidence add` or `canon evidence add-all --report junit:/external/temp/report.xml` → canon parses the report, stores the blob in `.canon/artifacts/sha256/`, and records only the basename `report.xml` (refusing two distinct external reports in one call that share a basename with `EVIDENCE_BINDING_INVALID`); `--artifact` or `[[ATTACHMENT|...]]` outside the repository stays refused with `EVIDENCE_BINDING_DENIED`.
2. F2 After a fix pull request is squash-merged, a reviewer or implementer runs `canon findings close <id> --disposition fixed --resolution-rev <merge-sha>` on an already-`fixed` finding → canon appends and promotes a new version carrying `<merge-sha>` while archiving the earlier branch-head version, preserving the earlier `fixed_at` boundary when `resolution_code_tree` matches so existing post-fix evidence keeps `canon gate check` clean (and requiring fresh evidence when `resolution_code_tree` changed); repeating the same commit or omitting `--resolution-rev` stays an unchanged no-op.
3. F3 An authoring session attests evidence (recording its harness session automatically) and either the same session or a subagent inheriting that harness session, or any caller omitting a session altogether, attempts a signed `canon reviews scenario` or `canon reviews change` → refused at write time with `REVIEW_DENIED` (`SELF_REVIEW` or `SESSION_REQUIRED`) or `INPUT_INVALID` (`VALIDATOR` on harness mismatch) with nothing written; an independent session with its own distinct session id succeeds and passes `canon gate check`.
4. F4 Two branches merge two distinct findings under the same `<change>_<round>_<seq>` into `.canon/ledger/kind=finding/` and `canon gate check` runs → exits non-zero with a `finding-id-conflict` violation naming the id and conflicting findings; removing or renumbering one copy clears the violation.

## Step detail

### F1 External test report paths

`read_report_file` in `crates/canon-cli/src/evidence_attach.rs` canonicalizes the `--report` path, verifies it is a regular file within the configured size limit (`--max-artifact-mib` and `MAX_REPORT_BYTES`), and checks `strip_prefix(repo)`. When inside the repository, it keeps the `/`-separated repository-relative path exactly as before. When outside the repository, it extracts the file basename (refusing a path with no valid filename as `EVIDENCE_BINDING_INVALID`), parses the report, computes SHA-256, and returns the resolved path so `canon_gate::artifact_store` copies the bytes into `.canon/artifacts/sha256/<sha256>`. When a single invocation passes two or more external `--report` files with the same basename whose canonical paths and content digests differ (e.g. `/temp/a/report.xml` and `/temp/b/report.xml`), canon refuses before writing with `EVIDENCE_BINDING_INVALID` naming the colliding basename. Host-local directory components never enter the ledger record. `open_in_repo` stays unchanged for `--artifact` and `[[ATTACHMENT|...]]`.

### F2 Updating `resolution_sha` on a `fixed` finding

Add an optional additive field `fixed_at: Option<DateTime<Utc>>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`) to `Finding` in `crates/canon-model/src/records.rs`; no schema version bump is required because existing records remain byte-identical and valid. `Finding::is_disposition_transition_of` accepts a transition when `identity_key()` matches and either `self.disposition != earlier.disposition` or both dispositions are `Fixed` with `self.resolution_sha != earlier.resolution_sha`. In `crates/canon-cli/src/finding.rs` (`run_close_as`), when `existing.disposition() == Fixed` and `args.disposition == Fixed`, an explicit `--resolution-rev` whose bound SHA differs from `existing.resolution_sha()` proceeds through record creation and promotion (preserving `existing.reason` unless a new `--reason` is supplied) and reports `from: Some("fixed")`, `disposition: "fixed"`, and `unchanged: false`. When both `existing.resolution_code_tree` and the newly resolved `resolution_code_tree` are present and equal (e.g. squash-merge or rebase without code changes), the new version sets `fixed_at = Some(existing.fixed_at.unwrap_or(existing.envelope.at))`; when `resolution_code_tree` differs or is absent on either side, `fixed_at` is left `None` so the boundary advances to the new `envelope.at`. `fixed_blockers` in `crates/canon-gate/src/review_gate.rs` reads `closed: finding.fixed_at.unwrap_or(finding.envelope.at)` so post-fix evidence recorded before a squash-merge SHA update stays valid while new fix code still requires fresh re-verification. Omitting `--resolution-rev` or passing a revision that resolves to `existing.resolution_sha()` takes the existing no-op path (`unchanged: true`, nothing staged).

### F3 Review session auto-resolution and write-time independence

`--session` on `evidence add`, `evidence add-all`, `reviews scenario`, and `reviews change` binds to `env = "CANON_SESSION"`. A shared helper `authors::resolve_optional_session(explicit)` reads `HARNESS_SESSION_ENV` (`PI_SESSION_ID`, `CLAUDE_SESSION_ID`, `ANTIGRAVITY_CONVERSATION_ID`): when a harness variable is set, an explicit `--session` or `CANON_SESSION` with a different value is refused (`INPUT_INVALID`, reason `VALIDATOR`, field `/session`), and an omitted `--session` fills from the harness variable; when no harness variable is set, the explicit value (or `None`) is returned. External orchestration or tool-specific session environment variables outside `CANON_SESSION` and `HARNESS_SESSION_ENV` are intentionally not read automatically; callers in those environments pass `--session` or set `CANON_SESSION`.

Before staging or writing any signed review (`args.outcome.is_signed()`), `canon reviews scenario` and `canon reviews change` enforce two write-time checks unconditionally:
- First, if the reviewer resolved session is `None`, refuse with `REVIEW_DENIED` (reason `SESSION_REQUIRED`, exit 2) regardless of whether the target evidence or change authors carried a session id, instructing the caller to run from an independent session with `--session` or its own harness variable, writing nothing.
- Second, collect all non-empty `actor.session_id` values from the latest evidence of the target scenarios (and for `reviews change`, also from the target change`s `authors.jsonl` records and any scenario evidence bound to that change). If the reviewer resolved session is in that set, refuse with `REVIEW_DENIED` (reason `SELF_REVIEW`, exit 2) naming the matched session and writing nothing.

Unsigned outcomes (non-signed) are still allowed for self-notes, and historical ledger reviews that predate this write-time guard remain valid in `canon gate check` so existing repositories do not break retroactively. `canon-gate` continues to enforce `distinct_session` whenever both sides carry a session id. Existing CLI fixtures and tests invoking signed `reviews scenario` or `reviews change` are updated to pass an explicit reviewer `--session`.

### F4 Gate violation on duplicate finding ids

Add `FailureClass::FindingIdConflict` (`"finding-id-conflict"`, non-waivable) in `crates/canon-gate/src/failure_class.rs`. In `crates/canon-gate/src/review_gate.rs` (`duplicate_finding_ids`), group all active ledger `Finding` records (latest per `identity_key()`) by `(change_id, round, seq)` and emit one `FindingIdConflict` violation per id that holds two or more distinct `identity_key()` values, naming each reviewer and record summary and pointing to the repair steps (`canon findings create` under the next free `--seq` and removing the colliding file). Emit it unconditionally in `canon gate check` (even when `block_on_findings` is false or all colliding findings are closed) so merged finding collisions never slip past CI.

## Acceptance

- F1 Scenario: `canon evidence add` and `canon evidence add-all --report junit:<outside-temp-path>/report.xml` succeed, store the report bytes in `.canon/artifacts/sha256/<sha256>`, and record `report.xml` (no host directory prefix) in the staged/committed evidence record.
- F1 Scenario (failure path): `canon evidence add --artifact <outside-temp-path>/trace.zip` and a JUnit `[[ATTACHMENT|<outside-temp-path>/shot.png]]` remain refused with `EVIDENCE_BINDING_DENIED`, passing two distinct external `--report` files with the same basename in one invocation is refused with `EVIDENCE_BINDING_INVALID`, and a missing or unreadable external `--report` file is refused with `EVIDENCE_BINDING_NOT_FOUND` / `EVIDENCE_BINDING_INVALID`, each writing nothing.
- F2 Scenario: closing an already-`fixed` blocker finding with `canon findings close <id> --disposition fixed --resolution-rev <merge-sha>` after a squash-merge (same `resolution_code_tree`) stages and promotes a new version carrying `<merge-sha>` and the preserved `fixed_at`, archives the earlier version, and keeps `canon gate check` clean without invalidating post-fix evidence recorded before the SHA update.
- F2 Scenario (failure path): re-closing an already-`fixed` finding with the same commit or without `--resolution-rev` remains an unchanged no-op (`unchanged: true`, nothing staged); re-closing a `fixed` blocker with a commit whose `resolution_code_tree` differs advances the close boundary so `canon gate check` demands fresh evidence (`open-blocker`); passing an unresolvable `--resolution-rev` fails with `COMMIT_REQUIRED` and writes nothing.
- F3 Scenario: with `PI_SESSION_ID=sess-impl` set, `canon evidence add` / `add-all` without `--session` records `actor.session_id = "sess-impl"`, and an independent reviewer with `PI_SESSION_ID=sess-rev` (or `--session sess-rev` without conflicting harness env) records a signed `reviews scenario` and `reviews change` that pass `canon gate check`.
- F3 Scenario (failure path): a signed `canon reviews scenario` or `canon reviews change` with no session at all is refused with `REVIEW_DENIED` (`SESSION_REQUIRED`) even when the backing evidence has `session_id: None`; with evidence recorded under `sess-impl`, a signed review from `PI_SESSION_ID=sess-impl` (or `--session sess-impl`) is refused with `REVIEW_DENIED` (`SELF_REVIEW`); passing `--session sess-fake` while `PI_SESSION_ID=sess-impl` is set is refused with `INPUT_INVALID` (`VALIDATOR`), each writing nothing.
- F4 Scenario: a clean ledger with unique `(change_id, round, seq)` findings (including multiple versions of one finding across open and fixed transitions) produces zero `finding-id-conflict` violations in `canon gate check`.
- F4 Scenario (failure path): a ledger holding two distinct findings under the same `<change>_<round>_<seq>` (whether open or closed) fails `canon gate check` with a `finding-id-conflict` violation naming the colliding id and reviewers.

## Questions and assumptions

- Assumption: external `--report` paths store only the file basename (e.g. `report.xml`) rather than an absolute path or synthetic prefix, so records stay portable across developer machines and CI runners while the authoritative bytes live in `.canon/artifacts/sha256/<sha256>`, and distinct external reports sharing a basename in one call are rejected rather than disambiguated with host paths.
- Assumption: `REVIEW_DENIED` follows canon`s ATIP `<SUBJECT>_<CONDITION>` naming grammar (`Condition::Denied`, exit 2, non-retryable) with reasons `SELF_REVIEW` and `SESSION_REQUIRED`, rather than introducing a non-grammar code name.
- Assumption: `canon-gate` keeps historical pre-0.58 reviews with `session_id: None` valid against session-attributed evidence to avoid breaking shipped repositories retroactively, while write-time `REVIEW_DENIED` (`SESSION_REQUIRED`) unconditionally blocks all new sessionless signed reviews going forward (regardless of whether the target evidence carries a session). External orchestration environment variables outside `CANON_SESSION` and `HARNESS_SESSION_ENV` are intentionally excluded.
- Assumption: `finding-id-conflict` is a non-waivable gate violation emitted whenever active ledger findings contain two or more distinct `identity_key()` values under one `(change_id, round, seq)` id, complementing the existing `FINDING_EXISTS` and `FINDING_CONFLICT / AMBIGUOUS` CLI refusals.

## Out of scope

- Allowing `--artifact` or JUnit `[[ATTACHMENT|...]]` files outside the repository.
- Changing the `<change>_<round>_<seq>` finding id format or running a ledger migration.
- Reopening a `fixed`, `rejected`, or `deferred` finding back to `open`.
- Scenario supersession (`canon scenarios supersede`) and deleted test target detection (tracked separately in issue #285).

## Materials

- Read: `crates/canon-cli/src/evidence_attach.rs`, `crates/canon-cli/src/finding.rs`, `crates/canon-model/src/records.rs`, `crates/canon-cli/src/review.rs`, `crates/canon-cli/src/authors.rs`, `crates/canon-cli/src/cli/evidence.rs`, `crates/canon-cli/src/cli/review.rs`, `crates/canon-cli/src/cli_error.rs`, `crates/canon-gate/src/review_gate.rs`, `crates/canon-gate/src/failure_class.rs`, `.canon/changes/canon-0-57-fixes/brief.md`, `crates/canon-cli/tests/finding_identity.rs`, `crates/canon-cli/tests/subject.rs`, `crates/canon-cli/tests/evidence_batch.rs`.
