//! The links of a change, kept in `links.json` beside its brief: the pull requests, branches and commits it is worked on in,
//! and the changes that replaced it (`changes link --replaced-by`). A link is keyed by the change and what it names.
//!
//! A replacing change is kept apart from the URLs (`replacedBy`, beside `links`), since what reads `links` reads each as a
//! URL. It says that a change was replaced and nothing more: no verdict moves, and closing the change stays a person's
//! decision ([`crate::change_state`]). The other side, the changes a change replaced, is read from every links file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::{ChangeId, paths};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::change_read::{change_dir, change_ids, read_failed, write_failed};
use crate::cli::change::{ChangeLinkArgs, ChangeUnlinkArgs};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::missing::MissingLink;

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

/// A change that replaced another one, as an agent recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Replacement {
    /// The other change: under `replacedBy` the one that replaced, under `replaces` the one that was replaced.
    pub change: ChangeId,
    /// Why, in the words of whoever recorded it.
    pub reason: String,
    /// Who put it there last, and when.
    pub actor: String,
    pub at: DateTime<Utc>,
}

/// Every replacement on record, by the change that was replaced.
pub(crate) type Replacements = BTreeMap<ChangeId, Vec<Replacement>>;

/// What a links file holds.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Links {
    pub(crate) links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) replaced_by: Vec<Replacement>,
}

/// The `changes link` report: `link` for `--url`, `replacedBy` for `--replaced-by`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<Replacement>,
}

impl Report for LinkReport {}

/// The `changes unlink` report: `url` for `--url`, `replacedBy` for `--replaced-by`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnlinkReport {
    /// The item's id: the change's slug.
    pub id: String,
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<ChangeId>,
}

impl Report for UnlinkReport {}

/// The pull request `--pull-request` names: `<owner>/<name>#<number>`, its URL, or a bare number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestRef {
    /// `<owner>/<name>`; `None` for a bare number.
    pub repository: Option<String>,
    pub number: u64,
}

impl PullRequestRef {
    /// Whether two pull request references name the same pull request (bare numbers match any repository with the same number).
    pub fn matches(&self, other: &Self) -> bool {
        self.number == other.number
            && match (&self.repository, &other.repository) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => true,
            }
    }
}

impl std::fmt::Display for PullRequestRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.repository {
            Some(repository) => write!(f, "{repository}#{}", self.number),
            None => write!(f, "{}", self.number),
        }
    }
}

/// The value parser of `--pull-request`.
///
/// # Errors
/// The sentence that says what the value may be.
pub fn parse_pull_request(text: &str) -> Result<PullRequestRef, String> {
    let odd =
        || "a pull request is `<owner>/<name>#<number>`, its URL, or a bare number".to_string();
    if text.starts_with("https://") || text.starts_with("http://") {
        return pull_request_of(text).ok_or_else(odd);
    }
    let (repository, number) = match text.rsplit_once('#') {
        Some((repository, number)) => {
            let named = repository.split_once('/').is_some_and(|(owner, name)| {
                !owner.is_empty() && !name.is_empty() && !name.contains('/')
            });
            if !named || repository.chars().any(|c| c.is_whitespace() || c == '#') {
                return Err(odd());
            }
            (Some(repository.to_string()), number)
        }
        None => (None, text),
    };
    let number = crate::cli::safe_min1(number).map_err(|_not_a_number| odd())?;
    Ok(PullRequestRef { repository, number })
}

/// The pull request a URL names, with its repository; `None` for any other URL.
fn pull_request_of(url: &str) -> Option<PullRequestRef> {
    let (_, Some(number)) = classify(url)? else {
        return None;
    };
    let path = url.split_once("://")?.1.split(['?', '#']).next()?;
    // The host comes first.
    let mut segments = path.split('/').filter(|s| !s.is_empty()).skip(1);
    let repository = format!("{}/{}", segments.next()?, segments.next()?);
    Some(PullRequestRef {
        repository: Some(repository),
        number,
    })
}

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

