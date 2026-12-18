---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "command names, flags, record kind, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "command names, flags, record kind, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "command names, flags, record kind, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the record kind, error codes and wire fields they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the three flows are independent; no single scenario is the key"
---
# Scenario lifecycle (retire, supersede) and deleted test target gate check

Source: monotide-haus/canon#219 (retire a scenario on purpose so its evidence stops counting as dangling), monotide-haus/canon#285 (supersede a scenario with replacement id(s) and detect deleted test targets in `canon gate check`). Base `a11740645`: `crates/canon-model/src/envelope.rs`, `crates/canon-model/src/records.rs`, `crates/canon-model/src/kind_registry.rs`, `crates/canon-model/src/layout.rs`, `crates/canon-store/src/envelope_check.rs`, `crates/canon-store/src/partition.rs`, `crates/canon-gate/src/context.rs`, `crates/canon-gate/src/derived.rs`, `crates/canon-gate/src/staleness.rs`, `crates/canon-gate/src/spec_coverage.rs`, `crates/canon-gate/src/dispatch.rs`, `crates/canon-cli/src/cli/scenario.rs`, `crates/canon-cli/src/cli/evidence.rs`, `crates/canon-cli/src/references.rs`, `crates/canon-cli/src/query.rs`, `crates/canon-cli/src/status.rs`, `crates/canon-cli/src/evidence_attach.rs`, `crates/canon-cli/src/search/graph.rs`.

## Intent

Two gaps weaken scenario lifecycle tracking and evidence trust across active repositories. First, retiring or superseding a scenario after behavior removal or a redesign requires manually deleting lines from `.feature` files and running `canon inventory sync`. Because `.canon/ledger/kind=scenario/` is derived and gitignored, committed checkouts lose who decided the removal, why it happened, and which replacement scenarios took over. Historical evidence records for intentionally removed scenarios keep inflating `dangling.count` in `canon query` and `canon status`, making intentional retirement indistinguishable from accidental spec loss. Second, `canon gate check` verifies bound artifact blobs and commit-based staleness, but never records or checks whether the test file or test case backing a passing evidence record still exists in the repository. When a test file or test function is deleted or renamed while commit staleness has not tripped, passing evidence silently stays green.

## Desired outcome

==**Committed `scenario_state` decisions record intentional scenario retirement and supersession without inflating dangling references, and `canon gate check` marks passing evidence stale when its bound test file or test target disappears.**==

