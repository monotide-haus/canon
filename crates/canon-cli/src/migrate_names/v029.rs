//! The frozen 0.29 name functions.

use canon_model::EvidenceRecord;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The kind value 0.29 wrote into evidence bodies and directory names.
pub const EVIDENCE_KIND: &str = "evidence_record";

/// First 12 lowercase hex digits of SHA-256 over the canonical JSON.
pub fn digest12(json: &Value) -> String {
    let bytes = serde_json::to_vec(json).expect("serde_json::Value always serializes");
    Sha256::digest(bytes)
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The natural key 0.29 filed an evidence record under: its task id, else its
/// scenario id, else its run id, else `unscoped`.
pub fn evidence_key(json: &Value) -> String {
    ["task_id", "scenario_id", "run_id"]
        .into_iter()
        .find_map(|field| json.get(field).and_then(Value::as_str))
        .unwrap_or("unscoped")
        .to_string()
}

/// `record` as 0.29 hashed it: the typed body, its `kind` back to the 0.29 value.
pub fn typed_body(record: &EvidenceRecord) -> Value {
    let mut body = serde_json::to_value(record).unwrap_or_default();
    if let Some(kind) = body.get_mut("kind") {
        *kind = Value::String(EVIDENCE_KIND.to_string());
    }
    body
}

/// The 12-hex digest 0.29 gave the typed record (the key the file-digest map is built on).
pub fn typed_digest12(record: &EvidenceRecord) -> String {
    digest12(&typed_body(record))
}
