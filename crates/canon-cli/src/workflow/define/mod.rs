//! The definitions of a repository's workflows, as `canon workflows check` reads them (0.58).
//!
//! [`Definitions::load`] reads, from the repository's working tree only: `canon.yaml` `workflows:` ([`Config`]), every
//! `<root>/<id>/<version>.yaml` (`workflow/1`), the scale file `workflows.scale` names (`scale/1`), and
//! `.canon/workflows.lock`. It never fails on a definition: everything wrong with one is a [`Problem`] with its file and
//! JSON Pointer, and a version with a problem of its own (or of a workflow it extends) is `broken`, so no command can
//! record against it. One thing is only reported for a version locked as it stands: separate branches that each hold a
//! required step, a [`Definitions::warnings`] entry that refuses nothing.
//!
//! # Composition
//! A workflow with `extends: <id>@<version>` starts from its parent's effective steps and applies its own entries in
//! order: a new id is inserted (after the last step, or at `after`/`before`), an `override: true` entry replaces the
//! fields it names, a `remove: true` entry drops a skippable step with every edge into or out of it. An added step
//! states `requires` and `next` itself: the default "previous step" of `requires` holds only without `extends`, so
//! composition never rebinds an edge silently. Every check of a single workflow runs on the effective steps. The
//! `roles` and `separate` of every version of the chain hold together ([`super::roles`]).
//!
//! # The lock
//! `.canon/workflows.lock` holds one line per published version, `<id>@<version> sha256:<hex>` (the scale file's key is
//! `scale:<version>`, which no workflow id can spell). Only `canon workflows lock` writes it, appending the versions it
//! lacks and never rewriting a line; every other reader compares the file's bytes with it.

mod compose;
mod config;
mod lock;
mod read;
mod resolve;
mod validate;

use super::{evidence_schema, roles};

use std::collections::{BTreeMap, BTreeSet};

use canon_model::files::workflow::{
    EvidenceSpec, HandsTo, NotNeededWhen, RetroactivePolicy, ScaleFile, VerifyMode, VerifySpec,
    WorkflowFile,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::evidence_schema::EvidenceSchema;
use crate::cli_error::CliError;

pub(crate) use config::restore;
pub use config::{
    Config, config, matching_triggers, trigger_matches_path, validate_glob_pattern,
    validate_min_versions, validate_triggers, validate_work_stages,
};
pub use lock::{Lock, LockState, Standing, digest};

/// The lock file, relative to the repository.
pub const LOCK_FILE: &str = ".canon/workflows.lock";

/// The prefix of the scale file's lock key: `scale:<version>`.
pub const SCALE_KEY_PREFIX: &str = "scale:";

/// One thing wrong with a definition: the file (relative to the repository), the JSON Pointer of the value inside it
/// (`""` for the whole document), and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub file: String,
    pub pointer: String,
    pub message: String,
}

impl Problem {
    fn new(file: &str, pointer: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            file: file.to_string(),
            pointer: pointer.into(),
            message: message.into(),
        }
    }

    /// `<file>#<pointer>: <message>`, the line `canon workflows check` prints.
    pub fn line(&self) -> String {
        format!("{}#{}: {}", self.file, self.pointer, self.message)
    }
}

/// One step of a workflow's effective definition, every default applied.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub title: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub done_when: Vec<String>,
    pub evidence: EvidenceSpec,
    pub skippable: bool,
    /// When the step is not needed, when its definition says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_needed_when: Option<NotNeededWhen>,
    pub requires: Vec<String>,
    pub next: Vec<String>,
    /// The workflow roles that do the step; empty: any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub role: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify: Option<VerifySpec>,
    /// Policy when this step is recorded retroactively (0.85).
    #[serde(default, skip_serializing_if = "is_follow_up_policy")]
    pub retroactive: RetroactivePolicy,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hands_to: Vec<HandsTo>,
    /// The workflow version whose file defined the step last (itself, or an ancestor it inherits the step from).
    pub defined_in: String,
    #[serde(skip)]
    origin: Origin,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if passes the field by reference"
)]
fn is_follow_up_policy(policy: &RetroactivePolicy) -> bool {
    *policy == RetroactivePolicy::FollowUp
}

impl Step {
    /// The verification's role list, empty when the step needs none.
    pub fn verify_roles(&self) -> Vec<String> {
        self.verify.as_ref().map_or_else(Vec::new, |verify| {
            verify
                .role
                .names()
                .into_iter()
                .map(str::to_string)
                .collect()
        })
    }

