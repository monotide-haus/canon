//! The feature files with no scenario yet, as `canon gate check` and the ship guard judge them. One is left out of the
//! scenario index and fails only the change whose file it is:
//!
//! - with a `--diff` range, of what the range changes;
//! - else of what the branch checked out, or the commit that stands for it, changed since it left the default branch, and
//!   of what is not committed;
//! - on the default branch itself, of what is not committed, and a file that held a scenario at an earlier commit: it was
//!   emptied;
//! - where git cannot tell what the branch changed, every such file.
//!
//! Any other is warned of and fails nothing. Where the records are kept apart from the code (a server), only a range tells
//! whose a file is.

use std::collections::BTreeSet;
use std::path::{Component, Path};

use canon_gate::{FailureClass, Violation};
use canon_store::code_commit;
use canon_store::git::GitCall;

use crate::gate::report::GateAdvisory;
use crate::gate_diff::{DEFAULT_BRANCH_REFS, Diff};

/// What the check makes of the feature files with no scenario.
#[derive(Default)]
pub(crate) struct Judged {
    /// One for each file of the change judged.
    pub violations: Vec<Violation>,
    /// The files of no change this check can tell.
    pub untold: Option<GateAdvisory>,
}

/// Where the check stands in git.
struct WorkTree {
    shallow: bool,
    /// The canon root below the top of the work tree: empty, or ending in `/`.
    prefix: String,
    /// The commit judged: `HEAD`, or the one that stands for it.
    head: String,
}

