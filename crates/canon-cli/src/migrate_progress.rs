//! The migrate step `progress store` (0.51 F9): the progress database of the work tree moves from its pre-0.51 name
//! ([`LEGACY_PROGRESS_DB`]) to [`PROGRESS_DB`], and the `.gitignore` line canon wrote for the old name is replaced.
//!
//! - **Plan.** The preview names the move, the rows of each kind the file holds (`task`, `handoff`, `run`) and the
//!   `.gitignore` line it replaces; the plan digest covers all three. Nothing is written. A work tree holding both names
//!   is refused (`STORAGE_FILE_CONFLICT`), one whose old file is no database (a directory, other bytes) too
//!   (`STORAGE_CORRUPT`). Planning reads the file where it is now ([`db_for_plan`]); the plan holds no path.
//! - **Run.** It runs before every other step. The file is taken for itself ([`canon_store::sqlite_tier::take_for_move`]):
//!   the write-ahead log is folded in and no `-wal` or `-shm` is left; another connection holding it open refuses the
//!   step (`STORAGE_UNAVAILABLE`) and nothing moves. Then the file is renamed and the `.gitignore` line replaced, every
//!   other byte kept. A `.gitignore` without the old line gets the new one from the scaffold step of `canon migrate`, so
//!   the two are never both written. A second run has nothing to do.
//! - **Revert.** The progress database is not part of the snapshot `canon migrate-revert` restores (rows written after the
//!   migrate must not be lost). The run keeps a checkpointed copy of the file as it was before every step ([`backup`])
//!   and, when the backup is sealed after the last step, the fingerprint of the file as the migrate left it ([`seal`]).
//!   The revert compares the file's fingerprint now with the sealed one ([`revert_plan`]): the same, the copy goes back
//!   under its old name (the rows the retired-kinds step deleted and the names step re-keyed come back with it); different,
//!   the file itself goes back under its old name with the rows written since, and the output counts the rows of the
//!   migrate that do not come back.

use std::path::{Path, PathBuf};

use canon_model::RecordKind;
use canon_model::paths::{LEGACY_PROGRESS_DB_GITIGNORE, PROGRESS_DB_GITIGNORE};
use canon_store::sqlite_tier::{SqliteTier, TakeError};
use canon_store::storage::{
    LEGACY_PROGRESS_DB, PROGRESS_DB, ProgressDbRefusal, ProgressDbState, progress_db_state,
};
use canon_store::tier::UNREAD_KIND;
use serde::{Deserialize, Serialize};

use crate::cli_error::CliError;
use crate::safety::Effect;

/// Where the backup of a migrate keeps the copy of the progress database.
const COPY: &str = "progress-db";
/// The write-ahead log the file to move had beside it, kept with [`COPY`] so that the copy holds every row it held.
const COPY_WAL: &str = "progress-db-wal";
/// Where the backup of a migrate records what [`Revert`] needs.
const RECORD: &str = "progress-db.json";

/// Whether the repo-relative `relative` is the progress database under either name, or one of its sidecars.
pub fn is_progress_file(relative: &str) -> bool {
    [LEGACY_PROGRESS_DB, PROGRESS_DB].into_iter().any(|name| {
        relative
            .strip_prefix(name)
            .is_some_and(|rest| matches!(rest, "" | "-wal" | "-shm" | "-journal"))
    })
}

/// The progress database as the steps that plan before the progress step runs must read it: the old name while the file
/// has not moved, the new one after. Only planning calls this; a step that writes the database opens [`PROGRESS_DB`].
pub fn db_for_plan(repo: &Path) -> PathBuf {
    match progress_db_state(repo) {
        ProgressDbState::Legacy => repo.join(LEGACY_PROGRESS_DB),
        _ => repo.join(PROGRESS_DB),
    }
}

/// The rows of each kind the moved file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Counts {
    task: usize,
    handoff: usize,
    run: usize,
}

impl Counts {
    fn describe(self) -> String {
        format!(
            "{} task, {} handoff and {} run row(s)",
            self.task, self.handoff, self.run
        )
    }
}

/// What the step does.
#[derive(Debug, Default)]
pub struct Step {
    /// The file moves, holding these rows.
    moving: Option<Counts>,
    /// The old `.gitignore` line is replaced with the new one.
    gitignore: bool,
}

