//! One record upgraded to its 0.58b generation.

use canon_model::envelope::RecordActivity;
use canon_model::envelope::RecordKind;
use canon_model::provenance::is_valid_authority;
use canon_model::provenance::UNRECORDED_AUTHORITY;
use serde_json::Map;
use serde_json::Value;

// ============================================================================
// Record Upgrade, Approval Folding & Reference Rewriting Helpers
// ============================================================================

pub(crate) fn parse_record_kind(s: &str) -> Option<RecordKind> {
    RecordKind::ALL.into_iter().find(|k| k.as_str() == s)
}

pub(crate) fn upgrade_record_value(kind: RecordKind, val: &Value) -> Value {
    let mut obj = val.as_object().cloned().unwrap_or_default();
    obj.insert("schema".to_string(), Value::from(kind.schema_version()));

    // Pre-0.58a records (or any without a valid authority) receive `authority: "unrecorded"`;
    // 0.58a records that already carry a valid authority keep theirs.
    let has_valid_authority = obj
        .get("authority")
        .and_then(Value::as_str)
        .is_some_and(is_valid_authority);
    if !has_valid_authority {
        obj.insert(
            "authority".to_string(),
            Value::String(UNRECORDED_AUTHORITY.to_string()),
        );
    }
    if !obj.contains_key("activity") {
        if let Some(act) = default_activity_for_kind(kind, &obj) {
            obj.insert("activity".to_string(), Value::String(act.to_string()));
        }
    }

    // Rename legacy `verdict` -> `verification` on Evidence and nested check pins
    // (`review.pins.checks[*]`, `divergence.status.accepted.checks[*]`).
    match kind {
        RecordKind::Evidence => {
            if let Some(v) = obj.remove("verdict") {
                obj.entry("verification".to_string()).or_insert(v);
            }
        }
        RecordKind::Review => {
            if let Some(checks) = obj
                .get_mut("pins")
                .and_then(Value::as_object_mut)
                .and_then(|p| p.get_mut("checks"))
                .and_then(Value::as_array_mut)
            {
                for pin in checks {
                    if let Some(pobj) = pin.as_object_mut() {
                        if let Some(v) = pobj.remove("verdict") {
                            pobj.entry("verification".to_string()).or_insert(v);
                        }
                    }
                }
            }
        }
        RecordKind::Divergence => {
            if let Some(checks) = obj
                .get_mut("status")
                .and_then(Value::as_object_mut)
                .and_then(|s| s.get_mut("accepted"))
                .and_then(Value::as_object_mut)
                .and_then(|a| a.get_mut("checks"))
                .and_then(Value::as_array_mut)
            {
                for pin in checks {
                    if let Some(pobj) = pin.as_object_mut() {
                        if let Some(v) = pobj.remove("verdict") {
                            pobj.entry("verification".to_string()).or_insert(v);
                        }
                    }
                }
            }
        }
        _ => {}
    }

    Value::Object(obj)
}

fn default_activity_for_kind(kind: RecordKind, obj: &Map<String, Value>) -> Option<&'static str> {
    match kind {
        RecordKind::Review => match obj.get("scope").and_then(Value::as_str) {
            Some("plan") => Some(RecordActivity::PlanReview.as_str()),
            Some("change") => Some(RecordActivity::ChangeReview.as_str()),
            _ => Some(RecordActivity::ScenarioReview.as_str()),
        },
        RecordKind::Evidence => {
            if obj.contains_key("audit") {
                Some(RecordActivity::Audit.as_str())
            } else if obj.contains_key("validation") {
                Some(RecordActivity::Validation.as_str())
            } else {
                Some(RecordActivity::Verification.as_str())
            }
        }
        RecordKind::Finding => match obj.get("disposition").and_then(Value::as_str) {
            Some("open") | None => Some(RecordActivity::FindingRaised.as_str()),
            Some(_) => Some(RecordActivity::FindingClosed.as_str()),
        },
        RecordKind::ChangeState => match obj.get("state").and_then(Value::as_str) {
            Some("deferred") => Some(RecordActivity::Deferral.as_str()),
            Some("dropped") => Some(RecordActivity::Drop.as_str()),
            Some("reopened") => Some(RecordActivity::Reopening.as_str()),
            _ => Some(RecordActivity::Approval.as_str()),
        },
        _ => None,
    }
}
