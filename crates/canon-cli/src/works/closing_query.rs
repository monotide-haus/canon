//! `canon works report`: extract closing reports of closed works by time window or directive,
//! hoisting unverified, stale-basis, self-only, non-live-only, and open-demand items to the top.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::work_event::{
    DemandOutcome, ObservationKind, ObservationSurface, RevalidationVerdict, RowState, WorkState,
};
use chrono::Utc;

use super::db::one_moment;
use super::find;
use super::place::{db_error, reader, Place};
use super::report::{
    ClosingReportItem, RevalidationSummary, WorkClosingQueryReport, WorkClosingQuerySummary,
};
use super::view;
use crate::cli::works::WorkReportArgs;
use crate::cli_error::{failed, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// Detects gaps in numbered demands (e.g. `42/1` and `42/3` without `42/2`, or `1` and `3` without `2`).
fn has_numbered_demand_gap(demands: &[DemandOutcome]) -> bool {
    let mut groups: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for item in demands {
        let bare = crate::directives::bare(item.demand.trim());
        if let Some((prefix, tail)) = bare.rsplit_once('/') {
            if let Ok(n) = tail.parse::<u64>() {
                if n >= 1 {
                    groups.entry(format!("{prefix}/")).or_default().insert(n);
                }
            }
        } else if let Ok(n) = bare.parse::<u64>() {
            if n >= 1 {
                groups.entry(String::new()).or_default().insert(n);
            }
        }
    }
    groups.values().any(|nums| {
        if let Some(&max) = nums.iter().next_back() {
            (1..=max).any(|n| !nums.contains(&n))
        } else {
            false
        }
    })
}

/// Returns true when two revision strings represent the same commit (exact or >= 7-char prefix match).
fn rev_matches(a: &str, b: &str) -> bool {
    let a = a.trim().to_ascii_lowercase();
    let b = b.trim().to_ascii_lowercase();
    if a == b {
        return true;
    }
    if a.len() >= 7 && b.len() >= 7 {
        a.starts_with(&b) || b.starts_with(&a)
    } else {
        false
    }
}

fn is_live_surface(surface: Option<ObservationSurface>) -> bool {
    matches!(
        surface,
        Some(ObservationSurface::UserLive | ObservationSurface::DeployShape)
    )
}

fn build_report(args: &WorkReportArgs) -> Result<WorkClosingQueryReport, CliError> {
    let now = Utc::now();
    let since_dt = match args.since.as_deref() {
        Some(raw) => {
            let spec = crate::board::parse_since(raw).map_err(|msg| failed("INTERNAL", msg))?;
            Some(spec.resolve(now))
        }
        None => None,
    };
    let until_dt = args.until;
    let wanted_directives: Vec<String> = args
        .directive
        .iter()
        .map(|d| crate::directives::bare(d).to_string())
        .filter(|d| !d.is_empty())
        .collect();

    let caller = reader();
    let mut place = Place::enter_without_items(&resolve_repo_root(&args.repo), caller.as_ref())?;
    let moment = one_moment(place.db.conn())?;
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let readable: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| held.readable)
        .map(|held| held.name.as_str())
        .collect();
    let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
    let keys: Vec<i64> = place
        .db
        .conn()
        .prepare_cached(
            "SELECT DISTINCT work.key, work.ended_at
             FROM work
             JOIN repository ON repository.id = work.repository
             WHERE work.state = 'closed'
               AND (
                 repository.name = ?1
                 OR (
                   repository.name IN (SELECT value FROM json_each(?2))
                   AND (
                     EXISTS (SELECT 1 FROM target WHERE target.work = work.key AND target.repository = ?1)
                     OR EXISTS (SELECT 1 FROM work_for WHERE work_for.work = work.key AND work_for.repository = ?1)
                   )
                 )
               )
             ORDER BY work.ended_at DESC, work.key DESC",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map(rusqlite::params![place.here, readable_json], |row| {
                row.get(0)
            })?;
            rows.collect()
        })
        .map_err(sql)?;

    let mut summary = WorkClosingQuerySummary::default();
    let mut attention = Vec::new();
    let mut verified = Vec::new();

    for key in keys {
        let found = find::load(&place, key)?;
        if found.hidden || found.state() != WorkState::Closed {
            continue;
        }
        let Some(end) = found.work.end() else {
            continue;
        };
        if since_dt.is_some_and(|since| end.at < since) {
            continue;
        }
        if until_dt.is_some_and(|until| end.at > until) {
            continue;
        }
        let work_directives: Vec<String> = found.work.directives().map(str::to_string).collect();
        if !wanted_directives.is_empty() {
            let matches_dir = work_directives.iter().any(|wd| {
                wanted_directives.iter().any(|wanted| {
                    wd == wanted || crate::directives::wholes(wd).any(|w| w == wanted)
                })
            });
            if !matches_dir {
                continue;
            }
        }

        let closing = found.work.closings().last().map(|(_, c)| c);
        let revalidations: Vec<RevalidationSummary> = found
            .work
            .revalidations()
            .map(|(ev, rev)| RevalidationSummary {
                event: ev.event_id.to_string(),
                by: ev.envelope.actor.agent_id.clone(),
                verdict: rev.verdict,
                note: rev.note.clone(),
                revalidated_at: rev.revalidated_at.clone(),
                marker: format!("[revalidated {}]", rev.revalidated_at),
                self_only: rev.self_only,
                basis_rev: rev.basis_rev.clone(),
                verified_at: rev.verified_at.clone(),
                surface: rev.surface,
                callers_checked: rev.callers_checked,
            })
            .collect();
        let latest_rev = revalidations.last();
        let revalidated_marker = latest_rev.map(|r| r.marker.clone());

        let mut flags = Vec::new();

        // 1. Unverified / inferred (`확인 전`)
        let is_unverified = match closing {
            None => true,
            Some(c) => {
                (c.changed.is_empty() && c.no_change_reason.is_none())
                    || c.changed.iter().any(|entry| {
                        entry.verified_at.is_none()
                            || entry.observation == Some(ObservationKind::Inferred)
                    })
            }
        };
        if is_unverified {
            flags.push("unverified".to_string());
            summary.unverified += 1;
        }

        // 2. Stale basis (`basis_rev` != `closing_rev`)
        let is_stale_basis = closing
            .and_then(|c| c.closing_rev.as_deref())
            .is_some_and(|head| {
                let change_stale = closing.is_some_and(|c| {
                    c.changed.iter().any(|entry| {
                        entry
                            .basis_rev
                            .as_deref()
                            .is_some_and(|rev| !rev_matches(rev, head))
                    })
                });
                let rev_stale = latest_rev.is_some_and(|r| {
                    r.basis_rev
                        .as_deref()
                        .is_some_and(|rev| !rev_matches(rev, head))
                });
                change_stale || rev_stale
            });
        if is_stale_basis {
            flags.push("stale_basis".to_string());
            summary.stale_basis += 1;
        }

        // 3. Self-only revalidation (same session as closing author)
        let is_self_only = latest_rev.is_some_and(|r| r.self_only);
        if is_self_only {
            flags.push("self_only".to_string());
            summary.self_only += 1;
        }

        // 4. Non-live-only verification (no `user_live` or `deploy_shape` observation)
        let is_non_live_only = closing.is_some_and(|c| {
            if c.changed.is_empty() {
                return false;
            }
            let any_change_live = c
                .changed
                .iter()
                .any(|entry| entry.verified_at.is_some() && is_live_surface(entry.surface));
            let any_indep_rev_live = revalidations.iter().any(|r| {
                !r.self_only
                    && r.verified_at.is_some()
                    && matches!(
                        r.verdict,
                        RevalidationVerdict::Confirmed | RevalidationVerdict::Refined
                    )
                    && is_live_surface(r.surface)
            });
            !any_change_live && !any_indep_rev_live
        });
        if is_non_live_only {
            flags.push("non_live_only".to_string());
            summary.non_live_only += 1;
        }

        // 5. Open / unmet / unflipped demands or rows (including numbered demand gaps)
        let has_open_demands = closing.is_some_and(|c| {
            !c.unmet.is_empty()
                || has_numbered_demand_gap(&c.requested)
                || c.requested.iter().any(|d| {
                    d.status == RowState::Open
                        || (d.status == RowState::Deferred
                            && (d.to.is_none() || d.reason.is_none()))
                        || (d.status == RowState::Dropped && d.reason.is_none())
                })
                || c.rows.iter().any(|r| {
                    r.state == RowState::Open
                        || (r.state == RowState::Deferred
                            && (r.to.is_none() || r.reason.is_none()))
                        || (r.state == RowState::Dropped && r.reason.is_none())
                })
        });
        if has_open_demands {
            flags.push("open_or_missing_demands".to_string());
            summary.open_or_missing_demands += 1;
        }

        // 6. Evicted or downgraded by revalidation (a self-only revalidation cannot clear an independent eviction/downgrade)
        let governing_rev = revalidations
            .iter()
            .rev()
            .find(|r| !r.self_only)
            .or(latest_rev);
        let is_downgraded = governing_rev.is_some_and(|r| {
            matches!(
                r.verdict,
                RevalidationVerdict::Downgraded | RevalidationVerdict::Evicted
            )
        });
        if is_downgraded {
            flags.push("evicted_or_downgraded".to_string());
            summary.evicted_or_downgraded += 1;
        }

        let item = ClosingReportItem {
            id: found.id.clone(),
            title: found.work.title().map(str::to_string),
            closed_at: view::time(end.at),
            closed_by: end.event.envelope.actor.agent_id.clone(),
            directives: work_directives,
            flags: flags.clone(),
            revalidated_marker,
            closing_rev: closing.and_then(|c| c.closing_rev.clone()),
            requested: closing.map_or_default(|c| c.requested.clone()),
            changed: closing.map_or_default(|c| c.changed.clone()),
            unmet: closing.map_or_default(|c| c.unmet.clone()),
            no_change_reason: closing.and_then(|c| c.no_change_reason.clone()),
            revalidations,
        };
        summary.total += 1;
        if flags.is_empty() {
            summary.verified += 1;
            verified.push(item);
        } else {
            summary.attention += 1;
            attention.push(item);
        }
    }

    drop(moment);
    let repository = place.here.clone();
    place.answered()?;
    Ok(WorkClosingQueryReport {
        repository,
        since: since_dt.map(view::time),
        until: until_dt.map(view::time),
        directives: wanted_directives,
        summary,
        attention,
        verified,
    })
}

