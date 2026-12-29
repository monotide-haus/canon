//! Shared 0.58a record sealing (`seal_record`) and strict generation-dispatch
//! validation (`validate_record`) across all closed-kind store routes (F1). Every tier of canon-store uses it, and so does the
//! canon server, which may not depend on that crate.

use crate::envelope::{RecordActivity, RecordKind};
use crate::evidence::{EvidenceViolation, FailureClass, RawRecord};
use crate::jcs::{is_valid_jcs_digest, record_jcs_digest};
use crate::provenance::{is_valid_authority, QuotedFrom};
use serde_json::Value;

const NEW_TOP_LEVEL_FIELDS: [&str; 9] = [
    "digest",
    "authority",
    "activity",
    "verification",
    "validation",
    "file_quote",
    "pointer",
    "on_behalf_of",
    "quoted_from",
];

fn record_malformed(subject: &str, detail: impl Into<String>) -> EvidenceViolation {
    EvidenceViolation::new(FailureClass::RecordMalformed, subject, detail)
}

fn digest_mismatch(detail: impl Into<String>) -> EvidenceViolation {
    EvidenceViolation::new(FailureClass::RecordDigestMismatch, "digest", detail)
}

/// The JSON body's own `kind` field must agree with the caller's
/// already-known kind (a containing `kind=<kind>/` directory on read, or
/// `T::KIND` on write) — a directory/content kind mismatch is itself a
/// layout violation, distinct from (and checked before) path-shape
/// agreement.
pub fn validate_kind_matches_content(
    expected: RecordKind,
    json: &Value,
) -> Result<(), EvidenceViolation> {
    let malformed = |subject: &str, detail: String| {
        EvidenceViolation::new(FailureClass::Malformed, subject, detail)
    };
    let found = json
        .get("kind")
        .and_then(Value::as_str)
        .filter(|found| !found.is_empty())
        .ok_or_else(|| malformed("kind", "missing or non-string `kind` field".to_string()))?;
    if found != expected.as_str() {
        return Err(malformed(
            "layout",
            format!(
                "directory `kind={}/` but record body's own `kind` is `{found}`",
                expected.as_str()
            ),
        ));
    }
    Ok(())
}

/// Seal a closed-kind JSON record before writing it to any store tier (0.58a F1).
///
/// - For the kind's newest generation: computes and stamps `digest` (`sha256:` over
///   RFC 8785 JCS without `digest`), then validates via [`validate_record`].
/// - For recognized older generations (used only by legacy compatibility fixtures):
///   leaves 0.58a fields absent and validates via [`validate_record`].
/// - For unrecognized generations: refuses with `RecordMalformed` (`UNKNOWN_GENERATION`).
pub fn seal_record(kind: RecordKind, json: &mut Value) -> Result<(), EvidenceViolation> {
    let schema = extract_schema(json)?;
    if !kind.valid_generations().contains(&schema) {
        return Err(record_malformed(
            "schema",
            format!(
                "UNKNOWN_GENERATION: `{}` generation {schema} is not a recognized generation",
                kind.as_str()
            ),
        ));
    }
    if !is_pre_058a_generation(kind, schema) {
        let digest = record_jcs_digest(json).map_err(|e| {
            record_malformed("digest", format!("failed to canonicalize record: {e}"))
        })?;
        let Some(obj) = json.as_object_mut() else {
            return Err(record_malformed(
                "<candidate>",
                "record body is not a JSON object",
            ));
        };
        obj.insert("digest".to_string(), Value::String(digest));
    }
    validate_record(kind, &RawRecord(json.clone()))
}

/// Whether `(kind, schema)` is a pre-0.58a generation (no JCS `digest`/`authority`).
pub const fn is_pre_058a_generation(kind: RecordKind, schema: u32) -> bool {
    match kind {
        RecordKind::Task | RecordKind::Change | RecordKind::Review | RecordKind::Finding => {
            schema <= 2
        }
        RecordKind::Scenario
        | RecordKind::Run
        | RecordKind::Divergence
        | RecordKind::Trajectory
        | RecordKind::StrategyItem
        | RecordKind::Evidence
        | RecordKind::Subject
        | RecordKind::ChangeState
        | RecordKind::WorkflowEvent => schema <= 1,
        RecordKind::PreservationEvent
        | RecordKind::ScenarioState
        | RecordKind::FindingSettlement
        | RecordKind::WorkEvent
        | RecordKind::ItemEvent
        | RecordKind::DirectiveEvent
        | RecordKind::CiRun
        | RecordKind::MilestoneEvent => false,
    }
}

