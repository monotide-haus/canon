//! `canon briefs approve`: its arguments, its output, and the delegated call an `ACTOR_DENIED` names.

use std::collections::BTreeMap;
use std::path::Path;

use canon_model::{ApprovalRelay, ChangeId, ReferenceWaiver};

use crate::brief_approve::approve::approve_all_with;
use crate::brief_approve::check::{
    stale_hint, DELEGATED_NEEDS_DIGEST, DIRECT_NEEDS_DIGEST, RELAYED_NEEDS_DIGEST,
};
use crate::brief_approve::policy::{changed_note, held_note, policy_command};
use crate::brief_approve::{refuse, titled, ApprovedMany, Item, Opts, Outcome};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::delegation::ApprovalDelegation;
use crate::role::Role;

/// The answer's own two lines, trimmed: refused up front, for every id alike.
pub(crate) fn answer(by: &str, note: &str) -> Result<(String, String), CliError> {
    Ok((
        answer_line("--approver", "/approver", by)?,
        answer_line("--note", "/note", note)?,
    ))
}

/// One line of an answer, trimmed: neither blank nor longer than a line.
fn answer_line(flag: &str, field: &'static str, value: &str) -> Result<String, CliError> {
    let value = value.trim();
    let problem = if value.is_empty() {
        "must carry the approver's answer, not be empty"
    } else if value.contains(['\n', '\r']) {
        "must be one line"
    } else {
        return Ok(value.to_string());
    };
    Err(refuse("APPROVAL_INVALID", &format!("{flag} {problem}")).field(field))
}

/// `canon briefs approve`: the `--digest` entries are `<change>=sha256:<digest>` and name a change
/// once; a relayed approval names, for every change it approves, the digest the human was shown,
/// and no digest of another change. A delegated approval (0.46) is an agent's under a role, with no answer of a human's (its `--note` is
/// the approver's own, read against the policy entry later):
/// [`crate::delegation::check_arguments`]; `--actor` belongs to a relayed or a delegated approval only. `given` is what the request gave:
/// an actor the `CANON_ACTOR` variable filled is no `--actor` of the caller's (ATIP-0023 1.1), so a human's shell that exports it still approves.
pub(crate) fn check_approve(
    args: &crate::cli::brief::BriefApproveArgs,
    given: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), CliError> {
    if args.delegated {
        crate::delegation::check_arguments(args.actor.as_deref(), args.session_id.as_ref())?;
        if let Some(note) = &args.note {
            answer_line("--note", "/note", note)?;
        }
        // `--digest` is optional here (0.57): the approver that gives it names every change it approves, as a relayed approval does.
        let shown = shown_digests(&args.digests)?;
        return if shown.is_empty() {
            Ok(())
        } else {
            check_digests_cover(args, &shown)
        };
    }
    if given.contains_key("actor") && args.relayed_via.is_none() {
        return Err(crate::cli_error::refused("INPUT_INVALID", "--actor names the agent that records a relayed or a delegated approval: pass it with --relayed-via or --delegated").reason("VALIDATOR").field("/actor").hint(atip::Hint::text("drop --actor in the human's own shell, or add --relayed-via <the question tool> (a human's answer) or --delegated (the policy's delegation)")));
    }
    let (approver, note) = (
        args.approver.as_deref().unwrap_or_default(),
        args.note.as_deref().unwrap_or_default(),
    );
    crate::relay::check_arguments(
        "canon briefs approve",
        &crate::relay::Call {
            via: args.relayed_via.as_deref(),
            actor: args.actor.as_deref(),
            approver: Some(approver),
            note: Some(note),
            relay_ref: args.relay_ref.as_deref(),
        },
    )?;
    answer(approver, note)?;
    // A person's own approval may name the text it is of, as a click on a page does: then it names every change it approves.
    let shown = shown_digests(&args.digests)?;
    if args.relayed_via.is_some() || !shown.is_empty() {
        check_digests_cover(args, &shown)?;
    }
    Ok(())
}

