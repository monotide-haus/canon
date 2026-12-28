//! 0.58b format cutover gate, crash-safe migration journal, and full 0.58 format migration (F1, F2, F3).
//!
//! - **F1 (Admission gate):** Ordinary commands refuse with `MIGRATION_REQUIRED` when `.canon/format`
//!   is absent/stale and any unmigrated item exists across the three surfaces (tracked ledger/archive/
//!   briefs/relay/strategies, or local `.canon/progress.db`), and refuse
//!   with `MIGRATION_CONFLICT` (`MIGRATION_IN_PROGRESS`) whenever `.canon/migrate/journal.json` records
//!   an unfinished migration. A clean repo lacking only
//!   `.canon/format` requires no migration and writes `.canon/format` on the next write.
//! - **F2 (Full migration):** Pre-checks git working-tree cleanliness, `_staging`,
//!   relayed quote validity, and record fixity; upgrades ledger, archive, and SQLite `progress.db`
//!   records to 0.58b generations; retires SSH approval artifacts across tracked, local-only, and
//!   bytes-unavailable sources; folds legacy `Approved:` lines and `approval-relay.json` into a
//!   deterministic `change_state` `supersedes` chain; runs transitive `old_to_new` reference closure;
//!   emits `fixity check` and `migration` `preservation_event` records stamped with the time of the run; verifies
//!   digests, counts, and pre/post approval equivalence (`APPROVAL_STATE_CHANGED`); and writes
//!   `.canon/format` last.
//! - **F3 (Crash-safe journal, resume, abort, backup cleanup, progress restore):** Persists atomic
//!   fsynced journal state in `.canon/migrate/journal.json`, reconciles the three file sets on every
//!   resume/abort (`PLAN_STALE` / `JOURNAL_MISMATCH` on external edits), supports `--abort`,
//!   `--prune-backup` and `--restore-progress`.

mod abort;
mod admission;
mod approval_state;
mod approved_lines;
mod build;
mod command;
mod digests;
mod dispatch;
mod execute;
mod files;
mod format_marker;
mod git_state;
mod journal;
mod plan;
mod restore_progress;
mod rewrite;
mod ssh_retire;
mod unmigrated;
mod upgrade;

pub use abort::{run_abort, run_prune_backup};
pub use admission::{check_admission, refuse_if_unmigrated, refuses_in_unmigrated_repo};
pub use build::build_plan;
pub use dispatch::{maybe_resume_active_journal, maybe_run, maybe_run_layout, run_served};
pub use format_marker::{
    ensure_format_marker_if_clean, ensure_format_marker_if_clean_for_call, read_format_marker,
    refuse_if_newer_format, write_format_marker,
};
pub use journal::{
    read_journal, FileIntentState, FileOpKind, JournalFileIntent, JournalState, MigrateJournal,
    SqliteRowFingerprint,
};
pub use plan::{EffectiveApprovalState, Plan058b, PlannedWrite};
pub use restore_progress::run_restore_progress;
pub use unmigrated::find_unmigrated_item;

use schemars::JsonSchema;
use serde::Serialize;

/// Typed JSON report for 0.58b migration operations (preview, commit, abort, prune-backup, restore-progress).
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Migrate058bReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aborted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_files: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_progress_rows: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pruned: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_upgrades: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_approvals_folded: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_retirements: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sqlite_upgrades: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references_rewritten: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_files_removed: Option<usize>,
}

impl crate::json_out::Report for Migrate058bReport {}