/// Strict generation-dispatch validation shared by every closed-kind read and
/// write route (ledger partition, `_staging`, archive, git-tier unarchived).
pub fn validate_record(kind: RecordKind, raw: &RawRecord) -> Result<(), EvidenceViolation> {
    validate_with_digest(kind, raw, |json, _| digest_of(json))
}

/// [`validate_record`] of a record read from `line`, one line of an evidence file. The writer put the canonical form there, so
/// the digest is taken over these bytes. Only when that is not the digest the record carries is the record put into canonical
/// form again, which finds a line somebody wrote in another form and says what a changed one should carry.
pub fn validate_line(
    kind: RecordKind,
    raw: &RawRecord,
    line: &[u8],
) -> Result<(), EvidenceViolation> {
    validate_with_digest(kind, raw, |json, found| {
        if line_digest(line, found).as_deref() == Some(found) {
            return Ok(found.to_string());
        }
        digest_of(json)
    })
}

/// The digest over `line` without its member `"digest":"<found>"`. Equal to `found` it proves that the rest of the line is the
/// canonical form `found` was made of.
#[must_use]
pub fn line_digest(line: &[u8], found: &str) -> Option<String> {
    use sha2::{Digest as _, Sha256};
    let member = format!("\"digest\":\"{found}\",");
    let at = line
        .windows(member.len())
        .position(|bytes| bytes == member.as_bytes())?;
    let mut hash = Sha256::new();
    hash.update(&line[..at]);
    hash.update(&line[at + member.len()..]);
    Some(format!("sha256:{:x}", hash.finalize()))
}

fn digest_of(json: &Value) -> Result<String, EvidenceViolation> {
    record_jcs_digest(json)
        .map_err(|e| record_malformed("digest", format!("failed to recompute JCS digest: {e}")))
}

/// The checks of [`validate_record`]; `digest` gives the digest the record should carry, from its body and the one it carries.
fn validate_with_digest(
    kind: RecordKind,
    raw: &RawRecord,
    digest: impl Fn(&Value, &str) -> Result<String, EvidenceViolation>,
) -> Result<(), EvidenceViolation> {
    let Some(obj) = raw.0.as_object() else {
        return Err(record_malformed(
            "<candidate>",
            "record body is not a JSON object",
        ));
    };
    let schema = extract_schema(&raw.0)?;
    if !kind.valid_generations().contains(&schema) {
        return Err(record_malformed(
            "schema",
            format!(
                "UNKNOWN_GENERATION: `{}` generation {schema} is not a recognized generation",
                kind.as_str()
            ),
        ));
    }

    if is_pre_058a_generation(kind, schema) {
        return validate_legacy_generation(kind, schema, obj);
    }
    validate_newest_generation(kind, &raw.0, obj, digest)
}

/// Verify an optional JCS `digest` field on a namespaced overlay record (F1).
/// Namespaced overlays without `digest` pass unchanged; overlays carrying `digest`
/// must match their RFC 8785 canonical hash or fail with `RecordDigestMismatch`.
pub fn validate_optional_overlay_digest(json: &Value) -> Result<(), EvidenceViolation> {
    let Some(digest_val) = json.get("digest") else {
        return Ok(());
    };
    let Some(found) = digest_val.as_str() else {
        return Err(digest_mismatch("overlay `digest` field is not a string"));
    };
    if !is_valid_jcs_digest(found) {
        return Err(digest_mismatch(format!(
            "overlay `digest` `{found}` is not a valid `sha256:<64-lower-hex>` digest"
        )));
    }
    let expected = record_jcs_digest(json)
        .map_err(|e| digest_mismatch(format!("failed to compute JCS digest for overlay: {e}")))?;
    if found != expected {
        return Err(digest_mismatch(format!(
            "overlay digest mismatch: expected `{expected}`, found `{found}`"
        )));
    }
    Ok(())
}

