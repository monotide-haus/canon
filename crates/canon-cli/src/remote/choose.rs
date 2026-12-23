//! Which product branch a command works for (`canon-0-62-remote-any-worktree`, F1): [`choose`] decides, and
//! [`unsettled`] is the one place that prints the candidates.
//!
//! A branch fits a write when it is neither the default branch nor a reserved one; when it holds the unmerged records of
//! each change the command names, if any branch does; and, for a verdict on code (a scenario review, a chore review,
//! evidence), when it has the judged commit and the default branch does not. The checked-out branch is exempt from the
//! last. The checked-out branch is used if it fits, else the only branch that fits; otherwise nothing is recorded.
//!
//! canon picks among the branches this clone knows (its own and `origin`'s) and fetches none.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::Path;

use canon_model::remote;
use canon_model::{ChangeId, ScenarioId, TaskId};
use canon_store::git::GitCall;

use super::access::Need;
use super::copy::Copy;
use super::works::{changes_named, files_at, flow_changes, product_flow_changes, File};
use crate::cli_error::{refused, CliError};

/// The commands whose record is a verdict on code: the branch must have the commit they judge.
const JUDGES_CODE: &[&str] = &[
    "evidence add",
    "evidence add-all",
    "evidence audit",
    "reviews change",
    "reviews scenario",
];

/// The commands that make a new subject, change or scenario: no record says which branch it belongs to, so they need the
/// checked-out branch or a named one.
const MAKES_NEW: &[&str] = &[
    "changes create",
    "features create",
    "scenarios create",
    "subjects create",
];

/// How many candidates a refusal lists.
const LISTED: usize = 10;

/// What a command says about its branch.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    /// `--branch`.
    pub named: Option<String>,
    /// `--from-ci`: a detached HEAD reads `GITHUB_HEAD_REF`, then `GITHUB_REF_NAME`; a refused fetch gets a new token once.
    pub from_ci: bool,
    /// The changes the command names.
    pub changes: BTreeSet<String>,
    /// The scenarios the command names: their flow tags name changes.
    pub scenarios: BTreeSet<String>,
    /// The revisions the command judges.
    pub judged: BTreeSet<String>,
    /// The command makes a new subject, change or scenario.
    pub makes_new: bool,
}

impl Ask {
    /// What the calls `leaves` of `command` (one, or a batch's) say.
    ///
    /// # Errors
    /// `INPUT_INVALID` when the elements of a batch name different branches: a batch is one records commit.
    pub fn of(command: &str, leaves: &[&clap::ArgMatches]) -> Result<Ask, CliError> {
        let mut ask = Ask {
            makes_new: MAKES_NEW.contains(&command),
            ..Ask::default()
        };
        for (index, leaf) in leaves.iter().enumerate() {
            let named = leaf
                .try_get_one::<String>("branch")
                .ok()
                .flatten()
                .filter(|branch| !branch.is_empty());
            if index > 0 && named != ask.named.as_ref() {
                return Err(refused(
                    "INPUT_INVALID",
                    "the elements of a batch are one records commit, so they name one branch or none",
                )
                .reason("INVALID_VALUE")
                .field(format!("/{index}/branch"))
                .hint(atip::Hint::text(
                    "give every element the same `branch`, or run one batch for each branch",
                )));
            }
            ask.named = named.cloned();
            ask.from_ci |= leaf
                .try_get_one::<bool>("from_ci")
                .ok()
                .flatten()
                .copied()
                .unwrap_or(false);
            // the value's type says what an argument names, whatever the argument is called; a new object is on no branch yet
            for id in leaf.ids().map(clap::Id::as_str).filter(|_| !ask.makes_new) {
                if let Ok(Some(changes)) = leaf.try_get_many::<ChangeId>(id) {
                    ask.changes.extend(changes.map(ToString::to_string));
                }
                if let Ok(Some(tasks)) = leaf.try_get_many::<TaskId>(id) {
                    ask.changes
                        .extend(tasks.map(|task| task.change_id().to_string()));
                }
                if let Ok(Some(keys)) = leaf.try_get_many::<crate::finding::FindingKey>(id) {
                    ask.changes
                        .extend(keys.map(|key| key.change_id.to_string()));
                }
                if let Ok(Some(scenarios)) = leaf.try_get_many::<ScenarioId>(id) {
                    ask.scenarios.extend(scenarios.map(ToString::to_string));
                }
            }
            if JUDGES_CODE.contains(&command) {
                ask.judged.insert(
                    leaf.try_get_one::<String>("rev")
                        .ok()
                        .flatten()
                        .cloned()
                        .unwrap_or_else(|| crate::git_rev::DEFAULT_REV.to_string()),
                );
            }
        }
        Ok(ask)
    }
}

