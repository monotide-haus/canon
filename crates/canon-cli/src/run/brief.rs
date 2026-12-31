//! `canon briefs` — the handlers of the group.

use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::cli::brief::{
    BriefApproveArgs, BriefAttributeArgs, BriefCheckArgs, BriefCommand, BriefShowArgs,
};
use crate::cli_error::CliErrorExt as _;

pub fn run(cmd: BriefCommand) -> ExitCode {
    ExitCode::from(match cmd {
        BriefCommand::List(args) => crate::change_read::run_briefs(&args),
        BriefCommand::Show(BriefShowArgs {
            change_id,
            body,
            repo,
            json,
        }) if body => crate::brief_check::run_body(&repo, change_id.as_ref(), json),
        BriefCommand::Show(BriefShowArgs {
            change_id,
            repo,
            json,
            ..
        }) => crate::brief_check::run_next(&repo, change_id.as_ref(), json),
        BriefCommand::Check(BriefCheckArgs {
            change_id,
            repo,
            json,
        }) => crate::brief_check::run_check(&repo, change_id.as_ref(), json),
        BriefCommand::Attribute(BriefAttributeArgs {
            change_id,
            author,
            repo,
            json,
        }) => {
            // The actor and the session were checked by `validators::check` before this ran.
            let actor = author.actor.unwrap_or_default();
            let session = crate::authors::session_of(author.session_id.as_ref());
            crate::authors::run_attribute(&repo, change_id.as_ref(), actor.trim(), &session, json)
        }
        BriefCommand::Approve(BriefApproveArgs {
            approver,
            note,
            relayed_via,
            relay_ref,
            actor,
            digests,
            delegated,
            session_id,
            idempotency_key,
            change_ids,
            repo,
            json,
            ..
        }) => {
            let root = crate::context::resolve_repo_root(&repo);
            if delegated {
                // The role and the actor were checked by `validators::check` before this ran.
                let role = crate::role::Role::current(None)
                    .expect("`validators::check` refuses --delegated with no declared role");
                let actor = actor.unwrap_or_default();
                let session = crate::authors::session_of(session_id.as_ref());
                let call = match crate::brief_approve::DelegatedCall::load(
                    &root,
                    role,
                    actor.trim(),
                    &session,
                    note.as_deref().map(str::trim),
                ) {
                    Ok(call) => call,
                    Err(e) => return ExitCode::from(e.emit("canon briefs approve", json)),
                };
                // The `--digest` entries were checked by `validators::check` before this ran; none means a 0.56 delegated approval.
                let read: BTreeMap<String, String> =
                    crate::brief_approve::shown_digests(&digests).unwrap_or_default();
                let opts = crate::brief_approve::Opts {
                    delegated: Some(&call),
                    shown: (!read.is_empty()).then_some(&read),
                    idempotency_key: idempotency_key.as_deref(),
                    ..Default::default()
                };
                return ExitCode::from(crate::brief_approve::run_approve(
                    &repo,
                    &change_ids,
                    "",
                    "",
                    opts,
                    json,
                ));
            }
            let (approver, note) = (approver.unwrap_or_default(), note.unwrap_or_default());
            let ids = change_ids
                .iter()
                .map(|c| format!(" {c}"))
                .collect::<String>();
            let call = format!(
                "canon briefs approve{ids} --approver <their name> --note \"<their own words>\""
            );
            let relay_call = format!(
                "canon briefs approve{ids} --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
            );
            let call_args = crate::relay::Call {
                via: relayed_via.as_deref(),
                actor: actor.as_deref(),
                approver: Some(&approver),
                note: Some(&note),
                relay_ref: relay_ref.as_deref(),
            };
            let relay = match crate::relay::authorize(
                "canon briefs approve",
                &call,
                &relay_call,
                &root,
                call_args,
            ) {
                Ok(relay) => relay,
                Err(e) => {
                    return ExitCode::from(
                        denied_with_delegation(e, &root, &change_ids)
                            .emit("canon briefs approve", json),
                    );
                }
            };
            // The entries were checked by `validators::check` before this ran.
            let shown_digests: BTreeMap<String, String> =
                crate::brief_approve::shown_digests(&digests).unwrap_or_default();
            let opts = crate::brief_approve::Opts {
                relay: relay.as_ref(),
                relay_ref: relay_ref.as_deref(),
                shown: (relay.is_some() || !shown_digests.is_empty()).then_some(&shown_digests),
                delegated: None,
                idempotency_key: idempotency_key.as_deref(),
            };
            crate::brief_approve::run_approve(&repo, &change_ids, &approver, &note, opts, json)
        }
    })
}

/// The refusal `canon briefs approve` makes for an agent role without the relay option (`ACTOR_DENIED`), naming the delegated call first when the
/// policy delegates the approval to the declared role (0.46): the code, the exit and the field are the refusal's own.
fn denied_with_delegation(
    error: crate::cli_error::CliError,
    root: &std::path::Path,
    changes: &[canon_model::ChangeId],
) -> crate::cli_error::CliError {
    if error.code() != "ACTOR_DENIED" {
        return error;
    }
    let Some(role) = crate::role::Role::current(None) else {
        return error;
    };
    let call = match crate::brief_approve::denied_call(root, role, changes) {
        Ok(call) => call,
        Err(unreadable) => return unreadable,
    };
    match (
        call,
        crate::cli_error::hint_text(&error).map(str::to_string),
    ) {
        (Some((call, requires)), Some(hint)) => {
            let when = match requires {
                crate::delegation::Requires::CleanPlanReview => {
                    "once an independent plan review of the brief is clean (`canon briefs get <change>` says where it stands)"
                }
                crate::delegation::Requires::ApproverReading => {
                    "and no plan review once you have read the brief (`canon briefs get <change> --body`)"
                }
            };
            let hint = format!(
                "the owner delegated this approval to your role in .canon/policy.yaml (delegation): run `{call}`, which needs no human's answer {when}; otherwise, {hint}"
            );
            error.hint(atip::Hint::text(hint))
        }
        _ => error,
    }
}
