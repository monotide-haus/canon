//! Applying the renaming under its backup and journal, and reverting it from them.

use canon_store::git::GitCall;
use canon_store::sqlite_tier::SqliteTier;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use super::planning::files_under;
use super::planning::rel;
use super::FileMove;
use super::Plan;
use super::RowPlan;
use super::JOURNAL;
use super::MANIFEST;
use super::SNAPSHOT_DIR;

// ------------------------------------------------------------------ .gitignore
/// `.gitignore` text with the negations that name the renamed kind directory rewritten.
pub fn rewrite_gitignore(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            if !line.trim_start().starts_with('#')
                && line.contains(canon_store::partition::LEGACY_KIND_DIR)
            {
                line.replace(canon_store::partition::LEGACY_KIND_DIR, "kind=evidence")
            } else {
                line.to_string()
            }
        })
        .collect()
}

// ------------------------------------------------------------------ applying

/// The journal [`revert`] reads.
#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    moves: Vec<FileMove>,
    sqlite: Option<JournalRows>,
    /// The old `.gitignore` line numbers rewritten.
    gitignore: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct JournalRows {
    path: String,
    rows: Vec<JournalRow>,
}

#[derive(Debug, Serialize, Deserialize)]
struct JournalRow {
    from: (String, String, String),
    to: (String, String, String),
    old_body: Value,
    new_body: Value,
}

fn journal_rows(path: String, rows: &RowPlan) -> JournalRows {
    JournalRows {
        path,
        rows: rows
            .rekeys
            .iter()
            .zip(&rows.old_bodies)
            .map(|(r, old)| JournalRow {
                from: r.from.clone(),
                to: r.to.clone(),
                old_body: old.clone(),
                new_body: r.body.clone(),
            })
            .collect(),
    }
}

pub(crate) fn git(repo: &Path, args: &[&str], stdin: Option<&str>) -> Result<(), String> {
    let mut call = GitCall::new(repo).args(args);
    if let Some(text) = stdin {
        call = call.stdin(text.as_bytes());
    }
    call.run().map(drop).map_err(|e| {
        if e.is_exit() {
            format!("`git {}` failed: {}", args.join(" "), e.stderr_text())
        } else {
            e.to_string()
        }
    })
}

