//! The state of a milestone, computed from what it names. It reads nothing: what there is to know of an item, a work, a
//! subject, a change and a tag is given to it.
//!
//! What is counted is the first of these that the milestone names:
//!
//! | counted | done when |
//! |---|---|
//! | items, a named section or screen with all below it but scenarios | nothing is open, in work or deferred, and one or more is built |
//! | subjects and changes | one or more, and all are shipped |
//! | works and chains (including works bound directly via `--milestone`), those withdrawn apart | one or more, and all are closed |
//! | a release | its tag is there |
//! | nothing | never |
//!
//! A milestone that is not done is `in_progress` when something counted was begun or finished, else `planned`. It is `unknown`
//! when something it names could not be read; the sum then holds what was read.

use std::collections::{BTreeSet, HashMap, HashSet};

use canon_model::SubjectStatus;
use canon_model::work_event::WorkState;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::document::{Links, Release};
use crate::items::{Fate, Ground, ItemState, Judged, Lines, Ref};
use crate::works::compare::ItemRef;
use crate::works::items::{Item, SCENARIOS, is_issue};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MilestoneState {
    Planned,
    InProgress,
    Done,
    Unknown,
}

impl MilestoneState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            MilestoneState::Planned => "planned",
            MilestoneState::InProgress => "in_progress",
            MilestoneState::Done => "done",
            MilestoneState::Unknown => "unknown",
        }
    }
}

/// How many items are counted, and how many are in each of the six states. The six add up to `named`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemSum {
    pub named: usize,
    pub built: usize,
    pub in_work: usize,
    pub open: usize,
    pub deferred: usize,
    pub dropped: usize,
    pub note: usize,
}

/// Conservation-of-total progress breakdown for a milestone.
///
/// Invariant: `done + in_progress + open + deferred + dropped + unverified + unknown == total`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneProgress {
    pub done: usize,
    pub in_progress: usize,
    pub open: usize,
    pub deferred: usize,
    pub dropped: usize,
    pub unverified: usize,
    pub unknown: usize,
    pub total: usize,
    /// Integer completion percentage (`0..=100`) over non-dropped scope; absent when active scope is 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pct: Option<u8>,
}

/// Derive a conservation-of-total [`MilestoneProgress`] from a milestone [`Judgement`].
pub(crate) fn progress_of(judgement: &Judgement) -> MilestoneProgress {
    let mut progress = MilestoneProgress::default();
    match &judgement.counted {
        Counted::Items(sum) => {
            progress.done = sum.built;
            progress.in_progress = sum.in_work;
            progress.open = sum.open;
            progress.deferred = sum.deferred;
            progress.dropped = sum.dropped + sum.note;
            progress.unknown = judgement.not_read.len();
        }
        Counted::Works { named, finished } => {
            progress.done = *finished;
            progress.in_progress = named.saturating_sub(*finished);
            progress.unknown = judgement.not_read.len();
        }
        Counted::Subjects { named, shipped } => {
            let unverified = judgement
                .left
                .iter()
                .filter(|left| {
                    matches!(
                        left,
                        Left::Subject {
                            status: SubjectStatus::Adopted | SubjectStatus::Hotfixed,
                            ..
                        }
                    )
                })
                .count();
            let in_progress = judgement
                .left
                .iter()
                .filter(|left| {
                    matches!(
                        left,
                        Left::Subject {
                            status: SubjectStatus::Building | SubjectStatus::Verifying,
                            ..
                        }
                    )
                })
                .count();
            let remaining = named.saturating_sub(*shipped);
            progress.done = *shipped;
            progress.unverified = unverified.min(remaining);
            progress.in_progress = in_progress.min(remaining.saturating_sub(progress.unverified));
            progress.open = remaining.saturating_sub(progress.unverified + progress.in_progress);
            progress.unknown = judgement.not_read.len();
        }
        Counted::Release { exists, .. } => {
            if !judgement.not_read.is_empty() {
                progress.unknown = 1;
            } else if *exists {
                progress.done = 1;
            } else {
                progress.open = 1;
            }
        }
        Counted::Nothing => {}
    }
    progress.total = progress.done
        + progress.in_progress
        + progress.open
        + progress.deferred
        + progress.dropped
        + progress.unverified
        + progress.unknown;
    let active = progress.total.saturating_sub(progress.dropped);
    progress.pct = (active > 0).then(|| {
        let raw = progress.done.saturating_mul(100) / active;
        u8::try_from(raw.min(100)).unwrap_or(100)
    });
    progress
}

