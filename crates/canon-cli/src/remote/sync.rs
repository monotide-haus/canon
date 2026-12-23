//! `canon remote sync` and `canon remote publish` (the brief's F4).
//!
//! `sync` makes the records branch of the product branch when the server lacks it, merges the land commits the product
//! branch took in with the default branch since its records branch started (`Canon-Op: sync`), and puts the copy on the
//! branch's tip. On the product's default branch, whose records change only by `remote land`, it writes nothing and only
//! puts the copy at the records default branch's tip (what `remote disable` asks for after `REMOTE_COPY_STALE`).
//! `--adopt <commit>` moves a branch that was open when the repository moved to remote mode: the three-way
//! merge of `.canon/` where the branch left the enable commit's product commit, `.canon/` at `<commit>`, and the records
//! default branch becomes the records branch's first commit, and `.canon/` leaves the product index (the user commits).
//!
//! `publish` sends the drafts of the copy (files changed by hand: specs, brief bodies) as one commit
//! (`Canon-Op: publish`); a write never commits a draft, so this is the one way a hand edit reaches the server. It never
//! sends a file over a newer change of the same file on the server: a hand edit is not judged again, so its author joins
//! the two.

use std::path::Path;

use canon_model::remote::Op;
use canon_store::git::GitCall;
use schemars::JsonSchema;
use serde::Serialize;

use super::access::{branch_base, start_point, stay, Access, Need};
use super::choose::Ask;
use super::copy::{names, Copy};
use super::write::{advance, push, push_error, send, trailers, Pushed, Sent};
use crate::cli_error::{failed, refused, CliError};
use crate::json_out::Report;

/// `remote.sync`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSyncReport {
    /// The records branch.
    pub id: String,
    pub product_branch: String,
    /// Whether this run made the records branch on the server.
    pub created: bool,
    /// The land commits merged into the records branch.
    pub merged: Vec<String>,
    /// How many files `--adopt` brought from the product branch.
    pub imported: usize,
    /// The records branch's tip.
    pub head: String,
}

impl Report for RemoteSyncReport {}

/// `remote.publish`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RemotePublishReport {
    /// The commit that holds the drafts (the branch's tip when there was nothing to send).
    pub id: String,
    /// The draft paths, relative to `.canon/`.
    pub files: Vec<String>,
    pub pushed: bool,
}

impl Report for RemotePublishReport {}

fn conflict(files: &[String], during: &str) -> CliError {
    failed(
        "REMOTE_MERGE_FAILED",
        format!(
            "the three-way merge of {during} conflicts in {} file(s): {}",
            files.len(),
            files.join(", ")
        ),
    )
}

/// The three-way merge of `ours` and `theirs` over `base` in the copy: the tree, or the conflicting paths.
pub(crate) fn merge_trees(
    copy: &Copy,
    base: Option<&str>,
    ours: &str,
    theirs: &str,
) -> Result<Result<String, Vec<String>>, CliError> {
    let mut args = vec![
        "merge-tree".to_string(),
        "--write-tree".into(),
        "--name-only".into(),
        "-z".into(),
        "--no-messages".into(),
    ];
    if let Some(base) = base {
        args.push(format!("--merge-base={base}"));
    }
    args.extend([ours.to_string(), theirs.to_string()]);
    let output = copy.git().args(&args).tree_listing().run();
    let parse = |stdout: &[u8]| -> (String, Vec<String>) {
        let mut parts = names(stdout).into_iter();
        let tree = parts.next().unwrap_or_default();
        (tree, parts.collect())
    };
    match output {
        Ok(output) => Ok(Ok(parse(&output.stdout).0)),
        // `merge-tree` exits 1 on a conflict; it printed the tree and the conflicting paths on stdout
        Err(canon_store::git::GitError::Exit { code: Some(1), .. }) => {
            let again = copy
                .git()
                .args(&args)
                .tree_listing()
                .command()
                .output()
                .map_err(|e| failed("WRITE_FAILED", format!("cannot merge: {e}")))?;
            Ok(Err(parse(&again.stdout).1))
        }
        Err(error) => Err(failed("WRITE_FAILED", format!("cannot merge: {error}"))),
    }
}

