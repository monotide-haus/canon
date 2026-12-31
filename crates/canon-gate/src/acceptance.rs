//! Accepted divergence (0.22 D1): a known gap a reviewer accepted, which
//! the ship guard and `canon gate check` count as covered while it holds.
//!
//! The record is a [`Divergence`] whose status is
//! [`DivergenceStatus::Accepted`]: the same fact stream as `divergence
//! defer` and `resolve` (this scenario departs from its spec, and this is
//! what was decided), written by `canon divergences accept`. It pins the
//! evidence it saw, the way a review does, so it is read here rather than
//! through the divergence fold: the fold orders records by an integrator
//! `run_seq`, and an acceptance must not depend on another role's counter.
//!
//! An acceptance holds for a scenario while ALL of these are true:
//! - it is the scenario's latest acceptance (by record time);
//! - the scenario's latest evidence still says what it pinned (its verdict
//!   and the checks it bound, [`crate::freshness`]), so a different
//!   verdict or different checks end it ([`Held::Stale`]);
//! - it has not reached its `expiry` ([`Held::Expired`]).
//!
//! Anything else leaves the divergent verdict blocking, with a detail
//! naming why. A cell the acceptance covers is never silent:
//! [`accepted_divergences`] lists it for `status` and `gate check`.

use canon_model::records::{Divergence, DivergenceStatus};
use std::collections::BTreeSet;

use canon_model::{
    EvidenceJudgmentKind, EvidenceVerdict, ProjectId, Scenario, ScenarioId, SessionId,
};
use chrono::{DateTime, Utc};

use crate::context::GateContext;
use crate::freshness::{current_checks, current_checks_for, evidence_current};
use crate::ledger::{latest_validations, latest_verdicts, validations_of, verdicts_of};
use crate::spec_coverage::latest_scenarios;

/// The text a divergent-verdict violation carries after its class and
/// subject, up to the actor: callers that need to recognise the refusal
/// (to attach [`hint`]) match on it.
pub const DIVERGENT_DETAIL: &str = "latest verdict is divergent";

/// One recorded acceptance of a divergent scenario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceptance {
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub tracking: String,
    pub reason: String,
    pub expiry: Option<DateTime<Utc>>,
    /// Who accepted it (`Divergence.reviewer`).
    pub reviewer: String,
    /// Set when an agent recorded the acceptance for the human (0.32).
    pub relay: Option<canon_model::ApprovalRelay>,
}

impl Acceptance {
    /// `accepted-divergence <id> — <tracking> (expires <date>)` (and ` (relayed by <role> <actor> via <tool>)` for a relayed acceptance), the line
    /// `canon status` and `canon gate check` list.
    pub fn line(&self) -> String {
        let expires = match self.expiry {
            Some(expiry) => format!("expires {}", expiry.format("%Y-%m-%d")),
            None => "no expiry".to_string(),
        };
        let relayed = self
            .relay
            .as_ref()
            .map_or_default(|r| format!(" (relayed by {} {} via {})", r.role, r.actor, r.tool));
        format!(
            "accepted-divergence {} — {} ({expires}){relayed}",
            self.scenario_id.as_str(),
            self.tracking
        )
    }
}

/// Whether the latest acceptance of a scenario still holds, and if not why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    Holds(Acceptance),
    /// The scenario's latest evidence says something else than it did at the acceptance.
    Stale(Acceptance),
    /// The acceptance's `expiry` has passed.
    Expired(Acceptance),
}

fn acceptance_of(record: &Divergence) -> Option<Acceptance> {
    let DivergenceStatus::Accepted {
        reason,
        tracking,
        expiry,
        relay,
        ..
    } = &record.status
    else {
        return None;
    };
    Some(Acceptance {
        project_id: record.project_id.clone(),
        scenario_id: record.scenario_id.clone(),
        tracking: tracking.clone(),
        reason: reason.clone(),
        expiry: *expiry,
        reviewer: record.reviewer.clone(),
        relay: relay.clone(),
    })
}