/// Every id of the call has a digest, and no other change is named: what a relayed approval (the human's) owes, and any other that
/// gives `--digest`. A relayed approval's digest may be the noted one (0.62.3). With no change operand the repo's only
/// live change is read later, and its digest checked then.
fn check_digests_cover(
    args: &crate::cli::brief::BriefApproveArgs,
    shown: &BTreeMap<String, String>,
) -> Result<(), CliError> {
    let missing = args.change_ids.iter().any(|c| {
        !shown.contains_key(c.as_str())
            && (args.relayed_via.is_none()
                || crate::shown::relayed_brief(&args.repo, c.as_str()).is_none())
    });
    let stray = shown.keys().any(|k| {
        !args.change_ids.is_empty() && !args.change_ids.iter().any(|c| c.as_str() == k.as_str())
    });
    let refusal = match (missing, stray) {
        (true, _) if args.delegated => Some(DELEGATED_NEEDS_DIGEST),
        (true, _) if args.relayed_via.is_some() => Some(RELAYED_NEEDS_DIGEST),
        (true, _) => Some(DIRECT_NEEDS_DIGEST),
        (_, true) => Some("--digest names a change that is not one of the changes approved"),
        _ => None,
    };
    match refusal {
        Some(message) => Err(crate::cli_error::refused("INPUT_INVALID", message)
            .reason("INVALID_VALUE")
            .field("/digest")
            .hint(atip::Hint::text(stale_hint(args.delegated)))),
        None => Ok(()),
    }
}

/// The digests a relayed `canon briefs approve` names, by change. `Err` for an entry that is not
/// `<change>=sha256:<digest>` and for a change named twice with different digests.
pub(crate) fn shown_digests(entries: &[String]) -> Result<BTreeMap<String, String>, CliError> {
    let mut shown: BTreeMap<String, String> = BTreeMap::new();
    for entry in entries {
        let Some((change, digest)) = entry
            .split_once('=')
            .filter(|(c, d)| !c.is_empty() && crate::short::is_digest(d))
        else {
            return Err(crate::cli_error::refused("INPUT_INVALID", "--digest takes `<change>=<sha256:digest>`").reason("INVALID_VALUE").field("/digest").hint(atip::Hint::text("copy the change id and the `digest:` line `canon briefs get <change> --body` printed")));
        };
        if shown
            .insert(change.to_string(), digest.to_string())
            .is_some_and(|earlier| earlier != digest)
        {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                "--digest names one change twice with different digests",
            )
            .reason("INVALID_VALUE")
            .field("/digest")
            .hint(atip::Hint::text("pass one digest per change")));
        }
    }
    Ok(shown)
}