/// The branch a full ref name stands for, `None` for `origin/HEAD`.
fn branch_of(name: &str) -> Option<&str> {
    name.strip_prefix("refs/heads/")
        .or_else(|| name.strip_prefix("refs/remotes/origin/"))
        .filter(|branch| *branch != "HEAD")
}

/// The product branches this clone knows (its own and `origin`'s), only those with `commit` when it is given.
fn branches(root: &Path, commit: Option<&str>) -> BTreeSet<String> {
    GitCall::new(root)
        .args(["for-each-ref", "--format=%(refname)"])
        .args(commit.map(|commit| format!("--contains={commit}")))
        .args(["refs/heads", "refs/remotes/origin"])
        .tree_listing()
        .run()
        .map_or_default(|output| output.stdout_trimmed())
        .lines()
        .filter_map(branch_of)
        .map(str::to_string)
        .collect()
}

/// The newest commit of the product branch `branch` this clone knows: its own or `origin`'s, whichever has the other; its
/// own when the two went apart.
pub fn product_tip(root: &Path, branch: &str) -> Option<String> {
    let own = super::product_rev(root, &format!("refs/heads/{branch}"));
    let origin = super::product_rev(root, &format!("refs/remotes/origin/{branch}"));
    match (own, origin) {
        (Some(own), Some(origin)) => {
            let behind = GitCall::new(root)
                .args(["merge-base", "--is-ancestor", &own, &origin])
                .run()
                .is_ok();
            Some(if behind { origin } else { own })
        }
        (own, origin) => own.or(origin),
    }
}

/// Whether the work tree at `root` stands on code of `branch`: the branch is checked out, HEAD is its newest commit, or
/// HEAD is one of its commits that the default branch does not have.
pub fn has_code_of(root: &Path, branch: &str, default: &str) -> bool {
    if super::current_branch(root).as_deref() == Some(branch) {
        return true;
    }
    let Some(head) = super::product_rev(root, "HEAD") else {
        return false;
    };
    let carrying = branches(root, Some(&head));
    (carrying.contains(branch) && !carrying.contains(default))
        || product_tip(root, branch).as_deref() == Some(head.as_str())
}

/// The files of the records branch `branch` that its history changed since it left the records default branch.
fn unmerged_files(copy: &Copy, default: &str, branch: &str) -> Result<Vec<File>, CliError> {
    let main = format!("refs/remotes/origin/{default}");
    let tip = format!("refs/remotes/origin/{branch}");
    let Ok(base) = copy.text(&["merge-base", &main, &tip]) else {
        return Ok(Vec::new());
    };
    let paths = copy.changed(&base, &tip)?;
    Ok(files_at(copy, &tip, &paths))
}

/// The records branches with records the records default branch does not have, each with those files.
fn unmerged(copy: &Copy, default: &str) -> Result<Vec<(String, Vec<File>)>, CliError> {
    copy.text(&[
        "for-each-ref",
        "--format=%(refname)",
        &format!("--no-merged=refs/remotes/origin/{default}"),
        "refs/remotes/origin",
    ])
    .unwrap_or_default()
    .lines()
    .filter_map(branch_of)
    .filter(|branch| *branch != default && !remote::reserved_branch(branch))
    .map(|branch| Ok((branch.to_string(), unmerged_files(copy, default, branch)?)))
    .collect()
}

/// The changes with unmerged records, by records branch: what `canon status` names.
///
/// # Errors
/// `REPO_UNAVAILABLE` when git cannot read the copy.
pub fn unmerged_changes(
    copy: &Copy,
    default: &str,
) -> Result<Vec<(String, BTreeSet<String>)>, CliError> {
    Ok(unmerged(copy, default)?
        .into_iter()
        .map(|(branch, files)| {
            let changes = changes_named(&files);
            (branch, changes)
        })
        .collect())
}

