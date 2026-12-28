//! The lines about items, read once and followed (`docs/design/020-plan-graph.md`, "Replacing a design").
//!
//! The lines of an item are in one order, that of the events of a work: the counter, then the time, then the id. Where an item
//! went is what its last line of `same`, `changed_into`, `split`, `dropped` or `source_dropped` says; whether it is put off or
//! has nothing to build, what its last line of `deferred` or `note` says. So a line that was wrong is corrected by writing the
//! right one after it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::{paths, ItemContent, ItemEvent, ItemEventId};
use canon_store::code_commit;
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use serde::Deserialize as _;

use crate::cli_error::CliError;
use crate::works::items::Items;

/// Where an id went, following every line to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fate {
    /// No line says that it went anywhere, or the last one says that it came back.
    Here,
    /// Only its name or its place changed: the item it is now.
    Same(String),
    /// Its meaning changed on the way: the item it became.
    Became(String),
    /// It is several items now. One that was dropped on the way is named by its last id, whose own fate says so.
    Split(Vec<String>),
    /// It is not built, or what it became is not; `by` holds the items that take its place.
    Dropped { by: Vec<String> },
    /// The lines lead back to an item on their way (canon writes no such line, and two clones that were merged can hold one),
    /// or a retired mark names an id that is no item and that nothing says more of.
    Unknown,
}

/// The lines there are, in order.
#[derive(Debug, Clone, Default)]
pub struct Lines {
    events: Vec<ItemEvent>,
    /// The places in `events` of the lines about an item.
    by_item: HashMap<String, Vec<usize>>,
    /// Of those about a whole source.
    by_source: HashMap<String, Vec<usize>>,
    /// The items whose way leads to an item, each with the place of the line that says so.
    into: HashMap<String, Vec<Origin>>,
    /// The ids the sources of items say they have retired, each with where it went ([`Items::retired`]).
    marks: BTreeMap<String, Vec<String>>,
    /// The ids a mark names that are on no item and have no way of their own: nobody can say where the way goes from them.
    untold: HashSet<String>,
    /// The items that stand in the design now though a line drops their source: such a line speaks only of what is gone.
    standing: HashSet<String>,
    /// The files that hold no line, each with the reason.
    unread: BTreeMap<String, String>,
}

/// An item whose way leads to another.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Origin {
    item: String,
    /// The place of the line that says so; `None` for a retired mark, which has no date.
    place: Option<usize>,
    /// Whether only the name or the place changed.
    is_same: bool,
}

/// What says where an item went.
#[derive(Clone, Copy)]
enum Way<'l> {
    Line(&'l ItemContent),
    Mark(&'l [String]),
}

impl<'l> Way<'l> {
    fn leads_to(self) -> &'l [String] {
        match self {
            Way::Line(content) => content.leads_to(),
            Way::Mark(to) => to,
        }
    }

    fn is_drop(self) -> bool {
        match self {
            Way::Line(content) => matches!(
                content,
                ItemContent::Dropped { .. } | ItemContent::SourceDropped { .. }
            ),
            Way::Mark(to) => to.is_empty(),
        }
    }

    fn is_same(self) -> bool {
        match self {
            Way::Line(content) => matches!(content, ItemContent::Same { .. }),
            Way::Mark(to) => to.len() == 1,
        }
    }

    fn is_split(self) -> bool {
        match self {
            Way::Line(content) => matches!(content, ItemContent::Split { .. }),
            Way::Mark(to) => to.len() > 1,
        }
    }
}

/// Whether a line says where its item went.
pub(crate) fn is_way(content: &ItemContent) -> bool {
    matches!(
        content,
        ItemContent::Same { .. }
            | ItemContent::ChangedInto { .. }
            | ItemContent::Split { .. }
            | ItemContent::Dropped { .. }
            | ItemContent::SourceDropped { .. }
    )
}

/// The ends of the ways that begin at one item.
#[derive(Default)]
struct Walk {
    ends: Vec<String>,
    is_changed: bool,
    is_split: bool,
    seen: HashSet<String>,
}

/// The way leads back to an item on it, or to an id nothing tells of.
struct Untold;

