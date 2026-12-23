//! `canon remote enable`, `canon remote disable` and `canon remote archive` (the brief's F2 and F7): the moves between
//! the product repository and the records repository, each a preview and a commit of its `planDigest` (ATIP-0041).
//!
//! **enable** needs the default branch, clean and equal to its remote-tracking branch, in local mode. The server makes
//! the records repository (an organization administrator's Forgejo token, kept by `remote login`) and gives a land
//! token; the first records commit is the product HEAD's tracked `.canon/` with the layout file and a `.gitignore` of the
//! derived files, on top of the layout commit. Run again, it finds its own enable commit and goes on without pushing.
//! The pushed tree is compared with the product's file by file (path and blob id); then `.canon/` becomes the copy in
//! place, and the branch `canon/enable-remote` gets one product commit: `.canon/` out of the index, the `.gitignore`
//! lines that start with `.canon/` replaced by `.canon/`, and `storage.mode: remote` with `remote:` in canon.yaml. canon
//! neither pushes it nor opens the pull request.
//!
//! **disable** is the reverse on a clean default branch whose copy has no drafts and is at the records default branch's
//! tip, with no records branch ahead of it: the branch `canon/disable-remote` gets the copy's tracked files (without the
//! layout file and the copy's `.gitignore`) under `.canon/`, the `.gitignore` change of the enable commit undone, and
//! canon.yaml back to local mode. It does not touch the server.
//!
//! **archive**, once the disable branch is merged and the default branch is in local mode again, asks the server to make
//! the records repository read-only.

use std::path::Path;
use std::time::Duration;

use canon_model::remote::{self, Op, Trailers, LAYOUT};
use canon_store::git::{GitCall, ScratchIndex};
use schemars::JsonSchema;
use serde::Serialize;

use super::copy::{names, Copy};
use super::credentials::{self, Entry};
use super::server::{Auth, Server};
use super::write::{push, push_error, Pushed};
use super::Product;
use crate::cli::SafetyArgs;
use crate::cli_error::{failed, refused, CliError};
use crate::json_out::Report;
use crate::safety::{Effect, Plan, Preview, Reads};

/// `remote.enable`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEnableReport {
    /// The records repository, `<owner>/<name>`.
    pub repository: String,
    pub url: String,
    /// The tracked `.canon/` files that move, and their bytes.
    pub files: usize,
    pub bytes: u64,
    pub default_branch: String,
    /// The product commit whose `.canon/` moves.
    pub head: String,
    /// The product files the branch changes.
    pub changes: Vec<String>,
    /// The branch the move is committed on.
    pub branch: &'static str,
    /// The product commit on that branch, after a commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// What a workflow needs before the move's pull request can pass CI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    #[serde(flatten)]
    pub plan: Preview,
}

impl Report for RemoteEnableReport {}

/// `remote.disable`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDisableReport {
    /// The records repository, `<owner>/<name>`.
    pub repository: String,
    /// The files that move back under `.canon/`.
    pub files: usize,
    pub default_branch: String,
    /// The records default branch's tip the files come from.
    pub records_head: String,
    pub branch: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(flatten)]
    pub plan: Preview,
}

impl Report for RemoteDisableReport {}

/// `remote.archive`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RemoteArchiveReport {
    /// The records repository, `<owner>:<name>`.
    pub id: String,
    pub archived: bool,
    #[serde(flatten)]
    pub plan: Preview,
}

impl Report for RemoteArchiveReport {}

fn git_failed(what: &str, error: impl std::fmt::Display) -> CliError {
    failed("WRITE_FAILED", format!("{what}: {error}"))
}

fn product_text(root: &Path, args: &[&str]) -> Option<String> {
    GitCall::new(root)
        .args(args)
        .run()
        .ok()
        .map(|output| output.stdout_trimmed())
}

