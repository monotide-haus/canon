//! Walking, staging and flushing the files the migration reads and writes.

use canon_model::paths;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use crate::cli_error::CliError;

pub(crate) fn collect_json_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    Ok(collect_all_files(dir)?
        .into_iter()
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect())
}

pub(crate) fn collect_all_files(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    walk_files(dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CliError> {
    let entries = fs::read_dir(dir).map_err(|e| {
        crate::read_cause::repo_error(format!(
            "cannot inspect `{}` for 0.58b format migration: {e}",
            dir.display()
        ))
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot read directory entry under `{}`: {e}",
                dir.display()
            ))
        })?;
        let path = entry.path();
        let ft = entry.file_type().map_err(|e| {
            crate::read_cause::repo_error(format!(
                "cannot inspect file type of `{}`: {e}",
                path.display()
            ))
        })?;
        if ft.is_dir() {
            let name = entry.file_name();
            if name == "_staging" || name == "_staging_divergence" {
                continue;
            }
            walk_files(&path, out)?;
        } else if ft.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

/// Remove scratch files (`plan.json`, `tmp/`) once a 0.58b migration reaches `JournalState::Complete`.
pub(crate) fn cleanup_completed_migrate_scratch(repo: &Path) {
    let plan_path = repo.join(paths::MIGRATE_DIR).join("plan.json");
    if plan_path.exists() {
        let _ = fs::remove_file(&plan_path);
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}

pub(crate) fn rel_slash(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Stage one file for two-phase batch write under `.canon/migrate/tmp/` (excluded by Set 1 so
/// a crash before rename never leaves untracked `.tmp` files inside `.canon/ledger/` or `.canon/archive/`).
pub(crate) fn write_staged_tmp(
    repo: &Path,
    path: &Path,
    idx: usize,
    bytes: &[u8],
    dirs_to_sync: &mut BTreeSet<PathBuf>,
) -> std::io::Result<PathBuf> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    if !dirs_to_sync.contains(dir) {
        let mut cursor = dir;
        loop {
            dirs_to_sync.insert(cursor.to_path_buf());
            if cursor.exists() {
                break;
            }
            match cursor.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => cursor = parent,
                _ => break,
            }
        }
        fs::create_dir_all(dir)?;
    }
    let tmp_dir = repo.join(paths::MIGRATE_DIR).join("tmp");
    fs::create_dir_all(&tmp_dir)?;
    let tmp_path = tmp_dir.join(format!("stage-{}-{idx}.tmp", std::process::id()));
    fs::write(&tmp_path, bytes)?;
    Ok(tmp_path)
}

/// Durably flush every staged `.tmp` file via per-file `sync_all()` before renaming into place
/// (two-phase batch durability — never relies on async `sync(1)`).
pub(crate) fn flush_staged_data(staged: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(1, 8));
    if staged.len() <= 64 || workers == 1 {
        for (tmp, _) in staged {
            let f = fs::OpenOptions::new().write(true).open(tmp)?;
            f.sync_all()?;
        }
        return Ok(());
    }
    let chunk_size = staged.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in staged.chunks(chunk_size) {
            handles.push(scope.spawn(move || -> std::io::Result<()> {
                for (tmp, _) in chunk {
                    let f = fs::OpenOptions::new().write(true).open(tmp)?;
                    f.sync_all()?;
                }
                Ok(())
            }));
        }
        for handle in handles {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => return Err(e),
                Err(_) => {
                    return Err(std::io::Error::other(
                        "staged file sync worker thread panicked",
                    ));
                }
            }
        }
        Ok(())
    })
}

pub(crate) fn sync_parent_dir(path: &Path) {
    if let Some(parent) = path.parent() {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}
