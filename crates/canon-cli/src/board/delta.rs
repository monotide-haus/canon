//! Period delta, burn-up, stale-ask detection, and 3-line hot-sheet calculation for `canon board`
//! (`docs/design/020-plan-graph.md#portfolio-delta`).

use std::collections::{BTreeSet, HashMap};

use canon_model::work_event::WorkState;
use canon_model::MilestoneContent;
use chrono::{DateTime, Duration, Utc};

use super::helpers::MilestoneEventSummary;
use super::types::{
    BoardBurnup, BoardDelta, BoardHotSheet, BoardMilestone, BoardSlippedMilestone, BoardStaleAsk,
    BoardSummary,
};
use crate::roadmap::count::MilestoneState;
use crate::roadmap::cpm::ComputedRisk;
use crate::works::list::BoardWorkRow;
use crate::works::view;

/// Default stale-ask threshold in hours when `roadmap.stale_ask_hours` is unset.
pub(crate) const DEFAULT_STALE_ASK_HOURS: u64 = 24;

/// Maximum relative duration allowed for `--since` shorthands (10 years in days).
const MAX_RELATIVE_DAYS: i64 = 3_650;

/// Parsed `--since` window specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SinceSpec {
    Absolute(DateTime<Utc>),
    RelativeSeconds(i64),
}

impl SinceSpec {
    /// Resolve this specification to a UTC timestamp relative to `now`.
    pub(crate) fn resolve(self, now: DateTime<Utc>) -> DateTime<Utc> {
        match self {
            SinceSpec::Absolute(dt) => dt,
            SinceSpec::RelativeSeconds(secs) => now - Duration::seconds(secs),
        }
    }
}

/// Parse `--since` accepting either an RFC 3339 date/date-time (`2026-12-23`,
/// `2026-12-23T00:00:00Z`) or a positive relative shorthand (`7d`, `14d`, `24h`, `2w`).
pub(crate) fn parse_since(text: &str) -> Result<SinceSpec, String> {
    if text.is_empty() {
        return Err("`--since` must not be empty".to_string());
    }

    if let Some(last) = text.chars().last() {
        let unit_secs = match last {
            'h' | 'H' => Some(3_600_i64),
            'd' | 'D' => Some(86_400_i64),
            'w' | 'W' => Some(7 * 86_400_i64),
            _ => None,
        };
        if let Some(mult) = unit_secs {
            let digits = &text[..text.len() - last.len_utf8()];
            if !digits.is_empty()
                && !digits.starts_with('0')
                && digits.bytes().all(|b| b.is_ascii_digit())
            {
                let qty = digits.parse::<i64>().ok().ok_or_else(|| {
                    "invalid relative `--since` duration: value out of range".to_string()
                })?;
                let secs = qty
                    .checked_mul(mult)
                    .ok_or_else(|| "relative `--since` duration is too large".to_string())?;
                if secs > MAX_RELATIVE_DAYS * 86_400 {
                    return Err(format!(
                        "relative `--since` duration exceeds {MAX_RELATIVE_DAYS}d"
                    ));
                }
                return Ok(SinceSpec::RelativeSeconds(secs));
            }
        }
    }

    canon_model::timestamp::parse(text)
        .map(SinceSpec::Absolute)
        .map_err(|err| err.to_string())
}

/// Shape-only clap parser for `--since` matching `arg_rules::BOARD_SINCE` exactly; calendar and
/// range checks run in the stateless validator stage (`arg_rules::semantic`).
pub fn parse_since_shape_only(text: &str) -> Result<String, std::convert::Infallible> {
    Ok(text.to_string())
}

/// Full validator for `--since` (shape + calendar/range) used by `arg_rules::semantic`.
pub fn parse_since_arg(text: &str) -> Result<String, String> {
    parse_since(text)?;
    Ok(text.to_string())
}

/// Find unanswered `ask` stops on open non-hidden works older than `threshold_hours`.
pub(crate) fn compute_stale_asks(
    work_rows: &[BoardWorkRow],
    now: DateTime<Utc>,
    threshold_hours: u64,
) -> Vec<BoardStaleAsk> {
    let threshold_secs = threshold_hours.saturating_mul(3_600);
    let mut stale = Vec::new();
    for row in work_rows {
        if row.found.hidden || row.found.state() != WorkState::Open {
            continue;
        }
        for wait in view::waits(&row.found) {
            if wait.kind != "ask" || wait.settled.is_some() {
                continue;
            }
            let Some(asked_str) = wait.at.as_deref() else {
                continue;
            };
            let Ok(asked_dt) = DateTime::parse_from_rfc3339(asked_str) else {
                continue;
            };
            let age_secs = now
                .signed_duration_since(asked_dt.with_timezone(&Utc))
                .num_seconds();
            if age_secs < 0 {
                continue;
            }
            let age_secs_u64 = u64::try_from(age_secs).unwrap_or(0);
            if age_secs_u64 >= threshold_secs {
                stale.push(BoardStaleAsk {
                    work_id: row.found.id.clone(),
                    to: (!wait.on.is_empty()).then_some(wait.on),
                    question: wait.note.unwrap_or_else(|| "open question".to_string()),
                    asked_at: asked_str.to_string(),
                    age_hours: age_secs_u64 / 3_600,
                    where_ref: wait.reference,
                });
            }
        }
    }
    stale.sort_by(|a, b| {
        b.age_hours
            .cmp(&a.age_hours)
            .then_with(|| a.work_id.cmp(&b.work_id))
            .then_with(|| a.asked_at.cmp(&b.asked_at))
    });
    stale
}

