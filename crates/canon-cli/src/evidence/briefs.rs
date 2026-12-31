//! Attesting under a brief (0.16 M7): which briefs refuse, what is said of them, and what `--override-reason` records.

use super::args::EvidenceArgs;
use super::report::{BriefSkipped, HeldBrief};
use crate::advisory::Tolerance;
use crate::brief::Carried;
use crate::cli_error::CliError;
use canon_gate::lint::{At, RuleId};
use canon_gate::{FailureClass, GateContext, Violation};
use canon_model::{Actor, BriefOverride, ProjectId, ScenarioId, TaskId, WaivedViolation};
use std::path::Path;

/// What `canon evidence add` tells the agent when a brief refuses the
/// attestation (0.16 M7): the stop belongs at the brief.
fn brief_stop() -> String {
    format!(
        "stop and get the human's answer to the brief: nothing is built or attested for a subject before its brief is approved. Show it (`canon briefs get --body`), ask with the harness question tool, and on their explicit approval record it with `canon briefs approve --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or they approve {page}); never unset your role to run it; to attest anyway, pass --override-reason <text>, which is recorded on the evidence record",
        page = crate::served::approval_place()
    )
}

/// The brief refusals for this attestation (module doc, 0.16 M7): one
/// `unreviewed-promotion` per subject it attests for whose brief
/// [`crate::brief::brief_of`] reads as enforced and not approved, the
/// class and subject the ship guard's brief check prints. The subjects
/// come from [`crate::brief::attested_briefs`]: the scenario's
/// `@subject` owner and every subject adopting the task's change.
///
/// Beside them, the briefs edited since an approval that holds (0.62.2), which refuse nothing.
pub(crate) fn brief_refusals(
    repo: &Path,
    ctx: &GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    task_id: Option<&TaskId>,
    scenario: Option<(&ProjectId, &ScenarioId)>,
) -> Result<(Vec<BriefRefusal>, Vec<Carried>), CliError> {
    let what = [
        scenario.map(|(_, s)| s.as_str().to_string()),
        task_id.map(ToString::to_string),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" and ");
    let attested = crate::brief::attested_briefs(repo, ctx, flow_changes, task_id, scenario);
    // 0.31: a brief in the 0.30 format is not judged but refused, approved or not, and `--override-reason` does not waive it.
    let mut old: Vec<crate::old_briefs::OldBrief> = Vec::new();
    for found in attested
        .iter()
        .filter_map(|(_, brief)| brief.old_format.as_ref())
        .cloned()
        .chain(crate::brief::old_format_governing(
            repo,
            ctx,
            flow_changes,
            task_id,
            scenario,
        ))
    {
        if !old.contains(&found) {
            old.push(found);
        }
    }
    if let Some(error) = crate::old_briefs::refusal(&old) {
        return Err(error);
    }
    let carried = carried_among(ctx, &attested);
    let refusals = attested
        .into_iter()
        .filter(|(_, brief)| brief.enforced)
        .map(|(subject, brief)| BriefRefusal {
            violation: unapproved(&what, subject.subject_id.as_str(), &brief),
            changed: brief.changed,
        })
        .collect();
    Ok((refusals, carried))
}

/// The briefs among `attested` whose approval holds past an edit, each once.
pub(crate) fn carried_among(
    ctx: &GateContext,
    attested: &[(&canon_model::Subject, crate::brief::BriefStatus)],
) -> Vec<Carried> {
    let mut out: Vec<Carried> = Vec::new();
    for (_, brief) in attested {
        if let Some(found) = crate::brief::carried(ctx, brief).filter(|found| !out.contains(found))
        {
            out.push(found);
        }
    }
    out
}

/// One brief refusal: the `unreviewed-promotion` violation it prints, and
/// whether the brief was approved once and edited since (the code readers
/// branch on is `BRIEF_APPROVAL_STALE` then, `BRIEF_APPROVAL_REQUIRED`
/// otherwise). Carried as a field, not read back out of the refusal text.
#[derive(Clone)]
pub(crate) struct BriefRefusal {
    pub(crate) violation: Violation,
    pub(crate) changed: bool,
}

impl BriefRefusal {
    /// The code a reader branches on.
    pub(crate) fn code(&self) -> &'static str {
        if self.changed {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        }
    }

    fn error(&self) -> CliError {
        crate::cli_error::failed(self.code(), self.violation.line())
            .hint(atip::Hint::text(brief_stop()))
    }
}

