//! `canon report [--repo <dir>] [--check] [--snapshot <dir>]` (S9
//! part2, tasks.md 3.1): the CLI surface over `canon-report`'s already-
//! shipped library API (`canon_report::{report, write_report,
//! check_report, snapshot}`, part1/part2's own `crates/canon-report`).
//! This module adds ONLY "resolve `--repo`'s `canon.yaml`-derived
//! [`canon_report::Roots`] + call the right library fn" — it never
//! re-implements rendering, digest, drift-checking, or Parquet-export
//! logic itself (design D1: `canon report` renders/exports the DuckDB
//! views S2 already computed, no second aggregation layer; every one
//! of those already lives in `canon-report`, reviewed clean at S9
//! part1's `beffc751`).
//!
//! # Roots resolution
//! `--repo` resolves through the same
//! [`crate::context::resolve_repo_root`] nearest-`canon.yaml`-ancestor
//! walk `canon retrieve`/`canon context`/`canon format`/`canon gate`
//! already use (design D7) — never a second root-resolution
//! convention. The DuckDB view-layer roots
//! ([`canon_report::Roots`]) resolve off that repo root exactly like
//! `crates/canon-report/src/bin/canon-report.rs`'s own defaults:
//! - git root — `.canon/ledger` ([`canon_gate::GateCtx::from_repo`]'s
//!   `ledger_root`, the SAME resolution `canon gate check` uses). A
//!   PRESENT `canon.yaml` whose `storage:` setting is unusable, or that
//!   still holds a removed placement key, or whose `learn:` section does
//!   not parse is a [`ReportConfigError`] (exit 2): rendering the default
//!   ledger instead would publish a report of a ledger the repo never
//!   named.
//! - learn root — `canon.yaml`'s `learn:` section
//!   (`canon_learn::LearnConfig`), `.canon/learn` when the file or the
//!   section is absent.
//! - progress db — `.canon/progress.db`, so the `task` and `run` records
//!   reach the report; an absent file is no rows.

use std::path::{Path, PathBuf};

use canon_gate::GateCtx;
use canon_learn::{LearnConfig, LearnError};
use canon_report::{ReportInputs, Roots};

use crate::context::resolve_repo_root;
use crate::stores::StoreCliError;

/// `<repo>/canon.yaml` is present but cannot resolve the report's
/// roots: its `storage:` setting is unusable (or it still holds a removed
/// placement key), or its `learn:` section does not parse.
#[derive(Debug, thiserror::Error)]
pub enum ReportConfigError {
    #[error(transparent)]
    Storage(#[from] StoreCliError),
    #[error("parsing `{}`: {source}", path.display())]
    Learn { path: PathBuf, source: LearnError },
    #[error("{}", canon_store::tier::progress_renamed_text(.0))]
    ProgressDb(canon_store::storage::ProgressDbRefusal),
}

impl ReportConfigError {
    /// The refusal `canon report` and `canon dashboard` print for this failure.
    pub fn to_cli_error(&self) -> crate::cli_error::CliError {
        match self {
            ReportConfigError::Storage(error) => crate::read_cause::store_cli_error(error),
            ReportConfigError::Learn { .. } => crate::read_cause::config_error(self.to_string()),
            ReportConfigError::ProgressDb(found) => crate::progress_db::refusal(found),
        }
    }
}

fn resolve_roots(repo: &Path) -> Result<Roots, ReportConfigError> {
    let canon_yaml = repo.join("canon.yaml");
    // The `storage:` setting first: a removed placement key or an unreadable
    // file is refused here, and once it has passed, the file is known to be
    // readable.
    if canon_yaml.exists() {
        crate::stores::read_storage(&canon_yaml)?;
    }
    // The report reads the progress database: its pre-0.51 name is refused before anything is read.
    canon_store::storage::require_current_progress_db(repo)
        .map_err(ReportConfigError::ProgressDb)?;
    let git_root = GateCtx::from_repo(repo).ledger_root;

    let learn_config = match std::fs::read_to_string(&canon_yaml) {
        Ok(text) => {
            LearnConfig::from_manifest(&text).map_err(|source| ReportConfigError::Learn {
                path: canon_yaml,
                source,
            })?
        }
        Err(_) => LearnConfig::default(),
    };
    let learn_root = repo.join(learn_config.root);

    Ok(Roots::new(git_root, learn_root)
        .with_progress_db(Some(repo.join(canon_store::storage::PROGRESS_DB))))
}

/// Resolves `--repo` (design D7 ancestor walk) and builds the
/// [`ReportInputs`] every `canon report` mode needs. Returns the
/// resolved repo root alongside the inputs — callers need it to
/// compute the default report path.
pub fn resolve_inputs(repo: &Path) -> Result<(PathBuf, ReportInputs), ReportConfigError> {
    let repo = resolve_repo_root(repo);
    let roots = resolve_roots(&repo)?;
    let inputs = ReportInputs::new(repo.clone(), roots);
    Ok((repo, inputs))
}

/// `<repo>/.canon/REPORT.md` — `canon-report`'s own conventional
/// default path ([`canon_report::render::DEFAULT_REPORT_PATH`]),
/// resolved against an already-`resolve_repo_root`-resolved `repo`.
pub fn default_report_path(repo: &Path) -> PathBuf {
    repo.join(canon_report::render::DEFAULT_REPORT_PATH)
}

/// `canon report build`'s write: [`canon_report::write_report`], except that a
/// report file already holding exactly these bytes is left alone and the run
/// is marked unchanged ([`crate::json_out::mark_unchanged`]).
pub fn build(inputs: &ReportInputs, report_path: &Path) -> Result<String, BuildError> {
    let content = canon_report::report(inputs).map_err(BuildError::Failed)?;
    if std::fs::read(report_path).is_ok_and(|held| held == content.as_bytes()) {
        crate::json_out::mark_unchanged();
        return Ok(content);
    }
    // The report is about to be written: a target that cannot take it is refused before the write.
    crate::write_mode::check_writable(report_path).map_err(|cause| {
        BuildError::Unavailable(crate::write_mode::unwritable(report_path, &cause))
    })?;
    let write = || -> std::io::Result<()> {
        if let Some(parent) = report_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(report_path, &content)
    };
    write().map_err(|e| BuildError::Failed(e.into()))?;
    Ok(content)
}

/// Why [`build`] wrote no report.
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// The report file cannot be written, known before anything was changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(crate::cli_error::CliError),
    /// The report could not be built or written.
    #[error(transparent)]
    Failed(canon_report::ReportError),
}