/// What the state of a milestone was counted from, and how much of it there is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Counted {
    Items(ItemSum),
    /// Works and chains, those withdrawn apart.
    Works {
        named: usize,
        finished: usize,
    },
    /// Subjects and changes.
    Subjects {
        named: usize,
        shipped: usize,
    },
    Release {
        tag: String,
        exists: bool,
    },
    Nothing,
}

/// Something a milestone names that could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Unread {
    pub name: String,
    pub reason: String,
}

/// One thing that is counted and not finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Left {
    /// An item that is open, in work or deferred, with what its state stands on.
    Item {
        id: String,
        /// Absent for one that is in no file any more.
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        state: ItemState,
        grounds: Vec<Ground>,
    },
    Work {
        id: String,
        /// The repository it was opened in; absent for the milestone's own.
        #[serde(skip_serializing_if = "Option::is_none")]
        repository: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    Subject {
        id: String,
        status: SubjectStatus,
    },
    Change {
        id: String,
    },
    Release {
        tag: String,
    },
}

/// What is known of one work a milestone or an item names.
#[derive(Debug, Clone)]
pub(crate) struct WorkSeen {
    pub(crate) id: String,
    /// `None` for the repository of the milestone.
    pub(crate) repository: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) state: WorkState,
    /// Whether it is open and waits for something, for an answer, or for another work that blocks it.
    pub(crate) blocked: bool,
    /// The items of this repository it is about.
    pub(crate) about: Vec<String>,
}

/// What is known of one change a milestone names.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChangeSeen {
    pub(crate) shipped: bool,
    /// Whether a subject of it is being built or verified.
    pub(crate) started: bool,
}

/// The items there are, by what is right below each. A scenario is below an item only as the ground of its state.
pub(crate) struct Tree<'i> {
    /// Whether `issues` is a source of items here; else an `issues#<number>` is one of the git host.
    issue_source: bool,
    titles: HashMap<&'i str, &'i str>,
    below: HashMap<&'i str, Vec<&'i str>>,
}

impl<'i> Tree<'i> {
    pub(crate) fn of(items: &'i [Item], issue_source: bool) -> Tree<'i> {
        let mut tree = Tree {
            issue_source,
            titles: HashMap::with_capacity(items.len()),
            below: HashMap::new(),
        };
        for item in items {
            tree.titles.insert(&item.id, &item.title);
            if item.source != SCENARIOS {
                for above in &item.above {
                    tree.below.entry(above).or_default().push(&item.id);
                }
            }
        }
        tree
    }
}

/// What a milestone is judged from.
pub(crate) struct Known<'k> {
    /// The name of the repository of the roadmap.
    pub(crate) here: &'k str,
    pub(crate) tree: Tree<'k>,
    pub(crate) lines: &'k Lines,
    pub(crate) judged: &'k dyn Fn(&str) -> Judged,
    /// What was not read, so that no state of an item can be sure.
    pub(crate) unread: Vec<Unread>,
    pub(crate) work: &'k dyn Fn(&str) -> Option<WorkSeen>,
    /// Whether the works of every repository were read, so that an id that no work has is none.
    pub(crate) every_work_read: bool,
    pub(crate) subject: &'k dyn Fn(&str) -> Option<SubjectStatus>,
    pub(crate) change: &'k dyn Fn(&str) -> Option<ChangeSeen>,
    /// How many repositories the caller may not read, when an open work of one of them is about the item.
    pub(crate) held_closed: &'k dyn Fn(&str) -> Option<usize>,
    /// Whether the tag is there; `None` where tags are not read, on a canon server.
    pub(crate) has_tag: &'k dyn Fn(&str) -> Option<bool>,
}

/// The state of one milestone and what it stands on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Judgement {
    pub(crate) state: MilestoneState,
    pub(crate) counted: Counted,
    pub(crate) left: Vec<Left>,
    /// The counted works that are blocked.
    pub(crate) blocked: Vec<String>,
    pub(crate) not_looked_at_since: Vec<Ref>,
    pub(crate) not_read: Vec<Unread>,
    /// How many repositories the caller may not read, when an open work of one of them is about a counted item.
    pub(crate) closed_repositories: Option<usize>,
}

/// What one kind of counting found.
struct Tally {
    counted: Counted,
    done: bool,
    started: bool,
    left: Vec<Left>,
    blocked: BTreeSet<String>,
    not_looked_at_since: BTreeSet<Ref>,
    not_read: Vec<Unread>,
    closed_repositories: Option<usize>,
}