/// Prints `refusals` (0.16 M7, module doc). `Err(1)` when they refuse
/// the attestation; with `--override-reason` they are printed as waived; below `error`, and under advisory mode, `tolerance` takes each.
pub(crate) fn report_brief_refusals(
    args: &EvidenceArgs,
    refusals: &[BriefRefusal],
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    if refusals.is_empty() {
        say_override(args, refusals);
        return Ok(());
    }
    if args.override_reason.is_none() {
        if !tolerance.refuses(RuleId::BRIEF_UNAPPROVED)? {
            return allow_briefs(refusals, tolerance);
        }
        let lines = refusals
            .iter()
            .map(|r| r.violation.line())
            .collect::<Vec<_>>()
            .join("\n");
        let code = if refusals.iter().any(|r| r.changed) {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        };
        return Err(crate::cli_error::failed(code, lines).hint(atip::Hint::text(brief_stop())));
    }
    say_override(args, refusals);
    Ok(())
}

/// Lets each brief refusal through by the level of `brief-unapproved`, or under advisory mode.
pub(crate) fn allow_briefs(
    refusals: &[BriefRefusal],
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    for refusal in refusals {
        tolerance.judge(
            RuleId::BRIEF_UNAPPROVED,
            At::Now,
            refusal.error(),
            &refusal.violation.subject,
        )?;
    }
    Ok(())
}

/// What `--override-reason` did for an attestation: it says each refusal it waived, or that it waived none. Says nothing
/// without `--override-reason`.
pub(crate) fn say_override(args: &EvidenceArgs, refusals: &[BriefRefusal]) {
    let Some(reason) = &args.override_reason else {
        return;
    };
    if refusals.is_empty() {
        crate::warn_err!(
            "OVERRIDE_REASON_UNUSED",
            "canon evidence add: --override-reason not recorded — no unapproved brief refused this attestation"
        );
        return;
    }
    for refusal in refusals {
        crate::warn_err!(
            "OVERRIDE_REFUSAL_WAIVED",
            "canon evidence add: waived {}",
            refusal.violation.line()
        );
    }
    crate::warn_err!(
        "OVERRIDE_RECORDED",
        "canon evidence add: override recorded by `{}` for the {} brief refusal(s) above: {reason}",
        args.actor_id,
        refusals.len()
    );
}

/// The refusals `--override-reason` waived, as the report echoes them
/// (`data.overrides[]`): one entry per distinct refusal code.
pub(crate) fn overrides_of(
    args: &EvidenceArgs,
    refusals: &[BriefRefusal],
) -> Vec<crate::reports::Override> {
    let Some(reason) = args.override_reason.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<crate::reports::Override> = Vec::new();
    for refusal in refusals {
        let code = refusal.code();
        if !out.iter().any(|o| o.code == code) {
            out.push(crate::reports::Override {
                code: code.to_string(),
                reason: reason.clone(),
            });
        }
    }
    out
}

/// One brief that stops one scenario of a batch (0.48): the subject whose brief it is, the code a single add would refuse
/// with ([`crate::brief::hold_code`]) and the brief itself.
pub(crate) struct BriefHold {
    change: String,
    pub(crate) subject: String,
    pub(crate) code: &'static str,
    pub(crate) brief: crate::brief::BriefStatus,
}

/// The holds among the briefs a scenario answers to ([`crate::brief::attested_briefs`]).
pub(crate) fn holds_of(
    attested: Vec<(&canon_model::Subject, crate::brief::BriefStatus)>,
) -> Vec<BriefHold> {
    attested
        .into_iter()
        .filter_map(|(subject, brief)| {
            let code = crate::brief::hold_code(&brief)?;
            let change = brief
                .change
                .clone()
                .expect("a brief a scenario answers to names its change");
            Some(BriefHold {
                change,
                subject: subject.subject_id.as_str().to_string(),
                code,
                brief,
            })
        })
        .collect()
}

/// The `unreviewed-promotion` an unapproved `brief` of `subject` makes of evidence for `what`.
pub(crate) fn unapproved(
    what: &str,
    subject: &str,
    brief: &crate::brief::BriefStatus,
) -> Violation {
    Violation::new(
        FailureClass::UnreviewedPromotion,
        subject,
        format!(
            "evidence for {what}: brief not approved — {}, so the human has not answered it; {}",
            brief.unanswered(),
            brief.record()
        ),
    )
}

