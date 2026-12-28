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

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::files::canon_yaml::{WorkflowTrigger, WorkflowsSection};
use canon_model::files::workflow::{
    EvidenceSpec, HandsTo, NotNeededWhen, ScaleFile, StepEntry, StepSelection, StepSelector,
    VerifyMode, VerifySpec, WorkflowFile, BUILT_IN_EVIDENCE_KINDS, ID_MAX_LENGTH, ID_PATTERN,
    REF_PATTERN,
};
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use super::evidence_schema::EvidenceSchema;
use crate::cli_error::CliError;

/// The lock file, relative to the repository.
pub const LOCK_FILE: &str = ".canon/workflows.lock";

/// The prefix of the scale file's lock key: `scale:<version>`.
pub const SCALE_KEY_PREFIX: &str = "scale:";

/// `canon.yaml` `workflows:` as the commands read it.
#[derive(Debug, Clone, Default)]
pub struct Config {
    /// `workflows.root`, relative to the repository, as written.
    pub root: Option<String>,
    pub required: bool,
    pub patterns: BTreeMap<String, String>,
    /// `workflows.scale`, relative to the repository, as written.
    pub scale: Option<String>,
    /// `workflows.triggers` (0.59): path-triggered mandatory workflows.
    pub triggers: Vec<WorkflowTrigger>,
}

/// Validate one repository-relative path glob for `workflows.triggers` or `briefs.require_refs.conditional`.
pub fn validate_glob_pattern(pattern: &str) -> Result<(), String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err("glob pattern must not be empty".to_string());
    }
    if trimmed != pattern {
        return Err(format!(
            "glob pattern `{pattern}` has leading or trailing whitespace"
        ));
    }
    if pattern.contains(['\0', '\n', '\r']) {
        return Err(format!(
            "glob pattern `{pattern}` contains a control character"
        ));
    }
    if pattern.contains('\\') {
        return Err(format!(
            "glob pattern `{pattern}` must use `/` separators, not `\\`"
        ));
    }
    if pattern.starts_with('/') || pattern.as_bytes().get(1) == Some(&b':') {
        return Err(format!(
            "glob pattern `{pattern}` must be repository-relative, not absolute"
        ));
    }
    if pattern.split('/').any(|part| part == "..") {
        return Err(format!("glob pattern `{pattern}` must not contain `..`"));
    }
    if pattern.trim_matches('/').is_empty() {
        return Err(format!("glob pattern `{pattern}` matches nothing"));
    }
    Ok(())
}

/// Semantic validation of `workflows.triggers` beyond JSON Schema (duplicate ids, glob safety, non-empty roles).
/// Returns `(pointer, message)` for the first violation found.
pub fn validate_triggers(triggers: &[WorkflowTrigger]) -> Result<(), (String, String)> {
    let id_re = regex::Regex::new(ID_PATTERN).ok();
    let ref_re = regex::Regex::new(REF_PATTERN).ok();
    let kebab = |name: &str| {
        !name.is_empty()
            && name.len() <= ID_MAX_LENGTH
            && id_re.as_ref().is_none_or(|re| re.is_match(name))
    };
    let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
    for (i, trigger) in triggers.iter().enumerate() {
        let base = format!("/workflows/triggers/{i}");
        if !kebab(&trigger.id) {
            return Err((
                format!("{base}/id"),
                format!(
                    "trigger id `{}` must be kebab-case (1..={ID_MAX_LENGTH} chars)",
                    trigger.id
                ),
            ));
        }
        if !seen_ids.insert(trigger.id.as_str()) {
            return Err((
                format!("{base}/id"),
                format!(
                    "duplicate trigger id `{}` in `workflows.triggers`",
                    trigger.id
                ),
            ));
        }
        if trigger.paths.is_empty() {
            return Err((
                format!("{base}/paths"),
                format!(
                    "trigger `{}` must declare at least one glob in `paths`",
                    trigger.id
                ),
            ));
        }
        for (j, glob) in trigger.paths.iter().enumerate() {
            if let Err(msg) = validate_glob_pattern(glob) {
                return Err((format!("{base}/paths/{j}"), msg));
            }
        }
        for (j, glob) in trigger.exclude_paths.iter().enumerate() {
            if let Err(msg) = validate_glob_pattern(glob) {
                return Err((format!("{base}/exclude_paths/{j}"), msg));
            }
        }
        if trigger.require_workflows.is_empty() {
            return Err((
                format!("{base}/require_workflows"),
                format!(
                    "trigger `{}` must declare at least one `<id>@<version>` in `require_workflows`",
                    trigger.id
                ),
            ));
        }
        for (j, wf) in trigger.require_workflows.iter().enumerate() {
            if ref_re.as_ref().is_some_and(|re| !re.is_match(&wf.0)) {
                return Err((
                    format!("{base}/require_workflows/{j}"),
                    format!("`{}` is not `<workflow-id>@<semver>`", wf.0),
                ));
            }
        }
        for (j, role) in trigger.waive_roles.iter().enumerate() {
            if role.trim().is_empty() || role.trim() != role {
                return Err((
                    format!("{base}/waive_roles/{j}"),
                    "waive role must be a non-empty role name without leading/trailing whitespace"
                        .to_string(),
                ));
            }
        }
        for (j, reason) in trigger.waive_reasons.iter().enumerate() {
            let problem = if !kebab(reason) {
                "must be kebab-case"
            } else if trigger.waive_reasons[..j].contains(reason) {
                "is named twice"
            } else {
                continue;
            };
            return Err((
                format!("{base}/waive_reasons/{j}"),
                format!("waive reason `{reason}` {problem} (1..={ID_MAX_LENGTH} chars, each once)"),
            ));
        }
    }
    Ok(())
}

fn glob_matches(glob: &str, path: &str) -> bool {
    canon_model::path_glob::matches(glob, path)
        || (glob.contains("**/") && canon_model::path_glob::matches(&glob.replace("**/", ""), path))
}

/// Whether repository-relative `path` activates `trigger` (matches at least one `paths` glob and no `exclude_paths` glob).
pub fn trigger_matches_path(trigger: &WorkflowTrigger, path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let normalized = normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .trim_start_matches('/');
    if normalized.is_empty() {
        return false;
    }
    let included = trigger
        .paths
        .iter()
        .any(|glob| glob_matches(glob, normalized));
    if !included {
        return false;
    }
    let excluded = trigger
        .exclude_paths
        .iter()
        .any(|glob| glob_matches(glob, normalized));
    !excluded
}

/// Every trigger in `triggers` matched by at least one path in `paths`, paired with its sorted matched paths.
pub fn matching_triggers<'a>(
    triggers: &'a [WorkflowTrigger],
    paths: &[String],
) -> Vec<(&'a WorkflowTrigger, Vec<String>)> {
    let mut out = Vec::new();
    for trigger in triggers {
        let mut hits: Vec<String> = paths
            .iter()
            .filter(|p| trigger_matches_path(trigger, p))
            .cloned()
            .collect();
        hits.sort();
        hits.dedup();
        if !hits.is_empty() {
            out.push((trigger, hits));
        }
    }
    out
}

/// How a refusal says to put a published file back: from git in a folder, by saving its published text on a server.
pub(crate) fn restore(file: &str) -> String {
    if crate::served::served() {
        format!(
            "the published text of {file}{}",
            crate::served::within(file)
        )
    } else {
        format!("{file} (`git checkout -- {file}`)")
    }
}

