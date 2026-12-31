//! `canon works report`: extract closing reports of closed works by time window or directive,
//! hoisting unverified, stale-basis, self-only, non-live-only, and open-demand items to the top.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::work_event::{
    DemandOutcome, ObservationKind, ObservationSurface, RevalidationVerdict, RowState, WorkState,
};
use canon_model::{WorkflowEvent, WorkflowEventKind};
use chrono::Utc;

use super::db::one_moment;
use super::find;
use super::place::{db_error, reader, Place};
use super::report::{
    ClosingReportItem, DailyWorkCount, RevalidationSummary, WorkClosingQueryReport,
    WorkClosingQuerySummary, WorkflowSkipSummary,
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
    a.len() >= 7 && b.len() >= 7 && (a.starts_with(&b) || b.starts_with(&a))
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
    let mut daily_map: BTreeMap<String, (usize, usize)> = BTreeMap::new();

    // Daily opened count across all non-hidden works in this repository matching the time window.
    let all_keys: Vec<i64> = place
        .db
        .conn()
        .prepare_cached(
            "SELECT DISTINCT work.key
             FROM work
             JOIN repository ON repository.id = work.repository
             WHERE repository.name = ?1
               OR (
                 repository.name IN (SELECT value FROM json_each(?2))
                 AND (
                   EXISTS (SELECT 1 FROM target WHERE target.work = work.key AND target.repository = ?1)
                   OR EXISTS (SELECT 1 FROM work_for WHERE work_for.work = work.key AND work_for.repository = ?1)
                 )
               )",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map(rusqlite::params![place.here, readable_json], |row| {
                row.get(0)
            })?;
            rows.collect()
        })
        .map_err(sql)?;
    for key in all_keys {
        if let Ok(found) = find::load(&place, key) {
            if found.hidden {
                continue;
            }
            if !wanted_directives.is_empty() {
                let matches_dir = found.work.directives().any(|wd| {
                    wanted_directives.iter().any(|wanted| {
                        wd == wanted || crate::directives::wholes(wd).any(|w| w == wanted)
                    })
                });
                if !matches_dir {
                    continue;
                }
            }
            if let Some(opened_at) = found.work.opened_at() {
                if since_dt.is_none_or(|since| opened_at >= since)
                    && until_dt.is_none_or(|until| opened_at <= until)
                {
                    let day = opened_at.format("%Y-%m-%d").to_string();
                    daily_map.entry(day).or_default().0 += 1;
                }
            }
        }
    }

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

        let closing_event = found.work.closings().last();
        let closing = closing_event.map(|(_, c)| c);
        let closing_session = closing_event
            .and_then(|(ev, _)| ev.envelope.actor.session_id.as_ref())
            .map(canon_model::SessionId::as_str);
        let day = end.at.format("%Y-%m-%d").to_string();
        daily_map.entry(day).or_default().1 += 1;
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
                (c.changed.is_empty()
                    && c.no_change_reason.is_none()
                    && c.non_convergence.is_none())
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
                        || (r.state == RowState::Deferred && (r.to.is_none() || r.reason.is_none()))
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

        // 7. Distinguish `[from --outcome] ` fallback entries from explicit `--what-changed` entries
        let from_outcome = closing.is_some_and(|c| {
            !c.changed.is_empty()
                && c.changed
                    .iter()
                    .any(canon_model::ChangeEntry::is_outcome_fallback)
        });
        let has_explicit_what_changed =
            closing.is_some_and(|c| c.changed.iter().any(|e| !e.is_outcome_fallback()));
        if from_outcome {
            flags.push("outcome_fallback".to_string());
            summary.outcome_fallback += 1;
        }
        if has_explicit_what_changed {
            summary.explicit_what_changed += 1;
        }

        // 8. GAP-6 execution receipt tamper check
        let change_tampered = closing.is_some_and(|c| {
            c.changed
                .iter()
                .any(|entry| entry.verify_receipt_seal(closing_session) == Some(false))
        });
        let rev_tampered = found.work.revalidations().any(|(ev, rev)| {
            let rev_session = ev
                .envelope
                .actor
                .session_id
                .as_ref()
                .map(canon_model::SessionId::as_str);
            rev.verify_receipt_seal(rev_session) == Some(false)
        });
        let receipt_tampered = change_tampered || rev_tampered;
        if receipt_tampered {
            flags.push("receipt_tampered".to_string());
            summary.receipt_tampered += 1;
        }

        // 9. GAP-7 diff hygiene suppressions / dangling deleted refs / outside-scope files
        let has_hygiene_issue = closing
            .and_then(|c| c.diff_hygiene.as_ref())
            .is_some_and(|h| {
                h.added_suppressions > 0 || h.outside_scope_files > 0 || h.dangling_deleted_refs > 0
            });
        if has_hygiene_issue {
            flags.push("hygiene_suppressions".to_string());
            summary.hygiene_suppressions += 1;
        }

        // 10. GAP-8 non-convergence escalation
        let is_non_convergence = closing.is_some_and(|c| c.non_convergence.is_some());
        if is_non_convergence {
            flags.push("non_convergence".to_string());
            summary.non_convergence += 1;
        }

        let item = ClosingReportItem {
            id: found.id.clone(),
            title: found.work.title().map(str::to_string),
            closed_at: view::time(end.at),
            closed_by: end.event.envelope.actor.agent_id.clone(),
            directives: work_directives,
            flags: flags.clone(),
            from_outcome,
            receipt_tampered,
            revalidated_marker,
            closing_rev: closing.and_then(|c| c.closing_rev.clone()),
            requested: closing.map_or_default(|c| c.requested.clone()),
            changed: closing.map_or_default(|c| c.changed.clone()),
            unmet: closing.map_or_default(|c| c.unmet.clone()),
            no_change_reason: closing.and_then(|c| c.no_change_reason.clone()),
            diff_hygiene: closing.and_then(|c| c.diff_hygiene.clone()),
            non_convergence: closing.and_then(|c| c.non_convergence.clone()),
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

    let daily: Vec<DailyWorkCount> = daily_map
        .into_iter()
        .map(|(date, (opened, closed))| DailyWorkCount {
            date,
            opened,
            closed,
        })
        .collect();

    // Collect workflow step skips with actor & rationale in the queried time window.
    let workflow_skips = collect_workflow_skips(&place.repo, since_dt, until_dt);

    drop(moment);
    let repository = place.here.clone();
    place.answered()?;
    Ok(WorkClosingQueryReport {
        repository,
        since: since_dt.map(view::time),
        until: until_dt.map(view::time),
        directives: wanted_directives,
        summary,
        daily,
        workflow_skips,
        attention,
        verified,
    })
}

