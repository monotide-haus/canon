//! The run record: one dispatched execution, its context snapshots and lineage.

#[cfg(doc)]
use super::{EvidenceRecord, Task};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{RunId, SessionId, TaskId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A run's lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Aborted,
}

/// A full content SNAPSHOT of one retrieved strategy (S8 design D2),
/// never a live pointer: `strategy_id` names its source
/// `canon-learn::StrategyItem` for provenance only — `title`/`content`
/// are copied by value at the moment they were shown to an agent, so a
/// later edit or demotion of the source strategy can never retroactively
/// change what a [`Run`]'s [`Run::injected_guidance`] already recorded
/// (the "replay reproduces byte-identical run inputs" guarantee this
/// type exists to make possible). Deliberately NOT a `CanonRecord`
/// itself — it only ever lives nested inside [`Run::injected_guidance`],
/// mirroring how [`crate::envelope::Actor`] composes into [`Envelope`]
/// without being one of the twelve closed record kinds itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyRef {
    pub strategy_id: String,
    pub title: String,
    pub content: String,
}

impl StrategyRef {
    pub fn new(
        strategy_id: impl Into<String>,
        title: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            strategy_id: strategy_id.into(),
            title: title.into(),
            content: content.into(),
        }
    }
}

/// A snapshot of the skill that contributed to a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkillSnapshot {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// A snapshot of the context used to derive a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ContextSnapshot {
    pub digest: String,
    pub capability_version: u32,
    /// Content-addressed full ContextPack manifest. The digest-only
    /// capability surface above remains for backwards compatibility; this
    /// optional identity points replay to the immutable selected-input
    /// snapshot when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
}

/// A snapshot of the policy used to derive a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PolicySnapshot {
    pub digest: String,
}

/// Additive provenance metadata captured for a [`Run`]. Every nested
/// snapshot is copied by value so replay can identify the exact provider,
/// model, skill, context, and policy inputs used for dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RunLineage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<SkillSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<PolicySnapshot>,
}

/// A run (join-spine `run_id` row: run ↔ events ↔ manifest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub run_id: RunId,
    /// The run that DISPATCHED this run — a subagent run's parent,
    /// `None` for a root run. canon's ONLY representation of agent
    /// execution topology: without it a session's runs are a flat bag
    /// and a dispatch tree (main agent -> N subagents -> their own
    /// subagents) is unrecoverable after ingest, which is exactly what
    /// the plan-vs-actual graph diff needs to compare a declared
    /// [`Task::depends_on`] plan against what actually ran.
    ///
    /// A pointer along the SAME join-spine `run_id` key this record is
    /// already keyed by — deliberately not a new join key, so
    /// `run <-> events <-> manifest` stays the one run-scoped spine.
    /// `#[serde(default, skip_serializing_if = "Option::is_none")]`
    /// carries the same backward/forward-compat discipline
    /// [`Run::injected_guidance`] establishes: a pre-existing manifest
    /// with no `parent_run_id` key deserializes to `None`, AND a root
    /// run reserializes WITHOUT the key at all — so adding execution
    /// lineage never perturbs the on-disk shape of the (still
    /// overwhelmingly common) single-agent, no-parent case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<RunId>,
    /// Provider/model and input snapshots captured at dispatch time.
    /// Like the other additive run metadata, absent lineage is omitted
    /// from serialization so pre-lineage run bytes remain unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<RunLineage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    /// Strategy guidance injected at dispatch time (S8 design D2), a
    /// verbatim snapshot of what `retrieve_guidance` returned then —
    /// see [`StrategyRef`]. `#[serde(default, skip_serializing_if =
    /// "Vec::is_empty")]` is load-bearing, the same backward/forward-
    /// compat discipline `canon_learn::StrategyItem::demotion` already
    /// establishes: a pre-S8 manifest with no `injected_guidance` key
    /// deserializes to an empty `Vec`, AND a `Run` with empty guidance
    /// reserializes WITHOUT the key at all — an S8 build never
    /// perturbs an S7-era manifest's on-disk shape for the (still
    /// overwhelmingly common) no-guidance case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub injected_guidance: Vec<StrategyRef>,
}

impl Run {
    /// Constructs a ROOT run: `parent_run_id` starts `None` (and
    /// `injected_guidance` empty), mirroring the same
    /// "additive field no early caller needs to set" precedent
    /// [`EvidenceRecord::new`] cites. Use [`Run::with_parent_run_id`]
    /// to make it a dispatched child.
    pub fn new(
        envelope: Envelope,
        run_id: RunId,
        session_id: Option<SessionId>,
        task_id: Option<TaskId>,
        status: RunStatus,
        started_at: DateTime<Utc>,
        ended_at: Option<DateTime<Utc>>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Run);
        Self {
            envelope,
            run_id,
            parent_run_id: None,
            lineage: None,
            session_id,
            task_id,
            status,
            started_at,
            ended_at,
            injected_guidance: Vec::new(),
        }
    }

    /// Records S8's retrieved guidance into this run's manifest (design
    /// decision 2) — meant to be called exactly ONCE, at dispatch time,
    /// mirroring the donor tuning project's sweep-manifest injected-guidance write.
    /// Never merges with any prior value; a second call simply replaces
    /// it, since a `Run` is only ever dispatched once (S1's own
    /// `RunStatus` lifecycle has no "re-dispatch" transition).
    pub fn with_injected_guidance(mut self, injected_guidance: Vec<StrategyRef>) -> Self {
        self.injected_guidance = injected_guidance;
        self
    }

    /// Records the run that DISPATCHED this one — see
    /// [`Run::parent_run_id`]. Meant to be called exactly ONCE, at the
    /// moment the dispatch edge is known (dispatch time for a live run,
    /// normalization time for an ingested transcript), for the same
    /// reason [`Run::with_injected_guidance`] is: a `Run` is only ever
    /// dispatched once, so a second call simply replaces the value
    /// rather than merging.
    pub fn with_parent_run_id(mut self, parent_run_id: RunId) -> Self {
        self.parent_run_id = Some(parent_run_id);
        self
    }

    /// Records the provider/model and input snapshots used to derive this
    /// run. A second call replaces the snapshot, matching the other
    /// dispatch-time `Run` builders.
    pub fn with_lineage(mut self, lineage: RunLineage) -> Self {
        self.lineage = Some(lineage);
        self
    }
}