/// `canon.yaml` `workflows:` of the repository at `repo`; the default (nothing configured) without a `canon.yaml` or a
/// `workflows:` section. The entry gate has already refused a section that breaks the canon.yaml schema.
pub fn config(repo: &Path) -> Result<Config, CliError> {
    let path = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "canon.yaml could not be read: {e}"
            )))
        }
    };
    let document: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| crate::read_cause::config_error(format!("canon.yaml is not YAML: {e}")))?;
    let Some(section) = document.get("workflows") else {
        return Ok(Config::default());
    };
    if section.is_null() {
        return Ok(Config::default());
    }
    let section: WorkflowsSection = serde_yaml::from_value(section.clone()).map_err(|e| {
        crate::read_cause::config_error(format!("canon.yaml `workflows:` is malformed: {e}"))
    })?;
    if let Err((pointer, msg)) = validate_triggers(&section.triggers) {
        return Err(crate::read_cause::config_error(format!(
            "canon.yaml `{pointer}`: {msg}"
        )));
    }
    Ok(Config {
        root: section.root.map(|p| slash(&p)),
        required: section.required.unwrap_or(false),
        patterns: section.patterns,
        scale: section.scale.map(|p| slash(&p)),
        triggers: section.triggers,
    })
}

fn slash(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_string()
}

/// `sha256:` and the hex digest of `bytes`: what a lock line holds.
pub fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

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
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hands_to: Vec<HandsTo>,
    /// The workflow version whose file defined the step last (itself, or an ancestor it inherits the step from).
    pub defined_in: String,
    #[serde(skip)]
    origin: Origin,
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
struct Origin {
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
            if seen.insert(id.to_string()) {
                if let Some(step) = self.step(id) {
                    todo.extend(step.next.iter().map(String::as_str));
                }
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

/// How a version stands against the lock: its state, and the file and digest the state is about, its own file or the
/// first schema file whose bytes differ.
#[derive(Debug, Clone)]
pub struct Standing<'a> {
    pub state: LockState,
    pub file: &'a str,
    pub digest: &'a str,
    /// Whether `file` is a schema the version names, not the version file.
    pub schema: bool,
}

/// One line the lock holds or should hold for a version.
struct LockLine<'a> {
    key: String,
    file: &'a str,
    digest: &'a str,
}

/// The digest of a schema file that cannot be read: it matches no lock line.
const MISSING: &str = "missing";

/// The scale file.
#[derive(Debug, Clone)]
pub struct Scale {
    pub file: String,
    /// `scale:<version>`; `None` when the file cannot be read or breaks its schema.
    pub key: Option<String>,
    pub digest: String,
    pub def: Option<ScaleFile>,
}

/// Whether a version's bytes match `.canon/workflows.lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    Locked,
    Unlocked,
    /// The lock holds another digest.
    Changed {
        locked: String,
    },
}

impl LockState {
    pub fn as_str(&self) -> &'static str {
        match self {
            LockState::Locked => "locked",
            LockState::Unlocked => "unlocked",
            LockState::Changed { .. } => "changed",
        }
    }
}

/// `.canon/workflows.lock`.
#[derive(Debug, Clone, Default)]
pub struct Lock {
    pub entries: BTreeMap<String, String>,
    /// The lines as read, so an append keeps them byte for byte.
    pub text: String,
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
    /// The versions with a problem of their own or of a version they extend.
    pub broken: BTreeSet<String>,
    pub lock: Lock,
    pub scale: Option<Scale>,
    /// Every schema file the version files name, by the path as written.
    pub schemas: BTreeMap<String, EvidenceSchema>,
}

