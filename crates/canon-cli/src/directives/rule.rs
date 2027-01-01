//! The state of a directive, computed from the lines about it, the works that name it and the items it was settled into. It
//! reads nothing: what there is to know is given to it ([`Known`]).
//!
//! The first of these is the state of a number:
//!
//! | state | when |
//! |---|---|
//! | `in_work` | an open work names it |
//! | what the last thing says that happened | a line about it, or about the whole it is a part of, says its own state; a work that names it and ended after that line with a result makes it `done` |
//! | `open` | nothing happened |
//!
//! Three things bend that order.
//!
//! - While the last line is `settled`, the items decide ([`Known::settled`]), whatever ended since: the work on one of two items
//!   must not hide the other.
//! - A part that is `open` by all this is `in_work` while an open work names the whole. A finished work on the whole finishes no
//!   part, since nobody can say that it did them all; it is shown beside.
//! - A number that has parts is as far as the least of them: the first of `open`, `unknown`, `settled` and `in_work` that a part
//!   is in. It is judged by itself only when no part is in one of the four.
//!
//! When something was not read, every state but `in_work` is `unknown`: what was read cannot say that nobody is at it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use canon_model::work_event::WorkState;
use canon_model::{DirectiveContent, DirectiveEvent, DirectiveKind};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::wholes;
use crate::items::ItemState;
use crate::roadmap::count::Unread;

/// The state of a directive or of one of the things it asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
pub enum DirectiveState {
    InWork,
    Settled,
    Answered,
    Nothing,
    NeedsVerification,
    Done,
    Standing,
    Merged,
    Released,
    Deployed,
    Open,
    Unknown,
}

impl DirectiveState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            DirectiveState::InWork => "in_work",
            DirectiveState::Settled => "settled",
            DirectiveState::Answered => "answered",
            DirectiveState::Nothing => "nothing",
            DirectiveState::NeedsVerification => "needs_verification",
            DirectiveState::Done => "done",
            DirectiveState::Standing => "standing",
            DirectiveState::Merged => "merged",
            DirectiveState::Released => "released",
            DirectiveState::Deployed => "deployed",
            DirectiveState::Open => "open",
            DirectiveState::Unknown => "unknown",
        }
    }

    /// Whether nobody can be said to be at it, though it is not over.
    pub(crate) fn is_left(self) -> bool {
        matches!(
            self,
            DirectiveState::Open
                | DirectiveState::Settled
                | DirectiveState::NeedsVerification
                | DirectiveState::Unknown
        )
    }
}

/// The states of a part that decide over its whole, in this order.
const OF_PARTS: [DirectiveState; 5] = [
    DirectiveState::Open,
    DirectiveState::Unknown,
    DirectiveState::Settled,
    DirectiveState::NeedsVerification,
    DirectiveState::InWork,
];

/// A work that names a directive, as its target or as what it answers, or that is about an item one is settled into.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Work {
    pub(crate) repository: String,
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    /// Absent for one that came from another tool and that nobody described.
    pub(crate) kind: Option<String>,
    pub(crate) state: WorkState,
    /// Whether it is finished and delivered code or text, as an item is built by it.
    pub(crate) has_delivered: bool,
    /// Whether `canon.yaml` classifies this work as non-implementing / triage-only (shown in `beside` only).
    pub(crate) non_implementing: bool,
    pub(crate) ended_at: Option<DateTime<Utc>>,
    /// When something was last said of it.
    pub(crate) moved_at: Option<DateTime<Utc>>,
}

impl Work {
    /// What tells it from every other work.
    fn key(&self) -> (&str, &str) {
        (&self.repository, &self.id)
    }
}

/// A line about a directive and the repository it was written in.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) repository: String,
    pub(crate) event: DirectiveEvent,
}

impl Line {
    fn number(&self) -> &str {
        super::bare(&self.event.directive)
    }
}

/// The works and lines that name one number, by their places in [`Known`].
#[derive(Debug, Default)]
struct Named {
    works: Vec<usize>,
    lines: Vec<usize>,
}

/// One item that a settled item counts: itself, or one below it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Counted {
    pub(crate) id: String,
    pub(crate) state: ItemState,
    /// When the last of what it is built by came about. None for one that is not built or stands on a survey row alone.
    pub(crate) built_at: Option<DateTime<Utc>>,
    /// The works its state stands on.
    pub(crate) works: Vec<Work>,
    /// What takes the place of a dropped one.
    pub(crate) instead: Vec<String>,
}

/// What an item is now that a line settled a directive into.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Settled {
    /// The id it has now, when only its name or its place changed since; else the id the line names.
    pub(crate) now: String,
    pub(crate) counted: Vec<Counted>,
    /// Why nobody can say all of it. What was not read of its whole repository is in [`Known::unsure`].
    pub(crate) not_read: Vec<Unread>,
}

/// One item a directive is settled into.
#[derive(Debug, Clone)]
pub(crate) struct SettledInto<'k> {
    pub(crate) repository: &'k str,
    /// As the line names it.
    pub(crate) item: &'k str,
    /// From when on something built counts for the directive.
    pub(crate) since: DateTime<Utc>,
    pub(crate) counted: &'k [Counted],
    not_read: &'k [Unread],
    /// Whether all was read that its state can rest on.
    pub(crate) is_read: bool,
    /// Whether it, or something below it, was built since then.
    pub(crate) is_built_since: bool,
}

/// What the states of the directives are judged from.
#[derive(Debug, Default)]
pub(crate) struct Known {
    works: Vec<Work>,
    /// In order.
    lines: Vec<Line>,
    named: BTreeMap<String, Named>,
    /// What the settled items are, by repository and id.
    pub(crate) items: HashMap<(String, String), Settled>,
    /// What was not read of the repositories the caller may read, so that no answer can be sure.
    pub(crate) unread: Vec<Unread>,
    /// What was not read of a repository that the state of each item settled there can rest on, by repository.
    pub(crate) unsure: BTreeMap<String, Vec<Unread>>,
    /// The repositories the caller may not read, by the number that a work not withdrawn or a line of theirs names.
    pub(crate) closed: BTreeMap<String, BTreeSet<String>>,
}

/// The state of a number and what it stands on.
#[derive(Debug, Clone)]
pub(crate) struct Judged<'k> {
    pub(crate) state: DirectiveState,
    /// The line that decides, when one does.
    pub(crate) line: Option<&'k Line>,
    /// The works that decide.
    pub(crate) works: Vec<&'k Work>,
    /// The other works that name it or its whole, each with the number it names.
    pub(crate) beside: Vec<(&'k str, &'k Work)>,
    /// The items it is settled into, while the last line says so.
    pub(crate) into: Vec<SettledInto<'k>>,
    /// The parts canon knows, each with its state.
    pub(crate) parts: Vec<(&'k str, DirectiveState)>,
    pub(crate) moved_at: Option<DateTime<Utc>>,
    /// What was not read of the items it and its parts are settled into, each once. What no answer can be sure without is in
    /// [`Known::unread`].
    pub(crate) not_read: Vec<&'k Unread>,
    /// How many repositories the caller may not read that name it.
    pub(crate) closed: usize,
}