fn extract_schema(json: &Value) -> Result<u32, EvidenceViolation> {
    let Some(v) = json.get("schema") else {
        return Err(record_malformed("schema", "missing `schema` field"));
    };
    let Some(n) = v.as_u64() else {
        return Err(record_malformed(
            "schema",
            "UNKNOWN_GENERATION: `schema` must be a non-negative integer",
        ));
    };
    u32::try_from(n).map_err(|_overflow| {
        record_malformed(
            "schema",
            format!("UNKNOWN_GENERATION: `schema` {n} out of range"),
        )
    })
}

fn validate_legacy_generation(
    kind: RecordKind,
    schema: u32,
    obj: &serde_json::Map<String, Value>,
) -> Result<(), EvidenceViolation> {
    for field in NEW_TOP_LEVEL_FIELDS {
        if obj.contains_key(field) {
            return Err(record_malformed(
                field,
                format!(
                    "HYBRID_FIELDS: generation-{schema} `{}` record must not carry 0.58a field `{field}`",
                    kind.as_str()
                ),
            ));
        }
    }
    if kind == RecordKind::Divergence {
        if let Some(accepted) = obj
            .get("status")
            .and_then(|s| s.get("accepted"))
            .and_then(Value::as_object)
        {
            for field in ["on_behalf_of", "quoted_from", "role", "judgment_kind"] {
                if accepted.contains_key(field) {
                    return Err(record_malformed(
                        field,
                        format!(
                            "HYBRID_FIELDS: generation-{schema} divergence acceptance must not carry 0.58a field `{field}`"
                        ),
                    ));
                }
            }
            check_legacy_pins(accepted.get("checks"), schema)?;
        }
    }
    if kind == RecordKind::Review {
        check_legacy_pins(obj.get("pins").and_then(|p| p.get("checks")), schema)?;
    }
    Ok(())
}