impl Lines {
    /// The lines of the working tree. On a server they are those of the records it keeps, whichever commit is judged.
    ///
    /// # Errors
    /// The folder of the lines cannot be read. A file in it that holds no line is in [`Self::unread`].
    pub fn read(repo: &Path) -> Result<Lines, CliError> {
        let read = GitTier::new(repo.join(paths::LEDGER_DIR))
            .read_shared(&TierQuery::kind(RecordKind::ItemEvent))
            .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
        let mut unread: BTreeMap<String, String> = read
            .violations
            .into_iter()
            .map(|violation| (violation.subject, violation.detail))
            .collect();
        let mut events = Vec::with_capacity(read.records.len());
        for record in &read.records {
            match ItemEvent::deserialize(&record.0) {
                Ok(event) => events.push(event),
                Err(error) => {
                    let id = record.0["event_id"].as_str().unwrap_or_default();
                    unread.insert(id.to_string(), error.to_string());
                }
            }
        }
        Ok(Lines::new(events, unread))
    }

    /// The lines as `commit` holds them. On a server the records have a history of their own: there they are those of its last
    /// commit that is no younger than `commit`.
    ///
    /// # Errors
    /// `COMMIT_REQUIRED` when git does not know the commit, and when it cannot read the lines.
    pub fn read_at(repo: &Path, commit: &str) -> Result<Lines, CliError> {
        let mut commit = crate::git_rev::resolve_rev(repo, commit)?;
        let failed = |error: canon_store::git::GitError| {
            crate::git_rev::no_commit(format!("git cannot read the lines about items: {error}"))
        };
        if let Some(records) = code_commit::records_ref() {
            let at = GitCall::new(repo)
                .args(["show", "-s", "--format=%cI", &commit])
                .run()
                .map_err(failed)?
                .stdout_trimmed();
            let before = format!("--before={at}");
            commit = GitCall::new(repo)
                .args(["rev-list", "-1", &before, records])
                .run()
                .map_err(failed)?
                .stdout_trimmed();
            if commit.is_empty() {
                return Ok(Lines::default());
            }
        }
        let folder = format!(
            "{}/kind={}/",
            paths::LEDGER_DIR,
            RecordKind::ItemEvent.as_str()
        );
        let listed = GitCall::new(repo)
            .args(["ls-tree", "-r", "-z", &commit, "--", &folder])
            .tree_listing()
            .run()
            .map_err(failed)?
            .stdout;
        let files: Vec<(String, String)> = String::from_utf8_lossy(&listed)
            .split('\0')
            .filter_map(|entry| {
                let (entry, path) = entry.split_once('\t')?;
                let blob = entry.rsplit(' ').next()?;
                Some((blob.to_string(), path.to_string()))
            })
            .collect();
        if files.is_empty() {
            return Ok(Lines::default());
        }
        let asked: String = files.iter().map(|(blob, _)| format!("{blob}\n")).collect();
        let answer = GitCall::new(repo)
            .args(["cat-file", "--batch"])
            .stdin(asked.as_bytes())
            .tree_listing()
            .run()
            .map_err(failed)?
            .stdout;
        let mut events = Vec::with_capacity(files.len());
        let mut unread = BTreeMap::new();
        let mut rest = answer.as_slice();
        for (_, path) in files {
            let (body, after) = first_blob(rest).unwrap_or((&[], &[]));
            rest = after;
            match serde_json::from_slice(body) {
                Ok(event) => events.push(event),
                Err(error) => {
                    unread.insert(path, error.to_string());
                }
            }
        }
        Ok(Lines::new(events, unread))
    }

    fn new(mut events: Vec<ItemEvent>, unread: BTreeMap<String, String>) -> Lines {
        events.sort_by_cached_key(ItemEvent::place);
        // one line that lies in two files is one line
        events.dedup_by_key(|event| event.event_id);
        let mut lines = Lines {
            unread,
            ..Lines::default()
        };
        for (place, event) in events.iter().enumerate() {
            let (held, key) = match event.content.item() {
                Some(item) => (&mut lines.by_item, item),
                None => (&mut lines.by_source, event.content.source()),
            };
            held.entry(key.to_string()).or_default().push(place);
        }
        lines.events = events;
        lines.join();
        lines
    }

