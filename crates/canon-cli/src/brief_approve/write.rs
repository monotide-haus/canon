//! Writing one checked approval: the brief's `Approved:` line, the policy approval and the journal records.

use std::collections::BTreeSet;
use std::path::Path;

use canon_model::ApprovalRelay;
use chrono::Utc;

use crate::brief_approve::check::Checked;
use crate::brief_approve::policy::PolicyPlan;
use crate::brief_approve::{Approved, RelayAnswer, approved_text, brief_title, refuse};
use crate::cli_error::CliError;

/// Writes one approved brief (and, first, the policy approval) at `when_dt`, recording the code tree `checked` saw.
pub(crate) fn write_one(
    repo: &Path,
    checked: Checked,
    when_dt: chrono::DateTime<Utc>,
    policy: &PolicyPlan,
    allow_co_approve_policy: bool,
    relay: Option<&ApprovalRelay>,
    idempotency_key: Option<&str>,
) -> Result<(Approved, bool), CliError> {
    let when = when_dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let effective_when = checked.reuse_approved_at.as_deref().unwrap_or(&when);
    let answer = relay.map(|relay| RelayAnswer::new(relay, checked.want_ref.as_deref()));
    let line = if checked.write_line {
        Some(
            approved_text(
                &checked.text,
                &checked.by,
                effective_when,
                &checked.note,
                relay,
                checked.delegation.as_ref(),
                checked.tree.as_deref(),
                &checked.digest,
                &checked.read.required,
            )
            .map_err(|e| refuse("BRIEF_INVALID", &e.to_string()).reason("UNAPPROVABLE"))?,
        )
    } else {
        None
    };
    if let Some(passed) = &checked.passed {
        crate::json_out::warn(
            "BRIEF_CITATION_REVIEWED",
            format!(
                "{} names code and is approved over it, because its standing approving plan review read this text: {passed}",
                checked.brief
            ),
        );
    }
    let op_id = crate::op_journal::new_operation_id();
    let states = crate::change_state::local_states(repo);
    let prev_head = crate::change_state::current_state_checked(&states, &checked.change).map_err(
        |violation| {
            crate::read_cause::repo_error(format!(
                "change `{}` has a forked change_state chain: {}",
                checked.change.as_str(),
                violation.detail
            ))
        },
    )?;
    let mut at_dt = if checked.reuse_approved_at.is_some() {
        chrono::DateTime::parse_from_rfc3339(effective_when)
            .map_or(when_dt, |dt| dt.with_timezone(&Utc))
    } else {
        when_dt
    };
    if let Some(prev) = prev_head.as_ref()
        && at_dt <= prev.envelope.at
    {
        at_dt = prev.envelope.at + chrono::Duration::milliseconds(1);
    }
    if at_dt.timestamp_subsec_nanos() == 0 {
        at_dt += chrono::Duration::microseconds(1);
    }
    let actor = match (&checked.delegation, relay) {
        (Some(del), _) => {
            let mut actor = canon_model::RoleId::parse(del.role.clone()).map_or_else(
                |_| canon_model::Actor::new_unattributed(&del.actor),
                |role| canon_model::Actor::new(&del.actor, role),
            );
            actor.session_id = del
                .session
                .as_deref()
                .and_then(|session| canon_model::SessionId::parse(session).ok());
            actor
        }
        (None, Some(r)) => canon_model::RoleId::parse(r.role.clone()).map_or_else(
            |_| canon_model::Actor::new_unattributed(&r.actor),
            |role| canon_model::Actor::new(&r.actor, role),
        ),
        (None, None) => canon_model::Actor::new(
            &checked.by,
            canon_model::RoleId::parse("human").expect("human role"),
        ),
    };
    let authority = match (&checked.delegation, checked.quoted_from.as_ref()) {
        (Some(del), _) => crate::authority::for_delegation(&del.policy_digest, &del.role),
        (None, Some(q)) => crate::authority::for_decision(Some(q.source.as_str())),
        (None, None) => crate::authority::for_decision(None),
    };
    let mut cs = canon_model::ChangeState::new(
        canon_model::Envelope::current(canon_model::RecordKind::ChangeState, at_dt, actor)
            .with_authority(authority),
        checked.change.clone(),
        canon_model::ChangeDecision::Approved,
        &checked.note,
        Vec::new(),
        &checked.by,
    );
    cs.supersedes = prev_head.as_ref().and_then(|head| {
        head.envelope.digest.clone().or_else(|| {
            serde_json::to_value(head)
                .ok()
                .and_then(|v| canon_model::record_jcs_digest(&v).ok())
        })
    });
    cs.brief_digest = Some(checked.digest.clone());
    cs.brief_read = Some(checked.read);
    cs.words = Some(checked.note.clone());
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.envelope.activity = Some(canon_model::RecordActivity::Approval);
    cs.code_tree.clone_from(&checked.tree);
    cs.review_id = checked
        .delegation
        .as_ref()
        .and_then(|d| d.review_id.as_deref())
        .and_then(|id| canon_model::ReviewId::parse(id).ok());
    cs.reference_waivers.clone_from(&checked.waivers);
    cs.replaced_unrecorded.clone_from(&checked.unrecorded);
    cs.untouched.clone_from(&checked.untouched);
    cs.edits_since_review = checked
        .delegation
        .as_ref()
        .and_then(|delegation| delegation.edits.clone());
    cs.relay = relay.cloned();
    if relay.is_some() {
        cs.on_behalf_of = Some(checked.by.clone());
        cs.quoted_from.clone_from(&checked.quoted_from);
    }
    // F4 crash-safe write order: (1) change_state approved record (skipped when `repair_line_only`
    // so display-line repair never appends a second `change_state` record or advances `supersedes`),
    // (2) conditional policy.approval.json, (3) Approved: display line in brief.md,
    // (4) promote staged policy assignment event + remove op-journal.
    let co_approve_policy = allow_co_approve_policy && checked.write_line && policy.co_approve;
    let mut targets = Vec::new();
    if !checked.repair_line_only {
        if co_approve_policy {
            cs.operation_id = Some(op_id.clone());
        }
        let mut cs_body = serde_json::to_value(&cs).expect("ChangeState always serializes");
        canon_store::seal_record(canon_model::RecordKind::ChangeState, &mut cs_body)
            .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?;
        let cs_name =
            canon_store::partition::resolve_name(canon_model::RecordKind::ChangeState, &cs_body)
                .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?;
        let cs_rel = format!(
            "{}/kind={}/{}_{}.json",
            canon_store::storage::LEDGER_ROOT,
            canon_model::RecordKind::ChangeState.as_str(),
            cs_name.key,
            cs_name.digest
        );
        let mut cs_bytes =
            serde_json::to_vec_pretty(&cs_body).expect("ChangeState body serializes");
        cs_bytes.push(b'\n');
        targets.push(
            crate::op_journal::OpTarget::file(repo, cs_rel, &cs_bytes)
                .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?,
        );
    }
    let mut pres_event: Option<canon_model::PreservationEvent> = None;
    if co_approve_policy {
        let planned = crate::policy_approval::plan_policy_approval_target(
            repo,
            &crate::policy_approval::ApprovalCall {
                by: &checked.by,
                note: Some(&checked.note),
                // the history of the policy needs the whole time, by which a record lies before or after
                approved_at: &at_dt.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
                relay,
                quoted_from: checked.quoted_from.as_ref(),
                operation_id: &op_id,
                idempotency_key,
            },
        )
        .map_err(|e| refuse("POLICY_APPROVAL_FAILED", &e.to_string()))?;
        targets.push(planned.target);
        pres_event = Some(planned.event);
    }
    if let Some(approved) = &line {
        let brief_rel = checked
            .path
            .strip_prefix(repo)
            .unwrap_or(&checked.path)
            .to_string_lossy()
            .replace('\\', "/");
        targets.push(
            crate::op_journal::OpTarget::file(repo, brief_rel, approved.as_bytes()).map_err(
                |e| {
                    refuse(
                        "BRIEF_WRITE_FAILED",
                        &format!("cannot prepare `{}`: {e}", checked.brief),
                    )
                },
            )?,
        );
    }
    let journal = crate::op_journal::OpJournal::new(
        op_id,
        "briefs approve",
        idempotency_key.map(str::to_string),
        targets,
        pres_event.as_ref(),
    )
    .map_err(crate::op_journal::OpJournalError::into_cli_error)?;
    crate::op_journal::execute_op(repo, &journal).map_err(|e| match e {
        crate::op_journal::OpJournalError::JournalMismatch { .. } => e.into_cli_error(),
        other => refuse("BRIEF_WRITE_FAILED", &other.to_string()),
    })?;
    if !checked.warned.is_empty() {
        let rules: BTreeSet<&str> = checked.warned.iter().map(|f| f.rule.as_str()).collect();
        crate::json_out::warn(
            "BRIEF_INVALID",
            format!(
                "canon briefs approve: {} is approved with {} finding(s) at warn ({}); `canon briefs check {}` shows them",
                checked.brief,
                checked.warned.len(),
                rules.into_iter().collect::<Vec<_>>().join(", "),
                checked.change.as_str()
            ),
        );
    }

    Ok((
        Approved {
            change: checked.change.as_str().to_string(),
            brief: checked.brief,
            title: brief_title(&checked.text),
            digest: checked.digest,
            approved_by: checked.by,
            policy_approved: policy.approved,
            policy_held: None,
            relay: answer,
            delegation: checked.delegation,
            reference_waivers: checked.waivers,
            findings: checked.warned,
        },
        co_approve_policy,
    ))
}

pub(crate) fn already(
    checked: Checked,
    policy_approved: bool,
    relay: Option<&ApprovalRelay>,
) -> Approved {
    let answer = relay.map(|relay| RelayAnswer::new(relay, checked.want_ref.as_deref()));
    Approved {
        change: checked.change.as_str().to_string(),
        brief: checked.brief,
        title: brief_title(&checked.text),
        digest: checked.digest,
        approved_by: checked.by,
        policy_approved,
        policy_held: None,
        relay: answer,
        delegation: checked.delegation,
        reference_waivers: checked.waivers,
        findings: Vec::new(),
    }
}
