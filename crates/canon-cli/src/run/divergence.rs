//! `canon divergences` — the handlers of the group.

use super::record_role;
use crate::cli::divergence::{
    DivergenceAcceptArgs, DivergenceAddArgs, DivergenceCliCommand, DivergenceDeferArgs,
    DivergenceListArgs, DivergenceResolveArgs,
};
use crate::cli_error::CliErrorExt as _;
use canon_model::ProjectId;
use canon_model::RoleId;
use std::path::Path;
use std::process::ExitCode;

/// `--project` of a divergence leaf (D1): the one given, else the only
/// spec root `canon.yaml` configures.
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
        "DIVERGENCE_ARGUMENT_INVALID",
        command,
        json,
    )
    .map_err(ExitCode::from)
}

pub fn run(cmd: DivergenceCliCommand) -> ExitCode {
    match cmd {
        DivergenceCliCommand::Add(args) => run_divergence_add(args),
        DivergenceCliCommand::Resolve(DivergenceResolveArgs {
            project_id,
            scenario_id,
            rev,
            round,
            detail,
            actor_id,
            session,
            role,
            repo,
            json,
            ..
        }) => {
            let role = match record_role(role, &repo, "canon divergences resolve", json) {
                Ok(role) => role,
                Err(code) => return code,
            };
            let project_id = match project_for(&repo, project_id, "canon divergences resolve", json)
            {
                Ok(id) => id,
                Err(code) => return code,
            };
            let commit = match crate::git_rev::bind(&repo, &rev.rev) {
                Ok(commit) => commit,
                Err(error) => return ExitCode::from(error.emit("canon divergences resolve", json)),
            };
            ExitCode::from(crate::divergence::run_resolve(
                crate::divergence::CommitArgs {
                    repo: &repo,
                    project_id: &project_id,
                    scenario_id: &scenario_id,
                    commit: &commit,
                    round,
                    reviewer: &actor_id,
                    detail: detail.as_deref().unwrap_or_default(),
                    actor_id: &actor_id,
                    role: &role,
                    session: session.session_id.as_ref(),
                    json,
                },
            ))
        }
        DivergenceCliCommand::Defer(DivergenceDeferArgs {
            project_id,
            scenario_id,
            rev,
            round,
            reason,
            expiry,
            actor_id,
            session,
            role,
            repo,
            json,
            ..
        }) => {
            let role = match record_role(role, &repo, "canon divergences defer", json) {
                Ok(role) => role,
                Err(code) => return code,
            };
            let project_id = match project_for(&repo, project_id, "canon divergences defer", json) {
                Ok(id) => id,
                Err(code) => return code,
            };
            let commit = match crate::git_rev::bind(&repo, &rev.rev) {
                Ok(commit) => commit,
                Err(error) => return ExitCode::from(error.emit("canon divergences defer", json)),
            };
            ExitCode::from(crate::divergence::run_defer(
                crate::divergence::CommitArgs {
                    repo: &repo,
                    project_id: &project_id,
                    scenario_id: &scenario_id,
                    commit: &commit,
                    round,
                    reviewer: &actor_id,
                    detail: "",
                    actor_id: &actor_id,
                    role: &role,
                    session: session.session_id.as_ref(),
                    json,
                },
                &reason,
                expiry,
            ))
        }
        DivergenceCliCommand::Accept(DivergenceAcceptArgs {
            project_id,
            scenario_ids,
            reason,
            tracking,
            expiry,
            actor_id,
            role,
            session_id,
            judgment,
            evidence_role,
            relayed_via,
            relay_ref,
            approver,
            note,
            repo,
            json,
            ..
        }) => {
            let ids: Vec<String> = scenario_ids.iter().map(ToString::to_string).collect();
            let call = format!(
                "canon divergences accept {} --actor <their name> --session <their session> --reason \"<why>\" --tracking <ISSUE_URL>",
                ids.join(" ")
            );
            let relay_call = format!(
                "canon divergences accept {} --actor <your actor id> --session <your session> --reason \"<why>\" --tracking <ISSUE_URL> --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source>",
                ids.join(" ")
            );
            let root = crate::context::resolve_repo_root(&repo);
            let relay_call_args = crate::relay::Call {
                via: relayed_via.as_deref(),
                actor: Some(&actor_id),
                approver: approver.as_deref(),
                note: note.as_deref(),
                relay_ref: relay_ref.as_deref(),
            };
            let relay = match crate::relay::authorize(
                "canon divergences accept",
                &call,
                &relay_call,
                &root,
                relay_call_args,
            ) {
                Ok(relay) => relay.map(|relay| canon_model::ApprovalRelay {
                    approver: approver.as_ref().map(|a| a.trim().to_string()),
                    answer: note.as_ref().map(|n| n.trim().to_string()),
                    ..relay
                }),
                Err(e) => return ExitCode::from(e.emit("canon divergences accept", json)),
            };
            let on_behalf_of = relay
                .as_ref()
                .and_then(|_| approver.as_ref().map(|a| a.trim().to_string()));
            let quoted_from = relay
                .as_ref()
                .and_then(|_| crate::relay::quoted_from_of(&relay_call_args));
            let project_id = match project_for(&repo, project_id, "canon divergences accept", json)
            {
                Ok(id) => id,
                Err(code) => return code,
            };
            // A human accepts as the reviewer: with no declared role the attribution defaults to `reviewer`.
            let role = role.unwrap_or_else(|| {
                RoleId::parse("reviewer").expect("a role name is a valid role id")
            });
            ExitCode::from(crate::divergence::run_accept(
                &repo,
                &crate::divergence::AcceptArgs {
                    project_id,
                    scenario_ids,
                    reason,
                    tracking,
                    expiry,
                    reviewer: actor_id.clone(),
                    actor_id,
                    role,
                    session_id,
                    judgment,
                    evidence_role,
                    relay,
                    on_behalf_of,
                    quoted_from,
                    json,
                },
            ))
        }
        DivergenceCliCommand::List(DivergenceListArgs {
            repo,
            as_of,
            json,
            page,
            fields,
        }) => ExitCode::from(crate::divergence::run_list(
            &repo,
            as_of,
            json,
            &page.page(),
            crate::cli::fields_text(&fields).as_deref(),
        )),
    }
}

