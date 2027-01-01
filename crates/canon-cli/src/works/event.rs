//! A work as its events tell it: the order of the events, the state they leave it in, and what they say twice.

use std::collections::BTreeMap;

use canon_model::work_event::{
    Assignment, Deliverable, HandOver, ImportedHow, SearchNote, WaitKind, WorkClosing, WorkImport,
    WorkOpening, WorkRevalidation, WorkState,
};
use canon_model::{WorkContent, WorkEvent, WorkEventId};
use chrono::{DateTime, Utc};

/// How a work ended.
#[derive(Debug, Clone, Copy)]
pub struct End<'w> {
    /// The event that says it.
    pub event: &'w WorkEvent,
    pub at: DateTime<Utc>,
    pub state: WorkState,
    pub reason: Option<&'w str>,
}

/// A question, a wait or a block.
#[derive(Debug, Clone, Copy)]
pub struct Stop<'w> {
    /// What a `settle` names.
    pub id: WorkEventId,
    /// `ask`, `wait` or `block`.
    pub kind: &'static str,
    /// Structured wait kind when `kind == "wait"`.
    pub wait_kind: Option<WaitKind>,
    /// The person, the thing, or the work.
    pub on: &'w str,
    pub reference: Option<&'w str>,
    pub note: Option<&'w str>,
    pub until: Option<DateTime<Utc>>,
    /// When it was asked or began; `None` for one of another tool that said no time.
    pub at: Option<DateTime<Utc>>,
}

fn end_of(event: &WorkEvent) -> Option<End<'_>> {
    let (at, state, reason) = match &event.content {
        WorkContent::Close(_) => (event.envelope.at, WorkState::Closed, None),
        WorkContent::Withdraw { reason } => (
            event.envelope.at,
            WorkState::Withdrawn,
            Some(reason.as_str()),
        ),
        WorkContent::Import(import) => {
            let ended = import.ended.as_ref()?;
            let state = match ended.how {
                ImportedHow::Closed => WorkState::Closed,
                ImportedHow::Withdrawn => WorkState::Withdrawn,
            };
            (ended.at, state, ended.reason.as_deref())
        }
        _ => return None,
    };
    Some(End {
        event,
        at,
        state,
        reason,
    })
}

/// The questions, waits and blocks `event` says.
fn stops_of(event: &WorkEvent) -> Vec<Stop<'_>> {
    let id = event.event_id;
    match &event.content {
        WorkContent::Ask(question) => vec![Stop {
            id,
            kind: "ask",
            wait_kind: None,
            on: &question.whom,
            reference: question.reference.as_deref(),
            note: question.note.as_deref(),
            until: None,
            at: Some(event.envelope.at),
        }],
        WorkContent::Wait(stop) => vec![Stop {
            id,
            kind: "wait",
            wait_kind: Some(stop.effective_kind()),
            on: &stop.what,
            reference: stop.reference.as_deref(),
            note: stop.note.as_deref(),
            until: stop.until,
            at: Some(event.envelope.at),
        }],
        WorkContent::Block(stop) => vec![Stop {
            id,
            kind: "block",
            wait_kind: None,
            on: &stop.what,
            reference: stop.reference.as_deref(),
            note: stop.note.as_deref(),
            until: stop.until,
            at: Some(event.envelope.at),
        }],
        WorkContent::Import(import) => {
            let asks = import.asks.iter().map(|ask| Stop {
                id: ask.id,
                kind: "ask",
                wait_kind: None,
                on: &ask.question.whom,
                reference: ask.question.reference.as_deref(),
                note: ask.question.note.as_deref(),
                until: None,
                at: ask.at,
            });
            let waits = import.waits.iter().map(|wait| Stop {
                id: wait.id,
                kind: "wait",
                wait_kind: Some(wait.stop.effective_kind()),
                on: &wait.stop.what,
                reference: wait.stop.reference.as_deref(),
                note: wait.stop.note.as_deref(),
                until: wait.stop.until,
                // the file of another tool says no time of a wait
                at: None,
            });
            asks.chain(waits).collect()
        }
        _ => Vec::new(),
    }
}

/// One work: its events in order.
///
/// The order is `seq`, then the time, then the event's id, so two clones that both wrote read alike once they are merged.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub events: Vec<WorkEvent>,
}

