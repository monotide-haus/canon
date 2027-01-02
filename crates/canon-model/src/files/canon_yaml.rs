//! `canon.yaml`, the repository's canon configuration: [`CanonYaml`] and the type of each of its sixteen sections.
//!
//! Each section is read by its own reader (`specs:` by `canon inventory sync`, `learn:` by the learn store, …), which
//! parses it with the type here; [`CanonYaml`] puts them together as the document the generated
//! `schemas/canon-yaml.schema.json` describes and the command entry gate validates.

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `canon.yaml`. Every section is optional; a key that is none of these is refused.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields, title = "canon configuration (canon.yaml)")]
pub struct CanonYaml {
    /// Where the records live, and how evidence attachments go into git.
    pub storage: Option<StorageSection>,
    /// The repository of a canon server that commands run in this folder work on (0.63).
    pub remote: Option<RemoteSection>,
    /// External plan sources `canon ingest-plans` imports.
    pub plans: Option<PlansSection>,
    /// The spec roots (`.feature` corpora); absent: the one default root.
    pub specs: Option<SpecsSection>,
    /// The sources `canon ingest-records` scans.
    pub artifacts: Option<ArtifactSourceConfig>,
    /// The harnesses the canon skill is installed for.
    pub skills: Option<SkillsSection>,
    /// The language briefs are written and judged in (`en`, `ko`, `ja`, …); absent reads as `en`.
    #[schemars(length(min = 1))]
    pub language: Option<String>,
    /// Whether a staged write promotes in the same run.
    pub write: Option<WriteSection>,
    /// Whether an agent may record a human's approval for them.
    pub approval: Option<ApprovalSection>,
    /// What counts as code for evidence staleness.
    pub code: Option<CodeSection>,
    /// What a feature brief must cite (0.56).
    pub briefs: Option<BriefsSection>,
    /// The learn store and its promotion and demotion policy.
    pub learn: Option<LearnSection>,
    /// The verdict webhook pipeline.
    pub webhook: Option<WebhookSection>,
    /// The no-rollback timer of the webhook pipeline.
    pub no_rollback: Option<NoRollbackSection>,
    /// The workflow definitions, the scale file and the team's evidence patterns (0.58).
    pub workflows: Option<WorkflowsSection>,
    /// Declarative roadmap and repository status snapshot verification (0.60).
    pub roadmap: Option<RoadmapSection>,
    /// Where the items a work can be about are read from.
    pub items: Option<ItemsSection>,
    /// How canon keeps who holds a work.
    pub works: Option<WorksSection>,
    /// Rules for evaluating directive states (e.g. non-implementing works excluded from completion).
    pub directives: Option<DirectivesSection>,
}

/// `directives:` (0.83): policy for evaluating directive states across works.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectivesSection {
    /// Works that never count as implementing a directive (shown in `beside` only).
    #[serde(default)]
    pub non_implementing: NonImplementingWorks,
    /// Optional external directive/part verifier (HTTP URL template with `{ref}` or local command) used by `canon works open` and `canon works describe` to verify referenced directives and numbered parts exist (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifier: Option<String>,
}

/// Criteria identifying non-implementing / triage works that never advance a directive to `in_work` or `needs_verification`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NonImplementingWorks {
    /// Work kinds that never count as implementing (e.g. `["research", "survey"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<String>,
    /// Deliverable performer names that mark a work as non-implementing (e.g. `["triage-bot"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub performers: Vec<String>,
    /// Deliverable rows or `row=performer` pairs that mark a work as non-implementing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliverables: Vec<String>,
}

/// `works:`: how canon keeps who holds a work.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorksSection {
    /// After how many hours without a call from its session a hold is free for another (default `24`, minimum `1`).
    #[serde(default = "default_silent_after_hours")]
    #[schemars(range(min = 1, max = 87600))]
    pub silent_after_hours: u32,
    /// Optional external decision verifier (HTTP URL template with `{ref}` or local command) used by `canon works close` to verify `decision:<ref>` exists (#527).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_verifier: Option<String>,
}

