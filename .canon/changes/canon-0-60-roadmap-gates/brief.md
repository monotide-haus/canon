---
kind: feature
touches: []
waive:
  - rule: "prose.code-citation"
    section: "outcome"
    reason: "command names, flags, config keys, schema fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "detail"
    reason: "command names, flags, config keys, schema fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "acceptance"
    reason: "command names, flags, config keys, schema fields, error codes and failure class names are the exact contract surface this change specifies"
  - rule: "prose.code-citation"
    section: "questions"
    reason: "assumptions name the schema fields, config keys, git commands and failure classes they choose between"
  - rule: "prose.key-sentence"
    section: "acceptance"
    reason: "the four flows are independent; no single scenario is the key"
---
# Roadmap and status verification (`canon roadmap check`), and unowned/dangling-reference policy gates

Source: `monotide-haus/canon` roadmap verification and coverage-gate hardening (`0.60`). Base `81f29c6fa`: `crates/canon-model/src/files/canon_yaml.rs`, `crates/canon-gate/src/policy.rs`, `crates/canon-gate/src/spec_coverage.rs`, `crates/canon-cli/src/cli/mod.rs`, `crates/canon-cli/src/gate.rs`, `crates/canon-cli/src/status.rs`, `crates/canon-cli/src/references.rs`.

## Intent

Repositories adopting `canon` alongside declarative milestone roadmaps (`spec/roadmap.json`) and generated repository status snapshots (`spec/status.json`) currently lack a single built-in verifier. Each repository duplicates ad-hoc scripts to check that `spec/roadmap.json` omits manual `status` fields, keeps milestone `dependsOn` acyclic, and references real canon subjects and changes, while `spec/status.json` freshness checks easily diverge across tools—especially under squash-merge protected-branch workflows where `status.commit` holds a pre-squash branch SHA that does not match `HEAD`. Separately, two opt-in ledger hygiene gaps remain in `canon gate check`: when `spec_coverage.scope` is non-empty, unowned scenarios (`subject_id: None`) silently fall out of scope and bypass evidence and review checks, and unresolved ledger references (`danglingReferences`, reported by `canon status`) cannot be promoted into a blocking gate violation by repository policy.

## Desired outcome

==**Canon mechanically verifies declarative roadmap and status snapshot contracts (`canon roadmap check`) using a single squash-merge-aware freshness rule, integrates them into `canon gate check` and `canon status`, and adds opt-in policy gates for unowned scenarios and dangling ledger references.**==

- Add an optional `roadmap:` section to `canon.yaml` (`path`, `status_path`, `max_status_age_hours`, `require_present`, `status_self_files`) and a new `canon roadmap check [--strict] [--json]` command that validates `spec/roadmap.json` (`schemaVersion: 2`, rejecting manual `status`, verifying unique `id`/`order`, acyclic `dependsOn`, and real ledger subjects/changes).
- Validate `spec/status.json` (`schemaVersion: 3`) in `canon roadmap check` with a single three-condition freshness contract (`commit == HEAD`, ancestor diff limited to `status_self_files`, or squash-merged `HEAD` modifying `status_path` within `[headCommittedAt - max_status_age_hours, headCommittedAt + 5m]`) plus canon subject ledger drift verification, wiring both into `canon gate check` and `canon status` summaries.
- Add opt-in `spec_coverage.disallow_unowned: true` and `spec_coverage.disallow_dangling_references: true` to `.canon/policy.yaml` so repositories can block unowned scenarios (`FailureClass::UncoveredCell`) and unresolved committed ledger references (`FailureClass::MalformedEvidence`, excluding retired scenarios) directly in `canon gate check`.
- Dogfood the contract in this repository by adding a clean public `spec/roadmap.json` (v2), a deterministic generator/checker for `spec/status.json` (v3), and `roadmap:` configuration in `canon.yaml`.

## User flow

