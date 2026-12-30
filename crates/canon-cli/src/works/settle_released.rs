//! `canon works settle-released`: settle standing release waits satisfied by a shipped version.

use canon_model::work_event::{WaitKind, WorkSettlement, WorkState};
use canon_model::{WorkContent, WorkEventId, WorkId};
use chrono::Utc;

use super::act;
use super::arguments::at;
use super::compare::is_repository;
use super::find;
use super::hold;
use super::place::{db_error, writer, Place};
use super::record::{self, Recorder};
use super::report::{SettledReleaseWait, UnblockedWork, WorkSettleReleasedReport};
use super::stops::{parse_release_ref, parse_semver, semver_ge};
use super::view;
use crate::cli::works::WorkSettleReleasedArgs;
use crate::cli_error::{failed, refused, CliError};
use crate::context::resolve_repo_root;

/// Stateless argument checks for `canon works settle-released` (called from `validators::run`).
pub(crate) fn check(args: &WorkSettleReleasedArgs) -> Result<(), CliError> {
    if !is_repository(&args.release_repo) {
        return Err(at(
            refused(
                "INPUT_INVALID",
                format!("`{}` is not `<owner>/<name>`", args.release_repo),
            ),
            "/releaseRepo",
        )
        .hint(atip::Hint::text(
            "pass a repository as `<owner>/<name>`, such as `acme/shop`",
        )));
    }
    if parse_semver(&args.release_version).is_none() {
        return Err(at(
            refused(
                "INPUT_INVALID",
                format!("`{}` is not a semantic version", args.release_version),
            ),
            "/releaseVersion",
        )
        .hint(atip::Hint::text(
            "pass a semantic version such as `0.78.0` or `v0.78.0`",
        )));
    }
    Ok(())
}

fn settle_released(
    args: &WorkSettleReleasedArgs,
) -> Result<(WorkSettleReleasedReport, bool), CliError> {
    let Some(actual_ver) = parse_semver(&args.release_version) else {
        return Err(failed(
            "INTERNAL",
            format!("unvalidated version `{}`", args.release_version),
        ));
    };
    let normalized_version = args
        .release_version
        .trim()
        .strip_prefix('v')
        .unwrap_or(args.release_version.trim())
        .to_string();

    let (caller, session) = writer(&args.author)?;
    let mut place = Place::enter(&resolve_repo_root(&args.repo), Some(&caller))?;
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let keys: Vec<i64> = place
        .db
        .conn()
        .prepare_cached(
            "SELECT DISTINCT work.key
             FROM work
             JOIN repository ON repository.id = work.repository
             JOIN event ON event.work = work.key
             WHERE work.state = 'open'
               AND repository.name = ?1
               AND json_extract(event.body, '$.event') IN ('wait', 'import')
             ORDER BY work.opened_at ASC, work.key ASC",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map([&place.here], |row| row.get(0))?;
            rows.collect()
        })
        .map_err(sql)?;

    let recorder = Recorder::new(&place.repo, &caller, session);
    let release_ref = format!("{}@{}", args.release_repo, normalized_version);
    let settle_note = format!("released {release_ref}");
    let mut settled = Vec::new();
    let mut unblocked = Vec::new();

    for key in keys {
        let found = find::load(&place, key)?;
        if found.hidden || found.state() != WorkState::Open {
            continue;
        }
        let matching: Vec<(WorkEventId, String)> = found
            .work
            .stops()
            .filter(|stop| {
                stop.kind == "wait"
                    && stop.wait_kind == Some(WaitKind::Release)
                    && !found.work.events.iter().any(|later| {
                        matches!(&later.content, WorkContent::Settle(end) if end.of == stop.id)
                    })
            })
            .filter_map(|stop| {
                let raw_ref = stop.reference?;
                let (repo, target_ver) = parse_release_ref(raw_ref)?;
                (repo == args.release_repo && semver_ge(&actual_ver, &target_ver))
                    .then(|| (stop.id, raw_ref.to_string()))
            })
            .collect();
        if matching.is_empty() {
            continue;
        }

        record::require_writable(&place, &found.id, found.private)?;
        place.settle()?;
        let work_id =
            WorkId::parse(&found.id).map_err(|error| failed("INTERNAL", error.to_string()))?;
        let held = hold::read(place.db.conn(), &found.repository, &found.id)?;
        let caller_hold = held
            .as_ref()
            .filter(|h| h.is_of(&caller))
            .map(|h| h.number);
        let mut seq = found
            .work
            .events
            .iter()
            .map(|e| e.seq)
            .max()
            .unwrap_or(0);
        let mut events = Vec::with_capacity(matching.len());
        let mut settled_for_work = Vec::with_capacity(matching.len());
        for (wait_event_id, target) in matching {
            seq = seq.saturating_add(1);
            let event_id = WorkEventId::new();
            let content = WorkContent::Settle(WorkSettlement {
                of: wait_event_id,
                reference: Some(release_ref.clone()),
                note: Some(settle_note.clone()),
            });
            events.push(recorder.event(event_id, work_id.clone(), seq, caller_hold, content));
            settled_for_work.push(SettledReleaseWait {
                work_id: found.id.clone(),
                event: event_id.to_string(),
                wait_event: wait_event_id.to_string(),
                target,
            });
        }
        let private = found.private.then(|| found.state());
        record::write(&place, &events, private)?;

        let remaining_waits = view::waits(&found)
            .into_iter()
            .filter(|w| w.settled.is_none() && w.kind != "block")
            .count()
            .saturating_sub(settled_for_work.len());
        let holder = held
            .and_then(|h| h.holder(Utc::now(), place.silent_after))
            .map(|h| h.actor);
        let receiver = found.work.receiver().map(str::to_string);
        unblocked.push(UnblockedWork {
            work_id: found.id.clone(),
            holder,
            receiver,
            remaining_waits,
        });
        settled.extend(settled_for_work);
    }

    let changed = !settled.is_empty();
    Ok((
        WorkSettleReleasedReport {
            repository: args.release_repo.clone(),
            version: normalized_version,
            settled,
            unblocked,
        },
        changed,
    ))
}

pub(crate) fn run(args: &WorkSettleReleasedArgs) -> u8 {
    act::emit(
        "canon works settle-released",
        args.json,
        settle_released(args),
        |report| {
            if report.settled.is_empty() {
                crate::say!(
                    false,
                    "no standing release waits matched {}@{}",
                    report.repository,
                    report.version
                );
            } else {
                crate::say!(
                    false,
                    "settled {} release wait(s) across {} work(s) for {}@{}",
                    report.settled.len(),
                    report.unblocked.len(),
                    report.repository,
                    report.version
                );
                for work in &report.unblocked {
                    crate::say!(
                        false,
                        "  {} (remaining waits: {})",
                        work.work_id,
                        work.remaining_waits
                    );
                }
            }
        },
    )
}
