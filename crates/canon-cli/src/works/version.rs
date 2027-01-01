//! The value beside each work of `works list` that is another one once `works get` shows something else of the work
//! (`docs/design/040-server.md`, "Answers that are kept"), so that whoever keeps a board reads again only the works whose value
//! moved. It is computed for each list and kept nowhere. Two values are compared for being the same; which came first they do
//! not say.
//!
//! What a caller may not read is not in his answer and not in his value either. The last call of a holder is left out, since it
//! moves by itself; that he is silent is in it. The commit that merged a branch is not looked for: the ends of the branches stand
//! for it, so the value of a work that names a branch moves with every commit of the default one.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use canon_store::code_commit;
use canon_store::git::GitCall;
use rusqlite::params;
use serde::Serialize;

use super::db::DbError;
use super::find::Found;
use super::place::Place;
use super::report::{AlreadyDone, Given, ReconcileHint, WorkLine};
use super::view::SavedDraft;
use super::{get, notices, view};
use crate::cli_error::CliError;
use crate::roadmap::membership::Membership;

/// Raised with every change of what `works get` shows of a work whose events, holder and items stay as they are. The version of
/// canon is no part of a value: each release would have every board read every work again.
const SHOWN_AS: u32 = 2;
/// How many hexadecimal digits a value has.
const DIGITS: usize = 16;

/// Everything `works get` computes its answer from. What follows from the events alone is not named beside them.
#[derive(Serialize)]
struct Shown<'a> {
    shown_as: u32,
    /// An event is never changed: its id says all of it, once it was read. The draft a work came with is in one.
    events: Vec<(String, &'static str)>,
    /// Who holds it, by which hold, since when and whether he is silent.
    holder: Option<(&'a str, &'a str, u32, &'a str, bool)>,
    hold_ended: Option<String>,
    given: &'a Given,
    current: bool,
    /// The digest of the last draft that was saved here.
    draft: Option<&'a str>,
    membership: &'a Membership,
    already_done: Option<&'a AlreadyDone>,
    reconcile_hint: &'a [ReconcileHint],
    unanswered: Vec<String>,
    not_looked_at: Vec<String>,
    /// Sorted `kind=item_event/` filenames when the list hashed them without reading the files.
    item_event_files: &'a [String],
    /// The ends of the branches it names and of the default one.
    branches: Vec<Option<&'a str>>,
}

/// The values of the works of one run.
pub(crate) struct Versions<'p> {
    place: &'p Place,
    /// The commits of the refs a branch can have, by their full names.
    ends: OnceCell<HashMap<String, String>>,
    /// The open works that share an item with another open one.
    sharing: HashSet<i64>,
    /// Non-withdrawn works with at least one target in `place.here`.
    with_targets: HashSet<i64>,
    /// When `Some`, `works list` hashes these `kind=item_event/` filenames without reading the files.
    item_event_files: Option<Vec<String>>,
}

fn digest(bytes: &[u8]) -> String {
    let mut value = canon_model::sha256_hex(bytes);
    value.truncate(DIGITS);
    value
}

fn sharing(place: &Place) -> Result<HashSet<i64>, DbError> {
    let mut sharing = place.db.conn().prepare_cached(
        "SELECT mine.work FROM target AS mine JOIN work ON work.key = mine.work JOIN repository ON repository.id = work.repository
         WHERE repository.name = ?1 AND work.state = 'open' AND EXISTS (
           SELECT 1 FROM target AS theirs JOIN work AS other ON other.key = theirs.work
           WHERE theirs.repository = mine.repository AND theirs.item = mine.item AND theirs.work <> mine.work AND other.state = 'open')",
    )?;
    let sharing = sharing.query_map(params![place.here], |row| row.get(0))?;
    Ok(sharing.collect::<Result<_, _>>()?)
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

fn list_targets(place: &Place) -> Result<(HashSet<i64>, Vec<String>), DbError> {
    let mut stmt = place.db.conn().prepare_cached(
        "SELECT target.work, target.item FROM target JOIN work ON work.key = target.work \
         WHERE target.repository = ?1 AND work.state <> 'withdrawn'",
    )?;
    let mut with_targets = HashSet::new();
    let mut items = HashSet::new();
    for row in stmt.query_map(params![place.here], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })? {
        let (work, item) = row?;
        with_targets.insert(work);
        items.insert(item);
    }
    Ok((with_targets, items.into_iter().collect()))
}

impl<'p> Versions<'p> {
    pub(crate) fn new(place: &'p Place) -> Result<Versions<'p>, DbError> {
        let (with_targets, targets) = list_targets(place)?;
        let item_event_files = notices::list_item_event_files(place, &targets);
        Ok(Versions {
            place,
            ends: OnceCell::new(),
            sharing: sharing(place)?,
            with_targets,
            item_event_files,
        })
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

    /// The value of `found`, whose last draft saved here is `saved`; `line`, `given`, `membership`, `already_done` and
    /// `reconcile_hint` say of it what they do in the list.
    pub(crate) fn of(
        &self,
        found: &Found,
        line: &WorkLine,
        given: &Given,
        membership: &Membership,
        already_done: Option<&AlreadyDone>,
        saved: Option<&SavedDraft>,
        reconcile_hint: &[ReconcileHint],
    ) -> Result<String, CliError> {
        let place = self.place;
        let events = found.work.events.iter();
        let holder = line.holder.as_ref();
        let (not_looked_at, item_event_files) =
            if found.hidden || !self.with_targets.contains(&found.key) {
                (Vec::new(), &[][..])
            } else if let Some(files) = &self.item_event_files {
                (Vec::new(), files.as_slice())
            } else {
                (notices::not_looked_at(place, found)?, &[][..])
            };
        let unanswered = if self.sharing.contains(&found.key) {
            get::unanswered(place, found)?
        } else {
            Vec::new()
        };
        // while somebody holds it no hold has ended
        let hold_ended = match holder {
            Some(_) => None,
            None => view::hold_ended(place, found)?,
        };
        let shown = Shown {
            shown_as: SHOWN_AS,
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
            hold_ended,
            given,
            current: line.current,
            draft: saved.map(|draft| draft.digest.as_str()),
            membership,
            already_done,
            reconcile_hint,
            unanswered,
            not_looked_at,
            item_event_files,
            branches: self.branches(found),
        };
        let shown = serde_json::to_vec(&shown).expect("texts and numbers are written as JSON");
        Ok(digest(&shown))
    }
}