/// The refusal of a batch every scenario of which is skipped (0.48): today's refusal, for the most urgent reason among
/// them (`BRIEF_MIGRATION_REQUIRED`, then `BRIEF_APPROVAL_STALE`, then `BRIEF_APPROVAL_REQUIRED`), made from the holds of
/// that code only.
pub(crate) fn all_held(scenarios: &[(&ScenarioId, &[BriefHold])]) -> CliError {
    let holds = || {
        scenarios
            .iter()
            .flat_map(|(id, holds)| holds.iter().map(move |hold| (*id, hold)))
    };
    let error = if holds().any(|(_, hold)| hold.code == crate::old_briefs::CODE) {
        let mut old: Vec<crate::old_briefs::OldBrief> = Vec::new();
        for found in holds()
            .filter(|(_, hold)| hold.code == crate::old_briefs::CODE)
            .filter_map(|(_, hold)| hold.brief.old_format.as_ref())
        {
            if !old.contains(found) {
                old.push(found.clone());
            }
        }
        crate::old_briefs::refusal(&old).expect("a migration hold carries an old-format brief")
    } else {
        let code = if holds().any(|(_, hold)| hold.code == crate::brief::CHANGED_CODE) {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        };
        let lines = holds()
            .filter(|(_, hold)| hold.code == code)
            .map(|(id, hold)| unapproved(id.as_str(), &hold.subject, &hold.brief).line())
            .collect::<Vec<_>>()
            .join("\n");
        crate::cli_error::failed(code, lines).hint(atip::Hint::text(brief_stop()))
    };
    let hint = format!(
        "no record of the batch is written; {}",
        crate::cli_error::hint_text(&error).unwrap_or_default()
    );
    error.hint(atip::Hint::text(hint))
}

/// Says `BRIEF_SCENARIO_SKIPPED` for each scenario of the batch a brief stopped (0.48) and returns them as `data.briefSkipped`,
/// in the order of the batch.
pub(crate) fn say_held_back(
    scenario_ids: &[ScenarioId],
    held: &[Vec<BriefHold>],
    held_back: &[usize],
) -> Vec<BriefSkipped> {
    held_back
        .iter()
        .map(|&i| {
            let id = scenario_ids[i].as_str();
            let why = held[i]
                .iter()
                .map(|hold| match hold.code {
                    code if code == crate::old_briefs::CODE => format!("brief `{}` of `{}` is in the format canon 0.30 and earlier wrote ({code}): {}", hold.change, hold.subject, crate::served::or("`canon migrate --json` previews the rewrite", "its brief is rewritten in the current format with `canon texts put`")),
                    code if code == crate::brief::CHANGED_CODE => format!("brief `{}` of `{}` changed after its approval ({code}){}: restore the text, or the human approves it again with `canon briefs approve {}`", hold.change, hold.subject, hold.brief.what_changed(), hold.change),
                    code => format!("brief `{}` of `{}` is not approved ({code}): the human approves it with `canon briefs approve {}`", hold.change, hold.subject, hold.change),
                })
                .collect::<Vec<_>>()
                .join("; ");
            crate::json_out::warn("BRIEF_SCENARIO_SKIPPED", format!("canon evidence add: skipped {id} — {why}; the batch records no evidence for it and `canon gate check` counts it as without evidence; run the same batch again once the brief is answered"));
            BriefSkipped { scenario_id: id.to_string(), briefs: held[i].iter().map(|hold| HeldBrief { change: hold.change.clone(), subject: hold.subject.clone(), code: hold.code }).collect() }
        })
        .collect()
}

/// The [`BriefOverride`] a record carries for the brief `refusals` it
/// waived, or `None` when nothing was waived.
pub(crate) fn brief_override_of(
    args: &EvidenceArgs,
    refusals: &[BriefRefusal],
) -> Option<BriefOverride> {
    let reason = args
        .override_reason
        .as_ref()
        .filter(|_| !refusals.is_empty())?;
    Some(BriefOverride {
        reason: reason.clone(),
        waived: refusals
            .iter()
            .map(|r| WaivedViolation {
                class: r.violation.class.as_str().to_string(),
                subject: r.violation.subject.clone(),
            })
            .collect(),
        actor: Actor::new_unattributed(args.actor_id.as_str()),
    })
}
