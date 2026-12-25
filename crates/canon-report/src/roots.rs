//! [`Roots`]: the rebindable physical-source roots
//! `canon_store::VIEWS_SQL` reads (`crates/canon-store/sql/views.sql`'s
//! own module header) — `canon-report`'s query driver ([`crate::query`])
//! sets these as env vars before every `duckdb -init` invocation:
//! `CANON_GIT_ROOT` (the ledger), `CANON_LEARN_ROOT` and the per-invocation
//! `CANON_PROGRESS_ROOT`.
//!
//! # Empty-glob seeding
//! DuckDB's `read_parquet(...)` (unlike `read_text(...)`, which
//! `stg_git_records` uses) hard-errors when its glob matches ZERO
//! files: a completely empty `CANON_LEARN_ROOT` (a fresh repo that has
//! never distilled a strategy/trajectory yet, an entirely normal early
//! state) would otherwise abort EVERY query, including ones that never
//! touch those views. [`Roots::seeded_in`] writes one zero-row
//! placeholder parquet file per empty learn store into a per-invocation
//! scratch directory (a report never writes into the repo it reads), at
//! the EXACT directory depth the store's own `read_parquet` glob expects
//! (`stg_strategy_items`/`stg_trajectories` —
//! `strategies|trajectories/*/*/*/*/*.parquet`, exactly FOUR directory
//! levels — `role/repo/area/hash`, `canon_learn::store::path::namespace_dir`'s
//! own shape — before the file). A seed at the WRONG depth still leaves
//! the glob matching zero files, so the glob always resolves, mirroring
//! this codebase's established "fail-soft on an empty/missing corpus,
//! never crash" posture. Never touches `CANON_GIT_ROOT` (`read_text`
//! already tolerates zero matches).
//!
//! # The sqlite progress db
//! `task`/`run` records live in `.canon/progress.db`
//! ([`canon_store::storage::PROGRESS_DB`]), a local file that needs no
//! credential, so the report reads it: [`Roots::progress_db`] names the file,
//! and [`Roots::materialize_progress`] writes every `records_history` row as
//! one git-shaped JSON file under a per-invocation scratch directory the
//! query driver points `CANON_PROGRESS_ROOT` at (`stg_progress_records`). DuckDB's
//! own sqlite extension would be fetched over the network on first use,
//! which a report must never do; this read goes through canon-store's
//! `SqliteTier`, the same reader `canon query` uses. A db file that does
//! not exist yet is no rows, never created.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;
use parquet::arrow::ArrowWriter;

use canon_model::envelope::RecordKind;
use canon_store::partition::content_digest;
use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::{Tier as _, TierQuery};

use crate::error::ReportError;

/// The `kind`/`id` marker every seeded placeholder row set carries —
/// never a value any real record/strategy/trajectory kind can produce
/// (every real one is a lowercase `RecordKind::as_str()` or a real
/// `StrategyId`/`TrajectoryId`, neither of which starts with `_`).
const SEED_MARKER: &str = "_canon_report_seed";

/// The physical-source roots [`canon_store::VIEWS_SQL`] reads.
#[derive(Debug, Clone)]
pub struct Roots {
    /// The ledger's Hive-laid-out `kind=*/**/*.json` directory
    /// (`.canon/ledger`).
    pub git_root: PathBuf,
    /// `canon-learn`'s `DEFAULT_LEARN_ROOT` (`<repo>/.canon/learn`) —
    /// the parent of its `strategies/`/`trajectories/` parquet stores.
    pub learn_root: PathBuf,
    /// The sqlite progress db file (module doc). `None` reads no progress rows.
    pub progress_db: Option<PathBuf>,
}

fn learn_store_schema() -> Arc<Schema> {
    // Mirrors `canon_learn::store::{parquet_strategy,parquet_trajectory}`'s
    // shared `arrow_schema()` exactly (verified against
    // `crates/canon-learn/src/store/parquet_{strategy,trajectory}.rs`,
    // 2026-07-11) — both stores use the identical 5-column shape.
    Arc::new(Schema::new(vec![
        Field::new("id", DataType::Utf8, false),
        Field::new("regime_key", DataType::Utf8, false),
        Field::new("role", DataType::Utf8, false),
        Field::new("recorded_at", DataType::Utf8, false),
        Field::new("body", DataType::Utf8, false),
    ]))
}