/// A branch a refusal lists, and why it is listed.
struct Candidate {
    branch: String,
    tip: Option<String>,
    note: String,
}

fn short(commit: &str) -> &str {
    &commit[..commit.len().min(12)]
}

/// The candidates as every message lists them.
fn listing(candidates: &[Candidate]) -> String {
    let listed: Vec<String> = candidates
        .iter()
        .take(LISTED)
        .map(|candidate| {
            let at = candidate
                .tip
                .as_deref()
                .map_or_default(|tip| format!(" at {}", short(tip)));
            format!("`{}`{at} ({})", candidate.branch, candidate.note)
        })
        .collect();
    match (listed.is_empty(), candidates.len().saturating_sub(LISTED)) {
        (true, _) => "this clone knows no candidate".to_string(),
        (false, 0) => format!("candidates: {}", listed.join(", ")),
        (false, more) => format!("candidates: {} and {more} more", listed.join(", ")),
    }
}

/// The refusal of a command that settles on no branch: the candidates, and for each the command line that names it.
fn unsettled(reason: &'static str, why: &str, candidates: &[Candidate]) -> CliError {
    let list = listing(candidates);
    // a line that names a branch already is not mended by another
    let named = crate::call::get().is_some_and(|call| call.carried.contains_key("branch"));
    for candidate in candidates.iter().take(if named { 0 } else { 3 }) {
        let Some(command) = crate::call::again(&[("branch", &candidate.branch)]) else {
            break;
        };
        crate::json_out::prepend_next(crate::status::NextStep {
            command,
            why: format!("name the branch {}: {}", candidate.branch, candidate.note),
            actor: crate::status::StepActor::Agent,
            role: None,
        });
    }
    refused("REMOTE_BRANCH_REQUIRED", format!("{why}; {list}"))
        .reason(reason)
        .expected(
            candidates
                .iter()
                .take(LISTED)
                .map(|candidate| candidate.branch.clone()),
        )
        .hint(atip::Hint::text(
            "name the branch with `--branch <product branch>`, or check it out",
        ))
}

/// The facts one choice reads of the product repository, each read once and only when a rule asks.
struct Facts<'a> {
    root: &'a Path,
    default: &'a str,
    ask: &'a Ask,
    current: Option<String>,
    known: OnceCell<BTreeSet<String>>,
    judged: OnceCell<Vec<(String, BTreeSet<String>)>>,
}

