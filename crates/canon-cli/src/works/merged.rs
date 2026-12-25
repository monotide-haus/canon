//! The commit that merged a branch, as the history of the default branch shows it.

use std::collections::BTreeSet;
use std::path::Path;

use canon_store::code_commit;
use canon_store::git::{GitCall, DIFF_SHAPE, NAMES_SHAPE};
use chrono::{DateTime, Utc};

/// How far back the default branch is followed.
const COMMITS: &str = "--max-count=20000";

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = GitCall::new(repo).args(args).run().ok()?.stdout_trimmed();
    (!out.is_empty()).then_some(out)
}

/// How many commits of the default branch are looked through for a squashed branch. Of more, nothing is said.
const SQUASHED_WITHIN: usize = 2000;

/// The commit by which `branch` came into the default branch after `opened`; none when the history shows none. It is told by the
/// history and the change alone, so it needs no host. A branch that was brought in by a fast-forward looks like one without a
/// commit of its own, and nothing is said of either.
pub(crate) fn merged_as(repo: &Path, branch: &str, opened: DateTime<Utc>) -> Option<String> {
    let bases: Vec<&str> = match code_commit::named() {
        Some(commit) => vec![commit],
        None => vec![
            "refs/remotes/origin/HEAD",
            "refs/heads/main",
            "refs/heads/master",
        ],
    };
    bases.into_iter().find_map(|base| {
        let base = commit_of(repo, base)?;
        let tip = [
            format!("refs/remotes/origin/{branch}"),
            format!("refs/heads/{branch}"),
        ]
        .iter()
        .find_map(|name| commit_of(repo, name));
        tip.and_then(|tip| {
            by_tip(repo, &base, &tip, opened).or_else(|| by_change(repo, &base, &tip, opened))
        })
        .or_else(|| by_message(repo, &base, branch, opened))
    })
}

fn commit_of(repo: &Path, name: &str) -> Option<String> {
    let commit = format!("{name}^{{commit}}");
    git(repo, &["rev-parse", "--verify", "--quiet", &commit])
}

/// Whether the commit was made when the work was open; the time of a commit has whole seconds.
fn is_after(repo: &Path, commit: &str, opened: DateTime<Utc>) -> bool {
    git(repo, &["show", "-s", "--format=%ct", commit])
        .and_then(|at| at.parse::<i64>().ok())
        .is_some_and(|at| at >= opened.timestamp())
}

/// The first commit of the default branch that has the tip of a branch. A tip that is a commit of the default branch itself is of
/// a branch that has none of its own.
fn by_tip(repo: &Path, base: &str, tip: &str, opened: DateTime<Utc>) -> Option<String> {
    GitCall::new(repo)
        .args(["merge-base", "--is-ancestor", tip, base])
        .run()
        .ok()?;
    let own = git(repo, &["rev-list", "--first-parent", COMMITS, base])?;
    if own.lines().any(|commit| commit == tip) {
        return None;
    }
    let after = git(
        repo,
        &[
            "rev-list",
            "--first-parent",
            "--ancestry-path",
            &format!("{tip}..{base}"),
        ],
    )?;
    let merge = after.lines().last()?;
    is_after(repo, merge, opened).then(|| merge.to_string())
}

/// The names of the files that differ between two commits, or that one commit of a listing changed.
type Names = BTreeSet<Vec<u8>>;

/// The commit of the default branch that made the whole change of a branch at once, as a squash does. The files are compared
/// first and the change itself only of a commit that touched the same ones.
fn by_change(repo: &Path, base: &str, tip: &str, opened: DateTime<Utc>) -> Option<String> {
    let from = git(repo, &["merge-base", base, tip])?;
    let since = format!("{from}..{base}");
    let count = git(repo, &["rev-list", "--first-parent", "--count", &since])?;
    if count.parse::<usize>().ok()? > SQUASHED_WITHIN {
        return None;
    }
    let names = GitCall::new(repo)
        .args(["diff", "--name-only", "-z", "--no-renames"])
        .args(NAMES_SHAPE)
        .args([from.as_str(), tip])
        .run()
        .ok()?
        .stdout;
    let names: Names = files(&names).collect();
    if names.is_empty() {
        return None;
    }
    let commits = GitCall::new(repo)
        .args(["log", "--first-parent", "--no-merges", "--name-only", "-z"])
        .args(["--no-renames", "--format=%x01%H %ct"])
        .args(NAMES_SHAPE)
        .args([since.as_str()])
        .run()
        .ok()?
        .stdout;
    let mut wanted = None;
    commits
        .split(|byte| *byte == 1)
        .filter_map(|commit| {
            let end = commit.iter().position(|byte| matches!(byte, 0 | b'\n'))?;
            let (id, at) = std::str::from_utf8(&commit[..end]).ok()?.split_once(' ')?;
            let is_later = at.parse::<i64>().ok()? >= opened.timestamp();
            let same = is_later && files(&commit[end..]).collect::<Names>() == names;
            same.then(|| id.to_string())
        })
        .find(|commit| {
            let wanted = wanted.get_or_insert_with(|| change_id(repo, &from, tip));
            wanted.is_some() && *wanted == change_id(repo, &format!("{commit}^"), commit)
        })
}

/// The names of a listing that ends each with a NUL; git writes a line feed before the first one of a commit.
fn files(listed: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    listed
        .split(|byte| *byte == 0)
        .map(|name| name.strip_prefix(b"\n").unwrap_or(name).to_vec())
        .filter(|name| !name.is_empty())
}

/// What names the change between two commits, whatever the lines around it are numbered.
fn change_id(repo: &Path, from: &str, to: &str) -> Option<String> {
    let change = GitCall::new(repo)
        .args(["diff", "--no-ext-diff", "--no-textconv", "--full-index"])
        .args(DIFF_SHAPE)
        .args([from, to])
        .tree_listing()
        .run()
        .ok()?
        .stdout;
    let id = GitCall::new(repo)
        .args(["patch-id", "--stable"])
        .stdin(&change)
        .run()
        .ok()?
        .stdout_trimmed();
    id.split(' ')
        .next()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// The merge whose message names the branch, for one that was deleted after it.
fn by_message(repo: &Path, base: &str, branch: &str, opened: DateTime<Utc>) -> Option<String> {
    let merges = git(
        repo,
        &[
            "log",
            "--first-parent",
            "--merges",
            COMMITS,
            &format!("--since={}", opened.to_rfc3339()),
            "--format=%H%x09%s",
            base,
        ],
    )?;
    merges.lines().find_map(|line| {
        let (commit, subject) = line.split_once('\t')?;
        let from = subject.split_once(" from ").and_then(|(_, from)| {
            let (_, named) = from.split_whitespace().next()?.split_once('/')?;
            Some(named == branch)
        });
        let names = from == Some(true) || subject.contains(&format!("branch '{branch}'"));
        names.then(|| commit.to_string())
    })
}