/// The links of `change`, empty when it has no links file. An `Err` says why the file that is there does not read.
pub(crate) fn load(repo: &Path, change: &str) -> Result<Links, String> {
    let named = || format!("{}/{change}/{FILE}", paths::CHANGES_DIR);
    let text = match canon_store::eio::read_to_string(file_of(repo, change)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Links::default()),
        Err(e) => return Err(format!("{}: {e}", named())),
    };
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", named()))
}

/// The URLs in the bytes of a links file.
pub(crate) fn urls(bytes: &[u8]) -> serde_json::Result<Vec<String>> {
    serde_json::from_slice::<Links>(bytes)
        .map(|links| links.links.into_iter().map(|link| link.url).collect())
}

fn corrupt(why: String) -> CliError {
    crate::cli_error::refused("RECORD_CORRUPT", why).hint(atip::Hint::text(
        "inspect the file named in the error and restore a well-formed record",
    ))
}

/// A link with the number of the asked pull request that is of another repository, and so is not counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotCounted {
    pub change: String,
    pub url: String,
}

/// The links of a pull request.
#[derive(Debug)]
pub struct Linked {
    /// The changes linked to it now, sorted.
    pub changes: Vec<ChangeId>,
    /// The links with its number that are of another repository.
    pub not_counted: Vec<NotCounted>,
}

/// A link of the asked number, there now or taken off since.
struct Numbered {
    change: String,
    url: String,
    repository: String,
    linked: bool,
}

impl Numbered {
    /// Whether the link is of the asked repository; every one is when none is named.
    fn counts(&self, asked: &PullRequestRef) -> bool {
        asked
            .repository
            .as_ref()
            .is_none_or(|repository| repository.eq_ignore_ascii_case(&self.repository))
    }
}

/// Every link with the number of `asked`, those taken off included. The `missing` ones count as there: only commits that
/// a server keeps since its git host was put back hold them. A bare number that pull requests of more than one repository
/// carry is refused: it does not say which one is meant.
fn numbered(
    repo: &Path,
    asked: &PullRequestRef,
    missing: &[MissingLink],
) -> Result<Vec<Numbered>, CliError> {
    let of_number = |change: &str, url: &str, linked: bool| {
        let found = pull_request_of(url).filter(|found| found.number == asked.number)?;
        Some(Numbered {
            change: change.to_string(),
            url: url.to_string(),
            repository: found.repository?,
            linked,
        })
    };
    let mut found = Vec::new();
    let dir = repo.join(paths::CHANGES_DIR);
    match canon_store::eio::read_dir(dir) {
        Ok(entries) => {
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
                found.extend(
                    links
                        .links
                        .iter()
                        .filter_map(|link| of_number(change.as_str(), &link.url, true)),
                );
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(read_failed(paths::CHANGES_DIR, &e)),
    }
    found.extend(
        crate::write_log::read(repo)?
            .iter()
            .filter(|write| write.kind == crate::write_log::Kind::Unlink)
            .filter_map(|write| of_number(write.change.as_deref()?, &write.target, false)),
    );
    for link in missing {
        let change = link.change.as_str();
        let there = |held: &Numbered| held.linked && held.change == change && held.url == link.url;
        if !found.iter().any(there) {
            found.extend(of_number(change, &link.url, true));
        }
    }
    found.sort_by(|a, b| (&a.change, &a.url).cmp(&(&b.change, &b.url)));
    if asked.repository.is_none() {
        let repositories: BTreeSet<String> = found
            .iter()
            .map(|link| link.repository.to_ascii_lowercase())
            .collect();
        if repositories.len() > 1 {
            let named: Vec<String> = repositories.into_iter().collect();
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "pull request {} is linked in more than one repository: {}",
                    asked.number,
                    named.join(", ")
                ),
            )
            .reason("INVALID_VALUE")
            .field("/pullRequest")
            .hint(atip::Hint::text(
                "name the repository too: --pull-request <owner>/<name>#<number>",
            )));
        }
    }
    Ok(found)
}

