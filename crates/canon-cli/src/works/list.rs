//! `canon works list`: the works of a repository, the last opened first.

use std::collections::HashSet;

use canon_model::work_event::WorkState;
use chrono::{DateTime, Utc};
use rusqlite::params;

use super::compare::ItemRef;
use super::db::one_moment;
use super::event::{self, Stop};
use super::find::{self, Found};
use super::leftover::Leftovers;
use super::place::{Place, db_error, reader};
use super::report::{AlreadyDone, Wait, WorkListReport, WorkListed};
use super::target::{NONE, may_be_there};
use super::version::Versions;
use super::{
    hold::{self, Caller},
    look,
    pull_hint::{self, Hints},
    view,
};
use crate::cli::works::{StateArg, WorkListArgs};
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::context::resolve_repo_root;
use crate::paging::{Page, PageMeta, paginate};
use crate::roadmap::membership::Roadmaps;

fn state_of(wanted: StateArg) -> WorkState {
    match wanted {
        StateArg::Open => WorkState::Open,
        StateArg::Closed => WorkState::Closed,
        StateArg::Withdrawn => WorkState::Withdrawn,
    }
}
/// Those of the standing `waits` of an open work whose time is over.
pub(crate) fn overdue(found: &Found, waits: &[Wait], now: DateTime<Utc>) -> Vec<Wait> {
    let is_over = |stop: &Stop<'_>| stop.until.is_some_and(|until| until <= now);
    if found.state() != WorkState::Open {
        return Vec::new();
    }
    let over: Vec<String> = found
        .work
        .stops()
        .filter(is_over)
        .map(|stop| stop.id.to_string())
        .collect();
    let held = waits.iter().filter(|wait| over.contains(&wait.event));
    held.cloned().collect()
}

fn list(args: &WorkListArgs) -> Result<(WorkListReport, PageMeta, String), CliError> {
    let page = args.page.page();
    crate::paging::resume("works list", &page)?;
    let caller = reader();
    let mut place = Place::enter_without_items(&resolve_repo_root(&args.repo), caller.as_ref())?;
    let (works, meta) = listed(&place, caller.as_ref(), args, &page)?;
    let here = place.here.clone();
    place.answered()?;
    Ok((
        WorkListReport {
            works,
            // the machine of the caller adds what it keeps
            kept: Vec::new(),
        },
        meta,
        here,
    ))
}

/// Canonical `(repository, id)` pairs of works that are currently blocked by a standing `block` event of an open work.
pub(crate) fn standing_blocked_targets(
    place: &Place,
) -> Result<HashSet<(String, String)>, CliError> {
    standing_blocked_targets_excluding(place, None)
}

/// Like [`standing_blocked_targets`], optionally excluding one work `(repository, id)` that is being closed.
pub(crate) fn standing_blocked_targets_excluding(
    place: &Place,
    exclude: Option<(&str, &str)>,
) -> Result<HashSet<(String, String)>, CliError> {
    let conn = place.db.conn();
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let readable: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| held.readable)
        .map(|held| held.name.as_str())
        .collect();
    let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
    let keys: Vec<i64> = conn
        .prepare_cached(
            "SELECT DISTINCT work.key FROM event
             JOIN work ON work.key = event.work
             JOIN repository ON repository.id = work.repository
             WHERE work.state = 'open'
               AND repository.name IN (SELECT value FROM json_each(?1))
               AND json_extract(event.body, '$.event') = 'block'",
        )
        .and_then(|mut stmt| {
            let rows = stmt.query_map([&readable_json], |row| row.get(0))?;
            rows.collect()
        })
        .map_err(sql)?;
    let mut blocked = HashSet::new();
    for key in keys {
        let blocker = find::load(place, key)?;
        if blocker.hidden {
            continue;
        }
        if exclude.is_some_and(|(repo, id)| blocker.repository == repo && blocker.id == id) {
            continue;
        }
        for wait in view::waits(&blocker) {
            if wait.kind == "block" && wait.settled.is_none() {
                let (repo, target_id) = wait
                    .on
                    .rsplit_once(':')
                    .unwrap_or((blocker.repository.as_str(), wait.on.as_str()));
                blocked.insert((repo.to_string(), target_id.to_string()));
            }
        }
    }
    Ok(blocked)
}

