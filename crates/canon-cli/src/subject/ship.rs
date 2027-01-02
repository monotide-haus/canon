//! What stands between a subject and `shipped`: review, proof, CI, brief and divergence violations.

#[cfg(doc)]
use super::transition::run_move;
use canon_gate::asked::{at_target, claimed_at, covers, is_excluded, missing_since};
use canon_gate::lint::{At, Level, LintPolicy, RuleId};
use canon_gate::review_gate::{malformed_findings, subject_guard};
use canon_gate::spec_coverage::{
    divergent_at, missing_cases, subject_change_ids, subject_scenarios,
};
use canon_gate::{FailureClass, GateContext, LedgerEntry, Violation, latest_verdicts};
use canon_model::{ChangeId, EvidenceVerdict, Subject, SubjectId, SubjectStatus};
use chrono::{DateTime, Utc};
use std::cell::OnceCell;
use std::path::Path;

/// What follows a reason advisory mode let a move past.
pub(crate) const ADVISORY_HINT: &str =
    "add what it names, or `canon gate check` fails on the shipped subject once the mode ends";

/// What leads every detail of the ship guard.
const SHIP_PREFIX: &str = "verifying → shipped: ";

/// What the ship guard reads besides the records of the context, each at most once for whoever holds it.
#[derive(Clone, Copy)]
pub(crate) struct ShipReads<'a, 'r> {
    pub code_tree: &'a crate::reverify::CodeTreeMemo,
    pub flow_changes: &'a crate::brief_check::FlowChangesIndex,
    pub workflows: &'a crate::workflow::record::Workflows<'r>,
    pub flow_scenarios: &'a crate::brief_check::FlowScenarios<'r>,
    pub unrefreshable: &'a OnceCell<Vec<crate::inventory::UnrefreshableRoot>>,
    /// The feature files with no scenario that fail the change being worked on ([`crate::gate::held_stubs`]).
    pub stubs: &'a OnceCell<Vec<Violation>>,
}

/// The part of the `verifying → shipped` guard `--override-reason` does not waive, for a subject that answers for the
/// changes `judged`, each violation at the level of its rule: evidence of the ledger that does not read, of whatever scenario; [`ship_gate_violations`], the roots
/// whose index cannot be refreshed, the brief check, the chores, CI runs, proofs, the review round cap and the workflows.
fn ship_blocking(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
    judged: &[ChangeId],
) -> Vec<Violation> {
    let subject_id = &subject.subject_id;
    let mut blocking: Vec<Violation> = canon_gate::ledger::unread_evidence(ctx)
        .map(|mut violation| {
            violation.detail.insert_str(0, SHIP_PREFIX);
            violation
        })
        .collect();
    blocking.extend(ship_gate_violations(ctx, subject));
    // The same decision `canon gate check` fails on (0.16 M6): shipping on
    // an index the `.feature` edits are not in would ship ungraded specs.
    blocking.extend(
        shared
            .unrefreshable
            .get_or_init(|| crate::inventory::unrefreshable_roots(repo, ctx.records()))
            .iter()
            .map(|root| root.violation(SHIP_PREFIX)),
    );
    // A change that holds a feature file with no scenario fails `canon gate check`, so nothing ships over it.
    let stubs = shared
        .stubs
        .get_or_init(|| crate::gate::held_stubs(repo))
        .iter();
    blocking.extend(stubs.cloned().map(|mut violation| {
        violation.detail.insert_str(0, SHIP_PREFIX);
        violation
    }));
    blocking.extend(crate::brief_check::ship_violations(
        repo,
        ctx,
        shared.flow_scenarios,
        subject_id,
        judged,
    ));
    blocking.extend(crate::reverify::chore_violations(
        repo,
        ctx,
        shared.code_tree,
        subject,
    ));
    blocking.extend(ci_run_violations(
        repo,
        ctx,
        shared.code_tree,
        subject_id,
        SHIP_PREFIX,
    ));
    blocking.extend(proof_violations(ctx, subject_id, SHIP_PREFIX));
    // 0.61: an over-cap review round with no escalation, on a change the subject answers for. Not waivable.
    blocking.extend(crate::round_cap::ship_violations(
        repo,
        ctx,
        &subject_change_ids(ctx, subject),
    ));
    blocking.extend(crate::workflow::commands::ship_violations(
        repo,
        ctx,
        shared.workflows,
        judged,
        SHIP_PREFIX,
        true,
        shipping_at(ctx, subject),
    ));
    blocking
}