impl Definitions {
    /// Read every definition of the repository at `repo` (module doc).
    pub fn load(repo: &Path) -> Result<Self, CliError> {
        let config = config(repo)?;
        let mut defs = Definitions {
            configured: config.root.is_some(),
            config,
            ..Definitions::default()
        };
        defs.lock = read_lock(repo, &mut defs.problems)?;
        let Some(root) = defs.config.root.clone() else {
            if !defs.config.triggers.is_empty() {
                defs.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/triggers",
                    "`workflows.triggers` requires `workflows.root` to be configured",
                ));
            }
            return Ok(defs);
        };
        defs.check_patterns();
        defs.read_versions(repo, &root);
        defs.resolve_all();
        defs.check_hands_to();
        if let Some(scale) = defs.config.scale.clone() {
            defs.read_scale(repo, &root, &scale);
        }
        defs.check_triggers();
        Ok(defs)
    }

    /// The defined versions, as `<id>@<version>`.
    pub fn keys(&self) -> Vec<&str> {
        self.versions.keys().map(String::as_str).collect()
    }

    /// How the bytes of `key` (`digest`) stand against the lock.
    pub fn lock_state(&self, key: &str, digest: &str) -> LockState {
        match self.lock.entries.get(key) {
            None => LockState::Unlocked,
            Some(locked) if locked == digest => LockState::Locked,
            Some(locked) => LockState::Changed {
                locked: locked.clone(),
            },
        }
    }

    /// The lines the lock holds for `version`: its own file's, then one per schema it names, keyed by the version and
    /// the pointer of the name in its file.
    fn lock_lines<'a>(&'a self, version: &'a Version) -> Vec<LockLine<'a>> {
        let mut lines = vec![LockLine {
            key: version.key.clone(),
            file: &version.file,
            digest: &version.digest,
        }];
        lines.extend(version.schemas.iter().map(|schema| {
            LockLine {
                key: format!("{}#{}", version.key, schema.pointer),
                file: &schema.path,
                digest: self
                    .schemas
                    .get(&schema.path)
                    .and_then(|read| read.digest.as_deref())
                    .unwrap_or(MISSING),
            }
        }));
        lines
    }

    /// How `version` stands against the lock, its schemas included: the first changed file, else unlocked when a line
    /// is missing, else locked.
    pub fn standing<'a>(&'a self, version: &'a Version) -> Standing<'a> {
        let mut state = LockState::Locked;
        for line in self.lock_lines(version) {
            match self.lock_state(&line.key, line.digest) {
                LockState::Locked => {}
                LockState::Unlocked => state = LockState::Unlocked,
                changed @ LockState::Changed { .. } => {
                    return Standing {
                        state: changed,
                        schema: line.key != version.key,
                        file: line.file,
                        digest: line.digest,
                    }
                }
            }
        }
        Standing {
            state,
            file: &version.file,
            digest: &version.digest,
            schema: false,
        }
    }

    /// Every version and the scale file with its file, digest and lock state, in key order. A version whose schema
    /// changed is listed with that schema file and its digest.
    pub fn lock_states(&self) -> Vec<(String, String, String, LockState)> {
        let mut out: Vec<(String, String, String, LockState)> = self
            .versions
            .values()
            .map(|v| {
                let standing = self.standing(v);
                (
                    v.key.clone(),
                    standing.file.to_string(),
                    standing.digest.to_string(),
                    standing.state,
                )
            })
            .collect();
        if let Some(Scale {
            file,
            key: Some(key),
            digest,
            ..
        }) = &self.scale
        {
            out.push((
                key.clone(),
                file.clone(),
                digest.clone(),
                self.lock_state(key, digest),
            ));
        }
        out
    }

    /// The refusal of a version that is not locked or whose bytes changed, `None` when it is locked as it stands.
    fn lock_refusal(key: &str, standing: Standing<'_>) -> Option<CliError> {
        let Standing {
            state,
            file,
            digest,
            schema,
        } = standing;
        match state {
            LockState::Locked => None,
            LockState::Unlocked => Some(super::define::refusal("WORKFLOW_LOCK_REQUIRED", "WORKFLOW_UNLOCKED", format!("`{key}` ({file}) has no line in {LOCK_FILE}: a version is published by locking it")).field("/workflow").hint(atip::Hint::text(crate::served::or("run `canon workflows lock` and commit .canon/workflows.lock with the definition, then run the command again", "run `canon workflows lock`, then run the command again")))),
            LockState::Changed { locked } => {
                let (subject, remedy) = if schema {
                    (format!("{file} (a schema of `{key}`)"), "put the new rule in a new schema file a new version names")
                } else {
                    (format!("{file} (`{key}`)"), "put the change in a new version file")
                };
                Some(super::define::refusal("WORKFLOW_LOCK_CONFLICT", "WORKFLOW_CHANGED", format!("{subject} has digest {digest}, but {LOCK_FILE} locked it at {locked}: a published version never changes")).field("/workflow").hint(atip::Hint::text(format!("restore {} and {remedy}, then run `canon workflows lock`", restore(file)))))
            }
        }
    }

    /// The effective definition of `workflow` (`<id>@<version>`), refused when workflows are not configured, the version
    /// is not defined (`WORKFLOW_UNKNOWN`), it or a version it extends is not locked as it stands (`WORKFLOW_UNLOCKED`,
    /// `WORKFLOW_CHANGED`), or it does not pass `canon workflows check` (`WORKFLOW_UNKNOWN`).
    pub fn resolve(&self, workflow: &str) -> Result<&Effective, CliError> {
        if !self.configured {
            return Err(super::define::refusal("WORKFLOW_NOT_FOUND", "WORKFLOW_UNKNOWN", format!("workflow `{workflow}` is not defined: canon.yaml names no `workflows.root`")).field("/workflow").hint(atip::Hint::text(format!("add `workflows: {{ root: <dir> }}` to {} and write the definitions there, or drop --workflow and --step", crate::served::place("canon.yaml", "canon.yaml")))));
        }
        let Some(version) = self.versions.get(workflow) else {
            return Err(self.unknown(workflow));
        };
        // The version and those it extends, itself first, read from the files: a version that no longer passes check
        // (a schema of its parent was removed) still says which file changed.
        let mut chain: Vec<&Version> = Vec::new();
        let mut next = Some(version);
        while let Some(v) = next {
            if chain.iter().any(|seen| seen.key == v.key) {
                break;
            }
            chain.push(v);
            next = v
                .def
                .as_ref()
                .and_then(|def| def.extends.as_ref())
                .and_then(|parent| self.versions.get(parent));
        }
        for v in chain {
            if let Some(refusal) = Self::lock_refusal(&v.key, self.standing(v)) {
                return Err(refusal);
            }
        }
        match self.effective.get(workflow) {
            Some(effective) if !self.broken.contains(workflow) => Ok(effective),
            _ => {
                let own: Vec<String> = self
                    .problems
                    .iter()
                    .filter(|p| p.file == version.file)
                    .take(3)
                    .map(Problem::line)
                    .collect();
                Err(super::define::refusal("WORKFLOW_NOT_FOUND", "WORKFLOW_UNKNOWN", format!("workflow `{workflow}` does not pass `canon workflows check`{}", if own.is_empty() { String::new() } else { format!(": {}", own.join("; ")) })).field("/workflow").hint(atip::Hint::text("run `canon workflows check`, fix the definition in a new version file, and lock it")))
            }
        }
    }

    fn unknown(&self, workflow: &str) -> CliError {
        let keys = self.keys();
        let listed = if keys.is_empty() {
            format!(
                "none is defined under `{}`",
                self.config.root.as_deref().unwrap_or_default()
            )
        } else {
            format!("defined: {}", keys.join(", "))
        };
        super::define::refusal(
            "WORKFLOW_NOT_FOUND",
            "WORKFLOW_UNKNOWN",
            format!("`{workflow}` names no workflow version; {listed}"),
        )
        .field("/workflow")
        .expected(keys.iter().map(|k| (*k).to_string()))
        .hint(atip::Hint::text(format!(
            "pass --workflow <id>@<version>; {listed}"
        )))
    }

    /// The step `step` of `effective`, refused with `WORKFLOW_STEP_UNKNOWN` naming the defined ids.
    pub fn step<'a>(effective: &'a Effective, step: &str) -> Result<&'a Step, CliError> {
        effective.step(step).ok_or_else(|| {
            let ids = effective.step_ids();
            super::define::refusal(
                "WORKFLOW_STEP_NOT_FOUND",
                "WORKFLOW_STEP_UNKNOWN",
                format!(
                    "`{}` has no step `{step}`; its steps: {}",
                    effective.workflow,
                    ids.join(", ")
                ),
            )
            .field("/step")
            .expected(ids.iter().map(|id| (*id).to_string()))
            .hint(atip::Hint::text(format!(
                "pass --step with one of: {}",
                ids.join(", ")
            )))
        })
    }

    /// The steps (`(workflow, step)`) of every effective workflow whose `handsTo` names `step` of `workflow`.
    pub fn handoff_senders(&self, workflow: &str, step: &str) -> BTreeSet<(String, String)> {
        self.effective
            .values()
            .flat_map(|e| {
                e.steps
                    .iter()
                    .filter(|s| hands_to(s, workflow, step))
                    .map(|s| (e.workflow.clone(), s.id.clone()))
            })
            .collect()
    }

    /// Whether a step of any effective workflow hands to `step` of `workflow`.
    pub fn receives_handoff(&self, workflow: &str, step: &str) -> bool {
        self.effective
            .values()
            .any(|e| e.steps.iter().any(|s| hands_to(s, workflow, step)))
    }

    /// The scale file, refused like a workflow version when it is not locked as it stands or does not pass check;
    /// `None` when the repository has none.
    pub fn resolve_scale(&self) -> Result<Option<(&Scale, &ScaleFile)>, CliError> {
        let Some(scale) = &self.scale else {
            return Ok(None);
        };
        let (Some(key), Some(def)) = (&scale.key, &scale.def) else {
            return Err(super::define::refusal(
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
                format!(
                    "the scale file {} does not pass `canon workflows check`",
                    scale.file
                ),
            )
            .hint(atip::Hint::text(
                "run `canon workflows check`, fix the scale file in a new version, and lock it",
            )));
        };
        let standing = Standing {
            state: self.lock_state(key, &scale.digest),
            file: &scale.file,
            digest: &scale.digest,
            schema: false,
        };
        if let Some(refusal) = Self::lock_refusal(key, standing) {
            return Err(refusal);
        }
        if self.problems.iter().any(|p| p.file == scale.file) {
            return Err(super::define::refusal(
                "WORKFLOW_NOT_FOUND",
                "WORKFLOW_UNKNOWN",
                format!(
                    "the scale file {} does not pass `canon workflows check`",
                    scale.file
                ),
            )
            .hint(atip::Hint::text(
                "run `canon workflows check`, fix the scale file in a new version, and lock it",
            )));
        }
        Ok(Some((scale, def)))
    }

    // ------------------------------------------------------------------------------------------------ reading

    fn check_patterns(&mut self) {
        for (kind, pattern) in &self.config.patterns {
            let pointer = format!("/workflows/patterns/{}", escape(kind));
            if BUILT_IN_EVIDENCE_KINDS.contains(&kind.as_str()) {
                self.problems.push(Problem::new("canon.yaml", pointer, format!("`{kind}` is a kind canon defines; a pattern belongs only to a kind the repository declares")));
            } else if let Err(e) = regex::Regex::new(pattern) {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    pointer,
                    format!("not a regular expression: {e}"),
                ));
            }
        }
    }

    fn read_versions(&mut self, repo: &Path, root: &str) {
        let dir = repo.join(root);
        let entries = match sorted_entries(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/root",
                    format!("`{root}` is not a directory canon can read: {e}"),
                ));
                return;
            }
        };
        for (name, path) in entries {
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                let files = match sorted_entries(&path) {
                    Ok(files) => files,
                    Err(e) => {
                        self.problems.push(Problem::new(
                            &format!("{root}/{name}"),
                            "",
                            format!("cannot be read: {e}"),
                        ));
                        continue;
                    }
                };
                for (file_name, file_path) in files {
                    if let Some(stem) = file_name.strip_suffix(".yaml") {
                        let file = format!("{root}/{name}/{file_name}");
                        self.read_version(repo, &file_path, &file, &name, stem);
                    }
                }
            } else if name.ends_with(".yaml") {
                self.problems.push(Problem::new(&format!("{root}/{name}"), "", "a workflow version belongs at <root>/<workflow-id>/<version>.yaml, not directly under the root"));
            }
        }
    }

    fn read_version(&mut self, repo: &Path, path: &Path, file: &str, dir: &str, stem: &str) {
        let key = format!("{dir}@{stem}");
        let bytes = match canon_store::eio::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.problems
                    .push(Problem::new(file, "", format!("cannot be read: {e}")));
                self.broken.insert(key);
                return;
            }
        };
        let digest = digest(&bytes);
        let def = parse_file::<WorkflowFile>(
            &bytes,
            file,
            crate::file_schema::File::Workflow,
            &mut self.problems,
        );
        if let Some(def) = &def {
            if def.id != dir {
                self.problems.push(Problem::new(
                    file,
                    "/id",
                    format!("id `{}` does not match its directory `{dir}`", def.id),
                ));
            }
            if def.version != stem {
                self.problems.push(Problem::new(
                    file,
                    "/version",
                    format!(
                        "version `{}` does not match its file name `{stem}.yaml`",
                        def.version
                    ),
                ));
            }
        }
        if def.is_none() || self.problems.iter().any(|p| p.file == file) {
            self.broken.insert(key.clone());
        }
        let schemas = def
            .as_ref()
            .map_or_default(|def| self.read_schemas(repo, def));
        self.versions.insert(
            key.clone(),
            Version {
                key,
                file: file.to_string(),
                digest,
                def,
                schemas,
            },
        );
    }

    /// The schemas `def`'s entries name, each file read once per load.
    fn read_schemas(&mut self, repo: &Path, def: &WorkflowFile) -> Vec<SchemaRef> {
        let mut named = Vec::new();
        for (i, entry) in def.steps.iter().enumerate() {
            if entry.remove == Some(true) {
                continue;
            }
            let specs = [
                ("evidence", entry.evidence.as_ref()),
                (
                    "verify/evidence",
                    entry.verify.as_ref().and_then(|v| v.evidence.as_ref()),
                ),
            ];
            for (field, spec) in specs {
                let Some(path) = spec.and_then(|spec| spec.schema.as_ref()) else {
                    continue;
                };
                self.schemas
                    .entry(path.clone())
                    .or_insert_with(|| EvidenceSchema::load(repo, path));
                named.push(SchemaRef {
                    pointer: format!("/steps/{i}/{field}/schema"),
                    path: path.clone(),
                });
            }
        }
        named
    }

    fn read_scale(&mut self, repo: &Path, root: &str, file: &str) {
        if file == root || file.starts_with(&format!("{root}/")) {
            self.problems.push(Problem::new(
                "canon.yaml",
                "/workflows/scale",
                format!("the scale file `{file}` lies under `workflows.root` (`{root}`); it belongs outside it"),
            ));
        }
        let bytes = match canon_store::eio::read(repo.join(file)) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.problems.push(Problem::new(
                    "canon.yaml",
                    "/workflows/scale",
                    format!("the scale file `{file}` cannot be read: {e}"),
                ));
                self.scale = Some(Scale {
                    file: file.to_string(),
                    key: None,
                    digest: String::new(),
                    def: None,
                });
                return;
            }
        };
        let digest = digest(&bytes);
        let def = parse_file::<ScaleFile>(
            &bytes,
            file,
            crate::file_schema::File::Scale,
            &mut self.problems,
        );
        if let Some(def) = &def {
            self.check_scale(file, def);
        }
        self.scale = Some(Scale {
            file: file.to_string(),
            key: def
                .as_ref()
                .map(|d| format!("{SCALE_KEY_PREFIX}{}", d.version)),
            digest,
            def,
        });
    }

    fn check_scale(&mut self, file: &str, def: &ScaleFile) {
        let mut ids = BTreeSet::new();
        // criterion id -> (text, type, highest threshold so far, level index)
        let mut criteria: BTreeMap<&str, (&str, Option<&str>, Option<f64>)> = BTreeMap::new();
        let all_steps: BTreeSet<&str> = self
            .effective
            .values()
            .flat_map(|e| e.steps.iter().map(|s| s.id.as_str()))
            .collect();
        for (i, level) in def.levels.iter().enumerate() {
            let at = format!("/levels/{i}");
            if !ids.insert(level.id.as_str()) {
                self.problems.push(Problem::new(
                    file,
                    format!("{at}/id"),
                    format!("duplicate level id `{}`", level.id),
                ));
            }
            for (j, criterion) in level.criteria.iter().enumerate() {
                let cat = format!("{at}/criteria/{j}");
                let Some(kind) = criterion.answer_type() else {
                    self.problems.push(Problem::new(file, cat, "a criterion sets exactly one of `yes: true`, `no: true` and `atLeast: <n>`"));
                    continue;
                };
                match criteria.get_mut(criterion.id.as_str()) {
                    None => {
                        criteria.insert(
                            criterion.id.as_str(),
                            (
                                criterion.text.as_str(),
                                Some(kind.as_str()),
                                criterion.at_least,
                            ),
                        );
                    }
                    Some((text, seen_kind, highest)) => {
                        if *text != criterion.text {
                            self.problems.push(Problem::new(file, format!("{cat}/text"), format!("criterion `{}` has another text than in a lighter level; it keeps one text in every level", criterion.id)));
                        }
                        if *seen_kind != Some(kind.as_str()) {
                            self.problems.push(Problem::new(file, cat.clone(), format!("criterion `{}` is a {} question here and a {} question in a lighter level", criterion.id, kind.as_str(), seen_kind.unwrap_or("?"))));
                        }
                        if let (Some(previous), Some(now)) = (*highest, criterion.at_least) {
                            if now < previous {
                                self.problems.push(Problem::new(file, format!("{cat}/atLeast"), format!("criterion `{}` needs at least {now} here, less than the {previous} of a lighter level: thresholds do not decrease with heavier levels", criterion.id)));
                            } else {
                                *highest = Some(now);
                            }
                        }
                    }
                }
            }
            for (j, workflow) in level.always.iter().enumerate() {
                if !self.versions.contains_key(&workflow.0) {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/always/{j}"),
                        format!("`{}` names no workflow version", workflow.0),
                    ));
                }
            }
            if let Some(StepSelection::Some(selectors)) = &level.steps {
                for (j, selector) in selectors.iter().enumerate() {
                    if let StepSelector::Step(id) = selector {
                        if !all_steps.contains(id.as_str()) {
                            self.problems.push(Problem::new(
                                file,
                                format!("{at}/steps/{j}"),
                                format!("`{id}` names no step of any workflow"),
                            ));
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ composition

    fn resolve_all(&mut self) {
        let keys: Vec<String> = self.versions.keys().cloned().collect();
        let mut memo: BTreeMap<String, Option<Effective>> = BTreeMap::new();
        for key in keys {
            let mut stack = Vec::new();
            self.resolve_key(&key, &mut memo, &mut stack);
        }
        for (key, effective) in memo {
            match effective {
                Some(effective) => {
                    self.effective.insert(key, effective);
                }
                None => {
                    self.broken.insert(key);
                }
            }
        }
    }

    fn resolve_key(
        &mut self,
        key: &str,
        memo: &mut BTreeMap<String, Option<Effective>>,
        stack: &mut Vec<String>,
    ) -> Option<Effective> {
        if let Some(done) = memo.get(key) {
            return done.clone();
        }
        let version = self.versions.get(key)?.clone();
        let def = version.def.clone()?;
        if self.broken.contains(key) {
            memo.insert(key.to_string(), None);
            return None;
        }
        let file = version.file.as_str();
        let before = self.problems.len();
        let (steps, chain, inherited) = match &def.extends {
            None => (
                self.base_steps(key, file, &def),
                vec![key.to_string()],
                None,
            ),
            Some(parent_key) => {
                if let Some(at) = stack.iter().position(|k| k == parent_key) {
                    let mut cycle: Vec<&str> = stack[at..].iter().map(String::as_str).collect();
                    cycle.push(key);
                    cycle.push(parent_key);
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        format!("`extends` makes a cycle: {}", cycle.join(" → ")),
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                if parent_key == key {
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        "a workflow cannot extend itself",
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                if !self.versions.contains_key(parent_key) {
                    let defined = self.keys().join(", ");
                    self.problems.push(Problem::new(
                        file,
                        "/extends",
                        format!("`{parent_key}` names no workflow version; defined: {defined}"),
                    ));
                    memo.insert(key.to_string(), None);
                    return None;
                }
                stack.push(key.to_string());
                let parent = self.resolve_key(parent_key, memo, stack);
                stack.pop();
                let Some(parent) = parent else {
                    if !self.problems[before..].iter().any(|p| p.file == file) {
                        self.problems.push(Problem::new(
                            file,
                            "/extends",
                            format!("extends `{parent_key}`, which does not pass check"),
                        ));
                    }
                    memo.insert(key.to_string(), None);
                    return None;
                };
                let steps = self.compose(key, file, &def, parent.steps);
                let mut chain = parent.chain;
                chain.push(key.to_string());
                (steps, chain, Some(parent.rules))
            }
        };
        let (rules, found) = super::roles::compose(key, &def, inherited, &steps);
        for (pointer, message) in found {
            self.problems.push(Problem::new(file, pointer, message));
        }
        let effective = Effective {
            workflow: key.to_string(),
            id: def.id.clone(),
            version: def.version.clone(),
            title: def.title.clone(),
            file: file.to_string(),
            extends: def.extends.clone(),
            chain,
            labels: def.labels.clone(),
            steps,
            rules,
        };
        self.check_graph(file, &effective);
        let ok = self.problems.len() == before;
        let result = ok.then_some(effective);
        memo.insert(key.to_string(), result.clone());
        result
    }

    /// The steps of a workflow without `extends`: every entry a full step, `requires` defaulting to the previous step.
    fn base_steps(&mut self, key: &str, file: &str, def: &WorkflowFile) -> Vec<Step> {
        let mut steps: Vec<Step> = Vec::new();
        for (i, entry) in def.steps.iter().enumerate() {
            let at = format!("/steps/{i}");
            for (set, field) in [
                (entry.override_.is_some(), "override"),
                (entry.remove.is_some(), "remove"),
                (entry.after.is_some(), "after"),
                (entry.before.is_some(), "before"),
            ] {
                if set {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/{field}"),
                        format!("`{field}` is for a workflow that `extends` another"),
                    ));
                }
            }
            if steps.iter().any(|s| s.id == entry.id) {
                self.problems.push(Problem::new(
                    file,
                    format!("{at}/id"),
                    format!("duplicate step id `{}`", entry.id),
                ));
                continue;
            }
            let previous = steps.last().map_or_default(|s| vec![s.id.clone()]);
            if let Some(step) = self.full_step(key, file, &at, entry, Some(previous)) {
                steps.push(step);
            }
        }
        steps
    }

    /// A step from an entry that must be complete: `title`, `evidence` and `next` (and `requires` when there is no
    /// default) are required.
    fn full_step(
        &mut self,
        key: &str,
        file: &str,
        at: &str,
        entry: &StepEntry,
        default_requires: Option<Vec<String>>,
    ) -> Option<Step> {
        let mut missing = Vec::new();
        if entry.title.is_none() {
            missing.push("title");
        }
        if entry.evidence.is_none() {
            missing.push("evidence");
        }
        if entry.next.is_none() {
            missing.push("next");
        }
        if entry.requires.is_none() && default_requires.is_none() {
            missing.push("requires");
        }
        if !missing.is_empty() {
            self.problems.push(Problem::new(
                file,
                at,
                format!(
                    "step `{}` lacks {}",
                    entry.id,
                    missing
                        .iter()
                        .map(|f| format!("`{f}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
            return None;
        }
        Some(Step {
            id: entry.id.clone(),
            title: entry.title.clone().unwrap_or_default(),
            inputs: entry.inputs.clone().unwrap_or_default(),
            outputs: entry.outputs.clone().unwrap_or_default(),
            done_when: entry.done_when.clone().unwrap_or_default(),
            evidence: entry.evidence.clone()?,
            skippable: entry.skippable.unwrap_or(false),
            not_needed_when: entry.not_needed_when.clone(),
            requires: entry
                .requires
                .clone()
                .or(default_requires)
                .unwrap_or_default(),
            next: entry.next.clone().unwrap_or_default(),
            role: entry.role.as_ref().map_or_else(Vec::new, |r| {
                r.names().into_iter().map(str::to_string).collect()
            }),
            verify: entry.verify.clone(),
            hands_to: entry.hands_to.clone().unwrap_or_default(),
            defined_in: key.to_string(),
            origin: Origin {
                file: file.to_string(),
                pointer: at.to_string(),
            },
        })
    }

    /// The parent's effective steps with `def`'s entries applied in order (module doc).
    fn compose(
        &mut self,
        key: &str,
        file: &str,
        def: &WorkflowFile,
        mut steps: Vec<Step>,
    ) -> Vec<Step> {
        for (i, entry) in def.steps.iter().enumerate() {
            let at = format!("/steps/{i}");
            let existing = steps.iter().position(|s| s.id == entry.id);
            if entry.remove == Some(true) {
                let Some(index) = existing else {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/id"),
                        format!("`remove` names no step `{}` of the parent", entry.id),
                    ));
                    continue;
                };
                if !steps[index].skippable {
                    self.problems.push(Problem::new(file, format!("{at}/remove"), format!("step `{}` is required in the parent (not skippable), so it cannot be removed", entry.id)));
                    continue;
                }
                let removed = steps.remove(index).id;
                for step in &mut steps {
                    step.next.retain(|id| *id != removed);
                    step.requires.retain(|id| *id != removed);
                }
                continue;
            }
            if entry.override_ == Some(true) {
                let Some(index) = existing else {
                    self.problems.push(Problem::new(
                        file,
                        format!("{at}/id"),
                        format!("`override` names no step `{}` of the parent", entry.id),
                    ));
                    continue;
                };
                let step = &mut steps[index];
                if let Some(v) = &entry.title {
                    step.title.clone_from(v);
                }
                if let Some(v) = &entry.inputs {
                    step.inputs.clone_from(v);
                }
                if let Some(v) = &entry.outputs {
                    step.outputs.clone_from(v);
                }
                if let Some(v) = &entry.done_when {
                    step.done_when.clone_from(v);
                }
                if let Some(v) = &entry.evidence {
                    step.evidence = v.clone();
                }
                if let Some(v) = entry.skippable {
                    step.skippable = v;
                }
                if let Some(v) = &entry.not_needed_when {
                    step.not_needed_when = Some(v.clone());
                }
                if let Some(v) = &entry.requires {
                    step.requires.clone_from(v);
                }
                if let Some(v) = &entry.next {
                    step.next.clone_from(v);
                }
                if let Some(v) = &entry.role {
                    step.role = v.names().into_iter().map(str::to_string).collect();
                }
                if let Some(v) = &entry.verify {
                    step.verify = Some(v.clone());
                }
                if let Some(v) = &entry.hands_to {
                    step.hands_to.clone_from(v);
                }
                step.defined_in = key.to_string();
                step.origin = Origin {
                    file: file.to_string(),
                    pointer: at.clone(),
                };
                continue;
            }
            if existing.is_some() {
                self.problems.push(Problem::new(file, format!("{at}/id"), format!("step `{}` is already defined by the parent: set `override: true` to replace its fields", entry.id)));
                continue;
            }
            let Some(step) = self.full_step(key, file, &at, entry, None) else {
                continue;
            };
            let anchor = match (&entry.after, &entry.before) {
                (Some(_), Some(_)) => {
                    self.problems.push(Problem::new(
                        file,
                        at.clone(),
                        "set `after` or `before`, not both",
                    ));
                    continue;
                }
                (Some(after), None) => {
                    if let Some(index) = steps.iter().position(|s| s.id == *after) {
                        index + 1
                    } else {
                        self.problems.push(Problem::new(
                            file,
                            format!("{at}/after"),
                            format!("`after` names no step `{after}`"),
                        ));
                        continue;
                    }
                }
                (None, Some(before)) => {
                    if let Some(index) = steps.iter().position(|s| s.id == *before) {
                        index
                    } else {
                        self.problems.push(Problem::new(
                            file,
                            format!("{at}/before"),
                            format!("`before` names no step `{before}`"),
                        ));
                        continue;
                    }
                }
                (None, None) => steps.len(),
            };
            steps.insert(anchor, step);
        }
        steps
    }

    // ------------------------------------------------------------------------------------------------ checks

    /// The checks of one effective workflow: edges that name no step, self-loops, reachability, terminal steps,
    /// evidence kinds, `handsTo` outputs and separate required branches.
    fn check_graph(&mut self, file: &str, effective: &Effective) {
        if effective.steps.is_empty() {
            self.problems.push(Problem::new(
                file,
                "/steps",
                "a workflow has at least one step",
            ));
            return;
        }
        let ids: BTreeSet<&str> = effective.steps.iter().map(|s| s.id.as_str()).collect();
        let mut edges_ok = true;
        for step in &effective.steps {
            let origin = &step.origin;
            for (field, list) in [("next", &step.next), ("requires", &step.requires)] {
                for target in list {
                    if *target == step.id {
                        edges_ok = false;
                        self.problems.push(Problem::new(&origin.file, format!("{}/{field}", origin.pointer), format!("step `{}` names itself in `{field}`: a step may point back to an earlier step, never to itself", step.id)));
                    } else if !ids.contains(target.as_str()) {
                        edges_ok = false;
                        self.problems.push(Problem::new(
                            &origin.file,
                            format!("{}/{field}", origin.pointer),
                            format!("step `{}`: `{field}` names no step `{target}`", step.id),
                        ));
                    }
                }
            }
            self.check_evidence_spec(
                &origin.file,
                &format!("{}/evidence", origin.pointer),
                &step.evidence,
            );
            if let Some(verify_ev) = step.verify.as_ref().and_then(|v| v.evidence.as_ref()) {
                self.check_evidence_spec(
                    &origin.file,
                    &format!("{}/verify/evidence", origin.pointer),
                    verify_ev,
                );
            }
            for (j, hand) in step.hands_to.iter().enumerate() {
                if !step.outputs.contains(&hand.output) {
                    self.problems.push(Problem::new(
                        &origin.file,
                        format!("{}/handsTo/{j}/output", origin.pointer),
                        format!(
                            "`{}` is not one of the outputs of step `{}`",
                            hand.output, step.id
                        ),
                    ));
                }
            }
        }
        if !edges_ok {
            return;
        }
        self.check_conditions(effective);
        let first = effective.steps[0].id.as_str();
        let mut reached = effective.reachable_from(first);
        reached.insert(first.to_string());
        let terminals: BTreeSet<&str> = effective
            .steps
            .iter()
            .filter(|s| s.next.is_empty())
            .map(|s| s.id.as_str())
            .collect();
        for step in &effective.steps {
            if !reached.contains(&step.id) {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    step.origin.pointer.clone(),
                    format!(
                        "step `{}` is not reachable from the first step `{first}` along `next`",
                        step.id
                    ),
                ));
            }
            if !step.next.is_empty()
                && !effective
                    .reachable_from(&step.id)
                    .iter()
                    .any(|id| terminals.contains(id.as_str()))
            {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    format!("{}/next", step.origin.pointer),
                    format!(
                        "no terminal step (one with an empty `next`) is reachable from step `{}`",
                        step.id
                    ),
                ));
            }
        }
        self.check_branches(file, effective);
    }

    /// Each `notNeededWhen`: it names another step that has none and never waits for the steps naming it; `key` and
    /// `equals` come together, and then the named step comes first and requires the key in an artifact. A condition
    /// that can leave out an independent check is warned about.
    fn check_conditions(&mut self, effective: &Effective) {
        for step in &effective.steps {
            let Some(when) = &step.not_needed_when else {
                continue;
            };
            let at = format!("{}/notNeededWhen", step.origin.pointer);
            let mut problem = |part: &str, message: String| {
                self.problems.push(Problem::new(
                    &step.origin.file,
                    format!("{at}{part}"),
                    format!("step `{}`: {message}", step.id),
                ));
            };
            if when.key.is_some() != when.equals.is_some() {
                problem("", "`key` and `equals` are given together".to_string());
            }
            let Some(named) = effective.step(&when.step).filter(|s| s.id != step.id) else {
                problem(
                    "/step",
                    format!("`notNeededWhen` names no other step `{}`", when.step),
                );
                continue;
            };
            if named.not_needed_when.is_some() {
                problem(
                    "/step",
                    format!("`{}` has a `notNeededWhen` of its own", named.id),
                );
            }
            if waits_for(effective, named).contains(step.id.as_str()) {
                problem(
                    "/step",
                    format!("`{}` waits for this step along `requires`", named.id),
                );
            }
            if let Some(key) = &when.key {
                if !waits_for(effective, step).contains(named.id.as_str()) {
                    problem(
                        "/step",
                        format!("`{}` does not come first along `requires`", named.id),
                    );
                }
                let holds = |spec: &EvidenceSpec| {
                    spec.kind == "artifact" && spec.required_keys.contains(key)
                };
                if !holds(&named.evidence)
                    && !named
                        .verify
                        .as_ref()
                        .and_then(|v| v.evidence.as_ref())
                        .is_some_and(holds)
                {
                    problem(
                        "/key",
                        format!(
                            "no artifact of `{}` has `{key}` in its `requiredKeys`",
                            named.id
                        ),
                    );
                }
            }
            if step.verify.is_some() || !step.role.is_empty() {
                self.condition_warnings.push(Problem::new(
                    &step.origin.file,
                    at,
                    format!(
                        "step `{}` has a `verify` or a `role`, and `notNeededWhen` can leave it out: what decides it (`{}`) can then remove an independent check",
                        step.id, named.id
                    ),
                ));
            }
        }
    }

    /// Separate branches that each hold a required step (0.61.2): canon asks for every step, so they cannot be taken as
    /// alternatives. A version locked as it stands is only warned about, so it stays in use and its fix can be locked;
    /// in any other it is a problem.
    fn check_branches(&mut self, file: &str, effective: &Effective) {
        for (split, branches) in separate_required_branches(effective) {
            let locked = effective.chain.iter().all(|key| {
                self.versions
                    .get(key)
                    .is_some_and(|version| self.standing(version).state == LockState::Locked)
            });
            let named = branches
                .iter()
                .map(|(start, required)| {
                    format!(
                        "the branch from `{start}` (required: `{}`)",
                        required.join("`, `")
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let fix = if locked {
                "the version is locked and stays in use; in a new version file, make a branch skippable, or join the branches"
            } else {
                "make a branch skippable, or join the branches"
            };
            // An inherited step's entry is in another file: the shape is this version's all the same.
            let pointer = if split.origin.file == file {
                format!("{}/next", split.origin.pointer)
            } else {
                "/steps".to_string()
            };
            let found = Problem::new(
                file,
                pointer,
                format!(
                    "step `{}` splits into separate branches that each hold a required step: {named}; canon asks for every step, so they cannot be alternatives: {fix}",
                    split.id
                ),
            );
            if locked {
                self.warnings.push(found);
            } else {
                self.problems.push(found);
            }
        }
    }

    /// The `handsTo` of every effective workflow: its target exists, and the edges make no cycle.
    fn check_hands_to(&mut self) {
        let mut edges: BTreeMap<(String, String), Vec<(String, String)>> = BTreeMap::new();
        let mut found: Vec<(String, Problem)> = Vec::new();
        for effective in self.effective.values() {
            for step in &effective.steps {
                for (j, hand) in step.hands_to.iter().enumerate() {
                    let pointer = format!("{}/handsTo/{j}", step.origin.pointer);
                    match self.effective.get(&hand.workflow) {
                        None => found.push((
                            effective.workflow.clone(),
                            Problem::new(
                                &step.origin.file,
                                format!("{pointer}/workflow"),
                                format!(
                                    "`{}` names no workflow version that passes check",
                                    hand.workflow
                                ),
                            ),
                        )),
                        Some(target) if target.step(&hand.step).is_none() => found.push((
                            effective.workflow.clone(),
                            Problem::new(
                                &step.origin.file,
                                format!("{pointer}/step"),
                                format!("`{}` has no step `{}`", hand.workflow, hand.step),
                            ),
                        )),
                        Some(_) => edges
                            .entry((effective.workflow.clone(), step.id.clone()))
                            .or_default()
                            .push((hand.workflow.clone(), hand.step.clone())),
                    }
                }
            }
        }
        if let Some(cycle) = find_cycle(&edges) {
            let (workflow, step) = &cycle[0];
            if let Some(origin) = self
                .effective
                .get(workflow)
                .and_then(|e| e.step(step))
                .map(|s| s.origin.clone())
            {
                let path: Vec<String> = cycle.iter().map(|(w, s)| format!("{w}:{s}")).collect();
                for (w, _) in &cycle {
                    self.broken.insert(w.clone());
                }
                found.push((
                    workflow.clone(),
                    Problem::new(
                        &origin.file,
                        format!("{}/handsTo", origin.pointer),
                        format!("`handsTo` makes a cycle: {}", path.join(" → ")),
                    ),
                ));
            }
        }
        for (workflow, problem) in found {
            self.broken.insert(workflow);
            self.problems.push(problem);
        }
    }

    /// Validate one `EvidenceSpec` (on a step or on `step.verify.evidence`).
    fn check_evidence_spec(&mut self, file: &str, pointer: &str, spec: &EvidenceSpec) {
        let kind = spec.kind.as_str();
        if !BUILT_IN_EVIDENCE_KINDS.contains(&kind) && !self.config.patterns.contains_key(kind) {
            self.problems.push(Problem::new(
                file,
                format!("{pointer}/kind"),
                format!("evidence kind `{kind}` has no pattern: declare `workflows.patterns.{kind}` in {}, or use path, command, review, record or artifact", crate::served::place("canon.yaml", "canon.yaml")),
            ));
        }
        if !spec.required_keys.is_empty() && kind != "artifact" {
            self.problems.push(Problem::new(
                file,
                format!("{pointer}/requiredKeys"),
                format!("`requiredKeys` is only allowed when `kind` is `artifact` (got `{kind}`)"),
            ));
        }
        for (idx, key) in spec.required_keys.iter().enumerate() {
            if key.trim().is_empty() {
                self.problems.push(Problem::new(
                    file,
                    format!("{pointer}/requiredKeys/{idx}"),
                    "`requiredKeys` entries must not be empty",
                ));
            }
        }
        if let Some(path) = &spec.schema {
            let pointer = format!("{pointer}/schema");
            if kind != "artifact" {
                self.problems.push(Problem::new(
                    file,
                    pointer,
                    format!("`schema` is only allowed when `kind` is `artifact` (got `{kind}`)"),
                ));
            } else if let Some(why) = self
                .schemas
                .get(path)
                .and_then(|read| read.compiled.as_ref().err())
                .cloned()
            {
                self.problems.push(Problem::new(file, pointer, why));
            }
        }
    }

    /// Check that every `workflows.triggers[].require_workflows` entry resolves to a valid workflow version.
    fn check_triggers(&mut self) {
        let triggers = self.config.triggers.clone();
        for (i, trigger) in triggers.iter().enumerate() {
            for (j, wf_ref) in trigger.require_workflows.iter().enumerate() {
                let pointer = format!("/workflows/triggers/{i}/require_workflows/{j}");
                if !self.versions.contains_key(&wf_ref.0) {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        pointer,
                        format!(
                            "trigger `{}` names workflow `{}` which is not defined under `{}`",
                            trigger.id,
                            wf_ref.0,
                            self.config.root.as_deref().unwrap_or_default()
                        ),
                    ));
                } else if self.broken.contains(&wf_ref.0) {
                    self.problems.push(Problem::new(
                        "canon.yaml",
                        pointer,
                        format!(
                            "trigger `{}` names workflow `{}` which does not pass `canon workflows check`",
                            trigger.id, wf_ref.0
                        ),
                    ));
                }
            }
        }
    }

    /// The compiled schema `spec` names, with the path naming it; `None` when it names none. A step of an effective
    /// version always has its schema compiled.
    pub fn evidence_schema<'a>(
        &'a self,
        spec: &'a EvidenceSpec,
    ) -> Option<(&'a str, &'a jsonschema::Validator)> {
        let path = spec.schema.as_deref()?;
        let validator = self.schemas.get(path)?.compiled.as_ref().ok()?;
        Some((path, validator))
    }

    /// The lock text with a line for every version (and its schemas, and the scale file) not yet locked, and the
    /// versions it adds a line for; `None` when nothing is to add.
    pub fn lock_appended(&self) -> Option<(String, Vec<String>)> {
        let mut missing: Vec<(String, String)> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for version in self.versions.values() {
            let before = missing.len();
            for LockLine { key, digest, .. } in self.lock_lines(version) {
                if digest != MISSING && self.lock_state(&key, digest) == LockState::Unlocked {
                    missing.push((key, digest.to_string()));
                }
            }
            if missing.len() > before {
                keys.push(version.key.clone());
            }
        }
        if let Some(Scale {
            key: Some(key),
            digest,
            ..
        }) = &self.scale
        {
            if self.lock_state(key, digest) == LockState::Unlocked {
                missing.push((key.clone(), digest.clone()));
                keys.push(key.clone());
            }
        }
        if missing.is_empty() {
            return None;
        }
        let mut text = self.lock.text.clone();
        if text.is_empty() {
            text.push_str("# canon workflows lock: the digest of every published workflow and scale version.\n# Written by `canon workflows lock` only; a line is never rewritten. Commit it with the definitions.\n");
        } else if !text.ends_with('\n') {
            text.push('\n');
        }
        for (key, digest) in &missing {
            text.push_str(&format!("{key} {digest}\n"));
        }
        Some((text, keys))
    }
}

/// A branch of a splitting step: the `next` that starts it, and its required steps in canonical order.
type Branch<'a> = (&'a str, Vec<&'a str>);

/// The splitting steps of `effective` (two or more `next`) with their separate branches that each hold a required step.
///
/// A branch holds every step reached from one `next` without passing the splitting step or an earlier step, one every
/// path from the first step to the splitting step passes. Only a branch that holds a terminal step is judged: one that
/// cannot end is a loop. Two branches are separate when they share no step. Every `next` names a step of `effective`.
fn separate_required_branches(effective: &Effective) -> Vec<(&Step, Vec<Branch<'_>>)> {
    let Some(first) = effective.steps.first() else {
        return Vec::new();
    };
    let splits: Vec<&Step> = effective
        .steps
        .iter()
        .filter(|step| step.next.len() > 1)
        .collect();
    if splits.is_empty() {
        return Vec::new();
    }
    let steps: BTreeMap<&str, &Step> = effective
        .steps
        .iter()
        .map(|step| (step.id.as_str(), step))
        .collect();
    let mut found = Vec::new();
    for split in splits {
        let mut wall: BTreeSet<&str> = steps
            .keys()
            .copied()
            .filter(|&id| {
                id != split.id
                    && !walk(&steps, &first.id, &BTreeSet::from([id])).contains(split.id.as_str())
            })
            .collect();
        wall.insert(&split.id);
        let judged: Vec<(&str, BTreeSet<&str>, Vec<&str>)> = split
            .next
            .iter()
            .map(|start| (start.as_str(), walk(&steps, start, &wall)))
            .filter(|(_, held)| held.iter().any(|id| steps[id].next.is_empty()))
            .map(|(start, held)| {
                let required = effective
                    .steps
                    .iter()
                    .filter(|step| {
                        !step.skippable
                            && step.not_needed_when.is_none()
                            && held.contains(step.id.as_str())
                    })
                    .map(|step| step.id.as_str())
                    .collect();
                (start, held, required)
            })
            .collect();
        let at_fault: Vec<Branch<'_>> = judged
            .iter()
            .filter(|(_, held, required)| {
                !required.is_empty()
                    && judged
                        .iter()
                        .any(|(_, other, others)| !others.is_empty() && held.is_disjoint(other))
            })
            .map(|(start, _, required)| (*start, required.clone()))
            .collect();
        if !at_fault.is_empty() {
            found.push((split, at_fault));
        }
    }
    found
}

/// The steps `from` waits for along `requires`, directly or through others.
fn waits_for<'a>(effective: &'a Effective, from: &'a Step) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<&str> = from.requires.iter().map(String::as_str).collect();
    while let Some(id) = todo.pop() {
        if seen.insert(id) {
            if let Some(step) = effective.step(id) {
                todo.extend(step.requires.iter().map(String::as_str));
            }
        }
    }
    seen
}

/// The steps reached from `start` (itself included) along `next` without entering a step of `wall`.
fn walk<'a>(
    steps: &BTreeMap<&'a str, &'a Step>,
    start: &'a str,
    wall: &BTreeSet<&str>,
) -> BTreeSet<&'a str> {
    let mut reached = BTreeSet::new();
    let mut todo = vec![start];
    while let Some(id) = todo.pop() {
        if !wall.contains(id) && reached.insert(id) {
            todo.extend(steps[id].next.iter().map(String::as_str));
        }
    }
    reached
}