impl Default for WorksSection {
    fn default() -> Self {
        Self {
            silent_after_hours: default_silent_after_hours(),
            decision_verifier: None,
        }
    }
}

/// The default of `works.silent_after_hours`: a day.
pub fn default_silent_after_hours() -> u32 {
    24
}

/// `items:`: the files that hold the items of the repository. Scenarios and the standing subjects are items without
/// being named here.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemsSection {
    #[serde(default)]
    pub sources: Vec<ItemSource>,
}

/// One `items.sources` entry: `headings` or `json`, never both. `ids` belongs to `headings`, the other keys to `json`.
/// A canon older than 0.68 refuses a `canon.yaml` with `built_by`, `scenarios` or `open_while`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemSource {
    /// The first part of its items' ids, `<id>#<item>`.
    #[schemars(pattern(super::workflow::ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// A glob of Markdown files, relative to the repository: a `#` heading that ends in one `{#name}` is an item.
    pub headings: Option<String>,
    /// Where the name of a heading has to be unique; absent: in the whole source, and the item is `<id>#<name>`.
    pub ids: Option<HeadingIds>,
    /// A JSON file, relative to the repository, that holds a list.
    pub json: Option<String>,
    /// The JSON pointer of the list (`/screens`); absent: the document is the list. One part of it may be `*`
    /// (`/screens/*/states`): the list inside every row of the list before the `*`.
    pub list: Option<String>,
    /// The member with an entry's id (default `id`).
    pub item: Option<String>,
    /// The member with an entry's title; absent: the id is the title.
    pub title: Option<String>,
    /// The member that names the entry above: the id of an entry of the same list, or an item as `<source>#<item>`. Not
    /// with a `*` in `list`.
    pub parent: Option<String>,
    /// The members that hold retired ids, on a row of the list before the `*` or at the top of the file: a list of ids, a
    /// list of entries with the member `item` names, or an object by id.
    pub retired: Option<MemberNames>,
    /// `scenarios`, the one value: an entry is built by the evidence of the scenarios below it, and by nothing else.
    pub built_by: Option<String>,
    /// The member of an entry that lists the ids of its scenarios.
    pub scenarios: Option<String>,
    /// The member of an entry that says what is still missing: while it holds something, the entry is not built.
    pub open_while: Option<String>,
}

/// `items.sources[].ids`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HeadingIds {
    /// The name has to be unique in its file, and the item is `<id>#<path>/<name>`.
    File,
}

/// One name of a member, or a list of names.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum MemberNames {
    One(String),
    Several(Vec<String>),
}

impl MemberNames {
    pub fn as_slice(&self) -> &[String] {
        match self {
            MemberNames::One(name) => std::slice::from_ref(name),
            MemberNames::Several(names) => names,
        }
    }
}

/// `roadmap:` (0.60): verification of the declarative roadmap (`spec/roadmap.json`) and of the status snapshot `status_path` names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoadmapSection {
    /// Repository-relative path to the roadmap JSON document (default `spec/roadmap.json`).
    #[serde(default = "default_roadmap_path")]
    pub path: PathBuf,
    /// Repository-relative path to a status snapshot JSON document to verify (default `null`: none is verified, 0.61.3).
    /// A repository that tracks one names it here, for example `spec/status.json`.
    #[serde(default)]
    pub status_path: Option<PathBuf>,
    /// Maximum allowed age window in hours for `status.generatedAt` (default `48`, minimum `1`).
    #[serde(default = "default_max_status_age_hours")]
    #[schemars(range(min = 1))]
    pub max_status_age_hours: u64,
    /// When `true`, missing roadmap or configured status files fail closed. When `false`, `gate check` passes over a missing file, and `roadmap check` fails on a missing roadmap file but not on a missing status file, unless `--strict`.
    #[serde(default)]
    pub require_present: bool,
    /// Repository-relative paths considered status-collector outputs for status-only commit freshness.
    #[serde(default = "default_status_self_files")]
    pub status_self_files: Vec<String>,
    /// `require`: `works open` on items of this repository asks which milestone of the roadmap the work belongs to, and takes a
    /// reason with `--off-roadmap` when none applies (0.68). Absent: nothing is asked.
    #[serde(default)]
    pub works: Option<RoadmapWorks>,
    /// When `true`, milestones in the roadmap must declare an owner (0.76).
    #[serde(default)]
    pub require_owner: bool,
    /// When `true`, milestones in the roadmap must declare a target date (0.76).
    #[serde(default)]
    pub require_target: bool,
    /// Hours after which an unanswered `ask` on a work is reported as stale (0.76).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_ask_hours: Option<u64>,
}

