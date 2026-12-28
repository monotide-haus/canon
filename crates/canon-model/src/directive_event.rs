//! `DirectiveEvent`: one line about a directive from outside, the record kind `directive_event`
//! (`docs/design/020-plan-graph.md`, "Directives").
//!
//! Whoever keeps the directives has a ledger of his own. canon knows a directive by its number and never holds its text. That a
//! work is at it, or finished it, follows from the works; what no work can say is a line: that an item is what was asked for,
//! that it was answered, that there is nothing to do, that it is open again. A line is a record of its own that no other line
//! replaces.
//!
//! The lines of one directive may lie in several repositories, so they have no counter: the time orders them, then the id.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{DirectiveEventId, Sha};

/// One line about a directive, or about one of the things it asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DirectiveEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: DirectiveEventId,
    /// The number of the directive as its ledger has it; `<number>/<n>` for the `n`th thing it asks for.
    pub directive: String,
    /// The commit its author had; absent in a repository without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_commit: Option<Sha>,
    #[serde(flatten)]
    pub content: DirectiveContent,
}

/// What the line says, by the member `event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DirectiveContent {
    /// These items of this repository, each `<source>#<item>`, are what it asks for.
    Settled { into: Vec<String> },
    /// An answer ended it.
    Answered {
        /// What can be opened to read the answer.
        decision: String,
    },
    /// There is nothing to do.
    Nothing { reason: String },
    /// It is open again: no earlier line and no work that finished earlier counts any more.
    Open { reason: String },
}

impl DirectiveContent {
    /// The value of the member `event`.
    pub const fn name(&self) -> &'static str {
        match self {
            DirectiveContent::Settled { .. } => "settled",
            DirectiveContent::Answered { .. } => "answered",
            DirectiveContent::Nothing { .. } => "nothing",
            DirectiveContent::Open { .. } => "open",
        }
    }
}

impl DirectiveEvent {
    /// What orders the lines of a directive: the time, then the id.
    pub fn place(&self) -> (DateTime<Utc>, DirectiveEventId) {
        (self.envelope.at, self.event_id)
    }
}

impl CanonRecord for DirectiveEvent {
    const KIND: RecordKind = RecordKind::DirectiveEvent;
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
            "schema": 1, "kind": "directive_event", "at": "2026-12-27T10:00:00Z", "actor": {"agent_id": "ada"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPKA", "directive": "41/2"
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        event
    }

    #[test]
    fn every_line_comes_back_as_it_was_written() {
        for content in [
            json!({"event": "settled", "into": ["design#login"], "code_commit": "a".repeat(40)}),
            json!({"event": "settled", "into": ["design#login", "design#code"]}),
            json!({"event": "answered", "decision": "#12"}),
            json!({"event": "nothing", "reason": "it is so already"}),
            json!({"event": "open", "reason": "it falls short"}),
        ] {
            let written = event(&content);
            let read: DirectiveEvent = serde_json::from_value(written.clone())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(read.content.name(), content["event"].as_str().unwrap());
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
        }
    }

    #[test]
    fn a_line_without_what_it_must_say_does_not_read() {
        for content in [
            json!({"event": "settled"}),
            json!({"event": "settled", "into": "design#login"}),
            json!({"event": "answered", "reason": "why"}),
            json!({"event": "nothing"}),
            json!({"event": "open", "decision": "#12"}),
            json!({"event": "done"}),
        ] {
            assert!(
                serde_json::from_value::<DirectiveEvent>(event(&content)).is_err(),
                "{content}"
            );
        }
    }
}
