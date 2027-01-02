//! The state of an item, computed from the lines about it, the works about it and their results, and the scenarios below it.
//! Nobody writes it down.
//!
//! An item has one state. When several fit, the first of these is it:
//!
//! | state | when |
//! |---|---|
//! | `dropped` | the last line that says where it went drops it, or the whole of its source; without a line, its source retired it and names no other id |
//! | `note` | the last word about it is that there is nothing to build |
//! | `in_work` | an open work is about it |
//! | `built` | one of the grounds below |
//! | `deferred` | the last word about it puts it off, and the day has not passed |
//! | `open` | none of these |
//!
//! | ground for `built` | |
//! |---|---|
//! | a work | a finished build, fix or documentation about it delivered its `code` or `text`; of a section of the design, a finished build or fix that delivered its `code` |
//! | scenarios | there is one or more right below it, and all are built ([`crate::items`]); of a scenario, it is built itself |
//! | a row | the last finished survey that has it in its list says `done` with a proof |
//!
//! An item whose name or place changed keeps what was said and done under its old ids. One that became another item, or one of
//! several, does not: what was finished is to be looked at again ([`Judged::not_looked_at_since`]), and only a work that is
//! still open goes on with it.
//!
//! The text of a design is no proof that it is built, so a work that delivered only text leaves its section as it was. How far
//! a section is built beside what is written of it is in [`design`].

pub mod design;

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::work_event::NotCompared;
use canon_model::{ItemContent, ItemEvent, paths};
use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::db::DbError;
use super::items::{Items, LeftOut, SourceRow};
use super::place::Place;
use crate::cli_error::CliError;
use crate::items::Lines;
use crate::items::scenarios::{self, Gate, Scenarios};

/// The state of an item, in the order in which one wins over another.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    JsonSchema,
    clap::ValueEnum,
)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum ItemState {
    Dropped,
    Note,
    InWork,
    Built,
    Deferred,
    #[default]
    Open,
}

impl ItemState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ItemState::Dropped => "dropped",
            ItemState::Note => "note",
            ItemState::InWork => "in_work",
            ItemState::Built => "built",
            ItemState::Deferred => "deferred",
            ItemState::Open => "open",
        }
    }
}

/// What a state stands on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Ground {
    /// A line about the item: the id of its record, and what it says.
    Line {
        id: String,
        event: String,
        /// Until when the item is put off.
        #[serde(skip_serializing_if = "Option::is_none")]
        until: Option<NaiveDate>,
    },
    /// An open work, or a finished one that delivered.
    Work {
        id: String,
        /// The repository it was opened in; absent for the item's own.
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    /// The files of the source `source`, which say that it has retired the item and name no other id for it.
    Retired { source: String },
    /// A scenario that is built, with the digest of its last evidence.
    Scenario { id: String, evidence: String },
    /// The row of a finished survey that says that the item is done.
    Row {
        work: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        proof: String,
    },
}

impl Ground {
    fn of_line(line: &ItemEvent) -> Ground {
        Ground::Line {
            id: line.event_id.to_string(),
            event: line.content.name().to_string(),
            until: match &line.content {
                ItemContent::Deferred { until, .. } => Some(*until),
                _ => None,
            },
        }
    }
}

/// A work or a scenario of an item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Ref {
    Work {
        id: String,
        /// The repository it was opened in; absent for the item's own.
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
    },
    Scenario {
        id: String,
    },
}

/// The state of one item, what it stands on, and who has not looked at it since its meaning changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    pub state: ItemState,
    /// Empty for an open item.
    pub grounds: Vec<Ground>,
    /// The works about it and the scenarios below it that nobody has looked at since its meaning changed.
    pub not_looked_at_since: Vec<Ref>,
    /// What an entry of a source with `built_by`, `scenarios` or `open_while` has to add; `None` when nothing.
    pub row_evidence: Option<Box<RowEvidence>>,
}

/// A scenario that others replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Superseded {
    pub id: String,
    pub by: Vec<String>,
}

/// What an entry of a source with `built_by`, `scenarios` or `open_while` adds to its state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowEvidence {
    /// The finished works and the rows of surveys that are no ground: the entry is built by its scenarios alone, or
    /// something holds it open.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<Ground>,
    /// The member `open_while` names, which says what is still missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub still_open: Option<String>,
    /// The ids it lists that are no scenario.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unknown_scenarios: Vec<String>,
    /// The scenarios that are left out because a person retired them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retired_scenarios: Vec<String>,
    /// The scenarios that others stand in place of.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub superseded_scenarios: Vec<Superseded>,
    /// The scenarios below it whose evidence the gate refuses as stale.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale_evidence: Vec<String>,
    /// The tests the evidence below it names that are not there; the gate says so and refuses nothing, and it counts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing_tests: Vec<String>,
}

