//! The two definition formats of workflows (0.58 `canon-0-58-workflow-step`): `workflow/1`, one file per version of a
//! workflow under `canon.yaml`'s `workflows.root` (`<root>/<id>/<version>.yaml`), and `scale/1`, the one file of scale
//! levels `workflows.scale` names.
//!
//! The types here are what `canon workflows check` parses a definition with, and the committed
//! `schemas/workflow.schema.json` and `schemas/scale.schema.json` (and `canon schema workflow|scale --json`) are
//! generated from them. The schema checks the shape of one file; what needs more than one file or more than one field
//! (an id that matches its path, a `next` that names a step, reachability, composition through `extends`) is
//! `canon workflows check`'s, which reports each problem with its file and JSON Pointer.
//!
//! A step entry is one type for the three things an entry can be: a step (every field it needs, checked by
//! `canon workflows check`), an `override: true` entry of a workflow that `extends` another (only the fields it
//! replaces), and a `remove: true` entry (the id alone).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A workflow or step id: kebab-case, starting with a letter.
pub const ID_PATTERN: &str = "^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$";

/// The longest workflow or step id.
pub const ID_MAX_LENGTH: usize = 60;

/// A semantic version (semver 2.0.0), the version of a workflow or a scale file and the name of its file.
pub const VERSION_PATTERN: &str = r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\+[0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*)?$";

/// `<workflow-id>@<version>`: how a record, an `extends`, a `handsTo` and a scale level name one version of a
/// workflow.
pub const REF_PATTERN: &str = r"^[a-z][a-z0-9]*(?:-[a-z0-9]+)*@(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\+[0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*)?$";

/// The evidence kinds canon knows; any other kind takes its pattern from `canon.yaml` `workflows.patterns.<kind>`.
pub const BUILT_IN_EVIDENCE_KINDS: [&str; 5] = ["path", "command", "review", "record", "artifact"];

/// The `schema` value of a workflow file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WorkflowFormat {
    #[serde(rename = "workflow/1")]
    V1,
}

/// The `schema` value of a scale file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ScaleFormat {
    #[serde(rename = "scale/1")]
    V1,
}

/// One version of a workflow (`workflow/1`): `<workflows.root>/<id>/<version>.yaml`. A published version never changes:
/// `canon workflows lock` records the digest of its bytes, and a change is a new version file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schemars(title = "canon workflow definition (workflow/1)")]
pub struct WorkflowFile {
    /// Always `workflow/1`.
    pub schema: WorkflowFormat,
    /// Kebab-case, at most 60 characters, equal to the directory name.
    #[schemars(pattern(ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// Semver, equal to the file name without `.yaml`.
    #[schemars(pattern(VERSION_PATTERN))]
    pub version: String,
    /// The workflow's name for people.
    #[schemars(length(min = 1))]
    pub title: String,
    /// The one workflow this one builds on (`<id>@<version>`): its effective steps are the parent's, then this
    /// file's entries applied in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(REF_PATTERN))]
    pub extends: Option<String>,
    /// Free key/value pairs (`scope: house`, `role: canon-owner`) canon stores and a scale level selects by; canon
    /// gives them no meaning.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// Who may write each workflow role, by role name: a `done` or `verify` that names the role must fit its rule. With `extends`, the rules of every version of the chain hold together.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<String, WriterRule>,
    /// Groups of workflow roles: no actor or session may hold two roles of a group in one change. With `extends`, the groups of every version of the chain add up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub separate: Vec<RoleGroup>,
    /// The steps in canonical order, never sorted. In a workflow with `extends`, the entries that add, override or
    /// remove steps of the parent.
    pub steps: Vec<StepEntry>,
}

/// Policy for recording a workflow step retroactively (out-of-order after downstream steps or change evidence).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RetroactivePolicy {
    /// Record retroactively with a warning and queue an independent follow-up verification.
    #[default]
    FollowUp,
    /// Require `--retroactive --rationale <why>` and independent verification before the step settles cleanly.
    RequireApproval,
    /// Refuse retroactive recording of this step.
    Disallow,
}

impl RetroactivePolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            RetroactivePolicy::FollowUp => "follow-up",
            RetroactivePolicy::RequireApproval => "require-approval",
            RetroactivePolicy::Disallow => "disallow",
        }
    }
}