/// Stage the renames of tracked files the way `git mv` does: the old path leaves the index, the new one joins it.
fn stage_moves(repo: &Path, pairs: &[(&str, &str)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    let old: String = pairs.iter().map(|(from, _)| format!("{from}\0")).collect();
    let new: String = pairs.iter().map(|(_, to)| format!("{to}\0")).collect();
    git(
        repo,
        &[
            "rm",
            "--cached",
            "-q",
            "--ignore-unmatch",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ],
        Some(&old),
    )?;
    git(
        repo,
        &["add", "-f", "--pathspec-from-file=-", "--pathspec-file-nul"],
        Some(&new),
    )
}

/// Where the journal and the copies of what [`apply`] rewrites go.
pub fn backup_dir(repo: &Path, existing: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = existing {
        return Ok(dir);
    }
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    let base = repo.join(canon_model::paths::MIGRATE_BACKUP_DIR);
    let mut dir = base.join(&stamp);
    let mut n = 1;
    while dir.exists() {
        dir = base.join(format!("{stamp}-{n}"));
        n += 1;
    }
    crate::legacy::ensure_backup_ignored(&base)
        .map_err(|e| format!("could not create {}: {e}", base.display()))?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Apply the renaming (module doc, steps 3–8). `backup` already holds the copies of [`Plan::backed_up`]. A
/// step that fails reverts the ones before it, so the repo is as it was (the error says so).
pub fn apply(repo: &Path, plan: &Plan, backup: &Path, git_tree: bool) -> Result<(), String> {
    let journal = Journal {
        moves: plan.moves.clone(),
        sqlite: plan
            .sqlite
            .as_ref()
            .map(|rows| journal_rows(canon_store::storage::PROGRESS_DB.to_string(), rows)),
        gitignore: !plan.gitignore_lines.is_empty(),
    };
    let text = serde_json::to_string_pretty(&journal).map_err(|e| e.to_string())?;
    std::fs::write(backup.join(JOURNAL), text)
        .map_err(|e| format!("could not write the journal: {e}"))?;
    match apply_steps(repo, plan, git_tree) {
        Ok(()) => Ok(()),
        Err(e) => match revert(repo, backup) {
            Ok(()) => Err(format!(
                "{e}; the renaming was reverted and nothing changed"
            )),
            Err(undo) => Err(format!(
                "{e}; reverting it failed too ({undo}): restore from {}",
                backup.display()
            )),
        },
    }
}

fn apply_steps(repo: &Path, plan: &Plan, git_tree: bool) -> Result<(), String> {
    for file in &plan.moves {
        let (from, to) = (repo.join(&file.from), repo.join(&file.to));
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create {}: {e}", rel(repo, parent)))?;
        }
        if file.rewritten {
            canon_store::write_atomic(&to, &file.new_bytes)
                .map_err(|e| format!("could not write {}: {e}", file.to))?;
            std::fs::remove_file(&from)
                .map_err(|e| format!("could not remove {}: {e}", file.from))?;
        } else {
            std::fs::rename(&from, &to)
                .map_err(|e| format!("could not move {} to {}: {e}", file.from, file.to))?;
        }
    }
    remove_empty_dirs(repo, plan.moves.iter().map(|m| m.from.as_str()));
    if git_tree {
        let pairs: Vec<(&str, &str)> = plan
            .moves
            .iter()
            .filter(|m| m.tracked)
            .map(|m| (m.from.as_str(), m.to.as_str()))
            .collect();
        stage_moves(repo, &pairs)?;
    }
    if !plan.gitignore_lines.is_empty() {
        let path = repo.join(".gitignore");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("could not read .gitignore: {e}"))?;
        std::fs::write(&path, rewrite_gitignore(&text))
            .map_err(|e| format!("could not write .gitignore: {e}"))?;
    }
    if let Some(rows) = &plan.sqlite {
        let db = repo.join(canon_store::storage::PROGRESS_DB);
        let tier = SqliteTier::connect(&db).map_err(|e| e.to_string())?;
        tier.rekey(&rows.rekeys)
            .map_err(|e| format!("could not re-key {}: {e}", rel(repo, &db)))?;
        tier.checkpoint().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Removes the directories `paths` leave empty, innermost first, up to (not including) a `kind=` directory's parent.
fn remove_empty_dirs<'a>(repo: &Path, paths: impl Iterator<Item = &'a str>) {
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for path in paths {
        let mut dir = repo.join(path);
        while dir.pop() {
            if dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("kind="))
                || dir
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("area="))
            {
                dirs.insert(dir.clone());
            } else {
                break;
            }
        }
    }
    let mut dirs: Vec<PathBuf> = dirs.into_iter().collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in dirs {
        let _ = std::fs::remove_dir(&dir);
    }
}

/// Undo [`apply`] from the journal in `backup`: the sqlite file, `canon.yaml`, `.gitignore` and every rewritten
/// file are restored from their copies and the moves are reverted.
pub fn revert(repo: &Path, backup: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(backup.join(JOURNAL))
        .map_err(|e| format!("no renaming journal in {}: {e}", backup.display()))?;
    let journal: Journal = serde_json::from_str(&text)
        .map_err(|e| format!("the journal in {} is unreadable: {e}", backup.display()))?;
    // Files: reverse each move; a rewritten file comes back from its copy.
    for file in journal.moves.iter().rev() {
        let (from, to) = (repo.join(&file.from), repo.join(&file.to));
        if file.rewritten {
            let _ = std::fs::remove_file(&to);
        } else if to.exists() {
            if let Some(parent) = from.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&to, &from)
                .map_err(|e| format!("could not move {} back to {}: {e}", file.to, file.from))?;
        }
    }
    // Every copy in the backup goes back where it was (rewritten evidence files, `.gitignore`, `canon.yaml`).
    let mut copies = Vec::new();
    files_under(backup, &mut copies);
    for copy in copies {
        let relative = copy.strip_prefix(backup).unwrap_or(&copy);
        if relative == Path::new(JOURNAL)
            || relative == Path::new(MANIFEST)
            || relative.starts_with(SNAPSHOT_DIR)
        {
            continue;
        }
        let target = repo.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&copy, &target)
            .map_err(|e| format!("could not restore {}: {e}", relative.display()))?;
    }
    remove_empty_dirs(repo, journal.moves.iter().map(|m| m.to.as_str()));
    if is_git_tree(repo) {
        let tracked: Vec<&FileMove> = journal.moves.iter().filter(|m| m.tracked).collect();
        let pairs: Vec<(&str, &str)> = tracked
            .iter()
            .map(|m| (m.to.as_str(), m.from.as_str()))
            .collect();
        stage_moves(repo, &pairs)?;
    }
    Ok(())
}

pub(crate) fn is_git_tree(repo: &Path) -> bool {
    GitCall::new(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .run()
        .is_ok_and(|out| out.stdout_trimmed() == "true")
}