/// The changes of `links`, each once and in their order.
fn changes_of<'a>(links: impl Iterator<Item = &'a Numbered>) -> Vec<ChangeId> {
    let slugs: BTreeSet<&str> = links.map(|link| link.change.as_str()).collect();
    slugs
        .into_iter()
        .filter_map(|slug| ChangeId::parse(slug).ok())
        .collect()
}

/// The changes linked to the pull request `asked` now, and the links of its number that are not counted. An `Err` when a
/// links file is there and cannot be read, or a bare number is ambiguous.
pub(crate) fn for_pull_request(
    repo: &Path,
    asked: &PullRequestRef,
    missing: &[MissingLink],
) -> Result<Linked, CliError> {
    let links = numbered(repo, asked, missing)?;
    Ok(Linked {
        changes: changes_of(
            links
                .iter()
                .filter(|link| link.linked && link.counts(asked)),
        ),
        not_counted: links
            .iter()
            .filter(|link| link.linked && !link.counts(asked))
            .map(|link| NotCounted {
                change: link.change.clone(),
                url: link.url.clone(),
            })
            .collect(),
    })
}

/// The changes that were linked to the pull request and are not any more, sorted.
pub(crate) fn unlinked_from(
    repo: &Path,
    asked: &PullRequestRef,
    missing: &[MissingLink],
) -> Result<Vec<ChangeId>, CliError> {
    let links = numbered(repo, asked, missing)?;
    let mut gone = changes_of(
        links
            .iter()
            .filter(|link| !link.linked && link.counts(asked)),
    );
    gone.retain(|change| {
        !links
            .iter()
            .any(|link| link.linked && link.counts(asked) && link.change == change.as_str())
    });
    Ok(gone)
}

/// Every replacement on record. A links file that does not read is left out: its own change says so when it is read.
pub(crate) fn replacements(repo: &Path) -> Result<Replacements, CliError> {
    let mut all = Replacements::new();
    for change in change_ids(repo)? {
        let Ok(links) = load(repo, change.as_str()) else {
            continue;
        };
        if !links.replaced_by.is_empty() {
            all.insert(change, links.replaced_by);
        }
    }
    Ok(all)
}

/// The changes `change` replaced, as `all` records them.
pub(crate) fn replaced_of(all: &Replacements, change: &ChangeId) -> Vec<Replacement> {
    all.iter()
        .flat_map(|(replaced, by)| {
            by.iter()
                .filter(|one| one.change == *change)
                .map(|one| Replacement {
                    change: replaced.clone(),
                    ..one.clone()
                })
        })
        .collect()
}

fn save(repo: &Path, change: &str, links: &Links) -> Result<(), CliError> {
    let file = file_of(repo, change);
    let mut text = serde_json::to_string_pretty(links)
        .map_err(|e| write_failed(FILE, &std::io::Error::other(e)))?;
    text.push('\n');
    canon_store::atomic::write_atomic(&file, text.as_bytes()).map_err(|e| write_failed(FILE, &e))
}

/// What `url` names, `INPUT_INVALID` for a URL that is none of a pull request, a branch or a commit.
fn named(url: &str) -> Result<(LinkKind, Option<u64>), CliError> {
    classify(url).ok_or_else(|| {
        crate::cli_error::refused(
            "INPUT_INVALID",
            format!("`{url}` is not the URL of a pull request, a branch or a commit"),
        )
        .reason("INVALID_VALUE")
        .field("/url")
        .hint(atip::Hint::text(
            "give a URL such as https://github.com/acme/widget/pull/57, …/commit/<sha> or …/tree/<branch>",
        ))
    })
}

