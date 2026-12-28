//! `canon workflows check`: the lock state of every defined version, the report and its lines.

use std::path::Path;

use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, LockState, Problem, LOCK_FILE};
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;

// ------------------------------------------------------------------------------------------------ check

/// One version's lock state.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionState {
    /// `<id>@<version>`, or `scale:<version>` for the scale file.
    pub workflow: String,
    pub file: String,
    pub digest: String,
    /// `locked`, `unlocked` or `changed`.
    pub lock: String,
    /// The digest the lock holds, when it holds another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_digest: Option<String>,
}

/// `canon workflows check`: the problems, the warnings, and each version's lock state.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowCheckReport {
    /// Whether canon.yaml names a `workflows.root`.
    pub configured: bool,
    /// How many workflow versions are defined.
    pub workflows: usize,
    /// How many steps their effective definitions have together.
    pub steps: usize,
    pub versions: Vec<VersionState>,
    /// Every problem, with its file and JSON Pointer.
    pub problems: Vec<Problem>,
    /// What a version locked as it stands is reported for, with its file and JSON Pointer: nothing is refused.
    pub warnings: Vec<Problem>,
}

impl crate::reports::Report for WorkflowCheckReport {}

/// Every version and its lock state, in the order `canon workflows check` prints them.
pub fn version_states(defs: &Definitions) -> Vec<VersionState> {
    defs.lock_states()
        .into_iter()
        .map(|(workflow, file, digest, state)| VersionState {
            workflow,
            file,
            digest,
            lock: state.as_str().to_string(),
            locked_digest: match state {
                LockState::Changed { locked } => Some(locked),
                _ => None,
            },
        })
        .collect()
}

/// The report of `canon workflows check` (and of a refused `canon workflows lock`).
pub fn check_report(defs: &Definitions) -> WorkflowCheckReport {
    WorkflowCheckReport {
        configured: defs.configured,
        workflows: defs.versions.len(),
        steps: defs.effective.values().map(|e| e.steps.len()).sum(),
        versions: version_states(defs),
        problems: defs.problems.clone(),
        warnings: defs
            .warnings
            .iter()
            .chain(&defs.condition_warnings)
            .chain(&defs.skip_warnings)
            .cloned()
            .collect(),
    }
}

/// `canon workflows check` (module doc). Exit 0 clean (or not configured), 1 problems, 2 a version not locked as it
/// stands.
pub fn run_check(repo: &Path, json: bool) -> u8 {
    const CMD: &str = "canon workflows check";
    let repo = resolve_repo_root(repo);
    let defs = match Definitions::load(&repo) {
        Ok(defs) => defs,
        Err(error) => return error.emit(CMD, json),
    };
    let report = check_report(&defs);
    if !defs.configured {
        crate::say!(
            json,
            "canon workflows check: workflows are not configured (canon.yaml names no `workflows.root`)"
        );
        if json {
            crate::json_out::data("workflows check", &report);
        }
        return 0;
    }
    for problem in &report.problems {
        crate::say!(json, "{}", problem.line());
    }
    for (code, warnings) in [
        ("WORKFLOW_BRANCHES_REQUIRED", &defs.warnings),
        ("WORKFLOW_CONDITION_UNCHECKED", &defs.condition_warnings),
        ("WORKFLOW_SKIP_UNCHECKED", &defs.skip_warnings),
    ] {
        for warning in warnings {
            crate::json_out::warn(
                code,
                format!(
                    "canon workflows check: warning: {}{}",
                    warning.line(),
                    crate::served::within(&warning.file)
                ),
            );
        }
    }
    for version in &report.versions {
        if version.lock != "locked" {
            crate::say!(
                json,
                "{} {} ({})",
                version.lock,
                version.workflow,
                version.file
            );
        }
    }
    if !report.problems.is_empty() {
        return crate::cli_error::failed("WORKFLOW_CHECK_FAILED", format!("{} problem(s) in the workflow definitions", report.problems.len()))
            .hint(atip::Hint::text("fix each problem data.problems names (file and JSON Pointer), then run `canon workflows check` again"))
            .emit_with_data(CMD, json, &report);
    }
    if let Some(changed) = report.versions.iter().find(|v| v.lock == "changed") {
        return super::define::refusal("WORKFLOW_LOCK_CONFLICT", "WORKFLOW_CHANGED", format!("{} (`{}`) has digest {}, but {LOCK_FILE} locked it at {}: a published version never changes", changed.file, changed.workflow, changed.digest, changed.locked_digest.as_deref().unwrap_or_default()))
            .hint(atip::Hint::text(format!("restore {} and put the change in a new version file (a new rule in a new schema file it names), then run `canon workflows lock`", super::define::restore(&changed.file))))
            .emit(CMD, json);
    }
    let unlocked: Vec<&str> = report
        .versions
        .iter()
        .filter(|v| v.lock == "unlocked")
        .map(|v| v.workflow.as_str())
        .collect();
    if !unlocked.is_empty() {
        return super::define::refusal(
            "WORKFLOW_LOCK_REQUIRED",
            "WORKFLOW_UNLOCKED",
            format!(
                "{} well-formed version(s) have no line in {LOCK_FILE}: {}",
                unlocked.len(),
                unlocked.join(", ")
            ),
        )
        .hint(atip::Hint::text(crate::served::or(
            "run `canon workflows lock` and commit .canon/workflows.lock with the definitions",
            "run `canon workflows lock`",
        )))
        .emit(CMD, json);
    }
    crate::say!(
        json,
        "canon workflows check: {} workflow(s), {} step(s): well formed and locked",
        report.workflows,
        report.steps
    );
    if json {
        crate::json_out::data("workflows check", &report);
    }
    0
}
