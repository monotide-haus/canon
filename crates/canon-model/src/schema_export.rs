//! Versioned JSON-schema export (S1 spec `canon-model-schema`, task
//! group 3; extended by S11's artifact-family schema registry, task
//! 1.1): one `.schema.json` per record kind, generated from the same
//! Rust type definitions used for serialization — no separate/manual
//! schema-authoring file to fall out of sync.

use schemars::schema_for;

use crate::directive_event::DirectiveEvent;
use crate::envelope::RecordKind;
use crate::family::FamilyKind;
use crate::family::divergence::DivergenceEvent;
use crate::family::feature::FeatureProvenance;
use crate::family::inventory::{InventoryFile, InventoryLock};
use crate::family::ledger::{LedgerKind, LedgerReviewRecord, LedgerRunRecord};
use crate::family::policy::PolicyFile;
use crate::item_event::ItemEvent;
use crate::milestone_event::MilestoneEvent;
use crate::records::{
    Change, ChangeState, CiRunRecord, Divergence, EvidenceRecord, Finding, FindingSettlement,
    PreservationEvent, Review, Run, Scenario, ScenarioState, StrategyItem, Subject, Task,
    Trajectory, WorkflowEvent,
};
use crate::work_event::WorkEvent;

/// Build one record kind's JSON Schema without generating the other fourteen (startup cost).
pub fn record_schema(kind: RecordKind) -> schemars::Schema {
    match kind {
        RecordKind::Change => schema_for!(Change),
        RecordKind::Task => schema_for!(Task),
        RecordKind::Scenario => schema_for!(Scenario),
        RecordKind::Run => schema_for!(Run),
        RecordKind::WorkEvent => schema_for!(WorkEvent),
        RecordKind::Review => schema_for!(Review),
        RecordKind::Divergence => schema_for!(Divergence),
        RecordKind::Trajectory => schema_for!(Trajectory),
        RecordKind::StrategyItem => schema_for!(StrategyItem),
        RecordKind::Evidence => schema_for!(EvidenceRecord),
        RecordKind::Subject => schema_for!(Subject),
        RecordKind::Finding => schema_for!(Finding),
        RecordKind::ChangeState => schema_for!(ChangeState),
        RecordKind::WorkflowEvent => schema_for!(WorkflowEvent),
        RecordKind::PreservationEvent => schema_for!(PreservationEvent),
        RecordKind::ScenarioState => schema_for!(ScenarioState),
        RecordKind::FindingSettlement => schema_for!(FindingSettlement),
        RecordKind::ItemEvent => schema_for!(ItemEvent),
        RecordKind::DirectiveEvent => schema_for!(DirectiveEvent),
        RecordKind::CiRun => schema_for!(CiRunRecord),
        RecordKind::MilestoneEvent => schema_for!(MilestoneEvent),
    }
}

/// One `(kind, schema)` pair per one of the closed record kinds
/// (`RecordKind::ALL`'s own order). Every schema is produced by
/// `schemars::schema_for!` directly against that kind's Rust type — a
/// field added to the type changes only that kind's output (spec
/// scenario "A field addition is reflected without a second
/// registration site").
pub fn record_schemas() -> Vec<(RecordKind, schemars::Schema)> {
    RecordKind::ALL
        .into_iter()
        .map(|kind| (kind, record_schema(kind)))
        .collect()
}

/// One `(kind, schema)` pair per one of the eleven [`FamilyKind`]
/// entries (S11 task 1.1) — the artifact-family registry ALONGSIDE
/// `record_schemas()`'s closed twelve, never merged into it (see
/// `crate::family`'s module doc for why). Ledger's `run`/`drill` share
/// [`LedgerRunRecord`]'s Rust type; `review`/`clear`/`code-review`/
/// `design-review` share [`LedgerReviewRecord`]'s; `divergence` exports
/// the `type`-tagged [`DivergenceEvent`] enum (one schema covers all
/// three event shapes, matching how they actually coexist one-JSONL-
/// line-at-a-time); `feature` exports [`FeatureProvenance`] (the
/// comment payload, not a whole-file schema — `.feature` files are not
/// JSON).
pub fn family_schemas() -> Vec<(FamilyKind, schemars::Schema)> {
    vec![
        (
            FamilyKind::Ledger(LedgerKind::Run),
            schema_for!(LedgerRunRecord),
        ),
        (
            FamilyKind::Ledger(LedgerKind::Drill),
            schema_for!(LedgerRunRecord),
        ),
        (
            FamilyKind::Ledger(LedgerKind::Review),
            schema_for!(LedgerReviewRecord),
        ),
        (
            FamilyKind::Ledger(LedgerKind::Clear),
            schema_for!(LedgerReviewRecord),
        ),
        (
            FamilyKind::Ledger(LedgerKind::CodeReview),
            schema_for!(LedgerReviewRecord),
        ),
        (
            FamilyKind::Ledger(LedgerKind::DesignReview),
            schema_for!(LedgerReviewRecord),
        ),
        (FamilyKind::Divergence, schema_for!(DivergenceEvent)),
        (FamilyKind::Feature, schema_for!(FeatureProvenance)),
        (FamilyKind::Inventory, schema_for!(InventoryFile)),
        (FamilyKind::InventoryLock, schema_for!(InventoryLock)),
        (FamilyKind::Policy, schema_for!(PolicyFile)),
    ]
}

