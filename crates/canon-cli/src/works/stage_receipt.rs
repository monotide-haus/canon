//! Stage-entry receipt validation, close-receipt validation, and mechanical round caps for `canon works` (0.82).

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::work_event::{WorkOpening, WorkReceipt};
use canon_model::{WorkContent, WorkEventId};

use super::arguments::at;
use super::find::Found;
use super::place::Place;
use super::stages;
use crate::cli_error::{CliError, refused};
use crate::workflow::evidence_schema::{EvidenceSchema, mismatch};

/// Maximum accepted size of a stage, prior-art, or close receipt JSON file (2 MiB).
const MAX_RECEIPT_BYTES: u64 = 2 * 1024 * 1024;

/// Whether a JSON value carries no substantive content: `null`, blank string, empty array/object,
/// or an array/object whose entries are all recursively empty.
pub(crate) fn is_json_value_empty(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => s.trim().is_empty(),
        serde_json::Value::Array(items) => {
            items.is_empty() || items.iter().all(is_json_value_empty)
        }
        serde_json::Value::Object(map) => map.is_empty() || map.values().all(is_json_value_empty),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => false,
    }
}

/// Read a receipt file and parse it as a JSON object, returning raw bytes and the parsed value.
pub(crate) fn read_receipt_json(
    repo: &Path,
    given: &Path,
    field: &str,
    flag: &str,
    label: &str,
) -> Result<(Vec<u8>, serde_json::Value), CliError> {
    let resolved = if given.is_file() {
        given.to_path_buf()
    } else {
        repo.join(given)
    };
    let meta = std::fs::metadata(&resolved).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!("{label} `{}` could not be read: {err}", given.display()),
            ),
            field,
        )
        .hint(atip::Hint::text(format!(
            "pass `{flag} <path>` pointing to a readable JSON object file"
        )))
    })?;
    if !meta.is_file() {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!("{label} `{}` is not a regular file", given.display()),
            ),
            field,
        ));
    }
    if meta.len() > MAX_RECEIPT_BYTES {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!(
                    "{label} `{}` exceeds {} bytes",
                    given.display(),
                    MAX_RECEIPT_BYTES
                ),
            ),
            field,
        ));
    }
    let bytes = std::fs::read(&resolved).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!("{label} `{}` could not be read: {err}", given.display()),
            ),
            field,
        )
    })?;
    let parsed: serde_json::Value = serde_json::from_slice(&bytes).map_err(|err| {
        at(
            refused(
                "WORK_FILE_INVALID",
                format!("{label} `{}` is not valid JSON: {err}", given.display()),
            ),
            field,
        )
        .hint(atip::Hint::text(format!(
            "write a valid JSON object {label} and pass its path with `{flag} <path>`"
        )))
    })?;
    if !parsed.is_object() {
        return Err(at(
            refused(
                "WORK_FILE_INVALID",
                format!("{label} `{}` must be a JSON object", given.display()),
            ),
            field,
        )
        .hint(atip::Hint::text(format!(
            "write a JSON object {label} and pass its path with `{flag} <path>`"
        ))));
    }
    Ok((bytes, parsed))
}

/// Validate a parsed JSON receipt against each configured Draft 2020-12 JSON Schema, returning
/// the primary schema path and digest when at least one schema is configured.
fn validate_against_schemas(
    repo: &Path,
    given: &Path,
    parsed: &serde_json::Value,
    schema_paths: &[&str],
    field: &str,
    flag: &str,
    label: &str,
) -> Result<(Option<String>, Option<String>), CliError> {
    let mut primary_schema: Option<String> = None;
    let mut primary_schema_sha256: Option<String> = None;
    for schema_path in schema_paths {
        let loaded = EvidenceSchema::load(repo, schema_path);
        let validator = loaded.compiled.map_err(|why| {
            refused(
                "CONFIG_INVALID",
                format!("configured receipt schema `{schema_path}` cannot be loaded: {why}"),
            )
            .hint(atip::Hint::text(
                "fix the schema path or Draft 2020-12 JSON Schema file and run `canon workflows check`",
            ))
        })?;
        if let Some(why) = mismatch(&validator, parsed) {
            return Err(at(
                refused(
                    "WORK_STAGE_RECEIPT_INVALID",
                    format!(
                        "{label} `{}` does not satisfy schema `{schema_path}`: {why}",
                        given.display()
                    ),
                ),
                field,
            )
            .hint(atip::Hint::text(format!(
                "fix the fields named above to satisfy `{schema_path}` and pass `{flag} <path>` again"
            ))));
        }
        if primary_schema.is_none() {
            primary_schema = Some((*schema_path).to_string());
            primary_schema_sha256 = loaded.digest;
        }
    }
    Ok((primary_schema, primary_schema_sha256))
}