/// What tells whose a file is. Paths are from the top of the work tree.
enum Change {
    /// Nothing: no change is linked, or the records are apart from the code and no range was given.
    Nothing,
    /// The paths the change changed.
    Changed(BTreeSet<String>),
    /// The default branch itself, whose change is what is not committed; another file is its own where it held a scenario.
    Default {
        uncommitted: BTreeSet<String>,
        head: String,
    },
    /// Git cannot tell what the branch changed: every file counts as the change's.
    Unknown(&'static str),
}

/// Why a file fails the change.
enum Why {
    Changed,
    Emptied,
    Unknown(&'static str),
}

/// The violations of the files that the change being worked on holds, for the ship guard.
pub(crate) fn held_stubs(repo: &Path) -> Vec<Violation> {
    judge(repo, None, true).violations
}

/// `diff` is the range the check was given. `linked` is false for a pull request no change is linked to: no file is of its
/// change then.
pub(crate) fn judge(repo: &Path, diff: Option<&Diff>, linked: bool) -> Judged {
    let files = crate::inventory::fresh_stubs_of(repo);
    if files.is_empty() {
        return Judged::default();
    }
    let tree = linked.then(|| work_tree(repo)).flatten();
    let paths: Vec<Option<String>> = files
        .iter()
        .map(|(_, file)| from_top(&tree.as_ref()?.prefix, file.strip_prefix(repo).ok()?))
        .collect();
    let change = if linked {
        change_of(repo, diff, tree, &paths)
    } else {
        Change::Nothing
    };
    let mut violations = Vec::new();
    let mut untold = Vec::new();
    for ((root, file), path) in files.into_iter().zip(paths) {
        let name = crate::inventory::file_name(repo, &file);
        let detail = match why(repo, &change, path.as_deref()) {
            None => {
                untold.push(name);
                continue;
            }
            Some(Why::Changed) => format!(
                "`{name}` has its `Feature:` line and no scenario yet, so nothing of it is indexed or graded: add its first scenario with `canon scenarios create`, or remove the file"
            ),
            Some(Why::Emptied) => format!(
                "`{name}` held scenarios at an earlier commit and holds none now: restore them, add a scenario with `canon scenarios create`, or remove the file"
            ),
            Some(Why::Unknown(why)) => format!(
                "`{name}` has its `Feature:` line and no scenario, and {why}, so it counts as this change's: fetch the history, add a scenario with `canon scenarios create`, or remove the file"
            ),
        };
        violations.push(Violation::new(
            FailureClass::UncoveredCell,
            root.as_str(),
            detail,
        ));
    }
    let untold = (!untold.is_empty()).then(|| GateAdvisory {
        kind: "feature_without_scenario".to_string(),
        message: format!(
            "{} feature file(s) with no scenario yet are of no change this check can tell, and are left out of the scenario index — not failing the gate",
            untold.len()
        ),
        items: untold,
    });
    Judged { violations, untold }
}

/// What git says to `args`, without the newline at its end; `None` where it answers nothing.
fn said(repo: &Path, args: &[&str]) -> Option<String> {
    GitCall::new(repo)
        .args(args)
        .no_lazy_fetch()
        .run()
        .ok()
        .map(|out| out.stdout_trimmed())
}

/// `None` outside a git work tree and before the first commit.
fn work_tree(repo: &Path) -> Option<WorkTree> {
    let head = format!("{}^{{commit}}", code_commit::head());
    let out = GitCall::new(repo)
        .args([
            "rev-parse",
            "--is-shallow-repository",
            "--show-prefix",
            &head,
        ])
        .no_lazy_fetch()
        .run()
        .ok()?;
    let answer = String::from_utf8(out.stdout).ok()?;
    // the prefix is an empty line at the top of the work tree
    let mut lines = answer.lines();
    Some(WorkTree {
        shallow: lines.next()? != "false",
        prefix: lines.next()?.to_string(),
        head: lines.next()?.to_string(),
    })
}

/// `relative`, a path from the canon root, as git names it from the top of the work tree, `prefix` above; `None` for one
/// that leaves the work tree.
fn from_top(prefix: &str, relative: &Path) -> Option<String> {
    let mut parts: Vec<&str> = prefix.split('/').filter(|part| !part.is_empty()).collect();
    for part in relative.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

fn change_of(
    repo: &Path,
    diff: Option<&Diff>,
    tree: Option<WorkTree>,
    paths: &[Option<String>],
) -> Change {
    if let Some(diff) = diff {
        return Change::Changed(diff.paths.iter().cloned().collect());
    }
    if crate::served::served() {
        return Change::Nothing;
    }
    let Some(tree) = tree else {
        return Change::Unknown("git cannot read the work tree");
    };
    if tree.shallow {
        return Change::Unknown("git cannot tell what the branch changed in a shallow clone");
    }
    let Some(since) = DEFAULT_BRANCH_REFS
        .iter()
        .find_map(|tip| said(repo, &["merge-base", tip, &tree.head]))
    else {
        return Change::Unknown(
            "git finds no default branch that shares a commit with this one (`git remote set-head origin --auto` records it)",
        );
    };
    let pathspecs: Vec<String> = paths
        .iter()
        .flatten()
        .map(|path| format!(":(top,literal){path}"))
        .collect();
    let listed = |args: &[&str]| {
        GitCall::new(repo)
            .args(args)
            .args(["--"])
            .args(&pathspecs)
            .no_lazy_fetch()
            .tree_listing()
            .run()
            .ok()
            .map(|out| out.stdout)
    };
    // a named commit stands for the work tree, which then holds no change of its own
    let named = code_commit::named().is_some();
    let mut differ = vec![
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--no-relative",
        &since,
    ];
    differ.extend(named.then_some(tree.head.as_str()));
    let names = listed(&differ).and_then(|mut names| {
        if !named {
            names.extend(listed(&[
                "ls-files",
                "-z",
                "--full-name",
                "--others",
                "--exclude-standard",
            ])?);
        }
        Some(names)
    });
    let Some(names) = names else {
        return Change::Unknown("git cannot list what the branch changed");
    };
    let names = names
        .split(|&b| b == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    if since == tree.head {
        Change::Default {
            uncommitted: names,
            head: tree.head,
        }
    } else {
        Change::Changed(names)
    }
}

/// `None` where the file at `path` is of no change this check can tell.
fn why(repo: &Path, change: &Change, path: Option<&str>) -> Option<Why> {
    let (changed, on_default) = match change {
        Change::Nothing => return None,
        Change::Unknown(why) => return Some(Why::Unknown(why)),
        Change::Changed(changed) => (changed, None),
        Change::Default { uncommitted, head } => (uncommitted, Some(head)),
    };
    let Some(path) = path else {
        return Some(Why::Unknown("the file lies outside the git work tree"));
    };
    if changed.contains(path) {
        return Some(Why::Changed);
    }
    match held_a_scenario(repo, on_default?, path) {
        Some(true) => Some(Why::Emptied),
        Some(false) => None,
        None => Some(Why::Unknown("git cannot read the history of the file")),
    }
}

/// Whether some commit up to `head` added or took out the tag of a scenario in the file at `path`; `None` where git cannot
/// tell.
fn held_a_scenario(repo: &Path, head: &str, path: &str) -> Option<bool> {
    let path = format!(":(top,literal){path}");
    let tag = r"-G(^|[[:space:]])@[a-z0-9-]+\.[a-z0-9-]+\.[0-9]{2,}([[:space:]]|$)";
    GitCall::new(repo)
        .args(["log", "-n", "1", "--format=%H", tag, head, "--", &path])
        .no_lazy_fetch()
        .run()
        .ok()
        .map(|out| !out.stdout.is_empty())
}