/// The product's default branch, when HEAD is on it, the work tree is clean and HEAD is its remote-tracking branch.
///
/// # Errors
/// `REMOTE_WORKTREE_CONFLICT` saying which condition fails.
fn on_clean_default(root: &Path) -> Result<String, CliError> {
    let conflict = |why: String| refused("REMOTE_WORKTREE_CONFLICT", why);
    let default = super::access::product_default(root).ok_or_else(|| {
        conflict(
            "the product repository has no `origin/HEAD`: run `git remote set-head origin --auto`"
                .into(),
        )
    })?;
    let branch = super::current_branch(root);
    if branch.as_deref() != Some(default.as_str()) {
        return Err(conflict(format!(
            "HEAD is on {}, not on the default branch {default}",
            branch.unwrap_or_else(|| "a detached commit".into())
        )));
    }
    let status = product_text(
        root,
        &["status", "--porcelain=v1", "--untracked-files=normal"],
    )
    .unwrap_or_default();
    if !status.is_empty() {
        return Err(conflict(format!(
            "the work tree has changes: {}",
            status.lines().take(5).collect::<Vec<_>>().join("; ")
        )));
    }
    let head = super::product_rev(root, "HEAD");
    let tracking = super::product_rev(root, &format!("refs/remotes/origin/{default}"));
    if head != tracking {
        return Err(conflict(format!(
            "HEAD is not origin/{default}: push or pull first"
        )));
    }
    Ok(default)
}

/// `.gitignore` with every line that starts with `.canon/` (or `/.canon/`) replaced by one `.canon/` line.
pub fn gitignore_for_remote(text: &str) -> String {
    let mut out: String = text
        .lines()
        .filter(|line| !(line.starts_with(".canon/") || line.starts_with("/.canon/")))
        .map(|line| format!("{line}\n"))
        .collect();
    out.push_str(".canon/\n");
    out
}

/// canon.yaml with `storage.mode` set to `mode` and, for `remote`, the `remote:` block naming `url`; for `local`, without it.
pub fn canon_yaml_for(text: &str, mode: &str, url: Option<&str>) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut in_remote = false;
    let mut in_storage = false;
    let mut placed = false;
    for line in text.lines() {
        let top = !line.starts_with(' ') && !line.starts_with('\t') && !line.trim().is_empty();
        if top {
            in_remote = line.trim_end() == "remote:" || line.starts_with("remote:");
            in_storage = line.starts_with("storage:");
            if in_storage {
                lines.push("storage:".into());
                lines.push(format!("  mode: {mode}"));
                placed = true;
                continue;
            }
        }
        if in_remote {
            continue;
        }
        if in_storage && line.trim_start().starts_with("mode:") {
            continue;
        }
        lines.push(line.to_string());
    }
    if !placed {
        lines.push("storage:".into());
        lines.push(format!("  mode: {mode}"));
    }
    if let Some(url) = url {
        lines.push("remote:".into());
        lines.push(format!("  url: {url}"));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// `(path, blob)` of every file under `rev` in the repository at `dir`, without `skip` at its top.
fn listing(dir: &Path, rev: &str, skip: &[&str]) -> Vec<(String, String)> {
    let output = GitCall::new(dir)
        .args(["ls-tree", "-r", "-z", rev])
        .tree_listing()
        .run()
        .map_or_default(|output| output.stdout);
    let mut out: Vec<(String, String)> = names(&output)
        .into_iter()
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            let blob = meta.split_whitespace().nth(2)?.to_string();
            (!skip.contains(&path)).then(|| (path.to_string(), blob))
        })
        .collect();
    out.sort();
    out
}

/// The paths where two listings differ.
fn differ(a: &[(String, String)], b: &[(String, String)]) -> Vec<String> {
    let mut out: Vec<String> = a
        .iter()
        .filter(|entry| !b.contains(entry))
        .chain(b.iter().filter(|entry| !a.contains(entry)))
        .map(|(path, _)| path.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The workflows that never call `canon remote exchange`: their CI runs in remote mode and stops with
/// `REMOTE_CREDENTIAL_REQUIRED` once the move is merged.
fn workflow_notice(root: &Path) -> Option<String> {
    let dir = root.join(".github/workflows");
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut unprepared = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("yml" | "yaml")
        ) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.contains("canon ") && !text.contains("canon remote exchange") {
            unprepared.push(
                path.file_name()
                    .map_or_default(|name| name.to_string_lossy().into_owned()),
            );
        }
    }
    (!unprepared.is_empty()).then(|| {
        format!(
            "these workflows run canon and never call `canon remote exchange --from-ci`, so their CI fails with REMOTE_CREDENTIAL_REQUIRED once the move is merged: {}; add the exchange step and `permissions: id-token: write` in the same pull request",
            unprepared.join(", ")
        )
    })
}