/// One entry of `steps`: a step, or (in a workflow with `extends`) an override or a removal of a parent's step.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct StepEntry {
    /// Kebab-case, unique in the workflow.
    #[schemars(pattern(ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// Required on a step; optional on an override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub title: Option<String>,
    /// What the step reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<String>>,
    /// What the step produces; `handsTo` names one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Vec<String>>,
    /// When the step counts as done, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_when: Option<Vec<String>>,
    /// What `canon workflows done` takes as the step's evidence. Required on a step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceSpec>,
    /// Whether `canon workflows skip` may skip the step (default false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skippable: Option<bool>,
    /// When the step is not needed: once another step was done in its place, or by what an earlier step's receipts say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_needed_when: Option<NotNeededWhen>,
    /// Steps that must be done, skipped or not selected first. Default: the previous step in the array (none for the
    /// first); a workflow with `extends` states it on every step it adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Vec<String>>,
    /// The steps that follow; empty only on a terminal step. A step may point back to an earlier step (a revise
    /// loop), never to itself. Required on a step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Vec<String>>,
    /// The workflow role (one name or a list) that does the step: the `--workflow-role` of `canon workflows done` must name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RoleNames>,
    /// The independent verification the step needs before it counts as done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<VerifySpec>,
    /// Policy when this step is recorded retroactively (after a downstream step or change evidence already exists). Default: `follow-up` (0.85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retroactive: Option<RetroactivePolicy>,
    /// The steps of other workflows this step hands an output to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hands_to: Option<Vec<HandsTo>>,
    /// In a workflow with `extends`: replace the fields this entry names on the parent's step of this id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "override")]
    pub override_: Option<bool>,
    /// In a workflow with `extends`: drop the parent's step of this id (only a skippable one) with its edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remove: Option<bool>,
    /// In a workflow with `extends`: insert the new step after this step of the parent (default: after the last).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(ID_PATTERN))]
    pub after: Option<String>,
    /// In a workflow with `extends`: insert the new step before this step of the parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(ID_PATTERN))]
    pub before: Option<String>,
}

/// When a step is not needed. With `step` alone, once that step is done, unless a step that names it was recorded done
/// first. With `key` and `equals` too, once that step is done and every artifact of its `done` and verifications holds
/// `equals` under `key`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NotNeededWhen {
    /// Another step of the workflow, one without a `notNeededWhen` of its own.
    #[schemars(pattern(ID_PATTERN), length(min = 1, max = 60))]
    pub step: String,
    /// A dot-separated or JSON Pointer key the named step's `requiredKeys` holds. Given with `equals`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub key: Option<String>,
    /// The value, as a string, that every receipt holds under `key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
}

/// What a step's evidence is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EvidenceSpec {
    /// Whether `canon workflows done` (or `verify`) needs `--evidence` for the step.
    pub required: bool,
    /// `path`, `command`, `review`, `record`, `artifact`, or a kind `canon.yaml` `workflows.patterns` declares (`ticket`, …).
    #[schemars(pattern("^[a-z][a-z0-9-]*$"))]
    pub kind: String,
    /// What the evidence is, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Dot-separated or JSON Pointer keys that must exist and be non-empty in a JSON/YAML artifact (`kind: artifact` only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_keys: Vec<String>,
    /// The path, relative to the repository root, of a JSON Schema (draft 2020-12, in JSON, referring only to itself)
    /// the artifact must match (`kind: artifact` only). `canon workflows lock` locks its bytes with the version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub schema: Option<String>,
}

/// One workflow role name, or a non-empty list of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RoleNames {
    One(#[schemars(length(min = 1))] String),
    Many(#[schemars(length(min = 1))] Vec<RoleName>),
}

/// One workflow role name in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct RoleName(#[schemars(length(min = 1))] pub String);

impl RoleNames {
    /// The names, in the order the file gives them.
    pub fn names(&self) -> Vec<&str> {
        match self {
            RoleNames::One(name) => vec![name.as_str()],
            RoleNames::Many(names) => names.iter().map(|name| name.0.as_str()).collect(),
        }
    }
}

/// Who may write a workflow role: a writer fits every key given, and any one value of a key. At least one key is given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WriterRule {
    /// The canon roles (`--as`, `CANON_ROLE`) a writer may declare: `planner`, `implementer`, `reviewer`, `orchestrator`.
    #[serde(default, rename = "as", skip_serializing_if = "Option::is_none")]
    pub canon_role: Option<WriterValues>,
    /// Regular expressions, each matched against the whole actor id (`--actor`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<WriterValues>,
}

