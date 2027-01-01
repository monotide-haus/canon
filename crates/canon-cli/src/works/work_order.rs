//! Mechanical work-order authorization gate (`require_work_order`) for `canon works open`,
//! `works describe`, and `works hand` (0.85).
//!
//! When a matched `workflows.work_stages.<profile>` (or a target `stages[]` entry on `works hand`)
//! declares `require_work_order`, the caller must supply `--commissioned-by <actor>` (and
//! `--order-ref <ref>` when `require_ref: true` or `require_schema` is set). The gate checks:
//! - `allowed_commissioners` (anchored full-string regexes);
//! - `forbid_self_commission` (rejecting the opener, assigned stage owners, and non-review
//!   deliverable performers on open/describe, or the target receiver on hand-over);
//! - `require_ref` and optional Draft 2020-12 JSON Schema validation on `--order-ref <path>`.

use std::path::Path;

use canon_model::files::canon_yaml::WorkOrderRule;
use canon_model::work_event::{Assignment, Deliverable, WorkKind, WorkStageAssignment};

use super::arguments::at;
use super::find::Found;
use super::place::Place;
use super::stages;
use crate::cli_error::{CliError, refused};
use crate::workflow::define::Config;

/// Stateless checks on `--commissioned-by` and `--order-ref`.
pub(crate) fn check_args(
    commissioned_by: Option<&str>,
    order_ref: Option<&str>,
) -> Result<(), CliError> {
    if let Some(commissioner) = commissioned_by {
        if commissioner.trim().is_empty() {
            return Err(at(
                refused("INPUT_INVALID", "`--commissioned-by` must not be empty"),
                "/commissionedBy",
            ));
        }
        crate::scaffold::one_line("commissioned-by", commissioner)?;
    }
    if let Some(order_ref) = order_ref {
        if order_ref.trim().is_empty() {
            return Err(at(
                refused("INPUT_INVALID", "`--order-ref` must not be empty"),
                "/orderRef",
            ));
        }
        crate::scaffold::one_line("order-ref", order_ref)?;
    }
    Ok(())
}

/// Validate profile-level `require_work_order` rules on `canon works open` / `works describe`.
#[expect(
    clippy::too_many_arguments,
    reason = "work-order validation checks opener, stage owners, deliverables, and order flags together"
)]
pub(crate) fn validate_open(
    repo: &Path,
    wf_config: &Config,
    surface: Option<&str>,
    kind: WorkKind,
    opener: &str,
    stage_owners: &[WorkStageAssignment],
    deliverables: &[Assignment],
    commissioned_by: Option<&str>,
    order_ref: Option<&str>,
) -> Result<(), CliError> {
    let profiles = stages::active_profiles(wf_config, surface, kind);
    if profiles.is_empty() {
        return Ok(());
    }
    let mut executors: Vec<&str> = vec![opener];
    for assignment in stage_owners {
        if !executors
            .iter()
            .any(|e| e.eq_ignore_ascii_case(&assignment.owner))
        {
            executors.push(assignment.owner.as_str());
        }
    }
    for assignment in deliverables {
        if assignment.row != Deliverable::Review
            && let Some(performer) = assignment.performer.as_deref()
            && !executors.iter().any(|e| e.eq_ignore_ascii_case(performer))
        {
            executors.push(performer);
        }
    }
    for (profile_name, profile) in profiles {
        if let Some(rule) = &profile.require_work_order {
            enforce_rule(
                repo,
                &format!("work stage profile `{profile_name}`"),
                rule,
                &executors,
                commissioned_by,
                order_ref,
            )?;
        }
    }
    Ok(())
}

/// Validate stage-level `require_work_order` rules on `canon works hand`.
pub(crate) fn validate_hand(
    place: &Place,
    found: &Found,
    target_stage: Option<&str>,
    receiver: &str,
    commissioned_by: Option<&str>,
    order_ref: Option<&str>,
) -> Result<(), CliError> {
    let Some(stage_id) = target_stage else {
        return Ok(());
    };
    let Some((_, opening)) = found.work.opening() else {
        return Ok(());
    };
    let repo_dir = stages::work_repo_path(place, found);
    let wf_config = crate::workflow::define::config(repo_dir)?;
    let profiles = stages::active_profiles(&wf_config, opening.surface.as_deref(), opening.work_kind);
    for (profile_name, profile) in profiles {
        for stage in &profile.stages {
            if stage.id == stage_id
                && let Some(rule) = &stage.require_work_order
            {
                enforce_rule(
                    repo_dir,
                    &format!("stage `{stage_id}` of profile `{profile_name}`"),
                    rule,
                    &[receiver],
                    commissioned_by,
                    order_ref,
                )?;
            }
        }
    }
    Ok(())
}