impl CanonRecord for Run {
    const KIND: RecordKind = RecordKind::Run;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(
        run_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
    );

    round_trip_test!(
        run_with_injected_guidance_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_injected_guidance(vec![
            StrategyRef::new("01ARZ3NDEKTSV4RRFFQ69G5FAV", "title", "content"),
            StrategyRef::new("01ARZ3NDEKTSV4RRFFQ69G5FAW", "title2", "content2"),
        ])
    );

    round_trip_test!(
        run_with_parent_run_id_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_parent_run_id(RunId::new())
    );

    round_trip_test!(
        run_with_lineage_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_lineage(RunLineage {
            provider: Some("omp".into()),
            model: Some("gpt-6.1-sol".into()),
            skill: Some(SkillSnapshot {
                id: "canon-subject".into(),
                digest: Some("sha256:skill".into()),
            }),
            context: Some(ContextSnapshot {
                digest: "sha256:context".into(),
                capability_version: 3,
                pack_id: None,
            }),
            policy: Some(PolicySnapshot {
                digest: "sha256:policy".into(),
            }),
        },)
    );

    /// S7-era `Run`/manifest JSON — the exact shape `Run::new` produced
    /// before this change added `injected_guidance` — has no
    /// `injected_guidance` key at all. Backward compat: it must still
    /// deserialize (to an empty `Vec`). Forward stability: a `Run` with
    /// empty guidance must reserialize to the IDENTICAL shape, never
    /// introducing a spurious `"injected_guidance": []` — so an S8
    /// build never perturbs an existing, still-overwhelmingly-common
    /// no-guidance manifest on disk.
    #[test]
    fn run_without_injected_guidance_key_deserializes_empty_and_reserializes_without_the_key() {
        // Round DateTime<Utc> values through serde's own encoding
        // (chrono's serde feature emits `Z`, not `to_rfc3339`'s
        // `+00:00`) so the hand-built JSON matches exactly what `Run`
        // itself serializes to — otherwise the byte-stability
        // assertion below would fail on timestamp formatting alone,
        // not on the `injected_guidance` key it's meant to test.
        let at = serde_json::to_value(Utc::now()).unwrap();
        let started_at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s8_json = serde_json::json!({
            "schema": 1,
            "kind": "run",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "run_id": RunId::new().to_string(),
            "status": "succeeded",
            "started_at": started_at,
        });

        let run: Run = serde_json::from_value(pre_s8_json.clone())
            .expect("a pre-S8 manifest with no injected_guidance key must still deserialize");
        assert!(run.injected_guidance.is_empty());
        assert!(run.lineage.is_none());

        let reserialized = serde_json::to_value(&run).unwrap();
        assert_eq!(
            reserialized, pre_s8_json,
            "empty injected_guidance must not introduce a spurious key on reserialize"
        );
    }

    /// s37-execution-graph-topology, the additive-field bar
    /// `injected_guidance` above already sets, applied to
    /// `parent_run_id`: a pre-s37 run record (no `parent_run_id` key)
    /// deserializes to `None`, and a ROOT run reserializes WITHOUT the
    /// key — never a spurious `"parent_run_id": null`. Load-bearing
    /// beyond cosmetics: canon's write-time idempotence keys on a
    /// content digest over these bytes, so an extra key would silently
    /// re-digest every already-persisted run in the corpus.
    #[test]
    fn run_without_parent_run_id_key_deserializes_none_and_reserializes_without_the_key() {
        // Same serde-encoded timestamp discipline the
        // injected_guidance test above explains.
        let at = serde_json::to_value(Utc::now()).unwrap();
        let started_at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s37_json = serde_json::json!({
            "schema": 1,
            "kind": "run",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "run_id": RunId::new().to_string(),
            "status": "succeeded",
            "started_at": started_at,
        });

        let run: Run = serde_json::from_value(pre_s37_json.clone())
            .expect("a pre-s37 run record with no parent_run_id key must still deserialize");
        assert_eq!(run.parent_run_id, None);

        let reserialized = serde_json::to_value(&run).unwrap();
        assert_eq!(
            reserialized, pre_s37_json,
            "a root run must not introduce a spurious parent_run_id key on reserialize"
        );
    }

    /// s37-execution-graph-topology: `with_parent_run_id` sets the
    /// dispatch edge without disturbing anything else, and — like
    /// `with_injected_guidance` — replaces rather than merges on a
    /// second call, since a run is only ever dispatched once.
    #[test]
    fn with_parent_run_id_replaces_rather_than_accumulating() {
        let first_parent = RunId::new();
        let second_parent = RunId::new();
        let run = Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            None,
        )
        .with_parent_run_id(first_parent)
        .with_parent_run_id(second_parent);

        assert_eq!(run.parent_run_id, Some(second_parent));
        assert!(
            run.injected_guidance.is_empty(),
            "setting a parent must not perturb any other field"
        );
    }
}