/// What every list of items says of their states, once.
pub(crate) const SAID: &str =
    "a state is what the works say: an item built before canon knew works reads as open";

/// A work about an item that was not withdrawn.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct About {
    /// `None` for the repository of the item.
    repository: Option<String>,
    id: String,
    is_open: bool,
    /// Whether it is finished and delivered code or text.
    has_delivered: bool,
    /// Whether it is a build or a fix.
    builds: bool,
    /// Whether it is a finished build or fix that delivered code.
    has_code: bool,
    opened_at: Option<DateTime<Utc>>,
    ended_at: Option<DateTime<Utc>>,
}

/// What a finished survey says of an item.
#[derive(Debug, Clone)]
struct Surveyed {
    /// Its place among all rows of all surveys, by the end of the survey.
    order: usize,
    repository: Option<String>,
    work: String,
    /// The proof of a row that is done.
    proof: Option<String>,
    /// Whether the row says that the item is not built.
    is_open: bool,
    /// When the survey ended.
    at: Option<DateTime<Utc>>,
    /// The commit of this repository the survey was true for.
    commit: Option<String>,
}

/// What the states of the items of a repository stand on, read once.
#[derive(Debug, Default)]
pub struct States {
    /// The name of the repository of the items.
    here: String,
    /// The files of the source `design`.
    design_files: HashSet<String>,
    lines: Lines,
    works: HashMap<String, Vec<About>>,
    /// The last row about each item.
    rows: HashMap<String, Surveyed>,
    scenarios: Scenarios,
    /// What the entries of the sources with `built_by`, `scenarios` or `open_while` say of themselves.
    sources: HashMap<String, SourceRow>,
    /// The scenarios a person retired or superseded, each with what replaced it.
    closed: HashMap<String, Vec<String>>,
    /// The entries that will be asked for; `None` for every one.
    asked: OnceCell<HashSet<String>>,
    /// What the gate says of the evidence below those, once one of them stands on a built scenario.
    gate: OnceCell<Gate>,
    /// The scenarios right below an id ([`scenarios::below`]).
    below: HashMap<String, Vec<String>>,
    today: NaiveDate,
    /// The repositories the caller may read, in them the folders of works, and the lines, that were not read, so that no state
    /// says anything of them.
    pub not_compared: Vec<NotCompared>,
    /// How many private works there are whose content cannot be read here. No state counts them.
    pub private_not_counted: usize,
}

impl States {
    /// The states of the items of the repository at `repo`. In a repository without a server that has no work, no work is
    /// looked for.
    ///
    /// # Errors
    /// The lines, the settings or the database of the works cannot be read.
    pub fn read(repo: &Path, items: &Items, left_out: &[LeftOut]) -> Result<States, CliError> {
        let works = repo
            .join(paths::LEDGER_DIR)
            .join(format!("kind={}", RecordKind::WorkEvent.as_str()));
        let place = if super::place::is_told() || works.exists() {
            Some(Place::with_items(repo, items, left_out)?)
        } else {
            None
        };
        States::of(repo, items, Lines::read(repo)?, place.as_ref())
    }