/// What a number is by itself, before what was not read is looked at.
struct Own<'k> {
    state: DirectiveState,
    line: Option<&'k Line>,
    works: Vec<&'k Work>,
    into: Vec<SettledInto<'k>>,
}

/// Of `lines`, which are in order, those that say `settled` with no other word after them.
pub(crate) fn settled_since<'s, 'l>(lines: &'s [&'l Line]) -> &'s [&'l Line] {
    let is_settled = |line: &&&Line| matches!(line.event.content, DirectiveContent::Settled { .. });
    let count = lines.iter().rev().take_while(is_settled).count();
    &lines[lines.len() - count..]
}

/// The keys of `named` that are parts of `number`, at any depth.
fn parts_in<'n, N>(named: &'n BTreeMap<String, N>, number: &str) -> impl Iterator<Item = &'n str> {
    let below = format!("{number}/");
    let number = number.to_string();
    let from = named.range(below.clone()..);
    from.map(|(part, _)| part.as_str())
        .take_while(move |part| part.starts_with(&below))
        .filter(move |part| wholes(part).any(|whole| whole == number))
}

/// The counts of `part` behind `whole`, so that the tenth part comes after the second.
fn counts_of(whole: &str, part: &str) -> Vec<u64> {
    let counts = part[whole.len() + 1..].split('/');
    counts
        .map(|count| count.parse().unwrap_or(u64::MAX))
        .collect()
}

fn items_of(line: &Line) -> &[String] {
    match &line.event.content {
        DirectiveContent::Settled { into } => into,
        _ => &[],
    }
}

/// The works that gave the items `into` the state `state`, each once.
fn works_of<'k>(into: &[SettledInto<'k>], state: DirectiveState) -> Vec<&'k Work> {
    let counted = into.iter().flat_map(|item| item.counted);
    let deciding =
        counted.filter(|held| state != DirectiveState::InWork || held.state == ItemState::InWork);
    let mut seen = HashSet::new();
    let works = deciding.flat_map(|held| &held.works);
    works.filter(|work| seen.insert(work.key())).collect()
}

/// From when on something built counts for `item`, which the last of `settled` of the repository `repository` names: the time
/// of the first line of the unbroken row that names it. `is_same` says whether another id is that item too.
pub(crate) fn counts_from(
    settled: &[&Line],
    repository: &str,
    item: &str,
    is_same: impl Fn(&str) -> bool,
) -> Option<DateTime<Utc>> {
    let is_named = |named: &[String]| {
        named.iter().any(|named| named == item) || named.iter().any(|named| is_same(named))
    };
    settled
        .iter()
        .rev()
        .filter(|line| line.repository == repository)
        .take_while(|line| is_named(items_of(line)))
        .last()
        .map(|line| line.event.envelope.at)
}

impl Known {
    /// What the works and the lines name. A work is given with each number it names.
    pub(crate) fn of(works: Vec<(Vec<String>, Work)>, mut lines: Vec<Line>) -> Known {
        lines.sort_by_key(|line| line.event.place());
        let mut known = Known::default();
        for (numbers, work) in works {
            for number in numbers {
                let named = known.named.entry(number).or_default();
                named.works.push(known.works.len());
            }
            known.works.push(work);
        }
        for (place, line) in lines.iter().enumerate() {
            let named = known.named.entry(line.number().to_string()).or_default();
            named.lines.push(place);
        }
        known.lines = lines;
        known
    }

