//! The range of `canon gate check --diff` (0.59 F4) and of `canon items replace --diff`.
//!
//! Kept in its own module so `GATE_DIFF_INVALID` is attributed only to the commands that take a range.
//!
//! A pull request begins where its branch left the default branch of `origin` as the clone records it (0.62.3): when that
//! is later than the start of the range and the range does not already end on the default branch, the range is read from
//! there, so what a later merge of the default branch brought in is no part of it.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_store::git::GitCall;

use crate::cli_error::CliError;

/// What a `--diff` range says of a pull request.
#[derive(Debug)]
pub struct Diff {
    /// The changed repository-relative paths, sorted.
    pub paths: Vec<String>,
    /// The ones of them the range adds.
    pub added: BTreeSet<String>,
    /// Why no change's answer serves another one: canon cannot tell what the pull request itself recorded.
    pub unshared: Option<&'static str>,
    /// The two ends of the commits the range brings in, for [`first_changed`].
    commits: (String, String),
}

/// `range` for git, with the commit that is judged where it leaves one out.
/// Rejects flag-like ranges (starting with `-`), empty ranges, NUL, and whitespace fail-closed.
fn checked(range: &str) -> Result<Cow<'_, str>, CliError> {
    let trimmed = range.trim();
    if trimmed.is_empty()
        || trimmed != range
        || trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(crate::cli_error::refused(
            "GATE_DIFF_INVALID",
            format!("invalid git revision range `{range}` for --diff"),
        )
        .field("/diff")
        .hint(atip::Hint::text(crate::served::or(
            "pass a git revision range such as `origin/main..HEAD` or `<base>..<head>`",
            "pass a range of two full commit ids, `<base>..<head>`",
        ))));
    }
    Ok(canon_store::code_commit::range(trimmed))
}

fn failed(what: String) -> CliError {
    crate::cli_error::refused("GATE_DIFF_INVALID", what)
        .field("/diff")
        .hint(atip::Hint::text(
            crate::served::or("verify that both revisions exist in git and pass a valid range such as `origin/main..HEAD` or `<base>..<head>`", "pass a range of two full commit ids the server holds, `<base>..<head>`"),
        ))
}

fn run_git(repo: &Path, range: &str, args: &[&str]) -> Result<String, CliError> {
    let run = GitCall::new(repo).args(args).run();
    run.map(|out| out.stdout_trimmed())
        .map_err(|e| failed(format!("git cannot tell where `{range}` begins: {e}")))
}

/// The commits the sides of the checked `range` name: the left one, and the right one when the range has two sides.
fn named(repo: &Path, range: &str) -> Result<(String, Option<String>), CliError> {
    let commit = |name: &str| {
        let name = if name.is_empty() { "HEAD" } else { name };
        let name = format!("{name}^{{commit}}");
        run_git(
            repo,
            range,
            &["rev-parse", "--verify", "--end-of-options", &name],
        )
    };
    let Some((left, right)) = range.split_once("...").or_else(|| range.split_once("..")) else {
        return Ok((commit(range)?, None));
    };
    let right = commit(right)?;
    Ok((commit(left)?, Some(right)))
}

/// The commit where `range` begins, as it is written: its left side, or for `...` the commit both sides share. It is not moved to
/// the fork as in [`read`]: what left the default branch before the fork is what is looked for.
pub fn start(repo: &Path, range: &str) -> Result<String, CliError> {
    let range = checked(range)?;
    match named(repo, &range)? {
        (left, Some(right)) if range.contains("...") => {
            run_git(repo, &range, &["merge-base", &left, &right])
        }
        (left, _) => Ok(left),
    }
}

/// The two commits whose items a range is compared by.
pub(crate) struct Ends {
    /// The last commit the two sides of the range share, so that what one side lost since they parted is not the other's
    /// loss; the left side as it is written when git finds none, which `shared` says.
    pub base: String,
    /// Where the range ends; `None` for the working tree, whose side of the history is that of `HEAD`.
    pub head: Option<String>,
    pub shared: bool,
}