/// The works `events` are of, by their id.
pub fn works(events: Vec<WorkEvent>) -> BTreeMap<String, Work> {
    let mut works: BTreeMap<String, Work> = BTreeMap::new();
    for event in events {
        works
            .entry(event.work_id.to_string())
            .or_insert_with(|| Work { events: Vec::new() })
            .events
            .push(event);
    }
    for work in works.values_mut() {
        work.events.sort_by_key(place);
    }
    works
}

fn place(event: &WorkEvent) -> (u32, DateTime<Utc>, WorkEventId) {
    (event.seq, event.envelope.at, event.event_id)
}

/// The rows somebody delivers of which nothing says what there is already, each with who delivers it.
pub(crate) fn without_search<'a>(
    deliverables: &'a [Assignment],
    search: &'a [SearchNote],
) -> impl Iterator<Item = (Deliverable, &'a str)> {
    deliverables.iter().filter_map(|held| {
        let performer = held.performer.as_deref()?;
        let is_said = search.iter().any(|note| note.row == held.row);
        (!is_said).then_some((held.row, performer))
    })
}

/// Each of `rows` as `<row>=<actor>`.
pub(crate) fn assigned<'a>(rows: impl Iterator<Item = (Deliverable, &'a str)>) -> Vec<String> {
    rows.map(|(row, performer)| format!("{}={performer}", row.as_str()))
        .collect()
}

impl Work {
    /// The first `open`, or the first `describe` of a work that was brought in: what it is about and delivers. None when the
    /// record is private or does not read, or when nobody described the work yet.
    pub fn opening(&self) -> Option<(&WorkEvent, &WorkOpening)> {
        self.events.iter().find_map(|event| match &event.content {
            WorkContent::Open(opening) | WorkContent::Describe(opening) => {
                Some((event, opening.as_ref()))
            }
            _ => None,
        })
    }

    /// What another tool knew of the work.
    pub fn import(&self) -> Option<&WorkImport> {
        self.events.iter().find_map(|event| match &event.content {
            WorkContent::Import(import) => Some(import.as_ref()),
            _ => None,
        })
    }

    pub fn title(&self) -> Option<&str> {
        self.opening()
            .map(|(_, opening)| opening.title.as_str())
            .or_else(|| self.import().map(|import| import.title.as_str()))
    }

    pub fn opened_at(&self) -> Option<DateTime<Utc>> {
        self.import()
            .map(|import| import.opened_at)
            .or_else(|| self.opening().map(|(event, _)| event.envelope.at))
    }

    /// The repositories the work is for, when that is not the one it is recorded in alone; empty for a work of none.
    pub fn for_repositories(&self) -> Option<&[String]> {
        match self.opening() {
            Some((_, opening)) => opening.for_repositories.as_deref(),
            None => self
                .import()
                .map(|import| import.for_repositories.as_slice()),
        }
    }

    /// The repository the rows of its list are of when they name none; `here` is the one the work is recorded in.
    pub fn repository_of_rows<'w>(&'w self, here: &'w str) -> &'w str {
        match self.for_repositories() {
            Some([one]) => one,
            _ => here,
        }
    }

    /// The latest milestone or off-roadmap alignment event recorded on the work, if any.
    pub fn alignment(&self) -> Option<&canon_model::work_event::WorkAlignment> {
        self.events
            .iter()
            .rev()
            .find_map(|event| match &event.content {
                WorkContent::Align(alignment) => Some(alignment),
                _ => None,
            })
    }

    /// The effective direct milestone bindings of the work: the latest `align` event when present, else the opening's.
    pub fn direct_milestones(&self) -> &[String] {
        match self.alignment() {
            Some(alignment) => alignment.milestones.as_slice(),
            None => self
                .opening()
                .map_or(&[], |(_, opening)| opening.milestones.as_slice()),
        }
    }

    /// The effective off-roadmap reason of the work: the latest `align` event when present, else the opening's.
    pub fn off_roadmap(&self) -> Option<&str> {
        match self.alignment() {
            Some(alignment) => alignment.off_roadmap.as_deref(),
            None => self
                .opening()
                .and_then(|(_, opening)| opening.off_roadmap.as_deref()),
        }
    }

    /// Whether it was brought in and nobody has said yet what it is about and delivers.
    pub fn is_undescribed(&self) -> bool {
        self.opening().is_none() && self.import().is_some()
    }

    /// Directives detached by append-only `align` events on this work (0.85.5).
    pub fn removed_directives(&self) -> std::collections::BTreeSet<&str> {
        self.events
            .iter()
            .filter_map(|event| match &event.content {
                WorkContent::Align(alignment) => Some(alignment.remove_directives.as_slice()),
                _ => None,
            })
            .flatten()
            .map(|number| crate::directives::bare(number))
            .collect()
    }