1. F1 A repository configures `roadmap:` in `canon.yaml` and commits `spec/roadmap.json` (`schemaVersion: 2`) → `canon roadmap check` validates the roadmap schema, refuses any manual `status` field, verifies unique milestone `id`/`order` and acyclic `dependsOn`, checks `links.canon` and `links.changes` against the canon ledger, and reports `roadmapHealth: ok` (or `invalid`/`missing` with concrete diagnostics).
2. F2 A repository commits `spec/status.json` (`schemaVersion: 3`) alongside `spec/roadmap.json` → `canon roadmap check` validates the status schema, evaluates `statusHealth` (`fresh` | `stale` | `broken` | `missing`) against local git history via the three freshness conditions (including squash-merge commits touching `status_path` within `[headCommittedAt - max_status_age_hours, headCommittedAt + 5m]`), cross-checks `canon.subjects` against the live canon ledger, and surfaces the same results in `canon gate check` and `canon status`.
3. F3 A repository enables `spec_coverage.disallow_unowned: true` and/or `spec_coverage.disallow_dangling_references: true` in `.canon/policy.yaml` → `canon gate check` fails closed on any non-excluded scenario lacking a `subject_id` (`FailureClass::UncoveredCell`) and on any non-retired unresolved reference computed by `crate::references::summarize` (`FailureClass::MalformedEvidence`), while repositories leaving both keys absent or `false` preserve existing behavior byte for byte.
4. F4 A contributor checks this repository with `canon roadmap check` and `canon gate check` → `spec/roadmap.json` (v2) and `spec/status.json` (v3) pass with `roadmapHealth: ok` and `statusHealth: fresh`, and a deterministic status generator script reproduces `spec/status.json` with zero diff.

## Step detail

### F1 `canon.yaml` `roadmap:` config and `spec/roadmap.json` v2 validation (`canon roadmap check`)

Extend `CanonYaml` in `crates/canon-model/src/files/canon_yaml.rs` with additive optional `roadmap: Option<RoadmapSection>` (`#[serde(deny_unknown_fields)]`, `JsonSchema`):
- `path: PathBuf` (default `"spec/roadmap.json"`): repo-relative path to the roadmap JSON document.
- `status_path: Option<PathBuf>` (default `Some("spec/status.json")`): repo-relative path to the status snapshot JSON document; explicit `null` disables status verification while keeping roadmap verification active.
- `max_status_age_hours: u64` (default `48`, minimum `1`): maximum allowed age window in hours for `status.generatedAt` behind `HEAD` committer timestamp (under squash-merge) or wall-clock fallback when git history is unavailable.
- `require_present: bool` (default `false`): when `true`, a missing roadmap file or missing configured `status_path` is a blocking violation; when `false`, missing files report `missing` health without failing unless `--strict` is passed.
- `status_self_files: Vec<String>` (default `["spec/status.json", "spec/STATUS.md", "spec/INDEX.md", "spec/CHANGES.md", "spec/REGISTRY.md"]`): repo-relative file paths considered status-collector outputs for status-only commit freshness.

Config validation: absolute paths, `..` traversal, NUL/newline characters, `max_status_age_hours == 0`, or empty/escaping `status_self_files` entries fail closed with `CONFIG_INVALID`.

Add top-level CLI command `canon roadmap check` (`crates/canon-cli/src/cli/roadmap.rs`, `crates/canon-cli/src/roadmap.rs`, registered in `cli/mod.rs`, `catalog`, and ATIP self-description spec):
- Flags: `--repo <PATH>`, `--strict` (treat `missing` files and status drift as blocking violations even when `require_present: false`), `--json`.
- `spec/roadmap.json` v2 validation rules:
  - Must parse as a JSON object with `schemaVersion == 2`, non-empty `milestones` array, and no unknown top-level keys (only optional `$schema`, `schemaVersion`, `milestones`).
  - Each milestone object forbids any `status` key (`ROADMAP_MANUAL_STATUS_FORBIDDEN`), forbids unknown keys, requires `id` (`^[a-z0-9][a-z0-9-]*$`), non-empty `title`, positive integer `order >= 1`, and non-empty `links` object; optional fields: `target` (`YYYY-MM-DD`, real calendar date), `owner` (slug), `priority` (`"P0" | "P1" | "P2"`), `dependsOn` (non-empty unique array of milestone slugs).
  - Milestone `id` values and `order` values must each be unique within the file (`ROADMAP_DUPLICATE_ID`, `ROADMAP_DUPLICATE_ORDER`).
  - Every slug in `dependsOn` must reference an existing milestone in the same file (`ROADMAP_UNKNOWN_DEPENDENCY`), and the dependency graph must be acyclic via DFS cycle detection (`ROADMAP_DEPENDENCY_CYCLE`, naming the cycle path).
  - `links` object forbids unknown keys and requires at least one key among:
    - `canon`: non-empty unique array of slugs; every id must exist in the repository's live canon subjects (`ROADMAP_UNKNOWN_SUBJECT`).
    - `changes`: non-empty unique array of slugs; every slug must exist in `.canon/changes/<slug>/` or the canon change ledger (`ROADMAP_UNKNOWN_CHANGE`).
    - `specs`: either `"all"` or non-empty unique array of `^[A-Z]+-[0-9]{4}$` strings; `until` (`"draft" | "candidate" | "stable"`) is required when `specs == "all"` and invalid when `specs` is absent.
    - `statements`: non-empty unique array of `^[A-Z][A-Za-z0-9]*(-[A-Za-z0-9]+)*(-?\*)?$` strings.
    - `release`: `{ tagPrefix: string, version: semver }` with no extra keys.
    - `directives`: non-empty unique array of non-empty strings (generic external tracking identifiers, no organization-specific prefix regex hardcoded).
    - `chains`: non-empty unique array of non-empty strings (generic external work-chain identifiers, no organization-specific prefix regex hardcoded).
  - Path containment: resolve `path` and `status_path` inside the canonical repository root; refuse symlinks escaping the repository root as `ROADMAP_INVALID_PATH`.