/// Whether `sender`'s `handsTo` names `step` of `workflow`.
fn hands_to(sender: &Step, workflow: &str, step: &str) -> bool {
    sender
        .hands_to
        .iter()
        .any(|h| h.workflow == workflow && h.step == step)
}

/// A JSON Pointer token of `key` (RFC 6901).
pub(crate) fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn sorted_entries(dir: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut entries: Vec<(String, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().to_string(),
                entry.path(),
            )
        })
        .collect();
    entries.sort();
    Ok(entries)
}

/// `bytes` as a document of `schema`: its schema violations as problems, and the parsed value when there are none.
fn parse_file<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    file: &str,
    schema: crate::file_schema::File,
    problems: &mut Vec<Problem>,
) -> Option<T> {
    let yaml: serde_yaml::Value = match serde_yaml::from_slice(bytes) {
        Ok(yaml) => yaml,
        Err(e) => {
            problems.push(Problem::new(file, "", format!("not YAML: {e}")));
            return None;
        }
    };
    let violations = crate::file_schema::yaml_value_violations(schema, yaml.clone());
    if !violations.is_empty() {
        for violation in violations {
            problems.push(Problem::new(file, violation.pointer, violation.message));
        }
        return None;
    }
    match serde_yaml::from_value::<T>(yaml) {
        Ok(value) => Some(value),
        Err(e) => {
            problems.push(Problem::new(file, "", e.to_string()));
            None
        }
    }
}