/// `record_schemas()`, pretty-printed with a trailing newline (stable,
/// diff-friendly), keyed by the output filename
/// (`schemas/<kind>.schema.json`) the generator writes/checks.
pub fn pretty_schemas() -> Vec<(String, String)> {
    record_schemas()
        .into_iter()
        .map(|(kind, schema)| {
            let filename = format!("{}.schema.json", kind.as_str());
            let mut text =
                serde_json::to_string_pretty(&schema).expect("Schema serializes to JSON");
            text.push('\n');
            (filename, text)
        })
        .collect()
}

/// `family_schemas()`, pretty-printed the same way, keyed by
/// `schemas/family-<kind>.schema.json` — the `family-` prefix keeps the
/// two registries' filenames from colliding (`family-run` next to
/// `run`, since `RecordKind::Run` and `FamilyKind::Ledger(LedgerKind::Run)`
/// both happen to name "run") in the SAME `schemas/` directory, so
/// `gen::check`'s single-directory drift scan covers both without a
/// second directory to keep in sync.
pub fn pretty_family_schemas() -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    family_schemas()
        .into_iter()
        .filter(|(kind, _)| seen.insert(kind.as_str()))
        .map(|(kind, schema)| {
            let filename = format!("family-{}.schema.json", kind.as_str());
            let mut text =
                serde_json::to_string_pretty(&schema).expect("Schema serializes to JSON");
            text.push('\n');
            (filename, text)
        })
        .collect()
}

/// The committed schemas of the files canon users write or commit ([`crate::files`], 0.57, #237), as
/// `(file name, schema)`: one per document, since a validator checks one document against one root schema. Each
/// carries its `$id` under [`crate::files::SCHEMA_ID_BASE`]; the brief's also carries the section set the template
/// defines (`x-canon-sections`), which is markdown and so no part of the JSON the schema validates.
pub const FILE_SCHEMA_NAMES: &[&str] = &[
    "brief.schema.json",
    "canon-yaml.schema.json",
    "policy-yaml.schema.json",
    "policy-approval.schema.json",
    "approval-relay.schema.json",
    "allowed-signers.schema.json",
    "workflow.schema.json",
    "scale.schema.json",
];

/// Build one published file schema by filename without generating the others (startup cost).
pub fn file_schema(name: &str) -> Option<schemars::Schema> {
    use crate::files::{allowed_signers, approval, brief, canon_yaml, policy_yaml, workflow};
    let mut schema = match name {
        "brief.schema.json" => {
            let mut frontmatter = schema_for!(brief::BriefFrontmatter);
            frontmatter.insert("x-canon-sections".to_string(), brief::sections_annotation());
            frontmatter
        }
        "canon-yaml.schema.json" => schema_for!(canon_yaml::CanonYaml),
        "policy-yaml.schema.json" => schema_for!(policy_yaml::PolicyYaml),
        "policy-approval.schema.json" => schema_for!(approval::PolicyApproval),
        "approval-relay.schema.json" => {
            let mut relay = schema_for!(Vec<approval::ApprovalRelayEntry>);
            relay.insert(
                "title".to_string(),
                "canon approval relay (.canon/changes/<slug>/approval-relay.json)".into(),
            );
            relay
        }
        "allowed-signers.schema.json" => {
            let mut signers = schema_for!(Vec<allowed_signers::AllowedSignerEntry>);
            signers.insert(
                "title".to_string(),
                "canon Ed25519 allowed signers (approval.allowed_signers)".into(),
            );
            signers
        }
        "workflow.schema.json" => schema_for!(workflow::WorkflowFile),
        "scale.schema.json" => schema_for!(workflow::ScaleFile),
        _ => return None,
    };
    schema.insert(
        "$id".to_string(),
        format!("{}{name}", crate::files::SCHEMA_ID_BASE).into(),
    );
    Some(schema)
}

