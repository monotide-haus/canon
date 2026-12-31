//! `canon migrate-revert`: what changed since the migrate, the plan of the revert and its run.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use super::JOURNAL;
use super::MANIFEST;
use super::SEALED;
use super::SNAPSHOT_DIR;
use super::applying::git;
use super::applying::is_git_tree;
use super::planning::rel;
use super::tree::Entry;
use super::tree::Manifest;
use super::tree::derived;
use super::tree::index_entries;
use super::tree::scan;
use crate::safety::Effect;

/// The files the revert would restore or remove that differ from what the migrate left (or did not exist then, or
/// were deleted since): a later edit, deletion, approval or record version, whoever's. Empty when the backup holds no
/// seal (an older one).
fn changed_since_migrate(
    repo: &Path,
    backup: &Path,
    manifest: &Manifest,
    diff: &Diff,
) -> Result<Vec<String>, String> {
    let Ok(text) = std::fs::read_to_string(backup.join(SEALED)) else {
        return Ok(Vec::new());
    };
    let sealed: BTreeMap<String, String> = serde_json::from_str(&text)
        .map_err(|e| format!("{SEALED} in {} is unreadable: {e}", backup.display()))?;
    let now = scan(repo, &manifest.scope)?;
    let rewritten = crate::migrate_briefs::journal_paths(backup);
    let mut changed: Vec<String> = diff
        .restore
        .iter()
        .chain(&diff.remove)
        .filter(|path| !path.ends_with('/') && !derived(path) && !rewritten.contains(path.as_str()))
        .filter(|path| {
            sealed.get(path.as_str()) != now.files.get(path.as_str()).map(|entry| &entry.sha256)
        })
        .cloned()
        .collect();
    changed.sort();
    changed.dedup();
    Ok(changed)
}

/// What the tree differs from the snapshot by.
#[derive(Debug, Default, PartialEq, Eq)]
struct Diff {
    /// Files changed or gone since the snapshot, and directories gone (trailing `/`).
    restore: Vec<String>,
    /// Files (and directories, trailing `/`) the snapshot did not have.
    remove: Vec<String>,
    /// The git index entries of the scope differ.
    index: bool,
}

impl Diff {
    fn is_empty(&self) -> bool {
        *self == Diff::default()
    }
}

fn diff(repo: &Path, manifest: &Manifest) -> Result<Diff, String> {
    let now = scan(repo, &manifest.scope)?;
    let mut out = Diff::default();
    for (path, entry) in &manifest.files {
        if now.files.get(path) != Some(entry) {
            out.restore.push(path.clone());
        }
    }
    out.restore.extend(
        manifest
            .dirs
            .iter()
            .filter(|d| !now.dirs.contains(*d))
            .map(|d| format!("{d}/")),
    );
    out.remove.extend(
        now.files
            .keys()
            .filter(|p| !manifest.files.contains_key(*p))
            .cloned(),
    );
    out.remove.extend(
        now.dirs
            .iter()
            .filter(|d| !manifest.dirs.contains(*d))
            .map(|d| format!("{d}/")),
    );
    if let Some(saved) = &manifest.index {
        out.index = is_git_tree(repo) && index_entries(repo, &manifest.scope)? != *saved;
    }
    Ok(out)
}

/// What `canon migrate-revert` would do: restore the tree and the git index to the snapshot.
#[derive(Debug)]
pub struct RevertPlan {
    backup: PathBuf,
    manifest: Manifest,
    diff: Diff,
    /// Restoring puts back an `Approved:` digest or a review pin: the human's (0.31 `brief-format`).
    briefs: crate::migrate_briefs::RevertNote,
    /// What happens to the progress database, which the snapshot does not hold (0.51 F9).
    progress: Option<crate::migrate_progress::Revert>,
}

impl RevertPlan {
    /// Whether the revert restores an `Approved:` line or a review pin.
    pub fn rebinds(&self) -> bool {
        self.briefs.rebinds
    }

    /// The backup directory the plan restores from.
    pub fn backup(&self) -> &Path {
        &self.backup
    }

    /// Nothing differs: the repo already is as the snapshot recorded it.
    pub fn is_empty(&self) -> bool {
        self.diff.is_empty()
            && self
                .progress
                .as_ref()
                .is_none_or(crate::migrate_progress::Revert::is_empty)
    }

