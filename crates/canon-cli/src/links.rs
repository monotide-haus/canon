//! The links of a change: the pull requests, branches and commits it is worked on in, kept in `links.json` beside its brief.
//! A link is keyed by the change and the URL.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_model::{paths, ChangeId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::change_read::{change_dir, read_failed, write_failed};
use crate::cli::change::ChangeLinkArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;

/// The file of a change's directory that holds its links.
pub(crate) const FILE: &str = "links.json";

/// What a link's URL names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LinkKind {
    PullRequest,
    Branch,
    Commit,
}

/// One link of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub url: String,
    pub kind: LinkKind,
    /// Who put it there last, and when.
    pub actor: String,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Links {
    links: Vec<Link>,
}

/// The `changes link` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    pub link: Link,
}

impl Report for LinkReport {}

/// The `changes unlink` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    pub url: String,
}

impl Report for UnlinkReport {}

/// What a URL names and, for a pull request, its number: `…/pull/<n>` (also `pulls`, `merge_requests`), `…/commit/<sha>`,
/// `…/tree/<branch>` or `…/src/branch/<branch>`.
fn classify(url: &str) -> Option<(LinkKind, Option<u64>)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let path = rest.split(['?', '#']).next()?;
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    // The host, the owner and the repository come first.
    let after = segments.get(3..)?;
    let value = *after.get(1)?;
    match *segments.get(3)? {
        "pull" | "pulls" | "merge_requests" => {
            let number = value.parse().ok().filter(|n| *n > 0)?;
            Some((LinkKind::PullRequest, Some(number)))
        }
        "-" => match (value, after.get(2)) {
            ("merge_requests", Some(number)) => Some((
                LinkKind::PullRequest,
                Some(number.parse().ok().filter(|n| *n > 0)?),
            )),
            _ => None,
        },
        "commit" | "commits" => ((7..=64).contains(&value.len())
            && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some((LinkKind::Commit, None)),
        "tree" => Some((LinkKind::Branch, None)),
        "src" if value == "branch" && after.len() > 2 => Some((LinkKind::Branch, None)),
        _ => None,
    }
}

fn file_of(repo: &Path, change: &str) -> PathBuf {
    repo.join(paths::CHANGES_DIR).join(change).join(FILE)
}

/// The links of `change`; `None` when it has no links file. An `Err` says why the file that is there does not read.
pub(crate) fn load(repo: &Path, change: &str) -> Result<Option<Vec<Link>>, String> {
    let named = || format!("{}/{change}/{FILE}", paths::CHANGES_DIR);
    let text = match canon_store::eio::read_to_string(&file_of(repo, change)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", named())),
    };
    serde_json::from_str::<Links>(&text)
        .map(|links| Some(links.links))
        .map_err(|e| format!("{}: {e}", named()))
}

fn corrupt(why: String) -> CliError {
    crate::cli_error::refused("RECORD_CORRUPT", why).hint(atip::Hint::text(
        "inspect the file named in the error and restore a well-formed record",
    ))
}

fn has_pull_request(links: &[Link], number: u64) -> bool {
    links
        .iter()
        .any(|link| classify(&link.url).is_some_and(|(_, n)| n == Some(number)))
}

/// The changes linked to the pull request `pull_request` now, sorted. An `Err` when a links file is there and cannot be read.
pub fn for_pull_request(repo: &Path, pull_request: u64) -> Result<Vec<ChangeId>, CliError> {
    let dir = repo.join(paths::CHANGES_DIR);
    let entries = match canon_store::eio::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read_failed(paths::CHANGES_DIR, &e)),
    };
    let mut linked = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|e| read_failed(paths::CHANGES_DIR, &e))?;
        let Some(change) = entry
            .file_name()
            .to_str()
            .and_then(|name| ChangeId::parse(name).ok())
        else {
            continue;
        };
        let links = load(repo, change.as_str()).map_err(corrupt)?;
        if links.is_some_and(|links| has_pull_request(&links, pull_request)) {
            linked.insert(change.as_str().to_string());
        }
    }
    Ok(linked
        .iter()
        .filter_map(|change| ChangeId::parse(change).ok())
        .collect())
}

/// The changes that were linked to the pull request and are not any more, sorted.
pub fn unlinked_from(repo: &Path, pull_request: u64) -> Result<Vec<ChangeId>, CliError> {
    let linked = for_pull_request(repo, pull_request)?;
    let gone: BTreeSet<String> = crate::write_log::read(repo)?
        .into_iter()
        .filter(|write| {
            write.kind == crate::write_log::Kind::Unlink
                && classify(&write.target).is_some_and(|(_, n)| n == Some(pull_request))
        })
        .filter_map(|write| write.change)
        .collect();
    Ok(gone
        .iter()
        .filter_map(|change| ChangeId::parse(change).ok())
        .filter(|change| !linked.contains(change))
        .collect())
}