/// `roadmap.works`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoadmapWorks {
    Require,
}

impl Default for RoadmapSection {
    fn default() -> Self {
        Self {
            path: default_roadmap_path(),
            status_path: None,
            max_status_age_hours: default_max_status_age_hours(),
            require_present: false,
            status_self_files: default_status_self_files(),
            works: None,
            require_owner: false,
            require_target: false,
            stale_ask_hours: None,
        }
    }
}

/// Default roadmap document path (`spec/roadmap.json`).
pub fn default_roadmap_path() -> PathBuf {
    PathBuf::from("spec/roadmap.json")
}

/// Default maximum age window in hours (`48`).
pub fn default_max_status_age_hours() -> u64 {
    48
}

/// Default status-collector output paths that keep status-only commits fresh.
pub fn default_status_self_files() -> Vec<String> {
    vec![
        "spec/status.json".to_string(),
        "spec/STATUS.md".to_string(),
        "spec/INDEX.md".to_string(),
        "spec/CHANGES.md".to_string(),
        "spec/REGISTRY.md".to_string(),
    ]
}

/// `workflows:` (0.58): where the workflow definitions live, whether every record must name its workflow and step,
/// the evidence patterns of the kinds the repository declares, the scale file, and path-triggered mandatory workflows.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowsSection {
    /// The directory of the definitions, relative to the repository: `<root>/<workflow-id>/<version>.yaml`.
    pub root: Option<PathBuf>,
    /// `true`: every tagged command (`evidence add`, `reviews brief|scenario|change`, `findings create|close`) needs
    /// `--workflow` and `--step`. Default false.
    pub required: Option<bool>,
    /// One regular expression per evidence kind the repository declares (`ticket: "^[A-Z]+-[0-9]+$"`).
    #[serde(default)]
    pub patterns: BTreeMap<String, String>,
    /// The scale file (`scale/1`), relative to the repository and outside `root`.
    pub scale: Option<PathBuf>,
    /// Path-triggered mandatory workflows (0.59): when a diff or brief `touches:` matches `paths` (and not
    /// `exclude_paths`), every workflow in `require_workflows` must run with all steps selected unless waived.
    #[serde(default)]
    pub triggers: Vec<WorkflowTrigger>,
    /// Optional RFC 3339 cutoff timestamp for `canon works close` workflow-started enforcement (0.77.1).
    /// When `workflows.required: true`, qualifying works (`build` and `documentation` targeting `design#`)
    /// opened at or after `works_since` are refused if no workflow has started; works opened before
    /// `works_since` close while recording `workflow_unstarted: true` and emitting a `WORKFLOW_REQUIRED` warning.
    /// When omitted, all qualifying works are enforced immediately.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works_since: Option<chrono::DateTime<chrono::Utc>>,
    /// Optional per-workflow minimum semver floor for newly started workflows (0.77.1).
    /// Maps `<workflow-id>` to `<semver>` (e.g. `owner-pelago: "2.2.3"`). A change that already has at
    /// least one non-retire `workflow_event` under an older version finishes on that version; a change
    /// with no prior event under that version is refused when starting below the floor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub min_versions: BTreeMap<String, String>,
    /// Optional surface/profile stage gates enforced on `canon works open`, `claim`, `hand`, `take-over`, and `check-dispatch` (0.81).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub work_stages: BTreeMap<String, WorkStageProfile>,
    /// When `true` (or when `work_stages` contains any surface-keyed profile), `canon works open` requires `--surface` on every work including `fix` (0.81).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_surface: Option<bool>,
    /// When `true`, `canon works open` refuses opening a second open work targeting the same `directive:<id>` item (numbered parts `41/1`, `41/2` remain distinct), and `canon works check-dispatch --directive <id>` denies conflicting open works (0.82). Standing-principle citations passed only via `--directive <id>` remain advisory-only.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unique_directive_work: bool,
    /// When `true`, `canon works open` and `canon works describe` refuse assigning more than one distinct non-review performer across `--deliver` rows or multi-actor values (single-assignee enforcement) (0.82).
    #[serde(default, skip_serializing_if = "is_false")]
    pub single_assignee: bool,
    /// Optional external approval verifier (HTTP URL template with `{ref}` or local command) used by `canon workflows waive`, `canon gate check`, and `canon works hand` when verifying external approval references (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_verifier: Option<String>,
}

