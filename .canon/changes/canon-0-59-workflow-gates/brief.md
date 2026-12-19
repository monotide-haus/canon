---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "command names, flags, config keys, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "command names, flags, config keys, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "command names, flags, config keys, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the schema fields, error codes and CLI flags they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the four flows are independent; no single scenario is the key"
---
# Path-triggered workflow gates, multi-verifier all-mode, artifact workflow evidence, and diff-scoped gate checks

Source: monotide-haus/canon workflow enforcement hardening (`canon-0-58-workflow-step` follow-up). Base `0dfa46995`: `crates/canon-model/src/files/canon_yaml.rs`, `crates/canon-model/src/files/workflow.rs`, `crates/canon-model/src/records.rs`, `crates/canon-cli/src/cli/workflow.rs`, `crates/canon-cli/src/cli/gate.rs`, `crates/canon-cli/src/workflow/define.rs`, `crates/canon-cli/src/workflow/progress.rs`, `crates/canon-cli/src/workflow/write.rs`, `crates/canon-cli/src/workflow/commands.rs`, `crates/canon-cli/src/gate.rs`, `crates/canon-cli/src/brief_refs.rs`, `crates/canon-cli/src/brief_check.rs`.

## Intent

Repositories that adopt `canon workflows` with `workflows.required: true` still have five mechanical gaps that allow high-impact changes (such as UI surface rebuilds, security-sensitive modules, or schema migrations) to bypass mandatory workflows or satisfy them with hollow text. First, `canon gate check` only checks workflow completion on already-`shipped` subjects and skips changes that never recorded any workflow activity, so PR-time checks never catch unstarted workflows. Second, `scale/1` relies solely on self-reported `--answer` values, so a change that modifies sensitive paths can declare a lightweight scale level and skip specialized review workflows entirely. Third, `canon workflows done --evidence` for `kind: path` only validates relative-path syntax without verifying that the file exists, pinning its SHA-256 digest, or checking required structured keys, which permits paper compliance. Fourth, `verify.role` with multiple roles settles on a single passing `verify` (OR semantics), allowing one verifier to close a step that requires two distinct independent roles. Fifth, `briefs.require_refs` applies unconditionally across all feature briefs, preventing repositories from requiring design or reference citations only when a brief touches specific path families.

## Desired outcome

==**Canon mechanically enforces path-triggered mandatory workflows, multi-role independent verification, digest-pinned structured artifact evidence, PR-level diff gate checks, and conditional brief reference rules without domain-specific hardcoding.**==

- Add `workflows.triggers` in `canon.yaml` (`id`, `paths`, optional `exclude_paths`, `require_workflows`, optional `waive_roles`) plus `canon workflows waive <CHANGE_ID> --trigger <TRIGGER_ID> --workflow-role <ROLE> --rationale <TEXT>` so repositories can require locked workflows whenever a git diff matches declared path globs, independent of self-reported scale levels, while restricting waivers to declared roles and recording them as committed `workflow_event` records.
- Add `verify.mode` (`any` | `all`, default `any`) to `workflow/1` so steps with multiple `verify.role` entries can require an independent passing `verify` from every listed role, rejecting both self-verification (`WORKFLOW_SELF_VERIFY`) and cross-role session reuse (`WORKFLOW_VERIFY_SESSION_COLLISION`) at write time and in `canon gate check`.
- Add built-in workflow evidence kind `artifact` (with optional `required_keys` on `EvidenceSpec`) and optional `verify.evidence` + `--evidence` on `canon workflows verify`, storing `evidence_digest` (`sha256:<hex>`) on `WorkflowEvent` and verifying file existence, SHA-256 integrity, and non-empty structured keys at write time and in `canon gate check`.
- Add `--diff <RANGE>` and `--change <CHANGE_ID>` to `canon gate check` so CI and merge gates can evaluate path-triggered workflows, active change completion, multi-verifier passes, and artifact integrity before shipping; add `briefs.require_refs.conditional` (`when_touches`, optional `design`, optional `required_sections`) so `canon briefs check` enforces reference citations conditionally on matching feature briefs.

## User flow