/// `canon briefs approve`. Returns the process exit code. One id (or none: the
/// only live change) prints what it always printed; several print one entry
/// each.
pub fn run_approve(
    repo: &Path,
    changes: &[ChangeId],
    by: &str,
    note: &str,
    opts: Opts<'_>,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    let items: Vec<Item<'_>> = if changes.is_empty() {
        vec![Item {
            change: None,
            expected_sha256: None,
        }]
    } else {
        changes
            .iter()
            .map(|change| Item {
                change: Some(change),
                expected_sha256: None,
            })
            .collect()
    };
    let many = match approve_all_with(&repo, &items, by, note, opts) {
        Ok(many) => many,
        Err(e) => return e.emit("canon briefs approve", json),
    };
    // text says it on the printed line; an answer in JSON carries it as the warning `status` gives
    if json && many.policy_changed {
        if let Some(warning) = crate::policy_approval::advisory(&repo) {
            let mut message = warning.message;
            if many.relay.is_some() {
                message = format!(
                    "{message}; an agent records their answer with `{}`",
                    policy_command(true)
                );
            }
            crate::json_out::warn("POLICY_CHANGED_SINCE_APPROVAL", message);
        }
    }
    if let [(_, Some(approved))] = many.entries.as_slice() {
        let unchanged = many.entries[0].0.outcome == Outcome::Unchanged;
        if unchanged {
            crate::json_out::mark_unchanged();
        }
        if !json {
            let policy = match (&approved.policy_held, approved.policy_approved) {
                (Some(keys), _) => held_note(keys, approved.relay.is_some()),
                (None, true) if many.policy_written => "; policy approval recorded too".to_string(),
                // The approval of the policy's current digest was kept as it is.
                (None, true) => String::new(),
                (None, false) if approved.delegation.is_some() => {
                    "; a delegated approval records no policy approval".to_string()
                }
                (None, false) if many.policy_changed => changed_note(approved.relay.is_some()),
                (None, false) => "; no policy file, so no policy approval".to_string(),
            };
            let verb = if unchanged {
                "already approved, unchanged"
            } else {
                "approved"
            };
            let via = mark_note(
                approved.relay.as_ref().map(|answer| &answer.relay),
                approved.delegation.as_ref(),
            );
            let named = crate::served::named(&approved.brief, || {
                format!("the brief of `{}`", approved.change)
            });
            println!(
                "canon briefs approve: {named} {verb} by `{}`{via} ({}){}{policy}",
                approved.approved_by,
                approved.digest,
                titled(approved.title.as_deref())
            );
            print_waivers(&named, &approved.reference_waivers);
        }
        crate::next::finish(
            &repo,
            "briefs approve",
            &crate::next::Scope::Change(approved.change.clone()),
            false,
            json,
            approved,
        );
        return 0;
    }
    if let (Some(e), 1) = (&many.failure, many.entries.len()) {
        return e.emit("canon briefs approve", json);
    }
    let all_unchanged = many.failure.is_none()
        && many
            .entries
            .iter()
            .all(|(entry, _)| entry.outcome == Outcome::Unchanged);
    if all_unchanged {
        crate::json_out::mark_unchanged();
    }
    let report = ApprovedMany {
        approved_by: many.approved_by.clone(),
        policy_approved: many.policy_approved,
        policy_held: many.policy_held.clone(),
        relay: many.relay.clone(),
        approvals: many.entries.into_iter().map(|(entry, _)| entry).collect(),
    };
    if !json {
        let policy = match (&report.policy_held, report.policy_approved, &many.failure) {
            (Some(keys), _, _) => held_note(keys, report.relay.is_some()),
            (None, true, _) if many.policy_written => "; policy approval recorded too".to_string(),
            (None, true, Some(_)) if many.policy_co_approval => {
                "; the policy approval may not be recorded (see the error)".to_string()
            }
            (None, true, _) => String::new(),
            (None, false, _)
                if report
                    .approvals
                    .iter()
                    .any(|entry| entry.delegation.is_some()) =>
            {
                "; a delegated approval records no policy approval".to_string()
            }
            (None, false, _) if many.policy_changed => changed_note(report.relay.is_some()),
            (None, false, _) => "; no policy file, so no policy approval".to_string(),
        };
        for entry in &report.approvals {
            let what = match entry.outcome {
                Outcome::Written => "approved",
                Outcome::Unchanged => "already approved, unchanged",
                Outcome::Failed => "failed",
                Outcome::Skipped => "skipped",
            };
            println!(
                "canon briefs approve: {} {what} by `{}`{}{}{}",
                entry.change,
                report.approved_by,
                entry.digest.as_ref().map_or_default(|d| format!(" ({d})")),
                titled(entry.title.as_deref()),
                entry.error.as_ref().map_or_default(|e| format!(" — {e}"))
            );
            print_waivers(&entry.change, &entry.reference_waivers);
        }
        let via = report
            .relay
            .as_ref()
            .map_or_default(|r| format!(" ({})", crate::relay::describe(&r.relay)));
        println!(
            "canon briefs approve: {} change(s){via}{policy}",
            report.approvals.len()
        );
    }
    if let Some(e) = many.failure {
        let named = report
            .approvals
            .iter()
            .map(|entry| {
                format!(
                    "`{}` {}",
                    entry.change,
                    match entry.outcome {
                        Outcome::Written => "written",
                        Outcome::Unchanged => "unchanged",
                        Outcome::Failed => "failed",
                        Outcome::Skipped => "skipped",
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        crate::incomplete::read_status(
            "read the current brief approvals before retrying the changes that did not finish",
        );
        let error = crate::cli_error::failed("BRIEF_APPROVAL_INCOMPLETE", format!("{}; {named}", e.message()))
            .reason(e.code()).hint(atip::Hint::text("`data.approvals` says what each change did: fix the failed one, then run the command again (the written ones report `unchanged`)"));
        return if json {
            error.emit_with_data("canon briefs approve", true, &report)
        } else {
            error.emit("canon briefs approve", false)
        };
    }
    crate::next::finish(
        &repo,
        "briefs approve",
        &crate::next::Scope::Repo,
        false,
        json,
        &report,
    );
    0
}

/// One line for each reference waiver in force, after the approval's own.
fn print_waivers(of: &str, waivers: &[ReferenceWaiver]) {
    for waiver in waivers {
        let matched = waiver
            .match_text
            .as_ref()
            .map_or_default(|m| format!(" (match `{m}`)"));
        println!(
            "canon briefs approve: {of} reference waiver in force: {}{matched}: {}",
            waiver.rule, waiver.reason
        );
    }
}

/// ` (relayed by …)` or ` (delegated by …)` for a human reading the output, nothing for the human's own.
fn mark_note(relay: Option<&ApprovalRelay>, delegation: Option<&ApprovalDelegation>) -> String {
    match (relay, delegation) {
        (Some(relay), _) => format!(" ({})", crate::relay::describe(relay)),
        (None, Some(delegation)) => format!(" ({})", crate::delegation::describe(delegation)),
        (None, None) => String::new(),
    }
}

/// What `ACTOR_DENIED` of `canon briefs approve` names first when the declared `role` holds an entry under an approved policy:
/// the delegated call, and what its entry requires. `Ok(None)` when the role holds none, and when the entry's scope (0.53) leaves one of
/// `changes` to a human: the refusal then reads as before. A ledger or a brief the scope has to read and cannot is the refusal of the
/// call, never a guess.
pub fn denied_call(
    repo: &Path,
    role: Role,
    changes: &[ChangeId],
) -> Result<Option<(String, crate::delegation::Requires)>, CliError> {
    let standing = crate::delegation::Standing::read(repo);
    if !standing.in_force() {
        return Ok(None);
    }
    let Some(grant) = standing.grant_for(role, crate::delegation::Act::BriefApprove) else {
        return Ok(None);
    };
    if !grant.scope.is_empty() {
        let ctx = crate::delegation::load_context(repo)?;
        for change in changes {
            let (_, path) = crate::brief_check::resolve_change(repo, Some(change))?;
            let text = canon_store::eio::read_to_string(&path).map_err(|e| {
                crate::read_cause::brief_read_error(
                    &e,
                    format!("cannot read `{}`: {e}", path.display()),
                )
            })?;
            if crate::delegation::out_of_scope(
                &ctx,
                grant,
                change,
                Some(&crate::delegation::BriefFacts::read(&ctx, change, &text)?),
            )
            .is_some()
            {
                return Ok(None);
            }
        }
    }
    let ids = changes
        .iter()
        .map(|change| format!(" {change}"))
        .collect::<String>();
    let note = match grant.requires {
        crate::delegation::Requires::CleanPlanReview => "",
        crate::delegation::Requires::ApproverReading => " --note \"<your words>\"",
    };
    Ok(Some((
        format!(
            "canon briefs approve{ids} --as {} --actor <your actor id> --delegated{note}",
            role.as_str()
        ),
        grant.requires,
    )))
}