pub(crate) fn ends(repo: &Path, range: &str) -> Result<Ends, CliError> {
    let range = checked(range)?;
    let (left, head) = named(repo, &range)?;
    let other = head.as_deref().unwrap_or("HEAD");
    let base = run_git(repo, &range, &["merge-base", &left, other]).ok();
    Ok(Ends {
        shared: base.is_some(),
        base: base.unwrap_or(left),
        head,
    })
}

/// The refusal of a range whose two sides share no commit git can find, where there are items to compare.
pub(crate) fn unshared(range: &str) -> CliError {
    failed(format!(
        "git finds no commit that the two sides of `{range}` share, so nobody can tell what the change takes away from the items (fetch the history between them)"
    ))
}

/// Read the changes of `range` via `GitCall`.
pub fn read(repo: &Path, range: &str) -> Result<Diff, CliError> {
    let trimmed = &*checked(range)?;
    let (from_fork, unshared) = match begins(repo, trimmed) {
        Begins::AsGiven => (None, None),
        Begins::AtFork(ends) => (Some(ends), None),
        Begins::Unknown(why) => (None, Some(why)),
    };
    let mut args: Vec<&str> = vec![
        "-c",
        "core.quotePath=false",
        "diff",
        "--name-status",
        "--no-renames",
        "-z",
    ];
    match &from_fork {
        Some((fork, head)) => {
            args.push(fork);
            args.extend(head.as_deref());
        }
        None => args.push(trimmed),
    }
    args.push("--");
    let commits = if let Some((fork, head)) = &from_fork {
        (fork.clone(), head.as_deref().unwrap_or("HEAD").to_string())
    } else {
        let sides = trimmed
            .split_once("...")
            .or_else(|| trimmed.split_once(".."));
        let (left, right) = sides.unwrap_or((trimmed, ""));
        let or_head = |side: &str| if side.is_empty() { "HEAD" } else { side }.to_string();
        (or_head(left), or_head(right))
    };
    let output = GitCall::new(repo)
        .args(args)
        .run()
        .map_err(|e| failed(format!("git diff `{trimmed}` failed: {e}")))?;
    let mut paths = Vec::new();
    let mut added = BTreeSet::new();
    let mut fields = output
        .stdout
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty());
    while let (Some(status), Some(path)) = (fields.next(), fields.next()) {
        let path = String::from_utf8_lossy(path).replace('\\', "/");
        if status == b"A" {
            added.insert(path.clone());
        }
        paths.push(path);
    }
    paths.sort();
    paths.dedup();
    Ok(Diff {
        paths,
        added,
        unshared,
        commits,
    })
}

/// When each path the commits of `diff` change was first changed by one of them: the earliest author time, in seconds.
/// `None` where the history cannot tell: a shallow clone, or a commit that is not there. A merge says nothing of its own.
pub fn first_changed(repo: &Path, diff: &Diff) -> Option<BTreeMap<String, i64>> {
    let git = |args: &[&str]| {
        GitCall::new(repo)
            .args(args)
            .no_lazy_fetch()
            .tree_listing()
            .run()
            .ok()
    };
    if git(&["rev-parse", "--is-shallow-repository"])?.stdout_trimmed() != "false" {
        return None;
    }
    let (from, to) = &diff.commits;
    let log = git(&[
        "-c",
        "core.quotePath=false",
        "log",
        "--no-merges",
        "--no-renames",
        "--no-show-signature",
        "--name-only",
        "-z",
        "--format=%x01%at",
        "--ignore-submodules=none",
        "--end-of-options",
        &format!("{from}..{to}"),
        "--",
    ])?;
    let mut first: BTreeMap<String, i64> = BTreeMap::new();
    for commit in log.stdout.split(|&b| b == 1).filter(|c| !c.is_empty()) {
        let end = commit
            .iter()
            .position(|&b| b == 0 || b == b'\n')
            .unwrap_or(commit.len());
        let at: i64 = std::str::from_utf8(&commit[..end]).ok()?.parse().ok()?;
        for name in commit[end..].split(|&b| b == 0) {
            let name = name.strip_prefix(b"\n").unwrap_or(name);
            if !name.is_empty() {
                let path = String::from_utf8_lossy(name).replace('\\', "/");
                first
                    .entry(path)
                    .and_modify(|t| *t = (*t).min(at))
                    .or_insert(at);
            }
        }
    }
    Some(first)
}

