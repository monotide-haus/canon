//! What `canon migrate` asks git about the working tree.

use canon_store::git::GitCall;
use std::path::Path;
use std::path::PathBuf;

use super::preview::rel;
use crate::migrate_progress;

pub(crate) fn git_run(repo: &Path, args: &[&str]) -> Result<(), String> {
    GitCall::new(repo).args(args).run().map(drop).map_err(|e| {
        if e.is_exit() {
            format!("`git {}` failed: {}", args.join(" "), e.stderr_text())
        } else {
            e.to_string()
        }
    })
}

pub(crate) fn git_output(repo: &Path, args: &[&str]) -> Option<String> {
    GitCall::new(repo)
        .args(args)
        .run()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn in_git_work_tree(repo: &Path) -> bool {
    git_output(repo, &["rev-parse", "--is-inside-work-tree"])
        .is_some_and(|out| out.trim() == "true")
}

/// Whether git tracks anything at `path`.
pub(crate) fn is_tracked(repo: &Path, path: &Path) -> bool {
    git_output(repo, &["ls-files", "--", &rel(repo, path)])
        .is_some_and(|out| !out.trim().is_empty())
}

/// `git status` lines for uncommitted changes under `paths`, untracked
/// files included; `None` when they are clean.
pub(crate) fn uncommitted(repo: &Path, paths: &[PathBuf]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut args = vec![
        "status".to_string(),
        "--porcelain".to_string(),
        "--untracked-files=all".to_string(),
        "--".to_string(),
    ];
    args.extend(paths.iter().map(|path| rel(repo, path)));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = git_output(repo, &args)?;
    // The progress database is never committed and the progress step moves it: an untracked old file is not a change to commit.
    let lines: Vec<String> = out
        .lines()
        .filter(|line| {
            !line
                .get(3..)
                .is_some_and(|path| migrate_progress::is_progress_file(path.trim_matches('"')))
        })
        .map(|line| format!("  {line}"))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
