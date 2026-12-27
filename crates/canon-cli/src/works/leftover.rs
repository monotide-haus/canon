//! Whether an open work that nobody holds is done already (`docs/design/plan-graph.md`, "Holding and handing over"): for each
//! of its items, other works delivered since it was opened each row it owes, or the item was built since, which answers for
//! text, code and tests alone. It is computed from the records each time, nothing is stored, and canon closes nothing: whoever
//! it is meant for withdraws the work or claims it.
//!
//! What a work said it does another part than, with `separately`, `rest` or `split`, counts for neither.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use canon_model::work_event::{AnswerKind, Deliverable, WorkKind, WorkOpening, WorkState};
use canon_model::WorkContent;
use chrono::{DateTime, Utc};
use rusqlite::params;

use super::compare::ItemRef;
use super::db::DbError;
use super::find::Found;
use super::item_state::{Ground, States};
use super::items::SCENARIOS;
use super::notices;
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
}

/// The one question, asked of the works of one run. What it takes to answer is read once, and only when a work asks.
pub(crate) struct Leftovers<'p> {
    place: &'p Place,
    below: OnceCell<HashMap<String, Vec<String>>>,
    states: OnceCell<States>,
}

/// Whether nobody is at the work: nobody holds it, or its holder is silent, so that anybody may claim it.
fn is_free(holder: Option<&Holder>) -> bool {
    holder.is_none_or(|holder| holder.silent)
}

fn time(text: Option<String>) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(&text?).ok()?;
    Some(at.to_utc())
}

/// The works this one said it does something else than.
fn apart(found: &Found) -> BTreeSet<String> {
    found
        .work
        .events
        .iter()
        .filter_map(|event| match &event.content {
            WorkContent::Answer(answer)
                if matches!(
                    answer.answer,
                    AnswerKind::Separately | AnswerKind::Rest | AnswerKind::Split
                ) =>
            {
                Some(answer.other.to_string())
            }
            _ => None,
        })
        .collect()
}

impl<'p> Leftovers<'p> {
    pub(crate) fn new(place: &'p Place) -> Leftovers<'p> {
        Leftovers {
            place,
            below: OnceCell::new(),
            states: OnceCell::new(),
        }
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
        let (Some((_, opening)), Some(opened_at)) = (found.work.opening(), found.work.opened_at())
        else {
            return Ok(None);
        };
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
        let apart = apart(found);
        let mut by = BTreeSet::new();
        let mut unseen = BTreeSet::new();
        for (target, look) in &targets {
            let delivered = self.delivered(found, target, &apart, opened_at)?;
            let did = delivered.by.iter();
            let did = did.filter(|(_, row)| needed.contains(&row.as_str()));
            by.extend(did.map(|(work, _)| work.clone()));
            let mut missing = needed
                .iter()
                .filter(|row| !delivered.rows.contains(**row))
                .peekable();
            if missing.peek().is_none() {
                continue;
            }
            // that the item was built answers for what building delivers, and for nothing else
            if !missing.all(|row| BUILT.iter().any(|built| *row == built.as_str())) {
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
                    let mut grounds = states.built_aside(&target.names[0], &apart);
                    grounds.retain(|(at, _)| *at > opened_at);
                    if grounds.is_empty() {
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
        if !self.is_list_done(found, opening, &apart, opened_at)? {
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
            let is_there = || self.place.items.items.iter().any(|held| held.id == now);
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
        apart: &BTreeSet<String>,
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
            let mut rows = finished.query(params![target.item.repository, name, found.key])?;
            while let Some(row) = rows.next()? {
                let (id, repository): (String, String) = (row.get(0)?, row.get(1)?);
                if apart.contains(&id)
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
        let repo = &self.place.repo;
        let read = States::of(
            repo,
            &self.place.items,
            Lines::read(repo)?,
            Some(self.place),
        )?;
        Ok(self.states.get_or_init(|| read))
    }

    /// Whether every row of the list of the work was finished after `since`: the last work that says something of a row
    /// counts. A work without a list has none left.
    fn is_list_done(
        &self,
        found: &Found,
        opening: &WorkOpening,
        apart: &BTreeSet<String>,
        since: DateTime<Utc>,
    ) -> Result<bool, DbError> {
        if opening.list.is_empty() {
            return Ok(true);
        }
        let mut said = self.place.db.conn().prepare_cached(
            "SELECT work.id, repository.name, work.private, work.ended_at, row.state
             FROM row JOIN work ON work.key = row.work JOIN repository ON repository.id = work.repository
             WHERE row.repository = ?1 AND row.id = ?2 AND work.key <> ?3 AND work.state = 'closed' AND row.state IS NOT NULL
             ORDER BY work.ended_at DESC, work.key DESC",
        )?;
        let of_rows = found.work.repository_of_rows(&found.repository);
        for row in &opening.list {
            let row = ItemRef::of_row(&row.id, of_rows);
            let mut rows = said.query(params![row.repository, row.item, found.key])?;
            let mut is_done = false;
            while let Some(row) = rows.next()? {
                let (id, repository): (String, String) = (row.get(0)?, row.get(1)?);
                if apart.contains(&id)
                    || !self.place.shows(&repository, row.get(2)?)
                    || time(row.get(3)?).is_none_or(|ended| ended <= since)
                {
                    continue;
                }
                let state: String = row.get(4)?;
                is_done = state != "open";
                break;
            }
            if !is_done {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