    /// The states as `lines` and the works of `place` say them.
    pub(crate) fn of(
        repo: &Path,
        items: &Items,
        lines: Lines,
        place: Option<&Place>,
    ) -> Result<States, CliError> {
        let mut states = States {
            today: Utc::now().date_naive(),
            ..States::default()
        };
        let lines = lines.marked(items);
        states.below = scenarios::below(items, &lines);
        let sections = items
            .items
            .iter()
            .filter(|item| design::is_design(&item.id));
        states.design_files = sections.filter_map(|item| item.path.clone()).collect();
        states.sources.clone_from(&items.rows);
        states.closed.clone_from(&items.closed);
        if let Some(place) = place {
            for held in place.covered.iter().filter(|held| held.readable) {
                let out = super::compare::not_compared(place.db.conn(), held)?;
                // a source of items that does not read is no work
                states
                    .not_compared
                    .extend(out.into_iter().filter(|part| part.source.is_none()));
            }
            states.works = works(place)?;
            states.rows = rows(place)?;
            states.private_not_counted = private_not_counted(place)?;
        }
        states.here = place
            .map_or("this repository", |place| &place.here)
            .to_string();
        let here = states.here.clone();
        let not_read = |reason: String| NotCompared {
            repository: here.clone(),
            source: None,
            work: None,
            reason,
        };
        for (file, why) in lines.unread() {
            let reason = format!("the line `{file}` about an item does not read: {why}");
            states.not_compared.push(not_read(reason));
        }
        match Scenarios::read(repo, items, lines.is_any_changed()) {
            Ok(scenarios) => states.scenarios = scenarios,
            Err(why) => {
                let reason = format!("the evidence of the scenarios does not read: {why}");
                states.not_compared.push(not_read(reason));
            }
        }
        states.lines = lines;
        Ok(states)
    }

    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// Says which items will be judged, all of them among `ids`: the gate's checks then run over what is below those alone.
    pub(crate) fn ask<'i>(&self, ids: impl Iterator<Item = &'i str>) {
        let entries = ids.filter(|id| self.sources.contains_key(*id));
        // said once, before anything is judged
        let _ = self.asked.set(entries.map(str::to_string).collect());
    }

    /// What is right below `item`, which has had the ids `names`. Below an entry of a source with settings, what superseded a
    /// scenario stands in its place, however the scenario came below it.
    fn under<'s>(&'s self, item: &str, names: &[&str]) -> Under<'s> {
        let linked = names
            .iter()
            .filter_map(|name| self.below.get(*name))
            .flatten()
            .map(String::as_str);
        let mut under = Under::default();
        let Some(source) = self.sources.get(item) else {
            under.scenarios = linked.filter(|id| !self.scenarios.is_closed(id)).collect();
            return under;
        };
        let mut open: Vec<&str> = source.closed_listed.iter().map(String::as_str).collect();
        let listed = open.len();
        open.extend(linked);
        open[listed..].sort_unstable();
        // what it lists is named first
        open.reverse();
        let mut seen = HashSet::new();
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
            match self.closed.get(id) {
                Some(by) if by.is_empty() => under.retired.push(id),
                Some(by) => {
                    open.extend(by.iter().map(String::as_str));
                    under.superseded.push((id, by));
                }
                None => {
                    under.scenarios.insert(id);
                }
            }
        }
        under
    }

    fn gate(&self) -> &Gate {
        self.gate.get_or_init(|| {
            let entries: Vec<&str> = match self.asked.get() {
                Some(asked) => asked.iter().map(String::as_str).collect(),
                None => self.sources.keys().map(String::as_str).collect(),
            };
            let wanted = entries
                .into_iter()
                .filter(|id| {
                    self.sources
                        .get(*id)
                        .is_some_and(|source| source.is_by_scenarios)
                })
                .flat_map(|id| self.under(id, &self.lines.names(id)).scenarios)
                .collect();
            self.scenarios.as_the_gate(&wanted)
        })
    }

    /// Whether the gate refuses the evidence of the scenario `id`, which is built, as stale.
    fn is_stale(&self, id: &str) -> bool {
        self.scenarios.proof(id).is_some() && self.gate().stale.contains(id)
    }

    fn about<'s>(&'s self, names: &[&str]) -> BTreeSet<&'s About> {
        names
            .iter()
            .filter_map(|name| self.works.get(*name))
            .flatten()
            .collect()
    }

    /// When the last of what `item` is built by came about: the end of the work that delivered, or the shipping of the change
    /// of a scenario below it. `None` when it is not built, or stands on a survey row alone. A scenario that is evidenced
    /// again keeps the time its change shipped.
    pub fn built_at(&self, item: &str) -> Option<DateTime<Utc>> {
        let judged = self.judged(item);
        if judged.state != ItemState::Built {
            return None;
        }
        let works = self.about(&self.lines.names(item));
        let grounds = judged.grounds.iter();
        grounds
            .filter_map(|ground| self.since(&works, ground))
            .max()
    }

    /// When a ground of `built` came about; none for a line and a row, which build nothing.
    fn since(&self, works: &BTreeSet<&About>, ground: &Ground) -> Option<DateTime<Utc>> {
        match ground {
            Ground::Work { id, repository } => {
                works
                    .iter()
                    .find(|about| about.id == *id && about.repository == *repository)?
                    .ended_at
            }
            Ground::Scenario { id, .. } => self.scenarios.shipped_at(id),
            Ground::Line { .. } | Ground::Retired { .. } | Ground::Row { .. } => None,
        }
    }

    /// The grounds of `built` for `item` whatever is open on it, each with when it came about, without the works `is_apart`
    /// says of, by their repository, `None` for that of the item, and id: for a work that is itself about the item, whose state
    /// is then `in_work`. None of an item that is dropped or has nothing to build.
    pub(crate) fn built_aside(
        &self,
        item: &str,
        is_apart: impl Fn(Option<&str>, &str) -> bool,
    ) -> Vec<(DateTime<Utc>, Ground)> {
        let names = self.lines.names(item);
        let mut works = self.about(&names);
        works.retain(|about| !is_apart(about.repository.as_deref(), &about.id));
        if self.is_not_to_build(item) {
            return Vec::new();
        }
        self.grounds(item, &names, &works)
            .into_iter()
            .filter_map(|ground| Some((self.since(&works, &ground)?, ground)))
            .collect()
    }

    /// Whether `item` is dropped, or the last word about it is that there is nothing to build.
    fn is_not_to_build(&self, item: &str) -> bool {
        self.lines.dropped(item).is_some()
            || self.lines.is_retired(item)
            || matches!(
                self.word(item).map(|line| &line.content),
                Some(ItemContent::Note { .. })
            )
    }

    /// The last line that says that there is nothing to build of `item`, or that puts it off.
    fn word(&self, item: &str) -> Option<&ItemEvent> {
        self.lines.last(item, |content| {
            matches!(
                content,
                ItemContent::Note { .. } | ItemContent::Deferred { .. }
            )
        })
    }

    /// The state of `item`. One that went elsewhere is asked for by the id it has now ([`Lines::fate`]).
    pub fn judged(&self, item: &str) -> Judged {
        if let Some(line) = self.lines.dropped(item) {
            return Judged {
                state: ItemState::Dropped,
                grounds: vec![Ground::of_line(line)],
                ..Judged::default()
            };
        }
        if self.lines.is_retired(item) {
            let source = item.split('#').next().unwrap_or_default().to_string();
            return Judged {
                state: ItemState::Dropped,
                grounds: vec![Ground::Retired { source }],
                ..Judged::default()
            };
        }
        let names = self.lines.names(item);
        let works = self.about(&names);
        let (state, grounds) = self.state(item, &names, &works);
        Judged {
            state,
            grounds,
            not_looked_at_since: self.not_looked_at(item, &names),
            row_evidence: self.row_evidence(item, &names, &works).map(Box::new),
        }
    }

    /// Whether a finished work or the row of a survey can be a ground of `built` for `item` at all.
    pub(crate) fn is_built_by_works(&self, item: &str) -> bool {
        self.sources
            .get(item)
            .is_none_or(|source| !source.is_by_scenarios && !is_held_open(source))
    }

    /// The row of the last survey that lists one of `names`.
    fn surveyed(&self, names: &[&str]) -> Option<&Surveyed> {
        let surveyed = names.iter().filter_map(|name| self.rows.get(*name));
        surveyed.max_by_key(|row| row.order)
    }

    /// The finished works among `works` that built `item`, and the row of the last survey that lists one of `names`.
    fn worked(&self, item: &str, names: &[&str], works: &BTreeSet<&About>) -> Vec<Ground> {
        let is_design = design::is_design(item);
        let delivered = works.iter().filter(|about| {
            if is_design {
                about.has_code
            } else {
                about.has_delivered
            }
        });
        let mut found: Vec<Ground> = delivered.map(|about| of_work(about)).collect();
        if let Some(row) = self.surveyed(names) {
            found.extend(row.proof.as_ref().map(|proof| Ground::Row {
                work: row.work.clone(),
                repository: row.repository.clone(),
                proof: proof.clone(),
            }));
        }
        found
    }

    fn row_evidence(
        &self,
        item: &str,
        names: &[&str],
        works: &BTreeSet<&About>,
    ) -> Option<RowEvidence> {
        let source = self.sources.get(item)?;
        let beside = if self.is_built_by_works(item) {
            Vec::new()
        } else {
            self.worked(item, names, works)
        };
        let under = self.under(item, names);
        let below = if source.is_by_scenarios {
            under.scenarios
        } else {
            BTreeSet::new()
        };
        let stale_evidence = below
            .iter()
            .filter(|id| self.is_stale(id))
            .map(ToString::to_string)
            .collect();
        let missing_tests = below
            .iter()
            .filter(|id| self.scenarios.proof(id).is_some())
            .flat_map(|id| {
                let tests = self.gate().missing_tests.get(*id).into_iter().flatten();
                tests.map(move |test| format!("{id}: {test}"))
            })
            .collect();
        let superseded = under.superseded.into_iter().map(|(id, by)| Superseded {
            id: id.to_string(),
            by: by.to_vec(),
        });
        let evidence = RowEvidence {
            beside,
            still_open: source.still_open.clone(),
            unknown_scenarios: source.unknown.clone(),
            retired_scenarios: under.retired.into_iter().map(str::to_string).collect(),
            superseded_scenarios: superseded.collect(),
            stale_evidence,
            missing_tests,
        };
        (evidence != RowEvidence::default()).then_some(evidence)
    }

    fn state(
        &self,
        item: &str,
        names: &[&str],
        works: &BTreeSet<&About>,
    ) -> (ItemState, Vec<Ground>) {
        let word = self.word(item);
        if let Some(line) = word
            && matches!(line.content, ItemContent::Note { .. })
        {
            return (ItemState::Note, vec![Ground::of_line(line)]);
        }
        let became = self.lines.became(item);
        let before: Vec<&str> = became.iter().map(|(from, _)| *from).collect();
        let mut open = works.clone();
        open.extend(self.about(&before));
        open.retain(|about| about.is_open);
        if !open.is_empty() {
            return (
                ItemState::InWork,
                open.iter().map(|about| of_work(about)).collect(),
            );
        }
        let built = self.grounds(item, names, works);
        if !built.is_empty() {
            return (ItemState::Built, built);
        }
        match word {
            Some(line) if matches!(line.content, ItemContent::Deferred { until, .. } if until >= self.today) => {
                (ItemState::Deferred, vec![Ground::of_line(line)])
            }
            _ => (ItemState::Open, Vec::new()),
        }
    }

    /// What `item` is built by: the works, the scenarios and the row of a survey.
    fn grounds(&self, item: &str, names: &[&str], works: &BTreeSet<&About>) -> Vec<Ground> {
        let source = self.sources.get(item);
        let mut built = Vec::new();
        if !source.is_some_and(is_held_open) {
            let by_scenarios = source.is_some_and(|source| source.is_by_scenarios);
            if !by_scenarios {
                built = self.worked(item, names, works);
            }
            // the scenarios stand between the works and the row of a survey
            let row = built.pop_if(|ground| matches!(ground, Ground::Row { .. }));
            built.extend(self.proven(item, names, by_scenarios));
            built.extend(row);
        }
        built
    }

    /// The scenarios that show that `item` is built: itself, or all of those right below it. With `refuses_stale`, evidence
    /// the gate refuses as stale shows nothing.
    fn proven(&self, item: &str, names: &[&str], refuses_stale: bool) -> Vec<Ground> {
        let proof = |id: &str| {
            let proof = self.scenarios.proof(id);
            let proof = proof.filter(|_| !(refuses_stale && self.is_stale(id)));
            proof.map(|evidence| Ground::Scenario {
                id: id.to_string(),
                evidence: evidence.to_string(),
            })
        };
        let below = self.under(item, names).scenarios;
        if below.is_empty() {
            return proof(item).into_iter().collect();
        }
        below
            .into_iter()
            .map(proof)
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default()
    }

    fn not_looked_at(&self, item: &str, names: &[&str]) -> Vec<Ref> {
        // what a retired mark split has no date, so nobody can say who looked since
        let became: Vec<(&str, &ItemEvent)> = self
            .lines
            .became(item)
            .into_iter()
            .filter_map(|(from, line)| Some((from, line?)))
            .collect();
        let changed = self.lines.changed(item);
        if changed.is_none() && became.is_empty() {
            return Vec::new();
        }
        let froms = became.iter().map(|(from, _)| *from);
        let mut found: Vec<Ref> = names
            .iter()
            .copied()
            .chain(froms)
            .flat_map(|target| {
                let about = self.about(&[target]).into_iter();
                about.map(move |about| (target, about))
            })
            .filter(|(target, about)| {
                unlooked(&self.lines, item, target, &about.id, about.opened_at).is_some()
            })
            .map(|(_, about)| Ref::Work {
                id: about.id.clone(),
                repository: about.repository.clone(),
            })
            .collect();
        found.sort_unstable();
        found.dedup();
        let last = changed
            .into_iter()
            .chain(became.iter().map(|(_, line)| *line))
            .map(|line| line.envelope.at)
            .max();
        if let Some(at) = last {
            let mut all = names.to_vec();
            all.extend(became.iter().map(|(from, _)| *from));
            found.extend(
                self.under(item, &all)
                    .scenarios
                    .into_iter()
                    .filter(|id| !self.scenarios.is_reviewed_since(id, at))
                    .map(|id| Ref::Scenario { id: id.to_string() }),
            );
        }
        found
    }
}