/// The records `.gitignore` of the first commit: the product's `.canon/.gitignore` lines, then the derived files.
fn records_gitignore(root: &Path, head: &str) -> String {
    let mut text = product_text(root, &["show", &format!("{head}:.canon/.gitignore")])
        .map_or_default(|text| format!("{text}\n"));
    for line in remote::RECORDS_GITIGNORE {
        if !text.lines().any(|held| held == *line) {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// `canon remote enable --url <server> [--commit --plan-digest <digest>]`.
///
/// # Errors
/// The refusals of the brief's F2; `REMOTE_VERIFY_FAILED` after the push.
pub fn enable(
    root: &Path,
    url: &str,
    safety: &SafetyArgs,
    json: bool,
) -> Result<Option<RemoteEnableReport>, CliError> {
    let url = credentials::server_url(url)?;
    if super::settings(root)?.is_some() {
        return Err(refused(
            "REMOTE_WORKTREE_CONFLICT",
            "this repository is in remote mode already",
        ));
    }
    if let Some(refusal) = super::progress_db_refusal(root) {
        return Err(refusal);
    }
    let product = super::product(root, None)?;
    let default = on_clean_default(root)?;
    let head = super::product_rev(root, "HEAD").ok_or_else(|| {
        refused(
            "REMOTE_WORKTREE_CONFLICT",
            "the product repository has no commit",
        )
    })?;
    let tracked = super::tracked_canon_files(root);
    let bytes: u64 = tracked
        .iter()
        .filter_map(|path| std::fs::metadata(root.join(path)).ok())
        .map(|meta| meta.len())
        .sum();
    let changes = vec![
        ".gitignore".to_string(),
        "canon.yaml".to_string(),
        format!(".canon/ ({} file(s) leave the index)", tracked.len()),
    ];
    let effects = vec![
        Effect::path("upload", ".canon/").detail(format!(
            "{} tracked file(s), {bytes} bytes, to {url} as {}",
            tracked.len(),
            product.path()
        )),
        Effect::path("rewrite", ".gitignore")
            .detail("the lines that start with .canon/ become one .canon/ line"),
        Effect::path("rewrite", "canon.yaml")
            .detail(format!("storage.mode: remote, remote.url: {url}")),
        Effect::new("branch").detail(format!(
            "{} with one commit: .canon/ leaves the index",
            remote::ENABLE_BRANCH
        )),
    ];
    let reads = Reads::new()
        .digest("head", head.clone())
        .set("tracked", &tracked)
        .path(root, ".gitignore")
        .path(root, "canon.yaml");
    let plan = Plan::new("remote enable", effects, reads)?;
    let mut report = RemoteEnableReport {
        repository: product.path(),
        url: url.clone(),
        files: tracked.len(),
        bytes,
        default_branch: default.clone(),
        head: head.clone(),
        changes,
        branch: remote::ENABLE_BRANCH,
        commit: None,
        notice: workflow_notice(root),
        plan: plan.preview(),
    };
    if !plan.gate(&safety.mode())? {
        if let Some(notice) = &report.notice {
            crate::say_err!(json, "notice: {notice}");
        }
        plan.finish_preview(
            "remote enable",
            "the plan only lists the move; making it takes its planDigest",
            json,
            &report,
        );
        return Ok(None);
    }
    let admin = credentials::require(&url)?;
    let server = Server::new(&url, Duration::from_secs(60));
    server.info()?;
    let token = server.token(&product.id(), Some(&default), Auth::Forgejo(&admin.token))?;
    let land = Entry {
        kind: "ci".into(),
        token: token["token"].as_str().unwrap_or_default().to_string(),
        account: token["account"].as_str().map(str::to_string),
        repository: Some(product.id()),
        expires_at: token["expiresAt"].as_str().map(str::to_string),
    };
    let git_url = super::access::git_url(
        &canon_store::storage::RemoteConfig {
            url: url.clone(),
            git: None,
            product: None,
        },
        &product,
        &admin,
    )?;
    let _ = std::fs::remove_dir_all(super::copy_dir(root).join(".git"));
    let copy = Copy::make(root, &git_url, Some(&land))?;
    let moved = (|| -> Result<String, CliError> {
        let records = push_enable(&copy, root, &product, &default, &head)?;
        verify_enable(&copy, root, &default, &head)?;
        // the copy in place: the files are the records' already, and the two the records add are written out
        let point = |args: &[&str]| {
            copy.git()
                .args(args)
                .run()
                .map_err(|e| git_failed("cannot make .canon/ the copy", e))
        };
        point(&["update-ref", &format!("refs/heads/{default}"), &records])?;
        point(&["symbolic-ref", "HEAD", &format!("refs/heads/{default}")])?;
        point(&["read-tree", &records])?;
        point(&[
            "checkout-index",
            "-f",
            "--",
            remote::LAYOUT_FILE,
            ".gitignore",
        ])?;
        enable_branch(root, &url)
    })();
    // a move that stopped leaves the product in local mode without a copy: `.canon/` is the product's again
    let commit = moved.inspect_err(|_| {
        let _ = std::fs::remove_dir_all(copy.dir.join(".git"));
        let _ = std::fs::remove_file(copy.dir.join(remote::LAYOUT_FILE));
        // the records' `.gitignore` goes too; the product's own, when it tracks one, comes back with the checkout
        let _ = std::fs::remove_file(copy.dir.join(".gitignore"));
        let _ = GitCall::new(root)
            .args(["checkout", "-q", "--", ".canon"])
            .run();
    })?;
    report.commit = Some(commit);
    report.plan = plan.committed();
    Ok(Some(report))
}

/// The enable commit on the records default branch: pushed, or found from an earlier run of the same move.
fn push_enable(
    copy: &Copy,
    root: &Path,
    product: &Product,
    default: &str,
    head: &str,
) -> Result<String, CliError> {
    let tip = copy.remote_tip(default).ok_or_else(|| {
        refused(
            "REPOSITORY_CONFLICT",
            format!(
                "the records repository {} has no branch {default}",
                product.path()
            ),
        )
    })?;
    copy.git()
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            &super::fetch_source(root),
            head,
        ])
        .run()
        .map_err(|e| git_failed("cannot read the product commit into the copy", e))?;
    let canon = copy
        .text(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{head}:.canon"),
        ])
        .unwrap_or_default();
    let index = ScratchIndex::new(
        copy.dir
            .join(".git")
            .join(format!("canon-index-{}", std::process::id())),
        copy.dir.join(".git/objects"),
        std::ffi::OsString::new(),
    );
    let built = (|| -> Result<String, CliError> {
        let run = |args: &[&str], stdin: Option<&[u8]>| {
            let call = copy.git().scratch(&index).args(args);
            match stdin {
                Some(bytes) => call.stdin(bytes).run(),
                None => call.run(),
            }
            .map(|output| output.stdout_trimmed())
            .map_err(|e| git_failed("cannot build the first records commit", e))
        };
        if canon.is_empty() {
            run(&["read-tree", "--empty"], None)?;
        } else {
            run(&["read-tree", &canon], None)?;
        }
        let gitignore = run(
            &["hash-object", "-w", "--stdin"],
            Some(records_gitignore(root, head).as_bytes()),
        )?;
        let layout = run(
            &["rev-parse", &format!("{tip}:{}", remote::LAYOUT_FILE)],
            None,
        )?;
        run(
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{gitignore},.gitignore"),
            ],
            None,
        )?;
        run(
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{layout},{}", remote::LAYOUT_FILE),
            ],
            None,
        )?;
        run(&["write-tree"], None)
    })();
    let _ = std::fs::remove_file(index.index_file());
    let tree = built?;
    let log = copy
        .text(&["log", "-1", "--format=%B", &tip])
        .unwrap_or_default();
    if let Some(trailers) = Trailers::parse(&log).filter(|trailers| trailers.op == Op::Enable) {
        // a run that pushed and stopped: the same move goes on without pushing; another is someone else's records
        return if trailers.product_rev == head && copy.tree(&tip).as_deref() == Some(tree.as_str())
        {
            Ok(tip)
        } else {
            Err(refused("REPOSITORY_CONFLICT", format!("the records repository {} holds the enable commit of another product commit ({})", product.path(), trailers.product_rev)))
        };
    }
    let trailers = Trailers {
        product_rev: head.to_string(),
        product_branch: default.to_string(),
        op: Op::Enable,
        land: None,
        layout: LAYOUT,
    };
    let commit = copy
        .git()
        .args(["commit-tree", &tree, "-p", &tip, "-F", "-"])
        .stdin(trailers.message("canon remote enable").as_bytes())
        .run()
        .map(|output| output.stdout_trimmed())
        .map_err(|e| git_failed("cannot write the first records commit", e))?;
    match push(copy, &commit, default) {
        Pushed::Landed => {}
        other => return Err(push_error(&other, default)),
    }
    copy.fetch(None)
        .map_err(|failure| failure.error(&copy.origin().unwrap_or_default()))?;
    Ok(commit)
}