1. F1 A repository declares `workflows.triggers` in `canon.yaml` mapping path globs to required locked workflows and optional `waive_roles` → `canon workflows check` validates trigger syntax, glob patterns, and locked workflow references; when a change matches a trigger, every required workflow must complete all of its steps unless an authorized role records `canon workflows waive <CHANGE_ID> --trigger <ID> --workflow-role <ROLE> --rationale <TEXT>`.
2. F2 A workflow step sets `verify: { role: [role-a, role-b], mode: all, independent: true }` → after `canon workflows done`, the step remains `awaiting-verification` until both `role-a` and `role-b` record `canon workflows verify --result pass` from distinct sessions (and neither matches the `done` actor or session), while any `fail` verdict reopens the step and clears earlier passes for that `done`.
3. F3 A workflow step declares `evidence: { required: true, kind: artifact, requiredKeys: [...] }` (or `verify.evidence` on a verification step) → `canon workflows done --evidence <path>` (or `canon workflows verify --evidence <path>`) verifies the file exists inside the repository, parses JSON/YAML to confirm every declared key is present and non-empty, and records `evidence_digest` (`sha256:<hex>`) on the `workflow_event`; `canon gate check` re-hashes the file and re-validates required keys, failing closed on missing, modified, or malformed files.
4. F4 A CI job or developer runs `canon gate check --diff <base>..HEAD [--change <slug>]` on an open PR, or runs `canon briefs check <slug>` with `briefs.require_refs.conditional` configured → `canon gate check` reads the changed files from git, activates matching `workflows.triggers`, enforces full workflow completion (overriding lightweight scale step subsets) and artifact/multi-verifier integrity before merge, and `canon briefs check` blocks feature briefs whose `touches:` match `when_touches` when required reference links or sections are absent.

## Step detail

### F1 Path-triggered workflows and role-restricted waivers (`workflows.triggers`, `canon workflows waive`)

Extend `WorkflowsSection` in `crates/canon-model/src/files/canon_yaml.rs` with additive optional `triggers: Vec<WorkflowTrigger>` (`#[serde(default)]`, `deny_unknown_fields`):
- `id: String` — kebab-case (`ID_PATTERN`), unique across `workflows.triggers`.
- `paths: Vec<String>` — non-empty list of repo-relative path globs parsed with `canon_model::path_glob`.
- `exclude_paths: Vec<String>` (`#[serde(default)]`) — optional list of repo-relative path globs excluded from matching.
- `require_workflows: Vec<String>` — non-empty list of `<id>@<version>` refs (`REF_PATTERN`).
- `waive_roles: Vec<String>` (`#[serde(default)]`) — optional list of non-empty workflow role names permitted to waive this trigger; empty means the trigger cannot be waived.

Validation (`canon workflows check`, `canon init-check`, and `canon.yaml` loading): invalid trigger ids, duplicate trigger ids, empty `paths`, empty `require_workflows`, malformed globs, or malformed `<id>@<version>` refs fail closed as `CONFIG_INVALID`. Non-empty `workflows.triggers` without `workflows.root` also fails closed (`WORKFLOW_CHECK_FAILED` / `MalformedEvidence`). In `canon workflows check` and `canon gate check`, every entry in `require_workflows` must exist as a valid locked workflow under `workflows.root` (otherwise `WORKFLOW_CHECK_FAILED` / `MalformedEvidence`).

A changed repo-relative path `p` matches a trigger if `p` matches at least one glob in `paths` and matches no glob in `exclude_paths`. When a trigger fires for a change, every workflow in `require_workflows` MUST run with **all steps selected (`steps: all`)**, regardless of any scale level's restricted `steps` subset (preventing a lightweight scale level from hollowing out a triggered workflow). In a triggered workflow evaluated under `steps: all`, a `Skip` event on any `skippable: false` step does NOT satisfy completion and fails closed with `FailureClass::MalformedEvidence` (`WORKFLOW_STEP_NOT_SKIPPABLE`), preventing a `scale: quick` + `canon workflows skip` bypass.