fn validate_order_ref_schema(
    repo: &Path,
    given: &Path,
    schema_path: &str,
) -> Result<(), CliError> {
    let (_, parsed) = super::stage_receipt::read_receipt_json(
        repo,
        given,
        "/orderRef",
        "--order-ref",
        "work-order document",
    )
    .map_err(|err| {
        at(
            refused("WORK_ORDER_INVALID", err.message().to_string()),
            "/orderRef",
        )
        .hint(atip::Hint::text(
            "pass `--order-ref <path>` pointing to a readable JSON object file satisfying the configured schema",
        ))
    })?;
    if super::stage_receipt::is_json_value_empty(&parsed) {
        return Err(at(
            refused(
                "WORK_ORDER_INVALID",
                format!("work-order document `{}` is empty", given.display()),
            ),
            "/orderRef",
        ));
    }
    let loaded = crate::workflow::evidence_schema::EvidenceSchema::load(repo, schema_path);
    let validator = loaded.compiled.map_err(|why| {
        refused(
            "CONFIG_INVALID",
            format!("configured work-order schema `{schema_path}` cannot be loaded: {why}"),
        )
    })?;
    if let Some(why) = crate::workflow::evidence_schema::mismatch(&validator, &parsed) {
        return Err(at(
            refused(
                "WORK_ORDER_INVALID",
                format!(
                    "work-order document `{}` does not satisfy schema `{schema_path}`: {why}",
                    given.display()
                ),
            ),
            "/orderRef",
        )
        .hint(atip::Hint::text(format!(
            "fix the fields named above to satisfy `{schema_path}` and pass `--order-ref <path>` again"
        ))));
    }
    Ok(())
}

fn actor_matches_any(actor: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pat| regex::Regex::new(&format!("^(?:{pat})$")).is_ok_and(|re| re.is_match(actor)))
}

fn enforce_rule(
    repo: &Path,
    scope: &str,
    rule: &WorkOrderRule,
    executors: &[&str],
    commissioned_by: Option<&str>,
    order_ref: Option<&str>,
) -> Result<(), CliError> {
    let Some(commissioner) = commissioned_by.map(str::trim).filter(|s| !s.is_empty()) else {
        let allowed_hint = if rule.allowed_commissioners.is_empty() {
            String::new()
        } else {
            format!(" (allowed: {})", rule.allowed_commissioners.join(", "))
        };
        let mut err = at(
            refused(
                "WORK_ORDER_REQUIRED",
                format!(
                    "{scope} requires a commissioning work order (`--commissioned-by <actor>`){allowed_hint}"
                ),
            ),
            "/commissionedBy",
        )
        .hint(atip::Hint::text(if rule.require_ref || rule.require_schema.is_some() {
            "pass `--commissioned-by <actor> --order-ref <ref>` naming the commissioning authority and order reference"
        } else {
            "pass `--commissioned-by <actor>` naming who commissioned this work"
        }));
        if !rule.allowed_commissioners.is_empty() {
            err = err.expected(rule.allowed_commissioners.iter().map(String::as_str));
        }
        return Err(err);
    };
    if !rule.allowed_commissioners.is_empty()
        && !actor_matches_any(commissioner, &rule.allowed_commissioners)
    {
        return Err(at(
            refused(
                "WORK_ORDER_INVALID",
                format!(
                    "`--commissioned-by {commissioner}` is not an allowed commissioner for {scope}"
                ),
            ),
            "/commissionedBy",
        )
        .expected(rule.allowed_commissioners.iter().map(String::as_str))
        .hint(atip::Hint::text(format!(
            "pass `--commissioned-by <actor>` matching one of: {}",
            rule.allowed_commissioners.join(" | ")
        ))));
    }
    if rule.forbid_self_commission
        && let Some(matched) = executors
            .iter()
            .find(|ex| ex.eq_ignore_ascii_case(commissioner))
    {
        return Err(at(
            refused(
                "WORK_ORDER_INVALID",
                format!(
                    "`--commissioned-by {commissioner}` cannot self-commission work for {scope} (matches executor `{matched}`)"
                ),
            ),
            "/commissionedBy",
        )
        .hint(atip::Hint::text(
            "obtain an explicit work order from a commissioning actor distinct from the opener, stage owners, and performers",
        )));
    }
    let needs_ref = rule.require_ref || rule.require_schema.is_some();
    if needs_ref {
        let Some(reference) = order_ref.map(str::trim).filter(|s| !s.is_empty()) else {
            return Err(at(
                refused(
                    "WORK_ORDER_REQUIRED",
                    format!("{scope} requires a work-order reference (`--order-ref <ref>`)"),
                ),
                "/orderRef",
            )
            .hint(atip::Hint::text(
                "pass `--order-ref <ref>` citing the commissioning ticket, message, or order document",
            )));
        };
        if let Some(schema_path) = rule.require_schema.as_deref() {
            validate_order_ref_schema(repo, Path::new(reference), schema_path)?;
        }
    }
    Ok(())
}