/// The latest acceptance of `scenario` for a specific `(role, judgment_kind)` cell,
/// falling back to a legacy wildcard acceptance (`role: None`) for `Verification`.
pub fn held_for(
    ctx: &GateContext,
    scenario: &Scenario,
    role: Option<&str>,
    judgment_kind: EvidenceJudgmentKind,
) -> Option<Held> {
    let fold = ctx.acceptance_fold();
    let specific = fold.get(&(
        scenario.project_id.clone(),
        scenario.scenario_id.clone(),
        role.map(str::to_string),
        judgment_kind,
    ));
    let (idx, is_wildcard) = match specific {
        Some(&i) => (i, false),
        None if judgment_kind == EvidenceJudgmentKind::Verification => {
            let &i = fold.get(&(
                scenario.project_id.clone(),
                scenario.scenario_id.clone(),
                None,
                EvidenceJudgmentKind::Verification,
            ))?;
            (i, true)
        }
        None => return None,
    };
    let latest = &ctx.divergences[idx];
    let DivergenceStatus::Accepted { checks, .. } = &latest.status else {
        return None;
    };
    let acceptance = acceptance_of(latest)?;
    let now_pins = if is_wildcard {
        current_checks(ctx, scenario)
    } else {
        current_checks_for(ctx, scenario, role, judgment_kind)
    };
    if !evidence_current(checks.as_deref(), &now_pins) {
        return Some(Held::Stale(acceptance));
    }
    if acceptance.expiry.is_some_and(|expiry| ctx.now >= expiry) {
        return Some(Held::Expired(acceptance));
    }
    Some(Held::Holds(acceptance))
}

/// Legacy/convenience lookup: the latest verification acceptance of `scenario` (or first holding one).
pub fn held(ctx: &GateContext, scenario: &Scenario) -> Option<Held> {
    let mut fallback: Option<Held> = None;
    if let Some(h) = held_for(ctx, scenario, None, EvidenceJudgmentKind::Verification) {
        if matches!(h, Held::Holds(_)) {
            return Some(h);
        }
        fallback = Some(h);
    }
    let verdicts = latest_verdicts(ctx);
    for ((_, role), entry) in verdicts_of(verdicts, scenario.scenario_id.as_str()) {
        if entry.verdict == EvidenceVerdict::Divergent
            && let Some(h) = held_for(
                ctx,
                scenario,
                role.as_deref(),
                EvidenceJudgmentKind::Verification,
            )
        {
            if matches!(h, Held::Holds(_)) {
                return Some(h);
            }
            fallback.get_or_insert(h);
        }
    }
    let validations = latest_validations(ctx);
    for ((_, role), entry) in validations_of(validations, scenario.scenario_id.as_str()) {
        if entry.verdict == EvidenceVerdict::Divergent
            && let Some(h) = held_for(
                ctx,
                scenario,
                role.as_deref(),
                EvidenceJudgmentKind::Validation,
            )
        {
            if matches!(h, Held::Holds(_)) {
                return Some(h);
            }
            fallback.get_or_insert(h);
        }
    }
    fallback
}

/// Returns the first uncovered divergent judgment `(judgment_kind, role, agent_id)` of
/// `scenario` per the 0.58a F3 decision table, or `None` when the scenario has no
/// verification yet (uncovered, never divergent) or when every divergent verification
/// and validation is covered by a holding acceptance.
pub fn uncovered_divergence(
    ctx: &GateContext,
    scenario: &Scenario,
) -> Option<(EvidenceJudgmentKind, Option<String>, String)> {
    let verdicts = latest_verdicts(ctx);
    let ver_entries: Vec<_> = verdicts_of(verdicts, scenario.scenario_id.as_str()).collect();
    if ver_entries.is_empty() {
        // F3 decision table: without verification, validation alone never makes a scenario divergent.
        return None;
    }
    for ((_, role), entry) in &ver_entries {
        if entry.verdict == EvidenceVerdict::Divergent
            && !matches!(
                held_for(
                    ctx,
                    scenario,
                    role.as_deref(),
                    EvidenceJudgmentKind::Verification
                ),
                Some(Held::Holds(_))
            )
        {
            return Some((
                EvidenceJudgmentKind::Verification,
                role.clone(),
                entry.agent_id.clone(),
            ));
        }
    }
    let validations = latest_validations(ctx);
    for ((_, role), entry) in validations_of(validations, scenario.scenario_id.as_str()) {
        if entry.verdict == EvidenceVerdict::Divergent
            && !matches!(
                held_for(
                    ctx,
                    scenario,
                    role.as_deref(),
                    EvidenceJudgmentKind::Validation
                ),
                Some(Held::Holds(_))
            )
        {
            return Some((
                EvidenceJudgmentKind::Validation,
                role.clone(),
                entry.agent_id.clone(),
            ));
        }
    }
    None
}