fn print_item(item: &ClosingReportItem) {
    let title = item.title.as_deref().unwrap_or("(untitled)");
    let flags = if item.flags.is_empty() {
        "verified".to_string()
    } else {
        item.flags.join(", ")
    };
    let marker = item
        .revalidated_marker
        .as_deref()
        .map_or_default(|m| format!(" {m}"));
    crate::say!(
        false,
        "  - {}  {}  [{}]{}  (closed {} by {})",
        item.id,
        title,
        flags,
        marker,
        item.closed_at,
        item.closed_by
    );
    for change in &item.changed {
        let verified = change
            .verified_at
            .as_deref()
            .unwrap_or("unverified (inferred)");
        let surface = change
            .surface
            .map(ObservationSurface::as_str)
            .unwrap_or("unspecified");
        crate::say!(
            false,
            "      changed: {} [verified: {} | surface: {}]",
            change.summary,
            verified,
            surface
        );
    }
    if let Some(reason) = &item.no_change_reason {
        crate::say!(false, "      no change: {reason}");
    }
    for unmet in &item.unmet {
        crate::say!(
            false,
            "      unmet ({}): {}",
            unmet.status.as_str(),
            unmet.what
        );
    }
}

pub(crate) fn run(args: &WorkReportArgs) -> u8 {
    match build_report(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("works report", &report);
                return 0;
            }
            crate::say!(
                false,
                "works report for {}  total={} attention={} verified={}",
                report.repository,
                report.summary.total,
                report.summary.attention,
                report.summary.verified
            );
            if !report.attention.is_empty() {
                crate::say!(
                    false,
                    "ATTENTION ({} work(s) require verification or review):",
                    report.attention.len()
                );
                for item in &report.attention {
                    print_item(item);
                }
            }
            if !report.verified.is_empty() {
                crate::say!(false, "VERIFIED ({} work(s)):", report.verified.len());
                for item in &report.verified {
                    print_item(item);
                }
            }
            0
        }
        Err(error) => error.emit("canon works report", args.json),
    }
}