/// What the ship guard holds against the subjects that stand `shipped` by a move made under advisory mode (0.62), less
/// what `found` says already: `canon gate check` lists it as warnings while the mode is on and fails on it after. A
/// subject shipped normally has no mark and is not asked.
pub(crate) fn shipped_under_advisory(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    unrefreshable: &OnceCell<Vec<crate::inventory::UnrefreshableRoot>>,
    found: &[Violation],
) -> Vec<Violation> {
    let marked: Vec<&Subject> = canon_gate::spec_coverage::latest_subjects(ctx)
        .into_iter()
        .filter(|s| s.status == SubjectStatus::Shipped && s.envelope.advisory.is_some())
        .collect();
    if marked.is_empty() {
        return Vec::new();
    }
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    // the gate judges the feature files with no scenario itself, whatever was shipped
    let stubs = OnceCell::from(Vec::new());
    let shared = ShipReads {
        code_tree,
        flow_changes: &flow_changes,
        workflows: &crate::workflow::record::Workflows::lazy(repo, ctx.records(), &flow_changes),
        flow_scenarios: &crate::brief_check::FlowScenarios::lazy(repo, &ctx.scenario_states),
        unrefreshable,
        stubs: &stubs,
    };
    let mut out = Vec::new();
    for subject in marked {
        for mut violation in ship_guard(repo, ctx, &shared, subject) {
            let bare = violation
                .detail
                .strip_prefix(SHIP_PREFIX)
                .unwrap_or(&violation.detail);
            let said = found.iter().any(|known| {
                known.class == violation.class
                    && known.subject == violation.subject
                    && known.detail == bare
            });
            if !said {
                violation.detail = format!(
                    "`{}` was shipped under advisory mode: {bare}",
                    subject.subject_id.as_str()
                );
                out.push(violation);
            }
        }
    }
    out
}

/// What `verifying → shipped` holds against a subject.
pub(crate) struct ShipStanding {
    /// What no override waives.
    pub(crate) held: Vec<Violation>,
    /// The review gaps `--override-reason` waives, without the transition.
    pub(crate) reviews: Vec<Violation>,
    /// The brief that is not approved, which it waives too.
    pub(crate) brief: Option<BriefGap>,
}

impl ShipStanding {
    /// What no override waives, and what one does.
    fn split(self) -> (Vec<Violation>, Vec<Violation>) {
        let mut waivable = self.reviews;
        waivable.extend(self.brief.map(|gap| gap.violation));
        (self.held, waivable)
    }
}

/// [`ShipStanding`] of `subject`, which answers for the changes `judged`, whatever the levels: the one list the move, `canon status` and
/// the red flag of a shipped subject read. `announce` is false for a caller that moves nothing ([`brief_gap`]).
pub(crate) fn ship_standing(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
    judged: &[ChangeId],
    announce: bool,
) -> ShipStanding {
    let mut held = ship_blocking(repo, ctx, shared, subject, judged);
    let (unwaivable, reviews) = review_checks(ctx, subject, SubjectStatus::Shipped);
    held.extend(unwaivable);
    ShipStanding {
        held,
        reviews,
        brief: brief_gap(
            repo,
            ctx,
            subject,
            judged,
            "verifying → shipped",
            "shipping",
            announce,
        ),
    }
}

/// Why `canon subjects move <id> --to shipped` would refuse `subject` now, in the order the refusal lists it, each without the
/// transition it names (0.68, #441); empty when the move is made. `canon status` asks before it names the move.
pub(crate) fn ship_refusals(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
) -> Vec<Violation> {
    let changes = subject_change_ids(ctx, subject);
    let judged =
        crate::brief::governing(repo, ctx, shared.flow_changes, subject, &changes).judged();
    if let Some(error) = crate::old_briefs::refusal_among(repo, &judged) {
        return vec![
            Violation::new(
                FailureClass::UnreviewedPromotion,
                subject.subject_id.as_str(),
                error.message(),
            )
            .with_command("canon migrate --json"),
        ];
    }
    let (mut held, waivable) = ship_standing(repo, ctx, shared, subject, &judged, false).split();
    held.extend(waivable);
    held.retain(Violation::blocks);
    if held.is_empty() {
        return held;
    }
    // Advisory mode lets process reasons past, when nothing else stands against the move.
    if held.iter().all(Violation::is_lint) && crate::advisory::Tolerance::of(repo).on().is_some() {
        return Vec::new();
    }
    for violation in &mut held {
        if let Some(bare) = violation.detail.strip_prefix(SHIP_PREFIX) {
            violation.detail = bare.to_string();
        }
    }
    crate::served::violations(&mut held);
    held
}