/// What is right below an item ([`States::under`]).
#[derive(Debug, Default)]
struct Under<'s> {
    /// The scenarios nobody retired or superseded.
    scenarios: BTreeSet<&'s str>,
    /// Those that are left out because a person retired them.
    retired: Vec<&'s str>,
    /// Those that others stand in place of, each with what does.
    superseded: Vec<(&'s str, &'s [String])>,
}

/// Whether an entry says itself that it is not built: something is still missing, or it lists an id that is no scenario.
fn is_held_open(source: &SourceRow) -> bool {
    source.still_open.is_some() || !source.unknown.is_empty()
}

fn of_work(about: &About) -> Ground {
    Ground::Work {
        id: about.id.clone(),
        repository: about.repository.clone(),
    }
}

/// The line since which nobody has looked at `item` for the work `work`, opened at `opened_at`, which is about `target`: the
/// id the item has or had, or that of what turned into it. `None` when somebody has looked, or nothing changed for that work.
pub(crate) fn unlooked<'l>(
    lines: &'l Lines,
    item: &'l str,
    target: &str,
    work: &str,
    opened_at: Option<DateTime<Utc>>,
) -> Option<&'l ItemEvent> {
    let names = lines.names(item);
    let became = lines
        .became(item)
        .into_iter()
        .filter(|(from, _)| *from == target)
        .find_map(|(_, line)| line);
    let changed = (became.is_some() || names.contains(&target))
        .then(|| lines.changed(item))
        .flatten();
    let since = became
        .into_iter()
        .chain(changed)
        .max_by_key(|line| line.place())?;
    // a work that was opened later is about what the item means now
    if opened_at.is_some_and(|at| at > since.envelope.at) {
        return None;
    }
    let is_looked = names.iter().flat_map(|name| lines.of(name)).any(|line| {
        matches!(&line.content, ItemContent::Looked { work: of, .. } if of.as_str() == work)
            && line.place() > since.place()
    });
    (!is_looked).then_some(since)
}