/// Read, reject empty-shell JSON objects, validate against any configured Draft 2020-12 schema,
/// and SHA-256 seal a `--prior-art-receipt` JSON file for `canon works open` / `describe`.
pub(crate) fn read_and_validate_prior_art_receipt(
    repo: &Path,
    given: &Path,
    schema_paths: &[&str],
) -> Result<WorkReceipt, CliError> {
    let (bytes, parsed) = read_receipt_json(
        repo,
        given,
        "/priorArtReceipt",
        "--prior-art-receipt",
        "prior-art receipt",
    )?;
    if is_json_value_empty(&parsed) {
        return Err(at(
            refused(
                "WORK_STAGE_RECEIPT_INVALID",
                format!(
                    "prior-art receipt `{}` is empty: provide at least one non-empty field recording the prior-art search",
                    given.display()
                ),
            ),
            "/priorArtReceipt",
        )
        .hint(atip::Hint::text(
            "record the prior-art search query, sources checked, and findings in the JSON file, then pass `--prior-art-receipt <path>` again",
        )));
    }
    let (primary_schema, primary_schema_sha256) = validate_against_schemas(
        repo,
        given,
        &parsed,
        schema_paths,
        "/priorArtReceipt",
        "--prior-art-receipt",
        "prior-art receipt",
    )?;
    let digest = canon_model::sha256_digest(&bytes);
    Ok(WorkReceipt {
        path: given.to_string_lossy().to_string(),
        sha256: digest,
        schema: primary_schema,
        schema_sha256: primary_schema_sha256,
    })
}

/// Read, validate (`workId` cross-check + optional Draft 2020-12 schema), and SHA-256 seal a JSON receipt file,
/// returning both the sealed summary and the parsed JSON document.
fn read_and_validate_receipt_parsed(
    repo: &Path,
    work_id: &str,
    given: &Path,
    schema_paths: &[&str],
    field: &str,
) -> Result<(WorkReceipt, serde_json::Value), CliError> {
    let (bytes, parsed) = read_receipt_json(repo, given, field, "--receipt", "receipt")?;

    // Cross-check `workId` when present to prevent replaying another work's receipt.
    if let Some(obj) = parsed.as_object()
        && let Some(declared) = obj.get("workId")
    {
        let declared_str = declared.as_str().map_or_default(str::trim);
        if declared_str != work_id {
            return Err(at(
                refused(
                    "WORK_STAGE_RECEIPT_INVALID",
                    format!(
                        "receipt `{}` declares `workId` `{}` which does not match target work `{work_id}`",
                        given.display(),
                        if declared_str.is_empty() {
                            declared.to_string()
                        } else {
                            declared_str.to_string()
                        }
                    ),
                ),
                field,
            )
            .expected([work_id])
            .hint(atip::Hint::text(format!(
                "generate a receipt for work `{work_id}` (or set `workId` to `{work_id}`)"
            ))));
        }
    }

    let (primary_schema, primary_schema_sha256) = validate_against_schemas(
        repo,
        given,
        &parsed,
        schema_paths,
        field,
        "--receipt",
        "receipt",
    )?;

    let digest = canon_model::sha256_digest(&bytes);
    Ok((
        WorkReceipt {
            path: given.to_string_lossy().to_string(),
            sha256: digest,
            schema: primary_schema,
            schema_sha256: primary_schema_sha256,
        },
        parsed,
    ))
}

