//! Generated kind registry (`schemas/kinds.json`) and bidirectional JSON Schema
//! structural stability checker (0.58a F4).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::envelope::RecordKind;
use crate::schema_export::pretty_schemas;

/// Five lifecycle states a registered kind can hold (F4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KindStabilityState {
    Draft,
    Candidate,
    Stable,
    Deprecated,
    Withdrawn,
}

/// Repository and relative path of a kind's committed JSON Schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KindSchemaRef {
    pub repo: String,
    pub path: String,
}

/// One entry in `crates/canon-model/schemas/kinds.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KindRegistryEntry {
    pub id: String,
    pub name: String,
    pub state: KindStabilityState,
    pub tier: String,
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<KindSchemaRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
}

/// Dublin Core metadata term mapping for external archival tools (F1/F4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DublinCoreMapping {
    pub actor: String,
    pub at: String,
    pub quoted_from: String,
}

/// PREMIS 3.0 event-type vocabulary mapping for `preservation_event` (0.58b F6/F7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PremisEventMapping {
    pub vocabulary: String,
    pub policy_assignment: String,
    pub digital_signature_validation: String,
    pub migration: String,
    pub fixity_check: String,
}

/// Root document written to `crates/canon-model/schemas/kinds.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KindRegistry {
    pub dublin_core: DublinCoreMapping,
    pub premis: PremisEventMapping,
    pub kinds: Vec<KindRegistryEntry>,
}

/// Recorded decision reference for every incompatible 0.58a schema change (F4).
pub const DECISION_058A: &str = "pr:262";
/// Recorded decision reference for every incompatible 0.58b schema change (0.58b F7).
pub const DECISION_058B: &str = "pr:301";
/// Recorded decision reference for 0.58 scenario lifecycle (`scenario_state` candidate kind).
pub const DECISION_058_SCENARIO_LIFECYCLE: &str = "pr:307";
/// Recorded decision reference for 0.62 finding settlement (`finding_settlement` candidate kind).
pub const DECISION_062_FINDING_SETTLEMENT: &str = "issue:330";

const REPO_NAME: &str = "monotide-haus/canon";

fn display_name(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::Change => "Change",
        RecordKind::Task => "Task",
        RecordKind::Scenario => "Scenario",
        RecordKind::Run => "Run",
        RecordKind::Handoff => "Handoff",
        RecordKind::Review => "Review",
        RecordKind::Divergence => "Divergence",
        RecordKind::Trajectory => "Trajectory",
        RecordKind::StrategyItem => "StrategyItem",
        RecordKind::Evidence => "Evidence",
        RecordKind::Subject => "Subject",
        RecordKind::Finding => "Finding",
        RecordKind::ChangeState => "ChangeState",
        RecordKind::WorkflowEvent => "WorkflowEvent",
        RecordKind::PreservationEvent => "PreservationEvent",
        RecordKind::ScenarioState => "ScenarioState",
        RecordKind::FindingSettlement => "FindingSettlement",
    }
}

/// Lifecycle stability state for each closed kind (0.58b F6/F7: `preservation_event` enters as `candidate`).
pub const fn kind_state(kind: RecordKind) -> KindStabilityState {
    match kind {
        RecordKind::PreservationEvent
        | RecordKind::ScenarioState
        | RecordKind::FindingSettlement => KindStabilityState::Candidate,
        _ => KindStabilityState::Stable,
    }
}

/// Decision reference behind each closed kind's last incompatible change.
pub const fn kind_decision(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::ChangeState
        | RecordKind::Evidence
        | RecordKind::StrategyItem
        | RecordKind::PreservationEvent => DECISION_058B,
        RecordKind::ScenarioState => DECISION_058_SCENARIO_LIFECYCLE,
        RecordKind::FindingSettlement => DECISION_062_FINDING_SETTLEMENT,
        _ => DECISION_058A,
    }
}
/// Build the current [`KindRegistry`] directly from [`RecordKind::ALL`] and
/// the generated pretty-printed schemas.
pub fn build_registry() -> KindRegistry {
    let schemas: BTreeMap<String, String> = pretty_schemas().into_iter().collect();
    let mut kinds: Vec<KindRegistryEntry> = RecordKind::ALL
        .into_iter()
        .map(|kind| {
            let id = kind.as_str().to_string();
            let filename = format!("{id}.schema.json");
            let schema_text = schemas
                .get(&filename)
                .expect("every RecordKind produces a schema");
            let digest = format!("sha256:{:x}", Sha256::digest(schema_text.as_bytes()));
            KindRegistryEntry {
                id,
                name: display_name(kind).to_string(),
                state: kind_state(kind),
                tier: "canonical".to_string(),
                owner: "canon".to_string(),
                schema: Some(KindSchemaRef {
                    repo: REPO_NAME.to_string(),
                    path: format!("crates/canon-model/schemas/{filename}"),
                }),
                generation: Some(kind.schema_version()),
                schema_digest: Some(digest),
                decision: Some(kind_decision(kind).to_string()),
            }
        })
        .collect();

    // Retired pre-0.58 kinds with no schema (F4).
    for (id, name) in [("session", "Session"), ("event", "Event")] {
        kinds.push(KindRegistryEntry {
            id: id.to_string(),
            name: name.to_string(),
            state: KindStabilityState::Withdrawn,
            tier: "canonical".to_string(),
            owner: "canon".to_string(),
            schema: None,
            generation: None,
            schema_digest: None,
            decision: None,
        });
    }

    KindRegistry {
        dublin_core: DublinCoreMapping {
            actor: "creator".to_string(),
            at: "created".to_string(),
            quoted_from: "source".to_string(),
        },
        premis: PremisEventMapping {
            vocabulary: "http://id.loc.gov/vocabulary/preservation/eventType".to_string(),
            policy_assignment: "poa".to_string(),
            digital_signature_validation: "dig".to_string(),
            migration: "mig".to_string(),
            fixity_check: "fix".to_string(),
        },
        kinds,
    }
}

