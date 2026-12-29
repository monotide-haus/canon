//! Whether an open work that nobody holds is done already (`docs/design/020-plan-graph.md`, "Holding and handing over"): for each
//! of its items, other works delivered since it was opened each row it owes, or the item was built since, which answers for
//! text, and for code and tests when shipped scenarios built it. It is computed from the records each time, nothing is stored, and canon closes nothing: whoever
//! it is meant for withdraws the work or claims it.
//!
//! What a work said it does another part than, with `separately`, `rest` or `split`, counts for neither, and so does the work it
//! reopens.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use canon_model::work_event::{AnswerKind, Deliverable, WorkKind, WorkOpening, WorkState};
use canon_model::WorkContent;
use chrono::{DateTime, Utc};
use rusqlite::params;

use super::compare::ItemRef;
use super::db::DbError;
use super::find::Found;
use super::item_state::{Ground, States};
use super::items::SCENARIOS;
use super::note;
use super::notices;
use super::open::{is_row_done, same_version};
use super::place::Place;
use super::report::{AlreadyDone, Holder};
use super::view;
use crate::cli_error::CliError;
use crate::items::{scenarios, Fate, Lines};

/// The deliverables that building an item delivers.
const BUILT: [Deliverable; 3] = [Deliverable::Text, Deliverable::Code, Deliverable::Tests];

/// An item a work is about, under the name it has now.
struct Target {
    item: ItemRef,
    /// Every id it has had, the one it has first; of another repository the one the work names.
    names: Vec<String>,
}

/// What can be said of building a target.
enum Look {
    /// It is an item of this repository: whether it was built can be asked.
    Seen,
    /// It became other items or is dropped, or is no item at all, as a directive: it is not built.
    NotBuilt,
    /// Nobody could look at it.
    Unseen,
}

/// What other works delivered for one target since the work was opened.
#[derive(Default)]
struct Delivered {
    rows: BTreeSet<String>,
    by: Vec<(String, String)>,
    /// One of them is a building, documentation or fix that delivered code or text.
    builds: bool,
    /// A build or a fix delivered code.
    coded: bool,
}

/// The one question, asked of the works of one run. What it takes to answer is read once, and only when a work asks.
pub(crate) struct Leftovers<'p> {
    place: &'p Place,
    below: OnceCell<HashMap<String, Vec<String>>>,
    states: OnceCell<States>,
    /// The ids of the items of this repository.
    ids: OnceCell<HashSet<&'p str>>,
    /// The items whose works were looked at, as a note spells them.
    looked_at: RefCell<BTreeSet<String>>,
    /// Whether works and evidence that no item names were looked at.
    all_works: Cell<bool>,
}

/// Whether nobody is at the work: nobody holds it, or its holder is silent, so that anybody may claim it.
fn is_free(holder: Option<&Holder>) -> bool {
    holder.is_none_or(|holder| holder.silent)
}

fn time(text: Option<String>) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(&text?).ok()?;
    Some(at.to_utc())
}

/// The works that count for nothing for one work.
struct Apart<'f> {
    /// Those it said it does something else than, each by its repository and id.
    other: BTreeSet<(&'f str, &'f str)>,
    /// The one it reopens, which it names by its id alone.
    reopened: Option<&'f str>,
}

