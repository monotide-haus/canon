//! `canon works list`: the works of a repository, the last opened first.

use canon_model::work_event::{AnswerKind, WorkState};
use canon_model::WorkContent;

use super::compare::{target, ItemRef, Target};
use super::find::{self, Found};
use super::place::{db_error, reader, Place};
use super::report::WorkListReport;
use super::{hold, view};
use crate::cli::works::{StateArg, WorkListArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::paging::PageMeta;

fn is_in(state: WorkState, wanted: StateArg) -> bool {
    matches!(
        (state, wanted),
        (WorkState::Open, StateArg::Open)
            | (WorkState::Closed, StateArg::Closed)
            | (WorkState::Withdrawn, StateArg::Withdrawn)
    )
}

/// Whether the work was opened separately from another and no other agent has looked at that.
fn is_unread(found: &Found) -> bool {
    found.work.events.iter().any(|event| {
        matches!(&event.content, WorkContent::Answer(answer) if answer.answer == AnswerKind::Separately)
            && !found.work.events.iter().any(|later| {
                matches!(&later.content, WorkContent::Look(look) if look.answer_event == event.event_id)
            })
    })
}

fn list(args: &WorkListArgs) -> Result<(WorkListReport, PageMeta), CliError> {
    let caller = reader();
    let place = Place::enter(&resolve_repo_root(&args.repo), caller.as_ref())?;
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
    let item = args
        .item
        .as_deref()
        .map(|item| ItemRef::parse(item, &place.here));
    if let Some(item) = &item {
        if target(conn, item)? == Target::None {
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
        .prepare_cached("SELECT work.key FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 ORDER BY work.opened_at DESC, work.key DESC")
        .and_then(|mut keys| {
            let keys = keys.query_map([&place.here], |row| row.get(0))?;
            keys.collect()
        })
        .map_err(sql)?;
    let mut works = Vec::new();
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
        let wanted = args
            .status
            .is_none_or(|status| is_in(found.state(), status))
            && held.as_ref().is_none_or(|held| held.contains(&found.id))
            && item.as_ref().is_none_or(is_about)
            && args.directive.as_ref().is_none_or(|directive| {
                opening.is_some_and(|opening| opening.directives.contains(directive))
            })
            && (!args.unread_separate || is_unread(&found));
        if wanted {
            works.push(view::line(&place, &found)?);
        }
    }
    let (works, meta) = crate::paging::paginate(
        "works list",
        works,
        |work| work.id.clone(),
        &args.page.page(),
    )?;
    Ok((WorkListReport { works }, meta))
}

pub(crate) fn run(args: &WorkListArgs) -> u8 {
    match list(args) {
        Ok((report, meta)) => {
            if args.json {
                crate::json_out::data_with_meta("works list", &report, meta.to_json());
                return 0;
            }
            for work in &report.works {
                crate::say!(false, "{}", view::text(work));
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
