//! What a remote-mode command does before it reads or writes records: the refusals that need no server (the progress
//! database's earlier name, the product branch, the credential, the product tree), then the copy (made, fetched, its
//! lost files given back) put on the records branch of the product branch [`super::choose`] settles on.
//!
//! - what **decides** (a write, its preview, the gate, `briefs get`) refuses on any fetch failure;
//! - a **write**, and its preview, on a new records branch starts it at the newest land commit that is not ahead of where
//!   the product branch left the default branch;
//! - any other **read** fetches for at most two seconds and otherwise answers from the copy with the warning `REMOTE_STALE`.
//!
//! A command that works for another branch than the checked-out one is a visit: the copy goes to that branch's records,
//! and back to the work tree's own when the command ends ([`go_home`]), with every hand edit as it was. A command that
//! moves the copy holds the repository write lock while it does, and a visit or a deciding command until it ends, so no
//! two commands of one work tree read each other's branch.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use canon_model::remote::{Op, Trailers};
use canon_store::git::GitCall;
use canon_store::storage::RemoteConfig;

use super::choose::{self, Ask};
use super::copy::{Copy, Fetch, READ_FETCH};
use super::credentials::{self, Entry};
use super::journal;
use super::server::Server;
use super::Product;
use crate::cli_error::{refused, CliError};
use crate::write_lock::Hold;

/// What the command does with the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// A read that decides nothing: two seconds for the server, then the copy as it is.
    Read,
    /// A read someone decides on (`briefs get`): the server's current records or a refusal.
    Decide,
    Gate,
    /// The preview of a write: what the write would be judged on.
    Preview,
    Write,
}

impl Need {
    /// Whether the command works for a records branch it writes, or would write.
    pub fn records(self) -> bool {
        matches!(self, Need::Preview | Need::Write)
    }
}

/// A copy ready for the command.
#[derive(Debug, Clone)]
pub struct Access {
    pub root: PathBuf,
    pub settings: RemoteConfig,
    pub product: Product,
    pub credential: Entry,
    pub copy: Copy,
    /// The records repository's default branch (the product's).
    pub default: String,
    /// The product branch, `None` for merged code on a detached HEAD.
    pub branch: Option<String>,
}

/// A command that works for another branch than the work tree's own: what [`go_home`] puts back.
struct Visit {
    copy: Copy,
    root: PathBuf,
    default: String,
    /// The hand edits before the visit, with their bytes (`None` for a file removed by hand).
    drafts: BTreeMap<String, Option<Vec<u8>>>,
}

static VISIT: Mutex<Option<Visit>> = Mutex::new(None);
static HELD: Mutex<Option<Hold>> = Mutex::new(None);

/// The product's default branch as the product repository knows it, when it does.
pub fn product_default(root: &Path) -> Option<String> {
    GitCall::new(root)
        .args([
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ])
        .run()
        .ok()
        .and_then(|output| {
            output
                .stdout_trimmed()
                .strip_prefix("origin/")
                .map(str::to_string)
        })
}

/// The default branch the product's `origin` names (`git ls-remote --symref origin HEAD`): asked of the product's git host,
/// never the canon server, for a clone that has no `origin/HEAD`.
fn origin_default(root: &Path) -> Option<String> {
    let output = GitCall::new(root)
        .args(["ls-remote", "--symref", "origin", "HEAD"])
        .run()
        .ok()?
        .stdout_trimmed();
    output.lines().find_map(|line| {
        line.strip_prefix("ref: refs/heads/")?
            .strip_suffix("\tHEAD")
            .map(str::to_string)
    })
}

/// The git URL of the records repository, as the server names it; canon.yaml's `remote.git` (with the owner and name)
/// must give the same URL.
///
/// # Errors
/// The server's refusal, `REMOTE_UNAVAILABLE`, `CONFIG_INVALID` (`STORAGE`) for a `remote.git` the server does not name.
pub fn git_url(
    settings: &RemoteConfig,
    product: &Product,
    credential: &Entry,
) -> Result<String, CliError> {
    let server = Server::new(&settings.url, Duration::from_secs(30));
    let repository = server.repository(&product.id(), &credential.token)?;
    let url = repository["gitUrl"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            refused(
                "REMOTE_SERVER_UNSUPPORTED",
                "the canon server named no git URL for the records repository",
            )
        })?;
    // canon.yaml's `remote.git` names the same host the server does, or the credential would go where the server did not say
    if let Some(git) = &settings.git {
        let named = format!(
            "{}/{}/{}.git",
            git.trim_end_matches('/'),
            product.owner,
            product.name
        );
        if !url.eq_ignore_ascii_case(&named) {
            let fix = "remove `remote.git` from canon.yaml (canon then uses the server's URL), or set it to the host of the URL the server gives for the records repository".to_string();
            crate::json_out::prepend_next(crate::status::NextStep {
                command: "canon remote check".to_string(),
                why: format!("{fix}; then its push check passes"),
                actor: crate::status::StepActor::Human,
                role: None,
            });
            // The URLs are not repeated: a URL can carry a credential.
            return Err(refused("CONFIG_INVALID", "canon.yaml `remote.git` names another host than the canon server gives for the records repository; nothing was sent to it: the credential goes only where the server says")
                .reason("STORAGE")
                .hint(atip::Hint::text(fix)));
        }
    }
    Ok(url)
}