### F2 `spec/status.json` v3 freshness, ledger drift, and `canon gate check` / `canon status` integration

When `status_path` is configured and exists, `canon roadmap check` validates `spec/status.json`:
- Required top-level fields: `schemaVersion == 3`, `generatedAt` (RFC 3339 UTC timestamp ending in `Z`, parsed with `chrono::DateTime::parse_from_rfc3339`), `commit` (40 lowercase hexadecimal characters `^[0-9a-f]{40}$`), `canon` object (`subjects` array of `{ id, status, scenarios, evidenced, reviewed, divergent, openBlockers, changes }`), and `repository` object (`layers`, `open`). Reject missing/malformed fields or unknown non-`x-` top-level fields with `statusHealth: broken` (`ROADMAP_STATUS_INVALID`).
- Freshness evaluation (`statusHealth: fresh | stale`) using `canon_store::git::GitCall` exclusively (never raw `Command::new("git")`):
  - Resolve `HEAD` SHA (`git rev-parse HEAD`) and `HEAD` committer timestamp (`git show -s --format=%cI HEAD`).
  - Condition 1 (exact match): `status.commit == head_sha` → `fresh`.
  - Condition 2 (status-only ancestor commits): `git merge-base --is-ancestor <status.commit> HEAD` succeeds AND `git -c core.quotePath=false diff --name-only --no-renames -z <status.commit>..HEAD --` returns a non-empty list where EVERY path is in `status_self_files` (or an empty list meaning identical tree) → `fresh`.
  - Condition 3 (squash-merge `HEAD` freshness): `git -c core.quotePath=false diff-tree --no-commit-id --name-status -r --root -z HEAD` shows `status_path` with status `A` or `M` (not `D`) AND `head_committed_at - max_status_age_hours <= generated_at <= head_committed_at + 5 minutes` → `fresh`. (Evaluated directly without requiring `status.commit` to exist in local git history, so garbage-collected pre-squash branch commits still evaluate cleanly.)
  - Otherwise → `stale` (`ROADMAP_STATUS_STALE`, naming `status.commit`, `HEAD`, and reason).
  - Outside a git repository (no `HEAD`), fall back solely to `now - max_status_age_hours <= generated_at <= now + 5 minutes`.
- Ledger drift check: compare `status.canon.subjects` against the live canon ledger's subjects (`latest_subjects` + scenario/evidence/review counts). Report any missing subject, extra subject, mismatched `status`, or mismatched `scenarios`/`evidenced`/`reviewed` count as `ROADMAP_STATUS_DRIFT` (causing `statusHealth: stale` and failing in `--strict` and `canon gate check`).
- `canon roadmap check` JSON output reports `ok`, `roadmapHealth` (`ok | invalid | missing`), `statusHealth` (`fresh | stale | broken | missing | disabled`), `milestones` count, `violations` array (`code`, `path`, `message`), and exits 0 when no blocking violation exists (exit 1 when violations exist).
- `canon gate check` integration (`crates/canon-cli/src/gate.rs`): when `canon.yaml` declares a `roadmap:` section, run the roadmap/status verifier and map any blocking violation to `FailureClass::MalformedEvidence` (schema/cycle/unknown-link/manual-status) or `FailureClass::StaleEvidence` (stale/drifted status) or `FailureClass::UncoveredCell` (missing required files). When `canon.yaml` omits `roadmap:`, `canon gate check` does not read roadmap/status files (zero overhead and full backward compatibility).
- `canon status` integration (`crates/canon-cli/src/status.rs`): when `canon.yaml` declares `roadmap:`, include an additive optional `roadmap` summary field (`roadmapHealth`, `statusHealth`, `milestones`, `violationsCount`) in `StatusReport` (omitted when `roadmap:` is not configured).

