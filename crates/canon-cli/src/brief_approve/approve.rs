//! The approval calls: one brief, or several checked together and then written.

use std::path::Path;

use canon_model::ChangeId;
use chrono::Utc;

use crate::brief_approve::check::{check_one, Checked};
use crate::brief_approve::command::answer;
use crate::brief_approve::policy::policy_plan;
use crate::brief_approve::write::{already, write_one};
use crate::brief_approve::{ApprovalEntry, Approved, Item, Opts, Outcome, RelayAnswer};
use crate::cli_error::CliError;

/// The one approval: used by `canon briefs approve` and by the dashboard's
/// briefs page, so both record exactly the same. `repo` is a resolved repo
/// root. With `expected_sha256` (the hex digest of the brief file's bytes
/// the caller showed the human), the approval is refused with
/// [`crate::dashboard_briefs::CHANGED_SINCE_PAGE_LOAD`] when the file's
/// bytes differ, and nothing is written.
pub fn approve(
    repo: &Path,
    change: Option<&ChangeId>,
    by: &str,
    note: &str,
    expected_sha256: Option<&str>,
) -> Result<Approved, CliError> {
    approve_checked(repo, change, by, note, expected_sha256).map(|(approved, _)| approved)
}

/// [`approve`], also saying whether the brief and the policy already carried
/// this very approval, in which case nothing was written.
fn approve_checked(
    repo: &Path,
    change: Option<&ChangeId>,
    by: &str,
    note: &str,
    expected_sha256: Option<&str>,
) -> Result<(Approved, bool), CliError> {
    crate::op_journal::reconcile_ops(repo)
        .map_err(crate::op_journal::OpJournalError::into_cli_error)?;
    let (by, note) = answer(by, note)?;
    let policy = policy_plan(repo, false);
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let checked = check_one(
        repo,
        Item {
            change,
            expected_sha256,
        },
        &by,
        &note,
        &policy,
        Opts::default(),
        tree.as_deref(),
    )?;
    if checked.unchanged {
        return Ok((
            Approved {
                policy_held: policy.held,
                ..already(checked, policy.approved, None)
            },
            true,
        ));
    }
    let states = crate::change_state::local_states(repo);
    let when_dt = crate::change_state::approval_time(&states, &checked.change, Utc::now());
    write_one(repo, checked, when_dt, &policy, true, None, None).map(|(approved, _)| {
        (
            Approved {
                policy_held: policy.held,
                ..approved
            },
            false,
        )
    })
}

/// The error of a call with several ids when any is refused (0.31): the first refused id's own code and reason, with an
/// `error.details` entry for each refused id (spec 7.2.2); no `data`, and nothing was written. The refusal of an approval
/// file that does not read (0.61, [`crate::policy_approval::unreadable_refusal`]) keeps its own code and hint in each entry.
fn refused_many(refused: Vec<(String, CliError)>) -> CliError {
    let hint = "fix what each refused id names (`canon briefs check` lists blocker findings, a missing brief needs `canon changes create`, an unclosed fence needs closing, a deferred or dropped change takes no approval), then ask the human to approve again";
    let named = |id: &str, e: &CliError| {
        let message = format!("`{id}`: {}", e.message());
        if matches!(
            e.code(),
            "POLICY_APPROVAL_CORRUPT" | "POLICY_APPROVAL_DENIED" | "POLICY_APPROVAL_UNAVAILABLE"
        ) || matches!(
            e.reason_name(),
            Some("PERSON_APPROVED" | "EDITS_NEED_REVIEW" | "EDITS_UNSHOWN")
        ) {
            return crate::cli_error::with_message(e, message);
        }
        let error = crate::cli_error::refused(e.code(), message).hint(atip::Hint::text(hint));
        match e.reason_name() {
            Some(reason) => error.reason(reason),
            None => error,
        }
    };
    let all: Vec<CliError> = refused.iter().map(|(id, e)| named(id, e)).collect();
    let first = all[0].clone();
    first.details(all)
}

/// What [`approve_all`] recorded, id by id, in the order given.
#[derive(Debug)]
pub struct Many {
    pub approved_by: String,
    pub policy_approved: bool,
    pub policy_held: Option<Vec<String>>,
    /// The policy needed this call's approval: it had none, or one of another digest (0.61).
    pub policy_co_approval: bool,
    /// This call wrote the policy approval.
    pub policy_written: bool,
    /// The policy changed since its approval, and this call leaves it so.
    pub policy_changed: bool,
    pub relay: Option<RelayAnswer>,
    pub entries: Vec<(ApprovalEntry, Option<Approved>)>,
    /// The first write failure, when one stopped the call.
    pub failure: Option<CliError>,
}