/// The newest commit of the records default branch's first-parent history that is a land or enable commit for a product
/// commit at or before `base` (a commit of the product repository at `root`): where a new records branch starts.
pub fn start_point(copy: &Copy, root: &Path, default: &str, base: &str) -> Option<String> {
    let log = copy
        .git()
        .args([
            "log",
            "--first-parent",
            "--format=%H%x00%B%x1e",
            &format!("refs/remotes/origin/{default}"),
        ])
        .tree_listing()
        .run()
        .ok()?;
    let text = String::from_utf8_lossy(&log.stdout).into_owned();
    for entry in text.split('\x1e') {
        let Some((sha, message)) = entry.trim_start_matches('\n').split_once('\0') else {
            continue;
        };
        let Some(trailers) = Trailers::parse(message) else {
            continue;
        };
        if !matches!(trailers.op, Op::Land | Op::Enable) {
            continue;
        }
        if GitCall::new(root)
            .args(["merge-base", "--is-ancestor", &trailers.product_rev, base])
            .run()
            .is_ok()
        {
            return Some(sha.to_string());
        }
    }
    None
}

/// The product commit a records commit of `branch` belongs to: HEAD when the work tree has the branch's code, else the
/// branch's newest commit.
pub fn product_commit(root: &Path, branch: &str, default: &str) -> Option<String> {
    let head = super::product_rev(root, "HEAD");
    if choose::has_code_of(root, branch, default) {
        return head;
    }
    choose::product_tip(root, branch).or(head)
}

/// Where the product branch `branch` left the default branch.
pub fn branch_base(root: &Path, branch: &str, default: &str) -> Option<String> {
    let commit = product_commit(root, branch, default)?;
    for target in [
        format!("refs/remotes/origin/{default}"),
        format!("refs/heads/{default}"),
    ] {
        if let Ok(output) = GitCall::new(root)
            .args(["merge-base", &commit, &target])
            .run()
        {
            return Some(output.stdout_trimmed());
        }
    }
    Some(commit)
}

impl Access {
    /// Make the copy ready for `need` in the remote-mode repository at `root`. `tracked_canon`: the product tree may still
    /// track `.canon/` (`remote sync --adopt` takes it out of the index, and `gate check` reports it by name).
    ///
    /// # Errors
    /// Every refusal before a command starts.
    pub fn open(
        root: &Path,
        settings: RemoteConfig,
        need: Need,
        ask: &Ask,
        tracked_canon: bool,
    ) -> Result<Access, CliError> {
        if let Some(refusal) = super::progress_db_refusal(root) {
            return Err(refusal);
        }
        // a write the product repository alone rules out is refused before any request to the canon server; the default
        // branch is read from the product's own refs, else the copy, else what the product's `origin` names as its HEAD
        if need.records() {
            let default = product_default(root)
                .or_else(|| {
                    Copy::exists(root)
                        .then(|| Copy::new(root, None).default_branch())
                        .flatten()
                })
                .or_else(|| origin_default(root));
            if let Some(default) = default {
                choose::refuse_early(root, ask, &default)?;
            }
        }
        let product = super::product(root, settings.product.as_deref())?;
        let mut credential = credentials::require(&settings.url)?;
        if !tracked_canon {
            if let Some(refusal) = super::tree_refusal(root) {
                return Err(refusal);
            }
        }
        let copy = if Copy::exists(root) {
            let copy = Copy::new(root, Some(&credential));
            if journal::is_there(&copy) {
                recover_stopped(root, &copy, need)?;
            }
            copy.restore_deleted();
            let limit = (need == Need::Read).then_some(READ_FETCH);
            match copy.fetch(limit) {
                Ok(()) => copy,
                Err(Fetch::Unavailable(why)) if need == Need::Read => {
                    let at = copy.fetched_at().unwrap_or_else(|| "never".into());
                    crate::json_out::warn("REMOTE_STALE", format!("the records repository did not answer within two seconds ({why}); this answer reads the copy as fetched at {at}"));
                    copy
                }
                Err(Fetch::Denied(_)) if ask.from_ci => {
                    credential = super::ops::exchange_from_ci(&settings, &product)?;
                    let copy = Copy::new(root, Some(&credential));
                    copy.fetch(None)
                        .map_err(|failure| failure.error(&settings.url))?;
                    copy
                }
                Err(failure) => {
                    return Err(failure.error(copy.origin().as_deref().unwrap_or(&settings.url)))
                }
            }
        } else {
            let url = git_url(&settings, &product, &credential)?;
            Copy::make(root, &url, Some(&credential))?
        };
        let default = copy.default_branch().ok_or_else(|| refused("REMOTE_LAYOUT_UNSUPPORTED", "the records repository has no default branch: it was not made by `canon remote enable`"))?;
        if need.records() {
            choose::refuse_early(root, ask, &default)?;
        }
        let branch = choose::choose(root, need, ask, &default, &copy)?;
        let access = Access {
            root: root.to_path_buf(),
            settings,
            product,
            credential,
            copy,
            default,
            branch,
        };
        access.place(need, ask)?;
        Ok(access)
    }