Add `canon workflows waive <CHANGE_ID> --trigger <TRIGGER_ID> --workflow-role <ROLE> --rationale <TEXT>` (with standard `EventWriterArgs`, `--repo`, `--dry-run`, `--json`):
- Refuses blank/whitespace-only `--rationale` at input validation (`trimmed`, same contract as `WorkflowSkipArgs`).
- Refuses with `WORKFLOW_NOT_FOUND` (reason `WORKFLOW_TRIGGER_UNKNOWN`) if `<TRIGGER_ID>` is not declared in `canon.yaml` `workflows.triggers`.
- Refuses with `WORKFLOW_ROLE_DENIED` (reason `WORKFLOW_TRIGGER_UNWAIVABLE`) if the trigger's `waive_roles` is empty.
- Refuses with `WORKFLOW_ROLE_DENIED` (reason `WORKFLOW_ROLE_MISMATCH`) if `--workflow-role` is not listed in `trigger.waive_roles`.
- Writes a committed `WorkflowEvent` (`event: WorkflowEventKind::Skip`, `workflow: None`, `step: None`, `waived_trigger: Some(trigger_id)`, `workflow_role: Some(role)`, `rationale: Some(rationale)`). `waived_trigger: Option<String>` is an additive optional field on `WorkflowEvent` (omitted when absent, no schema generation bump).
- In `event_integrity_violations` (`canon gate check`), evaluate `waived_trigger.is_some()` BEFORE skipping events with `workflow: None`/`step: None`: any committed `WorkflowEvent` carrying `waived_trigger: Some(id)` whose `event != Skip`, whose `workflow` or `step` is non-null (tampered record), whose `id` is unknown, whose trigger has empty `waive_roles`, whose `workflow_role` is not in `trigger.waive_roles`, or whose `rationale` is blank fails closed with `FailureClass::MalformedEvidence`.

### F2 Multi-verifier `all` mode (`verify.mode: any | all`)

Extend `VerifySpec` in `crates/canon-model/src/files/workflow.rs` with additive optional `mode: VerifyMode` (`Any` | `All`, `#[serde(rename_all = "lowercase")]`, default `Any`, omitted when default in serialized schema instances).

In `crates/canon-cli/src/workflow/progress.rs`:
- Track per-role passing verifications (`BTreeMap<String, (String, String)>` mapping `workflow_role -> (event_id, session_id)`) for the current `done` event of a step.
- When `verify.mode == VerifyMode::Any` (default): any single `Pass` settles the step to `Done`, preserving existing behavior.
- When `verify.mode == VerifyMode::All`: the step transitions from `AwaitingVerification` to `Done` if and only if EVERY role in `step.verify_roles()` has a `Pass` `verify` after the latest `done`. Any `Fail` verdict immediately reopens the step, clears all accumulated role passes for that `done`, and reopens reachable downstream steps settled after that `done`.
- Extend `StepProgress` with additive optional fields `verified_roles: BTreeMap<String, String>` and `pending_roles: Vec<String>` (both `skip_serializing_if` empty) so `canon workflows status` and `canon gate check` report exactly which roles have verified and which remain pending.

In `crates/canon-cli/src/workflow/write.rs` (`EventCall::Verify`):
- Keep existing `WORKFLOW_SELF_VERIFY` check (verifier actor and session must differ from the `done` event's actor and session when `independent: true`).
- When `verify.mode == VerifyMode::All` and `independent == true`, reject any `verify` whose `session_id` matches the `session_id` of an already-recorded `Pass` `verify` by a different `workflow_role` on the same `done` event with `WORKFLOW_ROLE_DENIED` (reason `WORKFLOW_VERIFY_SESSION_COLLISION`), writing nothing.
- In `event_integrity_violations` (`canon gate check`), audit committed `WorkflowEvent` sequences for the same `WORKFLOW_VERIFY_SESSION_COLLISION` invariant and emit `FailureClass::MalformedEvidence` if violated; additionally, under `verify.mode == all` and `independent == true`, any passing `verify` event whose `envelope.actor.session_id` is absent (`None`) fails closed with `FailureClass::MalformedEvidence`.

### F3 Artifact-verified workflow evidence (`evidence.kind: artifact`, `required_keys`, `verify --evidence`)

Extend `BUILT_IN_EVIDENCE_KINDS` in `crates/canon-model/src/files/workflow.rs` to `["path", "command", "review", "record", "artifact"]`.
Extend `EvidenceSpec` with additive optional `required_keys: Vec<String>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`, camelCase `requiredKeys` in YAML/JSON; only allowed when `kind == "artifact"`, otherwise reported by `canon workflows check`).
Extend `VerifySpec` with additive optional `evidence: Option<EvidenceSpec>` so verification steps can require an artifact or patterned evidence value.
Extend `WorkflowVerifyArgs` with optional `--evidence <TEXT>` and `WorkflowEvent` with additive optional `evidence_digest: Option<String>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`, format `sha256:<64 lowercase hex>`).