/// Everything `verifying → shipped` would hold against `subject` now, less what its own waiver covers.
fn ship_guard(
    repo: &Path,
    ctx: &GateContext,
    shared: &ShipReads<'_, '_>,
    subject: &Subject,
) -> Vec<Violation> {
    let changes = subject_change_ids(ctx, subject);
    let judged =
        crate::brief::governing(repo, ctx, shared.flow_changes, subject, &changes).judged();
    let (mut held, waivable) = ship_standing(repo, ctx, shared, subject, &judged, false).split();
    // The round cap judges open changes only, and this move closed the change: a round it was let past stays asked for.
    let passed = subject
        .envelope
        .advisory
        .as_ref()
        .map_or(&[][..], |mark| mark.passed.as_slice());
    for violation in canon_gate::review_round_cap::change_violations(ctx, &changes) {
        if passed.iter().any(|p| p.subject == violation.subject) && !held.contains(&violation) {
            held.push(violation);
        }
    }
    let waiver = subject
        .status_override
        .as_ref()
        .filter(|waiver| waiver.to == subject.status);
    held.extend(
        waivable
            .into_iter()
            .filter(|v| !waiver.is_some_and(|waiver| waiver.covers(v.class.as_str(), &v.subject))),
    );
    held
}

/// The time a ship of `subject` asks what is missing about: now, or, where it is shipped, when that was claimed.
fn shipping_at(ctx: &GateContext, subject: &Subject) -> At {
    at_target(subject, SubjectStatus::Shipped, || {
        claimed_at(ctx, &subject.subject_id).unwrap_or(subject.envelope.at)
    })
}

/// Whether a move to `target` asks about reviews or blockers.
pub(crate) fn asks_review(lint: &LintPolicy, target: SubjectStatus) -> bool {
    let missing = RuleId::REVIEW_MISSING;
    reads_findings(lint, target)
        || (lint.now(missing).level != Level::Off
            && covers(lint.settings_at(At::Now), missing, Some(target)))
}

/// Whether the policy writes, at `off` included, a rule about blockers whose scope holds `target`: a finding that does not
/// read stops the move there.
fn reads_findings(lint: &LintPolicy, target: SubjectStatus) -> bool {
    [RuleId::OPEN_BLOCKER, RuleId::BLOCKER_UNVERIFIED]
        .into_iter()
        .any(|rule| lint.is_written(rule) && covers(lint.settings_at(At::Now), rule, Some(target)))
}

/// The review checks a transition to `target` runs for
/// `subject`: `(unwaivable, waivable)` — every malformed finding
/// (unwaivable: it might be an open blocker) and [`subject_guard`]'s
/// review and open-blocker gaps (waivable).
pub(crate) fn review_checks(
    ctx: &GateContext,
    subject: &Subject,
    target: SubjectStatus,
) -> (Vec<Violation>, Vec<Violation>) {
    let unread = if reads_findings(&ctx.policy.lint, target) {
        malformed_findings(ctx)
    } else {
        Vec::new()
    };
    (unread, subject_guard(ctx, subject, target))
}