/// The step for the work tree at `repo`.
pub fn plan(repo: &Path) -> Result<Step, CliError> {
    let legacy = repo.join(LEGACY_PROGRESS_DB);
    // The old `.gitignore` line goes whether or not this work folder has the old file (another folder may).
    let gitignore = gitignore_text(repo).is_some_and(|text| {
        text.lines()
            .any(|line| line.trim() == LEGACY_PROGRESS_DB_GITIGNORE)
    });
    match progress_db_state(repo) {
        ProgressDbState::Current => {
            return Ok(Step {
                moving: None,
                gitignore,
            });
        }
        ProgressDbState::Both => {
            return Err(crate::progress_db::refusal(&ProgressDbRefusal {
                repo: repo.to_path_buf(),
                state: ProgressDbState::Both,
            }));
        }
        ProgressDbState::Legacy => {}
    }
    let corrupt = |why: String| {
        crate::cli_error::refused("STORAGE_CORRUPT", format!("`{LEGACY_PROGRESS_DB}` cannot be moved: {why}; nothing was moved")).hint(atip::Hint::text(format!(
        "move `{LEGACY_PROGRESS_DB}` out of `.canon/` (canon cannot read its rows), then run `canon migrate` again"
    )))
    };
    match canon_store::sqlite_tier::is_database_file(&legacy) {
        Ok(true) => {}
        Ok(false) => return Err(corrupt("it is not a SQLite database file".to_string())),
        Err(e) => {
            return Err(crate::read_cause::repo_error(format!(
                "cannot read `{LEGACY_PROGRESS_DB}`: {e}"
            )));
        }
    }
    let rows = SqliteTier::connect_read_only(&legacy)
        .and_then(|tier| tier.all_rows())
        .map_err(|e| corrupt(e.to_string()))?;
    let count = |kind: &str| rows.iter().filter(|row| row.kind == kind).count();
    let moving = Counts {
        task: count(RecordKind::Task.as_str()),
        handoff: count(UNREAD_KIND),
        run: count(RecordKind::Run.as_str()),
    };
    Ok(Step {
        moving: Some(moving),
        gitignore,
    })
}

fn gitignore_text(repo: &Path) -> Option<String> {
    canon_store::eio::read_to_string(repo.join(".gitignore")).ok()
}

/// `text` with the old `.gitignore` line replaced by the new one in place, its line ending and every other byte kept; an
/// old line is dropped where the new line is already there (a 0.50 folder re-added the old one), so the new line is never
/// doubled.
fn replace_line(text: &str) -> String {
    let body = |line: &str| line.trim_end_matches(['\n', '\r']).trim().to_string();
    let mut has_new = text
        .split_inclusive('\n')
        .any(|line| body(line) == PROGRESS_DB_GITIGNORE);
    text.split_inclusive('\n')
        .filter_map(|line| {
            if body(line) != LEGACY_PROGRESS_DB_GITIGNORE {
                return Some(line.to_string());
            }
            if has_new {
                return None;
            }
            has_new = true;
            let kept = line.trim_end_matches(['\n', '\r']);
            Some(format!(
                "{}{}",
                kept.replace(LEGACY_PROGRESS_DB_GITIGNORE, PROGRESS_DB_GITIGNORE),
                &line[kept.len()..]
            ))
        })
        .collect()
}

impl Step {
    /// Nothing to do: no file under the old name and no old `.gitignore` line.
    pub fn is_empty(&self) -> bool {
        self.moving.is_none() && !self.gitignore
    }

    /// Whether the step writes `.gitignore` (the scaffold step then adds nothing for the progress database).
    pub fn replaces_gitignore_line(&self) -> bool {
        self.gitignore
    }

    /// The step's effects: the move (with the rows it carries), then the `.gitignore` line.
    pub fn effects(&self) -> Vec<Effect> {
        let mut out: Vec<Effect> = self
            .moving
            .iter()
            .map(|counts| {
                Effect::path("move", LEGACY_PROGRESS_DB).detail(format!(
                    "to {PROGRESS_DB}; its {} go with it, the write-ahead log folded in first",
                    counts.describe()
                ))
            })
            .collect();
        if self.gitignore {
            out.push(Effect::path("rewrite", ".gitignore").detail(format!("the line `{LEGACY_PROGRESS_DB_GITIGNORE}` becomes `{PROGRESS_DB_GITIGNORE}`; every other line is kept")));
        }
        out
    }