- Add the 16th closed record kind `RecordKind::ScenarioState` (`"scenario_state"`, generation `1`, `candidate` in `kinds.json` under a fresh owner decision), stored in committed `.canon/ledger/kind=scenario_state/` (re-included via `!.canon/ledger/kind=scenario_state/` in this repository's `.gitignore`; already tracked in `canon init` and remote-mode repositories). Each record carries `project_id`, `scenario_id`, `state` (`retired` or `superseded`), `reason`, `refs`, `approver`, optional `relay` / `on_behalf_of` / `quoted_from`, and `superseded_by` (non-empty if and only if `state == superseded`).
- `canon scenarios retire <SCENARIO_ID>` records a human (or relayed) `retired` decision while leaving `.feature` files and append-only ledger history untouched, refuses to leave a surface with active scenarios missing a required case (such as `@case:failure`), refuses reusing a closed scenario id in `canon scenarios create`, excludes closed scenarios from `canon-gate` requirements and staleness, and removes retired scenario evidence from `dangling` while reporting retired/superseded reference counts separately in `canon query` and `canon status`.
- `canon scenarios supersede <SCENARIO_ID> --by <REPLACEMENT_ID>...` records a human (or relayed) `superseded` decision with one or more validated active replacement scenario ids (refusing self-supersession, missing or non-active replacements, and cycles), indexes `scenario_id -> superseded_by` edges in `canon search` / `canon trace`, and checks `superseded_by` references in `canon query --kind scenario_state`.
- `EvidenceAttachment` gains additive optional fields `test_file` and `test_symbol` (omitted when absent, no schema bump), populated at `canon evidence add` / `add-all` bind time from explicit `--test-file` or report metadata (JUnit `file`/`classname`, Cucumber `uri`, Swift Testing `sourceLocation.filePath`) plus bind-time-verified symbol lookup. An unconditional `TestTargetCheck` in `canon-gate` marks a latest passing (`Faithful`) evidence cell `stale-evidence` whenever its bound `test_file` is missing, escapes the repository, or no longer contains its recorded `test_symbol`, while skipping undeclared, set-aside, and `scenario_state`-closed scenarios and leaving records without `test_file` untouched.

## User flow

1. F1 A human (or an agent relaying a human decision) runs `canon scenarios retire <SCENARIO_ID> --reason <text> --approver <name> [--ref <ref>]` → canon validates that the scenario is known and that retiring it does not leave its surface without a required case, writes a committed `scenario_state` (`retired`) record without deleting history, excludes the scenario from `canon gate check`, and moves its historical evidence out of `dangling` into a separate retired count in `canon query` and `canon status`.
2. F2 After a redesign introduces replacement scenarios in `.feature` files, a human (or relaying agent) runs `canon scenarios supersede <SCENARIO_ID> --by <REPLACEMENT_ID>... --reason <text> --approver <name> [--ref <ref>]` → canon validates every replacement id is active and acyclic, writes a committed `scenario_state` (`superseded`) record linking old to new, stops old evidence from counting as active or dangling, and exposes the lineage in `canon query --kind scenario_state` and `canon trace`.
3. F3 An agent binds test evidence via `canon evidence add` or `canon evidence add-all` with a test report (and optional `--test-file <PATH>`) → canon records repo-relative `test_file` and bind-time-verified `test_symbol` on matching report attachments; if that test file or test symbol is later deleted or renamed while the scenario remains active, `canon gate check` fails with `stale-evidence` naming the missing file or symbol until fresh evidence is recorded or the scenario is retired/superseded.

## Step detail

### F1 Retiring a scenario (`canon scenarios retire`)

Introduce `RecordKind::ScenarioState` (`"scenario_state"`, generation `1`, `candidate` in `crates/canon-model/src/kind_registry.rs`, layout `<project_id>_<scenario_id>_<digest8>.json`, not a work record so `RecordActivity` stays unchanged). `ScenarioState` composes `Envelope` (setting `authority` via `authority::for_decision`) and carries `project_id: ProjectId`, `scenario_id: ScenarioId`, `state: ScenarioDecision` (`Retired` | `Superseded`), `reason: String`, `refs: Vec<String>`, `approver: String`, `relay: Option<ApprovalRelay>`, `on_behalf_of: Option<String>`, `quoted_from: Option<QuotedFrom>`, and `superseded_by: Vec<ScenarioId>`. `canon-store`'s `envelope_check` enforces that `state == Retired` requires empty `superseded_by` and `state == Superseded` requires non-empty `superseded_by` containing no self-reference or duplicates, failing closed as `RecordMalformed` otherwise.

`canon scenarios retire <SCENARIO_ID>` takes required `--reason <TEXT>` and `--approver <NAME>`, repeatable `--ref <REF>`, optional `--project <PROJECT_ID>`, `--actor`, `--session`, `--relayed-via` + `--relay-ref`, `--dry-run`, `--repo`, and `--json`. It enforces the same human-only and relay authority checks as `canon changes drop` (`ACTOR_DENIED` for an agent role without valid relay or when `approval.relay: deny`). The target `(project_id, scenario_id)` must exist in the `.feature` corpus, committed ledger/archive history (`evidence`, `review`, `divergence`), or local scenario index; otherwise canon refuses with `SCENARIO_NOT_FOUND` (exit 2). Repeating with identical values returns exit 0 (`unchanged: true`, no write); conflicting values or an already-closed scenario refuses with `SCENARIO_CONFLICT` (reason `ALREADY_CLOSED`).

Before writing, canon computes `remaining_active`: all live, non-closed scenarios on the same `(project_id, <area>.<surface>)` excluding the target. When `remaining_active` is non-empty, canon determines `required` cases from `policy.spec_coverage.require_cases` if non-empty, or `["failure"]` when the surface uses `@case:` tags (either the target or any scenario in `remaining_active` carries a `case`). If `case_gaps(remaining_active, required)` is non-empty, canon refuses with `SCENARIO_CONFLICT` (reason `MISSING_REQUIRED_CASE`), writing nothing. Retiring the last active scenario on a surface leaves `remaining_active` empty and succeeds.

`canon scenarios create` refuses to create a scenario whose `(project_id, scenario_id)` already has a committed `ScenarioState` (`SCENARIO_CONFLICT`, reason `ALREADY_CLOSED`). `GateContext::load` loads `RecordKind::ScenarioState`, `ScenarioFold::build` excludes closed scenarios from `latest` and `by_subject` alongside `set_aside`, and `StalenessCheck` skips closed scenarios. `references::Sources::load` reads committed `kind=scenario_state/` records: references to closed scenarios no longer increment `dangling.count` or `dangling.by_reference` and are instead counted in an additive optional `retired` summary (`count` and `byState: { retired, superseded }`, omitted when zero) on `QueryDangling` and `DanglingSummary`. `canon query --kind scenario_state` supports `--status retired|superseded`, `--fields`, `--history`, and `--json`. When `.gitignore` ignores `.canon/ledger/kind=scenario_state/`, `retire` emits a non-blocking warning naming the `!.canon/ledger/kind=scenario_state/` line.

### F2 Superseding a scenario (`canon scenarios supersede`)

`canon scenarios supersede <SCENARIO_ID> --by <REPLACEMENT_ID>...` shares the exact human/relay authority, target existence, surface required-case guard, idempotency, conflict, and non-destructive ledger semantics of `retire`, and requires one or more `--by <REPLACEMENT_ID>` values (deduplicated preserving order). Validation checks:
- If any replacement equals `<SCENARIO_ID>`, refuse with `SCENARIO_CONFLICT` (reason `SELF_SUPERSEDE`).
- Every replacement must currently exist in the `.feature` corpus for `project_id` (`SCENARIO_NOT_FOUND` if undeclared) and must not itself be closed (`retired` or `superseded`) in `scenario_state` (`SCENARIO_CONFLICT`, reason `REPLACEMENT_NOT_ACTIVE`).
- Walk `superseded_by` transitively from every replacement and refuse any cycle back to `<SCENARIO_ID>` with `SCENARIO_CONFLICT` (reason `CYCLE`).

Note that when superseding a `@case:failure` scenario with a replacement `@case:failure` scenario on the same surface, `remaining_active` already contains the active replacement so the surface required-case guard passes; superseding to a different surface while leaving active non-failure scenarios behind on the old surface is refused until the old surface retains a failure case or is fully closed.

In `canon-gate`, a `ScenarioStateCheck` verifies committed `scenario_state` records contain no supersession cycles (emitting `FailureClass::MalformedEvidence` on any hand-edited cycle). In `crates/canon-cli/src/search/graph.rs`, `ScenarioState` nodes emit edges for `scenario_id` and each `superseded_by` entry so `canon trace` traverses both directions. In `crates/canon-cli/src/references.rs`, `RecordKind::ScenarioState` is checked so any `superseded_by` target later deleted without its own lifecycle decision surfaces as dangling on `canon query --kind scenario_state`.

### F3 Detecting deleted or renamed test targets in `canon-gate`

Add two additive optional fields (`#[serde(default, skip_serializing_if = "Option::is_none")]`, no schema bump) to `EvidenceAttachment` in `crates/canon-model/src/records.rs`:
- `test_file: Option<String>` — repo-relative `/`-separated path to the source test file.
- `test_symbol: Option<String>` — concrete test function, case, or scenario-id token verified in `test_file` at bind time.

At bind time in `crates/canon-cli/src/evidence_attach.rs`:
- `canon evidence add` accepts optional `--test-file <PATH>`. Passing `--test-file` without `--report` is refused (`INPUT_INVALID`). When given, `--test-file` is verified to be an existing regular file inside the repository (outside -> `EVIDENCE_BINDING_DENIED`, missing -> `EVIDENCE_BINDING_NOT_FOUND`) and applied to every bound report attachment of that call.
- When `--test-file` is omitted (including in `canon evidence add-all`), canon extracts a candidate file path per parsed report case: for JUnit, `<testcase file="...">`, else enclosing `<testsuite file="...">`, else `<testcase classname="...">`; for Cucumber, feature `uri` (stripping optional `file:` prefix); for Swift Testing, test `payload.sourceLocation.filePath`. Canon resolves the candidate against the repository root (and for relative paths, also the report's directory) and records the normalized `/`-separated repo-relative path ONLY when it resolves to an existing regular file inside the canonical repository root; unresolvable runner metadata (such as class names `com.example.FooTest` or `crate::module`) leaves `test_file: None` without refusing the bind.
- Whenever `test_file` resolves to a readable UTF-8 file, canon reads it (memoized per file) and sets `test_symbol` to the first non-empty candidate that occurs verbatim in the file: (1) leaf case segment after the last `::` (stripping trailing `()`), (2) raw `ReportCase.name` (stripping trailing `()`), (3) the bound scenario id (`area.surface.nn`), or (4) its underscore form (`area_surface_nn`). If none occurs verbatim (e.g. dynamically formatted test names), `test_symbol` remains `None` so dynamic tests never cause false positives.

At gate time, add an unconditional `TestTargetCheck` to `crates/canon-gate/src/dispatch.rs` (running independently of `staleness.mode` and `code_tree`, mirroring `ArtifactStoreCheck`). It folds `ctx.evidence` to the latest winning `Faithful` (green) record per `(subject, role)` cell, skipping undeclared/tombstoned, `set_aside`, and `scenario_state`-closed scenarios. For each attachment carrying `test_file: Some(rel_path)`:
- Reject any `rel_path` that is absolute, contains `..`, `\`, or NUL, or canonicalizes outside the repository root as `FailureClass::StaleEvidence`.
- Verify `repo.join(rel_path)` exists as a regular file inside the repository; if missing, emit `FailureClass::StaleEvidence` naming the subject, `rel_path`, and case.
- When `test_symbol: Some(sym)` is present, read the file (memoized per path) and if unreadable or `sym` no longer appears in its contents, emit `FailureClass::StaleEvidence` naming the subject, `rel_path`, and missing symbol `sym`.

Attachments with `test_file: None` are skipped silently so pre-existing ledger records stay green.

## Acceptance

- F1 Scenario: retiring an existing (or already-deleted-from-`.feature`) scenario with `canon scenarios retire <id> --reason ... --approver ...` writes a committed `scenario_state` record, keeps historical evidence intact, drops `dangling.count` by that scenario's evidence count while reporting it under `retired`, keeps `canon gate check` clean, and returns `unchanged: true` on an identical repeat.
- F1 Scenario (failure path): retiring the last `@case:failure` scenario of a surface that still has active scenarios is refused with `SCENARIO_CONFLICT` (`MISSING_REQUIRED_CASE`); retiring an unknown scenario fails with `SCENARIO_NOT_FOUND`; retiring as an agent without valid relay fails with `ACTOR_DENIED`; conflicting re-retire or creating a scenario with a retired id fails with `SCENARIO_CONFLICT` (`ALREADY_CLOSED`), each writing nothing.
- F2 Scenario: superseding a scenario with `canon scenarios supersede <old> --by <new1> --by <new2> --reason ... --approver ...` writes a committed `scenario_state` (`superseded`) record with validated active replacements, removes `<old>` from active gate checks and `dangling`, lists the lineage in `canon query --kind scenario_state --status superseded`, and links `<old>` and `<new1>` in `canon trace`.
- F2 Scenario (failure path): superseding a scenario with itself fails with `SCENARIO_CONFLICT` (`SELF_SUPERSEDE`), with an undeclared replacement fails with `SCENARIO_NOT_FOUND`, with an already-retired/superseded replacement fails with `SCENARIO_CONFLICT` (`REPLACEMENT_NOT_ACTIVE`), and a hand-crafted supersession cycle in `.canon/ledger/kind=scenario_state/` fails `canon gate check` with `malformed-evidence`.
- F3 Scenario: binding a JUnit/Cucumber/Swift-Testing report with `file`/`uri`/`sourceLocation.filePath` (or `--test-file <path>` on `canon evidence add`) records repo-relative `test_file` and bind-time-verified `test_symbol` on `EvidenceAttachment`; while the file and symbol exist (or after the scenario is retired/superseded and its test is deleted), `canon gate check` stays clean.
- F3 Scenario (failure path): deleting or renaming the bound `test_file`, or deleting/renaming the bound `test_symbol` inside a surviving `test_file`, causes `canon gate check` to fail with `stale-evidence` (even when `staleness.mode: off` or `code_tree` is unchanged); passing `--test-file` outside the repository fails with `EVIDENCE_BINDING_DENIED`, missing `--test-file` fails with `EVIDENCE_BINDING_NOT_FOUND`, and `--test-file` without `--report` fails with `INPUT_INVALID`.

## Questions and assumptions

- Assumption: scenario retirement and supersession belong in a dedicated committed record kind `RecordKind::ScenarioState` (`kind=scenario_state`, mirroring `ChangeState`) rather than on `kind=scenario` (which is derived and gitignored) or `ChangeState` (which is keyed on `change_id` and breaks when scenarios outlive or span changes).
- Assumption: `retire` and `supersede` are terminal lifecycle states (no `reopen` leaf in this scope) and never mutate `.feature` files automatically, matching `canon changes drop`'s non-destructive record-only model; a team deletes `.feature` lines before or after recording the decision.
- Assumption: `test_symbol` is recorded only when a concrete identifier from the report case or scenario id is verified verbatim in `test_file` at bind time, preventing false positives on dynamically generated or parameterized test names while still detecting file deletion and literal test deletion/renaming.
- Assumption: `TestTargetCheck` emits `FailureClass::StaleEvidence` (reusing the existing closed failure-class vocabulary, matching `ArtifactStoreCheck`) and skips records with `test_file: None`, so existing repositories do not break retroactively.

## Out of scope

- Automatically editing or deleting lines inside `.feature` files when retiring or superseding a scenario.
- Reopening a retired or superseded scenario back to active state.
- AST-level parsing of arbitrary programming languages for dynamic/macro-generated test names not written literally in `test_file`.
- Retroactively backfilling `test_file` onto historical pre-existing `EvidenceRecord`s.

## Materials

- Read: `crates/canon-model/src/envelope.rs`, `crates/canon-model/src/records.rs`, `crates/canon-model/src/kind_registry.rs`, `crates/canon-model/tests/kind_stability.rs`, `crates/canon-model/src/remote.rs`, `crates/canon-gate/src/context.rs`, `crates/canon-gate/src/derived.rs`, `crates/canon-gate/src/staleness.rs`, `crates/canon-gate/src/spec_coverage.rs`, `crates/canon-gate/src/set_aside.rs`, `crates/canon-gate/src/artifact_store.rs`, `crates/canon-gate/src/dispatch.rs`, `crates/canon-cli/src/change_state.rs`, `crates/canon-cli/src/references.rs`, `crates/canon-cli/src/query.rs`, `crates/canon-cli/src/status.rs`, `crates/canon-cli/src/evidence_attach.rs`, `crates/canon-cli/src/init.rs`, `crates/canon-cli/src/search/graph.rs`, `crates/canon-cli/tests/gate_release054.rs`, `crates/canon-cli/tests/init.rs`, `.gitignore`, `.canon/changes/canon-0-58-fixes/brief.md`.