/// Work-order authorization rule under `workflows.work_stages.<profile>.require_work_order` or `stages[].require_work_order` (0.85).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkOrderRule {
    /// Optional regular expression patterns matching allowed `--commissioned-by <actor>` values (anchored full-string match). Empty accepts any non-empty commissioner subject to `forbid_self_commission`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_commissioners: Vec<String>,
    /// When `true`, `--commissioned-by` must not match the opener, any stage owner / non-review performer on open/describe, or the target receiver on hand-over.
    #[serde(default, skip_serializing_if = "is_false")]
    pub forbid_self_commission: bool,
    /// When `true`, `--order-ref <text>` is required alongside `--commissioned-by`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_ref: bool,
    /// Optional repository-relative path to a self-contained Draft 2020-12 JSON Schema required on `--order-ref <path>` when the reference points to a JSON document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_schema: Option<String>,
}

/// One profile under `workflows.work_stages.<profile>` (0.81).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkStageProfile {
    /// Ordered stages required when this profile applies.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<WorkStageRule>,
    /// Work kinds that automatically activate this profile (e.g. `["research"]`, `["experiment"]`, `["proof"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_kinds: Vec<crate::work_event::WorkKind>,
    /// Repositories (`<owner>/<name>`) whose works `work_kinds` activates this profile for (0.85.10): a work that names one of them with `--for-repository`. Empty: every work of the kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(inner(length(min = 3)))]
    pub for_repositories: Vec<String>,
    /// Required `--intake <key>=<value>` keys enforced when this profile activates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_fields: Vec<String>,
    /// Require `--prior-art-receipt <path>` pointing to a readable JSON object file when this profile activates.
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_prior_art_receipt: bool,
    /// Optional repository-relative path to a self-contained Draft 2020-12 JSON Schema required on `canon works open --prior-art-receipt <path>` for works matching this profile (0.84).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_prior_art_receipt_schema: Option<String>,
    /// Require `--intake requester=<actor>` and `--intake order=<ref>` when this profile activates.
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_order: bool,
    /// Optional regular expressions matching allowed `--intake requester=<actor>` values (anchored full-string match).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_requesters: Vec<String>,
    /// Optional repository-relative path to a self-contained Draft 2020-12 JSON Schema required on `canon works close --receipt <path>` for works matching this profile (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_close_receipt_schema: Option<String>,
    /// Optional work-order authorization gate requiring `--commissioned-by` (and optionally `--order-ref`) on `canon works open` and `canon works describe` (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_work_order: Option<WorkOrderRule>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One actor-scoped receipt schema rule under `workflows.work_stages.<profile>.stages[].require_receipt_schema_by_actor` (0.84).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActorReceiptSchemaRule {
    /// Regular expression matching actor ids for which `schema` applies (anchored full-string match).
    #[schemars(length(min = 1))]
    pub actor: String,
    /// Repository-relative path to a self-contained Draft 2020-12 JSON Schema.
    #[schemars(length(min = 1))]
    pub schema: String,
    /// Further schema paths with which a matching actor may hold the stage (claim it, pass `canon works check-dispatch`, and hand the work on). The actor seals none of them: a receipt given to `canon works hand` for it still satisfies `schema`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(inner(length(min = 1)))]
    pub hold_schemas: Vec<String>,
}