fn parse_rfc3339_utc(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

/// Compute the `--since` period delta and scope-separated burn-up counters.
pub(crate) fn compute_delta_and_burnup(
    since_dt: DateTime<Utc>,
    now: DateTime<Utc>,
    work_rows: &[BoardWorkRow],
    milestones: &[BoardMilestone],
    milestone_events: &HashMap<String, MilestoneEventSummary>,
) -> (BoardDelta, BoardBurnup) {
    let mut completed_works = BTreeSet::new();
    let mut added_works = BTreeSet::new();
    let mut dropped_works = BTreeSet::new();
    let mut newly_blocked = BTreeSet::new();
    let mut newly_unblocked = BTreeSet::new();
    let mut waiting_on_operator = BTreeSet::new();

    let mut total_scope = 0_usize;
    let mut completed_before = 0_usize;
    let mut completed_in_window = 0_usize;
    let mut added_in_window = 0_usize;
    let mut dropped_in_window = 0_usize;
    let mut remaining = 0_usize;

    for row in work_rows {
        if row.found.hidden {
            continue;
        }
        let id = &row.found.id;
        let state = row.found.state();
        let opened_at = row.found.work.opened_at();
        let end = row.found.work.end();

        if opened_at.is_some_and(|at| at >= since_dt && at <= now) {
            added_works.insert(id.clone());
            if state != WorkState::Withdrawn {
                added_in_window += 1;
            }
        }

        match state {
            WorkState::Open => {
                total_scope += 1;
                remaining += 1;
            }
            WorkState::Closed => {
                total_scope += 1;
                if let Some(ended) = end {
                    if ended.at >= since_dt && ended.at <= now {
                        completed_works.insert(id.clone());
                        completed_in_window += 1;
                    } else if ended.at < since_dt {
                        completed_before += 1;
                    }
                }
            }
            WorkState::Withdrawn => {
                if let Some(ended) = end {
                    if ended.at >= since_dt && ended.at <= now {
                        dropped_works.insert(id.clone());
                        dropped_in_window += 1;
                    }
                }
            }
        }

        let waits = view::waits(&row.found);
        for wait in &waits {
            if wait.kind == "ask" && wait.settled.is_none() && state == WorkState::Open {
                waiting_on_operator.insert(id.clone());
            }
            let target_id = if wait.kind == "block" { &wait.on } else { id };
            if wait.settled.is_none() {
                if wait
                    .at
                    .as_deref()
                    .and_then(parse_rfc3339_utc)
                    .is_some_and(|at| at >= since_dt && at <= now)
                {
                    newly_blocked.insert(target_id.clone());
                }
            } else if let Some(settled) = &wait.settled {
                if parse_rfc3339_utc(&settled.at).is_some_and(|at| at >= since_dt && at <= now) {
                    newly_unblocked.insert(target_id.clone());
                }
            }
        }
    }

    // Completed milestones whose derived `done_at` falls in the window.
    let mut completed_milestones = BTreeSet::new();
    for m in milestones {
        if m.state == MilestoneState::Done
            && m.done_at
                .as_deref()
                .and_then(parse_rfc3339_utc)
                .is_some_and(|at| at >= since_dt && at <= now)
        {
            completed_milestones.insert(m.id.clone());
        }
    }

    // Slipped and pulled-in milestones recorded via `milestone_event` inside the window.
    let mut slipped_milestones = Vec::new();
    let mut pulled_in_milestones = Vec::new();
    for (id, summary) in milestone_events {
        for event in &summary.events {
            if event.envelope.at < since_dt || event.envelope.at > now {
                continue;
            }
            match &event.content {
                MilestoneContent::TargetSlipped {
                    from,
                    to,
                    reason,
                    decision,
                } => {
                    let row = BoardSlippedMilestone {
                        id: id.clone(),
                        from: from.to_string(),
                        to: to.to_string(),
                        reason: reason.clone(),
                        at: view::time(event.envelope.at),
                        decision: decision.clone(),
                    };
                    if to > from {
                        slipped_milestones.push(row);
                    } else if to < from {
                        pulled_in_milestones.push(row);
                    }
                }
                MilestoneContent::TargetPulledIn {
                    from,
                    to,
                    reason,
                    decision,
                } => {
                    pulled_in_milestones.push(BoardSlippedMilestone {
                        id: id.clone(),
                        from: from.to_string(),
                        to: to.to_string(),
                        reason: reason.clone(),
                        at: view::time(event.envelope.at),
                        decision: decision.clone(),
                    });
                }
                MilestoneContent::TargetSet { .. } | MilestoneContent::HealthDeclared { .. } => {}
            }
        }
    }
    slipped_milestones.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
    pulled_in_milestones.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));

    let since_str = view::time(since_dt);
    let until_str = view::time(now);

    let delta = BoardDelta {
        since: since_str.clone(),
        until: until_str,
        completed_works: completed_works.into_iter().collect(),
        completed_milestones: completed_milestones.into_iter().collect(),
        slipped_milestones,
        pulled_in_milestones,
        newly_blocked: newly_blocked.into_iter().collect(),
        newly_unblocked: newly_unblocked.into_iter().collect(),
        added_works: added_works.into_iter().collect(),
        dropped_works: dropped_works.into_iter().collect(),
        waiting_on_operator: waiting_on_operator.into_iter().collect(),
    };

    let burnup = BoardBurnup {
        since: since_str,
        total_scope,
        completed_before,
        completed_in_window,
        added_in_window,
        dropped_in_window,
        remaining,
    };

    (delta, burnup)
}