    /// The records branch the command works on: the product branch's when the server has it (or a write makes it),
    /// else the default branch.
    pub fn records_branch(&self) -> &str {
        match &self.branch {
            Some(branch)
                if *branch != self.default
                    && (self.copy.remote_tip(branch).is_some()
                        || self.copy.branch().as_deref() == Some(branch.as_str())) =>
            {
                branch
            }
            _ => &self.default,
        }
    }

    /// Put the copy on the records branch: its tip on the server; for a write on a branch the server lacks, its start point.
    fn place(&self, need: Need, ask: &Ask) -> Result<(), CliError> {
        let default_tip = self.copy.remote_tip(&self.default).ok_or_else(|| {
            refused(
                "REMOTE_LAYOUT_UNSUPPORTED",
                format!("the records repository has no branch {}", self.default),
            )
        })?;
        let (branch, target) = match &self.branch {
            Some(branch) if *branch != self.default => match self.copy.remote_tip(branch) {
                Some(tip) => (branch.clone(), tip),
                None if need.records() => {
                    let base = branch_base(&self.root, branch, &self.default).unwrap_or_default();
                    (
                        branch.clone(),
                        start_point(&self.copy, &self.root, &self.default, &base)
                            .unwrap_or(default_tip),
                    )
                }
                None => (self.default.clone(), default_tip),
            },
            _ => (self.default.clone(), default_tip),
        };
        let own = super::current_branch(&self.root);
        let from_ci = own.is_none() && ask.from_ci && ask.named.is_none();
        let visits = self.branch.is_some() && self.branch != own && !from_ci;
        let there = self.copy.branch().as_deref() == Some(branch.as_str())
            && self.copy.head().as_deref() == Some(target.as_str());
        // a write holds the lock already (`write_lock::hold_for_call`), and the lock is re-entrant; a lock file that cannot
        // be made (a read-only folder) stops a write where it writes, and no read
        let hold = if there && !visits && need == Need::Read {
            None
        } else if need == Need::Read {
            match crate::write_lock::hold_within(&self.root, READ_FETCH) {
                Ok(hold) => Some(hold),
                Err(crate::write_lock::Refused::Io(..)) => None,
                Err(crate::write_lock::Refused::Busy(_)) => {
                    crate::json_out::warn("REMOTE_STALE", format!("another canon command is at work in this folder, so this answer reads the copy as that command has it (records branch `{}`)", self.copy.branch().unwrap_or_default()));
                    return Ok(());
                }
            }
        } else {
            match crate::write_lock::hold(&self.root) {
                Ok(hold) => Some(hold),
                Err(busy) if busy.code() == "REPO_LOCK_UNAVAILABLE" => return Err(busy),
                Err(_) => None,
            }
        };
        // what changes the copy and gives it back, or writes records into it, notes first what it found
        let journals = visits || need == Need::Write;
        let checked_out = self.copy.head().is_some();
        let hand_edits = || -> Result<BTreeMap<String, Option<Vec<u8>>>, CliError> {
            let paths: Vec<String> = self
                .copy
                .drafts()?
                .into_iter()
                .map(|draft| draft.path)
                .collect();
            Ok(self.copy.contents(&paths))
        };
        let drafts = if journals && checked_out {
            hand_edits()?
        } else {
            BTreeMap::new()
        };
        if journals {
            journal::begin(&self.copy, &target, &drafts)?;
        }
        if visits {
            *VISIT.lock().expect("the visit is not poisoned") = Some(Visit {
                copy: self.copy.clone(),
                root: self.root.clone(),
                default: self.default.clone(),
                drafts,
            });
        }
        let placed = self.copy.switch(&branch, &target).and_then(|()| {
            // the first checkout has nothing to go back to; what comes after it has
            if journals && !checked_out {
                journal::begin(&self.copy, &target, &hand_edits()?)?;
            }
            Ok(())
        });
        if visits || need != Need::Read {
            *HELD.lock().expect("the lock guard is not poisoned") = hold;
        }
        if placed.is_err() {
            go_home();
        }
        placed
    }
}

