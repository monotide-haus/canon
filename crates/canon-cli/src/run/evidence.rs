//! `canon evidence` — the handlers of the group.

use super::record_role;
use crate::cli::evidence::{
    EvidenceAddArgs, EvidenceApprovalPayloadArgs, EvidenceAuditArgs, EvidenceCommand,
};
use crate::cli_error::CliErrorExt as _;
use canon_model::ProjectId;
use std::path::Path;
use std::process::ExitCode;

/// `--project` of a leaf that needs a spec root (D1): the one given, else
/// the only root `canon.yaml` configures.
fn project_for(
    repo: &Path,
    given: Option<ProjectId>,
    command: &str,
    json: bool,
) -> Result<ProjectId, ExitCode> {
    let repo = crate::context::resolve_repo_root(repo);
    crate::inventory::resolve_project_id(
        &repo,
        given.as_ref(),
        "EVIDENCE_ARGUMENT_REQUIRED",
        command,
        json,
    )
    .map_err(ExitCode::from)
}

pub fn run(cmd: EvidenceCommand) -> ExitCode {
    match cmd {
        EvidenceCommand::AddAll(args) => run(EvidenceCommand::Add(args.into_add())),
        EvidenceCommand::ApprovalPayload(EvidenceApprovalPayloadArgs {
            task_id,
            project_id,
            scenario_id,
            run_id,
            rev,
            surface_ref,
            approver,
            approval_at,
            meaning,
            fingerprint,
            repo,
            json,
        }) => {
            let project_id = match (&scenario_id, project_id) {
                (Some(_), given) => {
                    match project_for(&repo, given, "canon evidence approval-payload", json) {
                        Ok(id) => Some(id),
                        Err(code) => return code,
                    }
                }
                (None, given) => given,
            };
            let commit = match crate::git_rev::bind(&repo, &rev.rev) {
                Ok(commit) => commit,
                Err(error) => {
                    return ExitCode::from(error.emit("canon evidence approval-payload", json));
                }
            };
            ExitCode::from(crate::evidence::run_approval_payload(
                &repo,
                &crate::evidence::ApprovalPayloadArgs {
                    task_id,
                    scenario_id,
                    project_id,
                    run_id,
                    artifact_sha: commit.sha,
                    surface_ref,
                    approval_by: approver,
                    approval_at,
                    meaning,
                    fingerprint,
                    json,
                },
            ))
        }
        EvidenceCommand::Add(EvidenceAddArgs {
            task_id,
            project_id,
            class,
            evidence_ref,
            verification,
            validation,
            summary,
            command_result,
            scenario_id,
            run_id,
            surface_ref,
            actor_id,
            role,
            session_id,
            approver,
            approval_role,
            signature_file,
            approval_at,
            approval_meaning,
            fingerprint,
            idempotency_key,
            rev,
            artifacts,
            reports,
            report_cases,
            test_file,
            proof,
            environment,
            check_kind,
            check_tool,
            model_path,
            check_property,
            check_theorem,
            check_samples,
            check_max_steps,
            check_seed,
            check_bound,
            check_axioms,
            check_assumptions,
            check_replay_ref,
            all_scenarios,
            from_ci,
            max_artifact_mib,
            override_reason,
            workflow_tag,
            promote,
            repo,
            json,
            ..
        }) => {
            let kind = class.unwrap_or_else(|| "test-run".to_string());
            let evidence_ref = evidence_ref.unwrap_or_else(|| {
                reports
                    .iter()
                    .map(|(_, path)| path.display().to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            });
            let project_id = if scenario_id.is_some() || all_scenarios {
                match project_for(&repo, project_id, "canon evidence add", json) {
                    Ok(id) => Some(id),
                    Err(code) => return code,
                }
            } else {
                project_id
            };
            let role = match record_role(role, &repo, "canon evidence add", json) {
                Ok(role) => role,
                Err(code) => return code,
            };
            let commit = match crate::git_rev::bind(&repo, &rev.rev) {
                Ok(commit) => commit,
                Err(error) => return ExitCode::from(error.emit("canon evidence add", json)),
            };
            ExitCode::from(crate::evidence::run_add(
                &repo,
                &crate::evidence::EvidenceArgs {
                    task_id,
                    project_id,
                    kind,
                    evidence_ref,
                    verification,
                    validation,
                    summary,
                    command_result,
                    scenario_id,
                    run_id,
                    surface_ref,
                    actor_id,
                    role,
                    session_id,
                    approval_by: approver,
                    approval_role,
                    approval_signature_file: signature_file,
                    approval_at,
                    approval_meaning,
                    fingerprint,
                    idempotency_key,
                    commit,
                    artifacts,
                    reports,
                    report_cases,
                    test_file,
                    proof,
                    environment,
                    check: crate::evidence::EvidenceCheckInput {
                        kind: check_kind,
                        tool: check_tool,
                        model_path,
                        property: check_property,
                        theorem: check_theorem,
                        samples: check_samples,
                        max_steps: check_max_steps,
                        seed: check_seed,
                        bound: check_bound,
                        axioms: check_axioms,
                        assumptions: check_assumptions,
                        replay_ref: check_replay_ref,
                    },
                    all_scenarios,
                    from_ci,
                    max_artifact_mib,
                    evaluator_id: None,
                    evaluator_version: None,
                    evaluator_digest: None,
                    audit_result: None,
                    override_reason,
                    workflow: workflow_tag.workflow,
                    step: workflow_tag.step,
                    promote: promote.flag(),
                    json,
                },
            ))
        }
        EvidenceCommand::Audit(EvidenceAuditArgs {
            scenario_id,
            project_id,
            evidence_ref,
            summary,
            command_result,
            run_id,
            actor_id,
            role,
            session_id,
            rev,
            artifacts,
            reports,
            report_cases,
            max_artifact_mib,
            evaluator_id,
            evaluator_version,
            evaluator_digest,
            audit_result,
            override_reason,
            promote,
            repo,
            json,
            ..
        }) => {
            let project_id = match project_for(&repo, project_id, "canon evidence audit", json) {
                Ok(id) => Some(id),
                Err(code) => return code,
            };
            let role = match record_role(role, &repo, "canon evidence audit", json) {
                Ok(role) => role,
                Err(code) => return code,
            };
            let commit = match crate::git_rev::bind(&repo, &rev.rev) {
                Ok(commit) => commit,
                Err(error) => return ExitCode::from(error.emit("canon evidence audit", json)),
            };
            ExitCode::from(crate::evidence::run_add(
                &repo,
                &crate::evidence::EvidenceArgs {
                    task_id: None,
                    project_id,
                    kind: crate::evidence::AUDIT_KIND.to_string(),
                    evidence_ref,
                    verification: None,
                    validation: None,
                    summary,
                    command_result,
                    scenario_id: Some(scenario_id),
                    run_id,
                    surface_ref: Vec::new(),
                    actor_id,
                    role,
                    session_id,
                    approval_by: None,
                    approval_role: None,
                    approval_signature_file: None,
                    approval_at: None,
                    approval_meaning: "approval".to_string(),
                    fingerprint: None,
                    idempotency_key: None,
                    commit,
                    artifacts,
                    reports,
                    report_cases,
                    test_file: None,
                    proof: None,
                    environment: None,
                    check: crate::evidence::EvidenceCheckInput::default(),
                    all_scenarios: false,
                    from_ci: false,
                    max_artifact_mib,
                    evaluator_id: Some(evaluator_id),
                    evaluator_version: Some(evaluator_version),
                    evaluator_digest: Some(evaluator_digest),
                    audit_result: Some(audit_result),
                    override_reason,
                    workflow: None,
                    step: None,
                    promote: promote.flag(),
                    json,
                },
            ))
        }
    }
}