### F3 Policy gates for unowned scenarios and dangling ledger references

Extend `SpecCoverage::Active` in `crates/canon-gate/src/policy.rs` and `.canon/policy.yaml` parsing (`parse_spec_coverage` + `policy.schema.json`):
- `disallow_unowned: bool` (default `false`):
  - In `SpecCoverageCheck::run` (`crates/canon-gate/src/spec_coverage.rs`): evaluate active scenarios after `exclude_lanes` filtering; when `disallow_unowned == true` and `scenario.subject_id.is_none()`, emit `Violation::new(FailureClass::UncoveredCell, scenario.scenario_id.as_str(), "spec scenario has no owning subject (`subject_id` is absent); `spec_coverage.disallow_unowned` requires every scenario to belong to a subject")`.
  - Update `spec_coverage_is_active` and the early-return guard in `SpecCoverageCheck::run` so `disallow_unowned: true` or `disallow_dangling_references: true` activates the check even if `require_evidence: false`.
- `disallow_dangling_references: bool` (default `false`):
  - In `crates/canon-cli/src/gate.rs`: when `policy.spec_coverage` has `disallow_dangling_references == true`, load committed sources via `crate::references::Sources::load(repo)` and run `crate::references::summarize` over findings, evidence+audits, latest subjects, and scenario states (reusing the exact same `references` module as `canon status`, excluding retired scenario references).
  - If `Sources::load` fails, fail closed with `FailureClass::MalformedEvidence` (`dangling_references`).
  - If `summary.count > 0`, emit one `Violation::new(FailureClass::MalformedEvidence, ...)` per unresolved category/sample naming the count and first unresolved target ids, so `canon gate check` fails closed with exit 1.

### F4 Self-dogfooding in `monotide-haus/canon`

- Add `roadmap:` section to root `canon.yaml` (`path: spec/roadmap.json`, `status_path: spec/status.json`, `require_present: true`).
- Add `spec/roadmap.json` (`schemaVersion: 2`, zero internal/private identifiers) covering this repository's public milestone history and active milestones (`record-format`, `workflows`, `roadmap`, etc.), with no manual `status` fields, acyclic `dependsOn`, and verified `links.canon` / `links.release`.
- Add a deterministic, zero-external-dependency Python generator/checker `scripts/gen_status.py` (invoked via `python3 scripts/gen_status.py [--check]`) that runs `canon status --json` and `git log -1 --format=%H%n%cI -- . ':!spec/status.json' ':!spec/STATUS.md'` to produce `spec/status.json` (`schemaVersion: 3`) deterministically with zero diff on repeat runs.

## Acceptance