    /// The numbers of the directives the work answers (minus any detached by `align`). A record of canon 0.65 can have the prefix `directive:` before one.
    pub fn directives(&self) -> impl Iterator<Item = &str> {
        let recorded: &[String] = match self.opening() {
            Some((_, opening)) => &opening.directives,
            None => self.import().map_or(&[], |import| &import.directives),
        };
        let removed = self.removed_directives();
        recorded
            .iter()
            .map(|number| crate::directives::bare(number))
            .filter(move |number| !removed.contains(number))
    }

    /// Directive numbers recorded as unverified at opening because the configured verifier was unavailable (0.85.1).
    pub fn unverified_directives(&self) -> &[String] {
        self.opening()
            .map_or(&[], |(_, opening)| opening.unverified_directives.as_slice())
    }

    /// When something was last said of the work. Of what another tool knew, when it ended there, else the latest of when it was
    /// opened, when its brief was written and when its questions were asked: that it was brought in moved nothing.
    pub fn moved_at(&self) -> Option<DateTime<Utc>> {
        let moved = self.events.iter().map(|event| match &event.content {
            WorkContent::Import(import) => import.ended.as_ref().map_or_else(
                || {
                    let brief = import.brief.as_ref().map(|brief| brief.at);
                    let asked = import.asks.iter().filter_map(|ask| ask.at);
                    brief
                        .into_iter()
                        .chain(asked)
                        .fold(import.opened_at, Ord::max)
                },
                |ended| ended.at,
            ),
            _ => event.envelope.at,
        });
        moved.max()
    }

    /// What was looked for: the search record of the opening, then the notes added later, in order.
    pub(crate) fn searches(&self) -> impl Iterator<Item = &SearchNote> {
        let opened = self.opening().into_iter();
        let opened = opened.flat_map(|(_, opening)| &opening.search);
        opened.chain(self.later_searches())
    }

    fn later_searches(&self) -> impl Iterator<Item = &SearchNote> {
        let later = self.events.iter().filter_map(|event| match &event.content {
            WorkContent::Search { search } => Some(search),
            _ => None,
        });
        later.flatten()
    }

    /// [`without_search`] of the opening, less the rows a later search says something of. A description of a brought-in work
    /// is asked for no search, so it has none to miss.
    pub(crate) fn unsearched(&self) -> impl Iterator<Item = (Deliverable, &str)> {
        let opened = self.events.iter().find_map(|event| match &event.content {
            WorkContent::Open(opening) => Some(opening.as_ref()),
            _ => None,
        });
        opened
            .into_iter()
            .flat_map(|opening| without_search(&opening.deliverables, &opening.search))
            .filter(|(row, _)| self.later_searches().all(|note| note.row != *row))
    }

    pub fn branches(&self) -> &[String] {
        match self.opening() {
            Some((_, opening)) => &opening.branches,
            None => self.import().map_or(&[], |import| &import.branches),
        }
    }

    /// Who the work was last given to.
    pub fn receiver(&self) -> Option<&str> {
        let handed = self
            .events
            .iter()
            .rev()
            .find_map(|event| match &event.content {
                WorkContent::HandOver(hand_over) => match hand_over.how {
                    HandOver::Given { .. } => Some(hand_over.to.as_str()),
                    HandOver::Taken { .. } => None,
                },
                _ => None,
            });
        handed.or_else(|| self.import()?.receiver.as_deref())
    }