/// Approves every id of `items` with one name and one answer, at one time,
/// all or nothing on refusals (0.31): every id is checked before any is
/// written, and one refused id refuses the call with the first refused id's code
/// with `details` for each refused id. Then the ids are written in the order given,
/// exactly as one id is; a write failure (exit 1) leaves the ids already
/// written approved and skips the rest. A repeated id counts once.
pub fn approve_all(
    repo: &Path,
    items: &[Item<'_>],
    by: &str,
    note: &str,
) -> Result<Many, CliError> {
    approve_all_with(repo, items, by, note, Opts::default())
}

/// [`approve_all`] with [`Opts`]: a relayed call (0.32) writes the marker and
/// refuses an id whose shown digest is missing or differs.
pub fn approve_all_with(
    repo: &Path,
    items: &[Item<'_>],
    by: &str,
    note: &str,
    opts: Opts<'_>,
) -> Result<Many, CliError> {
    crate::op_journal::reconcile_ops(repo)
        .map_err(crate::op_journal::OpJournalError::into_cli_error)?;
    // A delegated call has no answer of a human's: the name and the words are read per id.
    let (by, note) = if opts.delegated.is_some() {
        (String::new(), String::new())
    } else {
        answer(by, note)?
    };
    let mut distinct: Vec<Item<'_>> = Vec::new();
    for item in items {
        if item.change.is_none() || !distinct.iter().any(|seen| seen.change == item.change) {
            distinct.push(*item);
        }
    }
    let policy = policy_plan(repo, opts.delegated.is_some());
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let mut checked: Vec<Checked> = Vec::new();
    let mut refused: Vec<(String, CliError)> = Vec::new();
    for item in &distinct {
        match check_one(repo, *item, &by, &note, &policy, opts, tree.as_deref()) {
            Ok(one) => checked.push(one),
            Err(e) => refused.push((
                item.change.map_or_else(
                    || "<the only live change>".to_string(),
                    |c| c.as_str().to_string(),
                ),
                e,
            )),
        }
    }
    if distinct.len() == 1 {
        if let Some((_, e)) = refused.pop() {
            return Err(e);
        }
    } else if !refused.is_empty() {
        return Err(refused_many(refused));
    }
    let states = crate::change_state::local_states(repo);
    let now = Utc::now();
    let when_dt = checked
        .iter()
        .map(|one| crate::change_state::approval_time(&states, &one.change, now))
        .max()
        .unwrap_or(now);
    let approved_by = checked
        .first()
        .map_or_else(|| by.clone(), |one| one.by.clone());
    let prior_idempotent_event = opts
        .idempotency_key
        .and_then(|key| crate::op_journal::find_by_idempotency_key(repo, key));
    let mut entries: Vec<(ApprovalEntry, Option<Approved>)> = Vec::new();
    let mut failure: Option<CliError> = None;
    let mut policy_co_approved_in_batch = false;
    for mut one in checked {
        let change = one.change.as_str().to_string();
        if failure.is_some() {
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Skipped,
                    brief: None,
                    title: None,
                    digest: None,
                    error: None,
                    delegation: None,
                    reference_waivers: Vec::new(),
                    findings: Vec::new(),
                },
                None,
            ));
            continue;
        }
        let idempotency_hit = prior_idempotent_event.as_ref().is_some_and(|ev| {
            ev.objects.iter().any(|o| {
                o.r#ref.contains(&format!("/{change}_")) || o.r#ref.contains(&format!("/{change}/"))
            })
        });
        let concerns = std::mem::take(&mut one.concerns);
        if one.unchanged || idempotency_hit {
            let done = Approved {
                policy_held: policy.held.clone(),
                ..already(one, policy.approved, opts.relay)
            };
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Unchanged,
                    brief: Some(done.brief.clone()),
                    title: done.title.clone(),
                    digest: Some(done.digest.clone()),
                    error: None,
                    delegation: done.delegation.clone(),
                    reference_waivers: done.reference_waivers.clone(),
                    findings: done.findings.clone(),
                },
                Some(done),
            ));
            continue;
        }
        let brief = one.brief.clone();
        match write_one(
            repo,
            one,
            when_dt,
            &policy,
            !policy_co_approved_in_batch,
            opts.relay,
            opts.idempotency_key,
        ) {
            Ok((done, co_approved)) => {
                if co_approved {
                    policy_co_approved_in_batch = true;
                }
                for concern in concerns {
                    crate::json_out::warn("BRIEF_APPROVED_OVER_REVIEW", concern);
                }
                let done = Approved {
                    policy_held: policy.held.clone(),
                    ..done
                };
                entries.push((
                    ApprovalEntry {
                        change,
                        outcome: Outcome::Written,
                        brief: Some(done.brief.clone()),
                        title: done.title.clone(),
                        digest: Some(done.digest.clone()),
                        error: None,
                        delegation: done.delegation.clone(),
                        reference_waivers: done.reference_waivers.clone(),
                        findings: done.findings.clone(),
                    },
                    Some(done),
                ));
            }
            Err(e) => {
                entries.push((
                    ApprovalEntry {
                        change,
                        outcome: Outcome::Failed,
                        brief: Some(brief),
                        title: None,
                        digest: None,
                        error: Some(e.message().to_string()),
                        delegation: None,
                        reference_waivers: Vec::new(),
                        findings: Vec::new(),
                    },
                    None,
                ));
                failure = Some(e);
            }
        }
    }
    Ok(Many {
        approved_by,
        policy_approved: policy.approved,
        policy_held: policy.held,
        policy_co_approval: policy.co_approve,
        policy_written: policy_co_approved_in_batch,
        policy_changed: policy.changed,
        relay: opts
            .relay
            .map(|relay| RelayAnswer::new(relay, opts.relay_ref)),
        entries,
        failure,
    })
}