/// Recursively checks whether `dir` contains at least one `*.parquet`
/// file — a plain walk, not a full glob match, since every seeding
/// decision here only needs "is this source truly empty", not a
/// precise re-implementation of DuckDB's own glob semantics.
fn has_any_parquet(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if has_any_parquet(&path) {
                return true;
            }
        } else if path.extension().is_some_and(|ext| ext == "parquet") {
            return true;
        }
    }
    false
}

/// `link` as a directory symlink to `target` (a copy where the platform has none).
fn link_dir(target: &Path, link: &Path) -> Result<(), ReportError> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)?;
    };
    #[cfg(not(unix))]
    {
        fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
            fs::create_dir_all(to)?;
            for entry in fs::read_dir(from)? {
                let entry = entry?;
                let dest = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy(&entry.path(), &dest)?
                } else {
                    fs::copy(entry.path(), dest)?;
                }
            }
            Ok(())
        }
        copy(target, link)?;
    }
    Ok(())
}

fn write_seed_parquet(
    path: &Path,
    schema: Arc<Schema>,
    columns: Vec<ArrayRef>,
) -> Result<(), ReportError> {
    fs::create_dir_all(path.parent().expect("seed path always has a parent"))?;
    let batch = RecordBatch::try_new(Arc::clone(&schema), columns)
        .map_err(|e| ReportError::Seed(e.to_string()))?;
    let file = fs::File::create(path)?;
    let mut writer =
        ArrowWriter::try_new(file, schema, None).map_err(|e| ReportError::Seed(e.to_string()))?;
    writer
        .write(&batch)
        .map_err(|e| ReportError::Seed(e.to_string()))?;
    writer
        .close()
        .map_err(|e| ReportError::Seed(e.to_string()))?;
    Ok(())
}

impl Roots {
    pub fn new(git_root: impl Into<PathBuf>, learn_root: impl Into<PathBuf>) -> Self {
        Self {
            git_root: git_root.into(),
            learn_root: learn_root.into(),
            progress_db: None,
        }
    }

    /// These roots, also reading the sqlite progress store at `progress_db`.
    pub fn with_progress_db(mut self, progress_db: Option<PathBuf>) -> Self {
        self.progress_db = progress_db;
        self
    }

    /// Writes every row of the sqlite progress store ([`Self::progress_db`]) under
    /// `dir` as `kind=<kind>/<n>_<digest8>.json`, the layout
    /// `stg_progress_records` reads. The file text is the body as canon writes a
    /// ledger record (sorted-key pretty JSON), so the views' own
    /// `canon_body_digest` of it is [`content_digest`] of the body, the
    /// value a git record has, and the two tiers fold against each other.
    /// The name is for humans; the views never read the digest from it. Nothing is
    /// written when there is no progress db or nothing exists at its path yet (as `canon query` reads it):
    /// opening a missing db would create it. Anything that does exist there
    /// is opened as a SQLite file, so a directory or a file that is no
    /// database makes the progress store unavailable ([`ReportError::ProgressStore`],
    /// naming the path) instead of reading as no progress records.
    pub fn materialize_progress(&self, dir: &Path) -> Result<(), ReportError> {
        let Some(db) = self
            .progress_db
            .as_deref()
            .filter(|db| fs::symlink_metadata(db).is_ok())
        else {
            return Ok(());
        };
        let progress_error = |source| ReportError::ProgressStore {
            path: db.to_path_buf(),
            source,
        };
        let tier = SqliteTier::connect(db).map_err(progress_error)?;
        for kind in RecordKind::ALL {
            let rows = tier
                .read(&TierQuery::kind(kind))
                .map_err(progress_error)?
                .records;
            if rows.is_empty() {
                continue;
            }
            let kind_dir = dir.join(format!("kind={}", kind.as_str()));
            fs::create_dir_all(&kind_dir)?;
            for (n, raw) in rows.iter().enumerate() {
                let body = serde_json::to_vec_pretty(&raw.0)?;
                fs::write(
                    kind_dir.join(format!("{n}_{}.json", content_digest(&raw.0))),
                    body,
                )?;
            }
        }
        Ok(())
    }

