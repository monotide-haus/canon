//! `canon reviews surface`: surface-level review record creation and validation.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::{GateContext, GateCtx};
use canon_model::{
    ChangeId, Envelope, ProjectId, ProvenanceRef, RecordKind, Review, ReviewId, RoleId, SessionId,
    SubjectId, SurfaceFidelity, SurfaceReview, SurfaceVerdict,
};
use canon_policy::SchemaRegistry;
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::review::{
    collect_authoring_sessions, ensure_review_dir, same_review_kind, stored_review_id, ReviewEntry,
    ReviewReport,
};

/// Surface slug error for `canon reviews surface <NAME>`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SurfaceSlugError {
    #[error("`{0}` is not a surface slug: use lowercase letters, digits, and single hyphens (e.g. `onboarding`, `checkout-sheet`)")]
    Malformed(String),
}

/// `canon reviews surface <NAME>`'s value parser: kebab-case slug (`^[a-z0-9]+(-[a-z0-9]+)*$`).
pub fn parse_surface_slug(s: &str) -> Result<String, SurfaceSlugError> {
    let valid = !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(s.to_string())
    } else {
        Err(SurfaceSlugError::Malformed(s.to_string()))
    }
}

/// `--verdict`'s `clap` value parser on `reviews surface`.
pub fn surface_verdict_parser() -> impl clap::builder::TypedValueParser<Value = SurfaceVerdict> {
    crate::cli_error::closed_set(
        SurfaceVerdict::ALL
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        SurfaceVerdict::parse,
    )
}

/// `--fidelity`'s `clap` value parser on `reviews surface`.
pub fn surface_fidelity_parser() -> impl clap::builder::TypedValueParser<Value = SurfaceFidelity> {
    crate::cli_error::closed_set(
        SurfaceFidelity::ALL
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        SurfaceFidelity::parse,
    )
}

/// `canon reviews surface`'s arguments.
#[derive(Debug)]
pub struct SurfaceArgs {
    pub surface: String,
    pub subjects: Vec<SubjectId>,
    pub verdict: SurfaceVerdict,
    pub fidelity: SurfaceFidelity,
    pub exceptions: Vec<String>,
    pub code_scopes: Vec<String>,
    pub note: Option<String>,
    pub project_id: Option<ProjectId>,
    pub actor_id: String,
    pub rev: String,
    pub session_id: Option<SessionId>,
    pub reviewer_provider: Option<String>,
    pub reviewer_model: Option<String>,
    pub reviewer_harness: Option<String>,
    pub dropped_count: Option<u32>,
    pub clean_pass: bool,
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub json: bool,
}

/// `canon reviews surface` data.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSurfaceReport {
    #[serde(flatten)]
    pub report: ReviewReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    pub surface: String,
    pub subjects: Vec<String>,
    pub verdict: &'static str,
    pub fidelity: &'static str,
    pub meaning_digest: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subject_verdicts: BTreeMap<String, &'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_exempt_reason: Option<String>,
}

impl crate::reports::Report for ReviewSurfaceReport {}

fn parse_surface_exceptions(
    subjects: &[SubjectId],
    exceptions: &[String],
) -> Result<BTreeMap<SubjectId, SurfaceVerdict>, CliError> {
    let mut out = BTreeMap::new();
    for entry in exceptions {
        let Some((raw_subject, raw_verdict)) = entry.split_once('=') else {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` must be `<subject-id>=<pass|reject>`"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
            .hint(atip::Hint::text(
                "write `--except <subject-id>=pass` or `--except <subject-id>=reject` for a subject listed in `--subjects`",
            )));
        };
        let subject_id = SubjectId::parse(raw_subject).map_err(|e| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` has invalid subject id `{raw_subject}`: {e}"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
        })?;
        let verdict = SurfaceVerdict::parse(raw_verdict).map_err(|e| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` has invalid verdict `{raw_verdict}`: {e}"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
        })?;
        if !subjects.contains(&subject_id) {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "`--except {entry}` names subject `{}`, which is not in `--subjects`",
                    subject_id.as_str()
                ),
            )
            .reason("INVALID_VALUE")
            .field("/except")
            .hint(atip::Hint::text(
                "include the subject in `--subjects` or remove it from `--except`",
            )));
        }
        if out.insert(subject_id.clone(), verdict).is_some() {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "duplicate `--except` override for subject `{}`",
                    subject_id.as_str()
                ),
            )
            .reason("INVALID_VALUE")
            .field("/except"));
        }
    }
    Ok(out)
}

fn validate_surface_inputs(
    subjects: &[SubjectId],
    verdict: SurfaceVerdict,
    fidelity: SurfaceFidelity,
    exceptions: &[String],
    note: Option<&str>,
) -> Result<(BTreeMap<SubjectId, SurfaceVerdict>, Option<String>), CliError> {
    let overrides = parse_surface_exceptions(subjects, exceptions)?;
    let any_pass =
        verdict == SurfaceVerdict::Pass || overrides.values().any(|v| *v == SurfaceVerdict::Pass);
    if any_pass && fidelity == SurfaceFidelity::NotShown {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--verdict pass` (or `--except <subject>=pass`) cannot be paired with `--fidelity not-shown`: a surface that was not shown cannot pass review",
        )
        .reason("INVALID_VALUE")
        .field("/fidelity")
        .hint(atip::Hint::text(
            "use `--fidelity shown` (or `--fidelity partly` with `--note`) for a pass, or `--verdict reject` when the surface could not be shown",
        )));
    }
    let clean_note = match note {
        Some(raw) => {
            if raw.contains(['\n', '\r']) || raw.trim().is_empty() {
                return Err(crate::cli_error::refused(
                    "INPUT_INVALID",
                    "`--note` must be one non-blank line",
                )
                .reason("INVALID_VALUE")
                .field("/note"));
            }
            Some(raw.trim().to_string())
        }
        None => None,
    };
    if (verdict == SurfaceVerdict::Reject || fidelity != SurfaceFidelity::Shown)
        && clean_note.is_none()
    {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--note` is required when `--verdict` is `reject` or `--fidelity` is not `shown`",
        )
        .reason("VALIDATOR")
        .field("/note")
        .hint(atip::Hint::text(
            "add `--note \"<what was observed or missing>\"`",
        )));
    }
    Ok((overrides, clean_note))
}