/// Pretty-printed `kinds.json` with a trailing newline.
pub fn pretty_registry() -> String {
    let mut text =
        serde_json::to_string_pretty(&build_registry()).expect("KindRegistry serializes to JSON");
    text.push('\n');
    text
}

/// Bidirectional structural compatibility check between a baseline release
/// schema and a candidate schema (F4).
///
/// Returns an empty list when the change is structurally compatible in both
/// directions (e.g. description edits, property reordering, or adding a
/// self-contained optional property on an open baseline object). Returns
/// concrete incompatibility reasons otherwise.
pub fn check_schema_compatibility(baseline: &Value, candidate: &Value) -> Vec<String> {
    let mut diffs = Vec::new();
    let mut visited = BTreeSet::new();
    compare_nodes(
        "$",
        baseline,
        baseline,
        candidate,
        candidate,
        &mut visited,
        &mut diffs,
    );
    diffs
}

fn resolve_ref<'a>(root: &'a Value, node: &'a Value) -> &'a Value {
    let mut current = node;
    for _ in 0..16 {
        let Some(ref_str) = current.get("$ref").and_then(Value::as_str) else {
            break;
        };
        let Some(pointer) = ref_str.strip_prefix('#') else {
            break;
        };
        let Some(target) = root.pointer(pointer) else {
            break;
        };
        current = target;
    }
    current
}

fn type_set(node: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    match node.get("type") {
        Some(Value::String(s)) => {
            out.insert(s.clone());
        }
        Some(Value::Array(arr)) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    out.insert(s.to_string());
                }
            }
        }
        _ => {}
    }
    out
}

fn enum_set(node: &Value) -> Option<BTreeSet<String>> {
    if let Some(arr) = node.get("enum").and_then(Value::as_array) {
        return Some(arr.iter().map(Value::to_string).collect());
    }
    if let Some(c) = node.get("const") {
        let mut set = BTreeSet::new();
        set.insert(c.to_string());
        return Some(set);
    }
    None
}

fn required_set(node: &Value) -> BTreeSet<String> {
    node.get("required")
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect()
        })
}

fn is_closed_object(node: &Value) -> bool {
    node.get("additionalProperties").and_then(Value::as_bool) == Some(false)
}