    /// These lines beside the items there are: with what their sources say of the ids they have retired, and with no item
    /// dropped only because its source once was. A line outweighs a mark, and an id that is on an item is not gone. The
    /// plain value of a mark is an id when it is on an item or a line knows it.
    #[must_use]
    pub fn marked(mut self, items: &Items) -> Lines {
        let standing = items.items.iter();
        self.standing = standing
            .filter(|item| self.by_source.contains_key(&item.source))
            .map(|item| item.id.clone())
            .collect();
        if items.retired.is_empty() && self.standing.is_empty() {
            return self;
        }
        let here: HashSet<&str> = items.items.iter().map(|item| item.id.as_str()).collect();
        let spoken: HashSet<&str> = if items.retired_words.is_empty() {
            HashSet::new()
        } else {
            let led = self
                .events
                .iter()
                .flat_map(|event| event.content.leads_to());
            self.by_item.keys().chain(led).map(String::as_str).collect()
        };
        let marks: BTreeMap<String, Vec<String>> = items
            .retired
            .iter()
            .filter(|(id, _)| !here.contains(id.as_str()) && self.way_at(id).is_none())
            .map(|(id, to)| {
                let mut to = to.clone();
                let words = items.retired_words.get(id).into_iter().flatten();
                to.extend(
                    words
                        .filter(|word| {
                            here.contains(word.as_str()) || spoken.contains(word.as_str())
                        })
                        .cloned(),
                );
                (id.clone(), to)
            })
            .collect();
        self.untold = marks
            .values()
            .flatten()
            .filter(|to| {
                !here.contains(to.as_str()) && !marks.contains_key(*to) && self.way_at(to).is_none()
            })
            .cloned()
            .collect();
        self.marks = marks;
        self.join();
        self
    }

    /// Finds for each item those whose way leads to it.
    fn join(&mut self) {
        let mut into: HashMap<String, Vec<Origin>> = HashMap::new();
        for item in self.by_item.keys().chain(self.marks.keys()) {
            let Some(way) = self.way(item).filter(|way| !way.is_drop()) else {
                continue;
            };
            for to in way.leads_to().iter().filter(|to| *to != item) {
                into.entry(to.clone()).or_default().push(Origin {
                    item: item.clone(),
                    place: self.way_at(item),
                    is_same: way.is_same(),
                });
            }
        }
        for from in into.values_mut() {
            from.sort_unstable();
            // an item with a line about something else and a mark is met twice
            from.dedup();
        }
        self.into = into;
    }

    /// The lines with one more.
    #[cfg(test)]
    pub(crate) fn with(&self, event: ItemEvent) -> Lines {
        let mut events = self.events.clone();
        events.push(event);
        Lines::new(events, self.unread.clone())
    }

    /// Whether some item means something else than it did, so that somebody has to look again.
    pub(crate) fn is_any_changed(&self) -> bool {
        self.events.iter().any(|event| {
            matches!(
                event.content,
                ItemContent::Changed { .. }
                    | ItemContent::ChangedInto { .. }
                    | ItemContent::Split { .. }
            )
        })
    }

