//! `canon works-index` and `canon works-backup`: what a canon server runs beside the calls of agents.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use super::db::DbError;
use super::place::{Place, database, db_error};
use super::pull_hint;
use super::report::{WorksBackupReport, WorksIndexReport};
use crate::cli::works::{WorksBackupArgs, WorksIndexArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

pub(crate) fn run_index(args: &WorksIndexArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    let indexed = Place::indexed(&repo, args.afresh).and_then(|(place, indexed, changed)| {
        let merged = place.merged.as_ref();
        let noted = merged
            .map(|merged| pull_hint::note(&place, merged))
            .transpose()?
            .flatten();
        super::note::holding(place.db.conn())?;
        Ok((place, indexed, changed, noted))
    });
    match indexed {
        Ok((place, indexed, changed, noted)) => {
            if !changed && noted.is_none() {
                crate::json_out::mark_unchanged();
            }
            let report = WorksIndexReport {
                repository: place.here,
                folders: indexed.folders,
                items: indexed.items,
                merged: noted,
            };
            if args.json {
                crate::json_out::data("works-index", &report);
            } else {
                println!(
                    "{}: {} work(s) read again{}",
                    report.repository,
                    report.folders,
                    if report.items { ", and the items" } else { "" }
                );
            }
            0
        }
        Err(e) => e.emit("canon works-index", args.json),
    }
}

/// Copies the database to `--output`. Without a database there is nothing to copy, and no file is made.
fn backup(args: &WorksBackupArgs) -> Result<WorksBackupReport, CliError> {
    let repo = resolve_repo_root(&args.repo);
    if !repo.is_dir() {
        return Err(
            crate::read_cause::repo_io_error(format!("`{}` is no folder", repo.display()))
                .field("/repo"),
        );
    }
    let db = database(&repo)?;
    let output = args.output.display().to_string();
    if !db.is_file() {
        return Ok(WorksBackupReport { output, bytes: 0 });
    }
    let failed = |error: std::io::Error| crate::write_mode::unwritable(&args.output, &error);
    // the copy takes the place of an earlier one only when it is whole
    let mut part = args.output.clone().into_os_string();
    part.push(format!(".part-{}", std::process::id()));
    let part = PathBuf::from(part);
    let copied = copy(&db, &part).and_then(|bytes| {
        std::fs::rename(&part, &args.output).map_err(DbError::File)?;
        Ok(bytes)
    });
    match copied {
        Ok(bytes) => Ok(WorksBackupReport { output, bytes }),
        Err(error) => {
            let _ = std::fs::remove_file(&part);
            Err(match error {
                DbError::File(error) => failed(error),
                other => db_error(&other),
            })
        }
    }
}

/// Copies the database `db` into the new file `to`, for its owner alone, and gives its size.
fn copy(db: &Path, to: &Path) -> Result<u64, DbError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // SQLite copies into a file that is there when it is empty
    let file = options.open(to).map_err(DbError::File)?;
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(30))?;
    conn.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
    file.sync_all().map_err(DbError::File)?;
    Ok(file.metadata().map_err(DbError::File)?.len())
}

pub(crate) fn run_backup(args: &WorksBackupArgs) -> u8 {
    match backup(args) {
        Ok(report) => {
            if report.bytes == 0 {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works-backup", &report);
            } else if report.bytes == 0 {
                println!("there is no database of the works yet, and nothing was copied");
            } else {
                println!(
                    "copied the works to {} ({} bytes)",
                    report.output, report.bytes
                );
            }
            0
        }
        Err(e) => e.emit("canon works-backup", args.json),
    }
}