/// The repository of a work, when it is not that of the items.
fn elsewhere(place: &Place, repository: String) -> Option<String> {
    (repository != place.here).then_some(repository)
}

/// Whether a row of `work` is a build or a fix that delivered code. Of the works alone such a one builds a section of the design.
pub(crate) const BUILT_CODE: &str = "(work.kind IN ('build', 'fix') AND EXISTS (SELECT 1 FROM result WHERE result.work = work.key AND result.row = 'code' AND result.place <> 'passed_to'))";

/// The works about each item that were not withdrawn. A private work counts for whoever may write in its repository: for another
/// one the state would say what the work is about.
fn works(place: &Place) -> Result<HashMap<String, Vec<About>>, DbError> {
    let mut found = place.db.conn().prepare_cached(&format!(
        "SELECT target.item, repository.name, work.private, work.id, work.state = 'open', work.state = 'closed' AND work.kind IN ('build', 'fix', 'documentation')
           AND EXISTS (SELECT 1 FROM result WHERE result.work = work.key AND result.row IN ('code', 'text') AND result.place <> 'passed_to'), work.opened_at, work.ended_at,
           work.kind IN ('build', 'fix'), {BUILT_CODE}
         FROM target JOIN work ON work.key = target.work JOIN repository ON repository.id = work.repository
         WHERE target.repository = ?1 AND work.state <> 'withdrawn'"
    ))?;
    let mut found = found.query([&place.here])?;
    let mut works: HashMap<String, Vec<About>> = HashMap::new();
    while let Some(row) = found.next()? {
        let repository: String = row.get(1)?;
        if !place.shows(&repository, row.get(2)?) {
            continue;
        }
        let time = |column| -> rusqlite::Result<Option<DateTime<Utc>>> {
            let text: Option<String> = row.get(column)?;
            let at = text.and_then(|at| DateTime::parse_from_rfc3339(&at).ok());
            Ok(at.map(|at| at.to_utc()))
        };
        let has_delivered = row.get::<_, Option<bool>>(5)?.unwrap_or_default();
        let builds = row.get::<_, Option<bool>>(8)?.unwrap_or_default();
        works.entry(row.get(0)?).or_default().push(About {
            repository: elsewhere(place, repository),
            id: row.get(3)?,
            is_open: row.get(4)?,
            has_delivered,
            builds,
            has_code: has_delivered && row.get(9)?,
            opened_at: time(6)?,
            ended_at: time(7)?,
        });
    }
    Ok(works)
}

