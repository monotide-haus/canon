//! `MilestoneEvent`: one event about a roadmap milestone, the record kind `milestone_event`.
//!
//! A milestone lives in the roadmap file and carries its declared scope and owner. What changes over time — setting a
//! target date, slipping a target date with a reason and optional decision, or declaring current health — is recorded
//! as an append-only event record so two clones that both wrote merge without a conflict.

use std::fmt;

use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::MilestoneEventId;

/// One event about a roadmap milestone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MilestoneEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: MilestoneEventId,
    /// The milestone identifier as declared in the roadmap document.
    pub milestone_id: String,
    #[serde(flatten)]
    pub content: MilestoneContent,
}

/// Health status declared for a roadmap milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MilestoneHealth {
    OnTrack,
    AtRisk,
    OffTrack,
}

impl MilestoneHealth {
    /// The wire string this health status serializes to.
    pub const fn as_str(self) -> &'static str {
        match self {
            MilestoneHealth::OnTrack => "on_track",
            MilestoneHealth::AtRisk => "at_risk",
            MilestoneHealth::OffTrack => "off_track",
        }
    }

    /// Parse a wire health string.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "on_track" => Some(Self::OnTrack),
            "at_risk" => Some(Self::AtRisk),
            "off_track" => Some(Self::OffTrack),
            _ => None,
        }
    }
}

impl fmt::Display for MilestoneHealth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What the event records, tagged by the member `event`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MilestoneContent {
    /// Initial or newly established target date for the milestone.
    TargetSet {
        target: NaiveDate,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Target date moved later than a prior date.
    TargetSlipped {
        from: NaiveDate,
        to: NaiveDate,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<String>,
    },
    /// Target date pulled earlier than a prior date.
    TargetPulledIn {
        from: NaiveDate,
        to: NaiveDate,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<String>,
    },
    /// Point-in-time health declaration for the milestone.
    HealthDeclared {
        health: MilestoneHealth,
        note: String,
    },
}

impl MilestoneContent {
    /// The value of the member `event`.
    pub const fn name(&self) -> &'static str {
        match self {
            MilestoneContent::TargetSet { .. } => "target_set",
            MilestoneContent::TargetSlipped { .. } => "target_slipped",
            MilestoneContent::TargetPulledIn { .. } => "target_pulled_in",
            MilestoneContent::HealthDeclared { .. } => "health_declared",
        }
    }
}

impl MilestoneEvent {
    /// What orders the events of a milestone: the time, then the id.
    pub fn place(&self) -> (DateTime<Utc>, MilestoneEventId) {
        (self.envelope.at, self.event_id)
    }
}

impl CanonRecord for MilestoneEvent {
    const KIND: RecordKind = RecordKind::MilestoneEvent;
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
            "schema": 1,
            "kind": "milestone_event",
            "at": "2026-12-29T10:00:00Z",
            "actor": {"agent_id": "ada"},
            "event_id": "01M9ZZN98KG7C8RR2WP9J5VPKB",
            "milestone_id": "m1-launch"
        });
        let members = content.as_object().unwrap().clone();
        event.as_object_mut().unwrap().extend(members);
        event
    }

    #[test]
    fn every_event_comes_back_as_it_was_written() {
        for content in [
            json!({"event": "target_set", "target": "2027-01-15"}),
            json!({"event": "target_set", "target": "2027-01-15", "reason": "initial plan"}),
            json!({"event": "target_slipped", "from": "2027-01-15", "to": "2027-01-22", "reason": "dependency delayed"}),
            json!({"event": "target_slipped", "from": "2027-01-15", "to": "2027-01-22", "reason": "dependency delayed", "decision": "#42"}),
            json!({"event": "target_pulled_in", "from": "2027-01-22", "to": "2027-01-10", "reason": "scope trimmed"}),
            json!({"event": "target_pulled_in", "from": "2027-01-22", "to": "2027-01-10", "reason": "scope trimmed", "decision": "#43"}),
            json!({"event": "health_declared", "health": "on_track", "note": "all items green"}),
            json!({"event": "health_declared", "health": "at_risk", "note": "review queue growing"}),
            json!({"event": "health_declared", "health": "off_track", "note": "blocked on schema freeze"}),
        ] {
            let written = event(&content);
            let read: MilestoneEvent = serde_json::from_value(written.clone())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(read.content.name(), content["event"].as_str().unwrap());
            assert_eq!(read.milestone_id, "m1-launch");
            assert_eq!(serde_json::to_value(&read).unwrap(), written);
        }
    }

    #[test]
    fn an_event_without_what_it_must_say_does_not_read() {
        for content in [
            json!({"event": "target_set"}),
            json!({"event": "target_set", "target": "next-week"}),
            json!({"event": "target_slipped", "from": "2027-01-15", "to": "2027-01-22"}),
            json!({"event": "target_slipped", "to": "2027-01-22", "reason": "late"}),
            json!({"event": "target_pulled_in", "from": "2027-01-22", "to": "2027-01-10"}),
            json!({"event": "target_pulled_in", "to": "2027-01-10", "reason": "early"}),
            json!({"event": "health_declared", "health": "on_track"}),
            json!({"event": "health_declared", "health": "unknown", "note": "bad"}),
            json!({"event": "health_declared", "note": "missing health"}),
            json!({"event": "done"}),
        ] {
            assert!(
                serde_json::from_value::<MilestoneEvent>(event(&content)).is_err(),
                "{content}"
            );
        }
    }

    #[test]
    fn milestone_health_parses_and_formats_all_variants() {
        for (health, wire) in [
            (MilestoneHealth::OnTrack, "on_track"),
            (MilestoneHealth::AtRisk, "at_risk"),
            (MilestoneHealth::OffTrack, "off_track"),
        ] {
            assert_eq!(health.as_str(), wire);
            assert_eq!(health.to_string(), wire);
            assert_eq!(MilestoneHealth::parse(wire), Some(health));
        }
        assert_eq!(MilestoneHealth::parse("green"), None);
    }
}
