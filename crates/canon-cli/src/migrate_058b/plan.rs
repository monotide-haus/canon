//! The migration plan, how it is persisted for a resume, and the plan of the layout stage.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use canon_model::paths;
use canon_store::atomic::write_atomic;
use canon_store::tier::RowRekey;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use sha2::Digest as _;
use sha2::Sha256;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::format_marker::read_format_marker;
use super::journal::SqliteRowFingerprint;
use crate::cli_error::CliError;
use crate::cli_error::refused;
use crate::migrate_layout;
use crate::safety::Effect;

// ============================================================================
// Part C: Full 0.58b Planner & Executor (F2)
// ============================================================================

/// Planned file mutation.
#[derive(Debug, Clone)]
pub struct PlannedWrite {
    pub rel_path: String,
    pub bytes: Vec<u8>,
}

/// Complete deterministic 0.58b migration plan.
#[derive(Debug, Clone)]
pub struct Plan058b {
    pub plan_digest: String,
    pub needs_work: bool,
    pub record_upgrades: usize,
    pub brief_approvals_folded: usize,
    pub ssh_retirements: usize,
    pub sqlite_upgrades: usize,
    pub relay_files_removed: usize,
    pub references_rewritten: usize,
    pub format_marker_needed: bool,
    pub gitignore_needed: bool,
    pub writes: Vec<PlannedWrite>,
    pub removals: Vec<String>,
    pub sqlite_rekeys: Vec<RowRekey>,
    pub sqlite_before_rows: Vec<SqliteRowFingerprint>,
    pub sqlite_after_rows: Vec<SqliteRowFingerprint>,
    pub pre_approval_states: BTreeMap<String, EffectiveApprovalState>,
    pub summary_effects: Vec<Effect>,
    /// Set for the layout stage ([`migrate_layout`]): the fingerprint of the records, the same before and after.
    pub layout: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectiveApprovalState {
    Missing,
    Bound(String),
    Changed(String),
    Unbound,
    Reopened,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedWrite {
    rel_path: String,
    payload_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedRowRekey {
    from: (String, String, String),
    to: (String, String, String),
    body: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedPlan058b {
    schema: u32,
    plan_digest: String,
    needs_work: bool,
    record_upgrades: usize,
    brief_approvals_folded: usize,
    ssh_retirements: usize,
    sqlite_upgrades: usize,
    relay_files_removed: usize,
    references_rewritten: usize,
    format_marker_needed: bool,
    gitignore_needed: bool,
    writes: Vec<PersistedWrite>,
    removals: Vec<String>,
    sqlite_rekeys: Vec<PersistedRowRekey>,
    sqlite_before_rows: Vec<SqliteRowFingerprint>,
    sqlite_after_rows: Vec<SqliteRowFingerprint>,
    pre_approval_states: BTreeMap<String, EffectiveApprovalState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
}

pub(crate) fn save_persisted_plan(repo: &Path, plan: &Plan058b) -> Result<(), CliError> {
    let persisted = PersistedPlan058b {
        schema: 1,
        plan_digest: plan.plan_digest.clone(),
        needs_work: plan.needs_work,
        record_upgrades: plan.record_upgrades,
        brief_approvals_folded: plan.brief_approvals_folded,
        ssh_retirements: plan.ssh_retirements,
        sqlite_upgrades: plan.sqlite_upgrades,
        relay_files_removed: plan.relay_files_removed,
        references_rewritten: plan.references_rewritten,
        format_marker_needed: plan.format_marker_needed,
        gitignore_needed: plan.gitignore_needed,
        writes: plan
            .writes
            .iter()
            .map(|w| PersistedWrite {
                rel_path: w.rel_path.clone(),
                payload_base64: BASE64_STANDARD.encode(&w.bytes),
            })
            .collect(),
        removals: plan.removals.clone(),
        sqlite_rekeys: plan
            .sqlite_rekeys
            .iter()
            .map(|r| PersistedRowRekey {
                from: r.from.clone(),
                to: r.to.clone(),
                body: r.body.clone(),
            })
            .collect(),
        sqlite_before_rows: plan.sqlite_before_rows.clone(),
        sqlite_after_rows: plan.sqlite_after_rows.clone(),
        pre_approval_states: plan.pre_approval_states.clone(),
        layout: plan.layout.clone(),
    };
    let bytes = serde_json::to_vec(&persisted)
        .map_err(|e| refused("WRITE_FAILED", format!("cannot encode migration plan: {e}")))?;
    let path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    write_atomic(&path, &bytes).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("cannot write `{}`: {e}", path.display()),
        )
    })
}

pub(crate) fn load_persisted_plan(
    repo: &Path,
    expected_digest: &str,
) -> Result<Plan058b, CliError> {
    let path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    let bytes = fs::read(&path).map_err(|e| {
        refused(
            "PLAN_STALE",
            format!(
                "cannot read persisted migration plan `{}` for resume: {e}",
                path.display()
            ),
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    let persisted: PersistedPlan058b = serde_json::from_slice(&bytes).map_err(|e| {
        refused(
            "PLAN_STALE",
            format!(
                "persisted migration plan `{}` is corrupt: {e}",
                path.display()
            ),
        )
        .reason("JOURNAL_MISMATCH")
    })?;
    if persisted.plan_digest != expected_digest {
        return Err(refused(
            "PLAN_STALE",
            format!(
                "persisted plan digest `{}` does not match journal plan digest `{expected_digest}`",
                persisted.plan_digest
            ),
        )
        .reason("JOURNAL_MISMATCH"));
    }
    let mut writes = Vec::with_capacity(persisted.writes.len());
    for w in persisted.writes {
        let decoded = BASE64_STANDARD.decode(&w.payload_base64).map_err(|e| {
            refused(
                "PLAN_STALE",
                format!(
                    "corrupt base64 payload for `{}` in persisted plan: {e}",
                    w.rel_path
                ),
            )
            .reason("JOURNAL_MISMATCH")
        })?;
        writes.push(PlannedWrite {
            rel_path: w.rel_path,
            bytes: decoded,
        });
    }
    let mut summary_effects = Vec::new();
    if persisted.layout.is_some() {
        summary_effects.push(Effect::record("rewrite", "record files").detail(format!(
            "{} file(s) written, {} removed; the rest of the run that was cut off",
            writes.len(),
            persisted.removals.len()
        )));
    } else {
        for w in &writes {
            summary_effects.push(Effect::path("write", w.rel_path.clone()));
        }
        for r in &persisted.removals {
            summary_effects.push(Effect::path("delete", r.clone()));
        }
    }
    if persisted.sqlite_upgrades > 0 {
        summary_effects.push(
            Effect::record("rewrite", format!("sqlite:{}", paths::PROGRESS_DB_FILE)).detail(
                format!(
                    "{} legacy progress row(s) upgraded to 0.58b",
                    persisted.sqlite_upgrades
                ),
            ),
        );
    }
    Ok(Plan058b {
        plan_digest: persisted.plan_digest,
        needs_work: persisted.needs_work,
        record_upgrades: persisted.record_upgrades,
        brief_approvals_folded: persisted.brief_approvals_folded,
        ssh_retirements: persisted.ssh_retirements,
        sqlite_upgrades: persisted.sqlite_upgrades,
        relay_files_removed: persisted.relay_files_removed,
        references_rewritten: persisted.references_rewritten,
        format_marker_needed: persisted.format_marker_needed,
        gitignore_needed: persisted.gitignore_needed,
        writes,
        removals: persisted.removals,
        sqlite_rekeys: persisted
            .sqlite_rekeys
            .into_iter()
            .map(|r| RowRekey {
                from: r.from,
                to: r.to,
                body: r.body,
            })
            .collect(),
        sqlite_before_rows: persisted.sqlite_before_rows,
        sqlite_after_rows: persisted.sqlite_after_rows,
        pre_approval_states: persisted.pre_approval_states,
        summary_effects,
        layout: persisted.layout,
    })
}

impl Plan058b {
    /// The format the repository has once this is done.
    pub(crate) fn format(&self) -> &'static str {
        if self.layout.is_some() {
            paths::FORMAT_VERSION
        } else {
            migrate_layout::RECORDS_058
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.needs_work
    }
}

/// The plan of the layout stage ([`migrate_layout::plan`]) for the same journal, and `None` when it has nothing to do.
pub(crate) fn layout_plan(repo: &Path) -> Result<Option<Plan058b>, CliError> {
    let Some(planned) = migrate_layout::plan(repo)? else {
        return Ok(None);
    };
    let mut writes: Vec<PlannedWrite> = planned
        .writes
        .into_iter()
        .map(|(rel_path, bytes)| PlannedWrite { rel_path, bytes })
        .collect();
    let mut summary_effects = planned.effects;
    let attributes = canon_store::evidence_files::missing_attributes(repo).map_err(|e| {
        crate::read_cause::repo_error(format!(
            "cannot read `{}`: {e}",
            paths::RECORD_ATTRIBUTES_FILE
        ))
    })?;
    if let Some(text) = attributes {
        summary_effects.push(migrate_layout::attributes_effect());
        writes.push(PlannedWrite {
            rel_path: paths::RECORD_ATTRIBUTES_FILE.to_string(),
            bytes: text.into_bytes(),
        });
    }
    let format_marker_needed = read_format_marker(repo).as_deref() != Some(paths::FORMAT_VERSION);
    if format_marker_needed {
        writes.push(PlannedWrite {
            rel_path: paths::FORMAT_FILE.to_string(),
            bytes: format!("{}\n", paths::FORMAT_VERSION).into_bytes(),
        });
    }
    let mut hash = Sha256::new();
    for write in &writes {
        hash.update(format!("write {} ", write.rel_path));
        hash.update(Sha256::digest(&write.bytes));
    }
    for removal in &planned.removals {
        hash.update(format!("remove {removal}\n"));
    }
    Ok(Some(Plan058b {
        plan_digest: format!("sha256:{}", canon_model::hex_lower(hash.finalize())),
        needs_work: true,
        record_upgrades: 0,
        brief_approvals_folded: 0,
        ssh_retirements: 0,
        sqlite_upgrades: 0,
        relay_files_removed: 0,
        references_rewritten: 0,
        format_marker_needed,
        gitignore_needed: false,
        writes,
        removals: planned.removals,
        sqlite_rekeys: Vec::new(),
        sqlite_before_rows: Vec::new(),
        sqlite_after_rows: Vec::new(),
        pre_approval_states: BTreeMap::new(),
        summary_effects,
        layout: Some(planned.records),
    }))
}
