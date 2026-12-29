//! The value beside each work of `works list` that is another one once `works get` shows something else of the work
//! (`docs/design/040-server.md`, "Answers that are kept"), so that whoever keeps a board reads again only the works whose value
//! moved. It is computed for each list and kept nowhere. Two values are compared for being the same; which came first they do
//! not say.
//!
//! What a caller may not read is not in his answer and not in his value either. The last call of a holder is left out, since it
//! moves by itself; that he is silent is in it. The commit that merged a branch is not looked for: the ends of the branches stand
//! for it, so the value of a work that names a branch moves with every commit of the default one.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::Path;

use canon_store::code_commit;
use canon_store::git::GitCall;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use super::find::Found;
use super::place::Place;
use super::report::{AlreadyDone, Draft, Given, WorkLine};
use super::{get, notices, view};
use crate::cli_error::CliError;
use crate::roadmap::membership::Membership;

/// How many hexadecimal digits a value has.
const DIGITS: usize = 16;

/// Everything `works get` computes its answer from. What follows from the events alone is not named beside them.
#[derive(Serialize)]
struct Shown<'a> {
    /// Another canon may show the same work in another way.
    canon: &'static str,
    /// An event is never changed: its id says all of it, once it was read.
    events: Vec<(String, &'static str)>,
    /// Who holds it, by which hold, since when and whether he is silent.
    holder: Option<(&'a str, &'a str, u32, &'a str, bool)>,
    hold_ended: Option<String>,
    given: &'a Given,
    current: bool,
    draft: Option<Draft>,
    membership: &'a Membership,
    already_done: Option<&'a AlreadyDone>,
    unanswered: Vec<String>,
    not_looked_at: Vec<String>,
    /// The ends of the branches it names and of the default one.
    branches: Vec<Option<&'a str>>,
}

/// The values of the works of one run.
pub(crate) struct Versions<'p> {
    place: &'p Place,
    /// The commits of the refs a branch can have, by their full names.
    ends: OnceCell<HashMap<String, String>>,
}

fn ends(repo: &Path) -> HashMap<String, String> {
    let args = [
        "for-each-ref",
        "--format=%(objectname) %(refname)",
        "refs/remotes/origin",
        "refs/heads",
    ];
    // a folder without git has no branch, and `works get` names no commit there either
    let refs = GitCall::new(repo).args(args).run();
    refs.map_or_default(|refs| {
        let refs = refs.stdout_trimmed();
        let refs = refs.lines().filter_map(|line| line.split_once(' '));
        refs.map(|(commit, name)| (name.to_string(), commit.to_string()))
            .collect()
    })
}

impl<'p> Versions<'p> {
    pub(crate) fn new(place: &'p Place) -> Versions<'p> {
        Versions {
            place,
            ends: OnceCell::new(),
        }
    }

    fn branches(&self, found: &Found) -> Vec<Option<&str>> {
        if found.work.branches().is_empty() {
            return Vec::new();
        }
        let ends = self.ends.get_or_init(|| ends(&self.place.repo));
        let end = |name: String| ends.get(&name).map(String::as_str);
        let mut all = match code_commit::named() {
            Some(commit) => vec![Some(commit)],
            None => ["remotes/origin/HEAD", "heads/main", "heads/master"]
                .map(|name| end(format!("refs/{name}")))
                .to_vec(),
        };
        for branch in found.work.branches() {
            all.extend([
                end(format!("refs/remotes/origin/{branch}")),
                end(format!("refs/heads/{branch}")),
            ]);
        }
        all
    }

    /// The value of `found`, of which `line`, `given`, `membership` and `already_done` say what they do in the list.
    pub(crate) fn of(
        &self,
        found: &Found,
        line: &WorkLine,
        given: &Given,
        membership: &Membership,
        already_done: Option<&AlreadyDone>,
    ) -> Result<String, CliError> {
        let place = self.place;
        let events = found.work.events.iter();
        let holder = line.holder.as_ref();
        let (draft, not_looked_at) = if found.hidden {
            (None, Vec::new())
        } else {
            (
                view::last_draft(place, found)?.map(|(draft, _)| draft),
                notices::not_looked_at(place, found)?,
            )
        };
        let shown = Shown {
            canon: env!("CARGO_PKG_VERSION"),
            events: events
                .map(|event| (event.event_id.to_string(), event.content.name()))
                .collect(),
            holder: holder.map(|holder| {
                (
                    holder.actor.as_str(),
                    holder.session.as_str(),
                    holder.number,
                    holder.since.as_str(),
                    holder.silent,
                )
            }),
            hold_ended: view::hold_ended(place, found)?,
            given,
            current: line.current,
            draft,
            membership,
            already_done,
            unanswered: get::unanswered(place, found)?,
            not_looked_at,
            branches: self.branches(found),
        };
        let shown = serde_json::to_vec(&shown).expect("texts and numbers are written as JSON");
        let mut value = format!("{:x}", Sha256::digest(&shown));
        value.truncate(DIGITS);
        Ok(value)
    }
}
