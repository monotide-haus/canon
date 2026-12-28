//! The snapshot of everything `canon migrate` may touch, and the hashes it left.

use canon_store::git::GitCall;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use super::applying::is_git_tree;
use super::planning::sha256_hex;
use super::MANIFEST;
use super::SEALED;
use super::SNAPSHOT_DIR;

// ------------------------------------------------------- the revert of the whole migrate

/// One file of the snapshot: what [`revert_plan`](super::revert_plan) compares the tree against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) sha256: String,
    /// Unix permission bits (0 where the platform has none).
    pub(crate) mode: u32,
    /// The target of a symlink (then `sha256` is of the target text).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) link: Option<String>,
}

/// The state of everything `canon migrate` may touch, taken before it acts ([`snapshot`]).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    /// Repo-relative files and directories the snapshot covers.
    pub(crate) scope: Vec<String>,
    pub(crate) files: BTreeMap<String, Entry>,
    pub(crate) dirs: BTreeSet<String>,
    /// `git ls-files -s` entries of the scope (absent outside a git work tree).
    pub(crate) index: Option<Vec<String>>,
}

/// What [`scan`] found.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub(crate) files: BTreeMap<String, Entry>,
    pub(crate) dirs: BTreeSet<String>,
}

/// Paths the snapshot leaves out: the backups themselves, the content-addressed artifact store (migrate does not
/// touch it) and the progress database under either of its names with its sidecars, which the revert treats on its own
/// ([`crate::migrate_progress`]: a copy and a fingerprint, since rows written after the migrate are kept).
fn skipped(relative: &str) -> bool {
    let under = |dir: &str| {
        relative == dir
            || relative
                .strip_prefix(dir)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    under(canon_model::paths::MIGRATE_BACKUP_DIR)
        || under(canon_model::paths::ARTIFACTS_SHA256_DIR)
        || crate::migrate_progress::is_progress_file(relative)
}

fn in_scope(scope: &[String], relative: &str) -> bool {
    !skipped(relative)
        && scope.iter().any(|s| {
            relative == s
                || relative
                    .strip_prefix(s.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
}

/// The scope of the snapshot: `canon.yaml`, `.gitignore`, `AGENTS.md`, `.canon/` and every path in `extra` (the
/// places the other migrate steps read and write: spec roots, hooks, the skill install), repo-relative
/// and without the paths another entry holds.
pub fn scope(repo: &Path, extra: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    let mut all: BTreeSet<String> = [".canon", "canon.yaml", ".gitignore", "AGENTS.md"]
        .into_iter()
        .map(str::to_string)
        .collect();
    for path in extra {
        let relative = if path.is_absolute() {
            path.strip_prefix(repo).map(Path::to_path_buf).ok()
        } else {
            Some(path)
        };
        if let Some(relative) = relative {
            let text = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if !text.is_empty() && !text.starts_with("..") {
                all.insert(text);
            }
        }
    }
    let kept: Vec<String> = all
        .iter()
        .filter(|p| {
            !all.iter().any(|other| {
                other != *p
                    && p.strip_prefix(other.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
        })
        .cloned()
        .collect();
    kept
}

#[cfg(unix)]
fn mode_of(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn mode_of(_: &std::fs::Metadata) -> u32 {
    0
}

fn walk(repo: &Path, relative: &str, tree: &mut Tree) -> Result<(), String> {
    if skipped(relative) {
        return Ok(());
    }
    let path = repo.join(relative);
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return Ok(());
    };
    if meta.is_dir() {
        tree.dirs.insert(relative.to_string());
        let mut names: Vec<String> = std::fs::read_dir(&path)
            .map_err(|e| format!("could not read {relative}: {e}"))?
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            walk(repo, &format!("{relative}/{name}"), tree)?;
        }
    } else if meta.file_type().is_symlink() {
        let target = std::fs::read_link(&path)
            .map_err(|e| format!("could not read the link {relative}: {e}"))?
            .to_string_lossy()
            .into_owned();
        tree.files.insert(
            relative.to_string(),
            Entry {
                sha256: sha256_hex(target.as_bytes()),
                mode: 0,
                link: Some(target),
            },
        );
    } else if meta.is_file() {
        let bytes = std::fs::read(&path).map_err(|e| format!("could not read {relative}: {e}"))?;
        tree.files.insert(
            relative.to_string(),
            Entry {
                sha256: sha256_hex(&bytes),
                mode: mode_of(&meta),
                link: None,
            },
        );
    }
    Ok(())
}

pub(crate) fn scan(repo: &Path, scope: &[String]) -> Result<Tree, String> {
    let mut tree = Tree::default();
    for entry in scope {
        walk(repo, entry, &mut tree)?;
    }
    Ok(tree)
}

/// `git ls-files -s` entries (`<mode> <sha> <stage>\t<path>`) of the scope.
pub(crate) fn index_entries(repo: &Path, scope: &[String]) -> Result<Vec<String>, String> {
    let out = GitCall::new(repo)
        .args(["ls-files", "-s", "-z"])
        .tree_listing()
        .run()
        .map_err(|e| {
            if e.is_exit() {
                format!("`git ls-files` failed: {}", e.stderr_text())
            } else {
                e.to_string()
            }
        })?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|e| {
            e.split_once('\t')
                .is_some_and(|(_, path)| in_scope(scope, path))
        })
        .map(str::to_string)
        .collect())
}

/// Copy everything `canon migrate` may touch (`scope`), and the git index entries of it, under `backup`, before the
/// first step acts: [`revert_plan`](super::revert_plan) and [`revert_apply`](super::revert_apply) restore exactly this state, whatever the steps did (the
/// renaming, spec and change moves, hooks and skill, the ledger compaction, the review pins, the index rebuild).
pub fn snapshot(repo: &Path, backup: &Path, scope: &[String]) -> Result<(), String> {
    let tree = scan(repo, scope)?;
    let copies = backup.join(SNAPSHOT_DIR);
    for (relative, entry) in &tree.files {
        if entry.link.is_some() {
            continue;
        }
        let to = copies.join(relative);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
        }
        std::fs::copy(repo.join(relative), &to)
            .map_err(|e| format!("could not copy {relative} into the backup: {e}"))?;
    }
    let index = if is_git_tree(repo) {
        Some(index_entries(repo, scope)?)
    } else {
        None
    };
    let manifest = Manifest {
        scope: scope.to_vec(),
        files: tree.files,
        dirs: tree.dirs,
        index,
    };
    let text = serde_json::to_string(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(backup.join(MANIFEST), text)
        .map_err(|e| format!("could not write the tree manifest: {e}"))
}

/// Derived or physical state a later run rewrites without a human's act: the search and scenario indexes, the lock,
/// the progress database under either name and its sidecars.
pub(crate) fn derived(relative: &str) -> bool {
    let under = |dir: &str| relative == dir.trim_end_matches('/') || relative.starts_with(dir);
    under(&format!("{}/", canon_model::paths::INDEX_DIR))
        || under(canon_model::paths::SCENARIO_INDEX_GITIGNORE)
        || relative == canon_model::paths::SCENARIO_INDEX_LOCK_FILE
        || relative == canon_model::paths::REPO_WRITE_LOCK_FILE
        || crate::migrate_progress::is_progress_file(relative)
}

/// Records, next to the snapshot, the hash of every file of its scope as `canon migrate` left it, after its last
/// step. [`revert_plan`](super::revert_plan) refuses a revert that would restore or remove a file whose hash differs.
pub fn seal(repo: &Path, backup: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(backup.join(MANIFEST))
        .map_err(|e| format!("no tree manifest in {}: {e}", backup.display()))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| {
        format!(
            "the tree manifest in {} is unreadable: {e}",
            backup.display()
        )
    })?;
    let now = scan(repo, &manifest.scope)?;
    let hashes: BTreeMap<&String, &String> = now
        .files
        .iter()
        .map(|(path, entry)| (path, &entry.sha256))
        .collect();
    let text = serde_json::to_string(&hashes).map_err(|e| e.to_string())?;
    std::fs::write(backup.join(SEALED), text).map_err(|e| format!("could not write {SEALED}: {e}"))
}
