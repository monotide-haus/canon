//! `canon remote land` (the brief's F6): the land commit of a product commit on the default branch, written to the
//! records default branch by the land account.
//!
//! - `merge`: the records branch of the merged product branch, merged with `--no-ff` (two parents);
//! - `empty`: no records branch (a pull request without records, a direct push): one parent, the parent's tree;
//! - `import`: the merge of the move to remote mode (the product commit tracks no `.canon/` and its first parent does):
//!   one parent, with the product's `.canon/` changes between the enable commit's product commit and that first parent
//!   applied, so a pull request merged in local mode during the move keeps its records.
//!
//! Which records branch: `--branch`, else with `--from-ci` the head branch of the pull request GitHub links to the
//! commit (one read with `GITHUB_TOKEN`), the one call canon makes to the product's forge.

use std::path::Path;
use std::time::Duration;

use canon_model::remote::{LandShape, Op, Trailers, LAYOUT};
use canon_store::git::GitCall;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::access::{stay, Access, Need};
use super::choose::Ask;
use super::copy::Copy;
use super::sync::{commit_tree, merge_trees};
use super::write::{push, push_error, Pushed, ATTEMPTS};
use crate::cli_error::{failed, refused, CliError};
use crate::json_out::Report;

/// `remote.land`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteLandReport {
    /// The product commit.
    pub id: String,
    /// The records branch merged (`merge`), absent for the other shapes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_branch: Option<String>,
    pub land_commit: String,
    /// `merge`, `empty` or `import`.
    pub shape: &'static str,
    /// `landed` or `unchanged`.
    pub status: &'static str,
}

impl Report for RemoteLandReport {}

/// The land commit of the product commit `rev` on the first-parent history of `branch` in the copy.
pub fn land_commit_of(copy: &Copy, branch: &str, rev: &str) -> Option<(String, Trailers)> {
    let log = copy
        .git()
        .args([
            "log",
            "--first-parent",
            "--format=%H%x00%B%x1e",
            &format!("refs/remotes/origin/{branch}"),
        ])
        .tree_listing()
        .run()
        .ok()?;
    let text = String::from_utf8_lossy(&log.stdout).into_owned();
    text.split('\x1e')
        .filter_map(|entry| entry.trim_start_matches('\n').split_once('\0'))
        .find_map(|(sha, message)| {
            let trailers = Trailers::parse(message)?;
            (trailers.op == Op::Land && trailers.product_rev == rev)
                .then(|| (sha.to_string(), trailers))
        })
}

/// The product commit the enable commit of `branch` names.
pub fn enable_rev(copy: &Copy, branch: &str) -> Option<String> {
    let log = copy
        .text(&[
            "log",
            "--first-parent",
            "--format=%B%x1e",
            &format!("refs/remotes/origin/{branch}"),
        ])
        .ok()?;
    log.split('\x1e')
        .filter_map(Trailers::parse)
        .find(|trailers| trailers.op == Op::Enable)
        .map(|trailers| trailers.product_rev)
}

/// Whether the product commit `rev` is the merge of the move to remote mode: it tracks no `.canon/` and its first parent does.
pub fn is_import(root: &Path, rev: &str) -> bool {
    let tracks = |commit: &str| {
        GitCall::new(root)
            .args(["ls-tree", "--name-only", commit, ".canon"])
            .run()
            .is_ok_and(|output| !output.stdout_trimmed().is_empty())
    };
    !tracks(rev) && tracks(&format!("{rev}^1"))
}

/// The tree of the import land commit on `parent`: the product's `.canon/` changes between `enabled` and `rev^1` applied
/// to `parent`'s tree; the conflicting paths when they do not apply.
///
/// # Errors
/// `WRITE_FAILED` when the product commits cannot be read into the copy.
pub fn import_tree(
    copy: &Copy,
    root: &Path,
    enabled: &str,
    rev: &str,
    parent: &str,
) -> Result<Result<String, Vec<String>>, CliError> {
    let first = format!("{rev}^1");
    let first = super::product_rev(root, &first)
        .ok_or_else(|| failed("WRITE_FAILED", format!("{rev} has no first parent")))?;
    copy.git()
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            &super::fetch_source(root),
            enabled,
            &first,
        ])
        .run()
        .map_err(|e| {
            failed(
                "WRITE_FAILED",
                format!("cannot read the product commits into the copy: {e}"),
            )
        })?;
    let canon = |commit: &str| {
        copy.text(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{commit}:.canon"),
        ])
        .ok()
        .filter(|sha| !sha.is_empty())
    };
    let empty = copy
        .git()
        .args(["mktree"])
        .stdin(b"")
        .run()
        .map(|output| output.stdout_trimmed())
        .map_err(|e| failed("WRITE_FAILED", e.to_string()))?;
    let base = commit_tree(
        copy,
        &canon(enabled).unwrap_or_else(|| empty.clone()),
        &[],
        "canon remote land: enable's .canon/\n",
    )?;
    let ours = commit_tree(
        copy,
        &canon(&first).unwrap_or(empty),
        &[&base],
        "canon remote land: the merged .canon/\n",
    )?;
    merge_trees(copy, Some(&base), parent, &ours)
}