At write time (`canon workflows done --evidence` and `canon workflows verify --evidence`):
- When `evidence.kind == "artifact"`:
  - Validate `--evidence` is a clean repo-relative path (`fits_path`: non-empty, not absolute, no `..`, no NUL/newline); refuse malformed paths with `WORKFLOW_EVIDENCE_INVALID` (reason `WORKFLOW_EVIDENCE_PATTERN`).
  - Resolve `repo.join(path)` and canonicalize: refuse missing files, directories, or symlinks escaping the canonical repository root with `WORKFLOW_EVIDENCE_INVALID` (reason `WORKFLOW_EVIDENCE_MISSING`).
  - Read the exact file bytes and compute `sha256:<hex>` for `WorkflowEvent.evidence_digest`.

  - When `required_keys` is non-empty: parse file content as JSON (for `.json` or JSON text) or YAML (for `.yaml`/`.yml`). For each key path (dot-separated segments like `sideBySide.stateStrip` or JSON Pointer starting with `/`), traverse the document and require the resolved value to exist and be non-empty (not `null`, not a whitespace-only string, not an empty array, and not an empty object; boolean `false` and numeric `0`, such as `blockersCount: 0`, are valid non-empty values). Refuse unparseable files or missing/empty keys with `WORKFLOW_EVIDENCE_INVALID` (reason `WORKFLOW_EVIDENCE_SCHEMA`), naming the first failing key, writing nothing.
- When `verify.evidence` is configured on a step, `canon workflows verify` applies the exact same evidence validation (for `Pass` verdicts; `Fail` verdicts may omit `--evidence` unless provided, and if provided it is validated).

At gate time (`canon gate check` in `crates/canon-cli/src/workflow/commands.rs`):
- For every active settling `done` or `verify` event whose step/verify spec uses `kind == "artifact"` whenever `spec.required == true` OR `event.evidence.is_some()` (so an optional `required: false` artifact step recorded without `--evidence` is not falsely flagged):
  - Require `evidence` and `evidence_digest` to be present (missing -> `FailureClass::MalformedEvidence`).
  - Re-resolve the path inside the canonical repository root (missing or escaping -> `FailureClass::StaleEvidence`), re-compute SHA-256 (mismatch -> `FailureClass::StaleEvidence`), and if `required_keys` is non-empty re-parse and verify all `required_keys` still hold (parse failure or missing/empty key -> `FailureClass::MalformedEvidence`).

### F4 PR-level diff gate (`canon gate check --diff` / `--change`) and conditional `briefs.require_refs`

Extend `GateCheckArgs` in `crates/canon-cli/src/cli/gate.rs` with two optional flags:
- `--diff <REF>` (`value_name = "REF"`, e.g. `origin/main..HEAD` or `<base>..<head>`).
- `--change <CHANGE_ID>` (`value_name = "CHANGE_ID"`, parsed via `parse_change_id`).

In `crates/canon-cli/src/gate.rs`, `crates/canon-cli/src/gate_diff.rs`, and `crates/canon-cli/src/workflow/commands.rs`:
- When `--change <SLUG>` is given: verify the change exists and is not closed (`set_aside.is_closed`: closed -> `FailureClass::MalformedEvidence`, absent -> `FailureClass::UncoveredCell`), and run unconditional workflow completion (`require_unconditional = true`) on that change even if its subject is not `shipped`.
- When `--diff <RANGE>` is given:
  - Reject empty ranges, ranges starting with `-`, or ranges containing NUL/whitespace with `GATE_DIFF_INVALID` (blocking git option injection such as `--output=...`), then invoke `git -c core.quotePath=false diff --name-only --no-renames -z <RANGE> --` through `canon_store::git::GitCall`. If `git` exits non-zero (bad revision range or non-git repo), fail closed with `GATE_DIFF_INVALID` (exit 2) rather than silently passing.
  - Evaluate all `workflows.triggers` against the changed paths.
  - For each fired trigger:
    - Determine candidate change(s): `--change <SLUG>` if supplied (and active); otherwise distinct active, non-`shipped`, non-`set_aside` change slugs whose `.canon/changes/<slug>/brief.md` or `.canon/ledger/kind=workflow_event/<slug>_*` appear in the diff (auxiliary files like `tasks.md` and historical closed/shipped changes never count as candidates).
    - If no candidate change exists, emit `FailureClass::UncoveredCell` naming the trigger id, matched file sample, and required workflows.
    - For each candidate change, if a valid committed `waived_trigger == trigger.id` event exists, the trigger is satisfied; otherwise require every workflow in `trigger.require_workflows` to have ALL steps settled (`steps: all`, ignoring lightweight scale step subsets and refusing `Skip` on `skippable: false` steps) plus clean artifact/multi-verifier integrity.