/// Whether `found` is an open work with 0 standing incoming blocks, 0 standing waits, and 0 standing asks.
pub(crate) fn is_work_ready(found: &Found, blocked_targets: &HashSet<(String, String)>) -> bool {
    if found.state() != WorkState::Open || found.hidden {
        return false;
    }
    let has_own_wait_or_ask = view::waits(found)
        .into_iter()
        .any(|wait| wait.settled.is_none() && (wait.kind == "wait" || wait.kind == "ask"));
    if has_own_wait_or_ask {
        return false;
    }
    let former = view::former_ids(found);
    let is_blocked = std::iter::once(&found.id)
        .chain(&former)
        .any(|id| blocked_targets.contains(&(found.repository.clone(), id.clone())));
    !is_blocked
}

/// The row of a work whose events are not read yet.
struct Row {
    key: i64,
    id: String,
    repository: String,
}

/// Works visible in `place.here`: works recorded in `place.here` plus works in readable covered repositories
/// whose targets, `for_repositories`, or direct `milestones` reference `place.here`.
///
/// A private work of another repository that the caller may not read is none of them, so that no list tells of it.
fn visible_works(place: &Place, state: Option<&str>) -> Result<Vec<Row>, CliError> {
    let conn = place.db.conn();
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let readable: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| held.readable)
        .map(|held| held.name.as_str())
        .collect();
    let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
    conn.prepare_cached(
        "SELECT DISTINCT work.key, work.id, repository.name, work.private, work.opened_at
         FROM work
         JOIN repository ON repository.id = work.repository
         WHERE (?2 IS NULL OR work.state = ?2)
           AND (
             repository.name = ?1
             OR (
               repository.name IN (SELECT value FROM json_each(?3))
               AND (
                 EXISTS (SELECT 1 FROM target WHERE target.work = work.key AND target.repository = ?1)
                 OR EXISTS (SELECT 1 FROM work_for WHERE work_for.work = work.key AND work_for.repository = ?1)
                 OR EXISTS (SELECT 1 FROM work_milestone WHERE work_milestone.work = work.key AND work_milestone.repository = ?1)
               )
             )
           )
         ORDER BY work.opened_at DESC, work.key DESC",
    )
    .and_then(|mut stmt| {
        let rows = stmt.query_map(params![place.here, state, readable_json], |row| {
            let private: bool = row.get(3)?;
            let row = Row {
                key: row.get(0)?,
                id: row.get(1)?,
                repository: row.get(2)?,
            };
            let hidden = private && !place.may_write(&row.repository);
            Ok((row.repository == place.here || !hidden).then_some(row))
        })?;
        rows.filter_map(Result::transpose).collect()
    })
    .map_err(sql)
}

/// The works a question of the database names. It may name more than are asked for, never fewer.
fn named(
    place: &Place,
    query: &str,
    with: impl rusqlite::Params,
) -> Result<HashSet<i64>, CliError> {
    place
        .db
        .conn()
        .prepare_cached(query)
        .and_then(|mut found| found.query_map(with, |row| row.get(0))?.collect())
        .map_err(|error| db_error(&error.into()))
}