/// The check of `changes link --url` before anything is read.
///
/// # Errors
/// As [`named`].
pub fn check_url(url: &str) -> Result<(), CliError> {
    named(url.trim().trim_end_matches('/')).map(|_kind| ())
}

/// The target of a replacement in the log of writes: no URL, so no reader of links takes it for one.
fn replaced_by_target(by: &ChangeId) -> String {
    format!("replacedBy:{by}")
}

/// Whether `from` is `change` or was replaced by it, directly or through others.
fn replaced_through(repo: &Path, from: &ChangeId, change: &ChangeId) -> Result<bool, CliError> {
    let mut seen = BTreeSet::new();
    let mut next = vec![from.clone()];
    while let Some(at) = next.pop() {
        if at == *change {
            return Ok(true);
        }
        if seen.insert(at.clone()) {
            let links = load(repo, at.as_str()).map_err(corrupt)?;
            next.extend(links.replaced_by.into_iter().map(|one| one.change));
        }
    }
    Ok(false)
}

/// That `by` can be recorded as having replaced `change`: it is there, another change, and was not replaced by it.
fn check_replacing(repo: &Path, change: &ChangeId, by: &ChangeId) -> Result<(), CliError> {
    let conflict = |reason, why: String| {
        crate::cli_error::refused("CHANGE_CONFLICT", why)
            .reason(reason)
            .field("/replacedBy")
    };
    if by == change {
        return Err(
            conflict("SELF_REPLACE", format!("`{change}` cannot replace itself"))
                .hint(atip::Hint::text("name the change that replaced it")),
        );
    }
    change_dir(repo, by).map_err(|e| e.field("/replacedBy"))?;
    if replaced_through(repo, by, change)? {
        return Err(conflict(
            "CYCLE",
            format!("`{by}` was replaced by `{change}`, directly or through others, so `{by}` replacing `{change}` would close a circle"),
        )
        .hint(atip::Hint::text(
            "`canon changes get` shows what replaced each change; take the wrong record off with `canon changes unlink <change> --replaced-by <change>`",
        )));
    }
    Ok(())
}

fn link(repo: &Path, args: &ChangeLinkArgs) -> Result<(LinkReport, bool), CliError> {
    let change = &args.change_id;
    change_dir(repo, change)?;
    let actor = args.author.actor.as_deref().unwrap_or_default().trim();
    let report = |link: Option<Link>, replaced_by: Option<Replacement>| LinkReport {
        id: change.as_str().to_string(),
        change: change.as_str().to_string(),
        link,
        replaced_by,
    };
    let (answer, target) = if let Some(by) = &args.target.replaced_by {
        check_replacing(repo, change, by)?;
        let reason = args.reason.as_deref().unwrap_or_default();
        let mut links = load(repo, change.as_str()).map_err(corrupt)?;
        let new = Replacement {
            change: by.clone(),
            reason: reason.to_string(),
            actor: actor.to_string(),
            at: Utc::now(),
        };
        match links.replaced_by.iter_mut().find(|held| held.change == *by) {
            // Said again by the same actor with the same grounds: it stands as it is.
            Some(held) if held.actor == actor && held.reason == reason => {
                return Ok((report(None, Some(held.clone())), false));
            }
            Some(held) => held.clone_from(&new),
            None => links.replaced_by.push(new.clone()),
        }
        save(repo, change.as_str(), &links)?;
        (report(None, Some(new)), replaced_by_target(by))
    } else {
        let url = args.target.url.as_deref().unwrap_or_default();
        let url = url.trim().trim_end_matches('/');
        let (kind, _) = named(url)?;
        let mut links = load(repo, change.as_str()).map_err(corrupt)?;
        let new = Link {
            url: url.to_string(),
            kind,
            actor: actor.to_string(),
            at: Utc::now(),
        };
        match links.links.iter_mut().find(|held| held.url == url) {
            // Added again by the same actor: the link stands as it is.
            Some(held) if held.actor == actor => {
                return Ok((report(Some(held.clone()), None), false));
            }
            Some(held) => held.clone_from(&new),
            None => links.links.push(new.clone()),
        }
        save(repo, change.as_str(), &links)?;
        (report(Some(new), None), url.to_string())
    };
    crate::write_log::record(
        repo,
        crate::write_log::Kind::Link,
        &target,
        Some(change),
        actor,
    )?;
    Ok((answer, true))
}

