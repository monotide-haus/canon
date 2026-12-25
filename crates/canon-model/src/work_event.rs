//! `WorkEvent`: one event of a work, the record kind `work_event` (`docs/design/plan-graph.md`, "The records").
//!
//! A work is somebody doing something about one or more items. It is the sum of its events and nothing else: every event is a
//! record of its own that no other event replaces, so two clones that both wrote merge without a conflict.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{Actor, CanonRecord, Envelope, RecordKind};
use crate::ids::{WorkEventId, WorkId};

/// One event of a work.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: WorkEventId,
    pub work_id: WorkId,
    /// The event's place in its work, from 1. Two clones may give one number twice: the time and then the event id decide.
    pub seq: u32,
    /// The number of the hold the event was written under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<u32>,
    #[serde(flatten)]
    pub content: WorkContent,
}

/// What happened, by the member `event`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum WorkContent {
    Open(Box<WorkOpening>),
    Answer(WorkAnswer),
    Look(WorkLook),
    HandOver(WorkHandOver),
    /// A question to a person.
    Ask(WorkQuestion),
    /// The work waits for something.
    Wait(WorkStop),
    /// The work keeps another one from going on.
    Block(WorkStop),
    /// The end of a question, a wait or a block.
    Settle(WorkSettlement),
    Close(WorkClosing),
    Withdraw {
        reason: String,
    },
    /// An event of a work not everyone may read: what it left the work in, and nothing else.
    Private {
        state: WorkState,
    },
}

impl WorkContent {
    /// The value of the member `event`.
    pub const fn name(&self) -> &'static str {
        match self {
            WorkContent::Open(_) => "open",
            WorkContent::Answer(_) => "answer",
            WorkContent::Look(_) => "look",
            WorkContent::HandOver(_) => "hand_over",
            WorkContent::Ask(_) => "ask",
            WorkContent::Wait(_) => "wait",
            WorkContent::Block(_) => "block",
            WorkContent::Settle(_) => "settle",
            WorkContent::Close(_) => "close",
            WorkContent::Withdraw { .. } => "withdraw",
            WorkContent::Private { .. } => "private",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    Open,
    Closed,
    Withdrawn,
}

impl WorkState {
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkState::Open => "open",
            WorkState::Closed => "closed",
            WorkState::Withdrawn => "withdrawn",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    Build,
    Documentation,
    Research,
    Survey,
    Fix,
}

impl WorkKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            WorkKind::Build => "build",
            WorkKind::Documentation => "documentation",
            WorkKind::Research => "research",
            WorkKind::Survey => "survey",
            WorkKind::Fix => "fix",
        }
    }
}

/// What a work can deliver.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Deliverable {
    Text,
    Code,
    Tests,
    Measurement,
    Review,
    Release,
    Table,
    Decision,
    Rows,
}

impl Deliverable {
    pub const fn as_str(self) -> &'static str {
        match self {
            Deliverable::Text => "text",
            Deliverable::Code => "code",
            Deliverable::Tests => "tests",
            Deliverable::Measurement => "measurement",
            Deliverable::Review => "review",
            Deliverable::Release => "release",
            Deliverable::Table => "table",
            Deliverable::Decision => "decision",
            Deliverable::Rows => "rows",
        }
    }
}

/// `open`: what the work is about, what it delivers, and what its author looked for first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkOpening {
    pub work_kind: WorkKind,
    pub title: String,
    /// Items, as `<source>#<item>` of this repository or `<repository>:<source>#<item>` of another.
    pub targets: Vec<String>,
    /// The things a work about many things is about: a set, in the order it was given.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<WorkRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deliverables: Vec<Assignment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search: Vec<SearchNote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trial: Vec<Trial>,
    /// The numbers of the directives the work answers, never their text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopens: Option<Reopening>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_compared: Vec<NotCompared>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkRow {
    pub id: String,
    /// What changes when the thing does, for example its commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Assignment {
    pub row: Deliverable,
    /// Who delivers it; absent when the work does not need the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performer: Option<String>,
}

/// What a search for one deliverable found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SearchNote {
    pub row: Deliverable,
    #[serde(flatten)]
    pub found: SearchFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SearchFound {
    /// The closest thing there is, as a place that can be opened.
    Closest { closest: String },
    /// Nothing, in these places, by these words.
    Nothing {
        places: Vec<String>,
        words: Vec<String>,
    },
}

/// What something that may already do it gave on the same input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Trial {
    pub row: Deliverable,
    pub reference: String,
    pub input: String,
    pub outcome: String,
}

/// Why a finished result is opened again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reopening {
    /// The work whose result it is.
    pub result: WorkId,
    pub reason: ReopenReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReopenReason {
    /// Something happened after it.
    After,
    /// It left a part out.
    Omitted,
    Wrong,
    /// A decision it stands on changed.
    Changed,
    /// It conflicts with another result.
    Conflicts,
}

/// A repository, or in it one source of items or the records of one work, that could not be read when the work was compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotCompared {
    pub repository: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The name of the folder of the work's records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<String>,
    pub reason: String,
}