fn check_legacy_pins(checks: Option<&Value>, schema: u32) -> Result<(), EvidenceViolation> {
    let Some(arr) = checks.and_then(Value::as_array) else {
        return Ok(());
    };
    for pin in arr {
        if let Some(pin_obj) = pin.as_object() {
            for field in ["verification", "validation"] {
                if pin_obj.contains_key(field) {
                    return Err(record_malformed(
                        field,
                        format!(
                            "HYBRID_FIELDS: generation-{schema} check pin must not carry 0.58a field `{field}`"
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn check_newest_pins(checks: Option<&Value>, kind: RecordKind) -> Result<(), EvidenceViolation> {
    let Some(arr) = checks.and_then(Value::as_array) else {
        return Ok(());
    };
    for pin in arr {
        if let Some(pin_obj) = pin.as_object() {
            if pin_obj.contains_key("verdict") {
                return Err(record_malformed(
                    "verdict",
                    format!(
                        "HYBRID_FIELDS: newest-generation `{}` check pin must not carry legacy `verdict`",
                        kind.as_str()
                    ),
                ));
            }
            let has_ver = pin_obj.contains_key("verification");
            let has_val = pin_obj.contains_key("validation");
            if has_ver == has_val {
                return Err(record_malformed(
                    "checks",
                    format!(
                        "newest-generation `{}` check pin must carry exactly one of `verification` or `validation`",
                        kind.as_str()
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn validate_newest_generation(
    kind: RecordKind,
    json: &Value,
    obj: &serde_json::Map<String, Value>,
    digest: impl Fn(&Value, &str) -> Result<String, EvidenceViolation>,
) -> Result<(), EvidenceViolation> {
    // 1. Required `digest` + JCS match.
    let Some(digest_val) = obj.get("digest") else {
        return Err(record_malformed(
            "digest",
            format!(
                "DIGEST_MISSING: newest-generation `{}` record must carry `digest`",
                kind.as_str()
            ),
        ));
    };
    let Some(found_digest) = digest_val.as_str() else {
        return Err(record_malformed("digest", "`digest` must be a string"));
    };
    if !is_valid_jcs_digest(found_digest) {
        return Err(digest_mismatch(format!(
            "`digest` `{found_digest}` is not a valid `sha256:<64-lower-hex>` digest"
        )));
    }
    let expected_digest = digest(json, found_digest)?;
    if found_digest != expected_digest {
        return Err(digest_mismatch(format!(
            "record digest mismatch: expected `{expected_digest}`, found `{found_digest}`"
        )));
    }

    // 2. Required `authority` matching F1 grammar.
    let Some(authority) = obj.get("authority").and_then(Value::as_str) else {
        return Err(record_malformed(
            "authority",
            format!(
                "newest-generation `{}` record must carry string `authority`",
                kind.as_str()
            ),
        ));
    };
    if !is_valid_authority(authority) {
        return Err(record_malformed(
            "authority",
            format!("invalid `authority` `{authority}`"),
        ));
    }

    // 3. `activity`: required and kind-scoped on work records, forbidden elsewhere.
    let activity = match obj.get("activity") {
        Some(v) => {
            let Some(s) = v.as_str() else {
                return Err(record_malformed("activity", "`activity` must be a string"));
            };
            let Some(act) = RecordActivity::parse(s) else {
                return Err(record_malformed(
                    "activity",
                    format!("unknown `activity` `{s}`"),
                ));
            };
            Some(act)
        }
        None => None,
    };
    if kind.is_work_record() {
        let Some(act) = activity else {
            return Err(record_malformed(
                "activity",
                format!(
                    "newest-generation `{}` work record must carry `activity`",
                    kind.as_str()
                ),
            ));
        };
        if !act.valid_for(kind) {
            return Err(record_malformed(
                "activity",
                format!(
                    "`activity` `{}` is not valid for kind `{}`",
                    act.as_str(),
                    kind.as_str()
                ),
            ));
        }
    } else if activity.is_some() {
        return Err(record_malformed(
            "activity",
            format!(
                "`{}` is not a work record and must not carry `activity`",
                kind.as_str()
            ),
        ));
    }

    // 4. Kind-specific 0.58a structural checks.
    match kind {
        RecordKind::Evidence => {
            if obj.contains_key("verdict") {
                return Err(record_malformed(
                    "verdict",
                    "HYBRID_FIELDS: generation-2 evidence record must not carry legacy `verdict`",
                ));
            }
            let has_ver = obj.contains_key("verification");
            let has_val = obj.contains_key("validation");
            if has_ver == has_val {
                return Err(record_malformed(
                    "verification",
                    "generation-2 evidence record must carry exactly one of `verification` or `validation`",
                ));
            }
            match activity {
                Some(RecordActivity::Validation) if !has_val => {
                    return Err(record_malformed(
                        "activity",
                        "`activity: validation` requires `validation` judgment",
                    ));
                }
                Some(RecordActivity::Verification | RecordActivity::Audit) if !has_ver => {
                    return Err(record_malformed(
                        "activity",
                        "`activity: verification` / `audit` requires `verification` judgment",
                    ));
                }
                _ => {}
            }
        }
        RecordKind::ChangeState => {
            validate_on_behalf_of_quote(obj)?;
            if let Some(state) = obj.get("state").and_then(Value::as_str) {
                let expected = match state {
                    "deferred" => Some(RecordActivity::Deferral),
                    "dropped" => Some(RecordActivity::Drop),
                    "reopened" => Some(RecordActivity::Reopening),
                    "approved" => Some(RecordActivity::Approval),
                    _ => None,
                };
                if let Some(exp) = expected {
                    if activity != Some(exp) {
                        return Err(record_malformed(
                            "activity",
                            format!(
                                "`change_state` with state `{state}` requires activity `{}`",
                                exp.as_str()
                            ),
                        ));
                    }
                }
            }
        }
        RecordKind::Divergence => {
            if let Some(accepted) = obj
                .get("status")
                .and_then(|s| s.get("accepted"))
                .and_then(Value::as_object)
            {
                validate_on_behalf_of_quote(accepted)?;
                check_newest_pins(accepted.get("checks"), kind)?;
            }
        }
        RecordKind::Review => {
            check_newest_pins(obj.get("pins").and_then(|p| p.get("checks")), kind)?;
        }
        RecordKind::PreservationEvent => {
            validate_on_behalf_of_quote(obj)?;
            let et = obj.get("event_type").and_then(Value::as_str);
            if !et.is_some_and(|s| {
                crate::PreservationEventType::ALL
                    .iter()
                    .any(|t| t.as_str() == s)
            }) {
                return Err(record_malformed(
                    "event_type",
                    format!(
                        "invalid `event_type` `{}`; expected one of: policy assignment, digital signature validation, migration, fixity check",
                        et.unwrap_or("<missing>")
                    ),
                ));
            }
        }
        RecordKind::ScenarioState => {
            validate_on_behalf_of_quote(obj)?;
            let state = obj.get("state").and_then(Value::as_str);
            let scenario_id = obj.get("scenario_id").and_then(Value::as_str).unwrap_or("");
            let superseded_by: Vec<&str> = match obj.get("superseded_by") {
                None => Vec::new(),
                Some(Value::Array(items)) => {
                    let mut out = Vec::with_capacity(items.len());
                    for item in items {
                        let Some(s) = item.as_str() else {
                            return Err(record_malformed(
                                "superseded_by",
                                "`superseded_by` entries must be scenario id strings",
                            ));
                        };
                        out.push(s);
                    }
                    out
                }
                Some(_) => {
                    return Err(record_malformed(
                        "superseded_by",
                        "`superseded_by` must be an array of scenario ids",
                    ));
                }
            };
            match state {
                Some("retired") => {
                    if !superseded_by.is_empty() {
                        return Err(record_malformed(
                            "superseded_by",
                            "`scenario_state` with state `retired` must not carry `superseded_by`",
                        ));
                    }
                }
                Some("superseded") => {
                    if superseded_by.is_empty() {
                        return Err(record_malformed(
                            "superseded_by",
                            "`scenario_state` with state `superseded` requires at least one `superseded_by` scenario id",
                        ));
                    }
                    let mut seen = std::collections::BTreeSet::new();
                    for target in &superseded_by {
                        if *target == scenario_id {
                            return Err(record_malformed(
                                "superseded_by",
                                format!("`scenario_state` `{scenario_id}` cannot supersede itself"),
                            ));
                        }
                        if !seen.insert(*target) {
                            return Err(record_malformed(
                                "superseded_by",
                                format!(
                                    "`scenario_state` `{scenario_id}` lists duplicate `superseded_by` entry `{target}`"
                                ),
                            ));
                        }
                    }
                }
                other => {
                    return Err(record_malformed(
                        "state",
                        format!(
                            "invalid `scenario_state` state `{}`; expected `retired` or `superseded`",
                            other.unwrap_or("<missing>")
                        ),
                    ));
                }
            }
        }
        _ => {}
    }

    Ok(())
}

fn validate_on_behalf_of_quote(
    obj: &serde_json::Map<String, Value>,
) -> Result<(), EvidenceViolation> {
    if !obj.contains_key("on_behalf_of") {
        return Ok(());
    }
    let Some(name) = obj.get("on_behalf_of").and_then(Value::as_str) else {
        return Err(record_malformed(
            "on_behalf_of",
            "`on_behalf_of` must be a non-empty string",
        ));
    };
    if name.trim().is_empty() {
        return Err(record_malformed(
            "on_behalf_of",
            "`on_behalf_of` must not be blank",
        ));
    }
    let Some(qf_val) = obj.get("quoted_from") else {
        return Err(record_malformed(
            "quoted_from",
            "QUOTE_MISSING: record with `on_behalf_of` must carry well-formed `quoted_from`",
        ));
    };
    let qf: QuotedFrom = serde_json::from_value(qf_val.clone()).map_err(|e| {
        record_malformed(
            "quoted_from",
            format!("QUOTE_MISSING: invalid `quoted_from`: {e}"),
        )
    })?;
    if !qf.is_well_formed() {
        return Err(record_malformed(
            "quoted_from",
            "QUOTE_MISSING: `quoted_from` carries an invalid source, via, or blank exact words",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::{Actor, Envelope};
    use crate::ids::{ChangeId, RoleId, ScenarioId};
    use crate::records::{ChangeDecision, ChangeState, EvidenceRecord, EvidenceVerdict};
    use chrono::Utc;
    use serde_json::json;

    #[test]
    fn seal_and_validate_newest_evidence_and_detect_tamper() {
        let env = Envelope::current(
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("tester", RoleId::parse("implementer").unwrap()),
        );
        let rec = EvidenceRecord::new(
            env,
            None,
            Some(ScenarioId::parse("format.env.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        let mut val = serde_json::to_value(&rec).unwrap();
        seal_record(RecordKind::Evidence, &mut val).unwrap();
        assert!(val.get("digest").and_then(Value::as_str).is_some());
        validate_record(RecordKind::Evidence, &RawRecord(val.clone())).unwrap();

        // Tamper a field while keeping valid JSON -> RecordDigestMismatch.
        let mut tampered = val.clone();
        tampered
            .as_object_mut()
            .unwrap()
            .insert("environment".into(), json!("tampered"));
        let err = validate_record(RecordKind::Evidence, &RawRecord(tampered)).unwrap_err();
        assert_eq!(err.class, FailureClass::RecordDigestMismatch);
    }

    #[test]
    fn strict_generation_dispatch_rejects_unknown_hybrid_and_missing_digest() {
        let env = Envelope::current(
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("tester", RoleId::parse("implementer").unwrap()),
        );
        let rec = EvidenceRecord::new(
            env,
            None,
            Some(ScenarioId::parse("format.env.02").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        // Newest without digest -> DIGEST_MISSING.
        let val = serde_json::to_value(&rec).unwrap();
        let err = validate_record(RecordKind::Evidence, &RawRecord(val.clone())).unwrap_err();
        assert_eq!(err.class, FailureClass::RecordMalformed);
        assert!(err.detail.contains("DIGEST_MISSING"));

        // Unknown generation -> UNKNOWN_GENERATION.
        let mut bad_gen = val;
        bad_gen
            .as_object_mut()
            .unwrap()
            .insert("schema".into(), json!(99));
        let err = validate_record(RecordKind::Evidence, &RawRecord(bad_gen)).unwrap_err();
        assert_eq!(err.class, FailureClass::RecordMalformed);
        assert!(err.detail.contains("UNKNOWN_GENERATION"));

        // Older generation carrying 0.58a field -> HYBRID_FIELDS.
        let mut old_rec = serde_json::to_value(EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                Utc::now(),
                Actor::new("tester", RoleId::parse("implementer").unwrap()),
            ),
            None,
            Some(ScenarioId::parse("format.env.02").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        ))
        .unwrap();
        validate_record(RecordKind::Evidence, &RawRecord(old_rec.clone())).unwrap();
        old_rec.as_object_mut().unwrap().insert(
            "digest".into(),
            json!("sha256:0000000000000000000000000000000000000000000000000000000000000000"),
        );
        let err = validate_record(RecordKind::Evidence, &RawRecord(old_rec)).unwrap_err();
        assert_eq!(err.class, FailureClass::RecordMalformed);
        assert!(err.detail.contains("HYBRID_FIELDS"));
    }

    #[test]
    fn change_state_with_on_behalf_of_requires_quoted_from() {
        let mut cs = ChangeState::new(
            Envelope::current(
                RecordKind::ChangeState,
                Utc::now(),
                Actor::new("agent", RoleId::parse("planner").unwrap()),
            ),
            ChangeId::parse("canon-0-58-format").unwrap(),
            ChangeDecision::Deferred,
            "later",
            vec!["issue:1".into()],
            "alice",
        );
        cs.on_behalf_of = Some("alice".into());
        let mut val = serde_json::to_value(&cs).unwrap();
        let err = seal_record(RecordKind::ChangeState, &mut val).unwrap_err();
        assert_eq!(err.class, FailureClass::RecordMalformed);
        assert!(err.detail.contains("QUOTE_MISSING"));
    }
}