    /// The step's lines of the preview.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.moving.iter().map(|counts| format!("canon migrate: plan: move the progress database {LEGACY_PROGRESS_DB} to {PROGRESS_DB} ({}), before every other step", counts.describe())).collect();
        if self.gitignore {
            out.push(format!(
                "canon migrate: note — .gitignore's `{LEGACY_PROGRESS_DB_GITIGNORE}` becomes `{PROGRESS_DB_GITIGNORE}`; commit that change only after every work folder of the repository (each clone and `git worktree`) ran `canon migrate`, because canon 0.50 asks for the old line"
            ));
        }
        out
    }

    /// The paths the step writes, for the writability check.
    pub fn targets(&self, repo: &Path) -> Vec<PathBuf> {
        let mut out = if self.moving.is_some() {
            vec![repo.join(LEGACY_PROGRESS_DB), repo.join(PROGRESS_DB)]
        } else {
            Vec::new()
        };
        if self.gitignore {
            out.push(repo.join(".gitignore"));
        }
        out
    }

    /// The bytes of the file to move and of its write-ahead log as they are, read before [`Self::take`] folds the log in and
    /// changes the file's journal mode: what a revert puts back byte for byte. `None` when the step moves nothing.
    ///
    /// # Errors
    /// `REPO_UNAVAILABLE` when the file cannot be read.
    pub fn original(&self, repo: &Path) -> Result<Option<Original>, CliError> {
        if self.moving.is_none() {
            return Ok(None);
        }
        let read = |path: PathBuf| {
            std::fs::read(&path).map_err(|e| {
                crate::read_cause::repo_error(format!("cannot read `{}`: {e}", path.display()))
            })
        };
        let db = read(repo.join(LEGACY_PROGRESS_DB))?;
        let wal_path = repo.join(format!("{LEGACY_PROGRESS_DB}-wal"));
        let wal = if wal_path.is_file() {
            Some(read(wal_path)?)
        } else {
            None
        };
        Ok(Some(Original { db, wal }))
    }

    /// Take the old file for the move ([`canon_store::sqlite_tier::take_for_move`]) without moving it: what a run does before
    /// it writes anything, so a file another connection holds open is refused (`STORAGE_UNAVAILABLE`) with nothing changed.
    pub fn take(&self, repo: &Path) -> Result<(), CliError> {
        if self.moving.is_none() {
            return Ok(());
        }
        canon_store::sqlite_tier::take_for_move(&repo.join(LEGACY_PROGRESS_DB)).map_err(|error| match error {
            TakeError::Busy(why) => crate::cli_error::refused("STORAGE_UNAVAILABLE", format!("`{LEGACY_PROGRESS_DB}` is open in another connection ({why}); nothing was moved"))
                .hint(atip::Hint::text("stop the other canon process (or the program that holds the file open), then run `canon migrate` again")),
            TakeError::NotDatabase(why) => crate::cli_error::refused("STORAGE_CORRUPT", format!("{why}; nothing was moved")).hint(atip::Hint::text("move the file out of `.canon/`, then run `canon migrate` again")),
            TakeError::Failed(why) => crate::cli_error::refused("WRITE_FAILED", format!("could not take `{LEGACY_PROGRESS_DB}` for the move: {why}; nothing was moved")).hint(atip::Hint::text("fix what the message names, then run `canon migrate` again")),
        })
    }

    /// Move the file (taken again, in case a connection opened it since [`Self::take`]): the run's first write, before
    /// every step that writes the progress database.
    pub fn apply(&self, repo: &Path) -> Result<(), CliError> {
        if self.moving.is_some() {
            self.take(repo)?;
            let (from, to) = (repo.join(LEGACY_PROGRESS_DB), repo.join(PROGRESS_DB));
            std::fs::rename(&from, &to).map_err(|e| {
                crate::migrate::stopped(
                    "STOPPED",
                    format!("could not move `{LEGACY_PROGRESS_DB}` to `{PROGRESS_DB}`: {e}"),
                    "fix what the message names, then run `canon migrate` again",
                )
            })?;
        }
        Ok(())
    }

    /// Replace the `.gitignore` line, with the run's other `.gitignore` writes (after the corpus and canon.yaml).
    pub fn apply_gitignore(&self, repo: &Path) -> Result<(), CliError> {
        if self.gitignore {
            let path = repo.join(".gitignore");
            let text = std::fs::read_to_string(&path).map_err(|e| {
                crate::migrate::stopped(
                    "STOPPED",
                    format!("could not read .gitignore: {e}"),
                    "fix .gitignore by hand or run `canon migrate` again",
                )
            })?;
            canon_store::write_atomic(&path, replace_line(&text).as_bytes()).map_err(|e| {
                crate::migrate::stopped(
                    "STOPPED",
                    format!("could not write .gitignore: {e}"),
                    "fix .gitignore by hand or run `canon migrate` again",
                )
            })?;
        }
        Ok(())
    }

    /// The step's line of the committed run.
    pub fn done_line(&self) -> Option<String> {
        match (self.moving, self.gitignore) {
            (Some(counts), true) => Some(format!(
                "canon migrate: moved the progress database {LEGACY_PROGRESS_DB} to {PROGRESS_DB} ({}) and replaced its .gitignore line",
                counts.describe()
            )),
            (Some(counts), false) => Some(format!(
                "canon migrate: moved the progress database {LEGACY_PROGRESS_DB} to {PROGRESS_DB} ({})",
                counts.describe()
            )),
            (None, true) => Some(format!(
                "canon migrate: replaced the .gitignore line `{LEGACY_PROGRESS_DB_GITIGNORE}` with `{PROGRESS_DB_GITIGNORE}`"
            )),
            (None, false) => None,
        }
    }
}