/// The page of the works `args` asks for, all of one moment. To read a work costs all its events, so only those are read that
/// the database cannot leave out.
fn listed(
    place: &Place,
    caller: Option<&Caller>,
    args: &WorkListArgs,
    page: &Page,
) -> Result<(Vec<WorkListed>, PageMeta), CliError> {
    let cut = |works| {
        paginate(
            "works list",
            works,
            |listed: &WorkListed| listed.work.id.clone(),
            page,
        )
    };
    let conn = place.db.conn();
    let _moment = one_moment(conn)?;
    let held =
        match (args.mine, caller) {
            (false, _) => None,
            (true, Some(caller)) => Some(hold::held_by(conn, &place.here, caller)?),
            (true, None) => return Err(refused(
                "INPUT_INVALID",
                "nothing says who you are, so nobody knows what is yours",
            )
            .field("/mine")
            .hint(atip::Hint::text(
                "set CANON_ACTOR and CANON_SESSION, or run under a harness that names its session",
            ))),
        };
    let base = match args.for_repository.as_slice() {
        [one] if one != NONE => one,
        _ => &place.here,
    };
    let item = args.item.as_deref().map(|item| ItemRef::parse(item, base));
    if let (Some(item), Some(given)) = (&item, &args.item) {
        // an address is what a work of no repository is about, whether or not the item it names is there
        if !given.contains("://") && !may_be_there(place, item)? {
            return Err(refused(
                "ITEM_NOT_FOUND",
                format!("there is no item `{}`", view::item(item, &place.here)),
            )
            .field("/item")
            .hint(atip::Hint::text(
                "`canon items list` shows the items there are",
            )));
        }
    }
    if args.ready
        && matches!(
            args.work_state,
            Some(StateArg::Closed | StateArg::Withdrawn)
        )
    {
        return cut(Vec::new());
    }
    // only an open work can be ready or done already: the others are not read for it
    let state = args.work_state.map(|state| state_of(state).as_str());
    let state = state.or((args.already_done || args.ready).then_some("open"));
    let mut rows = visible_works(place, state)?;
    if let Some(held) = &held {
        rows.retain(|row| row.repository == place.here && held.contains(&row.id));
    }
    if let Some(item) = &item {
        let about = named(
            place,
            "SELECT work FROM target WHERE repository = ?1 AND item = ?2",
            [&item.repository, &item.item],
        )?;
        rows.retain(|row| about.contains(&row.key));
    }
    if !args.directive.is_empty() {
        let numbers = serde_json::Value::from(args.directive.as_slice()).to_string();
        let answering = named(
            place,
            "SELECT work FROM directive WHERE number IN (SELECT value FROM json_each(?1))",
            [numbers],
        )?;
        rows.retain(|row| answering.contains(&row.key));
    }
    // what the events alone say decides whether a work is wanted; without such a question the page is known before they are read
    let asks_the_events = item.is_some()
        || !args.directive.is_empty()
        || !args.for_repository.is_empty()
        || !args.milestone.is_empty()
        || args.receiver.is_some()
        || args.unread_separate
        || args.search_not_given
        || args.already_done
        || args.ready;
    let (rows, known) = if asks_the_events {
        (rows, None)
    } else {
        let (rows, meta) = paginate("works list", rows, |row| row.id.clone(), page)?;
        (rows, Some(meta))
    };
    let blocked_targets = if args.ready {
        Some(standing_blocked_targets(place)?)
    } else {
        None
    };
    let now = Utc::now();
    let mut works = Vec::new();
    let mut roadmaps = Roadmaps::new(place);
    let leftovers = Leftovers::new(place);
    let versions = Versions::new(place).map_err(|error| db_error(&error))?;
    let drafts = view::saved_drafts(place).map_err(|error| db_error(&error))?;
    // one question for the merges and one for the drafts, however many works the list holds
    let hints = Hints::new(conn).map_err(|error| db_error(&error))?;
    let asked: Vec<_> = args
        .milestone
        .iter()
        .map(|wanted| roadmaps.wanted(wanted))
        .collect::<Result<_, _>>()?;
    for row in rows {
        let found = find::load(place, row.key)?;
        let opening = found.work.opening().map(|(_, opening)| opening);
        let is_for = |wanted: &String| match found.work.for_repositories() {
            Some([]) => wanted == NONE,
            Some(repositories) => repositories.contains(wanted),
            None => *wanted == found.repository,
        };
        let repositories = &args.for_repository;
        // the database knows more of a private work than the caller may be told
        let is_about = |item: &ItemRef| {
            opening.is_some_and(|opening| {
                opening
                    .targets
                    .iter()
                    .any(|target| ItemRef::parse(target, &found.repository) == *item)
            })
        };
        let wanted = item.as_ref().is_none_or(is_about)
            && (args.directive.is_empty() || {
                let mut answered = found.work.directives();
                answered.any(|number| args.directive.iter().any(|wanted| wanted == number))
            })
            && args
                .receiver
                .as_deref()
                .is_none_or(|receiver| found.work.receiver() == Some(receiver))
            && (repositories.is_empty() || repositories.iter().any(is_for))
            && (!args.unread_separate || look::unread(&found.work).next().is_some())
            && (!args.search_not_given || found.work.unsearched().next().is_some())
            && blocked_targets
                .as_ref()
                .is_none_or(|blocked| is_work_ready(&found, blocked));
        if !wanted {
            continue;
        }
        let membership = roadmaps.of(&found)?;
        if !asked.is_empty() && !asked.iter().any(|wanted| membership.is_of(wanted)) {
            continue;
        }
        let line = view::line(place, &found)?;
        let already_done = leftovers.of(&found, line.holder.as_ref())?;
        if args.already_done && !matches!(already_done, Some(AlreadyDone::Yes { .. })) {
            continue;
        }
        let mut waits = view::waits(&found);
        waits.retain(|wait| wait.settled.is_none());
        let given = view::given(place, &found)?;
        let saved = drafts
            .get(&found.id)
            .filter(|_| found.repository == place.here && !found.hidden);
        let reconcile_hint = hints.of(place, &found);
        works.push(WorkListed {
            version: versions.of(
                &found,
                &line,
                &given,
                &membership,
                already_done.as_ref(),
                saved,
                &reconcile_hint,
            )?,
            draft_at: view::draft_at(&found, saved),
            membership,
            estimate_raw_min: opening.and_then(|opening| opening.estimate_raw_min),
            surface: opening.and_then(|opening| opening.surface.clone()),
            active_stage: opening
                .and_then(|opening| super::stages::active_stage_id(&found, opening))
                .map(str::to_string),
            already_done,
            reconcile_hint,
            work: line,
            given,
            former_ids: view::former_ids(&found),
            opened_at: view::opened_at(&found),
            moved_at: found.work.moved_at().map(view::time),
            directives: found.work.directives().map(str::to_string).collect(),
            branches: found.work.branches().to_vec(),
            overdue: overdue(&found, &waits, now),
            waits,
            search_not_given: event::assigned(found.work.unsearched()),
        });
    }
    match known {
        Some(meta) => Ok((works, meta)),
        None => cut(works),
    }
}