pub(crate) fn commit_tree(
    copy: &Copy,
    tree: &str,
    parents: &[&str],
    message: &str,
) -> Result<String, CliError> {
    let mut args = vec!["commit-tree".to_string(), tree.to_string()];
    for parent in parents {
        args.extend(["-p".to_string(), (*parent).to_string()]);
    }
    args.extend(["-F".into(), "-".into()]);
    copy.git()
        .args(&args)
        .stdin(message.as_bytes())
        .run()
        .map(|output| output.stdout_trimmed())
        .map_err(|e| {
            failed(
                "WRITE_FAILED",
                format!("cannot write the records commit: {e}"),
            )
        })
}

/// Push `commit` to `branch`, once: a sync's commit is built from what the fetch saw, and a refusal is said as such.
fn push_once(copy: &Copy, commit: &str, branch: &str) -> Result<(), CliError> {
    match push(copy, commit, branch) {
        Pushed::Landed => Ok(()),
        Pushed::Behind => Err(failed(
            "REMOTE_PUSH_INCOMPLETE",
            format!("another commit landed on `{branch}` during the sync"),
        )
        .reason("RETRIES_EXHAUSTED")),
        other => Err(push_error(&other, branch)),
    }
}

/// `canon remote sync [--branch <b>] [--adopt <commit>]`.
///
/// # Errors
/// The refusals of a records write, `REMOTE_MERGE_FAILED`, `REMOTE_PUSH_*`.
pub fn sync(
    root: &Path,
    branch: Option<&str>,
    adopt: Option<&str>,
) -> Result<RemoteSyncReport, CliError> {
    let settings = super::require(root)?;
    // on the default branch a sync writes nothing: it puts the copy at the tip of the records default branch
    let ask = Ask {
        named: branch.map(str::to_string),
        // a records branch is made for the checked-out or a named branch, never for one canon picks
        makes_new: true,
        ..Ask::default()
    };
    let current = super::product_branch(root, branch, false);
    if adopt.is_none() && current.is_some() && current == super::access::product_default(root) {
        let before = Copy::exists(root)
            .then(|| Copy::new(root, None).head())
            .flatten();
        let access = Access::open(root, settings, Need::Gate, &ask, false)?;
        stay();
        let head = access.copy.head().unwrap_or_default();
        if before.as_deref() == Some(head.as_str()) {
            crate::json_out::mark_unchanged();
        }
        return Ok(RemoteSyncReport {
            id: access.default.clone(),
            product_branch: access.default,
            created: false,
            merged: Vec::new(),
            imported: 0,
            head,
        });
    }
    let access = Access::open(root, settings, Need::Write, &ask, adopt.is_some())?;
    stay();
    let copy = &access.copy;
    let product_branch = access.branch.clone().unwrap_or_default();
    let default_tip = copy.remote_tip(&access.default).unwrap_or_default();
    if let Some(given) = adopt {
        return adopt_branch(&access, &product_branch, given);
    }
    let held = copy.remote_tip(&product_branch);
    let created = held.is_none();
    let tip = if let Some(tip) = held {
        tip
    } else {
        let start = copy.head().unwrap_or_else(|| default_tip.clone());
        push_once(copy, &start, &product_branch)?;
        copy.fetch(None)
            .map_err(|failure| failure.error(&access.settings.url))?;
        start
    };
    let base = branch_base(root, &product_branch, &access.default).unwrap_or_default();
    let newest =
        start_point(copy, root, &access.default, &base).unwrap_or_else(|| default_tip.clone());
    let behind = GitCall::new(&copy.dir)
        .args(["merge-base", "--is-ancestor", &newest, &tip])
        .run()
        .is_err();
    let mut merged = Vec::new();
    let mut head = tip.clone();
    if behind {
        merged = copy
            .text(&["rev-list", "--first-parent", &format!("{tip}..{newest}")])
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect();
        // a draft stops the sync only when the update changes its file: what the merge's tree has differently from the tip
        let overlapping = |changed: Vec<String>| -> Result<(), CliError> {
            let drafts: Vec<String> = copy
                .drafts()?
                .into_iter()
                .map(|draft| draft.path)
                .filter(|path| changed.contains(path))
                .collect();
            if drafts.is_empty() {
                Ok(())
            } else {
                Err(super::copy::draft_conflict(&drafts))
            }
        };
        match merge_trees(copy, None, &tip, &newest)? {
            Ok(tree) => {
                overlapping(copy.changed(&tip, &tree)?)?;
                let message =
                    trailers(root, &product_branch, &access.default, Op::Sync).message(&format!(
                        "canon remote sync: merge {} land commit(s) of {}",
                        merged.len(),
                        access.default
                    ));
                let commit = commit_tree(copy, &tree, &[&tip, &newest], &message)?;
                push_once(copy, &commit, &product_branch)?;
                head = commit;
            }
            Err(files) => {
                // the merge is left in progress in the copy, for the user to resolve and publish
                overlapping(copy.changed(&tip, &newest)?)?;
                let _ = copy.switch(&product_branch, &tip);
                let _ = copy
                    .git()
                    .args(["merge", "--no-ff", "--no-commit", &newest])
                    .run();
                return Err(conflict(
                    &files,
                    &format!("{} into {product_branch}", access.default),
                ));
            }
        }
    }
    copy.switch(&product_branch, &head)?;
    if !created && !behind {
        crate::json_out::mark_unchanged();
    }
    Ok(RemoteSyncReport {
        id: product_branch.clone(),
        product_branch,
        created,
        merged,
        imported: 0,
        head,
    })
}