/// What the last finished survey that lists an item says of it.
fn rows(place: &Place) -> Result<HashMap<String, Surveyed>, DbError> {
    let mut commits = place.db.conn().prepare_cached(
        "SELECT event.work, json_extract(event.body, '$.as_of.commit') FROM event JOIN work ON work.key = event.work
         WHERE work.state = 'closed' AND work.kind = 'survey' AND json_extract(event.body, '$.as_of.commit') IS NOT NULL
         ORDER BY event.place",
    )?;
    let commits: HashMap<i64, String> = commits
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut found = place.db.conn().prepare_cached(
        "SELECT row.id, repository.name, work.private, work.id, row.state, row.proof, work.ended_at, work.key
         FROM row JOIN work ON work.key = row.work JOIN repository ON repository.id = work.repository
         WHERE row.repository = ?1 AND row.state IS NOT NULL AND work.state = 'closed' AND work.kind = 'survey'
         ORDER BY work.ended_at, work.id",
    )?;
    let mut found = found.query([&place.here])?;
    let mut rows = HashMap::new();
    let mut order = 0;
    while let Some(row) = found.next()? {
        let repository: String = row.get(1)?;
        if !place.shows(&repository, row.get(2)?) {
            continue;
        }
        let state: String = row.get(4)?;
        let proof: Option<String> = row.get(5)?;
        let ended_at: Option<String> = row.get(6)?;
        let repository = elsewhere(place, repository);
        let surveyed = Surveyed {
            order,
            work: row.get(3)?,
            proof: proof.filter(|_| state == "done"),
            is_open: state == "open",
            at: ended_at
                .and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
                .map(|at| at.to_utc()),
            // the commit of a survey opened elsewhere is one of that repository
            commit: match repository {
                None => commits.get(&row.get(7)?).cloned(),
                Some(_) => None,
            },
            repository,
        };
        rows.insert(row.get::<_, String>(0)?, surveyed);
        order += 1;
    }
    Ok(rows)
}