/// The server's tree, without the layout file and the `.gitignore`, is the product HEAD's `.canon/` file by file.
fn verify_enable(copy: &Copy, root: &Path, default: &str, head: &str) -> Result<(), CliError> {
    let tip = copy.remote_tip(default).unwrap_or_default();
    let records = listing(&copy.dir, &tip, &[remote::LAYOUT_FILE, ".gitignore"]);
    let product = listing(root, &format!("{head}:.canon"), &[".gitignore"]);
    let differ = differ(&records, &product);
    if differ.is_empty() {
        return Ok(());
    }
    Err(failed("REMOTE_VERIFY_FAILED", format!("the records repository and the product's .canon/ differ in {} file(s): {}", differ.len(), differ.iter().take(10).cloned().collect::<Vec<_>>().join(", ")))
        .hint(atip::Hint::text("the enable commit stays on the server and the product repository is unchanged: an organization administrator deletes the records repository in Forgejo, then run `canon remote enable` again")))
}

/// The product commit on the branch `canon/enable-remote`: `.canon/` out of the index, `.gitignore` and canon.yaml rewritten.
fn enable_branch(root: &Path, url: &str) -> Result<String, CliError> {
    // the product's own hooks do not judge canon's commit: a commit-msg or pre-commit hook would refuse or rewrite it after the push
    let git = || GitCall::new(root).args(["-c", "core.hooksPath=/dev/null"]);
    let run = |args: &[&str]| {
        git()
            .args(args)
            .run()
            .map(|output| output.stdout_trimmed())
            .map_err(|e| git_failed("cannot make the enable branch", e))
    };
    let start = run(&["symbolic-ref", "--quiet", "--short", "HEAD"])?;
    // a branch of that name the user already has stops the move here, before anything this run would undo
    run(&["checkout", "-q", "-b", remote::ENABLE_BRANCH])?;
    let made = (|| {
        run(&[
            "rm",
            "-r",
            "-q",
            "--cached",
            "--ignore-unmatch",
            "--",
            ".canon",
        ])?;
        let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
        std::fs::write(root.join(".gitignore"), gitignore_for_remote(&gitignore))
            .map_err(|e| git_failed("cannot write .gitignore", e))?;
        let yaml = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
        std::fs::write(
            root.join("canon.yaml"),
            canon_yaml_for(&yaml, "remote", Some(url)),
        )
        .map_err(|e| git_failed("cannot write canon.yaml", e))?;
        run(&["add", "--", ".gitignore", "canon.yaml"])?;
        let message = format!(
            "canon: move the records to {url}\n\n{}: {}\n{}: {LAYOUT}\n",
            remote::trailer::OP,
            Op::Enable.as_str(),
            remote::trailer::LAYOUT
        );
        git()
            .args(["commit", "-q", "--no-verify", "-F", "-"])
            .stdin(message.as_bytes())
            .run()
            .map_err(|e| git_failed("cannot commit the enable branch", e))?;
        run(&["rev-parse", "HEAD"])
    })();
    if made.is_err() {
        // back on the branch the move started from, its tree as it was (it was clean), and not the branch this run made
        let _ = git().args(["checkout", "-q", "-f", &start]).run();
        let _ = git()
            .args(["branch", "-q", "-D", remote::ENABLE_BRANCH])
            .run();
    }
    made
}