fn save(repo: &Path, change: &str, links: Vec<Link>) -> Result<(), CliError> {
    let file = file_of(repo, change);
    let mut text = serde_json::to_string_pretty(&Links { links })
        .map_err(|e| write_failed(FILE, &std::io::Error::other(e)))?;
    text.push('\n');
    canon_store::atomic::write_atomic(&file, text.as_bytes()).map_err(|e| write_failed(FILE, &e))
}

fn link(repo: &Path, args: &ChangeLinkArgs) -> Result<(LinkReport, bool), CliError> {
    let change = &args.change_id;
    change_dir(repo, change)?;
    let url = args.url.trim().trim_end_matches('/');
    let Some((kind, _)) = classify(url) else {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!("`{url}` is not the URL of a pull request, a branch or a commit"),
        )
        .reason("INVALID_VALUE")
        .field("/url")
        .hint(atip::Hint::text(
            "give a URL such as https://github.com/acme/widget/pull/57, …/commit/<sha> or …/tree/<branch>",
        )));
    };
    let actor = args.author.actor.as_deref().unwrap_or_default().trim();
    let mut links = load(repo, change.as_str())
        .map_err(corrupt)?
        .unwrap_or_default();
    let report = |link: &Link| LinkReport {
        id: change.as_str().to_string(),
        change: change.as_str().to_string(),
        link: link.clone(),
    };
    let link = Link {
        url: url.to_string(),
        kind,
        actor: actor.to_string(),
        at: Utc::now(),
    };
    let answer = match links.iter_mut().find(|held| held.url == url) {
        // Added again by the same actor: the link stands as it is.
        Some(held) if held.actor == actor => return Ok((report(held), false)),
        Some(held) => {
            *held = link;
            report(held)
        }
        None => {
            let answer = report(&link);
            links.push(link);
            answer
        }
    };
    save(repo, change.as_str(), links)?;
    crate::write_log::record(repo, crate::write_log::Kind::Link, url, Some(change), actor)?;
    Ok((answer, true))
}

fn unlink(repo: &Path, args: &ChangeLinkArgs) -> Result<(UnlinkReport, bool), CliError> {
    let change = &args.change_id;
    change_dir(repo, change)?;
    let url = args.url.trim().trim_end_matches('/');
    let mut links = load(repo, change.as_str())
        .map_err(corrupt)?
        .unwrap_or_default();
    let held = links.len();
    links.retain(|link| link.url != url);
    let changed = links.len() != held;
    if changed {
        let actor = args.author.actor.as_deref().unwrap_or_default().trim();
        save(repo, change.as_str(), links)?;
        crate::write_log::record(
            repo,
            crate::write_log::Kind::Unlink,
            url,
            Some(change),
            actor,
        )?;
    }
    let report = UnlinkReport {
        id: change.as_str().to_string(),
        change: change.as_str().to_string(),
        url: url.to_string(),
    };
    Ok((report, changed))
}

pub(crate) fn run_link(args: &ChangeLinkArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match link(&repo, args) {
        Ok((report, changed)) => {
            if !changed {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("changes link", &report);
            } else {
                println!(
                    "canon changes link: {} {} {}",
                    report.change,
                    if changed { "links" } else { "already links" },
                    report.link.url
                );
            }
            0
        }
        Err(e) => e.emit("canon changes link", args.json),
    }
}

pub(crate) fn run_unlink(args: &ChangeLinkArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match unlink(&repo, args) {
        Ok((report, changed)) => {
            if !changed {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("changes unlink", &report);
            } else {
                println!(
                    "canon changes unlink: {} {} {}",
                    report.change,
                    if changed {
                        "no longer links"
                    } else {
                        "did not link"
                    },
                    report.url
                );
            }
            0
        }
        Err(e) => e.emit("canon changes unlink", args.json),
    }
}

#[cfg(test)]
mod tests {
    use super::{classify, LinkKind};

    #[test]
    fn a_url_is_a_pull_request_a_commit_a_branch_or_nothing() {
        let kind = |url| classify(url);
        assert_eq!(
            kind("https://github.com/acme/widget/pull/57/files"),
            Some((LinkKind::PullRequest, Some(57)))
        );
        assert_eq!(
            kind("https://git.example.com/acme/widget/pulls/3"),
            Some((LinkKind::PullRequest, Some(3)))
        );
        assert_eq!(
            kind("https://github.com/acme/widget/commit/4f2a91c0"),
            Some((LinkKind::Commit, None))
        );
        assert_eq!(
            kind("https://github.com/acme/widget/tree/feat/login"),
            Some((LinkKind::Branch, None))
        );
        assert_eq!(kind("https://github.com/acme/widget"), None);
        assert_eq!(kind("https://github.com/acme/widget/pull/next"), None);
        assert_eq!(kind("ssh://github.com/acme/widget/pull/57"), None);
    }
}