/// Reads workflow skip events from `.canon/ledger` with actor and rationale within `[since, until]`.
pub(crate) fn collect_workflow_skips(
    repo: &std::path::Path,
    since_dt: Option<chrono::DateTime<Utc>>,
    until_dt: Option<chrono::DateTime<Utc>>,
) -> Vec<WorkflowSkipSummary> {
    let ledger = repo.join(canon_store::storage::LEDGER_ROOT);
    if !ledger.is_dir() {
        return Vec::new();
    }
    let snapshot = canon_store::snapshot::Snapshot::new(&ledger);
    let Ok(read) = snapshot.ledger(canon_model::envelope::RecordKind::WorkflowEvent) else {
        return Vec::new();
    };
    let mut skips = Vec::new();
    for raw in &read.records {
        let Ok(ev) = serde_json::from_value::<WorkflowEvent>(raw.0.clone()) else {
            continue;
        };
        if ev.event != WorkflowEventKind::Skip {
            continue;
        }
        let at = ev.envelope.at;
        if since_dt.is_some_and(|s| at < s) || until_dt.is_some_and(|u| at > u) {
            continue;
        }
        skips.push(WorkflowSkipSummary {
            change: ev.change_id.as_str().to_string(),
            workflow: ev.workflow.unwrap_or_default(),
            step: ev.step.unwrap_or_default(),
            actor: ev.envelope.actor.agent_id,
            rationale: ev.rationale,
            at: view::time(at),
        });
    }
    skips.sort_by(|a, b| b.at.cmp(&a.at));
    skips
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
            .map_or("unspecified", ObservationSurface::as_str);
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