/// What the `verifying → shipped` guard would refuse `subject` on, from
/// `ctx` alone: [`ship_gate_violations`] (ownership, verdicts, cases,
/// audits, an unreadable scenario kind) and [`review_checks`], less any review gap the
/// subject's current waiver recorded (as `canon gate check` reports it
/// as an advisory). Each violation has the level of its rule. The same functions [`run_move`] runs, so `canon
/// status`'s red flag on a shipped subject (0.18 D3) and the ship guard
/// cannot disagree. The brief and the unrefreshable-index check are not
/// here: status reports both on their own.
pub(crate) fn shipped_gate_gaps(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    workflows: &crate::workflow::record::Workflows<'_>,
    subject: &Subject,
) -> Vec<Violation> {
    let mut gaps = ship_gate_violations(ctx, subject);
    gaps.extend(crate::reverify::chore_violations(
        repo, ctx, code_tree, subject,
    ));
    gaps.extend(ci_run_violations(
        repo,
        ctx,
        code_tree,
        &subject.subject_id,
        "",
    ));
    gaps.extend(proof_violations(ctx, &subject.subject_id, ""));
    let changes = subject_change_ids(ctx, subject);
    gaps.extend(crate::round_cap::ship_violations(repo, ctx, &changes));
    let governing = crate::brief::governing(repo, ctx, flow_changes, subject, &changes);
    gaps.extend(crate::workflow::commands::ship_violations(
        repo,
        ctx,
        workflows,
        &governing.judged(),
        "",
        false,
        shipping_at(ctx, subject),
    ));
    let (unwaivable, waivable) = review_checks(ctx, subject, SubjectStatus::Shipped);
    let waiver = subject
        .status_override
        .as_ref()
        .filter(|waiver| waiver.to == subject.status);
    gaps.extend(unwaivable);
    gaps.extend(
        waivable
            .into_iter()
            .filter(|v| !waiver.is_some_and(|waiver| waiver.covers(v.class.as_str(), &v.subject))),
    );
    gaps
}

/// `ci-run` where its scope holds `shipped` (0.40): the one rule `canon gate check` applies
/// ([`canon_gate::ci_run::scenario_violation`]), as of the code tree `code_tree` holds. `--override-reason`
/// does not waive it. `prefix` leads each detail (the guard's transition).
fn ci_run_violations(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    subject_id: &SubjectId,
    prefix: &str,
) -> Vec<Violation> {
    canon_gate::ci_run::subject_violations(ctx, subject_id, SubjectStatus::Shipped, || {
        code_tree.get(repo).map(str::to_string)
    })
    .into_iter()
    .map(|mut violation| {
        violation.detail = format!("{prefix}{}", violation.detail);
        violation
    })
    .collect()
}

/// `proof-level` where its scope holds `shipped` (0.56): the one rule
/// `canon gate check` applies ([`canon_gate::proof::scenario_violation`]). `--override-reason` does not waive
/// it. `prefix` leads each detail (the guard's transition).
fn proof_violations(ctx: &GateContext, subject_id: &SubjectId, prefix: &str) -> Vec<Violation> {
    canon_gate::proof::subject_violations(ctx, subject_id, SubjectStatus::Shipped)
        .into_iter()
        .map(|mut violation| {
            violation.detail = format!("{prefix}{}", violation.detail);
            violation
        })
        .collect()
}