/// `canon divergences add`.
fn run_divergence_add(args: DivergenceAddArgs) -> ExitCode {
    let DivergenceAddArgs {
        project_id,
        scenario_id,
        rev,
        state,
        reason,
        expiry,
        round,
        detail,
        actor_id,
        session,
        role,
        promote,
        repo,
        json,
        ..
    } = args;
    let role = match record_role(role, &repo, "canon divergences add", json) {
        Ok(role) => role,
        Err(code) => return code,
    };
    let project_id = match project_for(&repo, project_id, "canon divergences add", json) {
        Ok(id) => id,
        Err(code) => return code,
    };
    let commit = match crate::git_rev::bind(&repo, &rev.rev) {
        Ok(commit) => commit,
        Err(error) => return ExitCode::from(error.emit("canon divergences add", json)),
    };
    match crate::divergence::parse_status(&state, reason.as_deref(), expiry) {
        Ok(status) => ExitCode::from(crate::divergence::run_stage(
            crate::divergence::CommitArgs {
                repo: &repo,
                project_id: &project_id,
                scenario_id: &scenario_id,
                commit: &commit,
                round,
                reviewer: &actor_id,
                detail: detail.as_deref().unwrap_or_default(),
                actor_id: &actor_id,
                role: &role,
                session: session.session_id.as_ref(),
                json,
            },
            status,
            promote.flag(),
        )),
        Err(e) => {
            let field = match e {
                crate::divergence::DivergenceStateError::DeferredNeedsReason => "--reason",
                crate::divergence::DivergenceStateError::DeferredNeedsExpiry => "--expiry",
                crate::divergence::DivergenceStateError::Unknown(_) => "--state",
            };
            ExitCode::from(crate::cli_error::refused("DIVERGENCE_ARGUMENT_INVALID", e.to_string()).field(field).hint(atip::Hint::text("`canon schema divergences.add` lists the accepted arguments and their forms")).emit("canon divergences add", json))
        }
    }
}
