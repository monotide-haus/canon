//! The migrate step that deletes the records of the two record kinds canon 0.39 retired, `session` and `event` (0.49,
//! 단두대 #159): nothing reads them and `canon purge --kind` no longer takes them, so `canon migrate` is the way out.
//!
//! It lists every file under a `kind=session/` or `kind=event/` directory of the ledger, of the archive beside it and of
//! the ledger's `_staging` (the 0.29 layout with its `area=` level and the 0.30 one alike), and the number of rows of
//! each of the two kinds in `.canon/progress.db`. Nothing is deleted without `--commit --plan-digest`: the plan digest covers
//! the files' content and the rows' keys, so a file or a row that appeared, changed or went away after the preview is
//! `PLAN_STALE` and nothing is deleted. The step deletes nothing else: a row of any other kind, and every file outside
//! those directories, stay as they were. The migrate's own snapshot is taken before the step acts, so
//! `canon migrate-revert` restores the files and `.canon/progress.db` as the snapshot held them.
//!
//! The rows of [`UNREAD_KIND`] are counted in the preview and stay where they are.

use std::path::{Path, PathBuf};

use canon_store::sqlite_tier::SqliteTier;
use canon_store::tier::{RetiredKind, UNREAD_KIND};

use crate::safety::Effect;

/// `(kind, id, digest)` of one row of `.canon/progress.db`.
type RowKey = (String, String, String);

/// What the step would delete.
#[derive(Debug, Default)]
pub struct Plan {
    /// Repo-relative, `/`-separated: the files (and links) under the retired kinds' directories, in path order.
    files: Vec<(RetiredKind, String)>,
    /// The kind directories themselves, repo-relative: removed once emptied.
    dirs: Vec<String>,
    /// `.canon/progress.db` when it holds rows of a retired kind, and their `(kind, id, digest)` keys.
    db: Option<(PathBuf, Vec<RowKey>)>,
    /// How many rows of [`UNREAD_KIND`] `.canon/progress.db` holds.
    unread: usize,
}

fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Every file and link under `dir`, links not followed.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read `{}`: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let kind = entry
            .file_type()
            .map_err(|e| format!("cannot read `{}`: {e}", entry.path().display()))?;
        if kind.is_dir() {
            walk(&entry.path(), out)?;
        } else {
            out.push(entry.path());
        }
    }
    Ok(())
}

/// The step for `repo`, whose ledger is at `ledger`.
pub fn plan(repo: &Path, ledger: &Path) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for root in crate::migrate_names::roots(ledger) {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut kinds: Vec<_> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                RetiredKind::parse(name.strip_prefix("kind=")?).map(|kind| (kind, entry.path()))
            })
            .collect();
        kinds.sort_by(|a, b| a.1.cmp(&b.1));
        for (kind, path) in kinds {
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|e| format!("cannot read `{}`: {e}", rel(repo, &path)))?;
            if meta.is_dir() {
                let mut found = Vec::new();
                walk(&path, &mut found)?;
                plan.files
                    .extend(found.iter().map(|file| (kind, rel(repo, file))));
                plan.dirs.push(rel(repo, &path));
            } else {
                plan.files.push((kind, rel(repo, &path)));
            }
        }
    }
    // read where the file is before the progress step moves it; the rows are deleted after the move, at the new name
    let read_at = crate::migrate_progress::db_for_plan(repo);
    if read_at.is_file() {
        let names: Vec<&str> = RetiredKind::ALL.iter().map(|k| k.as_str()).collect();
        let tier = SqliteTier::connect_read_only(&read_at)
            .map_err(|e| format!("cannot open {}: {e}", rel(repo, &read_at)))?;
        let keys_of = |kinds: &[&str]| {
            tier.row_keys_of_kinds(kinds)
                .map_err(|e| format!("cannot read {}: {e}", rel(repo, &read_at)))
        };
        plan.unread = keys_of(&[UNREAD_KIND])?.len();
        let keys = keys_of(&names)?;
        if !keys.is_empty() {
            plan.db = Some((repo.join(canon_store::storage::PROGRESS_DB), keys));
        }
    }
    Ok(plan)
}