/// One stage rule inside `workflows.work_stages.<profile>.stages` (0.81).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkStageRule {
    /// Stage identifier (kebab-case, unique within the profile).
    #[schemars(pattern(super::workflow::ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// Optional workflow reference (`<id>@<version>` or `<id>`) whose `roles.<role>` rules apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// Optional workflow role name required for this stage's owner/handler.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Optional regular expression patterns matching allowed actor ids for this stage (anchored full-string match).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_actors: Vec<String>,
    /// When `true`, `--intake requester=<actor>` must not match this stage's assigned owner or actor/role rule (prevents self-ordering).
    #[serde(default, skip_serializing_if = "is_false")]
    pub disallow_requester: bool,
    /// Optional repository-relative path to a self-contained Draft 2020-12 JSON Schema required on `canon works hand --stage <id> --receipt <path>` and checked by `canon works check-dispatch` (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_receipt_schema: Option<String>,
    /// Optional actor-scoped Draft 2020-12 JSON Schemas required when handing to, claiming, taking over, or dispatching this stage for a matching actor (0.84).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub require_receipt_schema_by_actor: Vec<ActorReceiptSchemaRule>,
    /// Optional maximum number of internal hand-over rounds into this stage since the last human answer (`works ask` + `works settle`) or advance to a later stage (0.82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u32>,
    /// Optional work-order authorization gate requiring `--commissioned-by` (and optionally `--order-ref`) when handing over into this stage (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_work_order: Option<WorkOrderRule>,
    /// Optional external approval verifier (HTTP URL template with `{ref}` or local command) that verifies an approval reference (`approval_ref`, `approvalRef`, or `ticket`) inside the stage hand-over receipt JSON (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_verifier: Option<String>,
}

/// One path-triggered mandatory workflow rule under `workflows.triggers` (0.59).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowTrigger {
    /// Kebab-case trigger id, unique across `workflows.triggers`.
    #[schemars(pattern(super::workflow::ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// Non-empty list of repository-relative path globs that activate this trigger.
    #[schemars(length(min = 1))]
    pub paths: Vec<String>,
    /// Optional repository-relative path globs excluded from matching.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_paths: Vec<String>,
    /// Non-empty list of locked workflow refs (`<id>@<version>`) required when triggered.
    #[schemars(length(min = 1))]
    pub require_workflows: Vec<super::workflow::WorkflowRef>,
    /// Workflow role names allowed to waive this trigger via `canon workflows waive`; empty means unwaivable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waive_roles: Vec<String>,
    /// The reasons a waiver of this trigger stands on, each named once: `canon workflows waive` asks for one of them as
    /// `--waive-reason`; empty asks for none (0.70).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(inner(pattern(super::workflow::ID_PATTERN), length(min = 1, max = 60)))]
    pub waive_reasons: Vec<String>,
    /// When `true`, waiving this trigger via `canon workflows waive` requires `--approval-ref <ref>`, verified against `workflows.approval_verifier` (or `CANON_APPROVAL_VERIFIER`) when configured (0.85).
    #[serde(default, skip_serializing_if = "is_false")]
    pub require_approval_ref: bool,
}

/// `storage:`. Parsed by hand (`canon_store::storage::StorageConfig::from_yaml`); this is its shape.
#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct StorageSection {
    pub mode: Option<StorageMode>,
    pub attachments: Option<StorageAttachments>,
}

