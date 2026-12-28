//! The scenario record: one behaviour read from a spec, with its steps and lane.

use super::{is_false, ProofLevel};
#[cfg(doc)]
use super::{EvidenceRecord, Subject};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{is_kebab_slug, ProjectId, ScenarioId, SpecDigest, SubjectId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Validate an optional scenario axis slug (`Scenario.lane`,
/// `Scenario.case`) at parse: SHAPE only — a kebab-case slug.
/// Vocabulary membership stays in the CLI layer, where the repository's
/// activated enum snapshot is available.
fn deserialize_axis_slug<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    let Some(s) = value else {
        return Ok(None);
    };
    if !is_kebab_slug(&s) {
        return Err(serde::de::Error::custom(format!(
            "scenario axis value {s:?} is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"
        )));
    }
    Ok(Some(s))
}

/// A scenario (join-spine `scenario_id` row: spec ↔ test ↔ ledger ↔
/// divergence). A ledger INDEX record (design D2) — `project_id` +
/// `scenario_id` are the composite identity (design D6: `project_id`
/// is REQUIRED, clean-cutover, no legacy `Option` branch); `title`/
/// `description` are a denormalized nicety kept for free. The GENERAL
/// index is `envelope + project_id + scenario_id + title + description +
/// source_digest` ONLY (s15 P3a/task 3.3) — rich facts (steps,
/// provenance, `covered_by`) stay in the S11-validated family
/// documents; `canon inventory sync` derives this index from the
/// `.feature` corpus ALONE, never a second source of truth for those
/// documents. `covered`/`surface_ref` are deliberately NOT core fields
/// (P1 shipped them, P3a removed them). Coverage stays `canon-gate`'s
/// own `uncovered-cell` authority. Any donor-inventory-derived
/// enrichment (for example a donor `covered_by` join) stays
/// plugin-extensible: a future s16 porting plugin owns it as a
/// foreign-namespace overlay record, never as a field that core
/// re-materializes here, because a plugin cannot safely own a field
/// that core clobbers on every sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Scenario {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// sha256-hex over the source `.feature` file's bytes (design D4) —
    /// the freshness signal `sync`'s logical-idempotence check compares
    /// against, NOT `ids::Sha` (a 40-hex git commit sha).
    pub source_digest: SpecDigest,
    /// sha256-hex over this one scenario's meaning (0.15 D1): its own
    /// block and tags plus the context it inherits — the Feature's tags,
    /// the Feature Background, and an enclosing Rule with its tags and
    /// Background — normalized so comments, blank lines and indentation
    /// do not count, and other scenarios never do
    /// (`canon_fmt::gherkin::scenario_digests` defines it exactly). A
    /// review pins this instead of the file-wide `source_digest`, so
    /// adding or editing a sibling scenario leaves the review current.
    /// Additive: records written before 0.15 lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_digest: Option<SpecDigest>,
    /// The optional classification axis for the scenario (s49), retained
    /// as a shape-validated kebab slug. Vocabulary membership is checked
    /// by `canon inventory sync` against the repository's activated
    /// `lane` enum; `Scenario::new` leaves it absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_axis_slug"
    )]
    pub lane: Option<String>,
    /// Which path of the behavior the scenario specifies — `happy`,
    /// `failure`, `edge` in the base vocabulary, from its `@case:<slug>`
    /// tag. Shape-validated here; membership is checked by `canon
    /// inventory sync` against the repository's activated `case` enum.
    /// `spec_coverage.require_cases` reads it to refuse a feature
    /// surface whose spec covers only its golden path. Additive and
    /// skipped when absent, so an untagged `Scenario` is byte-identical
    /// on the wire (its `at` is derivation time, so no schema bump).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_axis_slug"
    )]
    pub case: Option<String>,
    /// Where the scenario must be proven (0.56), from its `@proof:<level>` tag: `package`,
    /// `stack` or `live`. Absent means `package` ([`ProofLevel::DEFAULT`]). Additive and skipped
    /// when absent, so an untagged `Scenario` is byte-identical on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ProofLevel>,
    /// The raw value of a `@proof:<value>` tag outside `package|stack|live` (0.56), kept so the gate can
    /// refuse it (`proof_tag_invalid`) instead of reading the scenario as `package`. Absent when the tag
    /// is valid or missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_invalid: Option<String>,
    /// The durable [`Subject`] this scenario is specced against (s36,
    /// additive — `#[serde(default, skip_serializing_if =
    /// "Option::is_none")]`, so a pre-s36 `Scenario` is byte-identical
    /// on the wire), mapped from a `.feature` scenario's
    /// `@subject:<subject-id>` Gherkin tag by `canon inventory sync`
    /// (mirrors `Change.subject_ids`, which `subjects adopt` appends to). A
    /// plain `pub` field left `None` by [`Scenario::new`] and populated
    /// outside this crate; a malformed or absent tag simply leaves it
    /// `None` (fail-soft), never a hard parse error here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    /// `true` on the generation `canon inventory sync` appends when this
    /// scenario's id is no longer in any `.feature` file of its spec root
    /// (0.16): a tombstone. Every reader folds to the latest generation
    /// per `(project_id, scenario_id)` and treats a removed one as absent,
    /// so a deleted scenario stops being graded, counted or reviewable;
    /// re-adding the scenario appends a live generation that supersedes
    /// it. Additive and skipped when `false`, so every live record is
    /// byte-identical on the wire (its `at` is derivation time, so no
    /// schema bump).
    #[serde(default, skip_serializing_if = "is_false")]
    pub removed: bool,
    /// The scenario's steps in source order (0.30 `record-links`), as the
    /// `.feature` file reads them, read by `canon inventory sync` with the
    /// `gherkin` crate. A step inherited from a `Background:` comes first and
    /// says which one ([`ScenarioStep::inherited`]). Part of the index's
    /// "unchanged" check, so a record written before 0.30 (no `steps`) is
    /// rewritten by the next sync. Additive and skipped when empty; the
    /// scenario digest never covers it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ScenarioStep>,
    /// What a test of the scenario runs (0.68): the steps of the inherited Backgrounds and of the scenario, with their
    /// tables, doc strings and `Examples:`, and no title, description or tag (`canon_fmt::gherkin::FeatureDigests::steps`
    /// defines it exactly). Evidence records it ([`EvidenceRecord::steps_digest`]). Part of the index's "unchanged" check,
    /// so a record written before 0.68 is rewritten by the next sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps_digest: Option<SpecDigest>,
}