/// `answer`: how this work stands to another one that is about the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkAnswer {
    pub other: WorkId,
    pub answer: AnswerKind,
    /// What can be opened to check the answer.
    pub reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnswerKind {
    Join,
    Use,
    Rest,
    Split,
    Separately,
}

/// `look`: what another agent than the author says of a "separately".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkLook {
    /// The `answer` event that was read.
    pub answer_event: WorkEventId,
    pub verdict: LookVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LookVerdict {
    /// The two works are rightly separate.
    Separate,
    /// They are the same work.
    Same,
}

/// `hand_over`: who holds the work from here on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkHandOver {
    pub to: String,
    #[serde(flatten)]
    pub how: HandOver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HandOver {
    /// The holder gave it, with a brief and the rows that are left.
    Given {
        brief: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<String>,
    },
    /// Another agent took it from its holder.
    Taken { taken_from: Actor, reason: String },
}

/// `ask`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkQuestion {
    pub whom: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `wait` and `block`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkStop {
    /// What the work waits for, or the work it blocks.
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `settle`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkSettlement {
    /// The `ask`, `wait` or `block` it ends.
    pub of: WorkEventId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// `close`: the result of each deliverable, and the state of each row of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkClosing {
    pub results: Vec<WorkResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<RowOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<AsOf>,
    /// Whether this is the one result of its items that is shown first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkResult {
    pub row: Deliverable,
    #[serde(flatten)]
    pub is: ResultPlace,
}

/// Where a result is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResultPlace {
    Commit(String),
    Evidence(String),
    File(String),
    Decision(String),
    /// Another work delivers the row.
    PassedTo(WorkId),
}

impl ResultPlace {
    /// The member that holds the place, and its value.
    pub fn name_and_value(&self) -> (&'static str, &str) {
        match self {
            ResultPlace::Commit(value) => ("commit", value),
            ResultPlace::Evidence(value) => ("evidence", value),
            ResultPlace::File(value) => ("file", value),
            ResultPlace::Decision(value) => ("decision", value),
            ResultPlace::PassedTo(work) => ("passed_to", work.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RowOutcome {
    pub id: String,
    pub state: RowState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RowState {
    Done,
    Open,
    NotApplicable,
}

impl RowState {
    pub const fn as_str(self) -> &'static str {
        match self {
            RowState::Done => "done",
            RowState::Open => "open",
            RowState::NotApplicable => "not_applicable",
        }
    }
}

/// The time and the commit a closed list was true for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AsOf {
    pub commit: String,
    pub at: DateTime<Utc>,
}

impl CanonRecord for WorkEvent {
    const KIND: RecordKind = RecordKind::WorkEvent;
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
            "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "actor": {"agent_id": "ada"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPK8", "work_id": "chain_885b", "seq": 2, "hold": 1
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        event
    }

    #[test]
    fn every_event_comes_back_as_it_was_written() {
        let id = "01M9ZZN98KG7C8RR2WP9J5VPK9";
        for content in [
            json!({"event": "answer", "other": "w1", "answer": "separately", "reference": "w1", "reason": "another list"}),
            json!({"event": "look", "answer_event": id, "verdict": "same"}),
            json!({"event": "hand_over", "to": "bo", "brief": "go on", "rows": ["r1"]}),
            json!({"event": "hand_over", "to": "bo", "taken_from": {"agent_id": "ada", "session_id": "s1"}, "reason": "gone"}),
            json!({"event": "ask", "whom": "the owner", "note": "which one?"}),
            json!({"event": "wait", "what": "the release"}),
            json!({"event": "block", "what": "w2", "reference": "issue:1"}),
            json!({"event": "settle", "of": id}),
            json!({"event": "close", "results": [{"row": "code", "commit": "3f2a91bc"}, {"row": "review", "passed_to": "w2"}],
                   "rows": [{"id": "r1", "state": "done", "proof": "3f2a91bc"}, {"id": "r2", "state": "not_applicable"}],
                   "as_of": {"commit": "3f2a91bc", "at": "2026-12-25T10:00:00Z"}, "current": true}),
            json!({"event": "withdraw", "reason": "not needed"}),
            json!({"event": "private", "state": "open"}),
        ] {
            let written = event(&content);
            let read: WorkEvent = serde_json::from_value(written.clone())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(read.content.name(), content["event"].as_str().unwrap());
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
        }
    }

    #[test]
    fn an_event_without_what_it_must_say_does_not_read() {
        for content in [
            json!({"event": "open", "work_kind": "fix", "targets": ["design#login"]}),
            json!({"event": "answer", "other": "w1", "answer": "maybe", "reference": "w1"}),
            json!({"event": "hand_over", "to": "bo"}),
            json!({"event": "hand_over", "to": "bo", "taken_from": {"agent_id": "ada"}}),
            json!({"event": "close", "results": [{"row": "code"}]}),
            json!({"event": "open", "work_kind": "fix", "title": "t", "targets": [], "search": [{"row": "code", "places": ["src"]}]}),
            json!({"event": "withdraw"}),
            json!({"event": "claim"}),
        ] {
            assert!(
                serde_json::from_value::<WorkEvent>(event(&content)).is_err(),
                "{content}"
            );
        }
    }
}