    /// The plan as effects, in the order [`revert_apply`] acts.
    pub fn effects(&self) -> Vec<Effect> {
        let mut out = Vec::new();
        out.extend(
            self.diff
                .remove
                .iter()
                .map(|p| Effect::path("remove", p.clone()).detail("not there before the migrate")),
        );
        out.extend(
            self.diff
                .restore
                .iter()
                .map(|p| Effect::path("restore", p.clone()).detail("from the backup")),
        );
        if self.diff.index {
            out.push(Effect::record("restore", "git index").detail(
                "the staged paths of the migrate's scope, as before (the `git mv`s undone)",
            ));
        }
        out.extend(
            self.progress
                .iter()
                .flat_map(crate::migrate_progress::Revert::effects),
        );
        out
    }

    /// The line the committed revert says about the progress database, when the backup holds its copy.
    pub fn progress_line(&self) -> Option<String> {
        self.progress
            .as_ref()
            .map(crate::migrate_progress::Revert::done_line)
    }
}

/// The backup `--revert` restores: `given` (repo-relative or absolute), else the newest one holding a tree manifest.
pub fn find_backup(repo: &Path, given: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(dir) = given {
        let dir = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            repo.join(dir)
        };
        return if dir.join(MANIFEST).is_file() {
            Ok(dir)
        } else {
            Err(format!(
                "{} holds no {MANIFEST}: it is not a backup `canon migrate` 0.30 took",
                dir.display()
            ))
        };
    }
    let base = repo.join(canon_model::paths::MIGRATE_BACKUP_DIR);
    let mut found: Vec<(String, u32, PathBuf)> = std::fs::read_dir(&base)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().join(MANIFEST).is_file())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (stamp, n) = name.split_once('-').map_or((name.clone(), 0), |(s, n)| {
                (s.to_string(), n.parse().unwrap_or(0))
            });
            (stamp, n, e.path())
        })
        .collect();
    found.sort();
    found.pop().map(|(_, _, dir)| dir).ok_or_else(|| format!("no backup under {}/ holds a tree manifest: `canon migrate --commit` has not run here (or ran before 0.30)", canon_model::paths::MIGRATE_BACKUP_DIR))
}

/// Why a revert cannot be planned: the backup or the tree is not one a revert can use (`MIGRATION_INVALID`), or the tree holds
/// a change a revert would discard, or the environment the revert needs is not as the migrate left it (`MIGRATION_CONFLICT`).
#[derive(Debug)]
pub struct RevertRefusal {
    /// The state of the repository conflicts with the revert.
    pub conflict: bool,
    pub message: String,
}

impl From<String> for RevertRefusal {
    fn from(message: String) -> Self {
        Self {
            conflict: false,
            message,
        }
    }
}

impl RevertRefusal {
    fn conflict(message: String) -> Self {
        Self {
            conflict: true,
            message,
        }
    }
}

/// The plan that restores `repo` to the snapshot in `backup`, or why it cannot.
pub fn revert_plan(
    repo: &Path,
    backup: &Path,
    progress: Option<crate::migrate_progress::Revert>,
) -> Result<RevertPlan, RevertRefusal> {
    let text = std::fs::read_to_string(backup.join(MANIFEST))
        .map_err(|e| format!("no tree manifest in {}: {e}", backup.display()))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| {
        format!(
            "the tree manifest in {} is unreadable: {e}",
            backup.display()
        )
    })?;
    for (path, entry) in &manifest.files {
        if entry.link.is_none() && !backup.join(SNAPSHOT_DIR).join(path).is_file() {
            return Err(format!(
                "the backup {} lacks its copy of {path}; it cannot restore the repo",
                backup.display()
            )
            .into());
        }
    }
    let diff = diff(repo, &manifest)?;
    // A tree that already is the snapshot was reverted before: nothing the migrate wrote is left to protect.
    let briefs = crate::migrate_briefs::check_revert(repo, backup, diff.is_empty())?;
    let acts = crate::migrate_briefs::later_human_acts(
        repo,
        backup,
        SNAPSHOT_DIR,
        &diff.remove,
        &diff.restore,
    );
    if !acts.is_empty() {
        return Err(RevertRefusal::conflict(format!(
            "a human's approval was made after `canon migrate` ran, and a revert would discard it: {}; nothing was written. Revert by hand, or approve again after the revert",
            acts.join(", ")
        )));
    }
    let later = changed_since_migrate(repo, backup, &manifest, &diff)?;
    if !later.is_empty() {
        return Err(RevertRefusal::conflict(format!(
            "{} changed after `canon migrate` ran, and a revert would discard {}: {}; nothing was written. Revert by hand, or keep the change and leave the migrate in place",
            if later.len() == 1 { "a file" } else { "files" },
            if later.len() == 1 {
                "that change"
            } else {
                "those changes"
            },
            later.join(", ")
        )));
    }
    Ok(RevertPlan {
        backup: backup.to_path_buf(),
        manifest,
        diff,
        briefs,
        progress,
    })
}