pub fn file_schemas() -> Vec<(&'static str, schemars::Schema)> {
    FILE_SCHEMA_NAMES
        .iter()
        .map(|&name| {
            (
                name,
                file_schema(name).expect("every FILE_SCHEMA_NAMES entry builds a schema"),
            )
        })
        .collect()
}

/// [`file_schemas`], pretty-printed with a trailing newline, keyed by file name.
pub fn pretty_file_schemas() -> Vec<(String, String)> {
    file_schemas()
        .into_iter()
        .map(|(name, schema)| {
            let mut text =
                serde_json::to_string_pretty(&schema).expect("Schema serializes to JSON");
            text.push('\n');
            (name.to_string(), text)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tier.retired.12 (F5, failure path): one schema per record kind, so a leftover `session` schema fails this registry test.
    #[test]
    fn tier_retired_12_emits_exactly_one_schema_per_record_kind() {
        let schemas = record_schemas();
        assert_eq!(schemas.len(), 21);
        let mut seen = std::collections::HashSet::new();
        for (kind, _) in &schemas {
            assert!(seen.insert(*kind), "{kind:?} emitted twice");
        }
        for kind in RecordKind::ALL {
            assert!(seen.contains(&kind), "{kind:?} missing a schema");
        }
    }

    #[test]
    fn every_schema_declares_the_envelope_fields() {
        for (kind, schema) in record_schemas() {
            let value = serde_json::to_value(&schema).unwrap();
            let properties = value
                .pointer("/properties")
                .unwrap_or_else(|| panic!("{kind:?} schema has no properties"));
            for field in ["schema", "kind", "at", "actor"] {
                assert!(
                    properties.get(field).is_some(),
                    "{kind:?} schema missing envelope field `{field}`"
                );
            }
        }
    }

    /// format.files.01 (F1): the eight file schemas, one per document, each JSON Schema 2020-12 with its permanent `$id`.
    #[test]
    fn format_files_01_every_file_schema_carries_its_id() {
        let schemas = file_schemas();
        let names: Vec<&str> = schemas.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            [
                "brief.schema.json",
                "canon-yaml.schema.json",
                "policy-yaml.schema.json",
                "policy-approval.schema.json",
                "approval-relay.schema.json",
                "allowed-signers.schema.json",
                "workflow.schema.json",
                "scale.schema.json"
            ]
        );
        for (name, schema) in schemas {
            let value = serde_json::to_value(&schema).unwrap();
            assert_eq!(
                value["$schema"],
                "https://json-schema.org/draft/2020-12/schema"
            );
            assert_eq!(
                value["$id"],
                format!("https://github.com/monotide-haus/canon/crates/canon-model/schemas/{name}")
            );
        }
    }

    /// format.files.02 (F1, failure path): the policy schema's top-level keys are the gate's known keys, and the brief schema carries
    /// the section set of the brief tables.
    #[test]
    fn format_files_02_policy_keys_and_brief_sections_come_from_one_source() {
        use crate::files::brief::{CHORE_SECTIONS, FEATURE_SECTIONS, FIX_SECTIONS};
        use crate::files::policy_yaml::KNOWN_TOP_LEVEL_KEYS;
        let schemas: std::collections::HashMap<_, _> = file_schemas()
            .into_iter()
            .map(|(name, schema)| (name, serde_json::to_value(&schema).unwrap()))
            .collect();
        let policy = &schemas["policy-yaml.schema.json"];
        let mut keys: Vec<&str> = policy["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, KNOWN_TOP_LEVEL_KEYS);
        assert_eq!(policy["additionalProperties"], false);
        let sections = &schemas["brief.schema.json"]["x-canon-sections"];
        let headings = |defs: &[crate::files::brief::SectionDef]| {
            defs.iter().map(|def| def.heading).collect::<Vec<_>>()
        };
        assert_eq!(
            sections["feature"],
            serde_json::json!(headings(&FEATURE_SECTIONS))
        );
        assert_eq!(
            sections["chore"],
            serde_json::json!(headings(&CHORE_SECTIONS))
        );
        assert_eq!(sections["fix"], serde_json::json!(headings(&FIX_SECTIONS)));
        assert_eq!(sections["optional"], serde_json::json!(["Materials"]));
    }
}