fn read_lock(repo: &Path, problems: &mut Vec<Problem>) -> Result<Lock, CliError> {
    let text = match canon_store::eio::read_to_string(repo.join(LOCK_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Lock::default()),
        Err(e) => {
            return Err(crate::read_cause::repo_error(format!(
                "{LOCK_FILE} could not be read: {e}"
            )))
        }
    };
    let mut entries = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(key), Some(digest), None)
                if digest.len() == 71
                    && digest.starts_with("sha256:")
                    && digest[7..]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) =>
            {
                if entries
                    .insert(key.to_string(), digest.to_string())
                    .is_some()
                {
                    problems.push(Problem::new(
                        LOCK_FILE,
                        "",
                        format!("line {}: `{key}` is locked twice", n + 1),
                    ));
                }
            }
            _ => problems.push(Problem::new(
                LOCK_FILE,
                "",
                format!(
                    "line {}: not `<id>@<version> sha256:<64 hex digits>`",
                    n + 1
                ),
            )),
        }
    }
    Ok(Lock { entries, text })
}

/// One cycle of `edges`, as its nodes in order, when there is one.
fn find_cycle(
    edges: &BTreeMap<(String, String), Vec<(String, String)>>,
) -> Option<Vec<(String, String)>> {
    fn visit(
        node: &(String, String),
        edges: &BTreeMap<(String, String), Vec<(String, String)>>,
        done: &mut BTreeSet<(String, String)>,
        path: &mut Vec<(String, String)>,
    ) -> Option<Vec<(String, String)>> {
        if let Some(at) = path.iter().position(|n| n == node) {
            return Some(path[at..].to_vec());
        }
        if done.contains(node) {
            return None;
        }
        path.push(node.clone());
        for next in edges.get(node).into_iter().flatten() {
            if let Some(cycle) = visit(next, edges, done, path) {
                return Some(cycle);
            }
        }
        path.pop();
        done.insert(node.clone());
        None
    }
    let mut done = BTreeSet::new();
    for node in edges.keys() {
        let mut path = Vec::new();
        if let Some(cycle) = visit(node, edges, &mut done, &mut path) {
            return Some(cycle);
        }
    }
    None
}

/// A refusal whose registry code (`<SUBJECT>_<CONDITION>`) carries the brief's name for the case as its reason:
/// `WORKFLOW_NOT_FOUND` with reason `WORKFLOW_UNKNOWN`, `WORKFLOW_STEP_CONFLICT` with `WORKFLOW_STEP_OUT_OF_ORDER`, ...
pub fn refusal(code: &'static str, reason: &'static str, message: impl Into<String>) -> CliError {
    crate::cli_error::refused(code, message).reason(reason)
}
