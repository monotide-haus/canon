//! What git says about the repository and its files.

use canon_store::git::GitCall;
use canon_store::git::GitError;
use std::collections::BTreeSet;
use std::path::Path;

use super::files::rel_slash;
use crate::cli_error::refused;
use crate::cli_error::CliError;

pub(crate) fn in_git_work_tree(repo: &Path) -> bool {
    GitCall::new(repo)
        .args(["rev-parse", "--is-inside-work-tree"])
        .run()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true")
}

pub(crate) fn git_head_sha(repo: &Path) -> Option<String> {
    let out = GitCall::new(repo).args(["rev-parse", "HEAD"]).run().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub(crate) fn git_canon_tree_sha(repo: &Path) -> Option<String> {
    let out = GitCall::new(repo)
        .args(["rev-parse", "HEAD:.canon"])
        .run()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

pub(crate) fn is_git_tracked(repo: &Path, path: &Path) -> bool {
    if !in_git_work_tree(repo) {
        return true;
    }
    let rel = rel_slash(repo, path);
    GitCall::new(repo)
        .args(["ls-files", "--error-unmatch", "--", &rel])
        .run()
        .is_ok()
}

pub(crate) fn is_git_ignored(repo: &Path, path: &Path) -> bool {
    if !in_git_work_tree(repo) {
        return false;
    }
    let rel = rel_slash(repo, path);
    GitCall::new(repo)
        .args(["check-ignore", "-q", "--", &rel])
        .run()
        .is_ok()
}

/// Of the repo-relative `rels`, those git ignores in the work tree. Outside git nothing is ignored.
pub(crate) fn ignored_record_paths<'a>(
    repo: &Path,
    rels: impl Iterator<Item = &'a str>,
) -> Result<BTreeSet<String>, CliError> {
    if !in_git_work_tree(repo) {
        return Ok(BTreeSet::new());
    }
    let mut input = Vec::new();
    for rel in rels {
        input.extend_from_slice(rel.as_bytes());
        input.push(0);
    }
    let asked = GitCall::new(repo)
        .args(["check-ignore", "-z", "--stdin"])
        .stdin(&input)
        .tree_listing()
        .run();
    match asked {
        Ok(out) => Ok(out
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect()),
        // Exit 1: git ignores none of them.
        Err(GitError::Exit { code: Some(1), .. }) => Ok(BTreeSet::new()),
        Err(e) => Err(refused(
            "MIGRATION_INVALID",
            format!("cannot ask git which migrated files it ignores: {e}"),
        )),
    }
}

pub(crate) fn git_tree_paths_under_canon(repo: &Path, commit: &str) -> BTreeSet<String> {
    let Ok(out) = GitCall::new(repo)
        .args(["ls-tree", "-r", "--name-only", commit, "--", ".canon"])
        .run()
    else {
        return BTreeSet::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}