    /// The files that hold no line canon can read, each with the reason. What they said is in no answer.
    pub fn unread(&self) -> &BTreeMap<String, String> {
        &self.unread
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The places of the lines about `item` and about the whole of its source, in order.
    fn places(&self, item: &str) -> Vec<usize> {
        let source = item.split('#').next().unwrap_or_default();
        let own = self.by_item.get(item).into_iter().flatten();
        let of_source = self.by_source.get(source).into_iter().flatten();
        let mut places: Vec<usize> = own.chain(of_source).copied().collect();
        places.sort_unstable();
        places
    }

    /// The lines about `item`, those about the whole of its source among them, in order.
    pub fn of(&self, item: &str) -> impl Iterator<Item = &ItemEvent> {
        self.places(item)
            .into_iter()
            .map(|place| &self.events[place])
    }

    /// The ids that have a line of their own or that a source has retired.
    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> {
        self.by_item
            .keys()
            .chain(self.marks.keys())
            .map(String::as_str)
    }

    /// The line with the id `id`.
    pub(crate) fn get(&self, id: ItemEventId) -> Option<&ItemEvent> {
        self.events.iter().find(|event| event.event_id == id)
    }

    /// Whether a line speaks of `item`: it is about it or about its source, or it leads to it.
    pub fn knows(&self, item: &str) -> bool {
        !self.places(item).is_empty()
            || self
                .events
                .iter()
                .any(|event| event.content.leads_to().iter().any(|to| to == item))
    }

    /// Whether a line speaks of the source `source` or of an item of it.
    pub(crate) fn knows_source(&self, source: &str) -> bool {
        self.events.iter().any(|event| {
            event.content.source() == source
                || event
                    .content
                    .leads_to()
                    .iter()
                    .any(|to| to.split('#').next() == Some(source))
        })
    }

    fn way_at(&self, item: &str) -> Option<usize> {
        let places = self.places(item);
        places
            .into_iter()
            .rev()
            .find(|place| match &self.events[*place].content {
                ItemContent::SourceDropped { .. } => !self.standing.contains(item),
                content => is_way(content),
            })
    }

    fn way(&self, item: &str) -> Option<Way<'_>> {
        match self.way_at(item) {
            Some(place) => Some(Way::Line(&self.events[place].content)),
            None => self.marks.get(item).map(|to| Way::Mark(to)),
        }
    }

    /// Where the retired mark of `id` takes it, when no line says where it went: nowhere for a drop.
    pub(crate) fn mark(&self, id: &str) -> Option<&[String]> {
        self.marks.get(id).map(Vec::as_slice)
    }

    /// Whether a source says that it has retired `item` and names no other id for it, and no line says anything else.
    pub fn is_retired(&self, item: &str) -> bool {
        matches!(self.way(item), Some(Way::Mark([])))
    }

    /// The line that says that `item` is dropped.
    pub fn dropped(&self, item: &str) -> Option<&ItemEvent> {
        self.way_at(item)
            .map(|place| &self.events[place])
            .filter(|event| {
                matches!(
                    event.content,
                    ItemContent::Dropped { .. } | ItemContent::SourceDropped { .. }
                )
            })
    }

    /// Where `item` went. An item that is dropped on the way ends the way.
    pub fn fate(&self, item: &str) -> Fate {
        let Some(way) = self.way(item) else {
            return Fate::Here;
        };
        if way.is_drop() {
            return Fate::Dropped {
                by: self.replaced_by(way),
            };
        }
        let mut walk = Walk::default();
        if self.walk(item, &mut Vec::new(), &mut walk).is_err() {
            return Fate::Unknown;
        }
        if walk.is_split {
            return Fate::Split(walk.ends);
        }
        let Some(end) = walk.ends.pop().filter(|end| end != item) else {
            return Fate::Here;
        };
        if let Some(way) = self.way(&end).filter(|way| way.is_drop()) {
            return Fate::Dropped {
                by: self.replaced_by(way),
            };
        }
        if walk.is_changed {
            Fate::Became(end)
        } else {
            Fate::Same(end)
        }
    }

    /// The last id on the way of `item`: itself when it went nowhere, the dropped item when the way ends in one. `None` when
    /// the way splits or leads back.
    pub(crate) fn end(&self, item: &str) -> Option<String> {
        let mut walk = Walk::default();
        self.walk(item, &mut Vec::new(), &mut walk).ok()?;
        walk.ends.pop().filter(|_| !walk.is_split)
    }

    /// The items that take the place of the one `way` drops, as they are now.
    fn replaced_by(&self, way: Way<'_>) -> Vec<String> {
        let mut walk = Walk::default();
        for by in way.leads_to() {
            // a way that leads back says nothing, so the item stands as the line names it
            if self.walk(by, &mut Vec::new(), &mut walk).is_err() && !walk.ends.contains(by) {
                walk.ends.push(by.clone());
            }
        }
        walk.ends
    }

