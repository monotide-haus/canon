//! The scenario state record: the decision taken on a scenario.

use super::ApprovalRelay;
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ProjectId, ScenarioId};
use crate::provenance::QuotedFrom;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Terminal human lifecycle decision for a scenario (`retired` or `superseded`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioDecision {
    Retired,
    Superseded,
}

impl ScenarioDecision {
    /// Every scenario lifecycle state, in the order `canon query --status` lists them.
    pub const ALL: [ScenarioDecision; 2] =
        [ScenarioDecision::Retired, ScenarioDecision::Superseded];

    /// The wire spelling (`retired`, `superseded`).
    pub const fn as_str(self) -> &'static str {
        match self {
            ScenarioDecision::Retired => "retired",
            ScenarioDecision::Superseded => "superseded",
        }
    }

    /// The state spelled `s`, `None` for any other text.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }
}

/// Sixteenth closed record kind (`scenario_state`, generation 1): committed human decision
/// retiring or superseding a scenario so append-only evidence stays out of dangling references
/// while preserving lineage to replacement scenarios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioState {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub state: ScenarioDecision,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub approver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Human principal on whose behalf an agent relayed this decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// Source and verbatim quote for a relayed decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// Validated replacement scenario ids: non-empty iff `state == Superseded`, empty iff `state == Retired`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub superseded_by: Vec<ScenarioId>,
    /// Content digest (`sha256:...`) of the prior `scenario_state` record this append-only amendment corrects (0.83).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrects_digest: Option<String>,
    /// Why this append-only amendment was recorded (e.g. correcting misattributed approver metadata) (0.83).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction_reason: Option<String>,
}

impl ScenarioState {
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit fields of a ScenarioState lifecycle record"
    )]
    pub fn new(
        envelope: Envelope,
        project_id: ProjectId,
        scenario_id: ScenarioId,
        state: ScenarioDecision,
        reason: impl Into<String>,
        refs: Vec<String>,
        approver: impl Into<String>,
        superseded_by: Vec<ScenarioId>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::ScenarioState);
        Self {
            envelope,
            project_id,
            scenario_id,
            state,
            reason: reason.into(),
            refs,
            approver: approver.into(),
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            superseded_by,
            corrects_digest: None,
            correction_reason: None,
        }
    }
}

impl CanonRecord for ScenarioState {
    const KIND: RecordKind = RecordKind::ScenarioState;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}
