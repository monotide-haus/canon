//! A work as its events tell it: the order of the events, the state they leave it in, and what they say twice.

use std::collections::BTreeMap;

use canon_model::work_event::{HandOver, WorkClosing, WorkOpening, WorkState};
use canon_model::{WorkContent, WorkEvent, WorkEventId};
use chrono::{DateTime, Utc};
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

impl Work {
    /// The first `open`; none when its record is private or does not read.
    pub fn opening(&self) -> Option<(&WorkEvent, &WorkOpening)> {
        self.events.iter().find_map(|event| match &event.content {
            WorkContent::Open(opening) => Some((event, opening.as_ref())),
            _ => None,
        })
    }

    /// The first event that ended the work.
    pub fn end(&self) -> Option<&WorkEvent> {
        self.events.iter().find(|event| {
            matches!(
                event.content,
                WorkContent::Close(_) | WorkContent::Withdraw { .. }
            )
        })
    }

    pub fn state(&self) -> WorkState {
        match self.end().map(|event| &event.content) {
            Some(WorkContent::Close(_)) => WorkState::Closed,
            Some(_) => WorkState::Withdrawn,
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
            WorkContent::Close(closing) => Some((event, closing)),
            _ => None,
        })
    }

    /// The highest number a hold of the work had. A hand-over gives the next one.
    pub fn highest_hold(&self) -> u32 {
        self.events
            .iter()
            .filter_map(|event| {
                let given = matches!(event.content, WorkContent::HandOver(_));
                event.hold.map(|hold| hold.saturating_add(u32::from(given)))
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
                WorkContent::Open(_) => match opened {
                    Some(first) => twice.push(format!(
                        "the opening {id} came after {}, which counts",
                        first.event_id
                    )),
                    None => opened = Some(event),
                },
                WorkContent::Close(_) | WorkContent::Withdraw { .. } => {
                    if let Some(first) = self.end().filter(|first| first.event_id != *id) {
                        twice.push(format!(
                            "the {} {id} came after the {} {}, which counts",
                            event.content.name(),
                            first.content.name(),
                            first.event_id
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
                WorkContent::Open(opening) => {
                    said.extend(opening.targets.iter().map(String::as_str));
                    said.extend(opening.list.iter().map(|row| row.id.as_str()));
                    said.extend(opening.directives.iter().map(String::as_str));
                    said.extend(opening.branches.iter().map(String::as_str));
                    for tried in &opening.trial {
                        said.extend([&*tried.reference, &*tried.input, &*tried.outcome]);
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
                    }
                }
                WorkContent::Withdraw { reason } => said.push(reason),
                WorkContent::Private { .. } => {}
            }
        }
        said.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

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
        assert!(work.end().unwrap().event_id.to_string().ends_with("02"));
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