/// Build the 3-line executive summary always included in `BoardReport::hot_sheet`.
pub(crate) fn compute_hot_sheet(
    summary: &BoardSummary,
    milestones: &[BoardMilestone],
    stale_asks: &[BoardStaleAsk],
    delta: Option<&BoardDelta>,
) -> BoardHotSheet {
    let completed = match delta {
        Some(d) => format!(
            "{} work(s) and {} milestone(s) completed since {}",
            d.completed_works.len(),
            d.completed_milestones.len(),
            d.since
        ),
        None => format!(
            "{} work(s) closed; {}/{} milestone(s) done",
            summary.works_closed, summary.milestones_done, summary.milestones_total
        ),
    };

    let risky_milestones = milestones
        .iter()
        .filter(|m| {
            matches!(
                m.computed_risk,
                Some(ComputedRisk::AtRisk | ComputedRisk::OffTrack)
            )
        })
        .count();
    let at_risk_or_blocked = format!(
        "{risky_milestones} milestone(s) at risk or off track, {} late, {} blocked work(s)",
        summary.milestones_late, summary.works_blocked
    );

    let needs_decision = format!(
        "{} open ask(s) ({} stale), {} open directive(s)",
        summary.open_asks,
        stale_asks.len(),
        summary.directives_open
    );

    BoardHotSheet {
        completed,
        at_risk_or_blocked,
        needs_decision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_since_accepts_relative_and_rfc3339() {
        let now = DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let d7 = parse_since("7d").unwrap().resolve(now);
        assert_eq!(d7.to_rfc3339(), "2026-12-23T12:00:00+00:00");

        let h24 = parse_since("24h").unwrap().resolve(now);
        assert_eq!(h24.to_rfc3339(), "2026-12-29T12:00:00+00:00");

        let w2 = parse_since("2w").unwrap().resolve(now);
        assert_eq!(w2.to_rfc3339(), "2026-12-16T12:00:00+00:00");

        let abs_date = parse_since("2026-12-23").unwrap().resolve(now);
        assert_eq!(abs_date.to_rfc3339(), "2026-12-23T00:00:00+00:00");

        let abs_dt = parse_since("2026-12-23T06:30:00Z").unwrap().resolve(now);
        assert_eq!(abs_dt.to_rfc3339(), "2026-12-23T06:30:00+00:00");
    }

    #[test]
    fn parse_since_rejects_invalid_values() {
        for bad in ["", "0d", "-5d", "abc", "99999d", "2026-02-30", "2026-13-40"] {
            let err = parse_since(bad).expect_err(&format!("expected error for `{bad}`"));
            if !bad.is_empty() {
                assert!(
                    !err.contains(bad),
                    "error message must not echo caller input `{bad}`: {err}"
                );
            }
        }
        let leap = parse_since("2030-01-01T23:59:60Z").expect_err("leap second must be refused");
        assert!(
            leap.contains("2030-01-02T00:00:00Z"),
            "leap-second refusal must name the following UTC second: {leap}"
        );
    }

    #[test]
    fn hot_sheet_renders_three_lines_with_and_without_delta() {
        let summary = BoardSummary {
            works_closed: 4,
            works_blocked: 1,
            milestones_total: 3,
            milestones_done: 1,
            milestones_late: 1,
            open_asks: 2,
            directives_open: 1,
            ..BoardSummary::default()
        };
        let sheet = compute_hot_sheet(&summary, &[], &[], None);
        assert!(sheet.completed.contains("4 work(s) closed"));
        assert!(sheet.at_risk_or_blocked.contains("1 late"));
        assert!(sheet.needs_decision.contains("2 open ask(s)"));

        let delta = BoardDelta {
            since: "2026-12-23T00:00:00Z".to_string(),
            until: "2026-12-30T00:00:00Z".to_string(),
            completed_works: vec!["w1".to_string(), "w2".to_string()],
            completed_milestones: vec!["m1".to_string()],
            ..BoardDelta::default()
        };
        let sheet_delta = compute_hot_sheet(&summary, &[], &[], Some(&delta));
        assert!(sheet_delta.completed.contains("2 work(s)"));
        assert!(sheet_delta.completed.contains("1 milestone(s)"));
    }
}