// ------------------------------------------------------------------ revert

/// The file the progress step moves, as it was before the migrate opened it ([`Step::original`]).
#[derive(Debug)]
pub struct Original {
    db: Vec<u8>,
    wal: Option<Vec<u8>>,
}

/// What the backup of a migrate records about the progress database ([`RECORD`]).
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// Where the database was before the migrate, repo-relative.
    name: String,
    /// The progress step moved it.
    moved: bool,
    /// Rows the retired-kinds step deletes and the names step re-keys: what a revert that keeps later rows cannot undo.
    retired_rows: usize,
    rekeyed_rows: usize,
    /// The fingerprint of `.canon/progress.db` as the migrate left it, after its last step ([`seal`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<String>,
}

/// Copy the progress database, as it is before any step acts, into `backup`, and record what [`Revert`] needs: the file
/// the step moves as `original` read it (with its write-ahead log), else the file in place after folding its log in. A
/// work tree without a progress database records nothing.
pub fn backup(
    repo: &Path,
    backup: &Path,
    step: &Step,
    original: Option<&Original>,
    retired_rows: usize,
    rekeyed_rows: usize,
) -> Result<(), String> {
    let db = db_for_plan(repo);
    match original {
        Some(original) => {
            std::fs::write(backup.join(COPY), &original.db)
                .map_err(|e| format!("could not copy {} into the backup: {e}", db.display()))?;
            if let Some(wal) = &original.wal {
                std::fs::write(backup.join(COPY_WAL), wal).map_err(|e| {
                    format!(
                        "could not copy the write-ahead log of {} into the backup: {e}",
                        db.display()
                    )
                })?;
            }
        }
        None if db.is_file() => {
            SqliteTier::connect(&db)
                .and_then(|tier| tier.checkpoint())
                .map_err(|e| format!("could not checkpoint {}: {e}", db.display()))?;
            std::fs::copy(&db, backup.join(COPY))
                .map_err(|e| format!("could not copy {} into the backup: {e}", db.display()))?;
        }
        None => return Ok(()),
    }
    let name = if step.moving.is_some() {
        LEGACY_PROGRESS_DB
    } else {
        PROGRESS_DB
    };
    let record = Record {
        name: name.to_string(),
        moved: step.moving.is_some(),
        retired_rows,
        rekeyed_rows,
        sealed: None,
    };
    let text = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    std::fs::write(backup.join(RECORD), text).map_err(|e| format!("could not write {RECORD}: {e}"))
}