/// Pure argument validation for `canon reviews surface` (invoked before touching the repository).
pub(crate) fn check_surface_args(
    args: &crate::cli::review::ReviewSurfaceArgs,
) -> Result<(), CliError> {
    validate_surface_inputs(
        &args.subjects,
        args.verdict,
        args.fidelity,
        &args.exceptions,
        args.note.as_deref(),
    )
    .map(|_| ())
}

/// `canon reviews surface <NAME>`: record a surface-level review covering one or more subjects.
pub fn run_surface(repo: &Path, args: &SurfaceArgs) -> u8 {
    const COMMAND: &str = "canon reviews surface";
    let (subject_verdicts, note) = match validate_surface_inputs(
        &args.subjects,
        args.verdict,
        args.fidelity,
        &args.exceptions,
        args.note.as_deref(),
    ) {
        Ok(valid) => valid,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let repo = resolve_repo_root(repo);
    if let Err(error) = crate::artifacts::storage_of(&repo) {
        return error.emit(COMMAND, args.json);
    }
    let project_id = match crate::inventory::resolve_project_id(
        &repo,
        args.project_id.as_ref(),
        "REVIEW_ARGUMENT_INVALID",
        COMMAND,
        args.json,
    ) {
        Ok(id) => id,
        Err(code) => return code,
    };
    let pin = match crate::git_rev::resolve_rev(&repo, &args.rev).and_then(|sha| {
        canon_model::Sha::parse(&sha).map_err(|e| {
            crate::cli_error::refused(
                "COMMIT_REQUIRED",
                format!(
                    "`{}` resolves to `{sha}`, which is not a 40-digit sha: {e}",
                    args.rev
                ),
            )
        })
    }) {
        Ok(sha) => sha,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let gate_ctx = GateCtx::from_repo(&repo);
    let gate_context = match GateContext::load(gate_ctx, &SchemaRegistry::load(), Utc::now()) {
        Ok(mut ctx) => {
            crate::inventory::overlay_stale_index(&mut ctx);
            ctx
        }
        Err(e) => return crate::read_cause::repo_error(e.to_string()).emit(COMMAND, args.json),
    };
    let mut unique_subjects: Vec<SubjectId> = Vec::with_capacity(args.subjects.len());
    for id in &args.subjects {
        if !unique_subjects.contains(id) {
            unique_subjects.push(id.clone());
        }
    }
    let latest_subjects = canon_gate::spec_coverage::latest_subjects(&gate_context);
    for id in &unique_subjects {
        if !latest_subjects.iter().any(|s| &s.subject_id == id) {
            return crate::cli_error::refused(
                "SUBJECT_NOT_FOUND",
                format!("subject `{}` does not exist", id.as_str()),
            )
            .field("/subjects")
            .hint(atip::Hint::text(
                "create the subject with `canon subjects create` or check existing ids with `canon status`",
            ))
            .emit(COMMAND, args.json);
        }
    }
    let mut changes: Vec<ChangeId> = Vec::new();
    for id in &unique_subjects {
        if let Some(subject) = latest_subjects.iter().find(|s| &s.subject_id == id) {
            for change in canon_gate::spec_coverage::subject_change_ids(&gate_context, subject) {
                if !changes.contains(&change) {
                    changes.push(change);
                }
            }
        }
    }
    let mut tolerance = Tolerance::of(&repo);
    let (tag, workflow_exempt_reason) = if args.workflow.is_none() && args.step.is_none() {
        let config = match crate::workflow::define::config(&repo) {
            Ok(cfg) => cfg,
            Err(error) => return error.emit(COMMAND, args.json),
        };
        if !config.required {
            (None, None)
        } else {
            let snapshot = canon_store::snapshot::Snapshot::new(&gate_context.ctx.ledger_root);
            let events = match crate::workflow::record::read_events(&repo, &snapshot) {
                Ok(events) => events,
                Err(error) => return error.emit(COMMAND, args.json),
            };
            let has_workflow_history = events.iter().any(|e| changes.contains(&e.change_id))
                || changes
                    .iter()
                    .any(|c| crate::workflow::commands::brief_workflow_tag(&repo, c).is_some());
            if !has_workflow_history {
                (
                    None,
                    Some("legacy-no-workflow-records: covered changes have no workflow events or brief workflow tags".to_string()),
                )
            } else {
                match crate::workflow::commands::check_tag(
                    &repo,
                    args.workflow.as_deref(),
                    args.step.as_deref(),
                    &changes,
                    &mut tolerance,
                ) {
                    Ok(tag) => (tag, None),
                    Err(error) => return error.emit(COMMAND, args.json),
                }
            }
        }
    } else {
        match crate::workflow::commands::check_tag(
            &repo,
            args.workflow.as_deref(),
            args.step.as_deref(),
            &changes,
            &mut tolerance,
        ) {
            Ok(tag) => (tag, None),
            Err(error) => return error.emit(COMMAND, args.json),
        }
    };
    let passing_subjects: Vec<&SubjectId> = unique_subjects
        .iter()
        .filter(|id| {
            subject_verdicts.get(*id).copied().unwrap_or(args.verdict) == SurfaceVerdict::Pass
        })
        .collect();
    if !passing_subjects.is_empty() {
        if let Some(reviewer_session) = &resolved_session {
            let indexed = canon_gate::spec_coverage::all_scenarios(&gate_context);
            let mut target_scenarios = Vec::new();
            let mut passing_changes = Vec::new();
            for id in &passing_subjects {
                target_scenarios.extend(canon_gate::spec_coverage::subject_scenarios(
                    &gate_context,
                    id,
                ));
                if let Some(subject) = latest_subjects.iter().find(|s| &s.subject_id == *id) {
                    for change in
                        canon_gate::spec_coverage::subject_change_ids(&gate_context, subject)
                    {
                        if !passing_changes.contains(&change) {
                            passing_changes.push(change);
                        }
                    }
                }
            }
            let mut blocked_sessions =
                collect_authoring_sessions(&repo, &gate_context, None, &target_scenarios, &indexed);
            for change in &passing_changes {
                blocked_sessions.extend(collect_authoring_sessions(
                    &repo,
                    &gate_context,
                    Some(change),
                    &[],
                    &indexed,
                ));
            }
            if blocked_sessions.contains(reviewer_session.id.as_str()) {
                return crate::cli_error::refused(
                    "REVIEW_DENIED",
                    format!(
                        "session `{}` attested evidence or authored a brief for a subject covered by surface `{}`; a passing surface review must come from an independent session",
                        reviewer_session.id.as_str(),
                        args.surface
                    ),
                )
                .reason("SELF_REVIEW")
                .hint(atip::Hint::text(
                    "have an independent reviewer in a separate session run `canon reviews surface`",
                ))
                .emit(COMMAND, args.json);
            }
        }
    }
    let meaning_digest = canon_gate::exception_status::compute_surface_meaning_digest(
        &gate_context,
        &repo,
        &unique_subjects,
    );
    let mut code_scopes: Vec<String> = Vec::new();
    for scope in &args.code_scopes {
        let trimmed = scope.trim();
        if !trimmed.is_empty() && !code_scopes.iter().any(|s| s == trimmed) {
            code_scopes.push(trimmed.to_string());
        }
    }
    let surface_payload = SurfaceReview {
        surface: args.surface.clone(),
        subjects: unique_subjects.clone(),
        verdict: args.verdict,
        subject_verdicts: subject_verdicts.clone(),
        fidelity: args.fidelity,
        meaning_digest: meaning_digest.clone(),
        code_scopes: code_scopes.clone(),
        note: note.clone(),
        workflow_exempt_reason: workflow_exempt_reason.clone(),
    };
    let reviewer_role = RoleId::parse("reviewer").expect("`reviewer` is a role id");
    let mut actor = crate::role::attributed(&args.actor_id, Some(&reviewer_role), None);
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    let authority = crate::authority::for_policy(&repo);
    let mut review = Review::for_surface(
        Envelope::current(RecordKind::Review, Utc::now(), actor)
            .with_authority(authority)
            .with_activity(canon_model::envelope::RecordActivity::ChangeReview),
        project_id,
        &args.actor_id,
        pin.as_str(),
        ProvenanceRef::OriginalSpecRef(format!("surface:{}", args.surface)),
        surface_payload,
    )
    .with_review_id(ReviewId::new());
    review.commit_defaulted = crate::served::filled_commit(&args.rev);
    review.reviewer_provider.clone_from(&args.reviewer_provider);
    review.reviewer_model.clone_from(&args.reviewer_model);
    review.reviewer_harness.clone_from(&args.reviewer_harness);
    review.dropped_count = args.dropped_count;
    review.clean_pass = args.clean_pass;
    if let Some((workflow, step)) = &tag {
        review = review.with_workflow_tag(workflow, step);
    }

    let ledger_root = &gate_context.ctx.ledger_root;
    let body = serde_json::to_value(&review).expect("a Review always serializes");
    let same_subject = |stored: &serde_json::Value| {
        stored.get("project_id") == body.get("project_id")
            && stored.get("reviewer") == body.get("reviewer")
            && stored.get("surface").and_then(|s| s.get("surface"))
                == body.get("surface").and_then(|s| s.get("surface"))
            && same_review_kind(stored, &body)
    };
    let repeat = crate::retry::repeats_latest(
        ledger_root,
        None,
        RecordKind::Review,
        &body,
        same_subject,
        None,
    );
    let subject_strings: Vec<String> = unique_subjects
        .iter()
        .map(|id| id.as_str().to_string())
        .collect();
    let verdict_strings: BTreeMap<String, &'static str> = subject_verdicts
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.as_str()))
        .collect();
    let scope = crate::next::Scope::Repo;
    let build_report = |entry: ReviewEntry, review_id: Option<String>| ReviewSurfaceReport {
        report: ReviewReport {
            outcome: "signed",
            reviews: vec![entry],
            blobs_stored: 0,
        },
        review_id,
        surface: args.surface.clone(),
        subjects: subject_strings.clone(),
        verdict: args.verdict.as_str(),
        fidelity: args.fidelity.as_str(),
        meaning_digest: meaning_digest.clone(),
        code_scopes: code_scopes.clone(),
        subject_verdicts: verdict_strings.clone(),
        note: note.clone(),
        workflow_exempt_reason: workflow_exempt_reason.clone(),
    };
    if let Some(existing) = repeat {
        let stored_id = stored_review_id(ledger_root, &existing);
        crate::say!(
            args.json,
            "{COMMAND}: unchanged — an identical surface review of {} is already {}; nothing written",
            args.surface,
            existing.describe()
        );
        let entry = ReviewEntry {
            location: existing.committed,
            deduped: None,
            scenario_id: Some(args.surface.clone()),
            review_id: stored_id.clone(),
            unchanged: Some(true),
        };
        crate::json_out::mark_unchanged();
        crate::next::finish(
            &repo,
            "reviews surface",
            &scope,
            false,
            args.json,
            &build_report(entry, stored_id),
        );
        return 0;
    }
    review.envelope.advisory = tolerance.mark();
    if let Err(error) = ensure_review_dir(ledger_root) {
        return error.emit(COMMAND, args.json);
    }
    let receipt = match GitTier::new(ledger_root).write(&review) {
        Ok(receipt) => receipt,
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e.to_string())
                .hint(atip::Hint::text(crate::served::operators(
                    "check that the path is writable and the disk has room, then run the command again",
                )))
                .emit(COMMAND, args.json);
        }
    };
    tolerance.say(COMMAND);
    let review_id = review.review_id.map(|id| id.to_string());
    crate::say!(
        args.json,
        "{COMMAND}: {} ({}) — {}; surface review of {} ({}, fidelity {}) covering [{}] at {meaning_digest}; review id {}",
        crate::served::wrote(&receipt.location),
        if receipt.deduped { "deduped" } else { "new" },
        crate::write_mode::DIRECT,
        args.surface,
        args.verdict.as_str(),
        args.fidelity.as_str(),
        subject_strings.join(", "),
        review_id.as_deref().unwrap_or_default(),
    );
    let entry = ReviewEntry {
        location: Some(receipt.location),
        deduped: Some(receipt.deduped),
        scenario_id: Some(args.surface.clone()),
        review_id: review_id.clone(),
        unchanged: None,
    };
    crate::next::finish(
        &repo,
        "reviews surface",
        &scope,
        false,
        args.json,
        &build_report(entry, review_id),
    );
    0
}