    /// How multiple roles in `verify.role` settle the step (`any` by default).
    pub fn verify_mode(&self) -> VerifyMode {
        self.verify.as_ref().map_or(VerifyMode::Any, |v| v.mode)
    }
}

/// Where a step's entry is: the file and the pointer of the entry.
#[derive(Debug, Clone, Default)]
pub(crate) struct Origin {
    file: String,
    pointer: String,
}

/// A workflow version's effective definition: its steps after composition.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Effective {
    /// `<id>@<version>`.
    pub workflow: String,
    pub id: String,
    pub version: String,
    pub title: String,
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    /// The versions it is composed of, the root ancestor first and itself last.
    pub chain: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    pub steps: Vec<Step>,
    /// Who may write its roles, with the rules of every version of `chain`.
    #[serde(skip)]
    pub rules: super::roles::Rules,
}

impl Effective {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|step| step.id == id)
    }

    /// The step ids, in canonical order.
    pub fn step_ids(&self) -> Vec<&str> {
        self.steps.iter().map(|step| step.id.as_str()).collect()
    }

    /// Every step reachable from `from` along `next`, `from` itself only when a loop leads back to it.
    pub fn reachable_from(&self, from: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<&str> = self
            .step(from)
            .map_or_default(|step| step.next.iter().map(String::as_str).collect());
        while let Some(id) = todo.pop() {
            if seen.insert(id.to_string())
                && let Some(step) = self.step(id)
            {
                todo.extend(step.next.iter().map(String::as_str));
            }
        }
        seen
    }
}

/// One version file under the root.
#[derive(Debug, Clone)]
pub struct Version {
    /// `<dir>@<file stem>`: the key its path gives it.
    pub key: String,
    pub file: String,
    pub digest: String,
    /// The parsed file; `None` when it breaks the schema.
    pub def: Option<WorkflowFile>,
    /// The schema files its entries name (`evidence.schema`, 0.62), each locked with the version.
    pub schemas: Vec<SchemaRef>,
}

/// Where a version file names a schema, and which.
#[derive(Debug, Clone)]
pub struct SchemaRef {
    /// The JSON Pointer of the `schema` value in the version file.
    pub pointer: String,
    pub path: String,
}

/// The scale file.
#[derive(Debug, Clone)]
pub struct Scale {
    pub file: String,
    /// `scale:<version>`; `None` when the file cannot be read or breaks its schema.
    pub key: Option<String>,
    pub digest: String,
    pub def: Option<ScaleFile>,
}

/// Everything `canon workflows check` reads.
#[derive(Debug, Clone, Default)]
pub struct Definitions {
    pub config: Config,
    /// Whether `workflows.root` is set.
    pub configured: bool,
    pub versions: BTreeMap<String, Version>,
    /// The versions whose effective definition passes every check.
    pub effective: BTreeMap<String, Effective>,
    pub problems: Vec<Problem>,
    /// What `canon workflows check` reports and nothing refuses: a version locked as it stands whose separate branches
    /// each hold a required step.
    pub warnings: Vec<Problem>,
    /// What `canon workflows check` also reports and nothing refuses: a `notNeededWhen` that can leave out a step with
    /// a `verify` or a `role`.
    pub condition_warnings: Vec<Problem>,
    /// What `canon workflows check` also reports and nothing refuses: an independently verified step that is `skippable`.
    pub skip_warnings: Vec<Problem>,
    /// The versions with a problem of their own or of a version they extend.
    pub broken: BTreeSet<String>,
    pub lock: Lock,
    pub scale: Option<Scale>,
    /// Every schema file the version files name, by the path as written.
    pub schemas: BTreeMap<String, EvidenceSchema>,
}

/// A JSON Pointer token of `key` (RFC 6901).
pub(crate) fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// A refusal whose registry code (`<SUBJECT>_<CONDITION>`) carries the brief's name for the case as its reason:
/// `WORKFLOW_NOT_FOUND` with reason `WORKFLOW_UNKNOWN`, `WORKFLOW_STEP_CONFLICT` with `WORKFLOW_STEP_OUT_OF_ORDER`, ...
pub fn refusal(code: &'static str, reason: &'static str, message: impl Into<String>) -> CliError {
    crate::cli_error::refused(code, message).reason(reason)
}
