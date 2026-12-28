//! `ItemEvent`: one line about an item, the record kind `item_event` (`docs/design/020-plan-graph.md`, "Replacing a design").
//!
//! An item lives in the file that holds it and has no record. What that file cannot say is a line: where an item went, that it is
//! put off, that there is nothing to build, that its meaning changed. A line is a record of its own that no other line replaces,
//! so two clones that both wrote merge without a conflict.

use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ItemEventId, Sha, WorkId};

/// One line about an item, or about a whole source of items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: ItemEventId,
    /// The line's place among those of its item, from 1. Two clones may give one number twice: the time and then the event id
    /// decide.
    pub seq: u32,
    /// The commit its author had; absent in a repository without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_commit: Option<Sha>,
    #[serde(flatten)]
    pub content: ItemContent,
}

/// What the line says, by the member `event`. An item is `<source>#<item>` of this repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ItemContent {
    /// Only the name or the place changed. An item that names itself came back.
    Same { item: String, to: String },
    /// Its meaning changed, and it is another item now.
    ChangedInto { item: String, to: String },
    /// It is several items now.
    Split { item: String, to: Vec<String> },
    /// It is not built.
    Dropped {
        item: String,
        /// What can be opened to read why.
        decision: String,
        /// The items that take its place.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        by: Vec<String>,
    },
    /// No item of the source is built.
    SourceDropped { source: String, decision: String },
    /// It is put off until the end of a day (UTC).
    Deferred {
        item: String,
        until: NaiveDate,
        reason: String,
    },
    /// There is nothing to build.
    Note { item: String, reason: String },
    /// It kept its id and means something else now.
    Changed { item: String, decision: String },
    /// Somebody looked at the changed item for a work.
    Looked { item: String, work: WorkId },
}

impl ItemContent {
    /// The value of the member `event`.
    pub const fn name(&self) -> &'static str {
        match self {
            ItemContent::Same { .. } => "same",
            ItemContent::ChangedInto { .. } => "changed_into",
            ItemContent::Split { .. } => "split",
            ItemContent::Dropped { .. } => "dropped",
            ItemContent::SourceDropped { .. } => "source_dropped",
            ItemContent::Deferred { .. } => "deferred",
            ItemContent::Note { .. } => "note",
            ItemContent::Changed { .. } => "changed",
            ItemContent::Looked { .. } => "looked",
        }
    }

    /// The item the line is about; `None` for one about a whole source.
    pub fn item(&self) -> Option<&str> {
        match self {
            ItemContent::Same { item, .. }
            | ItemContent::ChangedInto { item, .. }
            | ItemContent::Split { item, .. }
            | ItemContent::Dropped { item, .. }
            | ItemContent::Deferred { item, .. }
            | ItemContent::Note { item, .. }
            | ItemContent::Changed { item, .. }
            | ItemContent::Looked { item, .. } => Some(item),
            ItemContent::SourceDropped { .. } => None,
        }
    }

    /// The source of what the line is about.
    pub fn source(&self) -> &str {
        match self {
            ItemContent::SourceDropped { source, .. } => source,
            _ => self
                .item()
                .and_then(|item| item.split('#').next())
                .unwrap_or_default(),
        }
    }

    /// The items the line leads to: what the item became, or what takes the place of a dropped one.
    pub fn leads_to(&self) -> &[String] {
        match self {
            ItemContent::Same { to, .. } | ItemContent::ChangedInto { to, .. } => {
                std::slice::from_ref(to)
            }
            ItemContent::Split { to, .. } => to,
            ItemContent::Dropped { by, .. } => by,
            _ => &[],
        }
    }
}

impl ItemEvent {
    /// What orders the lines of an item: the counter, then the time, then the id.
    pub fn place(&self) -> (u32, DateTime<Utc>, ItemEventId) {
        (self.seq, self.envelope.at, self.event_id)
    }
}

impl CanonRecord for ItemEvent {
    const KIND: RecordKind = RecordKind::ItemEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    fn event(content: &Value) -> Value {
        let mut event = json!({
            "schema": 1, "kind": "item_event", "at": "2026-12-26T10:00:00Z", "actor": {"agent_id": "ada"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8", "seq": 2
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        event
    }

    #[test]
    fn every_line_comes_back_as_it_was_written() {
        for content in [
            json!({"event": "same", "item": "design#login", "to": "design#sign-in", "code_commit": "a".repeat(40)}),
            json!({"event": "changed_into", "item": "design#login", "to": "design#sign-in"}),
            json!({"event": "split", "item": "design#login", "to": ["design#code", "design#link"]}),
            json!({"event": "dropped", "item": "design#login", "decision": "#12"}),
            json!({"event": "dropped", "item": "design#login", "decision": "#12", "by": ["design#code"]}),
            json!({"event": "source_dropped", "source": "design", "decision": "decision:7"}),
            json!({"event": "deferred", "item": "design#login", "until": "2027-01-31", "reason": "after the release"}),
            json!({"event": "note", "item": "design#login", "reason": "it only explains"}),
            json!({"event": "changed", "item": "design#login", "decision": "acme/shop#12"}),
            json!({"event": "looked", "item": "design#login", "work": "w1"}),
        ] {
            let written = event(&content);
            let read: ItemEvent = serde_json::from_value(written.clone())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(read.content.name(), content["event"].as_str().unwrap());
            assert_eq!(read.content.item(), content["item"].as_str());
            assert_eq!(read.content.source(), "design");
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
        }
    }

    #[test]
    fn a_line_without_what_it_must_say_does_not_read() {
        for content in [
            json!({"event": "same", "item": "design#login"}),
            json!({"event": "same", "to": "design#login"}),
            json!({"event": "split", "item": "design#login", "to": "design#code"}),
            json!({"event": "dropped", "item": "design#login"}),
            json!({"event": "source_dropped", "item": "design#login", "decision": "#1"}),
            json!({"event": "deferred", "item": "design#login", "until": "soon", "reason": "later"}),
            json!({"event": "note", "item": "design#login"}),
            json!({"event": "looked", "item": "design#login"}),
            json!({"event": "gone", "item": "design#login"}),
        ] {
            assert!(
                serde_json::from_value::<ItemEvent>(event(&content)).is_err(),
                "{content}"
            );
        }
    }
}