impl<'a> Facts<'a> {
    fn new(root: &'a Path, ask: &'a Ask, default: &'a str) -> Facts<'a> {
        Facts {
            root,
            default,
            ask,
            current: super::current_branch(root),
            known: OnceCell::new(),
            judged: OnceCell::new(),
        }
    }

    fn takes_records(&self, branch: &str) -> bool {
        branch != self.default && !remote::reserved_branch(branch)
    }

    /// The branches this clone knows that take records.
    fn known(&self) -> &BTreeSet<String> {
        self.known.get_or_init(|| {
            let mut known = branches(self.root, None);
            known.retain(|branch| self.takes_records(branch));
            known
        })
    }

    /// Each judged commit, with the branches that have it.
    fn judged(&self) -> &[(String, BTreeSet<String>)] {
        self.judged.get_or_init(|| {
            self.ask
                .judged
                .iter()
                .filter_map(|rev| super::product_rev(self.root, rev))
                .map(|commit| {
                    let carrying = branches(self.root, Some(&commit));
                    (commit, carrying)
                })
                .collect()
        })
    }

    /// The first judged commit `branch` does not have, or that the default branch has too.
    fn code_missing(&self, branch: &str) -> Option<&str> {
        self.judged()
            .iter()
            .find(|(_, carrying)| !carrying.contains(branch) || carrying.contains(self.default))
            .map(|(commit, _)| commit.as_str())
    }

    /// The checked-out branch, when it takes records.
    fn checked_out(&self) -> Option<&str> {
        self.current
            .as_deref()
            .filter(|branch| self.takes_records(branch))
    }

    fn candidate(&self, branch: &str, note: impl Into<String>) -> Candidate {
        Candidate {
            branch: branch.to_string(),
            tip: product_tip(self.root, branch),
            note: note.into(),
        }
    }

    fn all_known(&self) -> Vec<Candidate> {
        self.known()
            .iter()
            .map(|branch| self.candidate(branch, "a branch of this clone"))
            .collect()
    }

    /// The refusal when no branch fits: with no candidate, a checked-out default or reserved branch says why itself.
    fn nowhere(&self, why: &str, candidates: &[Candidate]) -> CliError {
        self.current
            .as_deref()
            .filter(|_| candidates.is_empty())
            .and_then(|branch| super::branch_refusal(branch, self.default))
            .unwrap_or_else(|| unsettled("NO_BRANCH_FITS", why, candidates))
    }

    /// The changes one after another that a branch must hold records of: each change the command names, and for each
    /// scenario the changes its flow tags name (on the records default branch, in the product tree, and in `files`).
    fn wanted(&self, copy: &Copy, files: &[&[File]]) -> Vec<(String, BTreeSet<String>)> {
        let mut wanted: Vec<(String, BTreeSet<String>)> = self
            .ask
            .changes
            .iter()
            .map(|change| {
                (
                    format!("change `{change}`"),
                    BTreeSet::from([change.clone()]),
                )
            })
            .collect();
        let main = format!("refs/remotes/origin/{}", self.default);
        for scenario in &self.ask.scenarios {
            let tag = format!("@{scenario}");
            let specs = copy
                .text(&["grep", "-l", "-F", &tag, &main, "--", "*.feature"])
                .unwrap_or_default();
            let prefix = format!("{main}:");
            let paths: Vec<String> = specs
                .lines()
                .filter_map(|line| line.strip_prefix(&prefix))
                .map(str::to_string)
                .collect();
            let mut changes = flow_changes(&files_at(copy, &main, &paths), scenario);
            changes.extend(product_flow_changes(self.root, scenario));
            for files in files {
                changes.extend(flow_changes(files, scenario));
            }
            wanted.push((format!("the changes of scenario `{scenario}`"), changes));
        }
        wanted
    }

    /// The branches that hold unmerged records of each thing wanted that any branch holds records of.
    fn holders(&self, copy: &Copy) -> Result<Vec<(String, BTreeSet<String>)>, CliError> {
        if self.ask.changes.is_empty() && self.ask.scenarios.is_empty() {
            return Ok(Vec::new());
        }
        let branches = unmerged(copy, self.default)?;
        let files: Vec<&[File]> = branches.iter().map(|(_, files)| files.as_slice()).collect();
        let named: Vec<(&String, BTreeSet<String>)> = branches
            .iter()
            .map(|(branch, files)| (branch, changes_named(files)))
            .collect();
        Ok(self
            .wanted(copy, &files)
            .into_iter()
            .map(|(what, changes)| {
                let held = named
                    .iter()
                    .filter(|(_, held)| !held.is_disjoint(&changes))
                    .map(|(branch, _)| (*branch).clone())
                    .collect();
                (what, held)
            })
            .filter(|(_, held): &(String, BTreeSet<String>)| !held.is_empty())
            .collect())
    }

    /// Whether `branch` holds unmerged records of everything the command names, asked of that branch alone.
    fn holds_all(&self, copy: &Copy, branch: &str) -> Result<bool, CliError> {
        let files = unmerged_files(copy, self.default, branch)?;
        let named = changes_named(&files);
        Ok(self
            .wanted(copy, &[&files])
            .iter()
            .all(|(_, changes)| changes.is_empty() || !named.is_disjoint(changes)))
    }

    /// Why no branch has the code: for the refusal.
    fn no_code(&self) -> String {
        self.judged().first().map_or_else(
            || "HEAD is on no branch that takes records, and no other branch fits".to_string(),
            |(commit, carrying)| {
                if carrying.contains(self.default) {
                    format!("the judged commit {} is merged into `{}` already, so no branch fits; nothing was recorded", short(commit), self.default)
                } else {
                    format!("no branch this clone knows has the judged commit {}; nothing was recorded", short(commit))
                }
            },
        )
    }
}

/// The refusal of a write that no answer of the server can change, before any request to it: a branch that takes no
/// records is named, or the product repository alone says that no branch fits.
///
/// # Errors
/// As [`choose`].
pub fn refuse_early(root: &Path, ask: &Ask, default: &str) -> Result<(), CliError> {
    let facts = Facts::new(root, ask, default);
    if let Some(named) = ask.named.clone().or_else(|| {
        (facts.current.is_none() && ask.from_ci)
            .then(super::ci_branch)
            .flatten()
    }) {
        return super::branch_refusal(&named, default).map_or(Ok(()), Err);
    }
    if facts.checked_out().is_some() {
        return Ok(());
    }
    if ask.makes_new {
        return Err(facts.nowhere(
            "a new subject, change or scenario needs a checked-out or a named branch",
            &facts.all_known(),
        ));
    }
    // which branches hold the change's records is the server's to say, so only a clone with no branch, or a command that
    // names no change, ends here
    let names_work = !ask.changes.is_empty() || !ask.scenarios.is_empty();
    if facts.known().is_empty()
        || (!names_work
            && facts
                .known()
                .iter()
                .all(|branch| facts.code_missing(branch).is_some()))
    {
        return Err(facts.nowhere(&facts.no_code(), &[]));
    }
    Ok(())
}

/// The product branch a command of `need` works for: `Some` a branch, `None` the default branch's records (a read or a
/// gate of merged code). `copy` is the copy with the server's branches.
///
/// # Errors
/// `REMOTE_BRANCH_REQUIRED` naming the candidates, `REMOTE_BRANCH_DENIED`.
pub fn choose(
    root: &Path,
    need: Need,
    ask: &Ask,
    default: &str,
    copy: &Copy,
) -> Result<Option<String>, CliError> {
    let facts = Facts::new(root, ask, default);
    if let Some(named) = &ask.named {
        return named_branch(&facts, named, need, copy).map(Some);
    }
    if facts.current.is_none() && ask.from_ci {
        if let Some(branch) = super::ci_branch() {
            return Ok(Some(branch));
        }
    }
    if need.records() {
        for_records(&facts, copy).map(Some)
    } else {
        for_reading(&facts, need, copy)
    }
}

/// The branch a command names: for a verdict on code it must have the judged commit.
fn named_branch(
    facts: &Facts<'_>,
    named: &str,
    need: Need,
    copy: &Copy,
) -> Result<String, CliError> {
    if facts.current.as_deref() == Some(named) || named == facts.default {
        return Ok(named.to_string());
    }
    let tip = product_tip(facts.root, named);
    // a name neither this clone nor the server knows is a slip of the hand, not a new branch
    if tip.is_none() && copy.remote_tip(named).is_none() {
        return Err(unsettled(
            "UNKNOWN_BRANCH",
            &format!("neither this clone nor the records repository has a branch `{named}`"),
            &facts.all_known(),
        ));
    }
    let lacking = facts
        .judged()
        .iter()
        .find(|(_, carrying)| need.records() && !carrying.contains(named));
    if let Some((commit, _)) = lacking {
        let checkout = tip.map_or_else(
            || format!("fetch `{named}` (`git fetch origin`) and check it out"),
            |tip| format!("check out {tip}, the newest commit of `{named}`"),
        );
        return Err(refused("REMOTE_BRANCH_DENIED", format!("`{named}` does not have the judged commit {commit}, so a verdict on it does not count for that branch: {checkout}"))
            .reason("CODE_MISSING")
            .hint(atip::Hint::text(format!("{checkout}, judge that code, then run the command again"))));
    }
    Ok(named.to_string())
}

fn for_records(facts: &Facts<'_>, copy: &Copy) -> Result<String, CliError> {
    let checked_out = facts.checked_out();
    if let Some(branch) = checked_out {
        if facts.ask.makes_new || facts.holds_all(copy, branch)? {
            return Ok(branch.to_string());
        }
    }
    let holders = facts.holders(copy)?;
    let holds = |branch: &str| holders.iter().all(|(_, held)| held.contains(branch));
    if let Some(branch) = checked_out.filter(|branch| holds(branch)) {
        return Ok(branch.to_string());
    }
    let carrying: Vec<&String> = facts
        .known()
        .iter()
        .filter(|branch| facts.code_missing(branch).is_none())
        .collect();
    let fitting: Vec<&str> = carrying
        .iter()
        .map(|branch| branch.as_str())
        .filter(|branch| holds(branch))
        .collect();
    match fitting.as_slice() {
        [] => {}
        [only] => return Ok((*only).to_string()),
        several => {
            let candidates: Vec<Candidate> = several
                .iter()
                .map(|branch| facts.candidate(branch, "fits"))
                .collect();
            return Err(unsettled(
                "SEVERAL_BRANCHES_FIT",
                "more than one branch fits this record, so nothing was recorded",
                &candidates,
            ));
        }
    }
    // none fits: the branches that meet one of the two conditions, each with what it lacks
    let mut near: BTreeSet<&String> = holders.iter().flat_map(|(_, held)| held).collect();
    if !facts.ask.judged.is_empty() {
        near.extend(carrying);
    }
    let candidates: Vec<Candidate> = near
        .into_iter()
        .map(|branch| {
            let mut notes: Vec<String> = holders
                .iter()
                .map(|(what, held)| {
                    let verb = if held.contains(branch) {
                        "has"
                    } else {
                        "lacks"
                    };
                    format!("{verb} the unmerged records of {what}")
                })
                .collect();
            if !facts.known().contains(branch) {
                notes.push("this clone does not know it: `git fetch origin`".to_string());
            } else if let Some(commit) = facts.code_missing(branch) {
                notes.push(format!("lacks the judged commit {}", short(commit)));
            }
            facts.candidate(branch, notes.join("; "))
        })
        .collect();
    let why = if holders.is_empty() {
        facts.no_code()
    } else {
        "no branch fits this record, so nothing was recorded".to_string()
    };
    Err(facts.nowhere(&why, &candidates))
}

fn for_reading(facts: &Facts<'_>, need: Need, copy: &Copy) -> Result<Option<String>, CliError> {
    // the gate judges the checked-out code against that branch's records, whatever change it is asked about
    if let Some(branch) = facts.current.as_ref().filter(|_| need == Need::Gate) {
        return Ok(Some(branch.clone()));
    }
    // reading a change by name: the branch that holds its unmerged records
    let names_work = !facts.ask.changes.is_empty() || !facts.ask.scenarios.is_empty();
    if names_work {
        if let Some(branch) = facts.checked_out() {
            if facts.holds_all(copy, branch)? {
                return Ok(Some(branch.to_string()));
            }
        }
        let holders = facts.holders(copy)?;
        let holding: Vec<&String> = facts
            .known()
            .iter()
            .filter(|branch| {
                !holders.is_empty() && holders.iter().all(|(_, held)| held.contains(*branch))
            })
            .collect();
        match holding.as_slice() {
            [] => {}
            [only] => return Ok(Some((*only).clone())),
            several => {
                let candidates: Vec<Candidate> = several
                    .iter()
                    .map(|branch| {
                        facts.candidate(branch, "has unmerged records of what the command names")
                    })
                    .collect();
                let why = "more than one branch has unmerged records of what the command names";
                if need != Need::Read {
                    return Err(unsettled("SEVERAL_BRANCHES_FIT", why, &candidates));
                }
                crate::json_out::warn(
                    "REMOTE_BRANCH_UNSETTLED",
                    format!(
                        "{why}, so this answer reads the records of the checked-out branch; {}",
                        listing(&candidates)
                    ),
                );
            }
        }
    }
    if let Some(branch) = &facts.current {
        return Ok(Some(branch.clone()));
    }
    // a detached HEAD: merged code reads the default branch's records, unmerged code those of the one branch that has it
    let Some(head) = super::product_rev(facts.root, "HEAD") else {
        return Ok(None);
    };
    let carrying = branches(facts.root, Some(&head));
    if carrying.contains(facts.default) {
        return Ok(None);
    }
    let fitting: Vec<&String> = carrying
        .iter()
        .filter(|branch| facts.takes_records(branch))
        .collect();
    match fitting.as_slice() {
        [only] => Ok(Some((*only).clone())),
        _ if need != Need::Gate => Ok(None),
        [] => Err(unsettled(
            "NO_BRANCH_FITS",
            &format!("no branch this clone knows has the checked-out commit {}, and unmerged code is never judged against the records of `{}`", short(&head), facts.default),
            &[],
        )),
        several => {
            let candidates: Vec<Candidate> = several
                .iter()
                .map(|branch| facts.candidate(branch, "has the checked-out commit"))
                .collect();
            Err(unsettled(
                "SEVERAL_BRANCHES_FIT",
                "more than one branch has the checked-out commit",
                &candidates,
            ))
        }
    }
}
