//! What a host is asked and told with git: the push, the branches, the refs and the tags of what was left behind.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use canon_model::paths;
use chrono::{SecondsFormat, Utc};
use serde_json::Value;

use super::trouble::Trouble;
use super::{ASIDE, ASK, BRANCH, CALL, CONFIRMED, HELD_BY_ONE, PINS_BRANCH, REPLACED};
use crate::code::{ask, Failed, Remote};
use crate::git::Git;
use crate::import::{check, records_elsewhere};
use crate::run::{StoreError, RECORDS_REF};
use crate::store::{entries, history, record_places, CANON_YAML, REVISION};

// ── git ──

/// How a push ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pushed {
    Taken,
    /// The host holds another commit than the push expected.
    Moved,
    /// The host said no.
    Refused(String),
    /// Nobody said what became of it.
    Silent(String),
}

/// What git's own words about a push that failed mean. Words this does not know count as [`Pushed::Silent`]: the server then
/// asks, and says less.
pub(crate) fn judge(said: &str) -> Pushed {
    let any = |said: &str, words: &[&str]| words.iter().any(|word| said.contains(word));
    // what the host's own programs print has a prefix, and it is no proof of a refusal
    let refuses = |line: &str| {
        !line.starts_with("remote:")
            && any(
                line,
                &["[remote rejected]", "[rejected]", "does not support"],
            )
    };
    if any(
        said,
        &[
            "stale info",
            "non-fast-forward",
            "fetch first",
            "cannot lock ref",
            "incorrect old value",
            "reference already exists",
        ],
    ) {
        Pushed::Moved
    } else if said.lines().any(refuses) {
        Pushed::Refused(said.to_string())
    } else {
        Pushed::Silent(said.to_string())
    }
}

/// One branch of the host and the commit it gets, where it now is at `old` (empty: there is no such branch).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Move<'a> {
    branch: &'static str,
    commit: &'a str,
    old: &'a str,
}

impl<'a> Move<'a> {
    pub(crate) fn records(commit: &'a str, old: &'a str) -> Move<'a> {
        Move {
            branch: BRANCH,
            commit,
            old,
        }
    }
}

