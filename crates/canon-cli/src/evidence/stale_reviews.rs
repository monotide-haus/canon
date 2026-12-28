//! The reviews that newly written evidence leaves stale, and the command that re-pins each.

use super::report::StaleReview;
use canon_gate::review_gate::{in_effect_reviews, review_gap, ReviewGapKind};
use canon_gate::GateContext;
use canon_model::{EvidenceRecord, ProvenanceRef, Review, Scenario};

/// The in-effect pinned reviews that `written` makes stale (0.18 D2),
/// decided by the gate's own [`review_gap`]: a review is listed when,
/// judged alone, it qualifies before the write (signed, its pins
/// current) and is a [`ReviewGapKind::Stale`] gap once `written` is the
/// scenario's latest evidence. `ctx` is restored before returning.
pub(crate) fn stale_review_notices(
    ctx: &mut GateContext,
    written: &[EvidenceRecord],
) -> Vec<Review> {
    let declared: Vec<EvidenceRecord> = written
        .iter()
        .filter(|r| !r.is_audit() && r.scenario_id.is_some())
        .cloned()
        .collect();
    let touched = |s: &Scenario| {
        declared.iter().any(|r| {
            r.scenario_id.as_ref() == Some(&s.scenario_id)
                && r.project_id.as_ref().is_none_or(|p| *p == s.project_id)
        })
    };
    let scenarios: Vec<Scenario> = canon_gate::spec_coverage::latest_scenarios(ctx)
        .into_iter()
        .filter(|s| touched(s))
        .cloned()
        .collect();
    let candidates: Vec<(Scenario, Review)> = scenarios
        .iter()
        .flat_map(|s| {
            in_effect_reviews(ctx)
                .into_iter()
                .filter(|r| {
                    r.pins.is_some()
                        && r.project_id == s.project_id
                        && r.scenario_id.as_ref() == Some(&s.scenario_id)
                })
                .map(|r| (s.clone(), r.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let reviews = std::mem::take(&mut ctx.reviews);
    let mut current_before = Vec::new();
    for (scenario, review) in &candidates {
        ctx.reviews = vec![review.clone()];
        ctx.invalidate_reviews();
        current_before.push(review_gap(ctx, scenario, false).is_none());
    }
    let evidence = ctx.evidence.len();
    ctx.evidence.extend(declared);
    ctx.invalidate_evidence();
    let mut stale = Vec::new();
    for ((scenario, review), was_current) in candidates.into_iter().zip(current_before) {
        ctx.reviews = vec![review.clone()];
        ctx.invalidate_reviews();
        if was_current
            && review_gap(ctx, &scenario, false).is_some_and(|gap| gap.kind == ReviewGapKind::Stale)
        {
            stale.push(review);
        }
    }
    ctx.evidence.truncate(evidence);
    ctx.reviews = reviews;
    ctx.invalidate_derived();
    stale
}

/// One line per review `stale` names (0.18 D2): the reviewer, the
/// scenario, and the `canon reviews scenario` that re-pins it — the same
/// reviewer, actor, role, session, provenance ref, runtime labels and
/// artifacts, at the default `--rev` (`HEAD`). A record still staged makes
/// the review stale once it is promoted.
pub(crate) fn print_stale_reviews(
    stale: &[Review],
    promoted: bool,
    json: bool,
) -> Vec<StaleReview> {
    if stale.is_empty() {
        return Vec::new();
    }
    let when = if promoted {
        "is now stale"
    } else {
        "goes stale once this evidence is promoted"
    };
    stale
        .iter()
        .map(|review| {
            let repin = repin_command(review);
            crate::say!(
                json,
                "canon evidence add: review by `{}` of {} {when} (this record's verdict or checks differ from what it saw); re-pin it: {repin}",
                review.reviewer,
                review.target()
            );
            StaleReview { reviewer: review.reviewer.clone(), scenario_id: review.target().to_string(), repin }
        })
        .collect()
}

/// `canon reviews scenario` re-pinning `review` at `HEAD`, as one shell line.
fn repin_command(review: &Review) -> String {
    use canon_gate::audit::shell_quote;

    let role = review
        .envelope
        .actor
        .role
        .as_ref()
        .map_or("reviewer", |r| r.as_str());
    let mut words = vec![
        "canon reviews scenario".to_string(),
        shell_quote(review.target()),
        format!("--project {}", shell_quote(review.project_id.as_str())),
        format!("--actor {}", shell_quote(&review.envelope.actor.agent_id)),
        format!("--role {}", shell_quote(role)),
    ];
    if let Some(session) = &review.envelope.actor.session_id {
        words.push(format!("--session {}", shell_quote(session.as_str())));
    }
    words.push(match &review.provenance_ref {
        ProvenanceRef::UpstreamRef(r) => format!("--upstream-ref {}", shell_quote(r)),
        ProvenanceRef::OriginalSpecRef(r) => format!("--original-spec-ref {}", shell_quote(r)),
    });
    for (flag, value) in [
        ("--reviewer-provider", &review.reviewer_provider),
        ("--reviewer-model", &review.reviewer_model),
        ("--reviewer-harness", &review.reviewer_harness),
    ] {
        if let Some(value) = value {
            words.push(format!("{flag} {}", shell_quote(value)));
        }
    }
    words.extend(
        review
            .artifacts
            .iter()
            .map(|a| format!("--artifact {}", shell_quote(&a.path))),
    );
    words.join(" ")
}