    /// The questions, waits and blocks, in order.
    pub fn stops(&self) -> impl Iterator<Item = Stop<'_>> {
        self.events.iter().flat_map(stops_of)
    }

    /// The first end of the work.
    pub fn end(&self) -> Option<End<'_>> {
        self.events.iter().find_map(end_of)
    }

    pub fn state(&self) -> WorkState {
        match self.end() {
            Some(end) => end.state,
            None => self
                .events
                .iter()
                .rev()
                .find_map(|event| match event.content {
                    WorkContent::Private { state } => Some(state),
                    _ => None,
                })
                .unwrap_or(WorkState::Open),
        }
    }

    /// Every closing: the first one closed the work, and the results of all of them are its results.
    pub fn closings(&self) -> impl Iterator<Item = (&WorkEvent, &WorkClosing)> {
        self.events.iter().filter_map(|event| match &event.content {
            WorkContent::Close(closing) => Some((event, closing.as_ref())),
            _ => None,
        })
    }

    /// Every post-close revalidation event, in order.
    pub fn revalidations(&self) -> impl Iterator<Item = (&WorkEvent, &WorkRevalidation)> {
        self.events.iter().filter_map(|event| match &event.content {
            WorkContent::Revalidate(rev) => Some((event, rev)),
            _ => None,
        })
    }

    /// The highest number a hold of the work had. A hand-over gives the next one.
    pub fn highest_hold(&self) -> u32 {
        self.events
            .iter()
            .filter_map(|event| match &event.content {
                WorkContent::Import(import) => Some(import.highest_hold()),
                WorkContent::HandOver(_) => Some(event.hold?.saturating_add(1)),
                _ => event.hold,
            })
            .max()
            .unwrap_or(0)
    }

    /// What two writers both did, where the first in order counts: a sentence for each later one.
    pub fn said_twice(&self) -> Vec<String> {
        let mut twice = Vec::new();
        let mut opened: Option<&WorkEvent> = None;
        let mut handed: BTreeMap<u32, &WorkEvent> = BTreeMap::new();
        for event in &self.events {
            let id = &event.event_id;
            match &event.content {
                WorkContent::Open(_) | WorkContent::Describe(_) => match opened {
                    Some(first) => twice.push(format!(
                        "the {} {id} came after {}, which counts",
                        match event.content {
                            WorkContent::Open(_) => "opening",
                            _ => "description",
                        },
                        first.event_id
                    )),
                    None => opened = Some(event),
                },
                WorkContent::Close(_) | WorkContent::Withdraw { .. } => {
                    if let Some(first) = self.end().filter(|first| first.event.event_id != *id) {
                        twice.push(format!(
                            "the {} {id} came after the {} {}, which counts",
                            event.content.name(),
                            first.event.content.name(),
                            first.event.event_id
                        ));
                    }
                }
                WorkContent::HandOver(hand_over) => {
                    let Some(hold) = event.hold else { continue };
                    match handed.get(&hold) {
                        Some(first) => twice.push(format!(
                            "hold {hold} was {} twice: {id} came after {}, which counts",
                            match hand_over.how {
                                HandOver::Given { .. } => "handed over",
                                HandOver::Taken { .. } => "taken over",
                            },
                            first.event_id
                        )),
                        None => {
                            handed.insert(hold, event);
                        }
                    }
                }
                _ => {}
            }
        }
        twice
    }

    /// The text the work is found by: what its events say, one string a line. The words of a search record are left out,
    /// since they name what was looked for and not what the work is about.
    pub fn text(&self) -> String {
        let mut said: Vec<&str> = Vec::new();
        for event in &self.events {
            match &event.content {
                WorkContent::Open(opening) | WorkContent::Describe(opening) => {
                    said.extend(
                        opening
                            .for_repositories
                            .iter()
                            .flatten()
                            .map(String::as_str),
                    );
                    said.extend(opening.targets.iter().map(String::as_str));
                    said.extend(opening.list.iter().map(|row| row.id.as_str()));
                    said.extend(opening.directives.iter().map(String::as_str));
                    said.extend(opening.branches.iter().map(String::as_str));
                    for tried in &opening.trial {
                        said.extend([&*tried.reference, &*tried.input, &*tried.outcome]);
                    }
                }
                WorkContent::Import(import) => {
                    let lists = [
                        &import.former_ids,
                        &import.for_repositories,
                        &import.directives,
                        &import.branches,
                    ];
                    said.extend(lists.into_iter().flatten().map(String::as_str));
                    said.extend(import.receiver.as_deref());
                    said.extend(import.brief.as_ref().map(|brief| brief.text.as_str()));
                    said.extend(import.draft.as_ref().map(|draft| draft.text.as_str()));
                    said.extend(import.released.as_ref().and_then(|end| end.note.as_deref()));
                    for stop in stops_of(event) {
                        said.push(stop.on);
                        said.extend(stop.reference);
                        said.extend(stop.note);
                    }
                    if let Some(ended) = &import.ended {
                        said.extend(ended.reason.as_deref());
                        said.extend(ended.results.iter().map(String::as_str));
                    }
                }
                WorkContent::Answer(answer) => {
                    said.push(&answer.reference);
                    said.extend(answer.reason.as_deref());
                }
                WorkContent::Look(look) => said.extend(look.note.as_deref()),
                WorkContent::HandOver(hand_over) => match &hand_over.how {
                    HandOver::Given { brief, .. } => said.push(brief),
                    HandOver::Taken { reason, .. } => said.push(reason),
                },
                WorkContent::Ask(question) => {
                    said.push(&question.whom);
                    said.extend(question.reference.as_deref());
                    said.extend(question.note.as_deref());
                }
                WorkContent::Wait(stop) | WorkContent::Block(stop) => {
                    said.push(&stop.what);
                    said.extend(stop.reference.as_deref());
                    said.extend(stop.note.as_deref());
                }
                WorkContent::Settle(settlement) => {
                    said.extend(settlement.reference.as_deref());
                    said.extend(settlement.note.as_deref());
                }
                WorkContent::Close(closing) => {
                    said.extend(
                        closing
                            .results
                            .iter()
                            .map(|result| result.is.name_and_value().1),
                    );
                    for row in &closing.rows {
                        said.push(&row.id);
                        said.extend(row.proof.as_deref());
                        said.extend(row.reason.as_deref());
                    }
                    for entry in &closing.changed {
                        said.push(&entry.summary);
                        said.extend(entry.verified_at.as_deref());
                    }
                    said.extend(closing.no_change_reason.as_deref());
                }
                WorkContent::Revalidate(rev) => {
                    said.push(&rev.note);
                    said.extend(rev.verified_at.as_deref());
                }
                WorkContent::Withdraw { reason } => said.push(reason),
                WorkContent::Align(alignment) => {
                    said.extend(alignment.off_roadmap.as_deref());
                }
                // the words of a search name what was looked for, as in an opening
                WorkContent::Search { .. } | WorkContent::Private { .. } => {}
            }
        }
        said.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn event(id: u8, seq: u32, hold: Option<u32>, content: Value) -> WorkEvent {
        let mut event = json!({
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "event_id": format!("01M9ZZN98KG7C8RR2WP9J5VP{id:02}"), "work_id": "w1", "seq": seq, "hold": hold
        });
        if hold.is_none() {
            event.as_object_mut().unwrap().remove("hold");
        }
        event
            .as_object_mut()
            .unwrap()
            .extend(content.as_object().unwrap().clone());
        serde_json::from_value(event).unwrap()
    }

    fn one(events: Vec<WorkEvent>) -> Work {
        works(events).remove("w1").unwrap()
    }

    #[test]
    fn of_two_closings_the_first_counts_and_the_results_of_both_stay() {
        let open =
            json!({"event": "open", "work_kind": "fix", "title": "t", "targets": ["design#login"]});
        let close = |commit: &str| json!({"event": "close", "results": [{"row": "code", "commit": commit}]});
        let work = one(vec![
            event(3, 2, Some(1), close("bbbb")),
            event(2, 2, Some(1), close("aaaa")),
            event(1, 1, Some(1), open),
        ]);
        assert_eq!(work.state(), WorkState::Closed);
        assert!(
            work.end()
                .unwrap()
                .event
                .event_id
                .to_string()
                .ends_with("02")
        );
        assert_eq!(work.closings().count(), 2);
        assert_eq!(work.said_twice().len(), 1, "{:?}", work.said_twice());
        assert!(work.said_twice()[0].contains("VP03 came after the close"));
    }

    #[test]
    fn a_hand_over_gives_the_next_number_and_the_second_one_of_a_hold_is_reported() {
        let hand = |to: &str| json!({"event": "hand_over", "to": to, "brief": "go on"});
        let work = one(vec![
            event(1, 1, Some(4), hand("bo")),
            event(2, 1, Some(4), hand("cy")),
        ]);
        assert_eq!(work.highest_hold(), 5);
        assert_eq!(work.said_twice().len(), 1);
        assert_eq!(work.state(), WorkState::Open);
    }

    #[test]
    fn a_private_work_has_the_state_its_last_event_left_it_in() {
        let work = one(vec![
            event(1, 1, None, json!({"event": "private", "state": "open"})),
            event(2, 2, None, json!({"event": "private", "state": "closed"})),
        ]);
        assert_eq!(work.state(), WorkState::Closed);
        assert!(work.opening().is_none());
        assert_eq!(work.text(), "");
    }

    #[test]
    fn the_words_of_a_search_do_not_find_the_work_that_looked_for_them() {
        let work = one(vec![event(
            1,
            1,
            None,
            json!({
                "event": "open", "work_kind": "build", "title": "Sign in", "targets": ["design#login"], "branches": ["login-code"],
                "search": [{"row": "code", "places": ["src"], "words": ["magic link"]}]
            }),
        )]);
        assert!(work.text().contains("login-code") && !work.text().contains("magic link"));
    }
}