- Also in `canon subjects move --to shipped` (`ship_violations`): when a change's brief frontmatter `touches:` is non-empty, evaluate `workflows.triggers` against `touches:` as well so shipping a subject enforces matching triggers even without `--diff`.

Extend `RequireRefsSection` (`crates/canon-model/src/files/canon_yaml.rs` and `crates/canon-cli/src/brief_refs.rs`) with additive optional `conditional: Vec<ConditionalRefsRule>`:
- `id: String` — kebab-case (`ID_PATTERN`), unique across `conditional`.
- `when_touches: Vec<String>` — non-empty list of repo-relative path globs (`path_glob`).
- `design: Option<DesignRefs>` — same `{ paths, anchor }` contract as top-level `briefs.require_refs.design`.
- `required_sections: Vec<String>` (`#[serde(default)]`) — optional list of brief heading titles (case-insensitive match, e.g. `"Materials"`) that must exist and contain non-empty body text.
- At least one of `design` or non-empty `required_sections` must be present on each conditional rule (else `CONFIG_INVALID`, reason `BRIEFS`).
- In `Refs::check` (`canon briefs check`): for a `kind: feature` brief, a conditional rule activates when ANY entry in the brief's frontmatter `touches:` matches at least one glob in `when_touches`. Missing `design` link or missing/empty `required_sections` emits a blocker finding (`brief.conditional-ref`) naming the rule `id`, following the same approved-unedited brief grace as `brief.design-ref` (missing citations skipped on already-approved unedited briefs, broken citations advisory).

## Acceptance

- F1 Scenario: configuring `workflows.triggers` in `canon.yaml` passes `canon workflows check`, fires when `canon gate check --diff <base>..HEAD` touches matching paths (ignoring `exclude_paths`), passes once every required workflow completes all steps (even under a `quick` scale level) or an authorized role in `waive_roles` records `canon workflows waive <change> --trigger <id> --workflow-role <role> --rationale <text>`.
- F1 Scenario (failure path): `canon workflows check` refuses invalid trigger configs (duplicate id, empty paths, unlocked required workflow, triggers without `workflows.root`); `canon workflows waive` refuses unknown triggers (`WORKFLOW_TRIGGER_UNKNOWN`), triggers with empty `waive_roles` (`WORKFLOW_TRIGGER_UNWAIVABLE`), unauthorized roles (`WORKFLOW_ROLE_MISMATCH`), and blank `--rationale`; a `scale: quick` + `canon workflows skip` on a non-skippable triggered step or a hand-crafted unauthorized/tampered waiver in `.canon/ledger/kind=workflow_event/` fails `canon gate check` with `malformed-evidence`.
- F2 Scenario: a step with `verify: { role: [role-a, role-b], mode: all, independent: true }` stays `awaiting-verification` (reporting `verifiedRoles` and `pendingRoles`) after `role-a` passes from session B, and transitions to `done` only after `role-b` also passes from distinct session C; a `fail` verdict by `role-b` reopens the step and clears `role-a`'s pass so both must re-verify after the new `done`.
- F2 Scenario (failure path): `canon workflows verify` under `mode: all` refuses a second role verifying from the same session as an earlier verifying role (`WORKFLOW_ROLE_DENIED`, reason `WORKFLOW_VERIFY_SESSION_COLLISION`), refuses self-verification (`WORKFLOW_SELF_VERIFY`), and a hand-crafted session collision or `session_id: null` pass record under `mode: all` + `independent: true` in the ledger fails `canon gate check` with `malformed-evidence`.
- F3 Scenario: a step with `evidence: { required: true, kind: artifact, requiredKeys: ["class", "refs.items", "blockersCount", "waived"] }` (accepting `0` and `false` as non-empty) and `verify.evidence: { required: true, kind: artifact, requiredKeys: ["verdict"] }` accepts valid JSON/YAML files via `canon workflows done --evidence` and `canon workflows verify --evidence`, records `evidence_digest` (`sha256:...`), and passes `canon gate check` while files remain intact.
- F3 Scenario (failure path): `canon workflows done --evidence` or `verify --evidence` refuses missing/escaping paths (`WORKFLOW_EVIDENCE_MISSING`), unparseable files or missing/empty `requiredKeys` (`WORKFLOW_EVIDENCE_SCHEMA`), writing nothing; modifying or deleting the artifact file after recording causes `canon gate check` to fail with `stale-evidence` (and corrupting a required key causes `malformed-evidence`).
- F4 Scenario: `canon gate check --diff <base>..HEAD --change <slug>` exits 0 when diff-triggered workflows are completed (or validly waived) and all artifacts/multi-verifiers are clean; `canon briefs check` passes when a brief whose `touches:` matches `briefs.require_refs.conditional[].when_touches` includes the required `design` link and `required_sections` (and skips the rule when `touches:` does not match).
- F4 Scenario (failure path): `canon gate check --diff <base>..HEAD` fails with `uncovered-cell` when the diff matches a trigger with no active non-shipped candidate change (ignoring auxiliary `tasks.md` edits and closed/shipped changes) or incomplete triggered workflow (including when a `quick` scale level omitted triggered workflow steps), fails with `malformed-evidence` when `--change` names a closed change, fails with `GATE_DIFF_INVALID` (exit 2) on an invalid or flag-like revision range (`--output=...`), and `canon briefs check` emits a `brief.conditional-ref` blocker when a matching feature brief omits the required design link or section.