    /// The parts of `number` that canon knows, at any depth.
    fn parts<'s>(&'s self, number: &str) -> impl Iterator<Item = &'s str> {
        parts_in(&self.named, number)
    }

    fn works_of(&self, number: &str) -> impl Iterator<Item = &Work> {
        let works = self.named.get(number).into_iter();
        works.flat_map(|named| named.works.iter().map(|work| &self.works[*work]))
    }

    /// Whether a work or a line names `number` or a part of it, letter for letter.
    pub(crate) fn is_named(&self, number: &str) -> bool {
        self.named.contains_key(number)
            || self.closed.contains_key(number)
            || self.parts(number).next().is_some()
            || parts_in(&self.closed, number).next().is_some()
    }

    /// Whether at least one directive has been explicitly registered via `directives register`.
    pub(crate) fn has_registered(&self) -> bool {
        self.lines
            .iter()
            .any(|line| matches!(line.event.content, DirectiveContent::Registered { .. }))
    }

    /// Earliest registration metadata `(registered_at, source_ref, directive_kind)` for `number`, if registered.
    pub(crate) fn registered_info(
        &self,
        number: &str,
    ) -> Option<(DateTime<Utc>, &str, DirectiveKind)> {
        self.lines_of(number).into_iter().find_map(|line| {
            if let DirectiveContent::Registered {
                source_ref,
                directive_kind,
            } = &line.event.content
            {
                Some((line.event.envelope.at, source_ref.as_str(), *directive_kind))
            } else {
                None
            }
        })
    }

    /// Latest `Merged` event recorded for `number` (after the latest `Open` event, if any).
    pub(crate) fn latest_merged(&self, number: &str) -> Option<&Line> {
        let lines = self.lines_of(number);
        let since_open = lines
            .iter()
            .rposition(|l| matches!(l.event.content, DirectiveContent::Open { .. }))
            .map_or(0, |idx| idx + 1);
        lines[since_open..]
            .iter()
            .rev()
            .copied()
            .find(|l| matches!(l.event.content, DirectiveContent::Merged { .. }))
    }

    /// Latest `Released` event recorded for `number` (after the latest `Open` event, if any).
    pub(crate) fn latest_released(&self, number: &str) -> Option<&Line> {
        let lines = self.lines_of(number);
        let since_open = lines
            .iter()
            .rposition(|l| matches!(l.event.content, DirectiveContent::Open { .. }))
            .map_or(0, |idx| idx + 1);
        lines[since_open..]
            .iter()
            .rev()
            .copied()
            .find(|l| matches!(l.event.content, DirectiveContent::Released { .. }))
    }

    /// All known directives in this index, sorted newest-first by registration or latest activity time.
    pub(crate) fn all_known_numbers(&self) -> Vec<String> {
        let mut keys: BTreeSet<&str> = BTreeSet::new();
        for key in self.named.keys() {
            let is_registered = self.named.get(key).is_some_and(|n| {
                n.lines.iter().any(|&idx| {
                    matches!(
                        self.lines[idx].event.content,
                        DirectiveContent::Registered { .. }
                    )
                })
            });
            let has_parent_in_named = wholes(key).any(|w| self.named.contains_key(w));
            if is_registered || !has_parent_in_named {
                keys.insert(key.as_str());
            }
        }
        let mut scored: Vec<(Option<DateTime<Utc>>, String)> = keys
            .into_iter()
            .map(|k| {
                let ts = self
                    .registered_info(k)
                    .map(|(at, _, _)| at)
                    .or_else(|| self.judge(k).moved_at);
                (ts, k.to_string())
            })
            .collect();
        scored.sort_by(|(a_ts, a_id), (b_ts, b_id)| b_ts.cmp(a_ts).then_with(|| a_id.cmp(b_id)));
        scored.into_iter().map(|(_, id)| id).collect()
    }

    /// The lines about `number` and about the wholes it is a part of, in order.
    pub(crate) fn lines_of(&self, number: &str) -> Vec<&Line> {
        let mut places: Vec<usize> = std::iter::once(number)
            .chain(wholes(number))
            .filter_map(|number| self.named.get(number))
            .flat_map(|named| named.lines.iter().copied())
            .collect();
        places.sort_unstable();
        places.into_iter().map(|place| &self.lines[place]).collect()
    }

    /// The items that the lines say `numbers`, their wholes and their parts are settled into: repository and id.
    pub(crate) fn items_named<'n>(
        &self,
        numbers: impl IntoIterator<Item = &'n str>,
    ) -> BTreeSet<(String, String)> {
        let mut all: BTreeSet<&str> = BTreeSet::new();
        for number in numbers {
            all.insert(number);
            all.extend(self.parts(number));
        }
        let mut items = BTreeSet::new();
        for number in all {
            let lines = self.lines_of(number);
            for line in settled_since(&lines) {
                let of_line = items_of(line).iter();
                items.extend(of_line.map(|item| (line.repository.clone(), item.clone())));
            }
        }
        items
    }

    fn item(&self, repository: &str, item: &str) -> Option<&Settled> {
        // the key is owned, and no lookup of a pair takes two borrowed halves
        self.items.get(&(repository.to_string(), item.to_string()))
    }

    /// The items that the last `settled` line of each repository names.
    fn into<'k>(&'k self, settled: &[&'k Line]) -> Vec<SettledInto<'k>> {
        let mut into: Vec<SettledInto<'k>> = Vec::new();
        for (at, line) in settled.iter().enumerate() {
            let repository = line.repository.as_str();
            let is_replaced = settled[at + 1..]
                .iter()
                .any(|later| later.repository == repository);
            if is_replaced {
                continue;
            }
            for item in items_of(line) {
                let known = self.item(repository, item);
                let now = known.map_or(item.as_str(), |settled| settled.now.as_str());
                let is_same = |named: &str| {
                    let named = self.item(repository, named);
                    named.is_some_and(|settled| settled.now == now)
                };
                let since = counts_from(settled, repository, item, is_same)
                    .unwrap_or(line.event.envelope.at);
                let counted = known.map_or(&[][..], |settled| &settled.counted);
                let not_read = known.map_or(&[][..], |settled| &settled.not_read);
                let is_built_since = counted.iter().any(|held| {
                    held.state == ItemState::Built && held.built_at.is_some_and(|at| at > since)
                });
                into.push(SettledInto {
                    repository,
                    item,
                    since,
                    counted,
                    not_read,
                    is_read: known.is_some()
                        && not_read.is_empty()
                        && !self.unsure.contains_key(repository),
                    is_built_since,
                });
            }
        }
        into
    }

    /// The state that the items `into` give, the first that fits.
    fn settled(into: &[SettledInto<'_>]) -> DirectiveState {
        let states: BTreeSet<ItemState> = into
            .iter()
            .flat_map(|item| item.counted)
            .map(|held| held.state)
            .collect();
        let has = |state| states.contains(&state);
        // one that is dropped or has nothing to build, with all below it, is not asked for something built
        let is_answered = |item: &SettledInto<'_>| {
            item.is_built_since
                || item
                    .counted
                    .iter()
                    .all(|held| matches!(held.state, ItemState::Dropped | ItemState::Note))
        };
        if has(ItemState::InWork) {
            DirectiveState::InWork
        } else if into.iter().any(|item| !item.is_read) {
            DirectiveState::Unknown
        } else if states.iter().all(|state| *state == ItemState::Dropped) {
            DirectiveState::Open
        } else if states
            .iter()
            .all(|state| matches!(state, ItemState::Dropped | ItemState::Note))
        {
            DirectiveState::Nothing
        } else if !has(ItemState::Open) && !has(ItemState::Deferred) && into.iter().all(is_answered)
        {
            DirectiveState::Done
        } else {
            DirectiveState::Settled
        }
    }

    /// The open ones of the works that name `number`.
    fn open_works(&self, number: &str) -> impl Iterator<Item = &Work> {
        let works = self.works_of(number);
        works.filter(|work| work.state == WorkState::Open)
    }

    fn own(&self, number: &str) -> Own<'_> {
        let lines = self.lines_of(number);
        let excluded: Vec<(&str, Option<&str>)> = lines
            .iter()
            .filter_map(|line| match &line.event.content {
                DirectiveContent::ExcludeWork {
                    work, repository, ..
                } => Some((work.as_str(), repository.as_deref())),
                _ => None,
            })
            .collect();
        let is_excluded = |work: &Work| -> bool {
            work.non_implementing
                || excluded
                    .iter()
                    .any(|(id, repo)| *id == work.id && repo.is_none_or(|r| r == work.repository))
        };
        let status_lines: Vec<&Line> = lines
            .iter()
            .copied()
            .filter(|line| {
                !matches!(
                    line.event.content,
                    DirectiveContent::Registered { .. }
                        | DirectiveContent::ExcludeWork { .. }
                        | DirectiveContent::LinkWork { .. }
                )
            })
            .collect();
        let last = status_lines.last().copied();
        let into = self.into(settled_since(&status_lines));

        // Explicit terminal / standing lines take precedence over open linked works;
        // open works remain visible in `beside` without overriding the recorded resolution.
        match last.map(|line| &line.event.content) {
            Some(DirectiveContent::Released { .. }) => {
                return Own {
                    state: DirectiveState::Released,
                    line: last,
                    works: Vec::new(),
                    into,
                };
            }
            Some(DirectiveContent::Merged { .. }) => {
                return Own {
                    state: DirectiveState::Merged,
                    line: last,
                    works: Vec::new(),
                    into,
                };
            }
            Some(DirectiveContent::Done {
                work: done_work, ..
            }) => {
                let works = done_work.as_deref().map_or_default(|wid| {
                    self.works_of(number)
                        .filter(|w| w.id == wid && !is_excluded(w))
                        .collect::<Vec<_>>()
                });
                return Own {
                    state: DirectiveState::Done,
                    line: last,
                    works,
                    into,
                };
            }
            Some(DirectiveContent::Answered { .. }) => {
                return Own {
                    state: DirectiveState::Answered,
                    line: last,
                    works: Vec::new(),
                    into,
                };
            }
            Some(DirectiveContent::Standing { .. }) => {
                return Own {
                    state: DirectiveState::Standing,
                    line: last,
                    works: Vec::new(),
                    into,
                };
            }
            None if self
                .registered_info(number)
                .is_some_and(|(_, _, kind)| kind == DirectiveKind::Standing) =>
            {
                return Own {
                    state: DirectiveState::Standing,
                    line: None,
                    works: Vec::new(),
                    into,
                };
            }
            _ => {}
        }

        let open: Vec<&Work> = self
            .open_works(number)
            .filter(|work| !is_excluded(work))
            .collect();
        if !open.is_empty() {
            return Own {
                state: DirectiveState::InWork,
                line: None,
                works: open,
                into,
            };
        }
        let mut own = match last {
            Some(line) if matches!(line.event.content, DirectiveContent::Settled { .. }) => {
                let state = Self::settled(&into);
                Own {
                    state,
                    line: last,
                    works: works_of(&into, state),
                    into,
                }
            }
            _ => {
                let since = last.map(|line| line.event.envelope.at);
                let works: Vec<&Work> = self
                    .works_of(number)
                    .filter(|work| {
                        !is_excluded(work) && work.has_delivered && work.ended_at > since
                    })
                    .collect();
                let (state, line) = match last.map(|line| &line.event.content) {
                    // Closed work(s) naming a directive without an explicit proof line NEVER produce `done`;
                    // they require explicit verification (`done`, `merged`, `released`, or `answered`).
                    _ if !works.is_empty() => (DirectiveState::NeedsVerification, None),
                    Some(DirectiveContent::Nothing { .. }) => (DirectiveState::Nothing, last),
                    _ => (DirectiveState::Open, last),
                };
                Own {
                    state,
                    line,
                    works,
                    into,
                }
            }
        };
        if own.state == DirectiveState::Open {
            let of_wholes: Vec<&Work> = wholes(number)
                .flat_map(|whole| self.open_works(whole))
                .filter(|work| !is_excluded(work))
                .collect();
            if !of_wholes.is_empty() {
                own.state = DirectiveState::InWork;
                own.line = None;
                own.works = of_wholes;
            }
        }
        own
    }

    /// How many repositories the caller may not read name `number`, its whole or a part of it.
    fn closed(&self, number: &str) -> usize {
        let named = std::iter::once(number)
            .chain(wholes(number))
            .chain(parts_in(&self.closed, number))
            .filter_map(|number| self.closed.get(number));
        named.flatten().collect::<BTreeSet<_>>().len()
    }

    /// `state`, or `unknown` when something was not read that could say otherwise.
    fn if_all_was_read(&self, state: DirectiveState, closed: usize) -> DirectiveState {
        let is_all_read = self.unread.is_empty() && closed == 0;
        if is_all_read || state == DirectiveState::InWork {
            state
        } else {
            DirectiveState::Unknown
        }
    }

    /// When something last happened to `number` by itself: to the works that name it, in the lines about it, to its items.
    fn moved_at(&self, number: &str, own: &Own<'_>) -> Option<DateTime<Utc>> {
        let counted = own.into.iter().flat_map(|item| item.counted);
        let of_items = counted.clone().flat_map(|held| &held.works);
        let works = self.works_of(number).chain(own.works.iter().copied());
        let works = works.chain(of_items).filter_map(|work| work.moved_at);
        let lines = self.lines_of(number);
        let lines = lines.iter().map(|line| line.event.envelope.at);
        works
            .chain(lines)
            .chain(counted.filter_map(|held| held.built_at))
            .max()
    }

    /// Adds to `not_read` what was not read of the items `into`, unless it is there.
    fn add_not_read<'k>(&'k self, into: &[SettledInto<'k>], not_read: &mut Vec<&'k Unread>) {
        for item in into {
            let of_repository = self.unsure.get(item.repository).into_iter().flatten();
            for unread in of_repository.chain(item.not_read) {
                if !not_read.contains(&unread) {
                    not_read.push(unread);
                }
            }
        }
    }

    /// The state of `number` and what it stands on.
    pub(crate) fn judge<'k>(&'k self, number: &str) -> Judged<'k> {
        let own = self.own(number);
        let mut moved_at = self.moved_at(number, &own);
        let mut not_read = Vec::new();
        self.add_not_read(&own.into, &mut not_read);
        let mut parts = Vec::new();
        for part in self.parts(number) {
            let of_part = self.own(part);
            moved_at = moved_at.max(self.moved_at(part, &of_part));
            self.add_not_read(&of_part.into, &mut not_read);
            parts.push((part, self.if_all_was_read(of_part.state, self.closed(part))));
        }
        parts.sort_by_cached_key(|(part, _)| counts_of(number, part));
        // Detect unmentioned lower-indexed gap parts (e.g. `41/1` missing while `41/2` is known) in O(k) time so a
        // whole-directive work closing cannot mark a multi-part directive `done` while earlier numbered parts remain unresolved.
        let mut child_indices_by_parent: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
        for (part, _) in &parts {
            if let Some((parent, suffix)) = part.rsplit_once('/')
                && let Ok(index) = suffix.parse::<u64>()
                && index >= 1
            {
                child_indices_by_parent
                    .entry(parent)
                    .or_default()
                    .insert(index);
            }
        }
        let any_unknown = parts.iter().any(|(_, s)| *s == DirectiveState::Unknown);
        let mut gap_states = Vec::new();
        for (parent, indices) in child_indices_by_parent {
            let Some(&max_index) = indices.iter().next_back() else {
                continue;
            };
            if (indices.len() as u64) < max_index
                && let Some(missing) = (1..max_index).find(|i| !indices.contains(i))
            {
                let gap = format!("{parent}/{missing}");
                if !self.named.contains_key(&gap) {
                    let of_gap = self.own(&gap);
                    let raw = self.if_all_was_read(of_gap.state, self.closed(&gap));
                    gap_states.push(if any_unknown && raw == DirectiveState::Open {
                        DirectiveState::Unknown
                    } else {
                        raw
                    });
                }
            }
        }
        let least = OF_PARTS.into_iter().find(|state| {
            parts.iter().any(|(_, of_part)| of_part == state)
                || gap_states.iter().any(|of_gap| of_gap == state)
        });
        let closed = self.closed(number);
        let state = self.if_all_was_read(least.unwrap_or(own.state), closed);
        let (line, deciding) = if least.is_some() {
            (None, Vec::new())
        } else {
            (own.line, own.works)
        };
        let decides: HashSet<_> = deciding.iter().map(|work| work.key()).collect();
        let beside = std::iter::once(number)
            .chain(wholes(number))
            .filter_map(|number| self.named.get_key_value(number))
            .flat_map(|(number, named)| {
                let works = named.works.iter().map(|work| &self.works[*work]);
                works.map(|work| (number.as_str(), work))
            })
            .filter(|(_, work)| !decides.contains(&work.key()))
            .collect();
        Judged {
            state,
            line,
            works: deciding,
            beside,
            into: own.into,
            parts,
            moved_at,
            not_read,
            closed,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use DirectiveState::{
        Answered, Done, InWork, NeedsVerification, Nothing, Open, Settled as SettledState,
        Standing, Unknown,
    };

    /// One thing that happens, a minute after the one before it, or a question.
    #[derive(Debug, Clone)]
    enum Step {
        /// A build that names these numbers opens.
        Opens(&'static str, &'static [&'static str]),
        /// It ends with code.
        Delivers(&'static str),
        /// It ends without code or text: a study, a survey, a row passed to another work, or one brought in as finished.
        Ends(&'static str),
        Withdrawn(&'static str),
        /// Somebody writes a line in a repository.
        Says(&'static str, &'static str, DirectiveContent),
        /// The item `<repository>:<item>` is in that state from now on.
        Item(&'static str, ItemState),
        /// A finished survey says that the item is done: it is built, and nobody says when.
        Surveyed(&'static str),
        /// The second item is below the first.
        Below(&'static str, &'static str),
        /// The item has another id in the design.
        Renamed(&'static str, &'static str),
        /// The lines about the item lead in a circle, or its source does not read.
        Lost(&'static str),
        /// A repository the caller may read is not ready.
        NotReady(&'static str),
        /// A repository he may not read names the number.
        Closed(&'static str, &'static str),
        Is(&'static str, DirectiveState),
    }
    use Step::*;

    fn into(items: &[&str]) -> DirectiveContent {
        DirectiveContent::Settled {
            into: items.iter().map(ToString::to_string).collect(),
        }
    }

    fn answered() -> DirectiveContent {
        DirectiveContent::Answered {
            decision: "#12".into(),
        }
    }

    fn nothing() -> DirectiveContent {
        DirectiveContent::Nothing {
            reason: "it is so".into(),
        }
    }

    fn reopened() -> DirectiveContent {
        DirectiveContent::Open {
            reason: "it falls short".into(),
        }
    }

    #[derive(Default)]
    struct World {
        works: Vec<(Vec<String>, Work)>,
        lines: Vec<Line>,
        items: BTreeMap<String, Counted>,
        below: BTreeMap<String, Vec<String>>,
        renamed: BTreeMap<String, String>,
        lost: BTreeSet<String>,
        unread: Vec<Unread>,
        closed: BTreeMap<String, BTreeSet<String>>,
    }

    fn unread(name: &str) -> Unread {
        Unread {
            name: name.into(),
            reason: "it was not read".into(),
        }
    }

    impl World {
        fn work(&mut self, id: &str) -> &mut Work {
            let mut works = self.works.iter_mut().map(|(_, work)| work);
            works.find(|work| work.id == id).unwrap()
        }

        fn item(&mut self, id: &str) -> &mut Counted {
            self.items.entry(id.to_string()).or_insert_with(|| Counted {
                id: id.split_once(':').unwrap().1.to_string(),
                state: ItemState::Open,
                built_at: None,
                works: Vec::new(),
                instead: Vec::new(),
            })
        }

        fn known(&self) -> Known {
            let mut known = Known::of(self.works.clone(), self.lines.clone());
            known.unread.clone_from(&self.unread);
            known.closed.clone_from(&self.closed);
            for id in self.items.keys().chain(self.renamed.keys()) {
                let now = self.renamed.get(id).unwrap_or(id);
                let below = self.below.get(now).into_iter().flatten();
                let counted = std::iter::once(now).chain(below);
                let settled = Settled {
                    now: now.split_once(':').unwrap().1.to_string(),
                    counted: if self.lost.contains(id) {
                        Vec::new()
                    } else {
                        counted.map(|id| self.items[id].clone()).collect()
                    },
                    not_read: self.lost.get(id).map(|id| unread(id)).into_iter().collect(),
                };
                let (repository, item) = id.split_once(':').unwrap();
                let key = (repository.to_string(), item.to_string());
                known.items.insert(key, settled);
            }
            known
        }
    }

    fn play(steps: &[Step]) {
        let mut world = World::default();
        for (n, step) in steps.iter().enumerate() {
            let at: DateTime<Utc> = "2026-12-26T10:00:00Z".parse().unwrap();
            let now = at + chrono::TimeDelta::minutes(i64::try_from(n).unwrap());
            match step.clone() {
                Opens(id, numbers) => world.works.push((
                    numbers.iter().map(ToString::to_string).collect(),
                    Work {
                        repository: "app".into(),
                        id: id.into(),
                        title: None,
                        kind: Some("build".into()),
                        state: WorkState::Open,
                        has_delivered: false,
                        non_implementing: false,
                        ended_at: None,
                        moved_at: Some(now),
                    },
                )),
                Delivers(id) | Ends(id) | Withdrawn(id) => {
                    let work = world.work(id);
                    work.state = match step {
                        Withdrawn(_) => WorkState::Withdrawn,
                        _ => WorkState::Closed,
                    };
                    work.has_delivered = matches!(step, Delivers(_));
                    work.ended_at = Some(now);
                    work.moved_at = Some(now);
                }
                Says(repository, number, content) => {
                    let mut event = json!({
                        "schema": 1, "kind": "directive_event", "at": now, "actor": {"agent_id": "ada"},
                        "event_id": ulid::Ulid::new().to_string(), "directive": number
                    });
                    let said = serde_json::to_value(content).unwrap();
                    let said = said.as_object().unwrap().clone();
                    event.as_object_mut().unwrap().extend(said);
                    world.lines.push(Line {
                        repository: repository.into(),
                        event: serde_json::from_value(event).unwrap(),
                    });
                }
                Item(id, state) => {
                    let item = world.item(id);
                    item.state = state;
                    item.built_at = (state == ItemState::Built).then_some(now);
                }
                Surveyed(id) => {
                    let item = world.item(id);
                    item.state = ItemState::Built;
                    item.built_at = None;
                }
                Below(above, id) => {
                    world.item(above);
                    world.item(id);
                    let below = world.below.entry(above.into()).or_default();
                    below.push(id.into());
                }
                Renamed(from, to) => {
                    let mut item = world.items.remove(from).unwrap();
                    item.id = to.split_once(':').unwrap().1.into();
                    world.items.insert(to.into(), item);
                    world.renamed.insert(from.into(), to.into());
                }
                Lost(id) => {
                    world.item(id);
                    world.lost.insert(id.into());
                }
                NotReady(repository) => world.unread.push(unread(repository)),
                Closed(repository, number) => {
                    let named = world.closed.entry(number.into()).or_default();
                    named.insert(repository.into());
                }
                Is(number, wanted) => {
                    let known = world.known();
                    let judged = known.judge(number);
                    assert_eq!(judged.state, wanted, "{number} after {:#?}", &steps[..=n]);
                }
            }
        }
    }

    /// Every sequence of the review of the brief that gave a wrong state, by the number of its finding, and the state a reader
    /// expects.
    #[test]
    fn directives_state_01_each_sequence_of_the_review_gives_the_state_a_reader_expects() {
        let (a, b) = ("app:d#a", "app:d#b");
        let rows: Vec<(&str, Vec<Step>)> = vec![
            (
                "1_1: the work on one of two items ends, and the other is not built",
                vec![
                    Item(a, ItemState::Open),
                    Item(b, ItemState::Open),
                    Says("app", "41/1", into(&["d#a", "d#b"])),
                    Opens("w", &["41/1"]),
                    Is("41/1", InWork),
                    Delivers("w"),
                    Item(a, ItemState::Built),
                    Is("41/1", SettledState),
                    Item(b, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "1_2: what a work finished requires verification and can be opened again",
                vec![
                    Opens("w", &["41/1"]),
                    Delivers("w"),
                    Is("41/1", NeedsVerification),
                    Says("app", "41/1", reopened()),
                    Is("41/1", Open),
                    Opens("v", &["41/1"]),
                    Delivers("v"),
                    Is("41/1", NeedsVerification),
                    Says(
                        "app",
                        "41/1",
                        DirectiveContent::Done {
                            evidence: "acme/app#42".into(),
                            work: Some("v".into()),
                        },
                    ),
                    Is("41/1", Done),
                ],
            ),
            (
                "1_2: open after settled and answered brings nothing back",
                vec![
                    Item(a, ItemState::Open),
                    Says("app", "41/1", into(&["d#a"])),
                    Says("app", "41/1", answered()),
                    Is("41/1", Answered),
                    Says("app", "41/1", reopened()),
                    Is("41/1", Open),
                    Item(a, ItemState::Built),
                    Is("41/1", Open),
                ],
            ),
            (
                "1_3: a work that was open before the line delivers after it",
                vec![
                    Opens("w", &["41/1"]),
                    Says("app", "41/1", nothing()),
                    Is("41/1", InWork),
                    Delivers("w"),
                    Is("41/1", NeedsVerification),
                ],
            ),
            (
                "1_3: a work that ended before the line changes nothing",
                vec![
                    Opens("w", &["41/1"]),
                    Delivers("w"),
                    Says("app", "41/1", nothing()),
                    Is("41/1", Nothing),
                ],
            ),
            (
                "1_4: a whole is not done while a part (including an unmentioned lower-indexed part) is open",
                vec![
                    Opens("part", &["41/2"]),
                    Withdrawn("part"),
                    Opens("whole", &["41"]),
                    Delivers("whole"),
                    Is("41/2", Open),
                    Is("41", Open),
                    Says("app", "41/2", nothing()),
                    // 41/1 was never opened or settled, so 41 stays open despite 41/2 being nothing and whole delivered
                    Is("41", Open),
                    Says("app", "41/1", nothing()),
                    Is("41", NeedsVerification),
                ],
            ),
            (
                "1_5: a line on the whole holds for its parts",
                vec![
                    Says("app", "41", nothing()),
                    Is("41/1", Nothing),
                    Is("41/2", Nothing),
                ],
            ),
            (
                "1_5: a line on a part outweighs an open work on the whole",
                vec![
                    Opens("whole", &["41"]),
                    Says("app", "41/2", answered()),
                    Is("41/2", Answered),
                    Is("41/1", InWork),
                ],
            ),
            (
                "1_6: items of two repositories count together",
                vec![
                    Item("app:d#login", ItemState::Open),
                    Item("api:d#login", ItemState::Open),
                    Says("app", "41/1", into(&["d#login"])),
                    Says("api", "41/1", into(&["d#login"])),
                    Item("api:d#login", ItemState::Built),
                    Is("41/1", SettledState),
                    Item("app:d#login", ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "1_7: an item that was built before makes nothing done",
                vec![
                    Item(a, ItemState::Built),
                    Says("app", "41/1", into(&["d#a"])),
                    Is("41/1", SettledState),
                    Item(a, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "1_8: a chapter counts what is below it",
                vec![
                    Below("app:d#chapter", a),
                    Below("app:d#chapter", b),
                    Says("app", "41/1", into(&["d#chapter"])),
                    Item("app:d#chapter", ItemState::Built),
                    Is("41/1", SettledState),
                    Item(a, ItemState::Built),
                    Item(b, ItemState::Deferred),
                    Is("41/1", SettledState),
                    Item(b, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "1_9: nobody is at it, and a repository was not read",
                vec![NotReady("api"), Is("41/1", Unknown)],
            ),
            (
                "1_10: a repository the caller may not read names it",
                vec![
                    Closed("secret", "41/1"),
                    Is("41/1", Unknown),
                    Is("41/2", Open),
                    Opens("w", &["41/1"]),
                    Is("41/1", InWork),
                ],
            ),
            (
                "1_11: done here, and a repository was not read",
                vec![
                    Opens("w", &["41/1"]),
                    Delivers("w"),
                    NotReady("api"),
                    Is("41/1", Unknown),
                    Opens("v", &["41/1"]),
                    Is("41/1", InWork),
                ],
            ),
            (
                "2_1: a later word on the whole reaches a settled part",
                vec![
                    Item(a, ItemState::Open),
                    Says("app", "41/2", into(&["d#a"])),
                    Says("app", "41", nothing()),
                    Is("41/2", Nothing),
                    Is("41", Nothing),
                ],
            ),
            (
                "2_1: the whole is opened again, and so is a part that was done",
                vec![
                    Opens("w", &["41/1"]),
                    Delivers("w"),
                    Says("app", "41", reopened()),
                    Is("41/1", Open),
                    Is("41", Open),
                ],
            ),
            (
                "2_1: a part that was opened again is in work with the whole",
                vec![
                    Says("app", "41/2", reopened()),
                    Opens("w", &["41"]),
                    Is("41/2", InWork),
                    Is("41", InWork),
                ],
            ),
            (
                "2_1: a work that was withdrawn or a study leaves a part to its whole",
                vec![
                    Opens("w", &["41/2"]),
                    Withdrawn("w"),
                    Opens("study", &["41/2"]),
                    Ends("study"),
                    Is("41/2", Open),
                    Opens("whole", &["41"]),
                    Is("41/2", InWork),
                    Delivers("whole"),
                    Is("41/2", Open),
                ],
            ),
            (
                "2_2: a part nobody can say anything of is heard by the whole",
                vec![
                    Opens("w", &["41"]),
                    Delivers("w"),
                    Closed("secret", "41/2"),
                    Is("41/2", Unknown),
                    Is("41", Unknown),
                ],
            ),
            (
                "2_2: an item whose lines lead in a circle",
                vec![
                    Lost(a),
                    Says("app", "41/2", into(&["d#a"])),
                    Opens("w", &["41"]),
                    Delivers("w"),
                    Is("41/2", Unknown),
                    Is("41", Unknown),
                ],
            ),
            (
                "2_2: a repository the caller may not read names the whole",
                vec![Closed("secret", "41"), Is("41/1", Unknown)],
            ),
            (
                "2_3: a number that ends like a part and has parts of its own",
                vec![
                    Opens("part", &["board/41/2"]),
                    Withdrawn("part"),
                    Opens("w", &["board/41"]),
                    Delivers("w"),
                    Is("board/41", Open),
                    Is("board", Open),
                ],
            ),
            (
                "2_4: each named item asks for something built since",
                vec![
                    Item(a, ItemState::Built),
                    Item(b, ItemState::Open),
                    Says("app", "41/1", into(&["d#a", "d#b"])),
                    Item(b, ItemState::Built),
                    Is("41/1", SettledState),
                ],
            ),
            (
                "2_4: of a chapter one new section is enough",
                vec![
                    Below("app:d#chapter", a),
                    Below("app:d#chapter", b),
                    Item("app:d#chapter", ItemState::Built),
                    Item(a, ItemState::Built),
                    Says("app", "41/1", into(&["d#chapter"])),
                    Is("41/1", SettledState),
                    Item(b, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "2_5: a survey that lists an item after the line builds nothing, and a work does",
                vec![
                    Item(a, ItemState::Open),
                    Says("app", "41/1", into(&["d#a"])),
                    Surveyed(a),
                    Is("41/1", SettledState),
                    Item(a, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "2_6: of two rows that fit the first counts",
                vec![
                    Item(a, ItemState::Open),
                    Lost(b),
                    Says("app", "41/1", into(&["d#a", "d#b"])),
                    Item(a, ItemState::Built),
                    Is("41/1", Unknown),
                    Item(a, ItemState::InWork),
                    Is("41/1", InWork),
                ],
            ),
            (
                "2_7: a settled line before a word of another kind counts no more, whichever repository has it",
                vec![
                    Item("app:d#login", ItemState::Open),
                    Item("api:d#login", ItemState::Open),
                    Says("app", "41/1", into(&["d#login"])),
                    Says("app", "41/1", answered()),
                    Says("api", "41/1", into(&["d#login"])),
                    Item("api:d#login", ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "3_2: a chapter with nothing to build and sections that were built before is settled",
                vec![
                    Below("app:d#chapter", a),
                    Item("app:d#chapter", ItemState::Note),
                    Item(a, ItemState::Built),
                    Says("app", "41/1", into(&["d#chapter"])),
                    Is("41/1", SettledState),
                    Item(a, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "3_3: settled again with one item more, the first keeps its time",
                vec![
                    Item(a, ItemState::Open),
                    Item(b, ItemState::Open),
                    Says("app", "41/1", into(&["d#a"])),
                    Item(a, ItemState::Built),
                    Says("app", "41/1", into(&["d#a", "d#b"])),
                    Is("41/1", SettledState),
                    Item(b, ItemState::Built),
                    Is("41/1", Done),
                ],
            ),
            (
                "3_3: a line between that does not name it begins the row again",
                vec![
                    Item(a, ItemState::Open),
                    Item(b, ItemState::Open),
                    Says("app", "41/1", into(&["d#a"])),
                    Item(a, ItemState::Built),
                    Item(b, ItemState::Built),
                    Says("app", "41/1", into(&["d#b"])),
                    Item(b, ItemState::Built),
                    Is("41/1", Done),
                    Says("app", "41/1", into(&["d#a"])),
                    Is("41/1", SettledState),
                ],
            ),
        ];
        for (name, steps) in rows {
            println!("{name}");
            play(&steps);
        }
    }

    #[test]
    fn directives_state_02_the_table_of_the_settled_items_takes_the_first_row_that_fits() {
        use ItemState as I;
        let (a, b) = ("app:d#a", "app:d#b");
        for (states, wanted) in [
            ([I::InWork, I::Open], InWork),
            ([I::Dropped, I::Dropped], Open),
            ([I::Dropped, I::Note], Nothing),
            ([I::Note, I::Note], Nothing),
            ([I::Built, I::Dropped], Done),
            ([I::Built, I::Note], Done),
            ([I::Built, I::Built], Done),
            ([I::Built, I::Deferred], SettledState),
            ([I::Built, I::Open], SettledState),
            ([I::Open, I::Dropped], SettledState),
        ] {
            play(&[
                Item(a, I::Open),
                Item(b, I::Open),
                Says("app", "41", into(&["d#a", "d#b"])),
                Item(a, states[0]),
                Item(b, states[1]),
                Is("41", wanted),
            ]);
        }
    }

    #[test]
    fn directives_state_03_of_two_repositories_the_later_line_wins_and_one_repository_replaces_its_own()
     {
        let (a, b) = ("app:d#a", "app:d#b");
        play(&[
            Item(a, ItemState::Open),
            Item(b, ItemState::Open),
            Says("app", "41", nothing()),
            Says("api", "41", answered()),
            Is("41", Answered),
            Says("app", "41", into(&["d#a"])),
            Says("app", "41", into(&["d#b"])),
            Item(b, ItemState::Built),
            Is("41", Done),
        ]);
    }

    #[test]
    fn directives_state_06_of_two_lines_of_one_moment_the_one_with_the_later_record_id_counts() {
        let line = |repository: &str, id: &str, said: serde_json::Value| {
            let mut event = json!({
                "schema": 1, "kind": "directive_event", "at": "2026-12-26T10:00:00Z", "actor": {"agent_id": "ada"},
                "event_id": id, "directive": "41"
            });
            let said = said.as_object().unwrap().clone();
            event.as_object_mut().unwrap().extend(said);
            Line {
                repository: repository.into(),
                event: serde_json::from_value(event).unwrap(),
            }
        };
        let answered = json!({"event": "answered", "decision": "#12"});
        let nothing = json!({"event": "nothing", "reason": "it is so"});
        let (first, second) = ("01KDC7J3000000000000000001", "01KDC7J3000000000000000002");
        for (app, api, wanted) in [(first, second, Nothing), (second, first, Answered)] {
            let mut lines = vec![
                line("app", app, answered.clone()),
                line("api", api, nothing.clone()),
            ];
            for _ in 0..2 {
                let known = Known::of(Vec::new(), lines.clone());
                assert_eq!(known.judge("41").state, wanted);
                lines.reverse();
            }
        }
    }

    #[test]
    fn directives_state_07_a_whole_says_what_of_its_parts_was_not_read() {
        let mut world = World::default();
        world.item("app:d#a");
        world.lost.insert("app:d#a".into());
        let of_part = |number: &str| {
            let event = json!({
                "schema": 1, "kind": "directive_event", "at": "2026-12-26T10:00:00Z", "actor": {"agent_id": "ada"},
                "event_id": ulid::Ulid::new().to_string(), "directive": number, "event": "settled", "into": ["d#a"]
            });
            Line {
                repository: "app".into(),
                event: serde_json::from_value(event).unwrap(),
            }
        };
        world.lines = vec![of_part("41/1"), of_part("41/2")];
        let mut known = world.known();
        let judged = known.judge("41");
        assert_eq!(judged.state, Unknown);
        assert_eq!(judged.not_read, [&unread("app:d#a")], "once for both parts");
        // what was not read of the whole repository is said once too
        known.unsure.insert("app".into(), vec![unread("app")]);
        let judged = known.judge("41");
        assert_eq!(judged.not_read, [&unread("app"), &unread("app:d#a")]);
        for item in known.items.values_mut() {
            item.not_read.clear();
        }
        assert_eq!(known.judge("41/1").state, Unknown);
    }

    #[test]
    fn directives_state_04_an_item_with_another_name_is_the_same_item_when_it_is_settled_again() {
        play(&[
            Item("app:d#old", ItemState::Open),
            Says("app", "41", into(&["d#old"])),
            Item("app:d#old", ItemState::Built),
            Renamed("app:d#old", "app:d#new"),
            Is("41", Done),
            Says("app", "41", into(&["d#new"])),
            Is("41", Done),
        ]);
    }

    #[test]
    fn directives_state_05_the_answer_names_what_decides_and_what_does_not() {
        let mut world = World::default();
        let at: DateTime<Utc> = "2026-12-26T10:00:00Z".parse().unwrap();
        for (id, number, state, has_delivered) in [
            ("whole", "41", WorkState::Closed, true),
            ("part", "41/2", WorkState::Closed, true),
            ("study", "41/2", WorkState::Closed, false),
            ("gone", "41/2", WorkState::Withdrawn, false),
        ] {
            let work = Work {
                repository: "app".into(),
                id: id.into(),
                title: None,
                kind: None,
                state,
                has_delivered,
                non_implementing: false,
                ended_at: Some(at),
                moved_at: Some(at),
            };
            world.works.push((vec![number.into()], work));
        }
        let known = world.known();
        let judged = known.judge("41/2");
        let ids = |works: &[&Work]| works.iter().map(|work| work.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            (judged.state, ids(&judged.works)),
            (NeedsVerification, vec!["part".to_string()])
        );
        let beside: Vec<(&str, &str)> = judged
            .beside
            .iter()
            .map(|(number, work)| (*number, work.id.as_str()))
            .collect();
        assert_eq!(
            beside,
            [("41/2", "study"), ("41/2", "gone"), ("41", "whole")]
        );
        assert_eq!(judged.moved_at, Some(at));
        // a part nobody named is open, and the work on the whole is shown
        let judged = known.judge("41/1");
        assert_eq!((judged.state, judged.beside.len()), (Open, 1));
        // the tenth part comes after the second
        world.works[0].0 = vec!["41/10".into()];
        let known = world.known();
        let judged = known.judge("41");
        let parts: Vec<&str> = judged.parts.iter().map(|(part, _)| *part).collect();
        assert_eq!(parts, ["41/2", "41/10"]);
    }

    #[test]
    fn directives_083_closed_work_needs_verification_and_authoritative_lines_win_over_open_works() {
        // 1. Answered / Done / Standing take precedence over open linked works; open works move to `beside`.
        play(&[
            Opens("w1", &["50"]),
            Is("50", InWork),
            Says("app", "50", answered()),
            Is("50", Answered),
            Says("app", "50", reopened()),
            Is("50", InWork),
            Says(
                "app",
                "50",
                DirectiveContent::Done {
                    evidence: "acme/app#99".into(),
                    work: None,
                },
            ),
            Is("50", Done),
            Says(
                "app",
                "50",
                DirectiveContent::Standing {
                    enforced_by: "lint:rule-1".into(),
                    reason: Some("checked in CI".into()),
                },
            ),
            Is("50", Standing),
        ]);

        // 2. ExcludeWork removes a wrongly-linked closed or open work from counting.
        play(&[
            Opens("wrong", &["51"]),
            Delivers("wrong"),
            Is("51", NeedsVerification),
            Says(
                "app",
                "51",
                DirectiveContent::ExcludeWork {
                    work: "wrong".into(),
                    repository: None,
                    reason: "unrelated triage work".into(),
                },
            ),
            Is("51", Open),
        ]);

        // 3. NeedsVerification on a part blocks the whole from Done.
        play(&[
            Says(
                "app",
                "52/1",
                DirectiveContent::Done {
                    evidence: "acme/app#10".into(),
                    work: None,
                },
            ),
            Opens("p2", &["52/2"]),
            Delivers("p2"),
            Is("52/2", NeedsVerification),
            Is("52", NeedsVerification),
            Says(
                "app",
                "52/2",
                DirectiveContent::Done {
                    evidence: "acme/app#11".into(),
                    work: Some("p2".into()),
                },
            ),
            Is("52/2", Done),
            Is("52", Open), // whole itself has no own done line; parts are both done
        ]);

        // 4. Non-implementing works stay in beside and never advance directive state.
        let mut world = World::default();
        let at: DateTime<Utc> = "2026-12-26T10:00:00Z".parse().unwrap();
        world.works.push((
            vec!["53".into()],
            Work {
                repository: "app".into(),
                id: "triage-1".into(),
                title: None,
                kind: Some("fix".into()),
                state: WorkState::Closed,
                has_delivered: true,
                non_implementing: true,
                ended_at: Some(at),
                moved_at: Some(at),
            },
        ));
        let known = world.known();
        let judged = known.judge("53");
        assert_eq!(judged.state, Open);
        assert!(judged.works.is_empty());
        assert_eq!(judged.beside.len(), 1);
    }
}
