//! `canon works list`: the works of a repository, the last opened first.

use canon_model::work_event::WorkState;
use chrono::{DateTime, Utc};
use rusqlite::params;

use super::compare::ItemRef;
use super::db::one_moment;
use super::event::{self, Stop};
use super::find::{self, Found};
use super::leftover::Leftovers;
use super::place::{db_error, reader, Place};
use super::report::{AlreadyDone, Wait, WorkListReport, WorkListed};
use super::target::{may_be_there, NONE};
use super::version::Versions;
use super::{
    hold::{self, Caller},
    look, view,
};
use crate::cli::works::{StateArg, WorkListArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::paging::PageMeta;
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
    let works = listed(&place, caller.as_ref(), args)?;
    let (works, meta) =
        crate::paging::paginate("works list", works, |listed| listed.work.id.clone(), &page)?;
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

/// The works `args` asks for, all of one moment.
fn listed(
    place: &Place,
    caller: Option<&Caller>,
    args: &WorkListArgs,
) -> Result<Vec<WorkListed>, CliError> {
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
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let keys: Vec<i64> = conn
        .prepare_cached("SELECT work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND (?2 IS NULL OR work.state = ?2) ORDER BY work.opened_at DESC, work.key DESC")
        .and_then(|mut keys| {
            // only an open work can be done already: the others are not read for it
            let state = args.work_state.map(|state| state_of(state).as_str());
            let state = state.or(args.already_done.then_some("open"));
            let keys = keys.query_map(params![place.here, state], |row| row.get(0))?;
            keys.collect()
        })
        .map_err(sql)?;
    let now = Utc::now();
    let mut works = Vec::new();
    let mut roadmaps = Roadmaps::new(place);
    let leftovers = Leftovers::new(place);
    let versions = Versions::new(place).map_err(|error| db_error(&error))?;
    let drafts = view::saved_drafts(place).map_err(|error| db_error(&error))?;
    let asked = args
        .milestone
        .as_deref()
        .map(|wanted| roadmaps.wanted(wanted))
        .transpose()?;
    for key in keys {
        let found = find::load(place, key)?;
        let opening = found.work.opening().map(|(_, opening)| opening);
        let is_about = |item: &ItemRef| {
            opening.is_some_and(|opening| {
                opening
                    .targets
                    .iter()
                    .any(|target| ItemRef::parse(target, &place.here) == *item)
            })
        };
        let is_for = |wanted: &String| match found.work.for_repositories() {
            Some([]) => wanted == NONE,
            Some(repositories) => repositories.contains(wanted),
            None => *wanted == place.here,
        };
        let repositories = &args.for_repository;
        let wanted = held.as_ref().is_none_or(|held| held.contains(&found.id))
            && item.as_ref().is_none_or(is_about)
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
            && (!args.search_not_given || found.work.unsearched().next().is_some());
        if !wanted {
            continue;
        }
        let membership = roadmaps.of(&found)?;
        if asked.as_ref().is_some_and(|asked| !membership.is_of(asked)) {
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
        let saved = drafts.get(&found.id).filter(|_| !found.hidden);
        works.push(WorkListed {
            version: versions.of(
                &found,
                &line,
                &given,
                &membership,
                already_done.as_ref(),
                saved,
            )?,
            draft_at: view::draft_at(&found, saved),
            membership,
            already_done,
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
    Ok(works)
}

/// One work read from a single SQLite snapshot for `canon board`.
pub(crate) struct BoardWorkRow {
    pub(crate) found: Found,
    pub(crate) line: super::report::WorkLine,
    pub(crate) membership: crate::roadmap::membership::Membership,
    pub(crate) already_done: Option<AlreadyDone>,
    pub(crate) draft_at: Option<String>,
}

/// Every work of `place.here` read from one snapshot, newest opened first, without mutating holds.
pub(crate) fn all_for_board(place: &Place) -> Result<Vec<BoardWorkRow>, CliError> {
    let conn = place.db.conn();
    let _moment = one_moment(conn)?;
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let keys: Vec<i64> = conn
        .prepare_cached("SELECT work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 ORDER BY work.opened_at DESC, work.key DESC")
        .and_then(|mut stmt| {
            let rows = stmt.query_map(params![place.here], |row| row.get(0))?;
            rows.collect()
        })
        .map_err(sql)?;
    let mut roadmaps = Roadmaps::new(place);
    let leftovers = Leftovers::new(place);
    let drafts = view::saved_drafts(place).map_err(|error| db_error(&error))?;
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        let found = find::load(place, key)?;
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
        let saved = drafts.get(&found.id).filter(|_| !found.hidden);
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

    use canon_model::{paths, WorkEvent};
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
                .map(|_| listed(&place, None, &args).map(|works| works.len()))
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