/// Where the pull request of a range begins.
enum Begins {
    /// Where the range says: no `origin`, the range ends on the default branch, or it starts no earlier than the fork.
    AsGiven,
    /// Later than the range says: the fork and the range's end (`None`: the work tree).
    AtFork((String, Option<String>)),
    /// canon cannot tell; why.
    Unknown(&'static str),
}

const NO_DEFAULT_BRANCH: &str = "this clone records no default branch of `origin` (`git remote set-head origin --auto` records it; where the remote cannot be asked, `git remote set-head origin <default-branch>`)";
const NO_COMMON_COMMIT: &str = "git finds no commit that the range and the default branch of `origin` share (fetch the full history)";

fn no_default_branch() -> &'static str {
    crate::served::or(
        NO_DEFAULT_BRANCH,
        "the server's repository records no default branch of `origin` (whoever runs the server records it)",
    )
}

fn no_common_commit() -> &'static str {
    crate::served::or(
        NO_COMMON_COMMIT,
        "the server finds no commit that the range and the default branch of `origin` share (whoever runs the server restores the history)",
    )
}

fn begins(repo: &Path, range: &str) -> Begins {
    let git = |args: &[&str]| {
        GitCall::new(repo)
            .args(args)
            .no_lazy_fetch()
            .run()
            .ok()
            .map(|out| out.stdout_trimmed())
    };
    if git(&["remote", "get-url", "origin"]).is_none() {
        return Begins::AsGiven;
    }
    let commit = |name: &str| {
        let name = if name.is_empty() { "HEAD" } else { name };
        git(&[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ])
    };
    let Some(tip) = commit("refs/remotes/origin/HEAD") else {
        return Begins::Unknown(no_default_branch());
    };
    let (left, right, symmetric) = if let Some((left, right)) = range.split_once("...") {
        (left, Some(right), true)
    } else if let Some((left, right)) = range.split_once("..") {
        (left, Some(right), false)
    } else {
        (range, None, false)
    };
    // A range git cannot resolve here is refused by the diff itself.
    let (Some(mut start), Some(head)) = (commit(left), commit(right.unwrap_or("HEAD"))) else {
        return Begins::Unknown(no_common_commit());
    };
    if symmetric {
        match git(&["merge-base", &start, &head]) {
            Some(base) => start = base,
            None => return Begins::Unknown(no_common_commit()),
        }
    }
    let is_ancestor =
        |old: &str, new: &str| git(&["merge-base", "--is-ancestor", old, new]).is_some();
    if is_ancestor(&head, &tip) {
        return Begins::AsGiven;
    }
    let Some(fork) = git(&["merge-base", &tip, &head]) else {
        return Begins::Unknown(no_common_commit());
    };
    if fork == start || !is_ancestor(&start, &fork) {
        return Begins::AsGiven;
    }
    Begins::AtFork((fork, right.map(|_| head)))
}

/// Candidate refs for the repository's default branch tip, in priority order.
pub(crate) const DEFAULT_BRANCH_REFS: [&str; 5] = [
    "refs/remotes/origin/HEAD",
    "refs/remotes/origin/main",
    "refs/remotes/origin/master",
    "refs/heads/main",
    "refs/heads/master",
];