/// Whether `scenario` has a verification, has at least one divergent verification or validation,
/// and every divergent judgment is covered by a holding acceptance (0.58a F3 decision table).
pub fn is_accepted(ctx: &GateContext, scenario: &Scenario) -> bool {
    let verdicts = latest_verdicts(ctx);
    let ver_entries: Vec<_> = verdicts_of(verdicts, scenario.scenario_id.as_str()).collect();
    if ver_entries.is_empty() {
        return false;
    }
    let validations = latest_validations(ctx);
    let has_divergent = ver_entries
        .iter()
        .any(|(_, e)| e.verdict == EvidenceVerdict::Divergent)
        || validations_of(validations, scenario.scenario_id.as_str())
            .any(|(_, e)| e.verdict == EvidenceVerdict::Divergent);
    has_divergent && uncovered_divergence(ctx, scenario).is_none()
}

/// Whether `scenario` counts as `validated` in `canon status` (0.58a F3):
/// has a verification, has at least one role whose latest validation is `faithful`,
/// and has no role whose latest validation is `divergent`.
pub fn is_validated(ctx: &GateContext, scenario: &Scenario) -> bool {
    let verdicts = latest_verdicts(ctx);
    if verdicts_of(verdicts, scenario.scenario_id.as_str())
        .next()
        .is_none()
    {
        return false;
    }
    let validations = latest_validations(ctx);
    let mut has_faithful = false;
    for (_, entry) in validations_of(validations, scenario.scenario_id.as_str()) {
        if entry.verdict == EvidenceVerdict::Divergent {
            return false;
        }
        if entry.verdict == EvidenceVerdict::Faithful {
            has_faithful = true;
        }
    }
    has_faithful
}

/// The detail of a divergent-verdict violation for `scenario`, whose
/// divergent evidence was attested by `by`: [`DIVERGENT_DETAIL`], and when
/// an acceptance exists but does not hold, why.
pub fn divergent_detail(ctx: &GateContext, scenario: &Scenario, by: &str) -> String {
    let base = format!("{DIVERGENT_DETAIL} (by {by})");
    match held(ctx, scenario) {
        Some(Held::Stale(a)) => format!(
            "{base}; the acceptance by {} (tracking {}) is stale — the latest evidence says a different verdict or names different checks than it did",
            a.reviewer, a.tracking
        ),
        Some(Held::Expired(a)) => format!(
            "{base}; the acceptance by {} (tracking {}) expired {}",
            a.reviewer,
            a.tracking,
            a.expiry
                .map_or_else(String::new, |e| e.format("%Y-%m-%d").to_string())
        ),
        Some(Held::Holds(_)) | None => base,
    }
}

/// The hint every divergent-verdict refusal carries: fix and re-attest, or
/// accept the known gap. `cells` are `(project_id, scenario_id)` pairs.
pub fn hint(cells: &[(String, String)]) -> String {
    let (project, scenario) = cells
        .first()
        .cloned()
        .unwrap_or_else(|| ("<project-id>".to_string(), "<scenario-id>".to_string()));
    let more = if cells.len() > 1 {
        format!(
            " (name the other {} scenario ids as further operands)",
            cells.len() - 1
        )
    } else {
        String::new()
    };
    format!(
        "fix the behavior and re-attest (`canon evidence add --scenario {scenario} --project {project} … --verification faithful`), or record a known gap a reviewer accepts: `canon divergences accept {scenario} --project {project} --reason <text> --tracking <issue-url-or-ref> [--expiry YYYY-MM-DD] --actor <id> --role reviewer`{more}; acceptance is a reviewer step from a session other than the evidence's, and a changed verdict or check, or its expiry, ends it"
    )
}

/// Every accepted divergence that holds right now: a live scenario with a verification
/// whose divergent verification or validation is covered by a holding acceptance.
pub fn accepted_divergences(ctx: &GateContext) -> Vec<Acceptance> {
    let mut out: Vec<Acceptance> = latest_scenarios(ctx)
        .into_iter()
        .filter(|s| is_accepted(ctx, s))
        .filter_map(|s| match held(ctx, s)? {
            Held::Holds(acceptance) => Some(acceptance),
            Held::Stale(_) | Held::Expired(_) => None,
        })
        .collect();
    out.sort_by(|a, b| (&a.project_id, &a.scenario_id).cmp(&(&b.project_id, &b.scenario_id)));
    out
}