## Questions and assumptions

- Assumption: `canon workflows waive` writes a committed `WorkflowEvent` using existing `WorkflowEventKind::Skip` plus additive optional `waived_trigger: Option<String>` (rather than adding a new `WorkflowEventKind` enum variant), keeping `WorkflowEvent` 100% forward- and backward-compatible under `kind_stability` without bumping the `workflow_event` generation.
- Assumption: `evidence_digest` on `WorkflowEvent` is an additive optional field (`Option<String>`), so all historical `workflow_event` records remain valid under `kind_stability` and `canon gate check`.
- Assumption: workflows activated by a fired `workflows.triggers` rule always evaluate with `steps: all` regardless of the change's judged scale level's `steps` subset, closing the bypass where a lightweight scale level drops triggered workflow steps.
- Assumption: `canon gate check --diff <RANGE>` operates solely on git diff paths and committed repository files (never reading external paths or network services), keeping `canon` domain-neutral and hermetic for CI merge gates.

## Out of scope

- Hardcoding domain-specific or organization-specific workflow names, external reference URLs, or third-party server API calls inside `canon`.
- Inspecting AST/patch contents inside `canon workflows waive` to judge whether a diff is visual vs non-visual (patch-content inspection remains the responsibility of external merge-gate services).
- Storing or copying binary image captures automatically inside `.canon/changes/`; `evidence.kind: artifact` hashes and validates repo-relative files as committed (such as JSON/YAML receipts referencing external capture digests).

## Materials

- Read: `crates/canon-model/src/files/canon_yaml.rs`, `crates/canon-model/src/files/workflow.rs`, `crates/canon-model/src/records.rs`, `crates/canon-model/src/kind_registry.rs`, `crates/canon-model/tests/kind_stability.rs`, `crates/canon-cli/src/cli/workflow.rs`, `crates/canon-cli/src/cli/gate.rs`, `crates/canon-cli/src/workflow/define.rs`, `crates/canon-cli/src/workflow/progress.rs`, `crates/canon-cli/src/workflow/write.rs`, `crates/canon-cli/src/workflow/commands.rs`, `crates/canon-cli/src/gate.rs`, `crates/canon-cli/src/brief_refs.rs`, `crates/canon-cli/src/brief_check.rs`, `.canon/changes/canon-0-58-scenario-lifecycle/brief.md`.

Approved: journey 2026-12-19T10:51:35Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MA6X2HXXGR6GHCHFGQ1V888G)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA6X2HXXGR6GHCHFGQ1V888G) (code tree d0ae0b0b1705c098202239f620fb4ee01b87d471) (brief sha256:db6d463e61e46f8d5662b3a1774fa74334d1230b72ccfd83dda3fb8ac0818536)