/// `storage.mode`.
#[derive(Debug, Clone, Copy, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StorageMode {
    Local,
}

/// `storage.attachments`.
#[derive(Debug, Clone, Copy, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StorageAttachments {
    Git,
    Lfs,
}

/// `remote:` (0.63): a pointer and nothing else; the settings live on the server. Parsed by the client by hand; this is its shape.
#[derive(Debug, Clone, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct RemoteSection {
    /// The canon server, an http(s) URL.
    #[schemars(pattern(r"^\s*https?://[^/\s]"))]
    pub url: String,
    /// The repository on that server, `<owner>/<name>`.
    #[schemars(pattern(r"^\s*[A-Za-z0-9_-][A-Za-z0-9._-]*/[A-Za-z0-9_-][A-Za-z0-9._-]*\s*$"))]
    pub repository: String,
}

/// `plans:`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlansSection {
    #[serde(default)]
    pub sources: Vec<PlanSourceEntry>,
}

/// One `plans.sources` entry: a plan dialect and the directory it reads.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSourceEntry {
    pub dialect: String,
    pub root: PathBuf,
}

/// `specs:`, strict once present; an absent key is the single default root.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecsSection {
    #[serde(default)]
    pub roots: Vec<SpecRootEntry>,
}

/// One spec root.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecRootEntry {
    /// Required, no default: an entry missing `id` fails the whole `specs:` parse (no `ProjectId` is ever synthesized
    /// from a checkout path).
    pub id: String,
    #[serde(default)]
    pub root: Option<String>,
    /// Where this root lived before `canon migrate` moved it (0.17 D6), newest last; read only by review pinning.
    #[serde(default)]
    pub former_roots: Vec<String>,
}

/// `artifacts:`: where `canon ingest-records` finds verdict sources. Every field defaults off: an unconfigured source
/// is never scanned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ArtifactSourceConfig {
    /// Root of a Hive-partitioned ledger tree (`kind=<kind>/[area=<area>/]*.json`, S4 design D1).
    #[serde(default)]
    pub ledger_root: Option<PathBuf>,
    /// Root of a Hive-partitioned divergence tree (`lane=<l>/area=<a>/surface=<s>/*.jsonl`, S4 design D2).
    #[serde(default)]
    pub divergences_root: Option<PathBuf>,
    /// The native verdict records-source adapters (`review`/`divergence-native`, design D7) over canon's own records.
    /// Exclusive with `ledger_root`/`divergences_root`: the two families' verdict rows differ, so the same evidence
    /// would be counted twice; `canon ingest-records` refuses a config that sets both.
    #[serde(default)]
    pub native_records: bool,
}

/// `skills:`, strict once present (0.17 D5).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SkillsSection {
    /// Any of `claude`, `codex`, `omp`, `pi`; `[]` for none.
    pub providers: Vec<String>,
}

/// `write:`, strict once present.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteSection {
    #[serde(default)]
    pub promote: Option<PromoteMode>,
}

/// `write.promote`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PromoteMode {
    /// Staged writes promote themselves.
    Auto,
    /// Staged writes wait for `canon gate promote` (the default).
    Manual,
}

impl PromoteMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }
}

/// `approval:`, strict once present.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalSection {
    /// `allow` (the default) or `deny`: whether an agent may record a human's approval with `--relayed-via`.
    #[serde(default)]
    pub relay: Option<RelayMode>,
}

/// `approval.relay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RelayMode {
    Allow,
    Deny,
}

/// `code:`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeSection {
    /// Globs of what is not code (default `docs/**` and `*.md`).
    pub exclude: Option<Vec<String>>,
}

/// `briefs:`. Parsed by hand (`canon-cli`'s `brief_refs`, which also reads the files it names); this is its shape.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct BriefsSection {
    pub require_refs: Option<RequireRefsSection>,
}