impl Tally {
    fn new(counted: Counted) -> Tally {
        Tally {
            counted,
            done: false,
            started: false,
            left: Vec::new(),
            blocked: BTreeSet::new(),
            not_looked_at_since: BTreeSet::new(),
            not_read: Vec::new(),
            closed_repositories: None,
        }
    }

    fn judgement(self) -> Judgement {
        let state = if !self.not_read.is_empty()
            || self.closed_repositories.is_some()
            || matches!(self.counted, Counted::Nothing)
        {
            MilestoneState::Unknown
        } else if self.done {
            MilestoneState::Done
        } else if self.started {
            MilestoneState::InProgress
        } else {
            MilestoneState::Planned
        };
        Judgement {
            state,
            counted: self.counted,
            left: self.left,
            blocked: self.blocked.into_iter().collect(),
            not_looked_at_since: self.not_looked_at_since.into_iter().collect(),
            not_read: self.not_read,
            closed_repositories: self.closed_repositories,
        }
    }
}

fn unread(name: &str, reason: impl Into<String>) -> Unread {
    Unread {
        name: name.to_string(),
        reason: reason.into(),
    }
}

/// The state of the milestone that names `links`.
pub(crate) fn judge(links: &Links, known: &Known<'_>) -> Judgement {
    if !links.items.is_empty() {
        let mut tally = items(&links.items, known);
        if let Some(work_tally) = works(links, known) {
            tally.started |= work_tally.started;
            tally.blocked.extend(work_tally.blocked);
            tally
                .not_looked_at_since
                .extend(work_tally.not_looked_at_since);
            for unread in work_tally.not_read {
                if !tally.not_read.contains(&unread) {
                    tally.not_read.push(unread);
                }
            }
            if !work_tally.left.is_empty() {
                tally.done = false;
                for left in work_tally.left {
                    if !tally.left.contains(&left) {
                        tally.left.push(left);
                    }
                }
            }
        }
        return tally.judgement();
    }
    if !links.canon.is_empty() || !links.changes.is_empty() {
        return subjects(links, known).judgement();
    }
    if let Some(tally) = works(links, known) {
        return tally.judgement();
    }
    match &links.release {
        Some(release) => tagged(release, known).judgement(),
        None => Tally::new(Counted::Nothing).judgement(),
    }
}

/// The items that names count: each followed to where the lines say it went, with all that is below it.
#[derive(Default)]
struct Counting {
    counted: Vec<String>,
    seen: HashSet<String>,
    not_read: Vec<Unread>,
}

