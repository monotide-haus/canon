//! What `canon inventory sync` prints: the human lines and the JSON report.

use super::sync::SyncOutcome;

/// `canon inventory sync`'s stdout — one block per configured root.
pub fn format_human(outcome: &SyncOutcome) -> String {
    let mut out = String::new();
    for root in &outcome.roots {
        if root.is_clean() {
            let removed = if root.removed > 0 {
                format!(
                    " ({} marking scenario(s) no longer in any feature file as removed)",
                    root.removed
                )
            } else {
                String::new()
            };
            let verb = if outcome.dry_run {
                "would be written"
            } else {
                "written"
            };
            out.push_str(&format!(
                "canon inventory sync: root `{}` ({}) — {} scenario(s) scanned, {} record(s) {verb}{removed}\n",
                root.id,
                root.root.display(),
                root.scanned,
                root.written
            ));
        } else {
            out.push_str(&format!(
                "canon inventory sync: root `{}` ({}) — ABORTED, {} violation(s), {} sync error(s), 0 record(s) written\n",
                root.id,
                root.root.display(),
                root.violations.len(),
                root.sync_errors.len()
            ));
            for v in &root.violations {
                out.push_str(&format!(
                    "  [{}] {} — {}\n",
                    v.class.as_str(),
                    v.path.display(),
                    v.detail
                ));
            }
            for e in &root.sync_errors {
                out.push_str(&format!("  [duplicate-scenario] {e}\n"));
            }
        }
        for path in &root.left_out {
            out.push_str(&format!(
                "  [left-out] {} — no scenario yet, so it is not indexed; add its first with `canon scenarios create`\n",
                path.display()
            ));
        }
        // Fail-soft tag diagnostics are printed for any root that reached
        // materialization, whether or not it also wrote records.
        for d in &root.tag_diagnostics {
            out.push_str(&format!("  [tag] {d}\n"));
        }
    }
    out
}

/// One spec root of `canon inventory sync`'s report.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InventoryRootReport<'a> {
    pub id: &'a str,
    pub root: String,
    pub clean: bool,
    pub scanned: usize,
    pub written: usize,
    pub removed: usize,
    /// The format violations that aborted the root.
    pub violations: Vec<crate::fmt::ViolationEntry<'a>>,
    pub sync_errors: Vec<String>,
    /// The feature files with no scenario yet, relative to the root: they are not indexed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    pub tag_diagnostics: Vec<String>,
}

/// `canon inventory sync`'s report (`InventorySyncReport`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InventorySyncReport<'a> {
    /// True when `--dry-run` previewed the run without writing.
    pub dry_run: bool,
    pub clean: bool,
    pub total_written: usize,
    pub roots: Vec<InventoryRootReport<'a>>,
}

impl crate::json_out::Report for InventorySyncReport<'_> {
    /// 1.1: `roots[].leftOut`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// The `--json` data for [`SyncOutcome`]: one entry per root, with the
/// violations and sync errors that aborted it.
pub fn format_json(outcome: &SyncOutcome) -> InventorySyncReport<'_> {
    let roots = outcome
        .roots
        .iter()
        .map(|root| InventoryRootReport {
            id: root.id.as_str(),
            root: root.root.display().to_string(),
            clean: root.is_clean(),
            scanned: root.scanned,
            written: root.written,
            removed: root.removed,
            violations: root
                .violations
                .iter()
                .map(crate::fmt::ViolationEntry::of)
                .collect(),
            sync_errors: root.sync_errors.clone(),
            left_out: root
                .left_out
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            tag_diagnostics: root.tag_diagnostics.clone(),
        })
        .collect();
    InventorySyncReport {
        dry_run: outcome.dry_run,
        clean: outcome.is_clean(),
        total_written: outcome.total_written(),
        roots,
    }
}