/// `canon remote disable [--commit --plan-digest <digest>]`.
///
/// # Errors
/// The refusals of the brief's F7; `REMOTE_VERIFY_FAILED` (the branch deleted).
pub fn disable(
    root: &Path,
    safety: &SafetyArgs,
    json: bool,
) -> Result<Option<RemoteDisableReport>, CliError> {
    let settings = super::require(root)?;
    let product = super::product(root, settings.product.as_deref())?;
    let default = on_clean_default(root)?;
    let credential = credentials::require(&settings.url)?;
    if !Copy::exists(root) {
        return Err(refused(
            "REMOTE_COPY_STALE",
            "this work folder has no copy of the records yet: run `canon remote sync` first",
        ));
    }
    let copy = Copy::new(root, Some(&credential));
    // what a stopped command left is no draft
    if super::journal::is_there(&copy) {
        let _hold = crate::write_lock::hold(root)?;
        super::journal::recover(&copy)?;
    }
    // the merge of the move deleted the copy's files in this folder: they are no drafts
    copy.restore_deleted();
    // the copy goes when the move back is made: no fetch time is noted, and the preview writes nothing
    copy.fetch_unnoted(None)
        .map_err(|failure| failure.error(&settings.url))?;
    let drafts: Vec<String> = copy.drafts()?.into_iter().map(|draft| draft.path).collect();
    if !drafts.is_empty() {
        return Err(super::copy::draft_conflict(&drafts));
    }
    let tip = copy.remote_tip(&default).ok_or_else(|| {
        refused(
            "REMOTE_COPY_STALE",
            format!("the records repository has no branch {default}"),
        )
    })?;
    let ahead: Vec<String> = copy
        .remote_branches()
        .into_iter()
        .filter(|(name, sha)| {
            *name != default
                && copy
                    .git()
                    .args(["merge-base", "--is-ancestor", sha, &tip])
                    .run()
                    .is_err()
        })
        .map(|(name, _)| name)
        .collect();
    if !ahead.is_empty() {
        return Err(refused(
            "REMOTE_RECORDS_CONFLICT",
            format!(
                "{} records branch(es) hold records the default branch does not: {}",
                ahead.len(),
                ahead.join(", ")
            ),
        ));
    }
    if copy.head().as_deref() != Some(tip.as_str()) {
        return Err(refused(
            "REMOTE_COPY_STALE",
            format!(
                "the copy is at {} and the records branch {default} at {tip}",
                copy.head().unwrap_or_default()
            ),
        )
        .hint(atip::Hint::text(
            "run `canon remote sync` on the default branch, then `canon remote disable` again",
        )));
    }
    let files = listing(&copy.dir, &tip, &[remote::LAYOUT_FILE, ".gitignore"]);
    let effects = vec![
        Effect::new("branch").detail(format!(
            "{} with one commit: {} file(s) under .canon/",
            remote::DISABLE_BRANCH,
            files.len()
        )),
        Effect::path("rewrite", ".gitignore")
            .detail("the enable commit's .gitignore change undone"),
        Effect::path("rewrite", "canon.yaml").detail("storage.mode: local, without remote:"),
        Effect::path("delete", ".canon/.git")
            .detail("the copy's git directory, after the comparison"),
    ];
    let reads = Reads::new()
        .digest("records", tip.clone())
        .digest("head", super::product_rev(root, "HEAD").unwrap_or_default())
        .path(root, ".gitignore")
        .path(root, "canon.yaml");
    let plan = Plan::new("remote disable", effects, reads)?;
    let mut report = RemoteDisableReport {
        repository: product.path(),
        files: files.len(),
        default_branch: default.clone(),
        records_head: tip.clone(),
        branch: remote::DISABLE_BRANCH,
        commit: None,
        plan: plan.preview(),
    };
    if !plan.gate(&safety.mode())? {
        plan.finish_preview(
            "remote disable",
            "the plan only lists the move back; making it takes its planDigest",
            json,
            &report,
        );
        return Ok(None);
    }
    let commit = disable_commit(root, &copy, &default, &tip)?;
    // the comparison is made on the built commit, before anything in the work tree changes
    let product_files = listing(root, &format!("{commit}:.canon"), &[".gitignore"]);
    let wrong = differ(&product_files, &files);
    if !wrong.is_empty() {
        return Err(failed("REMOTE_VERIFY_FAILED", format!("the disable commit's .canon/ and the records differ in {} file(s): {}; no branch was made and the copy is unchanged", wrong.len(), wrong.iter().take(10).cloned().collect::<Vec<_>>().join(", "))));
    }
    let run = |args: &[&str]| {
        GitCall::new(root)
            .args(args)
            .run()
            .map_err(|e| git_failed("cannot make the disable branch", e))
    };
    run(&["branch", "-q", remote::DISABLE_BRANCH, &commit])?;
    run(&["checkout", "-q", remote::DISABLE_BRANCH])?;
    std::fs::remove_dir_all(copy.dir.join(".git"))
        .map_err(|e| git_failed("cannot remove .canon/.git", e))?;
    // the two files only the records repository has: the marker, and its `.gitignore` unless the product tracks one
    let _ = std::fs::remove_file(copy.dir.join(remote::LAYOUT_FILE));
    if GitCall::new(root)
        .args(["ls-files", "--error-unmatch", "--", ".canon/.gitignore"])
        .run()
        .is_err()
    {
        let _ = std::fs::remove_file(copy.dir.join(".gitignore"));
    }
    report.commit = Some(commit);
    report.plan = plan.committed();
    Ok(Some(report))
}