impl Counting {
    /// Counts the item `id` of this repository, which is named as `name`.
    fn add(
        &mut self,
        name: &str,
        id: String,
        (tree, lines): (&Tree<'_>, &Lines),
        is_dropped: &dyn Fn(&str) -> bool,
    ) {
        let targets = match lines.fate(&id) {
            Fate::Here => vec![id],
            Fate::Same(to) | Fate::Became(to) => vec![to],
            Fate::Split(parts) => parts,
            Fate::Dropped { .. } => vec![lines.end(&id).unwrap_or(id)],
            Fate::Unknown => {
                self.not_read.push(unread(
                    name,
                    "the lines about it lead back to where they began",
                ));
                return;
            }
        };
        for target in targets {
            if !tree.titles.contains_key(target.as_str()) {
                // an issue of the git host is counted unlooked: the works about it say what became of it
                let is_of_host = !tree.issue_source && is_issue(&target);
                if !is_of_host && !is_dropped(&target) {
                    self.not_read
                        .push(unread(&target, "there is no item with this id"));
                } else if self.seen.insert(target.clone()) {
                    self.counted.push(target);
                }
                continue;
            }
            let mut open = vec![target.as_str()];
            while let Some(at) = open.pop() {
                if self.seen.insert(at.to_string()) {
                    self.counted.push(at.to_string());
                    let below = tree.below.get(at).into_iter().flatten();
                    open.extend(below.rev().copied());
                }
            }
        }
    }
}

/// What the item `id` counts, as a milestone that names it does: itself and all that is below it but scenarios, each under the
/// id it has now, and what of it could not be read.
pub(crate) fn count(
    id: &str,
    tree: &Tree<'_>,
    lines: &Lines,
    is_dropped: &dyn Fn(&str) -> bool,
) -> (Vec<String>, Vec<Unread>) {
    let mut counting = Counting::default();
    counting.add(id, id.to_string(), (tree, lines), is_dropped);
    (counting.counted, counting.not_read)
}

/// The items `named` counts.
pub(crate) fn counted_items(named: &[String], known: &Known<'_>) -> (Vec<String>, Vec<Unread>) {
    let mut counting = Counting::default();
    let is_dropped = |id: &str| (known.judged)(id).state == ItemState::Dropped;
    for name in named {
        let item = ItemRef::parse(name, known.here);
        if item.repository == known.here {
            counting.add(name, item.item, (&known.tree, known.lines), &is_dropped);
        } else {
            counting.not_read.push(unread(
                name,
                "an item of another repository: its lines and scenarios are not read here",
            ));
        }
    }
    (counting.counted, counting.not_read)
}

fn items(named: &[String], known: &Known<'_>) -> Tally {
    let (counted, mut not_read) = counted_items(named, known);
    not_read.extend(known.unread.iter().cloned());
    let mut sum = ItemSum {
        named: counted.len(),
        ..ItemSum::default()
    };
    let mut tally = Tally::new(Counted::Nothing);
    for id in counted {
        let judged = (known.judged)(&id);
        tally.not_looked_at_since.extend(judged.not_looked_at_since);
        // no work changes what was dropped or has nothing to build
        if !matches!(judged.state, ItemState::Dropped | ItemState::Note) {
            tally.closed_repositories = tally
                .closed_repositories
                .or_else(|| (known.held_closed)(&id));
        }
        *match judged.state {
            ItemState::Built => &mut sum.built,
            ItemState::InWork => &mut sum.in_work,
            ItemState::Open => &mut sum.open,
            ItemState::Deferred => &mut sum.deferred,
            ItemState::Dropped => &mut sum.dropped,
            ItemState::Note => &mut sum.note,
        } += 1;
        if judged.state == ItemState::InWork {
            for ground in &judged.grounds {
                if let Ground::Work { id, .. } = ground
                    && (known.work)(id).is_some_and(|work| work.blocked)
                {
                    tally.blocked.insert(id.clone());
                }
            }
        }
        if matches!(
            judged.state,
            ItemState::InWork | ItemState::Open | ItemState::Deferred
        ) {
            tally.left.push(Left::Item {
                title: known.tree.titles.get(id.as_str()).map(ToString::to_string),
                id,
                state: judged.state,
                grounds: judged.grounds,
            });
        }
    }
    tally.done = sum.open + sum.in_work + sum.deferred == 0 && sum.built > 0;
    tally.started = sum.built + sum.in_work > 0;
    tally.counted = Counted::Items(sum);
    tally.not_read = not_read;
    tally
}

/// The works and chains of a milestone; `None` when it names no work: no member of `works`, and no chain that is one or may
/// be one.
fn works(links: &Links, known: &Known<'_>) -> Option<Tally> {
    let mut found: Vec<WorkSeen> = Vec::new();
    let mut not_read = Vec::new();
    let named = links.works.iter().map(|name| (name, false));
    let chains = links.chains.iter().map(|name| (name, true));
    for (name, is_chain) in named.chain(chains) {
        match (known.work)(name) {
            Some(work) => {
                let is_same =
                    |held: &WorkSeen| held.id == work.id && held.repository == work.repository;
                if !found.iter().any(is_same) {
                    found.push(work);
                }
            }
            // a chain that was never brought in is no work
            None if is_chain && known.every_work_read => {}
            None => not_read.push(unread(
                name,
                "no one work of the repositories that were read has this id",
            )),
        }
    }
    if links.works.is_empty() && found.is_empty() && not_read.is_empty() {
        return None;
    }
    let mut tally = Tally::new(Counted::Nothing);
    let (mut named, mut finished) = (0, 0);
    for work in found {
        if work.state == WorkState::Withdrawn {
            continue;
        }
        named += 1;
        for item in &work.about {
            let went = match known.lines.fate(item) {
                Fate::Same(to) | Fate::Became(to) => vec![to],
                Fate::Split(parts) => parts,
                Fate::Here | Fate::Dropped { .. } | Fate::Unknown => Vec::new(),
            };
            for item in std::iter::once(item).chain(&went) {
                let waiting = (known.judged)(item).not_looked_at_since.into_iter();
                tally.not_looked_at_since.extend(
                    waiting.filter(|held| matches!(held, Ref::Work { id, .. } if *id == work.id)),
                );
            }
        }
        if work.state == WorkState::Closed {
            finished += 1;
            continue;
        }
        if work.blocked {
            tally.blocked.insert(work.id.clone());
        }
        tally.left.push(Left::Work {
            id: work.id,
            repository: work.repository,
            title: work.title,
        });
    }
    tally.done = named > 0 && finished == named;
    tally.started = named > 0;
    tally.counted = Counted::Works { named, finished };
    tally.not_read = not_read;
    Some(tally)
}

fn subjects(links: &Links, known: &Known<'_>) -> Tally {
    let mut tally = Tally::new(Counted::Nothing);
    let (mut named, mut shipped) = (0, 0);
    for id in &links.canon {
        let Some(status) = (known.subject)(id) else {
            tally
                .not_read
                .push(unread(id, "there is no subject with this id"));
            continue;
        };
        named += 1;
        tally.started |= matches!(
            status,
            SubjectStatus::Building
                | SubjectStatus::Verifying
                | SubjectStatus::Shipped
                | SubjectStatus::Adopted
                | SubjectStatus::Hotfixed
        );
        if status == SubjectStatus::Shipped {
            shipped += 1;
        } else {
            tally.left.push(Left::Subject {
                id: id.clone(),
                status,
            });
        }
    }
    for id in &links.changes {
        let Some(change) = (known.change)(id) else {
            tally
                .not_read
                .push(unread(id, "there is no change with this id"));
            continue;
        };
        named += 1;
        tally.started |= change.started || change.shipped;
        if change.shipped {
            shipped += 1;
        } else {
            tally.left.push(Left::Change { id: id.clone() });
        }
    }
    tally.done = named > 0 && shipped == named;
    tally.counted = Counted::Subjects { named, shipped };
    tally
}

fn tagged(release: &Release, known: &Known<'_>) -> Tally {
    let tag = format!("{}{}", release.tag_prefix, release.version);
    let found = (known.has_tag)(&tag);
    let exists = found == Some(true);
    let mut tally = Tally::new(Counted::Release {
        tag: tag.clone(),
        exists,
    });
    if found.is_none() {
        let reason = "a canon server does not read the tags of the code";
        tally.not_read.push(unread(&tag, reason));
    }
    tally.done = exists;
    if !exists {
        tally.left.push(Left::Release { tag });
    }
    tally
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const HERE: &str = "acme/widget";

    fn item(id: &str, above: &[&str]) -> Item {
        Item {
            id: id.into(),
            source: id.split('#').next().unwrap().into(),
            title: id.into(),
            above: above.iter().map(ToString::to_string).collect(),
            path: None,
            line: None,
            pointer: None,
        }
    }

    /// `lines` in the order they were written.
    fn lines(written: &[Value]) -> Lines {
        let mut lines = Lines::default();
        for (n, content) in written.iter().enumerate() {
            let mut event = json!({
                "schema": 1, "kind": "item_event", "at": format!("2026-12-26T10:{n:02}:00Z"), "actor": {"agent_id": "ada"},
                "event_id": ulid::Ulid::new().to_string(), "seq": n + 1
            });
            let members = content.as_object().unwrap().clone();
            event.as_object_mut().unwrap().extend(members);
            lines = lines.with(serde_json::from_value(event).unwrap());
        }
        lines
    }

    fn work(id: &str, state: WorkState) -> WorkSeen {
        WorkSeen {
            id: id.into(),
            repository: None,
            title: None,
            state,
            blocked: false,
            about: Vec::new(),
        }
    }

    /// What one judgement is made from.
    #[derive(Default)]
    struct World {
        items: Vec<Item>,
        lines: Vec<Value>,
        states: HashMap<&'static str, ItemState>,
        works: HashMap<&'static str, WorkSeen>,
        subjects: HashMap<&'static str, SubjectStatus>,
        changes: HashMap<&'static str, ChangeSeen>,
        tags: Vec<&'static str>,
        no_tags_read: bool,
        unread: Vec<Unread>,
        not_every_work_read: bool,
    }

    impl World {
        fn of(items: &[(&'static str, ItemState)]) -> World {
            World {
                items: items.iter().map(|(id, _)| item(id, &[])).collect(),
                states: items.iter().copied().collect(),
                ..World::default()
            }
        }

        fn judge(&self, links: Value) -> Judgement {
            let links: Links = serde_json::from_value(links).unwrap();
            let lines = lines(&self.lines);
            let judged = |id: &str| Judged {
                state: match lines.dropped(id) {
                    Some(_) => ItemState::Dropped,
                    None => self.states.get(id).copied().unwrap_or_default(),
                },
                ..Judged::default()
            };
            let known = Known {
                here: HERE,
                tree: Tree::of(&self.items, false),
                lines: &lines,
                judged: &judged,
                unread: self.unread.clone(),
                work: &|name| self.works.get(name).cloned(),
                every_work_read: !self.not_every_work_read,
                subject: &|id| self.subjects.get(id).copied(),
                change: &|id| self.changes.get(id).copied(),
                held_closed: &|_| None,
                has_tag: &|tag| (!self.no_tags_read).then(|| self.tags.contains(&tag)),
            };
            judge(&links, &known)
        }
    }

    fn sum(judgement: &Judgement) -> ItemSum {
        let Counted::Items(sum) = &judgement.counted else {
            panic!("counted {:?}", judgement.counted);
        };
        assert_eq!(
            sum.named,
            sum.built + sum.in_work + sum.open + sum.deferred + sum.dropped + sum.note,
            "{sum:?}"
        );
        sum.clone()
    }

    fn left(judgement: &Judgement) -> Vec<&str> {
        fn id(held: &Left) -> &str {
            match held {
                Left::Item { id, .. }
                | Left::Work { id, .. }
                | Left::Subject { id, .. }
                | Left::Change { id } => id,
                Left::Release { tag } => tag,
            }
        }
        judgement.left.iter().map(id).collect()
    }

    fn names(judgement: &Judgement) -> Vec<&str> {
        let read = judgement.not_read.iter();
        read.map(|held| held.name.as_str()).collect()
    }

    #[test]
    fn milestones_state_01_items_are_planned_in_progress_and_done_and_the_six_add_up() {
        use ItemState::{Built, Deferred, Dropped, InWork, Open};
        let links = || json!({"items": ["d#a", "d#b", "d#c"]});
        for (states, wanted, remaining) in [
            ([Open, Open, Open], MilestoneState::Planned, 3),
            ([Open, Deferred, Dropped], MilestoneState::Planned, 2),
            ([InWork, Open, Open], MilestoneState::InProgress, 3),
            ([Built, Deferred, Open], MilestoneState::InProgress, 2),
            ([Built, Deferred, Dropped], MilestoneState::InProgress, 1),
            ([Built, Built, InWork], MilestoneState::InProgress, 1),
            ([Built, Built, Dropped], MilestoneState::Done, 0),
        ] {
            let world = World::of(&[("d#a", states[0]), ("d#b", states[1]), ("d#c", states[2])]);
            let judged = world.judge(links());
            assert_eq!(judged.state, wanted, "{states:?}");
            assert_eq!(sum(&judged).named, 3);
            assert_eq!(judged.left.len(), remaining, "{states:?}");
        }
    }

    #[test]
    fn milestones_state_02_nothing_named_is_unknown_and_dropped_items_alone_are_not_done() {
        let judged = World::default().judge(json!({}));
        assert_eq!(
            (judged.state, judged.counted),
            (MilestoneState::Unknown, Counted::Nothing)
        );
        let world = World::of(&[("d#a", ItemState::Dropped), ("d#b", ItemState::Note)]);
        let judged = world.judge(json!({"items": ["d#a", "d#b"]}));
        assert_eq!(judged.state, MilestoneState::Planned);
        assert_eq!((sum(&judged).dropped, sum(&judged).note), (1, 1));
    }

    #[test]
    fn milestones_state_03_a_section_counts_all_below_it_but_scenarios() {
        let world = World {
            items: vec![
                item("d#flow", &[]),
                item("d#login", &["d#flow"]),
                item("d#code", &["d#login"]),
                item("scenario#root/a.01", &["d#login"]),
                item("d#other", &[]),
            ],
            ..World::default()
        };
        let judged = world.judge(json!({"items": ["d#flow", "d#login"]}));
        assert_eq!(left(&judged), ["d#flow", "d#login", "d#code"]);
        let judged = world.judge(json!({"items": ["scenario#root/a.01"]}));
        assert_eq!(left(&judged), ["scenario#root/a.01"]);
    }

    #[test]
    fn milestones_state_04_a_named_item_that_went_is_followed_and_one_that_is_gone_is_unknown() {
        let world = World {
            lines: vec![
                json!({"event": "same", "item": "d#old", "to": "d#new"}),
                json!({"event": "split", "item": "d#all", "to": ["d#one", "d#two"]}),
                json!({"event": "same", "item": "d#was", "to": "d#gone"}),
                json!({"event": "dropped", "item": "d#gone", "decision": "#1"}),
            ],
            ..World::of(&[
                ("d#new", ItemState::Built),
                ("d#one", ItemState::Built),
                ("d#two", ItemState::Built),
            ])
        };
        let judged = world.judge(json!({"items": ["d#old", "d#all", "d#was"]}));
        assert_eq!(judged.state, MilestoneState::Done);
        assert_eq!((sum(&judged).built, sum(&judged).dropped), (3, 1));

        let judged = world.judge(json!({"items": ["d#old", "d#nowhere"]}));
        assert_eq!(judged.state, MilestoneState::Unknown);
        assert_eq!(names(&judged), ["d#nowhere"]);
        assert_eq!(sum(&judged).named, 1);
    }

    #[test]
    fn milestones_state_05_what_was_not_read_makes_the_state_unknown_and_stays_out_of_the_sum() {
        let world = World::of(&[("d#a", ItemState::Built)]);
        let judged = world.judge(json!({"items": ["d#a", "acme/other:d#b", "acme/widget:d#a"]}));
        assert_eq!(judged.state, MilestoneState::Unknown);
        assert_eq!(names(&judged), ["acme/other:d#b"]);
        assert_eq!(sum(&judged).named, 1);

        let world = World {
            unread: vec![unread("design", "the file does not read")],
            ..World::of(&[("d#a", ItemState::Built)])
        };
        let judged = world.judge(json!({"items": ["d#a"]}));
        assert_eq!(judged.state, MilestoneState::Unknown);
        assert_eq!(names(&judged), ["design"]);
    }

    #[test]
    fn milestones_state_06_works_and_chains_are_done_when_all_that_were_not_withdrawn_are_closed() {
        let mut world = World::default();
        world.works.insert("w1", work("w1", WorkState::Closed));
        world.works.insert("w2", work("w2", WorkState::Open));
        world.works.insert("w3", work("w3", WorkState::Withdrawn));
        // the number a work had in another tool
        world.works.insert("hof_1", work("w1", WorkState::Closed));

        let judged = world.judge(json!({"works": ["w1", "w2", "w3"], "chains": ["hof_1"]}));
        assert_eq!(judged.state, MilestoneState::InProgress);
        assert_eq!(
            judged.counted,
            Counted::Works {
                named: 2,
                finished: 1
            }
        );
        assert_eq!(left(&judged), ["w2"]);
        let judged = world.judge(json!({"works": ["w1", "w3"]}));
        assert_eq!(judged.state, MilestoneState::Done);
        let judged = world.judge(json!({"works": ["w3"]}));
        assert_eq!(judged.state, MilestoneState::Planned);
        let judged = world.judge(json!({"works": ["w1", "w9"]}));
        assert_eq!(judged.state, MilestoneState::Unknown);
        assert_eq!(names(&judged), ["w9"]);
    }

    #[test]
    fn milestones_state_07_a_chain_that_is_no_work_is_passed_over_unless_it_may_be_one_elsewhere() {
        let links =
            || json!({"chains": ["hof_9"], "release": {"tagPrefix": "v", "version": "1.0.0"}});
        let world = World {
            tags: vec!["v1.0.0"],
            ..World::default()
        };
        let judged = world.judge(links());
        assert_eq!(judged.state, MilestoneState::Done);
        assert_eq!(
            judged.counted,
            Counted::Release {
                tag: "v1.0.0".into(),
                exists: true
            }
        );
        let world = World {
            not_every_work_read: true,
            ..World::default()
        };
        let judged = world.judge(links());
        assert_eq!(judged.state, MilestoneState::Unknown);
        assert_eq!(names(&judged), ["hof_9"]);
    }

    #[test]
    fn milestones_state_08_the_first_thing_a_milestone_names_is_what_is_counted() {
        let shipped = ChangeSeen {
            shipped: true,
            started: false,
        };
        let mut world = World::of(&[("d#a", ItemState::Open)]);
        world.subjects.insert("login", SubjectStatus::Shipped);
        world.subjects.insert("shelf", SubjectStatus::Building);
        world.changes.insert("one", shipped);
        world.works.insert("w1", work("w1", WorkState::Closed));

        let all = json!({"items": ["d#a"], "works": ["w1"], "canon": ["login"]});
        assert_eq!(world.judge(all).state, MilestoneState::Planned);
        // subjects/changes precede works so a closed work cannot falsely mark an unshipped subject done
        let without_items = json!({"works": ["w1"], "canon": ["shelf"]});
        let without_items_judged = world.judge(without_items);
        assert_eq!(without_items_judged.state, MilestoneState::InProgress);
        assert_eq!(
            without_items_judged.counted,
            Counted::Subjects {
                named: 1,
                shipped: 0
            }
        );
        // works precede release
        let works_over_release =
            json!({"works": ["w1"], "release": {"tagPrefix": "v", "version": "9.9.9"}});
        assert_eq!(world.judge(works_over_release).state, MilestoneState::Done);
        let subjects = world.judge(json!({"canon": ["login", "shelf"], "changes": ["one"]}));
        assert_eq!(subjects.state, MilestoneState::InProgress);
        assert_eq!(
            subjects.counted,
            Counted::Subjects {
                named: 3,
                shipped: 2
            }
        );
        assert_eq!(left(&subjects), ["shelf"]);
        let done = world.judge(json!({"canon": ["login"], "changes": ["one"]}));
        assert_eq!(done.state, MilestoneState::Done);
        let missing = world.judge(json!({"canon": ["login", "nothing"]}));
        assert_eq!(missing.state, MilestoneState::Unknown);
        // a subject or a change is counted before a tag, here one that is there
        world.tags.push("v1.0.0");
        let open = ChangeSeen {
            shipped: false,
            started: false,
        };
        world.changes.insert("two", open);
        for (links, name, state) in [
            (
                json!({"canon": ["shelf"]}),
                "shelf",
                MilestoneState::InProgress,
            ),
            (json!({"changes": ["two"]}), "two", MilestoneState::Planned),
        ] {
            let mut links = links;
            links["release"] = json!({"tagPrefix": "v", "version": "1.0.0"});
            let judged = world.judge(links);
            assert_eq!(
                judged.counted,
                Counted::Subjects {
                    named: 1,
                    shipped: 0
                }
            );
            assert_eq!((judged.state, left(&judged)), (state, vec![name]));
        }
        let release = json!({"release": {"tagPrefix": "v", "version": "2.0.0"}});
        let judged = world.judge(release.clone());
        assert_eq!(judged.state, MilestoneState::Planned);
        assert_eq!(left(&judged), ["v2.0.0"]);
        world.no_tags_read = true;
        assert_eq!(world.judge(release).state, MilestoneState::Unknown);
    }

    #[test]
    fn milestones_state_09_a_blocked_work_is_named_beside_the_state() {
        let mut world = World::default();
        let blocked = WorkSeen {
            blocked: true,
            ..work("w1", WorkState::Open)
        };
        world.works.insert("w1", blocked);
        let judged = world.judge(json!({"works": ["w1"]}));
        assert_eq!(judged.state, MilestoneState::InProgress);
        assert_eq!(judged.blocked, ["w1"]);
    }

    #[test]
    fn milestones_progress_conservation_of_total() {
        let mut world = World::of(&[
            ("d#a", ItemState::Built),
            ("d#b", ItemState::InWork),
            ("d#c", ItemState::Open),
            ("d#d", ItemState::Deferred),
            ("d#e", ItemState::Dropped),
        ]);
        world.works.insert("w1", work("w1", WorkState::Closed));
        world.works.insert("w2", work("w2", WorkState::Open));
        world.subjects.insert("s1", SubjectStatus::Shipped);
        world.subjects.insert("s2", SubjectStatus::Building);
        world.subjects.insert("s3", SubjectStatus::Proposed);
        world.tags.push("v1.0.0");

        for links in [
            json!({"items": ["d#a", "d#b", "d#c", "d#d", "d#e", "d#missing"]}),
            json!({"works": ["w1", "w2", "w9"]}),
            json!({"canon": ["s1", "s2", "s3", "s-missing"]}),
            json!({"release": {"tagPrefix": "v", "version": "1.0.0"}}),
            json!({"release": {"tagPrefix": "v", "version": "2.0.0"}}),
            json!({}),
        ] {
            let judged = world.judge(links.clone());
            let p = progress_of(&judged);
            assert_eq!(
                p.done + p.in_progress + p.open + p.deferred + p.dropped + p.unverified + p.unknown,
                p.total,
                "{links}: {p:?}"
            );
        }

        let rel_done =
            progress_of(&world.judge(json!({"release": {"tagPrefix": "v", "version": "1.0.0"}})));
        assert_eq!(
            (rel_done.done, rel_done.total, rel_done.pct),
            (1, 1, Some(100))
        );

        let empty = progress_of(&world.judge(json!({})));
        assert_eq!((empty.total, empty.pct), (0, None));
    }
}
