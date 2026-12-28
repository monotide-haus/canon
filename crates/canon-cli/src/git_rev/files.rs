//! Reading files at the commit a command judges: what git tracks, one committed file or directory, and the spec roots.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use canon_store::code_commit;
use canon_store::git::GitCall;

use crate::cli_error::CliError;
use crate::git_rev::git;
use crate::git_rev::scratch::Scratch;

/// The paths git tracks, one answer per repository asked about.
static TRACKED: Mutex<BTreeMap<PathBuf, Option<Arc<[String]>>>> = Mutex::new(BTreeMap::new());

/// Every path git tracks below `repo`, repo-relative with `/` separators, listed once per process and repository.
/// `None` when git cannot list them: no git, or outside a work tree.
pub fn tracked_files(repo: &Path) -> Option<Arc<[String]>> {
    TRACKED
        .lock()
        .expect("the tracked-files cache is not poisoned")
        .entry(repo.to_path_buf())
        .or_insert_with(|| {
            if code_commit::named().is_some() {
                return code_commit::files(repo).map(Into::into);
            }
            let listed = GitCall::new(repo)
                .args(["ls-files", "-z"])
                .tree_listing()
                .run()
                .ok()?;
            Some(
                listed
                    .stdout
                    .split(|&b| b == 0)
                    .filter(|name| !name.is_empty())
                    .map(|name| String::from_utf8_lossy(name).into_owned())
                    .collect(),
            )
        })
        .clone()
}

/// Every file of the working tree, repo-relative with `/` separators: the tracked ones that are still there and the
/// untracked ones `.gitignore` does not hide. `None` when git cannot list them.
pub fn worktree_files(repo: &Path) -> Option<Vec<String>> {
    if code_commit::named().is_some() {
        return code_commit::files(repo);
    }
    let listed = |extra: &[&str]| {
        GitCall::new(repo)
            .args(["ls-files", "-z"])
            .args(extra)
            .tree_listing()
            .run()
            .ok()
            .map(|out| out.stdout)
    };
    let names = |bytes: &[u8]| -> Vec<String> {
        bytes
            .split(|&b| b == 0)
            .filter(|name| !name.is_empty())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect()
    };
    let present = names(&listed(&["--cached", "--others", "--exclude-standard"])?);
    let gone: HashSet<String> = names(&listed(&["--deleted"])?).into_iter().collect();
    Some(
        present
            .into_iter()
            .filter(|name| !gone.contains(name))
            .collect(),
    )
}

/// The bytes of the product file at `path` (relative to `repo`, `/` separators) in the commit that is named; `None` for
/// what is read from the disk: everything in local mode, a file under `.canon/` or a spec root, which are records, and
/// one the commit does not have ([`code_commit::committed`]).
pub fn committed_file(repo: &Path, path: &str) -> std::io::Result<Option<Vec<u8>>> {
    if code_commit::named().is_none() {
        return Ok(None);
    }
    let own = path.trim_start_matches("./");
    let is_spec = spec_root_prefixes(repo).is_ok_and(|roots| {
        roots.iter().any(|root| {
            own.strip_prefix(root.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    });
    if is_spec {
        return Ok(None);
    }
    code_commit::committed(repo, path)
}

/// The text of the file at `path` (relative to `repo`, `/` separators) as the code that is judged holds it: the working
/// tree's, or the named commit's ([`committed_file`]).
pub fn read_text(repo: &Path, path: &str) -> std::io::Result<String> {
    match committed_file(repo, path)? {
        Some(bytes) => String::from_utf8(bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        None => std::fs::read_to_string(repo.join(path)),
    }
}

/// The directory at `path` (relative to `repo`) as the named commit holds it, written out for a reader that walks a
/// directory; removed when dropped. `None` in local mode, for a record, and when the commit has no such directory.
pub(crate) fn committed_dir(repo: &Path, path: &Path) -> Option<ExportedDir> {
    let commit = code_commit::named()?;
    if path.starts_with(canon_model::paths::CANON_DIR) {
        return None;
    }
    let scratch = Scratch::open(repo).ok()?;
    let top = format!("{commit}:./{}", path.to_string_lossy().replace('\\', "/"));
    let _ = std::fs::remove_file(scratch.index.index_file());
    git(repo, Some(&scratch.index), &["read-tree", &top], None).ok()?;
    let out = TempIndex::new();
    std::fs::create_dir_all(&out.0).ok()?;
    let prefix = format!("--prefix={}/", out.0.to_str()?);
    git(
        repo,
        Some(&scratch.index),
        &["checkout-index", "-a", &prefix],
        None,
    )
    .ok()?;
    Some(ExportedDir(out))
}

/// A directory of a commit on disk ([`committed_dir`]).
#[derive(Debug)]
pub(crate) struct ExportedDir(TempIndex);

impl ExportedDir {
    pub(crate) fn path(&self) -> &Path {
        &self.0 .0
    }
}

/// A temporary index file, removed when dropped (also on error paths).
#[derive(Debug)]
pub(crate) struct TempIndex(pub(crate) PathBuf);

impl TempIndex {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "canon-index-{}-{nanos}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        Self(dir)
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Repo-relative directories (no trailing slash) of every configured spec root inside the repo.
pub(crate) fn spec_root_prefixes(repo: &Path) -> Result<Vec<String>, CliError> {
    let roots = crate::inventory::load_spec_roots(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    Ok(roots
        .iter()
        .filter_map(|r| r.root.strip_prefix(repo).ok())
        .filter(|rel| {
            rel.components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        })
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| !rel.is_empty())
        .collect())
}