/// The product commit for `canon/disable-remote`: the records' files under `.canon/` (the product's own `.canon/.gitignore`
/// from before the move, if it had one), `.gitignore` and canon.yaml back.
fn disable_commit(root: &Path, copy: &Copy, default: &str, tip: &str) -> Result<String, CliError> {
    let run = |args: &[&str]| {
        GitCall::new(root)
            .args(args)
            .run()
            .map(|output| output.stdout_trimmed())
            .map_err(|e| git_failed("cannot make the disable branch", e))
    };
    let enabled = run(&[
        "log",
        "-1",
        "--format=%H",
        &format!("--grep=^{}: {}$", remote::trailer::OP, Op::Enable.as_str()),
        default,
    ])?;
    run(&[
        "fetch",
        "--quiet",
        "--no-tags",
        &super::fetch_source(&copy.dir),
        tip,
    ])?;
    let gitignore = std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default();
    let restored = if enabled.is_empty() {
        gitignore
            .lines()
            .filter(|line| *line != ".canon/")
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    } else {
        let patch = GitCall::new(root)
            .args([
                "diff",
                "--no-color",
                &format!("{enabled}^"),
                &enabled,
                "--",
                ".gitignore",
            ])
            .run()
            .map_or_default(|output| output.stdout);
        GitCall::new(root)
            .args(["apply", "-R", "--cached", "--check", "-"])
            .stdin(&patch)
            .run()
            .map_err(|e| git_failed("cannot undo the enable commit's .gitignore change", e))?;
        GitCall::new(root)
            .args(["apply", "-R", "-"])
            .stdin(&patch)
            .run()
            .map_err(|e| git_failed("cannot undo the enable commit's .gitignore change", e))?;
        std::fs::read_to_string(root.join(".gitignore")).unwrap_or_default()
    };
    let yaml = std::fs::read_to_string(root.join("canon.yaml")).unwrap_or_default();
    // git names the paths, absolute: `.git` of a `git worktree` folder is a file, and the calls run in the work folder
    let git_path = |name: &str| {
        run(&["rev-parse", "--path-format=absolute", "--git-path", name])
            .map(std::path::PathBuf::from)
    };
    let index = ScratchIndex::new(
        git_path(&format!("canon-index-{}", std::process::id()))?,
        git_path("objects")?,
        std::ffi::OsString::new(),
    );
    let built = (|| -> Result<String, CliError> {
        let call = |args: &[&str], stdin: Option<&[u8]>| {
            let call = GitCall::new(root).scratch(&index).args(args);
            match stdin {
                Some(bytes) => call.stdin(bytes).run(),
                None => call.run(),
            }
            .map(|output| output.stdout_trimmed())
            .map_err(|e| git_failed("cannot build the disable commit", e))
        };
        call(&["read-tree", "HEAD"], None)?;
        call(
            &["read-tree", "--prefix=.canon/", &format!("{tip}^{{tree}}")],
            None,
        )?;
        call(
            &[
                "update-index",
                "--force-remove",
                "--",
                &format!(".canon/{}", remote::LAYOUT_FILE),
                ".canon/.gitignore",
            ],
            None,
        )?;
        if !enabled.is_empty() {
            let own = GitCall::new(root)
                .args([
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{enabled}^:.canon/.gitignore"),
                ])
                .run()
                .map(|output| output.stdout_trimmed())
                .ok()
                .filter(|blob| !blob.is_empty());
            if let Some(blob) = own {
                call(
                    &[
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &format!("100644,{blob},.canon/.gitignore"),
                    ],
                    None,
                )?;
            }
        }
        let gitignore_blob = call(&["hash-object", "-w", "--stdin"], Some(restored.as_bytes()))?;
        let yaml_blob = call(
            &["hash-object", "-w", "--stdin"],
            Some(canon_yaml_for(&yaml, "local", None).as_bytes()),
        )?;
        call(
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{gitignore_blob},.gitignore"),
            ],
            None,
        )?;
        call(
            &[
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{yaml_blob},canon.yaml"),
            ],
            None,
        )?;
        call(&["write-tree"], None)
    })();
    let _ = std::fs::remove_file(index.index_file());
    let _ = GitCall::new(root)
        .args(["checkout", "-q", "--", ".gitignore"])
        .run();
    let tree = built?;
    let message = format!(
        "canon: move the records back from the canon server\n\n{}: {}\n{}: {LAYOUT}\n",
        remote::trailer::OP,
        Op::Disable.as_str(),
        remote::trailer::LAYOUT
    );
    GitCall::new(root)
        .args(["commit-tree", &tree, "-p", "HEAD", "-F", "-"])
        .stdin(message.as_bytes())
        .run()
        .map(|output| output.stdout_trimmed())
        .map_err(|e| git_failed("cannot commit the disable branch", e))
}