#[cfg(unix)]
fn restore_file(target: &Path, copy: &Path, entry: &Entry) -> Result<(), String> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    if let Some(link) = &entry.link {
        symlink(link, target)
            .map_err(|e| format!("could not restore the link {}: {e}", target.display()))
    } else {
        std::fs::copy(copy, target)
            .map_err(|e| format!("could not restore {}: {e}", target.display()))?;
        std::fs::set_permissions(target, std::fs::Permissions::from_mode(entry.mode))
            .map_err(|e| format!("could not restore the mode of {}: {e}", target.display()))
    }
}

#[cfg(not(unix))]
fn restore_file(target: &Path, copy: &Path, _: &Entry) -> Result<(), String> {
    std::fs::copy(copy, target)
        .map(|_| ())
        .map_err(|e| format!("could not restore {}: {e}", target.display()))
}

/// Undo every step of `canon migrate`: files the migrate wrote
/// or moved are removed, every file it rewrote, moved or removed comes back from the backup, the progress database is
/// put back as [`crate::migrate_progress::Revert`] says, and the git index returns to its entries (the `git mv`s undone). It then re-reads the tree and
/// refuses to say done unless it equals the snapshot.
pub fn revert_apply(repo: &Path, plan: &RevertPlan) -> Result<(), String> {
    let (manifest, copies) = (&plan.manifest, plan.backup.join(SNAPSHOT_DIR));
    for path in plan.diff.remove.iter().filter(|p| !p.ends_with('/')) {
        let target = repo.join(path);
        std::fs::remove_file(&target).map_err(|e| format!("could not remove {path}: {e}"))?;
    }
    let mut gone_dirs: Vec<&str> = plan
        .diff
        .remove
        .iter()
        .filter_map(|p| p.strip_suffix('/'))
        .collect();
    gone_dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for dir in gone_dirs {
        let _ = std::fs::remove_dir(repo.join(dir));
    }
    for dir in plan.diff.restore.iter().filter_map(|p| p.strip_suffix('/')) {
        std::fs::create_dir_all(repo.join(dir))
            .map_err(|e| format!("could not recreate {dir}: {e}"))?;
    }
    for path in plan.diff.restore.iter().filter(|p| !p.ends_with('/')) {
        let entry = &manifest.files[path];
        let target = repo.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
        match std::fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&target)
                .map_err(|e| format!("could not clear {path}: {e}"))?,
            Ok(_) => {
                std::fs::remove_file(&target)
                    .map_err(|e| format!("could not clear {path}: {e}"))?;
            }
            Err(_) => {}
        }
        restore_file(&target, &copies.join(path), entry)?;
    }
    if let Some(progress) = &plan.progress {
        progress.apply(repo, &plan.backup)?;
    }
    if let (true, Some(saved)) = (is_git_tree(repo), &manifest.index) {
        let now = index_entries(repo, &manifest.scope)?;
        let paths: String = now
            .iter()
            .filter_map(|e| e.split_once('\t'))
            .map(|(_, p)| format!("{p}\0"))
            .collect();
        if !paths.is_empty() {
            git(
                repo,
                &["update-index", "--force-remove", "-z", "--stdin"],
                Some(&paths),
            )?;
        }
        let info: String = saved.iter().map(|e| format!("{e}\0")).collect();
        if !info.is_empty() {
            git(repo, &["update-index", "-z", "--index-info"], Some(&info))?;
        }
    }
    let left = diff(repo, manifest)?;
    if left.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the revert ran but the repo still differs from the backup in {} file(s), {} unexpected and {} index state; restore from {}",
            left.restore.len(),
            left.remove.len(),
            if left.index { "the" } else { "no" },
            plan.backup.display()
        ))
    }
}