/// One work read from a single SQLite snapshot for `canon board`.
pub(crate) struct BoardWorkRow {
    pub(crate) found: Found,
    pub(crate) line: super::report::WorkLine,
    pub(crate) membership: crate::roadmap::membership::Membership,
    pub(crate) already_done: Option<AlreadyDone>,
    pub(crate) draft_at: Option<String>,
}

/// Every work visible in `place.here` (local plus cross-repo references) read from one snapshot, newest opened first, without mutating holds.
pub(crate) fn all_for_board(place: &Place) -> Result<Vec<BoardWorkRow>, CliError> {
    let conn = place.db.conn();
    let _moment = one_moment(conn)?;
    let listed = visible_works(place, None)?;
    let mut roadmaps = Roadmaps::new(place);
    let leftovers = Leftovers::new(place);
    let drafts = view::saved_drafts(place).map_err(|error| db_error(&error))?;
    let mut rows = Vec::with_capacity(listed.len());
    for row in listed {
        let found = find::load(place, row.key)?;
        let membership = if found.hidden {
            crate::roadmap::membership::Membership::default()
        } else {
            roadmaps.of(&found)?
        };
        let line = view::line(place, &found)?;
        let already_done = if found.hidden {
            None
        } else {
            leftovers.of(&found, line.holder.as_ref())?
        };
        let saved = drafts
            .get(&found.id)
            .filter(|_| found.repository == place.here && !found.hidden);
        let draft_at = view::draft_at(&found, saved);
        rows.push(BoardWorkRow {
            found,
            line,
            membership,
            already_done,
            draft_at,
        });
    }
    Ok(rows)
}