/// `canon remote archive --url <server> [--product github.com/<owner>/<name>] [--commit --plan-digest <digest>]`.
///
/// # Errors
/// `REMOTE_MODE_CONFLICT` while the default branch is in remote mode; the server's refusals.
pub fn archive(
    root: &Path,
    url: &str,
    product: Option<&str>,
    safety: &SafetyArgs,
    json: bool,
) -> Result<Option<RemoteArchiveReport>, CliError> {
    let url = credentials::server_url(url)?;
    let product = super::product(root, product)?;
    let default = super::access::product_default(root).ok_or_else(|| {
        refused(
            "REMOTE_WORKTREE_CONFLICT",
            "the product repository has no `origin/HEAD`: run `git remote set-head origin --auto`",
        )
    })?;
    GitCall::new(root)
        .args([
            "fetch",
            "--quiet",
            "--no-write-fetch-head",
            "origin",
            &default,
        ])
        .run()
        .map_err(|e| {
            refused(
                "REMOTE_UNAVAILABLE",
                format!("cannot fetch origin/{default} to read its canon.yaml: {e}"),
            )
        })?;
    let yaml = product_text(
        root,
        &["show", &format!("refs/remotes/origin/{default}:canon.yaml")],
    )
    .unwrap_or_default();
    let remote_mode = canon_store::storage::StorageConfig::from_yaml(&yaml)
        .is_ok_and(|storage| storage.is_remote());
    if remote_mode {
        return Err(refused(
            "REMOTE_MODE_CONFLICT",
            format!(
                "origin/{default} is still in remote mode: merge the {} pull request first",
                remote::DISABLE_BRANCH
            ),
        ));
    }
    let effects = vec![Effect::record("archive", product.id()).detail(format!(
        "the records repository on {url} becomes read-only; nothing is deleted"
    ))];
    let reads = Reads::new().digest(
        "default",
        super::product_rev(root, &format!("refs/remotes/origin/{default}")).unwrap_or_default(),
    );
    let plan = Plan::new("remote archive", effects, reads)?;
    let report = RemoteArchiveReport {
        id: product.id(),
        archived: false,
        plan: plan.preview(),
    };
    if !plan.gate(&safety.mode())? {
        plan.finish_preview(
            "remote archive",
            "the plan only names the repository; archiving takes its planDigest",
            json,
            &report,
        );
        return Ok(None);
    }
    let credential = credentials::require(&url)?;
    let server = Server::new(&url, Duration::from_secs(30));
    server.info()?;
    server.archive(&product.id(), &credential.token)?;
    Ok(Some(RemoteArchiveReport {
        id: product.id(),
        archived: true,
        plan: plan.committed(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_canon_lines_of_gitignore_change() {
        let before = "target/\n.canon/progress.db*\n/.canon/index/\nnode_modules/\n";
        assert_eq!(
            gitignore_for_remote(before),
            "target/\nnode_modules/\n.canon/\n"
        );
    }

    #[test]
    fn canon_yaml_moves_between_modes_and_keeps_its_other_lines() {
        let local = "version: 1\nstorage:\n  attachments: git\nspecs:\n  - .canon/specs\n";
        let remote = canon_yaml_for(local, "remote", Some("https://canon.example.com"));
        assert_eq!(remote, "version: 1\nstorage:\n  mode: remote\n  attachments: git\nspecs:\n  - .canon/specs\nremote:\n  url: https://canon.example.com\n");
        assert_eq!(
            canon_yaml_for(&remote, "local", None),
            "version: 1\nstorage:\n  mode: local\n  attachments: git\nspecs:\n  - .canon/specs\n"
        );
    }
}