impl<'f> Apart<'f> {
    fn of(found: &'f Found) -> Apart<'f> {
        let other = found.work.events.iter().filter_map(|event| {
            let WorkContent::Answer(answer) = &event.content else {
                return None;
            };
            if !matches!(
                answer.answer,
                AnswerKind::Separately | AnswerKind::Rest | AnswerKind::Split
            ) {
                return None;
            }
            let id = answer.other.as_str();
            // the reference names the repository of a work of another one, before its id
            let of = answer.reference.strip_suffix(id);
            let of = of.and_then(|of| of.strip_suffix(':'));
            Some((of.unwrap_or(&found.repository), id))
        });
        let opening = found.work.opening().map(|(_, opening)| opening);
        let reopened = opening.and_then(|opening| opening.reopens.as_ref());
        Apart {
            other: other.collect(),
            reopened: reopened.map(|reopening| reopening.result.as_str()),
        }
    }

    fn holds(&self, repository: &str, id: &str) -> bool {
        self.reopened == Some(id)
            || self
                .other
                .iter()
                .any(|&(of, other)| of == repository && other == id)
    }
}

impl<'p> Leftovers<'p> {
    pub(crate) fn new(place: &'p Place) -> Leftovers<'p> {
        Leftovers {
            place,
            below: OnceCell::new(),
            states: OnceCell::new(),
            ids: OnceCell::new(),
            looked_at: RefCell::default(),
            all_works: Cell::new(false),
        }
    }

    /// What the answers so far stand on: the items whose works were looked at, and whether that was not all.
    pub(crate) fn stood_on(self) -> (BTreeSet<String>, bool) {
        (self.looked_at.into_inner(), self.all_works.get())
    }

    /// What can be said of the work `found`, which `holder` holds. `None` when nothing says that it is done: it is over, somebody
    /// is at it, nothing says what it is about, the caller may not read it, or all canon can look at is not done.
    pub(crate) fn of(
        &self,
        found: &Found,
        holder: Option<&Holder>,
    ) -> Result<Option<AlreadyDone>, CliError> {
        if found.hidden || found.state() != WorkState::Open || !is_free(holder) {
            return Ok(None);
        }
        let Some((said, opening)) = found.work.opening() else {
            return Ok(None);
        };
        // of a work brought in this is when it was described: the time another tool gave it says nothing of what it is about
        let since = said.envelope.at;
        let needed: Vec<&str> = opening
            .deliverables
            .iter()
            .filter(|held| held.performer.is_some())
            .map(|held| held.row.as_str())
            .collect();
        let lines = notices::lines(self.place, &self.place.items)?;
        let targets = self.targets(found, lines)?;
        if needed.is_empty() || targets.is_empty() {
            return Ok(None);
        }
        let apart = Apart::of(found);
        let mut by = BTreeSet::new();
        let mut unseen = BTreeSet::new();
        for (target, look) in &targets {
            let delivered = self.delivered(found, target, &apart, since)?;
            let did = delivered.by.iter();
            let did = did.filter(|(_, row)| needed.contains(&row.as_str()));
            by.extend(did.map(|(work, _)| work.clone()));
            let missing = || needed.iter().filter(|row| !delivered.rows.contains(**row));
            if missing().next().is_none() {
                continue;
            }
            // that the item was built answers for what building delivers, and for nothing else
            if !missing().all(|row| BUILT.iter().any(|built| *row == built.as_str())) {
                return Ok(None);
            }
            let name = || view::item(&target.item, &self.place.here);
            match look {
                Look::NotBuilt => return Ok(None),
                Look::Unseen => {
                    unseen.insert(name());
                }
                Look::Seen => {
                    if !(delivered.builds || self.has_scenarios(target, lines)) {
                        return Ok(None);
                    }
                    let states = self.states()?;
                    // evidence that does not read shows nothing
                    let is_unread = states
                        .not_compared
                        .iter()
                        .any(|part| part.work.is_none() && part.repository == self.place.here);
                    if is_unread {
                        unseen.insert(name());
                        continue;
                    }
                    let mut grounds = states.built_aside(&target.names[0], |of, id| {
                        apart.holds(of.unwrap_or(&self.place.here), id)
                    });
                    grounds.retain(|(at, _)| *at > since);
                    // what no work delivered itself: a work that built the item answers for the text alone, and for the tests
                    // when a build or a fix delivered code. Shipped scenarios answer for all three.
                    let is_shipped = grounds
                        .iter()
                        .any(|(_, ground)| matches!(ground, Ground::Scenario { .. }));
                    let answered = |row: &&str| {
                        *row == Deliverable::Text.as_str()
                            || *row == Deliverable::Tests.as_str() && delivered.coded
                    };
                    if grounds.is_empty() || !(is_shipped || missing().all(answered)) {
                        return Ok(None);
                    }
                    by.extend(grounds.into_iter().filter_map(|(_, ground)| match ground {
                        Ground::Work { id, repository } => {
                            Some(self.named(repository.as_deref(), id))
                        }
                        Ground::Scenario { id, .. } => Some(id),
                        Ground::Line { .. } | Ground::Retired { .. } | Ground::Row { .. } => None,
                    }));
                }
            }
        }
        if !self.is_list_done(found, opening, &apart, since, &mut by)? {
            return Ok(None);
        }
        Ok(Some(if unseen.is_empty() {
            AlreadyDone::Yes {
                by: by.into_iter().collect(),
            }
        } else {
            AlreadyDone::Unknown {
                items: unseen.into_iter().collect(),
            }
        }))
    }

    /// The work `id` of `repository`, `None` for this one, as an answer names it.
    fn named(&self, repository: Option<&str>, id: String) -> String {
        match repository {
            Some(repository) if repository != self.place.here => format!("{repository}:{id}"),
            _ => id,
        }
    }

    /// The targets of the work, each with what can be said of building it.
    fn targets(
        &self,
        found: &Found,
        lines: Option<&Lines>,
    ) -> Result<Vec<(Target, Look)>, DbError> {
        let items = self
            .place
            .db
            .conn()
            .prepare_cached("SELECT repository, item FROM target WHERE work = ?1")?
            .query_map([found.key], |row| {
                Ok(ItemRef {
                    repository: row.get(0)?,
                    item: row.get(1)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let targets = items.into_iter().map(|item| {
            if item.repository != self.place.here {
                let look = if item.is_item() {
                    Look::Unseen
                } else {
                    Look::NotBuilt
                };
                let names = vec![item.item.clone()];
                return (Target { item, names }, look);
            }
            let fate = lines.map_or(Fate::Here, |lines| lines.fate(&item.item));
            let (now, look) = match fate {
                Fate::Here => (item.item.clone(), Look::Seen),
                Fate::Same(now) => (now, Look::Seen),
                Fate::Became(_) | Fate::Split(_) | Fate::Dropped { .. } => {
                    (item.item.clone(), Look::NotBuilt)
                }
                Fate::Unknown => (item.item.clone(), Look::Unseen),
            };
            // a line that does not read may say anything of an item
            let is_unread = lines.is_some_and(|lines| !lines.unread().is_empty());
            let place: &'p Place = self.place;
            let is_there = || {
                let ids = self.ids.get_or_init(|| {
                    let items = place.items.items.iter();
                    items.map(|held| held.id.as_str()).collect()
                });
                ids.contains(now.as_str())
            };
            let look = match look {
                Look::Seen if is_unread || !is_there() => Look::Unseen,
                look => look,
            };
            let names = match lines {
                Some(lines) => lines.names(&now).into_iter().map(str::to_string).collect(),
                None => vec![now],
            };
            (Target { item, names }, look)
        });
        Ok(targets.collect())
    }

    /// What the finished works other than `found` delivered for `target` that ended after `since`.
    fn delivered(
        &self,
        found: &Found,
        target: &Target,
        apart: &Apart<'_>,
        since: DateTime<Utc>,
    ) -> Result<Delivered, DbError> {
        let mut finished = self.place.db.conn().prepare_cached(
            "SELECT work.id, repository.name, work.private, work.ended_at, work.kind, result.row
             FROM target JOIN work ON work.key = target.work JOIN repository ON repository.id = work.repository
               JOIN result ON result.work = work.key
             WHERE target.repository = ?1 AND target.item = ?2 AND work.key <> ?3 AND work.state = 'closed'
               AND result.place <> 'passed_to'",
        )?;
        let mut delivered = Delivered::default();
        for name in &target.names {
            self.looked_at.borrow_mut().insert(note::spelled(&ItemRef {
                repository: target.item.repository.clone(),
                item: name.clone(),
            }));
            let mut rows = finished.query(params![target.item.repository, name, found.key])?;
            while let Some(row) = rows.next()? {
                let (id, repository): (String, String) = (row.get(0)?, row.get(1)?);
                if apart.holds(&repository, &id)
                    || !self.place.shows(&repository, row.get(2)?)
                    || time(row.get(3)?).is_none_or(|ended| ended <= since)
                {
                    continue;
                }
                let kind: Option<String> = row.get(4)?;
                let what: String = row.get(5)?;
                delivered.builds |= [WorkKind::Build, WorkKind::Documentation, WorkKind::Fix]
                    .iter()
                    .any(|built| kind.as_deref() == Some(built.as_str()))
                    && [Deliverable::Code, Deliverable::Text]
                        .iter()
                        .any(|built| what == built.as_str());
                delivered.coded |= what == Deliverable::Code.as_str()
                    && [WorkKind::Build, WorkKind::Fix]
                        .iter()
                        .any(|built| kind.as_deref() == Some(built.as_str()));
                delivered
                    .by
                    .push((self.named(Some(&repository), id), what.clone()));
                delivered.rows.insert(what);
            }
        }
        Ok(delivered)
    }

    /// Whether a scenario can show that `target` is built.
    fn has_scenarios(&self, target: &Target, lines: Option<&Lines>) -> bool {
        let none = Lines::default();
        let below = self
            .below
            .get_or_init(|| scenarios::below(&self.place.items, lines.unwrap_or(&none)));
        target.names.iter().any(|name| {
            below.contains_key(name)
                || name.split('#').next() == Some(SCENARIOS)
                || self.place.items.rows.contains_key(name)
        })
    }

    fn states(&self) -> Result<&States, CliError> {
        if let Some(states) = self.states.get() {
            return Ok(states);
        }
        self.all_works.set(true);
        let repo = &self.place.repo;
        let read = States::of(
            repo,
            &self.place.items,
            Lines::read(repo)?,
            Some(self.place),
        )?;
        Ok(self.states.get_or_init(|| read))
    }

    /// Whether every row of the list of the work was finished after `since`: the last work that says something of a row at
    /// its version, or at none, counts. The works that finished rows are added to `by`. A work without a list has none left.
    fn is_list_done(
        &self,
        found: &Found,
        opening: &WorkOpening,
        apart: &Apart<'_>,
        since: DateTime<Utc>,
        by: &mut BTreeSet<String>,
    ) -> Result<bool, DbError> {
        if opening.list.is_empty() {
            return Ok(true);
        }
        self.all_works.set(true);
        let mut said = self.place.db.conn().prepare_cached(
            "SELECT work.id, repository.name, work.private, work.ended_at, row.state, row.version
             FROM row JOIN work ON work.key = row.work JOIN repository ON repository.id = work.repository
             WHERE row.repository = ?1 AND row.id = ?2 AND work.key <> ?3 AND work.state = 'closed' AND row.state IS NOT NULL
             ORDER BY work.ended_at DESC, work.key DESC",
        )?;
        let of_rows = found.work.repository_of_rows(&found.repository);
        for listed in &opening.list {
            let item = ItemRef::of_row(&listed.id, of_rows);
            let mut rows = said.query(params![item.repository, item.item, found.key])?;
            let mut finished = None;
            while let Some(row) = rows.next()? {
                let (id, repository): (String, String) = (row.get(0)?, row.get(1)?);
                if apart.holds(&repository, &id)
                    || !self.place.shows(&repository, row.get(2)?)
                    || time(row.get(3)?).is_none_or(|ended| ended <= since)
                {
                    continue;
                }
                // what was said of another version of the row says nothing of this one
                let version: Option<String> = row.get(5)?;
                if same_version(version.as_deref(), listed.version.as_deref()) == Some(false) {
                    continue;
                }
                let state: String = row.get(4)?;
                if is_row_done(Some(&state)) {
                    finished = Some(self.named(Some(&repository), id));
                }
                break;
            }
            let Some(work) = finished else {
                return Ok(false);
            };
            by.insert(work);
        }
        Ok(true)
    }
}