pub(crate) fn run(args: &WorkListArgs) -> u8 {
    match list(args) {
        Ok((report, meta, here)) => {
            if args.json {
                crate::json_out::data_with_meta("works list", &report, meta.to_json());
                return 0;
            }
            for listed in &report.works {
                crate::say!(false, "{}", view::text(&listed.work));
                if let Some(milestones) = listed.membership.text(&here) {
                    crate::say!(false, "  milestones: {milestones}");
                }
                if let Some(AlreadyDone::Yes { by }) = &listed.already_done {
                    crate::say!(false, "  already done by {}", by.join(", "));
                }
                if !listed.reconcile_hint.is_empty() {
                    let merged = pull_hint::said(&listed.reconcile_hint);
                    crate::say!(false, "  merged since it was last saved: {merged}");
                }
                // said where the works were picked by it: a team then reads whose rows they are
                if args.search_not_given {
                    let rows = listed.search_not_given.join(", ");
                    crate::say!(false, "  no search given for: {rows}");
                }
                for wait in &listed.waits {
                    if listed.overdue.iter().any(|over| over.event == wait.event) {
                        crate::say!(
                            false,
                            "  its wait for {} was over at {}",
                            wait.on,
                            wait.until.as_deref().unwrap_or_default()
                        );
                    } else {
                        crate::say!(false, "  {}: {}", wait.kind, wait.on);
                    }
                }
            }
            if report.works.is_empty() {
                crate::say!(false, "no work");
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            0
        }
        Err(e) => e.emit("canon works list", args.json),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use canon_model::{WorkEvent, paths};
    use clap::Parser as _;
    use serde_json::json;

    use super::*;
    use crate::cli::works::WorkCommand;
    use crate::works::{db::Db, index::index};

    #[derive(clap::Parser)]
    struct Line {
        #[arg(long, global = true)]
        json: bool,
        #[command(subcommand)]
        command: WorkCommand,
    }

    /// Another run that writes about a work gives its row another key.
    #[test]
    fn a_list_answers_while_others_write_about_the_works_it_reads() {
        const WORKS: usize = 30;
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        std::fs::write(repo.join("canon.yaml"), "storage: { mode: local }\n").unwrap();
        let store = canon_store::store::Store::new(repo, false);
        for number in 0..WORKS {
            let opened: WorkEvent = serde_json::from_value(json!({
                "schema": 1, "kind": "work_event", "at": "2026-12-25T10:00:00Z", "authority": "unapproved-policy",
                "actor": {"agent_id": "ada", "session_id": "s-1"},
                "event_id": format!("01M9ZZN98KG7C8RR2WP9J5VP{number:02}"), "work_id": format!("w{number}"), "seq": 1, "hold": 1,
                "event": "open", "work_kind": "fix", "title": "t", "targets": ["standing#tests"]
            }))
            .unwrap();
            store.persist(&opened).unwrap();
        }
        let root = repo.to_str().unwrap();
        let line = Line::try_parse_from(["works", "list", "--repo", root]).unwrap();
        let WorkCommand::List(args) = line.command else {
            panic!("it is a list");
        };
        let page = args.page.page();
        // on a server every run uses the file itself, as this place does from here on; without one a read has a copy of it
        let mut place = Place::enter(repo, None).unwrap();
        place.settle().unwrap();

        let here = place.here.clone();
        let is_over = AtomicBool::new(false);
        let answers: Vec<_> = std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let mut db = Db::open(&repo.join(paths::WORKS_DB_FILE)).unwrap();
                while !is_over.load(Ordering::Relaxed) {
                    db.conn()
                        .execute("UPDATE folder SET stamp = ''", [])
                        .unwrap();
                    index(&mut db, &here, repo, None).unwrap();
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let answers = (0..100)
                .map(|_| listed(&place, None, &args, &page).map(|(works, _)| works.len()))
                .collect();
            is_over.store(true, Ordering::Relaxed);
            writer.join().unwrap();
            answers
        });
        for answer in answers {
            assert_eq!(answer.unwrap(), WORKS);
        }
    }
}