/// Read, validate (`workId` cross-check + optional Draft 2020-12 schema), and SHA-256 seal a JSON receipt file.
pub(crate) fn read_and_validate_receipt(
    repo: &Path,
    work_id: &str,
    given: &Path,
    schema_paths: &[&str],
    field: &str,
) -> Result<WorkReceipt, CliError> {
    read_and_validate_receipt_parsed(repo, work_id, given, schema_paths, field).map(|(r, _)| r)
}

/// Stage-receipt approval check deferred to `works hand` so error attribution stays on `works hand`.
pub(crate) struct PendingStageApproval {
    pub(crate) repo: std::path::PathBuf,
    pub(crate) stage_id: String,
    pub(crate) verifier_spec: String,
    pub(crate) parsed: serde_json::Value,
}

/// Validate and seal `--receipt` for `canon works hand` when the target stage declares
/// `require_receipt_schema`, a matching `require_receipt_schema_by_actor` rule, or `approval_verifier`
/// (or when `--receipt` was explicitly provided).
pub(crate) fn validate_hand_stage_receipt(
    place: &Place,
    found: &Found,
    target_stage: Option<&str>,
    receiver: &str,
    receipt_path: Option<&Path>,
) -> Result<(Option<WorkReceipt>, Option<PendingStageApproval>), CliError> {
    let repo_dir = stages::work_repo_path(place, found);
    let wf_config = crate::workflow::define::config(repo_dir)?;
    let matched_rule = found.work.opening().and_then(|(_, opening)| {
        let stage_id = target_stage.or_else(|| stages::active_stage_id(found, opening))?;
        stages::find_rule(&wf_config, opening, stage_id).map(|rule| (stage_id.to_string(), rule))
    });
    let required_schemas: Vec<String> = matched_rule
        .as_ref()
        .map_or_default(|(_, rule)| stages::required_receipt_schemas_for_actor(rule, receiver));
    let stage_verifier: Option<&str> = matched_rule
        .as_ref()
        .and_then(|(_, rule)| rule.approval_verifier.as_deref());

    if !required_schemas.is_empty() || stage_verifier.is_some() {
        let stage_name = matched_rule
            .as_ref()
            .map(|(id, _)| id.as_str())
            .or(target_stage)
            .unwrap_or("active");
        let Some(path) = receipt_path else {
            let requirement = if required_schemas.is_empty() {
                "carrying an externally verifiable approval reference".to_string()
            } else {
                format!("satisfying `{}`", required_schemas.join("`, `"))
            };
            return Err(at(
                refused(
                    "WORK_STAGE_INPUT_REQUIRED",
                    format!(
                        "stage `{stage_name}` of work {} for `{receiver}` requires `--receipt <path>` {requirement}",
                        found.id,
                    ),
                )
                .reason("WORK_STAGE_RECEIPT_MISSING"),
                "/receipt",
            )
            .hint(atip::Hint::text(
                "generate a JSON receipt for this stage and pass `--receipt <path>` to `canon works hand`",
            )));
        };
        let refs: Vec<&str> = required_schemas.iter().map(String::as_str).collect();
        let (sealed, parsed) =
            read_and_validate_receipt_parsed(repo_dir, &found.id, path, &refs, "/receipt")?;
        let pending = stage_verifier.map(|verifier_spec| PendingStageApproval {
            repo: repo_dir.to_path_buf(),
            stage_id: stage_name.to_string(),
            verifier_spec: verifier_spec.to_string(),
            parsed,
        });
        return Ok((Some(sealed), pending));
    }

    match receipt_path {
        Some(path) => Ok((
            Some(read_and_validate_receipt(
                repo_dir,
                &found.id,
                path,
                &[],
                "/receipt",
            )?),
            None,
        )),
        None => Ok((None, None)),
    }
}

