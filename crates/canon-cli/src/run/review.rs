//! `canon reviews` — the handlers of the group.

use super::record_role;
use crate::cli::review::{
    ReviewBriefArgs, ReviewChangeArgs, ReviewCommand, ReviewOptions, ReviewScenarioArgs,
    ReviewSurfaceArgs,
};
use canon_model::{ChangeId, ScenarioId};
use std::process::ExitCode;

pub fn run(cmd: ReviewCommand) -> ExitCode {
    match cmd {
        ReviewCommand::Scenario(ReviewScenarioArgs {
            scenario_ids,
            review,
            ..
        }) => run_review("canon reviews scenario", scenario_ids, None, review),
        ReviewCommand::Change(ReviewChangeArgs {
            change_id, review, ..
        }) => run_review("canon reviews change", Vec::new(), Some(change_id), review),
        ReviewCommand::Brief(ReviewBriefArgs {
            change_id,
            project_id,
            actor_id,
            round,
            verdict,
            digest,
            rev,
            escalation,
            session_id,
            reviewer_provider,
            reviewer_model,
            reviewer_harness,
            dropped_count,
            clean_pass,
            workflow_tag,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::review::run_brief(
            &repo,
            &crate::review::PlanArgs {
                project_id,
                change: change_id,
                actor_id,
                round,
                verdict,
                digest,
                rev,
                escalation,
                session_id,
                reviewer_provider,
                reviewer_model,
                reviewer_harness,
                dropped_count,
                clean_pass,
                workflow: workflow_tag.workflow,
                step: workflow_tag.step,
                json,
            },
        )),
        ReviewCommand::Surface(ReviewSurfaceArgs {
            surface,
            subjects,
            verdict,
            fidelity,
            exceptions,
            code_scopes,
            note,
            project_id,
            actor_id,
            rev,
            session_id,
            reviewer_provider,
            reviewer_model,
            reviewer_harness,
            dropped_count,
            clean_pass,
            workflow_tag,
            repo,
            json,
            ..
        }) => ExitCode::from(crate::review::run_surface(
            &repo,
            &crate::review::SurfaceArgs {
                surface,
                subjects,
                verdict,
                fidelity,
                exceptions,
                code_scopes,
                note,
                project_id,
                actor_id,
                rev,
                session_id,
                reviewer_provider,
                reviewer_model,
                reviewer_harness,
                dropped_count,
                clean_pass,
                workflow: workflow_tag.workflow,
                step: workflow_tag.step,
                json,
            },
        )),
    }
}

/// Both leaves: `--actor` is the reviewer, so the record's `reviewer` and
/// its actor are the same id.
fn run_review(
    command: &str,
    scenario_ids: Vec<ScenarioId>,
    change: Option<ChangeId>,
    options: ReviewOptions,
) -> ExitCode {
    let ReviewOptions {
        project_id,
        actor_id,
        rev,
        upstream_ref,
        original_spec_ref,
        role,
        session_id,
        review_outcome,
        reviewer_provider,
        reviewer_model,
        reviewer_harness,
        artifacts,
        max_artifact_mib,
        dropped_count,
        clean_pass,
        workflow_tag,
        repo,
        json,
    } = options;
    let role = match record_role(role, &repo, command, json) {
        Ok(role) => role,
        Err(code) => return code,
    };
    let root = crate::context::resolve_repo_root(&repo);
    let project_id = match crate::inventory::resolve_project_id(
        &root,
        project_id.as_ref(),
        "REVIEW_ARGUMENT_INVALID",
        command,
        json,
    ) {
        Ok(id) => id,
        Err(code) => return ExitCode::from(code),
    };
    ExitCode::from(crate::review::run_add(
        &repo,
        &crate::review::ReviewAddArgs {
            project_id,
            scenario_ids,
            change,
            reviewer: actor_id.clone(),
            rev: rev.rev,
            upstream_ref,
            original_spec_ref,
            actor_id,
            role,
            session_id,
            outcome: review_outcome,
            reviewer_provider,
            reviewer_model,
            reviewer_harness,
            artifacts,
            max_artifact_mib,
            dropped_count,
            clean_pass,
            workflow: workflow_tag.workflow,
            step: workflow_tag.step,
            json,
        },
    ))
}
