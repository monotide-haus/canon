//! `canon works list`: the works of a repository, the last opened first.

use canon_model::work_event::WorkState;
use chrono::{DateTime, Utc};
use rusqlite::params;

use super::compare::ItemRef;
use super::event::Stop;
use super::find::{self, Found};
use super::place::{db_error, reader, Place};
use super::report::{Wait, WorkListReport, WorkListed};
use super::target::{may_be_there, NONE};
use super::{hold, look, view};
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
fn overdue(found: &Found, waits: &[Wait], now: DateTime<Utc>) -> Vec<Wait> {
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
    let conn = place.db.conn();
    let held =
        match (args.mine, &caller) {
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
    if let Some(item) = &item {
        if !may_be_there(&place, item)? {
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
            let state = args.work_state.map(|state| state_of(state).as_str());
            let keys = keys.query_map(params![place.here, state], |row| row.get(0))?;
            keys.collect()
        })
        .map_err(sql)?;
    let now = Utc::now();
    let mut works = Vec::new();
    let mut roadmaps = Roadmaps::new(&place);
    let asked = args
        .milestone
        .as_deref()
        .map(|wanted| roadmaps.wanted(wanted))
        .transpose()?;
    for key in keys {
        let found = find::load(&place, key)?;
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
            && (!args.unread_separate || look::unread(&found.work).next().is_some());
        if !wanted {
            continue;
        }
        let membership = roadmaps.of(&found)?;
        if asked.as_ref().is_some_and(|asked| !membership.is_of(asked)) {
            continue;
        }
        let mut waits = view::waits(&found);
        waits.retain(|wait| wait.settled.is_none());
        works.push(WorkListed {
            membership,
            work: view::line(&place, &found)?,
            given: view::given(&place, &found)?,
            former_ids: view::former_ids(&found),
            opened_at: view::opened_at(&found),
            moved_at: found.work.moved_at().map(view::time),
            directives: found.work.directives().map(str::to_string).collect(),
            branches: found.work.branches().to_vec(),
            overdue: overdue(&found, &waits, now),
            waits,
        });
    }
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