/// The `verifying → shipped` evidence gate (contract, fail-closed). The
/// scenarios checked are the ones the subject OWNS through their
/// `@subject:` tag ([`subject_scenarios`]); there is no second,
/// hand-maintained link list to drift from the spec corpus.
///
/// Refuses, each as `uncovered-cell` with a distinguishing detail (the
/// CLOSED [`FailureClass`] set has no "divergent" or "unlinked" member —
/// by canon-gate design those are reported facts, never their own gate
/// class):
/// - the subject owns NO scenario: shipping with zero evidence is the
///   exact pass-by-seeing-nothing this gate exists to stop;
/// - an owned scenario has no ledger verdict;
/// - an owned scenario's latest verdict (for any authoring role) is
///   `Divergent`;
/// - `case-missing` names cases and an owned feature surface
///   carries no scenario of one (through the SAME
///   [`missing_cases`] rule `canon gate check` applies), so a subject cannot
///   ship on a spec that only describes its golden path;
/// - an owned scenario's latest audit is `refuted` — `false-success`
///   (0.15 D3), whatever its declared verdict — or, where the scope of
///   `audit-missing` holds `shipped`, an owned scenario
///   in the audit sample still owes an audit (`uncovered-cell`), through
///   [`canon_gate::audit::subject_audit_gaps`], the rule `canon gate
///   check` applies.
///
/// `evidence-missing`, `evidence-divergent` and `evidence-steps` are asked of every owned scenario, whatever their scope and the
/// lanes left out. What is missing is judged by the policy in force where the subject is moved, and by when it was claimed
/// where it is shipped already.
fn ship_gate_violations(gate_context: &GateContext, shipping: &Subject) -> Vec<Violation> {
    let subject_id = &shipping.subject_id;
    let subject = subject_id.as_str();
    let missing = |id: &str, since: &dyn Fn() -> DateTime<Utc>, detail: String| {
        let rule = RuleId::EVIDENCE_MISSING;
        let at = || at_target(shipping, SubjectStatus::Shipped, since);
        let level = gate_context.lint(rule, at, id, |_| true)?;
        Some(Violation::new(FailureClass::UncoveredCell, id, detail).lint(rule, level))
    };

    let owned = subject_scenarios(gate_context, subject_id);
    if owned.is_empty() {
        let set_aside = canon_gate::spec_coverage::all_scenarios(gate_context)
            .into_iter()
            .filter(|s| s.subject_id.as_ref() == Some(subject_id))
            .count();
        let why = if set_aside > 0 {
            format!(
                "every scenario tagged `@subject:{subject}` ({set_aside}) was set aside by a closed change — shipping needs evidence, not an empty set; tag the scenarios of a change that is still planned{}",
                crate::served::within(".canon/specs")
            )
        } else {
            format!(
                "no scenario is tagged `@subject:{subject}` — tag its scenarios{} and run `canon inventory sync`; shipping needs evidence, not an empty set",
                crate::served::within(".canon/specs")
            )
        };
        let since = || claimed_at(gate_context, subject_id).unwrap_or(shipping.envelope.at);
        return missing(subject, &since, format!("verifying → shipped: {why}"))
            .into_iter()
            .collect();
    }

    let verdicts = latest_verdicts(gate_context);
    // evidence of other steps than the scenario has now is no evidence of it (0.68)
    let mut violations = canon_gate::freshness::text_violations(
        gate_context,
        owned.iter().copied(),
        SHIP_PREFIX,
        |_, _| true,
    );
    for scenario in &owned {
        let sid = scenario.scenario_id.as_str().to_string();
        let entries: Vec<&LedgerEntry> = canon_gate::verdicts_of(verdicts, &sid)
            .map(|(_, entry)| entry)
            .collect();
        if entries.is_empty() {
            violations.extend(missing(
                &sid,
                &|| missing_since(gate_context, scenario),
                "verifying → shipped: no ledger verdict for this linked scenario".to_string(),
            ));
        } else if let Some(divergent) = entries
            .iter()
            .find(|e| e.verdict == EvidenceVerdict::Divergent)
            .filter(|_| !canon_gate::acceptance::is_accepted(gate_context, scenario))
        {
            let rule = RuleId::EVIDENCE_DIVERGENT;
            let at = || At::Record(divergent_at(gate_context, scenario));
            let level = gate_context.lint(rule, at, &sid, |_| true);
            violations.extend(level.map(|level| {
                let detail = canon_gate::acceptance::divergent_detail(
                    gate_context,
                    scenario,
                    &divergent.agent_id,
                );
                Violation::new(
                    FailureClass::UncoveredCell,
                    sid.clone(),
                    format!("verifying → shipped: {detail}"),
                )
                .lint(rule, level)
            }));
        }
    }

    violations.extend(
        missing_cases(
            gate_context,
            &owned,
            |settings, scenario| !is_excluded(settings, scenario),
            |at| at_target(shipping, SubjectStatus::Shipped, || at),
        )
        .into_iter()
        .map(|mut violation| {
            violation.detail = format!("verifying → shipped: {}", violation.detail);
            violation
        }),
    );
    violations.extend(
        canon_gate::audit::subject_audit_gaps(gate_context, shipping, SubjectStatus::Shipped)
            .into_iter()
            .map(|mut violation| {
                violation.detail = format!("verifying → shipped: {}", violation.detail);
                violation
            }),
    );
    violations
}

/// The `(project_id, scenario_id)` of each divergent-verdict refusal among
/// `blocking` ([`canon_gate::acceptance::DIVERGENT_DETAIL`]), for the hint
/// that names the way out.
pub(crate) fn divergent_cells(
    ctx: &GateContext,
    subject_id: &SubjectId,
    blocking: &[Violation],
) -> Vec<(String, String)> {
    let owned = subject_scenarios(ctx, subject_id);
    blocking
        .iter()
        .filter(|v| {
            v.class == FailureClass::UncoveredCell
                && v.detail.contains(canon_gate::acceptance::DIVERGENT_DETAIL)
        })
        .filter_map(|v| owned.iter().find(|s| s.scenario_id.as_str() == v.subject))
        .map(|s| {
            (
                s.project_id.as_str().to_string(),
                s.scenario_id.as_str().to_string(),
            )
        })
        .collect()
}