    fn walk(
        &self,
        item: &str,
        on_the_way: &mut Vec<String>,
        walk: &mut Walk,
    ) -> Result<(), Untold> {
        if on_the_way.iter().any(|before| before == item) {
            return Err(Untold);
        }
        if !walk.seen.insert(item.to_string()) {
            return Ok(());
        }
        let to = match self.way(item).filter(|way| !way.is_drop()) {
            None => &[][..],
            Some(way) => {
                walk.is_changed |= !way.is_same() && !way.is_split();
                walk.is_split |= way.is_split();
                way.leads_to()
            }
        };
        if to.is_empty() {
            if self.untold.contains(item) {
                return Err(Untold);
            }
            walk.ends.push(item.to_string());
            return Ok(());
        }
        on_the_way.push(item.to_string());
        for next in to {
            if next == item {
                walk.ends.push(item.to_string());
            } else {
                self.walk(next, on_the_way, walk)?;
            }
        }
        on_the_way.pop();
        Ok(())
    }

    /// Whether a way or what takes the place of a dropped item leads from `from` to `item`.
    pub(crate) fn leads(&self, from: &str, item: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut open = vec![from];
        while let Some(at) = open.pop() {
            if at == item {
                return true;
            }
            if seen.insert(at) {
                let next = self.way(at).map_or(&[][..], Way::leads_to);
                open.extend(next.iter().map(String::as_str).filter(|next| *next != at));
            }
        }
        false
    }

    /// The ids `item` has and had: itself, and those whose way to it changed only the name or the place.
    pub fn names<'l>(&'l self, item: &'l str) -> Vec<&'l str> {
        let mut names = vec![item];
        let mut at = 0;
        while let Some(name) = names.get(at).copied() {
            at += 1;
            for from in self.into.get(name).into_iter().flatten() {
                if from.is_same && !names.contains(&from.item.as_str()) {
                    names.push(&from.item);
                }
            }
        }
        names
    }

    /// The items that became `item` with another meaning or as one part of several, each with the last line on its way that
    /// said so; none where a retired mark did.
    pub(crate) fn became<'l>(&'l self, item: &'l str) -> Vec<(&'l str, Option<&'l ItemEvent>)> {
        let mut found: Vec<(&str, Option<usize>)> = Vec::new();
        // an item, and what changed the meaning last after it, if anything did
        let mut open: Vec<(&str, Option<Option<usize>>)> = vec![(item, None)];
        let mut seen: HashSet<&str> = HashSet::from([item]);
        while let Some((at, changed)) = open.pop() {
            for from in self.into.get(at).into_iter().flatten() {
                if !seen.insert(&from.item) {
                    continue;
                }
                let changed = changed.or((!from.is_same).then_some(from.place));
                if let Some(changed) = changed {
                    found.push((&from.item, changed));
                }
                open.push((&from.item, changed));
            }
        }
        found.sort_unstable();
        found
            .into_iter()
            .map(|(from, place)| (from, place.map(|place| &self.events[place])))
            .collect()
    }

    /// The last line about `item`, under any of its names, that is in `wanted`.
    pub(crate) fn last(
        &self,
        item: &str,
        wanted: impl Fn(&ItemContent) -> bool,
    ) -> Option<&ItemEvent> {
        let names = self.names(item);
        let places = names
            .iter()
            .filter_map(|name| self.by_item.get(*name))
            .flatten();
        places
            .copied()
            .filter(|place| wanted(&self.events[*place].content))
            .max()
            .map(|place| &self.events[place])
    }

    /// The last line that says that `item` means something else under the id it has: that it changed, or that it is one part of
    /// what it was. A split is taken back by a later line that says that the item came back.
    pub(crate) fn changed(&self, item: &str) -> Option<&ItemEvent> {
        let mut last: Option<usize> = None;
        for name in self.names(item) {
            let mut split = None;
            for place in self.by_item.get(name).into_iter().flatten() {
                match &self.events[*place].content {
                    ItemContent::Changed { .. } => last = last.max(Some(*place)),
                    ItemContent::Split { item, to } if to.contains(item) => split = Some(*place),
                    ItemContent::Same { item, to } if to == item => split = None,
                    _ => {}
                }
            }
            last = last.max(split);
        }
        last.map(|place| &self.events[place])
    }

    /// The number of the next line about `item`: after every line about it and about the items it came from.
    pub(crate) fn next(&self, item: &str) -> u32 {
        let before = self.became(item).into_iter().map(|(from, _)| from);
        let highest = self
            .names(item)
            .into_iter()
            .chain(before)
            .flat_map(|name| self.places(name))
            .map(|place| self.events[place].seq)
            .max();
        highest.unwrap_or(0).saturating_add(1)
    }

    /// The number of the next line about the whole of `source`: after every line about an item of it.
    pub(crate) fn next_of_source(&self, source: &str) -> u32 {
        let of_source = self.events.iter();
        let of_source = of_source.filter(|event| event.content.source() == source);
        let highest = of_source.map(|event| event.seq).max();
        highest.unwrap_or(0).saturating_add(1)
    }
}