/// `sync --adopt <given>`: the records branch of a branch that was open across the move to remote mode.
fn adopt_branch(access: &Access, branch: &str, given: &str) -> Result<RemoteSyncReport, CliError> {
    let root = &access.root;
    let copy = &access.copy;
    if copy.remote_tip(branch).is_some() {
        return Err(refused("INPUT_CONFLICT", format!("the records branch `{branch}` exists already; `--adopt` makes it from the product branch once")).field("/adopt"));
    }
    let given = super::product_rev(root, given).ok_or_else(|| {
        refused(
            "INPUT_INVALID",
            "the value is not a commit of the product repository",
        )
        .reason("INVALID_VALUE")
        .field("/adopt")
    })?;
    let enabled = super::land::enable_rev(copy, &access.default).ok_or_else(|| {
        refused(
            "REMOTE_LAYOUT_UNSUPPORTED",
            "the records default branch has no enable commit",
        )
    })?;
    let base = GitCall::new(root)
        .args(["merge-base", &enabled, &given])
        .run()
        .ok()
        .map(|output| output.stdout_trimmed())
        .ok_or_else(|| {
            refused(
                "INPUT_INVALID",
                "the commit shares no history with the enable commit's product commit",
            )
            .reason("INVALID_VALUE")
            .field("/adopt")
        })?;
    // the product commits' objects, so the copy can read their `.canon/` trees
    copy.git()
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            &super::fetch_source(root),
            &given,
            &base,
        ])
        .run()
        .map_err(|e| {
            failed(
                "WRITE_FAILED",
                format!("cannot read the product commits into the copy: {e}"),
            )
        })?;
    let canon_tree = |rev: &str| {
        copy.text(&["rev-parse", "--verify", "--quiet", &format!("{rev}:.canon")])
            .ok()
            .filter(|sha| !sha.is_empty())
    };
    let empty_tree = copy
        .git()
        .args(["mktree"])
        .stdin(b"")
        .run()
        .map(|output| output.stdout_trimmed())
        .map_err(|e| failed("WRITE_FAILED", e.to_string()))?;
    let message = |what: &str| format!("canon remote sync --adopt: {what}\n");
    let base_commit = commit_tree(
        copy,
        &canon_tree(&base).unwrap_or_else(|| empty_tree.clone()),
        &[],
        &message("base"),
    )?;
    let ours_commit = commit_tree(
        copy,
        &canon_tree(&given).unwrap_or(empty_tree),
        &[&base_commit],
        &message("branch"),
    )?;
    let default_tip = copy.remote_tip(&access.default).unwrap_or_default();
    let tree = match merge_trees(copy, Some(&base_commit), &ours_commit, &default_tip)? {
        Ok(tree) => tree,
        Err(files) => {
            return Err(conflict(
                &files,
                &format!("{branch}'s .canon/ with {}", access.default),
            ))
        }
    };
    let imported = copy
        .text(&["diff", "--name-only", &default_tip, &tree])
        .unwrap_or_default()
        .lines()
        .count();
    let commit = commit_tree(
        copy,
        &tree,
        &[&default_tip],
        &trailers(root, branch, &access.default, Op::Sync)
            .message(&format!("canon remote sync --adopt {given}")),
    )?;
    push_once(copy, &commit, branch)?;
    copy.fetch(None)
        .map_err(|failure| failure.error(&access.settings.url))?;
    copy.switch(branch, &commit)?;
    GitCall::new(root)
        .args([
            "rm",
            "-r",
            "-q",
            "--cached",
            "--ignore-unmatch",
            "--",
            ".canon",
        ])
        .run()
        .map_err(|e| {
            failed(
                "WRITE_FAILED",
                format!("cannot drop .canon/ from the product index: {e}"),
            )
        })?;
    Ok(RemoteSyncReport {
        id: branch.to_string(),
        product_branch: branch.to_string(),
        created: true,
        merged: Vec::new(),
        imported,
        head: commit,
    })
}