impl Plan {
    /// Nothing to delete: a second run finds this.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.dirs.is_empty() && self.db.is_none()
    }

    fn row_counts(&self) -> Vec<(&'static str, usize)> {
        let Some((_, keys)) = &self.db else {
            return Vec::new();
        };
        RetiredKind::ALL
            .iter()
            .map(|kind| {
                (
                    kind.as_str(),
                    keys.iter().filter(|(k, _, _)| k == kind.as_str()).count(),
                )
            })
            .filter(|(_, n)| *n > 0)
            .collect()
    }

    /// The plan's effects: one `delete` per file, one per kind of rows.
    pub fn effects(&self) -> Vec<Effect> {
        let mut out: Vec<Effect> = self
            .files
            .iter()
            .map(|(kind, path)| {
                Effect::path("delete", path.clone())
                    .detail(format!("a record of the retired `{}` kind", kind.as_str()))
            })
            .collect();
        for (kind, count) in self.row_counts() {
            out.push(Effect::record("delete", format!("sqlite:{}:{kind}", canon_store::storage::PROGRESS_DB)).detail(format!("{count} row(s) of the retired `{kind}` kind; `canon migrate-revert` restores them only from the backup this run takes first")));
        }
        out
    }

    /// What the plan read besides the files' bytes: the key of every row it would delete.
    pub fn row_keys(&self) -> Vec<String> {
        self.db
            .iter()
            .flat_map(|(_, keys)| {
                keys.iter()
                    .map(|(kind, id, digest)| format!("{kind}:{id}:{digest}"))
            })
            .collect()
    }

    /// The paths the step writes to, for the writability check.
    pub fn targets(&self, repo: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.dirs.iter().map(|dir| repo.join(dir)).collect();
        out.extend(self.db.iter().map(|(db, _)| db.clone()));
        out
    }

    /// The step's lines of the preview.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.unread > 0 {
            out.push(format!(
                "canon migrate: note — {} row(s) of the `{UNREAD_KIND}` kind in .canon/progress.db are no longer read; they stay in the file",
                self.unread
            ));
        }
        if self.is_empty() {
            return out;
        }
        out.push(format!(
            "canon migrate: plan: delete {} file(s) under the retired `session` and `event` kinds' directories, and the rows of those kinds in .canon/progress.db ({}); nothing else is touched",
            self.files.len(),
            match self.row_counts().as_slice() {
                [] => "none".to_string(),
                counts => counts.iter().map(|(kind, n)| format!("{n} `{kind}`")).collect::<Vec<_>>().join(", "),
            }
        ));
        out.push("canon migrate: note — the backup this run takes first holds the files and .canon/progress.db as they are now; `canon migrate-revert` restores them from it, and nothing else can bring a deleted row back".to_string());
        out
    }

    /// Delete what the plan lists. The rows go in one transaction.
    pub fn apply(&self, repo: &Path) -> Result<(), String> {
        for (_, path) in &self.files {
            std::fs::remove_file(repo.join(path))
                .map_err(|e| format!("could not delete {path}: {e}"))?;
        }
        let mut dirs: Vec<&String> = self.dirs.iter().collect();
        dirs.sort_by_key(|dir| std::cmp::Reverse(dir.len()));
        for dir in dirs {
            remove_empty(&repo.join(dir));
        }
        if let Some((db, _)) = &self.db {
            let names: Vec<&str> = RetiredKind::ALL.iter().map(|k| k.as_str()).collect();
            let tier = SqliteTier::connect(db)
                .map_err(|e| format!("cannot open {}: {e}", rel(repo, db)))?;
            tier.delete_rows_of_kinds(&names)
                .map_err(|e| format!("could not delete the rows of {}: {e}", rel(repo, db)))?;
            tier.checkpoint()
                .map_err(|e| format!("could not checkpoint {}: {e}", rel(repo, db)))?;
        }
        Ok(())
    }

    /// The step's line of the committed run.
    pub fn done_line(&self) -> String {
        let rows: usize = self.row_counts().iter().map(|(_, n)| n).sum();
        format!(
            "canon migrate: deleted {} file(s) and {rows} row(s) of the retired `session` and `event` kinds",
            self.files.len()
        )
    }
}

/// `dir` and the directories under it that hold nothing, deepest first; one that holds anything stays.
fn remove_empty(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                remove_empty(&entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir);
}