/// `canon report snapshot`'s write: [`canon_report::snapshot`], except that a
/// snapshot whose tables and source are what the directory already holds keeps
/// its manifest (and so its `generated_at`) byte for byte and is marked
/// unchanged ([`crate::json_out::mark_unchanged`]).
pub fn snapshot(
    inputs: &ReportInputs,
    dir: &Path,
) -> Result<canon_report::Manifest, canon_report::ReportError> {
    let manifest_path = dir.join("manifest.json");
    let held_manifest = std::fs::read(&manifest_path).ok();
    let held_tables: Vec<(PathBuf, Option<Vec<u8>>)> = canon_report::snapshot::SNAPSHOT_TABLES
        .iter()
        .map(|view| dir.join(format!("{view}.parquet")))
        .map(|path| {
            let bytes = std::fs::read(&path).ok();
            (path, bytes)
        })
        .collect();
    let manifest = canon_report::snapshot(inputs, dir)?;
    let Some(held_manifest) = held_manifest else {
        return Ok(manifest);
    };
    let without_time = |value: &mut serde_json::Value| {
        if let Some(object) = value.as_object_mut() {
            object.remove("generated_at");
        }
    };
    let (Ok(mut held), Ok(mut fresh)) = (
        serde_json::from_slice::<serde_json::Value>(&held_manifest),
        serde_json::to_value(&manifest),
    ) else {
        return Ok(manifest);
    };
    without_time(&mut held);
    without_time(&mut fresh);
    let same_tables = held_tables
        .iter()
        .all(|(path, held)| held.is_some() && std::fs::read(path).ok() == *held);
    if held == fresh && same_tables {
        std::fs::write(&manifest_path, held_manifest)?;
        crate::json_out::mark_unchanged();
    }
    Ok(manifest)
}

/// `canon report build`: where the report was written (`ReportBuildReport`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportBuildReport {
    /// The report file written.
    pub path: String,
}

impl crate::json_out::Report for ReportBuildReport {}

/// `canon report check`: whether the report file is current (`ReportCheckReport`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportCheckReport {
    /// `fresh`, `missing` or `drift`.
    pub state: &'static str,
    /// The report file compared.
    pub path: String,
}

impl crate::json_out::Report for ReportCheckReport {}

/// One parquet table a snapshot wrote.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotTable<'a> {
    pub table: &'a str,
    pub file: &'a str,
}

/// `canon report snapshot <dir>`: the tables written (`ReportSnapshotReport`).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportSnapshotReport<'a> {
    pub directory: String,
    pub tables: Vec<SnapshotTable<'a>>,
}

impl crate::json_out::Report for ReportSnapshotReport<'_> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_roots_defaults_to_the_canon_ledger_learn_progress_convention_with_no_canon_yaml() {
        let dir = tempfile::tempdir().unwrap();
        let roots = resolve_roots(dir.path()).unwrap();
        assert_eq!(roots.git_root, dir.path().join(".canon/ledger"));
        assert_eq!(roots.learn_root, dir.path().join(".canon/learn"));
        assert_eq!(
            roots.progress_db,
            Some(dir.path().join(".canon/progress.db"))
        );
    }

    #[test]
    fn resolve_roots_honors_canon_yaml_learn_root_override() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("canon.yaml"),
            "learn:\n  root: custom/learn\n",
        )
        .unwrap();
        let roots = resolve_roots(dir.path()).unwrap();
        assert_eq!(roots.learn_root, dir.path().join("custom/learn"));
    }

    /// A present canon.yaml that still carries a removed placement key refuses,
    /// instead of reporting on the default ledger.
    #[test]
    fn resolve_roots_refuses_a_removed_placement_key() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("canon.yaml"),
            "tiers:\n  local: { backend: git, root: .canon/ledger }\n",
        )
        .unwrap();
        let err = resolve_roots(dir.path()).unwrap_err();
        assert!(matches!(err, ReportConfigError::Storage(_)), "{err:?}");
    }

    /// A `storage:` setting that parses but a `learn:` section that does not is
    /// refused too, never resolved to `.canon/learn`.
    #[test]
    fn resolve_roots_refuses_a_malformed_learn_section() {
        let dir = tempfile::tempdir().unwrap();
        let canon_yaml = dir.path().join("canon.yaml");
        std::fs::write(&canon_yaml, "learn:\n  roles: [\"Not A Role\"]\n").unwrap();
        let err = resolve_roots(dir.path()).unwrap_err();
        assert!(matches!(err, ReportConfigError::Learn { .. }), "{err:?}");
    }

    #[test]
    fn default_report_path_is_canon_report_md_under_the_repo_root() {
        let repo = PathBuf::from("/some/repo");
        assert_eq!(
            default_report_path(&repo),
            PathBuf::from("/some/repo/.canon/REPORT.md")
        );
    }
}