/// `briefs.require_refs`.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct RequireRefsSection {
    /// A feature brief links the design: globs of the design files, and whether the link needs an anchor.
    pub design: Option<DesignRefs>,
    /// A feature brief names its modules as the module map spells them.
    pub modules: Option<ModuleRefs>,
    /// A feature brief declares its imports; a bare `imports:` is `required: true`.
    pub imports: Option<ImportRefs>,
    /// Conditional reference and section requirements activated by a feature brief's `touches:` frontmatter (0.59).
    pub conditional: Option<Vec<ConditionalRefsRule>>,
}

/// `briefs.require_refs.conditional[]` (0.59).
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ConditionalRefsRule {
    /// Kebab-case rule id, unique across `conditional`.
    #[schemars(pattern(super::workflow::ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// Non-empty list of repository-relative path globs matched against frontmatter `touches:`.
    #[schemars(length(min = 1))]
    pub when_touches: Vec<String>,
    /// Optional design file citation requirement, same contract as top-level `briefs.require_refs.design`.
    pub design: Option<DesignRefs>,
    /// Optional list of brief heading titles (case-insensitive) that must exist and contain non-empty body text.
    pub required_sections: Option<Vec<String>>,
}

/// `briefs.require_refs.design`.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DesignRefs {
    #[schemars(length(min = 1))]
    pub paths: Vec<String>,
    pub anchor: Option<bool>,
    /// Makes every citation of these files carry a commit of the remote default branch, `path@commit#anchor` (0.62).
    pub pin: Option<DesignPin>,
}

/// `briefs.require_refs.design.pin`.
#[derive(Debug, JsonSchema)]
pub enum DesignPin {
    #[serde(rename = "default-branch")]
    DefaultBranch,
}

/// `briefs.require_refs.modules`.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ModuleRefs {
    /// `<file>#<anchor>` of the module map.
    #[schemars(pattern(r"^[^#]*[^#\s][^#]*#\s*\S"))]
    pub map: String,
}

/// `briefs.require_refs.imports`.
#[derive(Debug, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct ImportRefs {
    pub required: Option<bool>,
}

/// `learn:`. The learn readers read only the keys they know; the schema closes the section.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct LearnSection {
    /// The operator-local directory of the learn stores (default `.canon/learn`).
    #[serde(default)]
    pub root: Option<PathBuf>,
    /// Roles this repo registers beyond the built-in ones, as kebab slugs.
    #[serde(default)]
    pub roles: Vec<String>,
    /// `promotion.<role>`: how a role's strategies are promoted (S7 design D3).
    #[serde(default)]
    pub promotion: BTreeMap<String, PromotionRoleSection>,
    /// How a demoted strategy's git-tier file is handled (S7 design D4).
    #[serde(default)]
    pub demotion: DemotionSection,
}

/// `learn.promotion.<role>`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct PromotionRoleSection {
    pub mode: PromotionMode,
    /// The occurrence gate's minimum sample count (default 5); ignored for `crn`.
    #[schemars(range(min = 1))]
    pub n_min: Option<u32>,
    /// The occurrence gate's window in days (default 30).
    #[schemars(range(min = 1))]
    pub window_days: Option<i64>,
}

/// `learn.promotion.<role>.mode`: `crn` for roles whose domain supports deterministic CRN replay, `occurrence` for
/// every other role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PromotionMode {
    Crn,
    Occurrence,
}

/// `learn.demotion`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct DemotionSection {
    #[serde(default)]
    pub hard_delete: bool,
    #[serde(default)]
    pub strategies_root: Option<PathBuf>,
}

/// `webhook:`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct WebhookSection {
    /// Off by default: a repo without a public endpoint is unaffected.
    #[serde(default)]
    pub enabled: bool,
}

/// `no_rollback:`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct NoRollbackSection {
    /// Hours after a merge with no revert before the no-rollback factor holds.
    #[serde(default)]
    #[schemars(range(min = 1))]
    pub window_hours: Option<i64>,
}