/// Record, after the migrate's last step, the fingerprint of the progress database as it left it.
pub fn seal(repo: &Path, backup: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(backup.join(RECORD)) else {
        return Ok(());
    };
    let mut record: Record =
        serde_json::from_str(&text).map_err(|e| format!("{RECORD} is unreadable: {e}"))?;
    record.sealed = Some(fingerprint(&repo.join(PROGRESS_DB))?);
    let text = serde_json::to_string_pretty(&record).map_err(|e| e.to_string())?;
    std::fs::write(backup.join(RECORD), text).map_err(|e| format!("could not write {RECORD}: {e}"))
}

fn fingerprint(db: &Path) -> Result<String, String> {
    SqliteTier::connect_read_only(db)
        .and_then(|tier| tier.fingerprint())
        .map_err(|e| format!("could not read {}: {e}", db.display()))
}

/// How the revert puts the progress database back.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    /// Its content is the migrate's own: the copy from before the migrate goes back under its old name.
    RestoreCopy,
    /// Rows were written after the migrate and it moved the file: the file goes back under its old name with them.
    MoveBack,
    /// Rows were written after the migrate and it did not move the file: the file stays as it is.
    Keep,
}

/// What `canon migrate-revert` does with the progress database.
#[derive(Debug)]
pub struct Revert {
    action: Action,
    record: Record,
}

/// The revert of the progress database for the backup `backup`; `None` when the backup holds no copy (a migrate of a work
/// tree without one, or of a canon before 0.51, or a revert that put the file back already). Refused with
/// `STORAGE_FILE_CONFLICT` when the migrate moved the file and both names are taken.
pub fn revert_plan(repo: &Path, backup: &Path) -> Result<Option<Revert>, CliError> {
    let Ok(text) = std::fs::read_to_string(backup.join(RECORD)) else {
        return Ok(None);
    };
    let record: Record = serde_json::from_str(&text).map_err(|e| {
        crate::cli_error::refused(
            "MIGRATION_INVALID",
            format!("{RECORD} in {} is unreadable: {e}", backup.display()),
        )
    })?;
    if !backup.join(COPY).is_file() {
        return Err(crate::cli_error::refused(
            "MIGRATION_INVALID",
            format!(
                "the backup {} lacks its copy of the progress database; it cannot restore it",
                backup.display()
            ),
        ));
    }
    let current = repo.join(PROGRESS_DB);
    if record.moved && std::fs::symlink_metadata(repo.join(LEGACY_PROGRESS_DB)).is_ok() {
        // the old name back and no new one: a revert put it back already, and there is nothing left to do here
        if std::fs::symlink_metadata(&current).is_err() {
            return Ok(None);
        }
        return Err(crate::progress_db::refusal(&ProgressDbRefusal {
            repo: repo.to_path_buf(),
            state: ProgressDbState::Both,
        }));
    }
    let action = if current.is_file() {
        let now = fingerprint(&current).map_err(crate::read_cause::repo_error)?;
        match (&record.sealed, record.moved) {
            (Some(sealed), _) if *sealed == now => Action::RestoreCopy,
            (_, true) => Action::MoveBack,
            (_, false) => Action::Keep,
        }
    } else {
        Action::RestoreCopy
    };
    Ok(Some(Revert { action, record }))
}

impl Revert {
    /// Whether the revert changes nothing here: the file stays and holds what the migrate left.
    pub fn is_empty(&self) -> bool {
        self.action == Action::Keep && self.lost() == 0
    }

    fn lost(&self) -> usize {
        self.record.retired_rows + self.record.rekeyed_rows
    }

    /// The revert's effects on the progress database.
    pub fn effects(&self) -> Vec<Effect> {
        let lost = format!(
            "the rows written since the migrate are kept; {} row(s) the retired-kinds step deleted and {} row(s) the names step re-keyed are not restored",
            self.record.retired_rows, self.record.rekeyed_rows
        );
        match self.action {
            Action::RestoreCopy => {
                let mut out =
                    vec![Effect::path("restore", self.record.name.clone()).detail(
                        "from the copy taken before the migrate (no row was written since)",
                    )];
                if self.record.name != PROGRESS_DB {
                    out.push(
                        Effect::path("remove", PROGRESS_DB).detail("the file the migrate moved"),
                    );
                }
                out
            }
            Action::MoveBack => vec![
                Effect::path("move", PROGRESS_DB)
                    .detail(format!("back to {}; {lost}", self.record.name)),
            ],
            Action::Keep if self.lost() > 0 => vec![Effect::path("keep", PROGRESS_DB).detail(lost)],
            Action::Keep => Vec::new(),
        }
    }