/// Why an acceptance is refused: the evidence is not divergent (`DIVERGENCE_CONFLICT`, reason `NOT_DIVERGENT`) or the acceptor
/// attested it (`DIVERGENCE_DENIED`, reason `SELF_ATTESTED`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// What the refusal is.
    pub kind: RefusalKind,
    /// The sentence that names the scenario and the cause.
    pub message: String,
}

/// The condition of a [`Refusal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalKind {
    /// The scenario's latest evidence is not divergent, or there is none: a state conflict.
    NotDivergent,
    /// The acceptor, or the session, attested the evidence: only an independent reviewer accepts.
    SelfAttested,
}

impl Refusal {
    fn not_divergent(message: String) -> Self {
        Self {
            kind: RefusalKind::NotDivergent,
            message,
        }
    }

    fn self_attested(message: String) -> Self {
        Self {
            kind: RefusalKind::SelfAttested,
            message,
        }
    }
}

/// Why `reviewer`, acting as `actor_id` in `session`, cannot accept
/// `scenario`'s divergence now; `None` when they can. Acceptance needs the
/// scenario's latest evidence (for some role) to be divergent, and no
/// evidence record of the scenario by the same actor or from the same
/// session: the reviewer must be independent of whoever attested it.
pub fn refusal(
    ctx: &GateContext,
    scenario: &Scenario,
    reviewer: &str,
    actor_id: &str,
    session: Option<&SessionId>,
) -> Option<Refusal> {
    let id = scenario.scenario_id.as_str();
    let verdicts = latest_verdicts(ctx);
    let validations = latest_validations(ctx);
    let latest_ver: Vec<_> = verdicts_of(verdicts, id).map(|(_, entry)| entry).collect();
    let latest_val: Vec<_> = validations_of(validations, id)
        .map(|(_, entry)| entry)
        .collect();
    if latest_ver.is_empty() && latest_val.is_empty() {
        return Some(Refusal::not_divergent(format!(
            "{id} has no evidence: only a divergent verdict can be accepted as a known gap"
        )));
    }
    let any_divergent = latest_ver
        .iter()
        .chain(latest_val.iter())
        .any(|e| e.verdict == EvidenceVerdict::Divergent);
    if !any_divergent {
        let seen = latest_ver
            .iter()
            .chain(latest_val.iter())
            .map(|e| {
                serde_json::to_value(e.verdict)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default()
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ");
        return Some(Refusal::not_divergent(format!(
            "{id}'s latest evidence is not divergent ({seen}): there is no gap to accept"
        )));
    }
    // included: the archive is read explicitly (`crate::history`).
    let evidence = crate::history::scenario_history(ctx, scenario);
    for e in &evidence {
        match (e.envelope.actor.session_id.as_ref(), session) {
            (Some(ev_sess), Some(acc_sess)) => {
                if ev_sess == acc_sess {
                    return Some(Refusal::self_attested(format!(
                        "session `{}` attested {id}'s evidence; acceptance is an independent reviewer's step, from a session other than the evidence's",
                        acc_sess.as_str()
                    )));
                }
            }
            _ => {
                if let Some(same) = [reviewer, actor_id]
                    .into_iter()
                    .find(|who| *who == e.envelope.actor.agent_id)
                {
                    return Some(Refusal::self_attested(format!(
                        "`{same}` attested {id}'s evidence; acceptance is an independent reviewer's step, from a distinct session or by an actor other than the evidence's"
                    )));
                }
            }
        }
    }
    None
}

/// The `evidence_sha` of `scenario`'s newest evidence record that carries
/// one, for the acceptance's `sha` field. The newest record that carries
/// one need not be the latest record, so this reads the archive too
/// (`crate::history`).
pub fn evidence_sha(ctx: &GateContext, scenario: &Scenario) -> Option<canon_model::Sha> {
    crate::history::scenario_history(ctx, scenario)
        .into_iter()
        .filter(|e| e.evidence_sha.is_some())
        .max_by_key(|e| e.envelope.at)
        .and_then(|e| e.evidence_sha.clone())
}