/// The reopen check (0.18 D3, 0.31): `shipped → verifying` needs every
/// change the subject answers for to be approved now, or to have no brief to
/// answer. Otherwise it refuses with the same `unreviewed-promotion` the
/// ship guard prints, naming every brief to approve; `--override-reason`
/// does not waive it.
pub(crate) fn reopen_violation(
    repo: &Path,
    ctx: &GateContext,
    subject: &Subject,
    judged: &[ChangeId],
) -> Option<BriefGap> {
    brief_gap(
        repo,
        ctx,
        subject,
        judged,
        "shipped → verifying",
        "reopening",
        true,
    )
}

/// What the brief check found: the violation, and, with several briefs to
/// approve, the one call that answers them all.
pub(crate) struct BriefGap {
    pub(crate) violation: Violation,
    pub(crate) call: Option<String>,
}

/// The brief check of `transition` (`verb` is how its advisory names it), the
/// ship guard's and [`reopen_violation`]: one `unreviewed-promotion` naming the
/// subject and every brief of `judged` that [`crate::brief::brief_of`], the
/// decision `canon status` reports, reads as enforced and not approved. An
/// unapproved brief that is not enforced (nothing to answer) prints an advisory
/// instead, when `announce` is set: false for a caller that moves nothing. `None`
/// when every brief is approved or not enforced, or the subject needs none.
/// `judged` is [`crate::brief::Governing::judged`]. The violation has the level of `brief-unapproved` in the policy in force; at
/// `off` no brief is looked at.
fn brief_gap(
    repo: &Path,
    ctx: &GateContext,
    subject: &Subject,
    judged: &[ChangeId],
    transition: &str,
    verb: &str,
    announce: bool,
) -> Option<BriefGap> {
    let level = ctx.policy.lint.now(RuleId::BRIEF_UNAPPROVED).level;
    if level == Level::Off {
        return None;
    }
    let states = &ctx.change_states;
    let id = subject.subject_id.as_str();
    // No adopted change at all: one status with no change, an advisory only.
    let briefs: Vec<crate::brief::BriefStatus> = if judged.is_empty() {
        crate::brief::brief_of(repo, states, subject, &[])
            .into_iter()
            .collect()
    } else {
        judged
            .iter()
            .filter_map(|change| {
                crate::brief::brief_of(repo, states, subject, std::slice::from_ref(change))
            })
            .collect()
    };
    let mut blockers: Vec<&crate::brief::BriefStatus> = Vec::new();
    for brief in briefs.iter().filter(|brief| !brief.approved) {
        if brief.enforced {
            blockers.push(brief);
            continue;
        }
        if !announce {
            continue;
        }
        let why = match &brief.change {
            Some(change) => format!(
                "its adopted change `{change}` has no brief (no {}/{change}/brief.md)",
                canon_model::paths::CHANGES_DIR
            ),
            None => format!("{id} adopts no change"),
        };
        crate::warn_err!(
            "BRIEF_UNAPPROVED_NOT_ENFORCED",
            "canon subjects move: advisory: {id}'s brief is not approved — {why}, so there is no brief to answer and {verb} is not refused"
        );
    }
    if blockers.is_empty() {
        return None;
    }
    let named = blockers
        .iter()
        .map(|brief| brief.unanswered())
        .collect::<Vec<_>>()
        .join("; ");
    let record = crate::brief::record_all(&blockers);
    let lead = match (verb, blockers.len()) {
        ("reopening", 1) => "reopening needs the approved scope, and the brief is not approved",
        ("reopening", _) => {
            "reopening needs every brief the subject answers for approved, and these are not"
        }
        _ => "brief not approved",
    };
    let call = (blockers.len() > 1).then(|| crate::brief::approve_all_call(&blockers));
    let violation = Violation::new(
        FailureClass::UnreviewedPromotion,
        id,
        format!("{transition}: {lead} — {named}; a human must answer the brief; {record}"),
    )
    .lint(RuleId::BRIEF_UNAPPROVED, level);
    Some(BriefGap { violation, call })
}