    /// These roots with every source a `read_parquet`/`read_text` glob
    /// needs but the repo does not have yet replaced by a seeded copy under
    /// `scratch` — module doc's "empty-glob seeding" rationale, without
    /// touching the repo: a report only reads, so an empty learn source
    /// (or a missing ledger directory) is answered from `scratch`, which
    /// the caller removes after the query.
    ///
    /// A source that already holds a `*.parquet` file (or a ledger
    /// directory that exists) is used as it is. Where only one of the
    /// learn stores is empty, the other is linked into the scratch learn
    /// root rather than copied. A zero-row seed contributes NOTHING to any
    /// mart's aggregate output; it exists purely so the glob resolves.
    pub fn seeded_in(&self, scratch: &Path) -> Result<Roots, ReportError> {
        let mut roots = self.clone();
        if !self.git_root.is_dir() {
            roots.git_root = scratch.join("ledger");
            fs::create_dir_all(&roots.git_root)?;
        }

        let stores = ["strategies", "trajectories"];
        if stores
            .iter()
            .any(|store| !has_any_parquet(&self.learn_root.join(store)))
        {
            roots.learn_root = scratch.join("learn");
            for store in stores {
                let real = self.learn_root.join(store);
                let seeded = roots.learn_root.join(store);
                if has_any_parquet(&real) {
                    fs::create_dir_all(&roots.learn_root)?;
                    link_dir(&real, &seeded)?;
                } else {
                    let empty: ArrayRef = Arc::new(StringArray::from(Vec::<&str>::new()));
                    write_seed_parquet(
                        &seeded
                            .join(SEED_MARKER)
                            .join(SEED_MARKER)
                            .join(SEED_MARKER)
                            .join(SEED_MARKER)
                            .join(format!("{SEED_MARKER}.parquet")),
                        learn_store_schema(),
                        vec![
                            Arc::clone(&empty),
                            Arc::clone(&empty),
                            Arc::clone(&empty),
                            Arc::clone(&empty),
                            empty,
                        ],
                    )?;
                }
            }
        }
        Ok(roots)
    }

    /// The `(env var, value)` pairs [`crate::query::run_query`] sets
    /// before every `duckdb` invocation. The archive root rides along
    /// when the git root is a ledger directory with an archive beside it
    /// (`canon_store::archive::archive_root_of`); without one the views
    /// read no archive.
    pub fn env_pairs(&self) -> Vec<(&'static str, String)> {
        let mut pairs = vec![
            (
                canon_store::CANON_GIT_ROOT_ENV,
                self.git_root.display().to_string(),
            ),
            (
                canon_store::CANON_LEARN_ROOT_ENV,
                self.learn_root.display().to_string(),
            ),
        ];
        if let Some(archive) = canon_store::archive::archive_root_of(&self.git_root) {
            pairs.push((
                canon_store::CANON_ARCHIVE_ROOT_ENV,
                archive.display().to_string(),
            ));
        }
        pairs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeded_in_replaces_every_empty_parquet_source_with_a_seeded_scratch_copy_and_leaves_the_repo_alone(
    ) {
        let dir = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let roots = Roots::new(dir.path().join("git"), dir.path().join("learn"));
        let seeded = roots.seeded_in(scratch.path()).unwrap();

        assert!(
            has_any_parquet(&seeded.learn_root.join("strategies")),
            "strategies store must be seeded when empty"
        );
        assert!(
            has_any_parquet(&seeded.learn_root.join("trajectories")),
            "trajectories store must be seeded when empty"
        );
        assert!(
            seeded.git_root.is_dir(),
            "a missing ledger directory is answered by an empty one"
        );
        assert!(
            fs::read_dir(dir.path()).unwrap().next().is_none(),
            "nothing is written under the repo roots"
        );
    }

    #[test]
    fn seeded_in_uses_an_already_populated_source_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let roots = Roots::new(dir.path().join("git"), dir.path().join("learn"));
        for store in ["strategies", "trajectories"] {
            let real = roots
                .learn_root
                .join(store)
                .join("a")
                .join("b")
                .join("c")
                .join("d")
                .join("real.parquet");
            let one: ArrayRef = Arc::new(StringArray::from(vec!["x"]));
            write_seed_parquet(
                &real,
                learn_store_schema(),
                vec![
                    Arc::clone(&one),
                    Arc::clone(&one),
                    Arc::clone(&one),
                    Arc::clone(&one),
                    one,
                ],
            )
            .unwrap();
        }

        let seeded = roots.seeded_in(scratch.path()).unwrap();

        assert_eq!(
            seeded.learn_root, roots.learn_root,
            "a populated source is not replaced"
        );
        let mut names = Vec::new();
        for entry in walk(&roots.learn_root) {
            names.push(entry.file_name().unwrap().to_string_lossy().to_string());
        }
        assert_eq!(
            names,
            vec!["real.parquet", "real.parquet"],
            "an already-populated source must not be seeded"
        );
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
        out
    }
}