/// Make all of `moves` on the host, or none.
pub(crate) fn push(folder: &Path, remote: &Remote, moves: &[Move<'_>], limit: Duration) -> Pushed {
    let mut args: Vec<String> = ["push", "-q", "--atomic"].map(str::to_string).into();
    args.extend(
        moves
            .iter()
            .map(|to| format!("--force-with-lease={}:{}", to.branch, to.old)),
    );
    args.push(remote.url.clone());
    args.extend(
        moves
            .iter()
            .map(|to| format!("{}:{}", to.commit, to.branch)),
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match ask(folder, remote, &args, limit) {
        Ok(_) => Pushed::Taken,
        Err(Failed::Absent(_)) => Pushed::Silent("no answer".to_string()),
        Err(Failed::Unreachable(said)) => judge(&said),
    }
}

/// Where the host's branches are, `None` for one it does not have.
#[derive(Debug, Default)]
pub(crate) struct Tips {
    pub(crate) records: Option<String>,
    pub(crate) pins: Option<String>,
}

pub(crate) fn host_tips(folder: &Path, remote: &Remote) -> Result<Tips, Trouble> {
    let args = ["ls-remote", &remote.url, BRANCH, PINS_BRANCH];
    let answer = ask(folder, remote, &args, ASK)?;
    let mut tips = Tips::default();
    for line in answer.lines() {
        match line.split_once('\t') {
            Some((commit, BRANCH)) => tips.records = Some(commit.to_string()),
            Some((commit, PINS_BRANCH)) => tips.pins = Some(commit.to_string()),
            _ => {}
        }
    }
    Ok(tips)
}

/// A folder that cannot be read does not say whether a call was written before.
pub(crate) fn not_known(failure: StoreError) -> StoreError {
    match failure {
        StoreError::Unavailable(why) => StoreError::Unconfirmed(why),
        other => other,
    }
}

/// Why a call is not run: nobody knows whether it was written when it may be one of the writes that lie aside. Without a key
/// it may be, and so it may when they cannot be read.
pub(crate) fn refusal(folder: &Path, call: &str, why: String) -> StoreError {
    let lies_aside = || -> Result<bool, StoreError> {
        if object(folder, ASIDE)?.is_none() {
            return Ok(false);
        }
        let format = format!("--format=%(trailers:key={CALL},valueonly,separator=%x2C)");
        let range = format!("{RECORDS_REF}..{ASIDE}");
        let calls = Git::new(folder, ["log", &format, &range, "--"]).text()?;
        Ok(call.is_empty() || calls.lines().any(|held| held == call))
    };
    if lies_aside().unwrap_or(true) {
        StoreError::Unconfirmed(why)
    } else {
        StoreError::Host(why)
    }
}

/// Whether the history that ends in `end` has `commit`.
pub(crate) fn is_in(folder: &Path, commit: &str, end: &str) -> Result<bool, StoreError> {
    let args = ["merge-base", "--is-ancestor", commit, end];
    Ok(Git::new(folder, args).answer()?.is_some())
}

/// The object `name` stands for, `None` when there is no such ref.
pub(crate) fn object(folder: &Path, name: &str) -> Result<Option<String>, StoreError> {
    Ok(Git::new(folder, ["rev-parse", "--verify", "-q", name]).answer()?)
}

pub(crate) fn forget(folder: &Path, name: &str) -> Result<(), StoreError> {
    history(folder, &["update-ref", "-d", name]).run()?;
    Ok(())
}

/// The refs of the folder below `prefixes`, each as `<ref> <object>`.
pub(crate) fn refs(folder: &Path, prefixes: &[&str]) -> Result<BTreeSet<String>, StoreError> {
    let mut args = vec!["for-each-ref", "--format=%(refname) %(objectname)"];
    args.extend(prefixes);
    Ok(Git::new(folder, args)
        .text()?
        .lines()
        .map(str::to_string)
        .collect())
}

/// The commits the chain that ends in `end` holds.
pub(crate) fn held_by(folder: &Path, end: &str) -> Result<BTreeSet<String>, StoreError> {
    let args = ["log", "--first-parent", "--format=%P", end, "--"];
    Ok(Git::new(folder, args)
        .text()?
        .lines()
        .flat_map(|parents| parents.split(' ').skip(1))
        .map(str::to_string)
        .collect())
}

/// Commits the host does not hold yet, in a chain on top of the one it has.
#[derive(Debug)]
pub(crate) struct Pins {
    /// The chain's end on the host, empty when it has none.
    pub(crate) old: String,
    pub(crate) end: String,
    pub(crate) held: BTreeSet<String>,
}

impl Pins {
    pub(crate) fn to_move(&self) -> Move<'_> {
        Move {
            branch: PINS_BRANCH,
            commit: &self.end,
            old: &self.old,
        }
    }
}

/// Add `new` to the chain that ends in `old`, empty for none: its new end, which no ref names yet.
pub(crate) fn chain(folder: &Path, old: &str, new: &[&String]) -> Result<String, StoreError> {
    let tree = history(folder, &["hash-object", "-t", "tree", "-w", "--stdin"]).text()?;
    let by = format!(
        "canon-server <token@canon.invalid> {} +0000",
        Utc::now().timestamp()
    );
    let link = |parents: String| -> Result<String, StoreError> {
        let text = format!(
            "tree {tree}\n{parents}author {by}\ncommitter {by}\n\ncode commits the records name\n"
        );
        let write = ["hash-object", "-t", "commit", "-w", "--stdin"];
        Ok(history(folder, &write).stdin(text).text()?)
    };
    // the first commit holds nothing, so that no first parent leads into the product's history
    let mut end = if old.is_empty() {
        link(String::new())?
    } else {
        old.to_string()
    };
    for some in new.chunks(HELD_BY_ONE) {
        let held: String = some.iter().map(|sha| format!("parent {sha}\n")).collect();
        end = link(format!("parent {end}\n{held}"))?;
    }
    Ok(end)
}

/// The trailer `key` of the commit `commit`, empty when it has none.
fn trailer(folder: &Path, commit: &str, key: &str) -> Result<String, StoreError> {
    let format = format!("--format=%(trailers:key={key},valueonly,separator=%x2C)");
    Ok(Git::new(folder, ["log", "-1", &format, commit, "--"]).text()?)
}

/// Refuse a state of the records that is none, or that is not one of this repository.
pub(crate) fn vet(folder: &Path, local: &str, theirs: &str) -> Result<(), Trouble> {
    let base = Git::new(folder, ["merge-base", local, theirs]).answer()?;
    let related = match base {
        Some(base) => !trailer(folder, &base, REVISION)?.is_empty(),
        None => false,
    };
    if !related {
        return Err(Trouble::Odd(format!(
            "commit {theirs} shares no commit of the records with the server's; look at the address in the settings"
        )));
    }
    whole(folder, theirs)
}

/// Refuse a commit that does not hold records as a server keeps them.
pub(crate) fn whole(folder: &Path, commit: &str) -> Result<(), Trouble> {
    let odd = |why: String| Trouble::Odd(format!("commit {commit}: {why}"));
    let files = entries(folder, commit, &[])?;
    let there = |found: bool, what: &str| {
        if found {
            Ok(())
        } else {
            Err(odd(format!("it has no {what}")))
        }
    };
    there(files.iter().any(|file| file.path == CANON_YAML), CANON_YAML)?;
    there(
        files.iter().any(|file| file.path.starts_with(".canon/")),
        ".canon/",
    )?;
    check(&files).map_err(|why| odd(why.to_string()))?;
    let settings = Git::new(folder, ["show", &format!("{commit}:{CANON_YAML}")]).text()?;
    if records_elsewhere(&settings).map_err(|why| odd(why.to_string()))? {
        return Err(odd("its canon.yaml points to a server".to_string()));
    }
    // a commit pushed by hand brings no settings in that a write may not
    let profile = match files.iter().find(|file| file.path == paths::PROJECT_FILE) {
        Some(file) => Some(Git::new(folder, ["cat-file", "blob", &file.blob]).text()?),
        None => None,
    };
    record_places(&settings, profile.as_deref()).map_err(|why| odd(why.to_string()))?;
    Ok(())
}

/// Tag `commit` as `name` with `facts`.
pub(crate) fn tag(
    folder: &Path,
    name: &str,
    commit: &str,
    facts: &Value,
) -> Result<(), StoreError> {
    let text = format!(
        "object {commit}\ntype commit\ntag {}\ntagger canon-server <token@canon.invalid> {} +0000\n\n{facts}\n",
        name.trim_start_matches("refs/canon/"),
        Utc::now().timestamp()
    );
    let made = history(folder, &["mktag"]).stdin(text).text()?;
    history(folder, &["update-ref", name, &made]).run()?;
    Ok(())
}

/// The facts of every tag below `prefix`, by the commit it is about.
pub(crate) fn tags(folder: &Path, prefix: &str) -> Result<Vec<(String, Value)>, StoreError> {
    let listed = Git::new(
        folder,
        [
            "for-each-ref",
            "--format=%(refname) %(contents:subject)",
            prefix,
        ],
    )
    .text()?;
    Ok(listed
        .lines()
        .filter_map(|line| {
            let (name, facts) = line.split_once(' ')?;
            let facts = serde_json::from_str(facts).ok()?;
            Some((name.strip_prefix(prefix)?.to_string(), facts))
        })
        .collect())
}

/// What a move of the host left behind and nobody has confirmed.
pub(crate) fn unconfirmed(folder: &Path) -> Result<Vec<(String, Value)>, StoreError> {
    let mut left = tags(folder, REPLACED)?;
    if !left.is_empty() {
        let confirmed = tags(folder, CONFIRMED)?;
        left.retain(|(commit, _)| !confirmed.iter().any(|(held, _)| held == commit));
    }
    Ok(left)
}

/// Forget each confirmation the host still has of an earlier time the same commit was left behind.
pub(crate) fn outdated(folder: &Path) -> Result<(), StoreError> {
    let confirmed = tags(folder, CONFIRMED)?;
    for (kept, facts) in tags(folder, REPLACED)? {
        let earlier = |held: &Value| held["at"].as_str() < facts["at"].as_str();
        if confirmed
            .iter()
            .any(|(commit, held)| *commit == kept && earlier(held))
        {
            forget(folder, &format!("{CONFIRMED}{kept}"))?;
        }
    }
    Ok(())
}

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