/// `canon migrate-revert [--backup <DIR>] [--commit --plan-digest D]`: preview, then act.
pub fn run_revert(
    repo_args: &crate::cli::RepoArgs,
    backup: Option<&Path>,
    mode: &crate::safety::Mode,
    json: bool,
) -> u8 {
    use crate::cli_error::CliErrorExt as _;
    use crate::migrate::MigrateReport;
    use crate::safety;
    let repo = crate::context::resolve_repo_root(repo_args);
    let refused = |code: &'static str, message: String| {
        crate::cli_error::refused(code, message).hint(atip::Hint::text("run `canon migrate-revert` in a repo `canon migrate --commit` ran in, or name its backup with `--backup .canon/migrate-backup/<timestamp>`")).emit("canon migrate-revert", json)
    };
    // both progress database names: refused by name before anything else is read, as every opener of the file does
    if canon_store::storage::progress_db_state(&repo) == canon_store::storage::ProgressDbState::Both
    {
        return crate::progress_db::refusal(&canon_store::storage::ProgressDbRefusal {
            repo,
            state: canon_store::storage::ProgressDbState::Both,
        })
        .emit("canon migrate-revert", json);
    }
    let dir = match find_backup(&repo, backup) {
        Ok(dir) => dir,
        Err(e) => return refused("MIGRATION_INVALID", e),
    };
    let progress = match crate::migrate_progress::revert_plan(&repo, &dir) {
        Ok(progress) => progress,
        Err(e) => return e.emit("canon migrate-revert", json),
    };
    let plan = match revert_plan(&repo, &dir, progress) {
        Ok(plan) => plan,
        Err(e) => {
            return refused(
                if e.conflict {
                    "MIGRATION_CONFLICT"
                } else {
                    "MIGRATION_INVALID"
                },
                e.message,
            );
        }
    };
    let relative = rel(&repo, plan.backup());
    // What the plan read: the backup's manifest, its seal and its journal, and the repo as it is now at every path it restores or removes.
    let effects = plan.effects();
    let reads = safety::Reads::new()
        .path(&repo, &format!("{relative}/{MANIFEST}"))
        .path(&repo, &format!("{relative}/{SEALED}"))
        .path(&repo, &format!("{relative}/{JOURNAL}"))
        .effect_paths(&repo, &effects);
    let safe_plan = match safety::Plan::new("migrate-revert", effects, reads) {
        Ok(plan) => plan,
        Err(e) => return e.emit("canon migrate-revert", json),
    };
    let commit = match safe_plan.gate(mode) {
        Ok(commit) => commit,
        Err(e) => return e.emit("canon migrate-revert", json),
    };
    let mut log = crate::json_out::Log::new(json);
    if !commit {
        log.line(format!("canon migrate-revert: restores the repo to the state {relative}/ recorded before `canon migrate --commit`; anything written under those paths since is discarded"));
        for effect in safe_plan.effects().iter().take(50) {
            log.line(safety::effect_line(effect));
        }
        if safe_plan.effects().len() > 50 {
            log.line(format!(
                "  ... and {} more (`--json` lists every effect)",
                safe_plan.effects().len() - 50
            ));
        }
        if plan.is_empty() {
            log.line("canon migrate-revert: the repo already is as the backup recorded it; nothing to restore");
        }
        log.line(safe_plan.commit_hint());
        let report = MigrateReport {
            steps: log.into_lines(),
            policy: None,
            backup_dir: Some(relative),
            index_records_written: None,
            index: None,
            left_reviews: Vec::new(),
            plan: safe_plan.preview(),
        };
        if json {
            crate::json_out::data_with_next("migrate-revert", &report, &safe_plan.next_step("the plan only lists what the revert would restore; applying it takes its planDigest"));
        }
        return 0;
    }
    if plan.rebinds()
        && let Some(error) =
            crate::migrate_briefs::human_only("canon migrate-revert", &safe_plan.commit_command())
    {
        return error.emit("canon migrate-revert", json);
    }
    let committed = safe_plan.committed();
    if let Err(e) = revert_apply(&repo, &plan) {
        return crate::migrate::stopped("STOPPED", e, "the backup is intact: fix what the message names, then run `canon migrate-revert` again").emit("canon migrate-revert", json);
    }
    log.line(format!(
        "canon migrate-revert: restored {} path(s) and removed {} from {relative}/",
        committed
            .effects
            .iter()
            .filter(|e| e.action == "restore")
            .count(),
        committed
            .effects
            .iter()
            .filter(|e| e.action == "remove")
            .count()
    ));
    if let Some(line) = plan.progress_line() {
        log.line(line);
    }
    if json {
        crate::json_out::data(
            "migrate-revert",
            &MigrateReport {
                steps: log.into_lines(),
                policy: None,
                backup_dir: Some(relative),
                index_records_written: None,
                index: None,
                left_reviews: Vec::new(),
                plan: committed,
            },
        );
    }
    0
}