    /// The line of the committed revert.
    pub fn done_line(&self) -> String {
        match self.action {
            Action::RestoreCopy => format!(
                "canon migrate-revert: restored the progress database {} as it was before the migrate",
                self.record.name
            ),
            Action::MoveBack => format!(
                "canon migrate-revert: moved the progress database back to {} with the rows written since the migrate; {} retired row(s) and {} re-keyed row(s) are not restored",
                self.record.name, self.record.retired_rows, self.record.rekeyed_rows
            ),
            Action::Keep => format!(
                "canon migrate-revert: kept the progress database {PROGRESS_DB} with the rows written since the migrate; {} retired row(s) and {} re-keyed row(s) are not restored",
                self.record.retired_rows, self.record.rekeyed_rows
            ),
        }
    }

    /// Put the progress database back as [`Self::effects`] says.
    pub fn apply(&self, repo: &Path, backup: &Path) -> Result<(), String> {
        let current = repo.join(PROGRESS_DB);
        let target = repo.join(&self.record.name);
        let drop_sidecars = |db: &Path| {
            for suffix in ["-wal", "-shm"] {
                let mut name = db.as_os_str().to_os_string();
                name.push(suffix);
                let _ = std::fs::remove_file(PathBuf::from(name));
            }
        };
        match self.action {
            Action::RestoreCopy => {
                if current.is_file() && current != target {
                    std::fs::remove_file(&current)
                        .map_err(|e| format!("could not remove {PROGRESS_DB}: {e}"))?;
                }
                drop_sidecars(&current);
                drop_sidecars(&target);
                std::fs::copy(backup.join(COPY), &target)
                    .map_err(|e| format!("could not restore {}: {e}", self.record.name))?;
                let wal = backup.join(COPY_WAL);
                if wal.is_file() {
                    let mut target_wal = target.into_os_string();
                    target_wal.push("-wal");
                    std::fs::copy(&wal, PathBuf::from(target_wal)).map_err(|e| {
                        format!(
                            "could not restore the write-ahead log of {}: {e}",
                            self.record.name
                        )
                    })?;
                }
                Ok(())
            }
            Action::MoveBack => {
                canon_store::sqlite_tier::take_for_move(&current)
                    .map_err(|e| format!("could not take {PROGRESS_DB} for the move: {e:?}"))?;
                std::fs::rename(&current, &target).map_err(|e| {
                    format!(
                        "could not move {PROGRESS_DB} back to {}: {e}",
                        self.record.name
                    )
                })
            }
            Action::Keep => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_old_line_changes_and_its_line_ending_stays() {
        let text = format!(
            "target/\r\n{LEGACY_PROGRESS_DB_GITIGNORE}\r\n# {LEGACY_PROGRESS_DB_GITIGNORE} in a comment\n.env"
        );
        assert_eq!(
            replace_line(&text),
            format!(
                "target/\r\n{PROGRESS_DB_GITIGNORE}\r\n# {LEGACY_PROGRESS_DB_GITIGNORE} in a comment\n.env"
            )
        );
    }

    #[test]
    fn an_old_line_beside_the_new_one_is_dropped_not_doubled() {
        let text = format!("{PROGRESS_DB_GITIGNORE}\n{LEGACY_PROGRESS_DB_GITIGNORE}\n.env\n");
        assert_eq!(
            replace_line(&text),
            format!("{PROGRESS_DB_GITIGNORE}\n.env\n")
        );
        let twice = format!("{LEGACY_PROGRESS_DB_GITIGNORE}\n{LEGACY_PROGRESS_DB_GITIGNORE}\n");
        assert_eq!(replace_line(&twice), format!("{PROGRESS_DB_GITIGNORE}\n"));
    }

    #[test]
    fn both_names_and_their_sidecars_are_progress_files() {
        for name in [LEGACY_PROGRESS_DB, PROGRESS_DB] {
            for suffix in ["", "-wal", "-shm"] {
                assert!(
                    is_progress_file(&format!("{name}{suffix}")),
                    "{name}{suffix}"
                );
            }
        }
        assert!(!is_progress_file(".canon/progress.dbx"));
        assert!(!is_progress_file(".canon/ledger"));
    }
}