/// Validate and seal `--receipt` for `canon works close` when any active `work_stages` profile declares
/// `require_close_receipt_schema` (or when `--receipt` was explicitly provided).
pub(crate) fn validate_close_receipt(
    place: &Place,
    found: &Found,
    opening: &WorkOpening,
    receipt_path: Option<&Path>,
) -> Result<Option<WorkReceipt>, CliError> {
    let repo_dir = stages::work_repo_path(place, found);
    let wf_config = crate::workflow::define::config(repo_dir)?;
    let mut required_schemas: Vec<String> = Vec::new();
    for (_, profile) in
        stages::active_profiles(&wf_config, opening.surface.as_deref(), opening.work_kind)
    {
        if let Some(schema) = &profile.require_close_receipt_schema
            && !required_schemas.contains(schema)
        {
            required_schemas.push(schema.clone());
        }
    }
    if !required_schemas.is_empty() {
        let Some(path) = receipt_path else {
            return Err(at(
                refused(
                    "WORK_STAGE_INPUT_REQUIRED",
                    format!(
                        "closing work {} requires `--receipt <path>` satisfying `{}`",
                        found.id,
                        required_schemas.join("`, `")
                    ),
                )
                .reason("WORK_STAGE_RECEIPT_MISSING"),
                "/receipt",
            )
            .hint(atip::Hint::text(format!(
                "generate a close receipt satisfying `{}` and pass `--receipt <path>` to `canon works close`",
                required_schemas[0]
            ))));
        };
        let refs: Vec<&str> = required_schemas.iter().map(String::as_str).collect();
        let sealed = read_and_validate_receipt(repo_dir, &found.id, path, &refs, "/receipt")?;
        return Ok(Some(sealed));
    }

    match receipt_path {
        Some(path) => Ok(Some(read_and_validate_receipt(
            repo_dir,
            &found.id,
            path,
            &[],
            "/receipt",
        )?)),
        None => Ok(None),
    }
}

/// Sealed receipt of the latest `works hand --stage <stage_id>` hand-over.
pub(crate) fn sealed_stage_receipt<'a>(
    found: &'a Found,
    stage_id: &str,
) -> Option<&'a WorkReceipt> {
    for event in found.work.events.iter().rev() {
        if let WorkContent::HandOver(hand) = &event.content
            && hand.stage.as_deref() == Some(stage_id)
        {
            return hand.receipt.as_ref();
        }
    }
    None
}

/// Whether the latest sealed receipt for `stage_id` names one of the schemas the claiming/receiving actor may hold the stage
/// with: the actor's own, one its entry lets it hold with, or the one of the stage, which is for every allowed actor.
pub(crate) fn sealed_stage_receipt_matches(
    found: &Found,
    stage_id: &str,
    accepted_schemas: &[&str],
) -> bool {
    accepted_schemas.is_empty()
        || sealed_stage_receipt(found, stage_id)
            .and_then(|receipt| receipt.schema.as_deref())
            .is_some_and(|sealed| accepted_schemas.contains(&sealed))
}

/// Number of internal entries/rounds into `stage_id` since the last human answer (`Ask` settled via `Settle`)
/// or advance to a later stage in the opening plan.
///
/// Resets to 0 whenever:
/// - a `WorkContent::Settle` settles a prior `WorkContent::Ask` (a person answered / requested revision), or
/// - a `WorkContent::HandOver` moves the work to a later stage (e.g. `mockup -> approval`, presented for review).
pub(crate) fn stage_round_count(found: &Found, opening: &WorkOpening, stage_id: &str) -> u32 {
    let target_idx = opening.stages.iter().position(|s| s.stage == stage_id);
    let mut count: u32 = u32::from(target_idx == Some(0));
    let mut ask_ids: BTreeSet<WorkEventId> = BTreeSet::new();

    for event in &found.work.events {
        match &event.content {
            WorkContent::Ask(_) => {
                ask_ids.insert(event.event_id);
            }
            WorkContent::Settle(settle) if ask_ids.contains(&settle.of) => {
                count = 0;
            }
            WorkContent::HandOver(hand) => {
                if let Some(hand_stage) = hand.stage.as_deref() {
                    if hand_stage == stage_id {
                        count = count.saturating_add(1);
                    } else if let (Some(t_idx), Some(h_idx)) = (
                        target_idx,
                        opening.stages.iter().position(|s| s.stage == hand_stage),
                    ) && h_idx > t_idx
                    {
                        count = 0;
                    }
                }
            }
            _ => {}
        }
    }
    count
}