/// One value of a writer rule, or a non-empty list of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WriterValues {
    One(#[schemars(length(min = 1))] String),
    Many(#[schemars(length(min = 1))] Vec<WriterValue>),
}

/// One value of a writer rule in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct WriterValue(#[schemars(length(min = 1))] pub String);

/// Two or more workflow roles kept apart in a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct RoleGroup(#[schemars(length(min = 2))] pub Vec<RoleName>);

/// How multiple roles in `verify.role` settle a step (0.59).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VerifyMode {
    /// Any single role in `verify.role` settles the step (default).
    #[default]
    Any,
    /// Every role in `verify.role` must record a passing verification from distinct sessions.
    All,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
fn is_default_verify_mode(mode: &VerifyMode) -> bool {
    *mode == VerifyMode::Any
}

/// A step's independent verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct VerifySpec {
    /// The workflow role (one name or a list) that verifies: the `--workflow-role` of `canon workflows verify` must name it.
    pub role: RoleNames,
    /// Whether the verification must come from another session and actor than the step's `done` (default true).
    #[serde(default = "independent_default")]
    pub independent: bool,
    /// Whether any single role (`any`, default) or every role (`all`) in `role` must record a passing verification.
    #[serde(default, skip_serializing_if = "is_default_verify_mode")]
    pub mode: VerifyMode,
    /// Optional evidence specification checked on `canon workflows verify` (`--evidence`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceSpec>,
}

fn independent_default() -> bool {
    true
}

/// One output a step hands to a step of another workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HandsTo {
    /// The receiving workflow version, `<id>@<version>`.
    #[schemars(pattern(REF_PATTERN))]
    pub workflow: String,
    /// The receiving step.
    #[schemars(pattern(ID_PATTERN))]
    pub step: String,
    /// One of this step's `outputs`.
    #[schemars(length(min = 1))]
    pub output: String,
}

/// The scale levels of a repository (`scale/1`): the file `canon.yaml` `workflows.scale` names. A new version is a new
/// file and a new `workflows.scale` value; `canon workflows lock` locks it like a workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[schemars(title = "canon scale levels (scale/1)")]
pub struct ScaleFile {
    /// Always `scale/1`.
    pub schema: ScaleFormat,
    /// Semver; a `judge` event records it.
    #[schemars(pattern(VERSION_PATTERN))]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// From lightest to heaviest.
    #[schemars(length(min = 1))]
    pub levels: Vec<ScaleLevel>,
}

/// One scale level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScaleLevel {
    #[schemars(pattern(ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    /// The level's name for people (`Quick`, `Standard`, `Full`).
    #[schemars(length(min = 1))]
    pub title: String,
    /// The questions whose answers force at least this level: any one met forces it.
    #[serde(default)]
    pub criteria: Vec<Criterion>,
    /// The workflows every change at this level follows (`<id>@<version>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub always: Vec<WorkflowRef>,
    /// The steps this level requires of every workflow the change follows: `all` (the default), or a list of step ids
    /// and `{labels: {…}}` selectors (every step of a workflow whose labels hold all the pairs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<StepSelection>,
}

/// `<id>@<version>` in a scale level's `always`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct WorkflowRef(#[schemars(pattern(REF_PATTERN))] pub String);

/// What a level selects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum StepSelection {
    /// `all`.
    All(AllSteps),
    /// Step ids and label selectors.
    Some(Vec<StepSelector>),
}

/// The word `all`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AllSteps {
    All,
}

/// One entry of a level's step list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum StepSelector {
    /// A step id, in whichever followed workflow has it.
    Step(#[schemars(pattern(ID_PATTERN))] String),
    /// Every step of a followed workflow whose labels hold all these pairs.
    Labels(LabelSelector),
}

/// `{labels: {key: value, …}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LabelSelector {
    #[schemars(length(min = 1))]
    pub labels: BTreeMap<String, String>,
}

/// One question of a level. Exactly one of `yes`, `no` and `atLeast` is set: `yes: true` (a yes answer forces the
/// level), `no: true` (a no answer forces it) or `atLeast: <n>` (a number at least `n` forces it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Criterion {
    #[schemars(pattern(ID_PATTERN), length(min = 1, max = 60))]
    pub id: String,
    #[schemars(length(min = 1))]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yes: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least: Option<f64>,
}

/// The kind of answer a criterion takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerType {
    YesNo,
    Number,
}

impl AnswerType {
    pub fn as_str(self) -> &'static str {
        match self {
            AnswerType::YesNo => "yes/no",
            AnswerType::Number => "number",
        }
    }
}

impl Criterion {
    /// The answer type, `None` when the criterion sets none or more than one threshold (`canon workflows check`
    /// reports it).
    pub fn answer_type(&self) -> Option<AnswerType> {
        match (self.yes, self.no, self.at_least) {
            (Some(true), None, None) | (None, Some(true), None) => Some(AnswerType::YesNo),
            (None, None, Some(_)) => Some(AnswerType::Number),
            _ => None,
        }
    }

    /// Whether `answer` (`yes`, `no` or a number) meets the threshold.
    pub fn is_met_by(&self, answer: &str) -> bool {
        match (self.yes, self.no, self.at_least) {
            (Some(true), _, _) => answer == "yes",
            (_, Some(true), _) => answer == "no",
            (_, _, Some(threshold)) => answer.parse::<f64>().is_ok_and(|n| n >= threshold),
            _ => false,
        }
    }
}