fn unlink(repo: &Path, args: &ChangeUnlinkArgs) -> Result<(UnlinkReport, bool), CliError> {
    let change = &args.change_id;
    change_dir(repo, change)?;
    let mut links = load(repo, change.as_str()).map_err(corrupt)?;
    let held = links.links.len() + links.replaced_by.len();
    let mut report = UnlinkReport {
        id: change.as_str().to_string(),
        change: change.as_str().to_string(),
        url: None,
        replaced_by: None,
    };
    let target = if let Some(by) = &args.target.replaced_by {
        links.replaced_by.retain(|one| one.change != *by);
        report.replaced_by = Some(by.clone());
        replaced_by_target(by)
    } else {
        let url = args.target.url.as_deref().unwrap_or_default();
        let url = url.trim().trim_end_matches('/');
        links.links.retain(|link| link.url != url);
        report.url = Some(url.to_string());
        url.to_string()
    };
    let changed = links.links.len() + links.replaced_by.len() != held;
    if changed {
        let actor = args.author.actor.as_deref().unwrap_or_default().trim();
        save(repo, change.as_str(), &links)?;
        crate::write_log::record(
            repo,
            crate::write_log::Kind::Unlink,
            &target,
            Some(change),
            actor,
        )?;
    }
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
            } else if let Some(one) = &report.replaced_by {
                println!(
                    "canon changes link: {} {} replaced by {}: {}",
                    report.change,
                    if changed { "is now" } else { "is already" },
                    one.change,
                    one.reason
                );
            } else if let Some(link) = &report.link {
                println!(
                    "canon changes link: {} {} {}",
                    report.change,
                    if changed { "links" } else { "already links" },
                    link.url
                );
            }
            0
        }
        Err(e) => e.emit("canon changes link", args.json),
    }
}

pub(crate) fn run_unlink(args: &ChangeUnlinkArgs) -> u8 {
    let repo = resolve_repo_root(&args.repo);
    match unlink(&repo, args) {
        Ok((report, changed)) => {
            if !changed {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("changes unlink", &report);
            } else if let Some(by) = &report.replaced_by {
                println!(
                    "canon changes unlink: {} {} replaced by {by}",
                    report.change,
                    if changed {
                        "is no longer"
                    } else {
                        "was not recorded as"
                    }
                );
            } else if let Some(url) = &report.url {
                println!(
                    "canon changes unlink: {} {} {url}",
                    report.change,
                    if changed {
                        "no longer links"
                    } else {
                        "did not link"
                    }
                );
            }
            0
        }
        Err(e) => e.emit("canon changes unlink", args.json),
    }
}

#[cfg(test)]
mod tests {
    use super::{LinkKind, classify};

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

    #[test]
    fn a_pull_request_is_a_repository_and_number_a_url_or_a_bare_number() {
        let parsed = |text: &str| {
            super::parse_pull_request(text)
                .ok()
                .map(|asked| asked.to_string())
        };
        assert_eq!(parsed("57").as_deref(), Some("57"));
        assert_eq!(parsed("acme/widget#57").as_deref(), Some("acme/widget#57"));
        assert_eq!(
            parsed("https://github.com/acme/widget/pull/57/files").as_deref(),
            Some("acme/widget#57")
        );
        for odd in [
            "",
            "0",
            "widget#57",
            "acme/widget",
            "a/b/c#57",
            "acme/widget#x",
            "https://github.com/acme/widget/tree/main",
        ] {
            assert_eq!(parsed(odd), None, "{odd}");
        }
    }
}
