//! `canon workflows show`: a version as written, or its effective steps.

use std::path::Path;

use schemars::JsonSchema;
use serde::Serialize;

use super::define::{Definitions, Step};
use super::roles::{RoleRule, SeparateGroup};
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;

// ------------------------------------------------------------------------------------------------ get

/// `canon workflows get`: a version as written, or its effective steps.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowShowReport {
    pub workflow: String,
    pub file: String,
    /// `locked`, `unlocked` or `changed`.
    pub lock: String,
    /// Whether `steps` are the effective steps (`--effective`) rather than the file's own entries.
    pub effective: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extends: Option<String>,
    /// The versions the effective definition is composed of, the root ancestor first.
    pub chain: Vec<String>,
    /// With `--effective`, the effective steps, every default and composition applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
    /// With `--effective`, who may write the workflow roles: the rules of every version of `chain`, each with the version
    /// it comes from.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<RoleRule>,
    /// With `--effective`, the groups of workflow roles no actor or session may hold two of in one change, likewise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub separate: Vec<SeparateGroup>,
    /// Without `--effective`, the file's step entries as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<canon_model::files::workflow::StepEntry>>,
}

impl crate::reports::Report for WorkflowShowReport {
    /// 1.1 (0.62): the optional `roles` and `separate`, and `schema` in a step's evidence.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon workflows get <ID> [--effective]`.
pub fn run_get(repo: &Path, workflow: &str, effective: bool, json: bool) -> u8 {
    const CMD: &str = "canon workflows get";
    let repo = resolve_repo_root(repo);
    let defs = match Definitions::load(&repo) {
        Ok(defs) => defs,
        Err(error) => return error.emit(CMD, json),
    };
    let Some(version) = defs.versions.get(workflow) else {
        return match defs.resolve(workflow) {
            Err(error) => error.field("id").emit(CMD, json),
            Ok(_) => 0,
        };
    };
    let lock = defs.standing(version).state;
    let resolved = defs.effective.get(workflow);
    if effective && resolved.is_none() {
        return match defs.resolve(workflow) {
            Err(error) => error.field("id").emit(CMD, json),
            Ok(_) => 0,
        };
    }
    let (steps, entries) = if effective {
        (resolved.map(|e| e.steps.clone()), None)
    } else {
        (None, version.def.as_ref().map(|d| d.steps.clone()))
    };
    let (roles, separate) = resolved
        .filter(|_| effective)
        .map_or_default(|e| (e.rules.roles.clone(), e.rules.separate.clone()));
    let report = WorkflowShowReport {
        workflow: workflow.to_string(),
        file: version.file.clone(),
        lock: lock.as_str().to_string(),
        effective,
        extends: version.def.as_ref().and_then(|d| d.extends.clone()),
        chain: resolved.map_or_else(|| vec![workflow.to_string()], |e| e.chain.clone()),
        steps,
        roles,
        separate,
        entries,
    };
    if json {
        crate::json_out::data("workflows get", &report);
        return 0;
    }
    println!(
        "{workflow} — {} ({}, {})",
        version.def.as_ref().map_or_default(|d| d.title.as_str()),
        version.file,
        report.lock
    );
    if report.chain.len() > 1 {
        println!("  composed of: {}", report.chain.join(" → "));
    }
    if effective {
        for step in resolved.map_or_default(|e| e.steps.as_slice()) {
            print_step(step);
        }
        for rule in &report.roles {
            println!(
                "  roles.{}: {}  (from {})",
                rule.role,
                rule.asks(),
                rule.defined_in
            );
        }
        for group in &report.separate {
            println!(
                "  separate: {}  (from {})",
                group.roles.join(", "),
                group.defined_in
            );
        }
    } else if let Some(def) = &version.def {
        for entry in &def.steps {
            let what = if entry.remove == Some(true) {
                " (remove)"
            } else if entry.override_ == Some(true) {
                " (override)"
            } else {
                ""
            };
            println!(
                "  {}{what}: {}",
                entry.id,
                entry.title.as_deref().unwrap_or_default()
            );
        }
    }
    0
}

fn print_step(step: &Step) {
    println!(
        "  {} — {}  [evidence: {}{}{}]",
        step.id,
        step.title,
        step.evidence.kind,
        if step.evidence.required {
            ", required"
        } else {
            ""
        },
        if step.skippable { "; skippable" } else { "" }
    );
    if let Some(when) = &step.not_needed_when {
        match (&when.key, &when.equals) {
            (Some(key), Some(equals)) => println!(
                "      not needed when: every receipt of {} holds {equals} under {key}",
                when.step
            ),
            _ => println!("      not needed when: {} is done", when.step),
        }
    }
    println!(
        "      requires: {}  next: {}{}",
        if step.requires.is_empty() {
            "-".to_string()
        } else {
            step.requires.join(", ")
        },
        if step.next.is_empty() {
            "(terminal)".to_string()
        } else {
            step.next.join(", ")
        },
        if step.defined_in.is_empty() {
            String::new()
        } else {
            format!("  (from {})", step.defined_in)
        }
    );
    if !step.role.is_empty() {
        println!("      role: {}", step.role.join(", "));
    }
    if step.verify.is_some() {
        println!("      verify: {}", step.verify_roles().join(", "));
    }
    for hand in &step.hands_to {
        println!(
            "      hands {} to {}:{}",
            hand.output, hand.workflow, hand.step
        );
    }
}