/// Before a receipt is looked up: take back what a stopped command left in the copy of `root`, its receipts with it. Nothing
/// in local mode, and nothing for a child, whose parent is at work and owns the journal that is there.
///
/// # Errors
/// Those of [`journal::recover`] and of the repository write lock.
pub fn recover_receipts(root: &Path) -> Result<(), CliError> {
    // a canon.yaml that does not read is the leaf's own refusal
    if super::child() || !matches!(super::settings(root), Ok(Some(_))) || !Copy::exists(root) {
        return Ok(());
    }
    let copy = Copy::new(root, None);
    if journal::is_there(&copy) {
        recover_stopped(root, &copy, Need::Write)?;
    }
    Ok(())
}

/// Take back what a command that was stopped left in `copy`, before anything reads it. A read that finds the lock taken
/// finds a command at work, not a stopped one.
fn recover_stopped(root: &Path, copy: &Copy, need: Need) -> Result<(), CliError> {
    let _hold = if need == Need::Read {
        match crate::write_lock::hold_within(root, Duration::ZERO) {
            Ok(hold) => hold,
            Err(_) => return Ok(()),
        }
    } else {
        crate::write_lock::hold(root)?
    };
    // the command that held the lock may have ended well meanwhile
    if !journal::is_there(copy) {
        return Ok(());
    }
    let aside = journal::recover(copy).map_err(|error| {
        if need == Need::Read {
            refused("REPO_UNAVAILABLE", error.message().to_string())
        } else {
            error
        }
    })?;
    let kept = aside.map_or_default(|folder| {
        format!(
            "; what canon could not attribute is kept in {}",
            folder.display()
        )
    });
    crate::json_out::warn("REMOTE_WRITE_UNDONE", format!("an earlier canon command in this folder was stopped before its records reached the server; its files in .canon/ were taken back{kept}"));
    Ok(())
}

/// Let the copy stay on the branch it visits: `remote sync` and `remote land` put it there on purpose.
pub fn stay() {
    VISIT.lock().expect("the visit is not poisoned").take();
    journal::end();
}

/// End what [`Access::open`] began: a visited copy goes back to the records of the work tree's own branch with the hand
/// edits as they were, and the repository write lock is given back. A copy that cannot go back (a full disk) keeps its
/// journal: the next command restores it before it reads anything.
pub fn go_home() {
    let visit = VISIT.lock().expect("the visit is not poisoned").take();
    if let Some(visit) = visit {
        if go_back(&visit).is_err() {
            journal::keep();
        }
    }
    journal::end();
    let hold = HELD.lock().expect("the lock guard is not poisoned").take();
    drop(hold);
}

fn go_back(visit: &Visit) -> Result<(), CliError> {
    let home = choose::choose(
        &visit.root,
        Need::Read,
        &Ask::default(),
        &visit.default,
        &visit.copy,
    )
    .ok()
    .flatten()
    .filter(|branch| visit.copy.remote_tip(branch).is_some())
    .unwrap_or_else(|| visit.default.clone());
    if let Some(tip) = visit.copy.remote_tip(&home) {
        journal::brings(&tip)?;
        visit.copy.switch(&home, &tip)?;
    }
    // a hand edit that had the visited branch's bytes counted as that branch's file for the visit, and left with it
    for (path, bytes) in &visit.drafts {
        let file = visit.copy.dir.join(path);
        if std::fs::read(&file).ok() == *bytes {
            continue;
        }
        match bytes {
            Some(bytes) => std::fs::create_dir_all(file.parent().unwrap_or(&visit.copy.dir))
                .and_then(|()| std::fs::write(&file, bytes)),
            None => std::fs::remove_file(&file),
        }
        .map_err(|e| {
            crate::cli_error::failed(
                "WRITE_FAILED",
                format!("cannot give back {}: {e}", file.display()),
            )
        })?;
    }
    Ok(())
}

/// The commit whose code an approval binds in the remote-mode repository at `root`, when the work tree does not have the
/// code of the branch the approval is recorded for: that branch's newest commit. `None` when the work tree's own code is
/// bound, as in local mode.
pub fn approved_commit(root: &Path) -> Option<String> {
    super::settings(root).ok().flatten()?;
    let copy = Copy::new(root, None);
    let default = copy.default_branch()?;
    let branch = copy.branch().filter(|branch| *branch != default)?;
    (!choose::has_code_of(root, &branch, &default))
        .then(|| choose::product_tip(root, &branch))
        .flatten()
}