/// How many private works were not counted. Without the folder of the private works nobody can read what one is about.
pub(crate) fn private_not_counted(place: &Place) -> Result<usize, DbError> {
    let mut private = place.db.conn().prepare_cached(
        "SELECT repository.name, work.kind IS NULL FROM work JOIN repository ON repository.id = work.repository WHERE work.private",
    )?;
    let private = private.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
    })?;
    let mut not_counted = 0;
    for row in private {
        let (repository, is_unread) = row?;
        if place.shows(&repository, false) && (is_unread || !place.shows(&repository, true)) {
            not_counted += 1;
        }
    }
    Ok(not_counted)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ITEM: &str = "design#login";

    /// What is known of [`ITEM`], for one row of a table.
    #[derive(Default)]
    struct Known {
        lines: Vec<Value>,
        works: Vec<About>,
        row: Option<&'static str>,
    }

    fn work(id: &str, is_open: bool) -> About {
        About {
            repository: None,
            id: id.into(),
            is_open,
            has_delivered: !is_open,
            builds: true,
            has_code: !is_open,
            opened_at: Some("2026-12-01T10:00:00Z".parse().unwrap()),
            ended_at: (!is_open).then(|| "2026-12-02T10:00:00Z".parse().unwrap()),
        }
    }

    fn states(known: Known) -> States {
        let mut lines = Lines::default();
        for (n, content) in known.lines.into_iter().enumerate() {
            let mut event = json!({
                "schema": 1, "kind": "item_event", "at": format!("2026-12-26T10:{n:02}:00Z"), "actor": {"agent_id": "ada"},
                "event_id": ulid::Ulid::new().to_string(), "seq": n + 1, "item": ITEM
            });
            let members = content.as_object().unwrap().clone();
            event.as_object_mut().unwrap().extend(members);
            lines = lines.with(serde_json::from_value(event).unwrap());
        }
        let row = known.row.map(|proof| Surveyed {
            order: 0,
            repository: None,
            work: "survey".into(),
            proof: Some(proof.into()),
            is_open: false,
            at: None,
            commit: None,
        });
        States {
            lines,
            works: HashMap::from([(ITEM.to_string(), known.works)]),
            rows: row.into_iter().map(|row| (ITEM.to_string(), row)).collect(),
            today: "2026-12-26".parse().unwrap(),
            ..States::default()
        }
    }

    fn state(known: Known) -> ItemState {
        let states = states(known);
        states.judged(ITEM).state
    }

    fn deferred(until: &str) -> Value {
        json!({"event": "deferred", "until": until, "reason": "later"})
    }

    fn note() -> Value {
        json!({"event": "note", "reason": "it only explains"})
    }

    fn dropped() -> Value {
        json!({"event": "dropped", "decision": "#1"})
    }

    #[test]
    fn each_state_has_its_own_ground() {
        let lines = |line: Value| Known {
            lines: vec![line],
            ..Known::default()
        };
        let works = |work: About| Known {
            works: vec![work],
            ..Known::default()
        };
        assert_eq!(state(Known::default()), ItemState::Open);
        assert_eq!(state(lines(dropped())), ItemState::Dropped);
        assert_eq!(state(lines(note())), ItemState::Note);
        assert_eq!(state(works(work("w1", true))), ItemState::InWork);
        assert_eq!(state(works(work("w1", false))), ItemState::Built);
        assert_eq!(state(lines(deferred("2026-12-27"))), ItemState::Deferred);
        let row = Known {
            row: Some("docs/login.md"),
            ..Known::default()
        };
        let judged = states(row).judged(ITEM);
        assert_eq!(judged.state, ItemState::Built);
        assert_eq!(
            serde_json::to_value(judged.grounds).unwrap(),
            json!([{"kind": "row", "work": "survey", "proof": "docs/login.md"}])
        );
    }

    #[test]
    fn of_two_states_that_meet_the_first_of_the_table_wins() {
        let open = || work("w1", true);
        let done = || work("w0", false);
        for (lines, works, wanted) in [
            (vec![dropped()], vec![open()], ItemState::Dropped),
            (vec![dropped()], vec![done()], ItemState::Dropped),
            (vec![note()], vec![open()], ItemState::Note),
            (vec![note()], vec![done()], ItemState::Note),
            (
                vec![deferred("2026-12-27")],
                vec![open()],
                ItemState::InWork,
            ),
            (vec![deferred("2026-12-27")], vec![done()], ItemState::Built),
            (vec![], vec![done(), open()], ItemState::InWork),
            (
                vec![deferred("2026-12-27"), dropped()],
                vec![],
                ItemState::Dropped,
            ),
            (vec![note(), dropped()], vec![], ItemState::Dropped),
        ] {
            let said = format!("{lines:?} {works:?}");
            let known = Known {
                lines,
                works,
                row: None,
            };
            assert_eq!(state(known), wanted, "{said}");
        }
    }

    #[test]
    fn a_deferral_holds_through_its_day_and_then_runs_out() {
        for (until, wanted) in [
            ("2026-12-27", ItemState::Deferred),
            ("2026-12-26", ItemState::Deferred),
            ("2026-12-25", ItemState::Open),
        ] {
            let known = Known {
                lines: vec![deferred(until)],
                ..Known::default()
            };
            let judged = states(known).judged(ITEM);
            assert_eq!(judged.state, wanted, "{until}");
            assert_eq!(judged.grounds.is_empty(), wanted == ItemState::Open);
        }
    }

    #[test]
    fn of_a_note_and_a_deferral_the_later_one_is_the_last_word() {
        let both = |lines: Vec<Value>| Known {
            lines,
            ..Known::default()
        };
        assert_eq!(
            state(both(vec![note(), deferred("2026-12-27")])),
            ItemState::Deferred
        );
        assert_eq!(
            state(both(vec![deferred("2026-12-27"), note()])),
            ItemState::Note
        );
    }

    #[test]
    fn an_item_with_another_name_keeps_what_was_done_and_one_that_became_another_does_not() {
        for (event, wanted, not_looked) in [
            ("same", ItemState::Built, 0),
            ("changed_into", ItemState::Open, 1),
        ] {
            let known = Known {
                lines: vec![json!({"event": event, "to": "design#sign-in"})],
                works: vec![work("w0", false)],
                row: None,
            };
            let judged = states(known).judged("design#sign-in");
            assert_eq!(judged.state, wanted, "{event}");
            assert_eq!(judged.not_looked_at_since.len(), not_looked, "{event}");
        }
        // whoever is at it is at what it became
        let known = Known {
            lines: vec![json!({"event": "split", "to": ["design#code", "design#link"]})],
            works: vec![work("w1", true)],
            row: None,
        };
        let states = states(known);
        for part in ["design#code", "design#link"] {
            assert_eq!(states.judged(part).state, ItemState::InWork, "{part}");
        }
    }

    #[test]
    fn a_work_that_was_looked_at_for_the_changed_item_is_not_named_until_it_changes_again() {
        let changed = || json!({"event": "changed", "decision": "#2"});
        let looked = || json!({"event": "looked", "work": "w1"});
        let of = |lines: Vec<Value>, works: Vec<About>| {
            let known = Known {
                lines,
                works,
                row: None,
            };
            states(known).judged(ITEM).not_looked_at_since
        };
        let w1 = Ref::Work {
            id: "w1".into(),
            repository: None,
        };
        assert_eq!(
            of(vec![changed()], vec![work("w1", true)]),
            std::slice::from_ref(&w1)
        );
        assert!(of(vec![changed(), looked()], vec![work("w1", true)]).is_empty());
        assert_eq!(
            of(vec![changed(), looked(), changed()], vec![work("w1", true)]),
            [w1]
        );
        // one that was opened after the change is about what it means now
        let later = About {
            opened_at: Some("2026-12-26T11:00:00Z".parse().unwrap()),
            ..work("w2", true)
        };
        assert!(of(vec![changed()], vec![later]).is_empty());
    }
}
