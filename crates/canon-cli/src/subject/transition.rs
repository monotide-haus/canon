//! `canon subjects move`: one status transition, its waivers and its writes.

use super::report::report_subject_warning;
use super::ship::{
    ADVISORY_HINT, ShipReads, asks_review, divergent_cells, reopen_violation, review_checks,
    ship_standing,
};
use super::show::report_review_guard;
use super::status::{is_valid_transition, parse_status, status_str};
use super::{Actor, find_subject};
use crate::cli_error::CliErrorExt as _;
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use canon_gate::lint::{At, Level};
use canon_gate::spec_coverage::subject_change_ids;
use canon_gate::{GateContext, GateCtx, PolicyResolution, Violation};
use canon_model::{
    ChangeId, EvidenceVerdict, HotfixInfo, RecordKind, Reopen, StatusOverride, StatusReason,
    SubjectId, SubjectStatus, WaivedViolation,
};
use canon_policy::SchemaRegistry;
use chrono::{Duration, Utc};
use std::path::Path;

/// `canon subjects move <id> --to <state>` (module doc): apply a lifecycle
/// transition. Refuses an off-chain step ([`is_valid_transition`], exit
/// `2`); for `verifying → shipped` additionally runs
/// [`ship_gate_violations`], the brief check ([`brief_gap`]) and
/// the unrefreshable-index check ([`crate::inventory::unrefreshable_roots`],
/// unwaivable),
/// and for a target the scope of a review rule covers, the review guard
/// (module doc). A violation whose rule is below `error` stops nothing: at `warn`
/// it is warned once the subject is moved. On any other it prints each by failure class and
/// exits `1` with the record UNCHANGED (fail closed), unless every
/// violation is a review check or the brief check and `override_reason`
/// waives them. The reopen `shipped → verifying` (0.18 D3) needs
/// `reason` and the approved scope ([`reopen_violation`], unwaivable),
/// runs no review guard, and records [`Reopen`]. A successful transition
/// re-stamps the subject (fresh `at`) and persists it through the routed
/// tier.
///
/// [`ship_gate_violations`]: super::ship::ship_gate_violations
///
/// [`brief_gap`]: super::ship::brief_gap
#[expect(
    clippy::too_many_arguments,
    reason = "subject transition options mirror CLI flags"
)]
pub fn run_move(
    repo: &Path,
    subject_id: &SubjectId,
    target: SubjectStatus,
    override_reason: Option<&str>,
    reason: Option<&str>,
    pir_days: Option<u32>,
    hotfix_change: Option<&ChangeId>,
    actor: Actor,
    json: bool,
) -> u8 {
    let Actor {
        id: actor_id,
        session,
    } = actor;
    for (flag, text, recorded) in [
        (
            "--override-reason",
            override_reason,
            "the accountable reason",
        ),
        ("--reason", reason, "the transition note, with the actor"),
    ] {
        if text.is_some_and(|text| text.trim().is_empty() || text.contains(['\n', '\r'])) {
            return crate::cli_error::refused(
                "SUBJECT_ARGUMENT_INVALID",
                format!(
                    "{flag} must be one non-empty line; it is recorded on the subject as {recorded}"
                ),
            )
            .hint(atip::Hint::text(
                "`canon schema subjects.move` lists the accepted arguments and their forms",
            ))
            .field(flag)
            .emit("canon subjects move", json);
        }
    }

    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => {
            return crate::read_cause::store_cli_error(&e).emit("canon subjects move", json);
        }
    };

    let mut subject = match find_subject(&registry, subject_id) {
        Ok(Some(s)) => s,
        Ok(None) => {
            return crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist", subject_id.as_str())).hint(atip::Hint::text("`canon subjects create --id <id> --domain <domain> --title <title>` creates it; check the id against the subjects `canon status` lists")).emit("canon subjects move", json);
        }
        Err(e) => {
            return crate::read_cause::repo_error(e).emit("canon subjects move", json);
        }
    };

    let current = subject.status;
    let adopts = target == SubjectStatus::Adopted;
    let hotfixes = target == SubjectStatus::Hotfixed;
    let pir_restores = current == SubjectStatus::Hotfixed
        && target != SubjectStatus::Retired
        && subject
            .hotfix
            .as_ref()
            .is_some_and(|h| h.prior_status == target);
    if !is_valid_transition(current, target)
        || (current == SubjectStatus::Hotfixed
            && target != SubjectStatus::Retired
            && !pir_restores
            && target != SubjectStatus::Verifying)
    {
        let extra = if current == SubjectStatus::Hotfixed {
            if let Some(h) = &subject.hotfix {
                format!(
                    "; leaving hotfixed must restore prior status `{}` (after PIR), move to `verifying`, or retire",
                    status_str(h.prior_status)
                )
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        return crate::cli_error::refused("SUBJECT_CONFLICT", format!("invalid transition {} → {} (allowed: proposed → specced → building → verifying → shipped, shipped → verifying to reopen with --reason, → adopted with surface review, → hotfixed with --reason, hotfixed → prior status after PIR, or any non-retired state → retired){extra}",
            status_str(current),
            status_str(target)
        )).hint(atip::Hint::text("follow the chain proposed → specced → building → verifying → shipped, or use an explicit exception transition (`--to adopted`, `--to hotfixed`, or restore prior status after PIR)")).field("/to").reason("TRANSITION").expected(["proposed", "specced", "building", "verifying", "shipped", "adopted", "hotfixed", "retired"].into_iter().filter(|s| parse_status(s).is_ok_and(|to| is_valid_transition(current, to)))).emit("canon subjects move", json);
    }
    let reopens = current == SubjectStatus::Shipped && target == SubjectStatus::Verifying;
    if (reopens || adopts || hotfixes) && reason.is_none() {
        let why = if reopens {
            format!("reopening {} (shipped → verifying)", subject_id.as_str())
        } else {
            format!("moving {} to `{}`", subject_id.as_str(), status_str(target))
        };
        return crate::cli_error::refused("SUBJECT_REASON_REQUIRED", format!("{why} needs --reason <text>: why the transition happened, recorded on the subject with the actor"))
            .field("/reason")
            .hint(atip::Hint::text(format!(
                "canon subjects move {} --to {} --reason <REASON> --as <ROLE>",
                subject_id.as_str(),
                status_str(target)
            )))
            .emit("canon subjects move", json);
    }
    if let Some(code) = crate::write_mode::refuse_unwritable_kinds(
        &canon_yaml_path,
        &[RecordKind::Subject],
        "canon subjects move",
        json,
    ) {
        return code;
    }

    let schemas = SchemaRegistry::load();
    let policy = PolicyResolution::resolve(&repo, &schemas);
    if hotfixes {
        if let Some(detail) = policy.hotfix_section_error() {
            return crate::cli_error::refused(
                "POLICY_INVALID",
                format!("`.canon/policy.yaml` has an invalid `hotfix` section ({detail}); fix `hotfix.max_pir_days` (1..=7) before entering `hotfixed`"),
            )
            .emit("canon subjects move", json);
        }
        let requested_days = pir_days.unwrap_or(policy.hotfix_max_pir_days);
        if requested_days == 0
            || requested_days > policy.hotfix_max_pir_days
            || requested_days > canon_gate::policy::MAX_HOTFIX_PIR_DAYS
        {
            return crate::cli_error::refused(
                "SUBJECT_ARGUMENT_INVALID",
                format!(
                    "--pir-days {requested_days} exceeds policy hotfix.max_pir_days ({}, hard maximum {})",
                    policy.hotfix_max_pir_days,
                    canon_gate::policy::MAX_HOTFIX_PIR_DAYS
                ),
            )
            .field("--pir-days")
            .hint(atip::Hint::text(format!(
                "pass --pir-days between 1 and {}",
                policy.hotfix_max_pir_days
            )))
            .emit("canon subjects move", json);
        }
    }
    let ships = current == SubjectStatus::Verifying && target == SubjectStatus::Shipped;
    // A policy that no longer matches its approval fails closed (0.22 D3):
    // shipping or reopening would grade against bytes no human approved, and
    // `--override-reason` waives only review checks.
    if (ships || reopens || hotfixes)
        && let Some((closed, detail)) = crate::policy_approval::closed_failure(&repo)
    {
        let error = match closed {
            crate::policy_approval::Closed::Unreadable => {
                let detail = match crate::policy_approval::approval_state(&repo) {
                    crate::policy_approval::ApprovalState::Unreadable { detail } => detail,
                    _ => detail,
                };
                crate::policy_approval::unreadable_refusal(&detail, "canon subjects move")
            }
            crate::policy_approval::Closed::Changed => {
                crate::cli_error::failed("POLICY_APPROVAL_STALE", detail)
                    .hint(atip::Hint::text(crate::policy_approval::reapprove_hint()))
            }
        };
        return error.emit("canon subjects move", json);
    }
    // A reopen moves a subject back to fix its gaps, so the review guard
    // that gates moving forward into its scope does not run on it;
    // shipping again runs it. Exception transitions (`adopted`, `hotfixed`, and PIR restoration)
    // apply their own dedicated checks below.
    let reviews =
        !reopens && !adopts && !hotfixes && !pir_restores && asks_review(&policy.lint, target);
    // Advisory mode (0.62) and the levels of the rules. Where no level can be told, nothing is judged by a default.
    let mut tolerance = crate::advisory::Tolerance::of(&repo);
    if (reviews || !policy.lint.problems().is_empty())
        && let Err(error) = tolerance.levels()
    {
        return error.emit("canon subjects move", json);
    }
    let gate_context = if ships || reviews || reopens || adopts || pir_restores {
        match GateContext::load(GateCtx::from_repo(&repo), &schemas, Utc::now())
            .map_err(|e| e.to_string())
        {
            Ok(mut ctx) => {
                // The index a refresh would write, in memory: a refusal below must leave the files as they were (spec 8.2).
                crate::inventory::overlay_stale_index(&mut ctx);
                crate::brief_findings::attach(&mut ctx);
                Some(ctx)
            }
            Err(e) => {
                return crate::read_cause::repo_error(e).emit("canon subjects move", json);
            }
        }
    } else {
        None
    };
    // The subject's adopted changes, joined from both sides (0.18 D4).
    let changes = gate_context.as_ref().map_or_else(
        || subject.change_ids.clone(),
        |ctx| subject_change_ids(ctx, &subject),
    );
    // The subject-level brief rules judge every change the subject answers
    // for (tagged, approved or chore); a pending draft blocks nothing.
    let adopted = changes.len();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let (judged, pending_drafts) = match &gate_context {
        Some(ctx) if ships || reopens || adopts => {
            let governing = crate::brief::governing(&repo, ctx, &flow_changes, &subject, &changes);
            (governing.judged(), governing.drafts)
        }
        _ => (changes, Vec::new()),
    };
    // 0.31: reopen and ship judge each of these briefs; one in the 0.30 format refuses the move.
    if (ships || reopens)
        && let Some(error) = crate::old_briefs::refusal_among(&repo, &judged)
    {
        return error.emit("canon subjects move", json);
    }
    let pending_note: Vec<String> = (!pending_drafts.is_empty())
        .then(|| crate::brief::pending_draft_line(&pending_drafts))
        .into_iter()
        .collect();

    // The brief checks of a reopen and a ship run only with the context loaded.
    let code_tree = crate::reverify::CodeTreeMemo::lazy();
    // With several briefs to approve, the one call that answers them all.
    let mut approve_call: Option<String> = None;
    let mut blocking = Vec::new();
    let mut waivable = Vec::new();
    if let (true, Some(ctx)) = (reopens, &gate_context) {
        let gap = reopen_violation(&repo, ctx, &subject, &judged);
        approve_call = gap.as_ref().and_then(|gap| gap.call.clone());
        blocking.extend(gap.map(|gap| gap.violation));
    }
    if let (true, Some(ctx)) = (adopts, &gate_context) {
        if canon_gate::exception_status::qualifying_surface_review(ctx, &repo, subject_id).is_none()
        {
            blocking.push(
                Violation::new(
                    canon_gate::FailureClass::UnreviewedPromotion,
                    subject_id.as_str(),
                    format!(
                        "moving `{}` to `adopted` requires a current passing surface review (`verdict: pass`, `fidelity: shown`) covering `{}`; record one with `canon reviews surface <surface> --subjects {} --verdict pass --fidelity shown --actor <reviewer> --session <session>`",
                        subject_id.as_str(),
                        subject_id.as_str(),
                        subject_id.as_str(),
                    ),
                )
                .with_reason("surface-review-required"),
            );
        }
        for blocker in canon_gate::review_gate::open_blockers(ctx) {
            if judged.contains(&blocker.change_id) {
                blocking.push(Violation::new(
                    canon_gate::FailureClass::OpenBlocker,
                    format!(
                        "{}#{}.{}",
                        blocker.change_id.as_str(),
                        blocker.round,
                        blocker.seq
                    ),
                    format!(
                        "open blocker finding `{}` prevents moving `{}` to `adopted`",
                        blocker.summary,
                        subject_id.as_str()
                    ),
                ));
            }
        }
        let workflows =
            crate::workflow::record::Workflows::lazy(&repo, ctx.records(), &flow_changes);
        let from_to = format!("{} → {}: ", status_str(current), status_str(target));
        let (wf_blocking, wf_waivable) = crate::workflow::commands::adopted_workflow_violations(
            &repo, ctx, &workflows, &judged, &from_to,
        );
        blocking.extend(wf_blocking);
        waivable.extend(wf_waivable);
    }
    if let (true, Some(ctx)) = (pir_restores, &gate_context) {
        let hotfix_at = subject.envelope.at;
        let owned_scenarios: std::collections::BTreeSet<canon_model::ScenarioId> =
            canon_gate::spec_coverage::subject_scenarios(ctx, subject_id)
                .into_iter()
                .map(|s| s.scenario_id.clone())
                .collect();
        let has_surface_pass = canon_gate::exception_status::latest_surface_reviews(ctx)
            .into_values()
            .any(|r| {
                r.envelope.at >= hotfix_at
                    && r.surface.as_ref().is_some_and(|sr| {
                        sr.passes_for(subject_id)
                            && canon_gate::exception_status::compute_surface_meaning_digest(
                                ctx,
                                &repo,
                                &sr.subjects,
                            ) == sr.meaning_digest
                            && !canon_gate::exception_status::surface_code_scope_changed(&repo, r)
                    })
            });
        if let Some(hotfix_change_id) = subject.hotfix.as_ref().and_then(|h| h.change_id.as_ref()) {
            let has_evidence = ctx.evidence.iter().any(|e| {
                e.envelope.at >= hotfix_at
                    && e.effective_verdict() == EvidenceVerdict::Faithful
                    && (e
                        .task_id
                        .as_ref()
                        .is_some_and(|t| &t.change_id() == hotfix_change_id)
                        || e.scenario_id
                            .as_ref()
                            .is_some_and(|s| owned_scenarios.contains(s)))
            });
            let has_review = has_surface_pass
                || ctx.reviews.iter().any(|r| {
                    r.envelope.at >= hotfix_at
                        && r.outcome.is_signed()
                        && ((r.change_id.as_ref() == Some(hotfix_change_id) && !r.is_plan())
                            || r.scenario_id
                                .as_ref()
                                .is_some_and(|s| owned_scenarios.contains(s)))
                });
            if !has_evidence {
                blocking.push(Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    hotfix_change_id.as_str(),
                    format!(
                        "PIR restoration of `{}` requires passing evidence for hotfix change `{}` recorded after entering `hotfixed`",
                        subject_id.as_str(),
                        hotfix_change_id.as_str()
                    ),
                ));
            }
            if !has_review {
                blocking.push(Violation::new(
                    canon_gate::FailureClass::UnreviewedPromotion,
                    hotfix_change_id.as_str(),
                    format!(
                        "PIR restoration of `{}` requires a signed review for hotfix change `{}` (or a passing surface review) recorded after entering `hotfixed`",
                        subject_id.as_str(),
                        hotfix_change_id.as_str()
                    ),
                ));
            }
            for blocker in canon_gate::review_gate::open_blockers(ctx) {
                if &blocker.change_id == hotfix_change_id {
                    blocking.push(Violation::new(
                        canon_gate::FailureClass::OpenBlocker,
                        format!("{}#{}.{}", blocker.change_id.as_str(), blocker.round, blocker.seq),
                        format!(
                            "open blocker `{}` on hotfix change `{}` must be closed before PIR restoration",
                            blocker.summary,
                            hotfix_change_id.as_str()
                        ),
                    ));
                }
            }
        } else {
            let has_evidence = has_surface_pass
                || ctx.evidence.iter().any(|e| {
                    e.envelope.at >= hotfix_at
                        && e.effective_verdict() == EvidenceVerdict::Faithful
                        && e.scenario_id
                            .as_ref()
                            .is_some_and(|s| owned_scenarios.contains(s))
                });
            let has_review = has_surface_pass
                || ctx.reviews.iter().any(|r| {
                    r.envelope.at >= hotfix_at
                        && r.outcome.is_signed()
                        && r.scenario_id
                            .as_ref()
                            .is_some_and(|s| owned_scenarios.contains(s))
                });
            if !has_evidence || !has_review {
                blocking.push(Violation::new(
                    canon_gate::FailureClass::UnreviewedPromotion,
                    subject_id.as_str(),
                    format!(
                        "PIR restoration of `{}` requires post-hotfix passing evidence and a signed review (or a passing surface review covering `{}`)",
                        subject_id.as_str(),
                        subject_id.as_str()
                    ),
                ));
            }
        }
    }
    report_review_guard(&policy, current, target, adopted);
    if let (true, Some(ctx)) = (reviews, &gate_context) {
        if !ships {
            // the ship guard's own list, below, holds the same for a ship
            blocking.extend(
                canon_gate::ledger::unread_evidence(ctx).map(|mut violation| {
                    let from_to = format!("{} → {}: ", status_str(current), status_str(target));
                    violation.detail.insert_str(0, &from_to);
                    violation
                }),
            );
            let (unwaivable, gaps) = review_checks(ctx, &subject, target);
            blocking.extend(unwaivable);
            waivable.extend(gaps);
        }
        if let Some(note) =
            canon_gate::review_gate::unmigrated_review_note(ctx).map(crate::served::gate_said)
        {
            crate::warn_err!(
                "REVIEW_RECORDS_UNMIGRATED",
                "canon subjects move: advisory: {note}"
            );
        }
    }
    let mut brief_gap = None;
    if let (true, Some(ctx)) = (ships, &gate_context) {
        let shared = ShipReads {
            code_tree: &code_tree,
            flow_changes: &flow_changes,
            workflows: &crate::workflow::record::Workflows::lazy(
                &repo,
                ctx.records(),
                &flow_changes,
            ),
            flow_scenarios: &crate::brief_check::FlowScenarios::lazy(&repo, &ctx.scenario_states),
            unrefreshable: &std::cell::OnceCell::new(),
            stubs: &std::cell::OnceCell::new(),
        };
        let standing = ship_standing(&repo, ctx, &shared, &subject, &judged, true);
        blocking.extend(standing.held);
        waivable.extend(standing.reviews);
        brief_gap = standing.brief;
    }
    // Below `error` a rule holds nothing back: what it finds is no refusal, and needs no override and no answer.
    let mut told: Vec<Violation> = Vec::new();
    told.extend(blocking.extract_if(.., |violation| !violation.blocks()));
    if brief_gap
        .as_ref()
        .is_some_and(|gap| !gap.violation.blocks())
    {
        told.extend(brief_gap.take().map(|gap| gap.violation));
    }
    if approve_call.is_some() && blocking.is_empty() {
        approve_call = None;
    }
    for violation in &mut waivable {
        violation.detail = format!(
            "{} → {}: {}",
            status_str(current),
            status_str(target),
            violation.detail
        );
    }
    told.extend(waivable.extract_if(.., |violation| !violation.blocks()));
    told.retain(|violation| violation.level() == Some(Level::Warn));
    approve_call = approve_call.or_else(|| brief_gap.as_ref().and_then(|gap| gap.call.clone()));
    let review_gaps = !waivable.is_empty();
    // Whether a scenario lacks its review or a blocker is still open: a blocker closed `fixed` names its own step.
    let unreviewed = waivable.iter().any(|v| {
        !v.subject.starts_with("workflow ")
            && !canon_gate::remedy::is_reverify(v)
            && canon_gate::remedy::brief_review_step(v).is_none()
            && canon_gate::remedy::look_step(v).is_none()
    });
    waivable.extend(brief_gap.iter().map(|gap| gap.violation.clone()));
    // A brief edited after its approval (0.62.2) stops neither move: the record names it.
    let carried: Vec<crate::brief::Carried> = match &gate_context {
        Some(ctx) if ships || reopens => judged
            .iter()
            .filter_map(|change| {
                crate::brief::brief_of(
                    &repo,
                    &ctx.change_states,
                    &subject,
                    std::slice::from_ref(change),
                )
            })
            .filter_map(|brief| crate::brief::carried(ctx, &brief))
            .collect(),
        _ => Vec::new(),
    };

    // A server words the findings once they are all gathered. What `canon gate check` compares with its own, the ship
    // guard's, stays as the gate wrote it until the check words both.
    crate::served::violations(&mut blocking);
    crate::served::violations(&mut waivable);
    crate::served::violations(&mut told);

    // Advisory mode (0.62): the move is made when only process reasons stand against it. One reason of another kind
    // refuses it with every reason named, as without the mode. What `--override-reason` waives stays an override.
    let overridden = override_reason.is_some();
    let only_process = blocking
        .iter()
        .chain(waivable.iter().filter(|_| !overridden))
        .all(Violation::is_lint);
    let anything = !blocking.is_empty() || (!overridden && !waivable.is_empty());
    if anything && only_process && tolerance.on().is_some() {
        let mut passed = std::mem::take(&mut blocking);
        if !overridden {
            passed.append(&mut waivable);
        }
        for violation in passed {
            let cause = crate::gate_refusal::Cause::of_class(violation.class, violation.line());
            let refusal = crate::gate_refusal::refusal(vec![cause], ADVISORY_HINT);
            let judged = violation.rule().map_or(Ok(()), |rule| {
                tolerance.judge(rule, At::Now, refusal, &violation.subject)
            });
            if let Err(error) = judged {
                return error.emit("canon subjects move", json);
            }
        }
    }

    if !blocking.is_empty() {
        let mut hints: Vec<String> = crate::reverify::look_hints(blocking.iter().chain(&waivable));
        hints.extend(crate::reverify::hint(
            &repo,
            gate_context.as_ref(),
            &code_tree,
            &subject,
            &blocking.iter().chain(&waivable).collect::<Vec<_>>(),
        ));
        hints.extend(crate::reverify::brief_review_hints(
            blocking.iter().chain(&waivable),
        ));
        if let Some(ctx) = &gate_context {
            let divergent = divergent_cells(ctx, subject_id, &blocking);
            if !divergent.is_empty() {
                hints.push(canon_gate::acceptance::hint(&divergent));
            }
        }
        if override_reason.is_some() {
            hints.push("--override-reason waives only waivable checks (such as review checks or a later-attached workflow version after an earlier version completed); the blocking violations above still refuse this transition".to_string());
        }
        hints.extend(approve_call.iter().map(|call| {
            format!("the human answers every brief named above with one call: {call}")
        }));
        if hints.is_empty() {
            hints.push("fix each violation above (`canon gate check` lists them with their causes), then run this transition again".to_string());
        }
        hints.extend(pending_note.iter().cloned());
        let causes = blocking
            .iter()
            .chain(&waivable)
            .map(|v| crate::gate_refusal::Cause::of_class(v.class, v.line()))
            .collect();
        return crate::gate_refusal::refusal(causes, &hints.join("; "))
            .emit("canon subjects move", json);
    }

    // A waiver, a reopen note, a hotfix record, and a transition reason belong to the
    // transition that needed them: every write starts without any, so
    // none carries forward.
    subject.status_override = None;
    subject.reopen = None;
    subject.status_reason = None;
    subject.hotfix = None;
    if !waivable.is_empty() {
        let Some(reason) = override_reason else {
            let mut fixes: Vec<String> = Vec::new();
            if unreviewed {
                fixes.push("record an independent review (`canon reviews scenario`) and close blocker findings".to_string());
            }
            if waivable.iter().any(|v| v.subject.starts_with("workflow ")) {
                fixes.push(
                    "complete the pending workflow steps (`canon workflows status <change>`)"
                        .to_string(),
                );
            }
            fixes.extend(crate::reverify::look_hints(&waivable));
            fixes.extend(crate::reverify::brief_review_hints(&waivable));
            if brief_gap.is_some() {
                fixes.push(match &approve_call {
                    Some(call) => format!("get the human's answer to the briefs; {call}"),
                    None => "get the human's answer to the brief (show it with `canon briefs get --body`, ask, and record an explicit approval with `canon briefs approve --relayed-via <tool> --relay-ref <source>`)".to_string(),
                });
            }
            let reverify: Vec<&Violation> = waivable
                .iter()
                .filter(|v| canon_gate::remedy::is_reverify(v))
                .collect();
            if reverify
                .iter()
                .any(|v| !canon_gate::remedy::is_scoped_reverify(v))
            {
                let commands = gate_context.as_ref().map_or_default(|ctx| {
                    crate::reverify::batch_commands_of(&repo, ctx, &code_tree, &subject)
                });
                fixes.push(match commands.as_slice() {
                    [] => "record the suite again with `canon evidence add-all` and a --report for each test report of the suite (a review stays current while the verdicts and checks are the same)".to_string(),
                    many => format!("record the suite again for the scenarios named with {} (a review stays current while the verdicts and checks are the same)", many.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join("; ")),
                });
            } else if !reverify.is_empty() {
                fixes.push("record evidence again for the scenarios named with `canon evidence add --project <root> --scenario <id> --report <junit|cucumber|swift-testing>:<path> --role implementer`, one each (a review stays current while the verdicts and checks are the same)".to_string());
            }
            let causes = waivable
                .iter()
                .map(|v| crate::gate_refusal::Cause::of_class(v.class, v.line()))
                .collect();
            return crate::gate_refusal::refusal(
                causes,
                &format!(
                    "{}, or pass --override-reason <text> to move anyway; the waiver is recorded on the subject{}{}",
                    fixes.join("; "),
                    if review_gaps { " and `canon gate check` keeps listing these gaps" } else { "" },
                    pending_note.iter().map(|note| format!("; {note}")).collect::<String>()
                ))
                .emit("canon subjects move", json);
        };
        for v in &waivable {
            crate::warn_err!(
                "OVERRIDE_REFUSAL_WAIVED",
                "canon subjects move: waived {}",
                v.line()
            );
        }
        let waived: std::collections::BTreeSet<WaivedViolation> = waivable
            .iter()
            .map(|v| WaivedViolation {
                class: v.class.as_str().to_string(),
                subject: v.subject.clone(),
            })
            .collect();
        let count = waived.len();
        subject.status_override = Some(StatusOverride {
            to: target,
            reason: reason.to_string(),
            waived: waived.into_iter().collect(),
            actor: crate::role::attributed(actor_id, None, session),
        });
        crate::warn_err!(
            "OVERRIDE_RECORDED",
            "canon subjects move: override recorded by `{actor_id}` for the {count} violation(s) above: {reason}; a gap that appears later is not covered"
        );
    } else if override_reason.is_some() {
        crate::warn_err!(
            "OVERRIDE_REASON_UNUSED",
            "canon subjects move: --override-reason not recorded — no review check refused this transition"
        );
    }
    if let (true, Some(reason)) = (reopens, reason) {
        let change = judged.last().cloned();
        let into = match &change {
            Some(change) => format!(
                "keep the follow-up in its approved change `{}`",
                change.as_str()
            ),
            None => "keep the follow-up in its change".to_string(),
        };
        crate::warn_err!(
            "SUBJECT_REOPENED",
            "canon subjects move: reopened `{}` from shipped, recorded by `{actor_id}`: {reason}; {into}, then scenario, evidence and review; shipping again runs every guard",
            subject_id.as_str()
        );
        subject.reopen = Some(Reopen {
            reason: reason.to_string(),
            change,
            actor: crate::role::attributed(actor_id, None, session),
        });
    }
    if let Some(reason) = reason {
        subject.status_reason = Some(StatusReason {
            reason: reason.to_string(),
            actor: crate::role::attributed(actor_id, None, session),
        });
    }

    let now = Utc::now();
    if hotfixes {
        let effective_pir_days = pir_days.unwrap_or(policy.hotfix_max_pir_days);
        subject.hotfix = Some(HotfixInfo {
            prior_status: current,
            change_id: hotfix_change.cloned(),
            pir_due_at: now + Duration::days(i64::from(effective_pir_days)),
            reason: reason.unwrap_or_default().to_string(),
            actor: crate::role::attributed(actor_id, None, session),
        });
    }

    subject.status = target;
    subject.envelope.at = now;
    subject.envelope.schema = RecordKind::Subject.schema_version();
    subject.envelope.digest = None;
    subject.envelope.authority = Some(crate::authority::for_policy(&repo));
    // The mark is this move's own, as the waiver is: an earlier one never carries over.
    subject.envelope.advisory = tolerance.mark();
    subject.approval_carried = carried.iter().map(|carried| carried.note.clone()).collect();
    // Every refusal is behind us: the refresh this writer owes (`effectNote`) happens now, with the write it belongs to.
    crate::inventory::refresh_stale_index(&repo, "canon subjects move");
    match registry.persist(&subject) {
        Ok(_) => {
            tolerance.say("canon subjects move");
            crate::gate_refusal::warn("canon subjects move", &told);
            crate::brief::say_carried("canon subjects move", &carried);
            let pending: Vec<crate::json_out::Warning> = pending_note
                .iter()
                .map(|note| crate::json_out::Warning::new("BRIEF_DRAFT_PENDING", note.clone()))
                .collect();
            report_subject_warning(
                &repo,
                &subject,
                "move",
                Some(true),
                json,
                &format!(
                    "canon subjects move: {} → {} — {}",
                    subject_id.as_str(),
                    status_str(target),
                    crate::write_mode::DIRECT
                ),
                &pending,
            );
            0
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon subjects move", json),
    }
}