fn compare_nodes(
    path: &str,
    base_root: &Value,
    base_raw: &Value,
    cand_root: &Value,
    cand_raw: &Value,
    visited: &mut BTreeSet<(String, Option<String>, Option<String>)>,
    diffs: &mut Vec<String>,
) {
    let base_ref = base_raw
        .get("$ref")
        .and_then(Value::as_str)
        .map(str::to_string);
    let cand_ref = cand_raw
        .get("$ref")
        .and_then(Value::as_str)
        .map(str::to_string);
    if base_ref.is_some() || cand_ref.is_some() {
        let key = (path.to_string(), base_ref, cand_ref);
        if !visited.insert(key) {
            return;
        }
    }

    let base = resolve_ref(base_root, base_raw);
    let cand = resolve_ref(cand_root, cand_raw);

    // 1. Type set compatibility (reader: no baseline type removed; writer: no new type added).
    let base_types = type_set(base);
    let cand_types = type_set(cand);
    if base_types != cand_types {
        diffs.push(format!(
            "{path}: type changed from {base_types:?} to {cand_types:?}"
        ));
    }

    // 2. Closed enum / const compatibility (bidirectional).
    match (enum_set(base), enum_set(cand)) {
        (Some(b), Some(c)) => {
            for removed in b.difference(&c) {
                diffs.push(format!("{path}: enum value removed: {removed}"));
            }
            for added in c.difference(&b) {
                diffs.push(format!("{path}: closed enum variant added: {added}"));
            }
        }
        (Some(_), None) => diffs.push(format!("{path}: closed enum widened to unconstrained type")),
        (None, Some(_)) => diffs.push(format!(
            "{path}: unconstrained type narrowed to closed enum"
        )),
        (None, None) => {}
    }

    // 3. Combinators (`oneOf` / `anyOf`): compare branch counts & structural parity when present.
    for comb in ["oneOf", "anyOf"] {
        match (
            base.get(comb).and_then(Value::as_array),
            cand.get(comb).and_then(Value::as_array),
        ) {
            (Some(b_arr), Some(c_arr)) => {
                if b_arr.len() == c_arr.len() {
                    for (idx, (b_arm, c_arm)) in b_arr.iter().zip(c_arr.iter()).enumerate() {
                        compare_nodes(
                            &format!("{path}.{comb}[{idx}]"),
                            base_root,
                            b_arm,
                            cand_root,
                            c_arm,
                            visited,
                            diffs,
                        );
                    }
                } else {
                    diffs.push(format!(
                        "{path}: `{comb}` variant count changed from {} to {}",
                        b_arr.len(),
                        c_arr.len()
                    ));
                }
            }
            (Some(_), None) | (None, Some(_)) => {
                diffs.push(format!("{path}: `{comb}` combinator added or removed"));
            }
            (None, None) => {}
        }
    }

    // 4. Object properties, required fields, and additionalProperties.
    let base_props = base.get("properties").and_then(Value::as_object);
    let cand_props = cand.get("properties").and_then(Value::as_object);
    if base_props.is_some() || cand_props.is_some() {
        let b_req = required_set(base);
        let c_req = required_set(cand);
        for newly_req in c_req.difference(&b_req) {
            diffs.push(format!(
                "{path}: property `{newly_req}` became required (breaks reader compatibility)"
            ));
        }

        let base_closed = is_closed_object(base);
        let cand_closed = is_closed_object(cand);
        if !base_closed && cand_closed {
            diffs.push(format!(
                "{path}: `additionalProperties` tightened to false (breaks reader compatibility)"
            ));
        }

        if let (Some(bp), Some(cp)) = (base_props, cand_props) {
            for (name, b_schema) in bp {
                match cp.get(name) {
                    Some(c_schema) => compare_nodes(
                        &format!("{path}.{name}"),
                        base_root,
                        b_schema,
                        cand_root,
                        c_schema,
                        visited,
                        diffs,
                    ),
                    None => diffs.push(format!(
                        "{path}: property `{name}` removed (breaks reader compatibility)"
                    )),
                }
            }
            for name in cp.keys() {
                if !bp.contains_key(name) && base_closed {
                    diffs.push(format!(
                        "{path}: property `{name}` added to closed object (`additionalProperties: false`)"
                    ));
                }
            }
        } else if base_props.is_some() != cand_props.is_some() {
            diffs.push(format!("{path}: object `properties` added or removed"));
        }
    }

    // 5. Array items.
    if let (Some(b_items), Some(c_items)) = (base.get("items"), cand.get("items")) {
        compare_nodes(
            &format!("{path}[]"),
            base_root,
            b_items,
            cand_root,
            c_items,
            visited,
            diffs,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compatible_changes_pass_stability_check() {
        let baseline = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string", "description": "old" },
                "b": { "type": "integer" }
            },
            "required": ["a"]
        });
        let candidate = json!({
            "type": "object",
            "properties": {
                "b": { "type": "integer" },
                "a": { "type": "string", "description": "new description" },
                "c": { "type": "boolean" }
            },
            "required": ["a"]
        });
        assert!(check_schema_compatibility(&baseline, &candidate).is_empty());
    }

    #[test]
    fn incompatible_changes_are_caught_in_both_directions() {
        let baseline = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string" },
                "state": { "type": "string", "enum": ["open", "closed"] }
            },
            "required": ["a"]
        });
        // Making an optional field required breaks reader compatibility.
        let req_added = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string" },
                "state": { "type": "string", "enum": ["open", "closed"] }
            },
            "required": ["a", "state"]
        });
        assert!(!check_schema_compatibility(&baseline, &req_added).is_empty());

        // Adding a closed-enum variant breaks writer compatibility.
        let enum_added = json!({
            "type": "object",
            "properties": {
                "a": { "type": "string" },
                "state": { "type": "string", "enum": ["open", "closed", "paused"] }
            },
            "required": ["a"]
        });
        assert!(!check_schema_compatibility(&baseline, &enum_added).is_empty());

        // Adding a property to a closed object breaks writer compatibility.
        let closed_base = json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "a": { "type": "string" } }
        });
        let closed_added = json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "a": { "type": "string" }, "b": { "type": "string" } }
        });
        assert!(!check_schema_compatibility(&closed_base, &closed_added).is_empty());
    }
}