/// The first file in an answer of `git cat-file --batch`, and what follows it.
fn first_blob(answer: &[u8]) -> Option<(&[u8], &[u8])> {
    let end = answer.iter().position(|&b| b == b'\n')?;
    let header = std::str::from_utf8(&answer[..end]).ok()?;
    let size: usize = header.rsplit_once(' ')?.1.parse().ok()?;
    let body = answer.get(end + 1..end + 1 + size)?;
    Some((body, answer.get(end + 2 + size..).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::works::items::Item;

    /// A line at `seq`, written at the minute `minute`.
    fn line(seq: u32, minute: u32, content: &Value) -> ItemEvent {
        let mut event = json!({
            "schema": 1, "kind": "item_event", "at": format!("2026-12-26T10:{minute:02}:00Z"), "actor": {"agent_id": "ada"},
            "event_id": ulid::Ulid::new().to_string(), "seq": seq
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        serde_json::from_value(event).unwrap()
    }

    /// The lines in the order they were written, each numbered as canon numbers it.
    fn written(contents: &[Value]) -> Lines {
        let mut lines = Lines::default();
        for (minute, content) in contents.iter().enumerate() {
            let seq = match content["item"].as_str() {
                Some(item) => lines.next(item),
                None => lines.next_of_source(content["source"].as_str().unwrap()),
            };
            lines = lines.with(line(seq, u32::try_from(minute).unwrap(), content));
        }
        lines
    }

    fn same(item: &str, to: &str) -> Value {
        json!({"event": "same", "item": item, "to": to})
    }

    fn changed(item: &str, to: &str) -> Value {
        json!({"event": "changed_into", "item": item, "to": to})
    }

    fn split(item: &str, to: &[&str]) -> Value {
        json!({"event": "split", "item": item, "to": to})
    }

    fn dropped(item: &str, by: &[&str]) -> Value {
        json!({"event": "dropped", "item": item, "decision": "#1", "by": by})
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_way_is_followed_over_three_steps_to_its_end() {
        let lines = written(&[same("d#a", "d#b"), same("d#b", "d#c"), same("d#c", "d#d")]);
        assert_eq!(lines.fate("d#a"), Fate::Same("d#d".into()));
        assert_eq!(lines.fate("d#c"), Fate::Same("d#d".into()));
        assert_eq!(lines.fate("d#d"), Fate::Here);
        assert_eq!(lines.names("d#d"), ["d#d", "d#c", "d#b", "d#a"]);

        // one step that changed the meaning changes it for the whole way
        let lines = written(&[
            same("d#a", "d#b"),
            changed("d#b", "d#c"),
            same("d#c", "d#d"),
        ]);
        assert_eq!(lines.fate("d#a"), Fate::Became("d#d".into()));
        assert_eq!(lines.names("d#d"), ["d#d", "d#c"]);
        let became: Vec<&str> = lines.became("d#d").iter().map(|(from, _)| *from).collect();
        assert_eq!(became, ["d#a", "d#b"]);

        let lines = written(&[
            same("d#a", "d#b"),
            same("d#b", "d#c"),
            dropped("d#c", &["d#x"]),
            same("d#x", "d#y"),
        ]);
        let by = ids(&["d#y"]);
        assert_eq!(lines.fate("d#a"), Fate::Dropped { by });
    }

    #[test]
    fn a_split_of_a_split_ends_at_every_part_and_names_each_once() {
        let lines = written(&[
            split("d#a", &["d#b", "d#c"]),
            split("d#b", &["d#d", "d#e"]),
            same("d#c", "d#e"),
        ]);
        assert_eq!(lines.fate("d#a"), Fate::Split(ids(&["d#d", "d#e"])));
        assert_eq!(lines.fate("d#c"), Fate::Same("d#e".into()));
        // a part that is dropped is still a part, and says itself that it is dropped
        let lines = lines.with(line(9, 9, &dropped("d#d", &[])));
        assert_eq!(lines.fate("d#a"), Fate::Split(ids(&["d#d", "d#e"])));
        assert_eq!(lines.fate("d#d"), Fate::Dropped { by: Vec::new() });
    }

    #[test]
    fn a_line_to_itself_ends_the_way_and_the_later_line_wins() {
        let lines = written(&[dropped("d#a", &[]), same("d#a", "d#a")]);
        assert_eq!(lines.fate("d#a"), Fate::Here);
        assert!(lines.dropped("d#a").is_none());
        let lines = lines.with(line(3, 3, &dropped("d#a", &[])));
        assert_eq!(lines.fate("d#a"), Fate::Dropped { by: Vec::new() });
        // a part that kept its id
        let lines = written(&[split("d#a", &["d#a", "d#b"])]);
        assert_eq!(lines.fate("d#a"), Fate::Split(ids(&["d#a", "d#b"])));
    }

    #[test]
    fn a_source_that_was_dropped_drops_its_items_until_one_comes_back() {
        let source = json!({"event": "source_dropped", "source": "d", "decision": "#1"});
        let lines = written(&[same("d#a", "d#b"), source, same("d#b", "d#b")]);
        assert_eq!(lines.fate("d#a"), Fate::Dropped { by: Vec::new() });
        assert_eq!(
            lines.fate("d#never-named"),
            Fate::Dropped { by: Vec::new() }
        );
        assert_eq!(lines.fate("d#b"), Fate::Here);
        assert_eq!(lines.fate("other#a"), Fate::Here);
    }

    #[test]
    fn a_loop_two_clones_made_together_is_unknown_and_never_followed_for_ever() {
        let lines = written(&[same("d#a", "d#b"), same("d#b", "d#a"), same("d#c", "d#a")]);
        assert_eq!(lines.fate("d#a"), Fate::Unknown);
        assert_eq!(lines.fate("d#c"), Fate::Unknown);
        assert!(lines.leads("d#b", "d#a"));
        assert!(!lines.leads("d#a", "d#c"));
        // and the ways back end too
        assert_eq!(lines.names("d#a").len(), 3);
        assert_eq!(lines.next("d#a"), 3);
    }

    #[test]
    fn milestones_state_13_the_end_of_a_way_is_the_item_that_was_dropped_and_a_circle_has_none() {
        let lines = written(&[same("d#a", "d#b"), dropped("d#b", &["d#x"])]);
        assert_eq!(lines.end("d#a").as_deref(), Some("d#b"));
        assert_eq!(lines.fate("d#a"), Fate::Dropped { by: ids(&["d#x"]) });

        let circle = written(&[same("d#a", "d#b"), same("d#b", "d#a")]);
        assert_eq!(
            (circle.end("d#a"), circle.fate("d#a")),
            (None, Fate::Unknown)
        );
    }

    #[test]
    fn the_lines_of_two_clones_are_one_order_by_counter_then_time() {
        let first = line(1, 1, &same("d#a", "d#b"));
        // both clones knew the first line and gave the second the same number; the later one wins
        let here = line(2, 5, &same("d#a", "d#here"));
        let there = line(2, 7, &same("d#a", "d#there"));
        for order in [[&here, &there], [&there, &here]] {
            let mut lines = Lines::default().with(first.clone());
            for event in order {
                lines = lines.with(event.clone());
            }
            assert_eq!(lines.fate("d#a"), Fate::Same("d#there".into()));
            assert_eq!(lines.next("d#a"), 3);
            // a line that came with both is one line
            assert_eq!(lines.with(first.clone()).of("d#a").count(), 3);
        }
        // a higher number wins over a later time
        let lines = Lines::default()
            .with(line(3, 1, &same("d#a", "d#number")))
            .with(line(2, 9, &same("d#a", "d#time")));
        assert_eq!(lines.fate("d#a"), Fate::Same("d#number".into()));
    }

    /// The items `here` beside what their sources say of the ids they have retired.
    fn retired(here: &[&str], marks: &[(&str, &[&str])]) -> Items {
        let item = |id: &&str| Item {
            id: id.to_string(),
            source: "d".into(),
            title: id.to_string(),
            above: Vec::new(),
            path: None,
            line: None,
            pointer: None,
        };
        Items {
            items: here.iter().map(item).collect(),
            retired: marks
                .iter()
                .map(|(id, to)| (id.to_string(), to.iter().map(ToString::to_string).collect()))
                .collect(),
            ..Items::default()
        }
    }

    #[test]
    fn a_retired_id_is_followed_until_a_line_says_something_else() {
        let marks = retired(
            &["d#new", "d#other"],
            &[
                ("d#gone", &[]),
                ("d#old", &["d#new"]),
                ("d#both", &["d#new", "d#other"]),
                ("d#round", &["d#trip"]),
                ("d#trip", &["d#round"]),
            ],
        );
        let lines = written(&[same("d#older", "d#old")]).marked(&marks);
        assert_eq!(lines.fate("d#gone"), Fate::Dropped { by: vec![] });
        assert!(lines.is_retired("d#gone") && !lines.is_retired("d#old"));
        assert_eq!(lines.fate("d#older"), Fate::Same("d#new".into()));
        assert_eq!(lines.names("d#new"), ["d#new", "d#old", "d#older"]);
        assert_eq!(
            lines.fate("d#both"),
            Fate::Split(vec!["d#new".into(), "d#other".into()])
        );
        assert_eq!(lines.fate("d#round"), Fate::Unknown);
        let became = lines.became("d#other");
        assert_eq!(became.len(), 1);
        assert!(became[0].0 == "d#both" && became[0].1.is_none());

        let lines = written(&[same("d#gone", "d#new"), same("d#old", "d#old")]).marked(&marks);
        assert_eq!(lines.fate("d#gone"), Fate::Same("d#new".into()));
        assert_eq!(lines.fate("d#old"), Fate::Here);
    }

    #[test]
    fn a_mark_that_names_an_id_that_is_no_item_is_followed_by_the_lines_and_never_reads_as_dropped()
    {
        let marks = retired(
            &["d#c"],
            &[
                ("d#a", &["d#b"]),
                ("d#x", &["d#nowhere"]),
                ("d#two", &["d#c", "d#nowhere"]),
            ],
        );
        let lines = written(&[same("d#b", "d#c")]).marked(&marks);
        assert_eq!(lines.fate("d#a"), Fate::Same("d#c".into()));
        for unsaid in ["d#x", "d#two"] {
            assert_eq!(lines.fate(unsaid), Fate::Unknown, "{unsaid}");
            assert!(
                !lines.is_retired(unsaid) && lines.dropped(unsaid).is_none(),
                "{unsaid}"
            );
        }
        // a line about where the named id went that drops it drops the old one too
        let lines = written(&[dropped("d#nowhere", &[])]).marked(&marks);
        assert_eq!(lines.fate("d#x"), Fate::Dropped { by: Vec::new() });
        // a line that says nothing of where it went tells nothing
        let note = json!({"event": "note", "item": "d#nowhere", "reason": "why"});
        assert_eq!(written(&[note]).marked(&marks).fate("d#x"), Fate::Unknown);
    }

    #[test]
    fn a_plain_value_is_an_id_when_it_is_an_item_or_a_line_knows_it_and_else_a_reason() {
        let mut marks = retired(&["d#c"], &[("d#a", &[]), ("d#r", &[]), ("d#far", &[])]);
        marks.retired_words = [("d#a", "d#b"), ("d#r", "d#obsolete"), ("d#far", "d#c")]
            .into_iter()
            .map(|(id, word)| (id.to_string(), vec![word.to_string()]))
            .collect();
        let lines = written(&[same("d#b", "d#c")]).marked(&marks);
        assert_eq!(lines.fate("d#a"), Fate::Same("d#c".into()));
        assert_eq!(lines.fate("d#far"), Fate::Same("d#c".into()));
        assert_eq!(lines.fate("d#r"), Fate::Dropped { by: Vec::new() });
    }
}