/// Automatically resolve a pull request diff range (`<base>..<head>`) from git refs when `--diff` was omitted.
///
/// Resolves `head` (or the commit named via `--rev` / `CANON_CODE_COMMIT`, defaulting to `HEAD`) and computes
/// `merge-base` against the first resolvable default branch ref (`origin/HEAD`, `origin/main`, `origin/master`,
/// `main`, `master`). Fails closed when the head commit or default branch ref cannot be resolved, when no common
/// ancestor exists, or when `head` is on or behind the default branch tip (so `base == head` would silently hide
/// changes).
pub fn resolve_pull_request_diff(repo: &Path, head: Option<&str>) -> Result<String, String> {
    let git = |args: &[&str]| {
        GitCall::new(repo)
            .args(args)
            .no_lazy_fetch()
            .run()
            .ok()
            .map(|out| out.stdout_trimmed())
    };
    let commit = |name: &str| {
        git(&[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ])
    };
    let named_commit = canon_store::code_commit::named();
    let head_ref = head.or(named_commit).unwrap_or("HEAD");
    let Some(head_sha) = commit(head_ref) else {
        return Err(format!(
            "head commit `{head_ref}` could not be resolved in git"
        ));
    };
    let Some((base_ref, tip_sha)) = DEFAULT_BRANCH_REFS
        .iter()
        .find_map(|candidate| commit(candidate).map(|sha| (*candidate, sha)))
    else {
        return Err(
            "no default branch ref (`origin/HEAD`, `origin/main`, `origin/master`, `main`, or `master`) exists in git"
                .to_string(),
        );
    };
    let Some(base_sha) = git(&["merge-base", &tip_sha, &head_sha]) else {
        return Err(format!(
            "git found no common ancestor between `{base_ref}` and `{head_ref}`"
        ));
    };
    if base_sha == head_sha {
        return Err(format!(
            "head commit `{head_ref}` is on or behind `{base_ref}`, so the pull request base cannot be inferred"
        ));
    }
    Ok(format!("{base_sha}..{head_sha}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_git_ok(repo: &Path, args: &[&str]) -> String {
        GitCall::new(repo)
            .args(args)
            .run()
            .unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
            .stdout_trimmed()
    }

    fn init_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        run_git_ok(r, &["init", "-b", "main"]);
        run_git_ok(r, &["config", "user.email", "test@example.com"]);
        run_git_ok(r, &["config", "user.name", "Test"]);
        std::fs::write(r.join("README.md"), "base\n").unwrap();
        run_git_ok(r, &["add", "-A"]);
        run_git_ok(r, &["commit", "-m", "base"]);
        dir
    }

    #[test]
    fn resolve_pull_request_diff_finds_fork_from_local_main() {
        let dir = init_repo();
        let r = dir.path();
        let base = run_git_ok(r, &["rev-parse", "HEAD"]);
        run_git_ok(r, &["checkout", "-b", "feat/bugfix"]);
        std::fs::write(r.join("app.rs"), "fn main() {}\n").unwrap();
        run_git_ok(r, &["add", "-A"]);
        run_git_ok(r, &["commit", "-m", "add app"]);
        let head = run_git_ok(r, &["rev-parse", "HEAD"]);

        let range = resolve_pull_request_diff(r, Some(&head)).unwrap();
        assert_eq!(range, format!("{base}..{head}"));
        let diff = read(r, &range).unwrap();
        assert_eq!(diff.paths, vec!["app.rs"]);
    }

    #[test]
    fn resolve_pull_request_diff_fails_closed_when_head_is_on_default_branch() {
        let dir = init_repo();
        let r = dir.path();
        let head = run_git_ok(r, &["rev-parse", "HEAD"]);

        let err = resolve_pull_request_diff(r, Some(&head)).unwrap_err();
        assert!(err.contains("on or behind"), "{err}");
    }

    #[test]
    fn resolve_pull_request_diff_fails_closed_when_no_default_branch_ref_exists() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        run_git_ok(r, &["init", "-b", "custom-trunk"]);
        run_git_ok(r, &["config", "user.email", "test@example.com"]);
        run_git_ok(r, &["config", "user.name", "Test"]);
        std::fs::write(r.join("README.md"), "base\n").unwrap();
        run_git_ok(r, &["add", "-A"]);
        run_git_ok(r, &["commit", "-m", "base"]);

        let err = resolve_pull_request_diff(r, None).unwrap_err();
        assert!(err.contains("no default branch ref"), "{err}");
    }
}