/// One step of a [`Scenario`] (0.30 `record-links`): the keyword as written
/// (`Given`, `When`, `Then`, `And`, `But`, or `*`) and the sentence after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioStep {
    pub keyword: String,
    pub text: String,
    /// Where an inherited step comes from; absent on the scenario's own steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited: Option<StepOrigin>,
}

/// The block a [`ScenarioStep`] was inherited from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepOrigin {
    /// The Feature's `Background:`.
    Background,
    /// The enclosing `Rule:`'s `Background:`.
    Rule,
}

impl Scenario {
    pub fn new(
        envelope: Envelope,
        project_id: ProjectId,
        scenario_id: ScenarioId,
        title: impl Into<String>,
        description: impl Into<String>,
        source_digest: SpecDigest,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Scenario);
        Self {
            envelope,
            project_id,
            scenario_id,
            title: title.into(),
            description: description.into(),
            source_digest,
            scenario_digest: None,
            lane: None,
            case: None,
            proof: None,
            proof_invalid: None,
            subject_id: None,
            removed: false,
            steps: Vec::new(),
            steps_digest: None,
        }
    }
}

impl CanonRecord for Scenario {
    const KIND: RecordKind = RecordKind::Scenario;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, project_id, round_trip_test};
    use chrono::Utc;

    round_trip_test!(
        scenario_round_trips,
        Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        )
    );

    round_trip_test!(scenario_with_lane_round_trips, {
        let mut s = Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        s.lane = Some("behavior".to_string());
        s
    });

    round_trip_test!(scenario_with_subject_id_round_trips, {
        let mut s = Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        s.subject_id = Some(SubjectId::parse("subject-domain-loop").unwrap());
        s
    });

    /// A pre-s36 `Scenario` (no `subject_id` key at all) still
    /// deserializes to `subject_id: None` and never reserializes a
    /// spurious `"subject_id": null` — the additive-field bar, mirroring
    /// `Change.subject_ids`.
    #[test]
    fn scenario_without_subject_id_key_deserializes_none_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "scenario",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "project_id": "root",
            "scenario_id": "world.firstbuy-hotdeal.26",
            "title": "hotdeal",
            "source_digest": SpecDigest::of(b"fixture .feature bytes").to_string(),
        });
        let scenario: Scenario = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(scenario.subject_id, None);
        assert_eq!(scenario.lane, None);
        assert_eq!(serde_json::to_value(&scenario).unwrap(), json);
    }

    #[test]
    fn scenario_with_malformed_lane_is_rejected_on_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "scenario",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "project_id": "root",
            "scenario_id": "world.firstbuy-hotdeal.26",
            "title": "hotdeal",
            "source_digest": SpecDigest::of(b"fixture .feature bytes").to_string(),
            "lane": "Not-a-lane",
        });
        serde_json::from_value::<Scenario>(json).unwrap_err();
    }
}