/// `REMOTE_DRAFT_CONFLICT` of a publish: the hand edits `files` are of files the server has newer.
fn newer_change(files: &[String]) -> CliError {
    refused(
        "REMOTE_DRAFT_CONFLICT",
        format!(
            "{} file(s) you changed by hand have a newer change on the server, which a publish would overwrite; nothing was sent: {}",
            files.len(),
            files.join(", ")
        ),
    )
    .hint(atip::Hint::text("keep your version outside .canon/, take the file back (`git -C .canon checkout -- <file>`), run `canon status` to bring in the newer one, put your change into it, then run `canon remote publish` again"))
}

/// `canon remote publish`: the drafts of the copy as one commit on the records branch.
///
/// # Errors
/// The refusals of a records write, `REMOTE_DRAFT_CONFLICT` for a file someone else changed meanwhile, `REMOTE_PUSH_*`.
pub fn publish(root: &Path) -> Result<RemotePublishReport, CliError> {
    if let Some(report) = crate::migrate_058b::publish_pending_remote_migration(root)? {
        return Ok(report);
    }
    let settings = super::require(root)?;
    let ask = Ask {
        makes_new: true,
        ..Ask::default()
    };
    let access = Access::open(root, settings, Need::Write, &ask, false).map_err(|error| {
        // the copy could not go to the server's tip: a draft is of a file that changed there
        if error.code() == "REMOTE_DRAFT_CONFLICT" {
            newer_change(&stale_drafts(root))
        } else {
            error
        }
    })?;
    // the drafts are what is sent, and no child writes: there is nothing to take back
    stay();
    let copy = &access.copy;
    let branch = access.branch.clone().unwrap_or_default();
    let base = copy.head().unwrap_or_default();
    let files: Vec<String> = copy.drafts()?.into_iter().map(|draft| draft.path).collect();
    if files.is_empty() {
        crate::json_out::mark_unchanged();
        return Ok(RemotePublishReport {
            id: base,
            files,
            pushed: false,
        });
    }
    // a sync's merge left in progress and resolved by hand: the publish is that merge's commit, so the next sync finds it done
    let merging = copy.rev("MERGE_HEAD");
    let others: Vec<&str> = merging.iter().map(String::as_str).collect();
    let message = trailers(root, &branch, &access.default, Op::Publish)
        .message(&format!("canon remote publish: {} file(s)", files.len()));
    let mut overwritten = Vec::new();
    let sent = send(
        copy,
        &branch,
        &base,
        &others,
        &files,
        &message,
        &mut 0,
        |tip| {
            // without the list of what arrived, any of the files may be among it
            let arrived = copy.changed(&base, tip).ok();
            overwritten = files
                .iter()
                .filter(|file| {
                    arrived
                        .as_ref()
                        .is_none_or(|arrived| arrived.contains(file))
                })
                .cloned()
                .collect();
            !overwritten.is_empty()
        },
    )?;
    if matches!(sent, Sent::Stopped) {
        return Err(newer_change(&overwritten));
    }
    if let Sent::Landed(landed) = sent {
        if merging.is_some() {
            let _ = copy.git().args(["merge", "--quit"]).run();
        }
        advance(copy, &branch, &base, &landed, &[]);
        Ok(RemotePublishReport {
            id: landed.commit,
            files,
            pushed: true,
        })
    } else {
        crate::json_out::mark_unchanged();
        Ok(RemotePublishReport {
            id: base,
            files: Vec::new(),
            pushed: false,
        })
    }
}

/// The drafts of the copy that the server's tip of its branch changed.
fn stale_drafts(root: &Path) -> Vec<String> {
    let copy = Copy::new(root, None);
    let (Some(head), Some(tip)) = (
        copy.head(),
        copy.branch().and_then(|branch| copy.remote_tip(&branch)),
    ) else {
        return Vec::new();
    };
    let changed = copy.changed(&head, &tip).ok();
    copy.drafts()
        .unwrap_or_default()
        .into_iter()
        .map(|draft| draft.path)
        .filter(|path| {
            changed
                .as_ref()
                .is_none_or(|changed| changed.contains(path))
        })
        .collect()
}