- F1 Scenario: `canon roadmap check --json` exits 0 with `roadmapHealth: "ok"` on a valid `spec/roadmap.json` (v2) with unique `id`/`order`, acyclic `dependsOn`, and real `links.canon`/`links.changes` references.
- F1 Scenario (failure path): `canon roadmap check` fails closed on a manual `status` key (`ROADMAP_MANUAL_STATUS_FORBIDDEN`), duplicate `id`/`order`, unknown or cyclic `dependsOn` (`ROADMAP_DEPENDENCY_CYCLE`), unknown canon subject/change (`ROADMAP_UNKNOWN_SUBJECT`/`ROADMAP_UNKNOWN_CHANGE`), `specs: "all"` without `until`, or missing file under `require_present: true` / `--strict`.
- F2 Scenario: `canon roadmap check` reports `statusHealth: "fresh"` across all three freshness conditions—exact `commit == HEAD`, ancestor commit with only `status_self_files` changed, and a squash-merge `HEAD` commit that modifies `spec/status.json` within `[headCommittedAt - 48h, headCommittedAt + 5m]` even when `status.commit` is an unreachable pre-squash SHA—and `canon gate check` + `canon status` reflect the same healthy state.
- F2 Scenario (failure path): `canon roadmap check` and `canon gate check` fail with `ROADMAP_STATUS_STALE` when a non-status code commit lands after `status.commit` (and `HEAD` does not modify `status_path`) or when `generatedAt` is older than `max_status_age_hours` or more than 5 minutes ahead of `HEAD` committer timestamp, fail with `ROADMAP_STATUS_INVALID` (`statusHealth: "broken"`) on missing `commit`/`generatedAt` or wrong `schemaVersion`, and fail with `ROADMAP_STATUS_DRIFT` when `status.canon.subjects` disagrees with the live canon ledger.
- F3 Scenario: enabling `spec_coverage.disallow_unowned: true` and `spec_coverage.disallow_dangling_references: true` in `.canon/policy.yaml` passes `canon gate check` when every non-excluded scenario belongs to a real subject and all non-retired ledger references resolve.
- F3 Scenario (failure path): with `disallow_unowned: true`, an unowned scenario fails `canon gate check` with `uncovered-cell` even when `spec_coverage.scope` is `[building, verifying]`; with `disallow_dangling_references: true`, a finding referencing a nonexistent `review_id` or `change_id` fails `canon gate check` with `malformed-evidence`, while leaving both flags off preserves prior passing behavior.
- F4 Scenario: running `canon roadmap check --json` and `canon gate check --json` against this repository passes with `roadmapHealth: "ok"`, `statusHealth: "fresh"`, and `clean: true`, and `python3 scripts/gen_status.py --check` confirms zero drift.
- F4 Scenario (failure path): perturbing `spec/status.json` or adding a manual `status` key to `spec/roadmap.json` causes `python3 scripts/gen_status.py --check` and `canon roadmap check` to exit non-zero.

## Questions and assumptions

- Assumption: `canon roadmap check` keeps `links.directives` and `links.chains` as generic non-empty unique string arrays in the public core rather than hardcoding organization-specific ID regexes, preserving full compatibility with v2 roadmap documents while keeping this public repository domain-neutral.
- Assumption: squash-merge freshness (Condition 3) compares `generatedAt` against `HEAD`'s git committer timestamp (`%cI`) rather than wall-clock `now`, so an idle repository with no new commits does not falsely turn `stale` after 48 hours, while any subsequent non-status commit on `HEAD` immediately turns it `stale`.
- Assumption: `disallow_dangling_references` reuses `crates/canon-cli/src/references.rs` (`Sources::load` + `summarize`) rather than moving plan/spec loading into `canon-gate`, avoiding circular crate dependencies while guaranteeing exact parity with `canon status`'s `danglingReferences`.
- Assumption: `canon roadmap check` never contacts the network or external APIs; all freshness and cross-reference checks run hermetically against local git (`canon_store::git::GitCall`) and the local canon ledger.

## Out of scope

- Computing board-level remote pull request states, external ticket/handoff service states, or HTML dashboard rendering inside `canon roadmap check`.
- Automatically mutating or committing `spec/status.json` during `canon gate check` (`canon gate check` remains strictly read-only).
- Hardcoding any private or organization-specific identifier prefixes, repository names, or service URLs in schemas, validators, tests, or `spec/roadmap.json`.

## Materials

- Read: `crates/canon-model/src/files/canon_yaml.rs`, `crates/canon-gate/src/policy.rs`, `crates/canon-gate/src/spec_coverage.rs`, `crates/canon-gate/src/review_gate.rs`, `crates/canon-cli/src/status.rs`, `crates/canon-cli/src/references.rs`, `.canon/policy.yaml`, `canon.yaml`, `.canon/changes/canon-0-59-workflow-gates/brief.md`.

Approved: journey 2026-12-19T13:08:09Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MA76DEWCJCJJB4SA8ERVV6Z9)" (delegated to orchestrator secretariat under policy sha256:042992040c02f1673dbe5ab3c218b1af1413c6be66a0c04ceec1c6199ff4ada2 after review 01MA76DEWCJCJJB4SA8ERVV6Z9) (code tree e8405ff5ff2e905e6031e19ebbeb144aaca386b7) (brief sha256:8bec4567431ad01fa8a1a92b5744ceeefe7cf911e9c8e0f04b413405780c1ae0)
