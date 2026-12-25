//! The commit that merged a branch, as the history of the default branch shows it.

use std::path::Path;

use canon_store::code_commit;
use canon_store::git::GitCall;
use chrono::{DateTime, Utc};

/// How far back the default branch is followed.
const COMMITS: &str = "--max-count=20000";

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let out = GitCall::new(repo).args(args).run().ok()?.stdout_trimmed();
    (!out.is_empty()).then_some(out)
}

/// The commit by which `branch` came into the default branch after `opened`; none when the history shows none. A branch that
/// was squashed leaves no trace of itself there.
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
        let base = git(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{base}^{{commit}}"),
            ],
        )?;
        by_tip(repo, &base, branch, opened).or_else(|| by_message(repo, &base, branch, opened))
    })
}

/// The first commit of the default branch that has the tip of the branch.
fn by_tip(repo: &Path, base: &str, branch: &str, opened: DateTime<Utc>) -> Option<String> {
    let own = git(repo, &["rev-list", "--first-parent", COMMITS, base])?;
    [
        format!("refs/remotes/origin/{branch}"),
        format!("refs/heads/{branch}"),
    ]
    .iter()
    .find_map(|name| {
        let tip = git(
            repo,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )?;
        if own.lines().any(|commit| commit == tip) {
            // a branch without a commit of its own stands on an old one; a newer one came by a fast-forward
            let at: i64 = git(repo, &["show", "-s", "--format=%ct", &tip])?
                .parse()
                .ok()?;
            return (at > opened.timestamp()).then_some(tip);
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
        GitCall::new(repo)
            .args(["merge-base", "--is-ancestor", &tip, base])
            .run()
            .ok()?;
        after.lines().last().map(str::to_string)
    })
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