/// Whether a person's `Ask` was settled (`WorkContent::Settle`) after the latest `HandOver` into `active_stage`.
/// Used to permit controlled backward rework (e.g. `approval -> mockup`) after a human revision decision.
pub(crate) fn has_human_answer_since_stage_entry(found: &Found, active_stage: &str) -> bool {
    let mut ask_ids: BTreeSet<WorkEventId> = BTreeSet::new();
    let mut settled_since_entry = false;
    for event in &found.work.events {
        match &event.content {
            WorkContent::Ask(_) => {
                ask_ids.insert(event.event_id);
            }
            WorkContent::HandOver(hand) if hand.stage.as_deref() == Some(active_stage) => {
                settled_since_entry = false;
            }
            WorkContent::Settle(settle) if ask_ids.contains(&settle.of) => {
                settled_since_entry = true;
            }
            _ => {}
        }
    }
    settled_since_entry
}

/// Enforce `WorkStageRule.max_rounds` on `canon works hand --stage <stage>`.
/// Refuses the `(max_rounds + 1)`-th internal round since the last human answer or forward advance,
/// printing the exact next command to escalate to the next stage (or close with `--non-convergence`).
pub(crate) fn require_hand_round_limit(
    place: &Place,
    found: &Found,
    target_stage: Option<&str>,
) -> Result<(), CliError> {
    let Some((_, opening)) = found.work.opening() else {
        return Ok(());
    };
    let Some(stage_id) = target_stage.or_else(|| stages::active_stage_id(found, opening)) else {
        return Ok(());
    };
    let repo_dir = stages::work_repo_path(place, found);
    let wf_config = crate::workflow::define::config(repo_dir)?;
    let Some(rule) = stages::find_rule(&wf_config, opening, stage_id) else {
        return Ok(());
    };
    let Some(max_rounds) = rule.max_rounds else {
        return Ok(());
    };
    let current = stage_round_count(found, opening, stage_id);
    if current < max_rounds {
        return Ok(());
    }

    let next_stage = opening
        .stages
        .iter()
        .position(|s| s.stage == stage_id)
        .and_then(|idx| opening.stages.get(idx + 1));

    let next_cmd = match next_stage {
        Some(next) => format!(
            "canon works hand {} --receiver {} --stage {} --file <brief>",
            found.id, next.owner, next.stage
        ),
        None => format!(
            "canon works close {} --non-convergence <gate> --attempts {current} --escalated-to <owner>",
            found.id
        ),
    };
    let msg = format!(
        "stage `{stage_id}` of work {} reached max_rounds ({current}/{max_rounds}) since the last human answer; cannot start another internal rework round",
        found.id
    );
    let hint = format!(
        "present the work with failure reasons via `{next_cmd}`, or record a human answer (`canon works ask` + `canon works settle`) to reset the counter"
    );
    Err(at(refused("WORK_STAGE_ROUND_CONFLICT", msg), "/stage").hint(atip::Hint::text(hint)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::is_json_value_empty;

    #[test]
    fn empty_shell_json_values_are_detected() {
        assert!(is_json_value_empty(&json!({})));
        assert!(is_json_value_empty(&json!({
            "query": "",
            "prior_art": [],
            "irrelevant_note": ""
        })));
        assert!(is_json_value_empty(&json!({
            "query": "   ",
            "prior_art": ["", null, {}],
            "nested": { "empty": [] }
        })));
        assert!(!is_json_value_empty(&json!({
            "query": "auth timeout",
            "prior_art": []
        })));
        assert!(!is_json_value_empty(&json!({ "checked": true })));
        assert!(!is_json_value_empty(&json!({ "matches": 0 })));
    }
}
