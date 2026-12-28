//! The trajectory record: what one run did, by digest.

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{PrNumber, RunId, SessionId, Sha, TaskId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A reward-eligible trajectory (join-spine rows: `sha`/`pr` — reward
/// signals ↔ trajectory; `run_id` — run ↔ trajectory; `task_id` via `run_id` — task ↔ evidence ↔ trajectory).
/// `reward` is a bare numeric signal here; S7 (`reward-statistical-
/// promotion`) owns how it is computed and aggregated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trajectory {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub run_id: RunId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<PrNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward: Option<f64>,
}

impl Trajectory {
    pub fn new(
        envelope: Envelope,
        run_id: RunId,
        task_id: Option<TaskId>,
        session_id: Option<SessionId>,
        sha: Option<Sha>,
        pr: Option<PrNumber>,
        reward: Option<f64>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Trajectory);
        Self {
            envelope,
            run_id,
            task_id,
            session_id,
            sha,
            pr,
            reward,
        }
    }
}

impl CanonRecord for Trajectory {
    const KIND: RecordKind = RecordKind::Trajectory;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(
        trajectory_round_trips,
        Trajectory::new(
            envelope(RecordKind::Trajectory),
            RunId::new(),
            None,
            None,
            None,
            Some(PrNumber::parse(42).unwrap()),
            Some(0.5)
        )
    );
}