/// The head branch of the pull request GitHub links to the commit `rev` of this job's repository.
///
/// # Errors
/// `REMOTE_UNAVAILABLE` when GitHub does not answer; `REMOTE_CREDENTIAL_REQUIRED` outside a GitHub Actions job.
fn pull_request_branch(rev: &str) -> Result<Option<String>, CliError> {
    let (Some(repository), Some(token)) = (
        std::env::var("GITHUB_REPOSITORY")
            .ok()
            .filter(|v| !v.is_empty()),
        std::env::var("GITHUB_TOKEN").ok().filter(|v| !v.is_empty()),
    ) else {
        return Err(refused("REMOTE_CREDENTIAL_REQUIRED", "`remote land --from-ci` reads the pull request of the commit with GITHUB_TOKEN, and GITHUB_REPOSITORY or GITHUB_TOKEN is unset; pass --branch instead"));
    };
    let api = std::env::var("GITHUB_API_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into();
    let unavailable = |why: String| {
        refused(
            "REMOTE_UNAVAILABLE",
            format!("GitHub did not name the pull request of {rev}: {why}"),
        )
    };
    let mut response = agent
        .get(&format!(
            "{}/repos/{repository}/commits/{rev}/pulls",
            api.trim_end_matches('/')
        ))
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| unavailable(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| unavailable(e.to_string()))?;
    if status != 200 {
        return Err(unavailable(format!("HTTP {status}")));
    }
    let pulls: Value = serde_json::from_str(&text).map_err(|e| unavailable(e.to_string()))?;
    Ok(pulls
        .as_array()
        .and_then(|pulls| pulls.first())
        .and_then(|pull| pull["head"]["ref"].as_str())
        .map(str::to_string))
}

/// `canon remote land [--from-ci] [--branch <records branch>] [--product-rev <commit>]`.
///
/// # Errors
/// The refusals of reading the records, `REMOTE_MERGE_FAILED` (the server unchanged), `REMOTE_PUSH_*`.
pub fn land(
    root: &Path,
    from_ci: bool,
    branch: Option<&str>,
    product_rev: Option<&str>,
) -> Result<RemoteLandReport, CliError> {
    let settings = super::require(root)?;
    let given = product_rev.unwrap_or("HEAD");
    let rev = super::product_rev(root, given).ok_or_else(|| {
        refused(
            "INPUT_INVALID",
            "the value is not a commit of the product repository",
        )
        .reason("INVALID_VALUE")
        .field("/productRev")
    })?;
    let ask = Ask {
        named: super::access::product_default(root),
        from_ci,
        ..Ask::default()
    };
    let access = Access::open(root, settings, Need::Decide, &ask, false)?;
    stay();
    let copy = &access.copy;
    let default = access.default.clone();
    if let Some((commit, trailers)) = land_commit_of(copy, &default, &rev) {
        crate::json_out::mark_unchanged();
        let shape = trailers.land.map_or("empty", LandShape::as_str);
        return Ok(RemoteLandReport {
            id: rev,
            records_branch: None,
            land_commit: commit,
            shape,
            status: "unchanged",
        });
    }
    let merged_branch = match branch {
        Some(branch) => Some(branch.to_string()),
        None if from_ci && !is_import(root, &rev) => pull_request_branch(&rev)?,
        None => None,
    };
    let records_branch =
        merged_branch.filter(|name| *name != default && copy.remote_tip(name).is_some());
    let mut last = Pushed::Behind;
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200));
            copy.fetch(None)
                .map_err(|failure| failure.error(&access.settings.url))?;
            // another job landed the same product commit meanwhile: that land commit is the answer
            if let Some((commit, trailers)) = land_commit_of(copy, &default, &rev) {
                crate::json_out::mark_unchanged();
                return Ok(RemoteLandReport {
                    id: rev,
                    records_branch: None,
                    land_commit: commit,
                    shape: trailers.land.map_or("empty", LandShape::as_str),
                    status: "unchanged",
                });
            }
        }
        let tip = copy.remote_tip(&default).unwrap_or_default();
        let (shape, tree, others): (LandShape, String, Vec<String>) = if is_import(root, &rev) {
            let enabled = enable_rev(copy, &default).ok_or_else(|| {
                refused(
                    "REMOTE_LAYOUT_UNSUPPORTED",
                    "the records default branch has no enable commit",
                )
            })?;
            match import_tree(copy, root, &enabled, &rev, &tip)? {
                Ok(tree) => (LandShape::Import, tree, Vec::new()),
                Err(files) => {
                    return Err(failed(
                        "REMOTE_MERGE_FAILED",
                        format!(
                            "the import of the move's .canon/ changes conflicts in {} file(s): {}",
                            files.len(),
                            files.join(", ")
                        ),
                    ))
                }
            }
        } else if let Some(name) = &records_branch {
            let theirs = copy.remote_tip(name).unwrap_or_default();
            match merge_trees(copy, None, &tip, &theirs)? {
                Ok(tree) => (LandShape::Merge, tree, vec![theirs]),
                Err(files) => return Err(failed("REMOTE_MERGE_FAILED", format!("merging the records branch `{name}` into `{default}` conflicts in {} file(s): {}", files.len(), files.join(", ")))),
            }
        } else {
            (
                LandShape::Empty,
                copy.tree(&tip).unwrap_or_default(),
                Vec::new(),
            )
        };
        let trailers = Trailers {
            product_rev: rev.clone(),
            product_branch: default.clone(),
            op: Op::Land,
            land: Some(shape),
            layout: LAYOUT,
        };
        let mut parents: Vec<&str> = vec![tip.as_str()];
        parents.extend(others.iter().map(String::as_str));
        let commit = commit_tree(
            copy,
            &tree,
            &parents,
            &trailers.message(&format!("canon remote land {}", &rev[..12.min(rev.len())])),
        )?;
        last = push(copy, &commit, &default);
        match last {
            Pushed::Landed => {
                let _ = copy.fetch(None);
                return Ok(RemoteLandReport {
                    id: rev,
                    records_branch: records_branch.filter(|_| shape == LandShape::Merge),
                    land_commit: commit,
                    shape: shape.as_str(),
                    status: "landed",
                });
            }
            Pushed::Behind => {}
            _ => break,
        }
    }
    Err(push_error(&last, &default))
}
