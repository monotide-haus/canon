//! The divergence record: a disagreement on one scenario and how it stands.

#[cfg(doc)]
use super::Review;
use super::{ApprovalRelay, CheckPin, EvidencePin};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ProjectId, RoleId, ScenarioId, Sha, TotalOrder};
use crate::provenance::{EvidenceJudgmentKind, QuotedFrom};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A divergence's fold-relevant state (design D8). `Open`/`Resolved`
/// are the pre-s15 pair (still bare `"open"`/`"resolved"` on the wire —
/// unaffected by the two additive variants below); `StillDivergent` is
/// a re-review that found the divergence persists; `Deferred` postpones
/// review until `expiry` (honored by [`crate::fold::fold_to_current_state`]'s
/// `as_of` parameter). `ResolvedInvalid` deliberately does NOT exist
/// here — it is a fold-time-DERIVED [`crate::fold::FoldedState`]
/// output, never a persisted status (design D8/D9: the on-disk record
/// is never rewritten to reflect a stale binding).
///
/// `Accepted` (0.22) is a reviewer's disposition of a known gap: the
/// scenario's latest evidence is `divergent`, and the gap is tracked
/// elsewhere (`tracking`). It is bound to the evidence it saw
/// (`evidence`, the same pins a [`Review`] carries), so new evidence
/// ends it, and it lapses at `expiry` when one is set. The ship guard
/// and `canon gate check` read it ([`crate::fold`] only reports it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "Accepted carries provenance fields and keeps flat serde wire shape"
)]
pub enum DivergenceStatus {
    Open,
    Resolved,
    StillDivergent,
    Deferred {
        reason: String,
        expiry: DateTime<Utc>,
    },
    Accepted {
        reason: String,
        /// Where the gap is tracked: an issue URL or reference.
        tracking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expiry: Option<DateTime<Utc>>,
        /// Role whose divergent judgment this acceptance covers (0.58a F3). Absent on pre-0.58a acceptances
        /// (which cover every role's verification).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<RoleId>,
        /// Which judgment kind this acceptance covers (`verification` or `validation`, 0.58a F3).
        /// Absent on pre-0.58a acceptances (which cover `verification`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        judgment_kind: Option<EvidenceJudgmentKind>,
        /// The scenario's latest evidence at acceptance (0.23): verdict and
        /// checks per role, the pin a review carries.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checks: Option<Vec<CheckPin>>,
        /// The latest evidence record files at acceptance (0.22). Read
        /// only by `canon migrate`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        evidence: Vec<EvidencePin>,
        /// Set when an agent recorded the acceptance for a human (0.32).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<ApprovalRelay>,
        /// Human principal on whose behalf an agent relayed this acceptance (0.58a F2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_behalf_of: Option<String>,
        /// Source and verbatim quote for a relayed acceptance (0.58a F2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quoted_from: Option<QuotedFrom>,
    },
}

/// A tracked divergence (join-spine `scenario_id` row). `run_seq`/
/// `round` are the fold-ordering fields the design doc's Risk section
/// calls out for `Divergence`/`EvidenceRecord` — mirrors
/// `divergence-log.md`'s "serialized-integrator monotonic `run_seq`
/// (primary), `round` (tiebreak-only)" fold rule; the fold algorithm
/// itself lives in [`crate::fold`]. `project_id` is REQUIRED (design
/// D6, clean cutover) and, together with `scenario_id`, is the fold's
/// grouping key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Divergence {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub sha: Sha,
    pub status: DivergenceStatus,
    /// The SOLE primary fold-ordering key within a `(project_id,
    /// scenario_id)` group — `round` below is a tiebreak ONLY among
    /// equal `run_seq` values, never an independent ordering axis.
    pub run_seq: TotalOrder,
    pub round: u32,
    pub reviewer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The git tree id of the code the writing command saw (0.28 D7b):
    /// the working tree for the default `HEAD`, the commit's own code for
    /// an explicit rev; `.canon/`, spec roots and `code.exclude` are not
    /// part of it. Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Whether the working tree's code differed from `HEAD`'s when this was
    /// written (0.28 D7b). Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_dirty: Option<bool>,
}

/// Fields of a new [`Divergence`]; [`Divergence::new`] leaves the code-tree stamp unset.
#[derive(Debug, Clone)]
pub struct DivergenceFields {
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub sha: Sha,
    pub status: DivergenceStatus,
    pub run_seq: TotalOrder,
    pub round: u32,
    pub reviewer: String,
    pub detail: String,
}

impl Divergence {
    /// Record the code this divergence was recorded against (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    pub fn new(fields: DivergenceFields) -> Self {
        let DivergenceFields {
            envelope,
            project_id,
            scenario_id,
            sha,
            status,
            run_seq,
            round,
            reviewer,
            detail,
        } = fields;
        debug_assert_eq!(envelope.kind, RecordKind::Divergence);
        Self {
            envelope,
            project_id,
            scenario_id,
            sha,
            status,
            run_seq,
            round,
            reviewer,
            detail,
            code_tree: None,
            worktree_dirty: None,
        }
    }
}

impl CanonRecord for Divergence {
    const KIND: RecordKind = RecordKind::Divergence;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, project_id, round_trip_test};

    round_trip_test!(
        divergence_round_trips,
        Divergence::new(DivergenceFields {
            envelope: envelope(RecordKind::Divergence),
            project_id: project_id(),
            scenario_id: ScenarioId::parse("world.place-lock.01").unwrap(),
            sha: Sha::parse("8c81f9e13e9bda0a6a5ee29ba1b6b5137e7bf552").unwrap(),
            status: DivergenceStatus::Open,
            run_seq: TotalOrder::new(3),
            round: 8,
            reviewer: "reviewer".into(),
            detail: "detail".into()
        })
    );

    #[test]
    fn pre_s15_divergence_status_open_and_resolved_still_deserialize() {
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("open")).unwrap(),
            DivergenceStatus::Open
        );
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("resolved")).unwrap(),
            DivergenceStatus::Resolved
        );
    }

    #[test]
    fn divergence_status_still_divergent_and_deferred_round_trip() {
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("still_divergent"))
                .unwrap(),
            DivergenceStatus::StillDivergent
        );
        let deferred = DivergenceStatus::Deferred {
            reason: "needs re-review".into(),
            expiry: Utc::now(),
        };
        let json = serde_json::to_value(&deferred).unwrap();
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(json).unwrap(),
            deferred
        );
    }
}
