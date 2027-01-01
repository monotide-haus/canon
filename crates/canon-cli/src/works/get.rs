//! `canon works get`: one work whole.

use std::collections::BTreeSet;

use canon_model::WorkContent;
use canon_model::work_event::{
    AnswerKind, LookVerdict, ReopenReason, SearchFound, SearchNote, WorkState,
};
use canon_model::works_place::{AnswerGround, NamedSession, ShownHolder};
use chrono::DateTime;
use rusqlite::params;

use super::compare::ItemRef;
use super::db::{DbError, one_moment};
use super::find::{self, Found};
use super::leftover::Leftovers;
use super::place::{Place, reader};
use super::report::{AlreadyDone, Answered, Branch, RevalidationSummary, WorkReport};
use super::{claim, event, found, merged, note, notices, view};
use crate::cli::works::WorkGetArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::roadmap::membership::Roadmaps;

fn reason_name(reason: ReopenReason) -> &'static str {
    match reason {
        ReopenReason::After => "after",
        ReopenReason::Omitted => "omitted",
        ReopenReason::Wrong => "wrong",
        ReopenReason::Changed => "changed",
        ReopenReason::Conflicts => "conflicts",
    }
}

fn answer_name(answer: AnswerKind) -> &'static str {
    match answer {
        AnswerKind::Join => "join",
        AnswerKind::Use => "use",
        AnswerKind::Rest => "rest",
        AnswerKind::Split => "split",
        AnswerKind::Separately => "separately",
    }
}

/// What the work said of others when it was opened.
fn answers(found: &Found) -> Vec<Answered> {
    let mut answers: Vec<Answered> = found
        .work
        .opening()
        .and_then(|(_, opening)| opening.reopens.as_ref())
        .map(|reopening| Answered {
            work: reopening.result.to_string(),
            answer: reason_name(reopening.reason).to_string(),
            reason: None,
            looked: None,
        })
        .into_iter()
        .collect();
    for event in &found.work.events {
        let WorkContent::Answer(answer) = &event.content else {
            continue;
        };
        let looked = found.work.events.iter().rev().find_map(|later| {
            let WorkContent::Look(look) = &later.content else {
                return None;
            };
            (look.answer_event == event.event_id).then(|| {
                format!(
                    "{} by {}{}",
                    match look.verdict {
                        LookVerdict::Separate => "separate",
                        LookVerdict::Same => "same",
                    },
                    later.envelope.actor.agent_id,
                    look.note
                        .as_ref()
                        .map_or_default(|note| format!(": {note}"))
                )
            })
        });
        answers.push(Answered {
            work: answer.reference.clone(),
            answer: answer_name(answer.answer).to_string(),
            reason: answer.reason.clone(),
            looked,
        });
    }
    answers
}

fn has_answered(work: &Found, other: &Found) -> bool {
    work.work.events.iter().any(|event| {
        matches!(&event.content, WorkContent::Answer(answer) if answer.other.as_str() == other.id)
    })
}

/// The open works on the same items that neither side said anything of.
pub(crate) fn unanswered(place: &Place, work: &Found) -> Result<Vec<String>, DbError> {
    if work.state() != WorkState::Open || work.hidden {
        return Ok(Vec::new());
    }
    let keys: Vec<(i64, String)> = place
        .db
        .conn()
        .prepare_cached("SELECT DISTINCT work.key, repository.name FROM target AS mine JOIN target AS theirs ON theirs.repository = mine.repository AND theirs.item = mine.item JOIN work ON work.key = theirs.work JOIN repository ON repository.id = work.repository WHERE mine.work = ?1 AND theirs.work <> ?1 AND work.state = 'open' ORDER BY work.opened_at, work.key")?
        .query_map(params![work.key], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut unanswered = Vec::new();
    for (key, repository) in keys {
        if !place
            .covered
            .iter()
            .any(|held| held.readable && held.name == repository)
        {
            continue;
        }
        let other = find::load(place, key)?;
        if !other.hidden && !has_answered(work, &other) && !has_answered(&other, work) {
            unanswered.push(other.id);
        }
    }
    Ok(unanswered)
}

/// Whether an event of a private work could not be read. It may come back, and nothing in the records says so then.
fn misses_a_private_event(place: &Place) -> Result<bool, DbError> {
    if place.private.is_none() {
        return Ok(false);
    }
    Ok(place
        .db
        .conn()
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM work JOIN event ON event.work = work.key WHERE work.private AND json_extract(event.body, '$.event') = 'private')")?
        .query_row([], |row| row.get(0))?)
}

/// What the answer about `found` stands on beside the records and the code of this repository; `None` when it is for this call
/// alone. `looked_at` are the items whose works were looked at beside its own, and `all_works` whether that was not all.
fn ground(
    place: &Place,
    found: &Found,
    given: &str,
    report: &WorkReport,
    (mut looked_at, all_works): (BTreeSet<String>, bool),
    roadmaps: BTreeSet<String>,
) -> Result<Option<AnswerGround>, DbError> {
    if place.has_told() || misses_a_private_event(place)? {
        return Ok(None);
    }
    let targets = found.work.opening().into_iter();
    looked_at.extend(
        targets
            .flat_map(|(_, opening)| &opening.targets)
            .map(|target| note::spelled(&ItemRef::parse(target, &found.repository))),
    );
    let holder = match &report.work.holder {
        Some(holder) => {
            let Ok(seen) = DateTime::parse_from_rfc3339(&holder.seen) else {
                return Ok(None);
            };
            Some(ShownHolder {
                session: NamedSession {
                    actor: holder.actor.clone(),
                    session: holder.session.clone(),
                },
                seen: seen.timestamp(),
                silent_after: place.silent_after,
                silent: holder.silent,
                place: None,
            })
        }
        None => None,
    };
    // a new work can take a name that is not the whole id of one of this repository
    let is_named_whole = found.repository == place.here
        && (found.id == given || report.former_ids.iter().any(|id| id == given));
    Ok(Some(AnswerGround {
        repository: found.repository.clone(),
        id: found.id.clone(),
        items: looked_at,
        roadmaps,
        all_works: all_works || !is_named_whole,
        branches: !report.branches.is_empty(),
        holder,
    }))
}

/// What `works get` answers.
struct Got {
    report: WorkReport,
    /// The repository the command runs in.
    here: String,
    ground: Option<AnswerGround>,
}

fn get(args: &WorkGetArgs) -> Result<Got, CliError> {
    let mut place = Place::enter(&resolve_repo_root(&args.repo), reader().as_ref())?;
    let moment = one_moment(place.db.conn())?;
    let found = found::readable(&place, "/id", &args.id)?;
    let opening = found.work.opening();
    let line = view::line(&place, &found)?;
    let draft = if found.hidden {
        None
    } else {
        view::last_draft(&place, &found)?
    };
    let list = view::list(&found);
    let brief = view::last_brief(&found);
    let closing = found.work.closings().last().map(|(_, closing)| closing);
    let states: Vec<_> = if found.state() == WorkState::Closed {
        found
            .work
            .closings()
            .next()
            .map_or_default(|(_, closing)| closing.rows.clone())
    } else {
        view::states(list, draft.as_ref(), brief.as_ref())
    };
    let hold_ended = view::hold_ended(&place, &found)?;
    let opened_at = found.work.opened_at();
    let branches = if found.repository == place.here {
        let branches = found.work.branches().iter();
        branches
            .map(|name| Branch {
                name: name.clone(),
                merged_as: opened_at.and_then(|at| merged::merged_as(&place.repo, name, at)),
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut roadmaps = Roadmaps::new(&place);
    let membership = roadmaps.of(&found)?;
    let others = roadmaps.asked().filter(|name| **name != place.here);
    let others = others.cloned().collect();
    let leftovers = Leftovers::new(&place);
    let already_done = leftovers.of(&found, line.holder.as_ref())?;
    let off_roadmap = found.work.off_roadmap().map(str::to_string);
    let estimate_raw_min = opening.and_then(|(_, opening)| opening.estimate_raw_min);
    let workflow_plan = super::stages::plan_of(&place, &found);
    let report = WorkReport {
        membership,
        off_roadmap,
        estimate_raw_min,
        workflow_plan,
        given: view::given(&place, &found)?,
        former_ids: view::former_ids(&found),
        opened_at: view::opened_at(&found),
        ended_at: found.work.end().map(|end| view::time(end.at)),
        deliverables: opening
            .into_iter()
            .flat_map(|(_, opening)| &opening.deliverables)
            .filter_map(|held| {
                Some(format!(
                    "{}={}",
                    held.row.as_str(),
                    held.performer.as_ref()?
                ))
            })
            .collect(),
        search_not_given: event::assigned(found.work.unsearched()),
        search: found.work.searches().cloned().collect(),
        already_done,
        hold_ended,
        brief: brief.map(|(brief, _)| brief),
        draft: draft.map(|(draft, _)| draft),
        rows: view::count(list, &states),
        rows_left: if found.state() == WorkState::Open {
            view::left(list, &states)
        } else {
            Vec::new()
        },
        as_of: closing.and_then(|closing| closing.as_of.clone()),
        waits: view::waits(&found),
        branches,
        directives: found.work.directives().map(str::to_string).collect(),
        unverified_directives: found.work.unverified_directives().to_vec(),
        answers: answers(&found),
        unanswered: unanswered(&place, &found)?,
        said_twice: found.work.said_twice(),
        not_looked_at_since: if found.hidden {
            Vec::new()
        } else {
            notices::not_looked_at(&place, &found)?
        },
        revalidations: found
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
            .collect(),
        events: found.work.events.len(),
        record: args.events.then(|| found.work.events.clone()),
        work: line,
    };
    let ground = ground(
        &place,
        &found,
        &args.id,
        &report,
        leftovers.stood_on(),
        others,
    )?;
    drop(moment);
    let here = place.here.clone();
    place.answered()?;
    Ok(Got {
        report,
        here,
        ground,
    })
}

/// One note of a search record in words.
fn looked(note: &SearchNote) -> String {
    let row = note.row.as_str();
    match &note.found {
        SearchFound::Closest { closest } => format!("{row}: {closest}"),
        SearchFound::Nothing { places, words } => format!(
            "{row}: nothing in {} by {}",
            places.join(", "),
            words.join(", ")
        ),
    }
}

/// Says the work `report`.
/// `here` is the repository the command runs in.
pub(crate) fn say(report: &WorkReport, here: &str) {
    crate::say!(false, "{}", view::text(&report.work));
    if let Some(holder) = &report.work.holder {
        crate::say!(
            false,
            "held by {} in the session {} since {}, number {}",
            holder.actor,
            holder.session,
            holder.since,
            holder.number
        );
    }
    if let Some(ended) = &report.hold_ended {
        crate::say!(false, "{ended}");
    }
    let part = |name: &str, said: String| {
        if !said.is_empty() {
            crate::say!(false, "{name}: {said}");
        }
    };
    part("about", report.work.about.join(", "));
    part(
        "milestones",
        report.membership.text(here).unwrap_or_default(),
    );
    part(
        "off the roadmap",
        report.off_roadmap.clone().unwrap_or_default(),
    );
    if let Some(estimate) = report.estimate_raw_min {
        part("estimate", format!("{estimate} min"));
    }
    part("delivers", report.deliverables.join(", "));
    part("no search given for", report.search_not_given.join(", "));
    part(
        "looked for",
        report
            .search
            .iter()
            .map(looked)
            .collect::<Vec<_>>()
            .join("; "),
    );
    match &report.already_done {
        Some(AlreadyDone::Yes { by }) => part("already done by", by.join(", ")),
        Some(AlreadyDone::Unknown { items }) => {
            part("whether it is done cannot be said of", items.join(", "));
        }
        None => {}
    }
    part("directives", report.directives.join(", "));
    part(
        "unverified directives",
        report.unverified_directives.join(", "),
    );
    part("for", report.given.receiver.clone().unwrap_or_default());
    part("former ids", report.former_ids.join(", "));
    if let Some(rows) = &report.rows {
        let mut extra = String::new();
        if rows.deferred > 0 {
            extra.push_str(&format!(", {} deferred", rows.deferred));
        }
        if rows.dropped > 0 {
            extra.push_str(&format!(", {} dropped", rows.dropped));
        }
        part(
            "rows",
            format!(
                "{} of {} done, {} not applicable{extra}, {} open{}",
                rows.done,
                rows.all,
                rows.not_applicable,
                rows.open,
                report.as_of.as_ref().map_or_default(|as_of| format!(
                    "; true for {} at {}",
                    as_of.commit,
                    super::view::time(as_of.at)
                ))
            ),
        );
    }
    part("rows left", claim::some(&report.rows_left));
    part(
        "not looked at since it changed",
        report.not_looked_at_since.join(", "),
    );
    for wait in &report.waits {
        let mut said = format!("{} ({})", wait.on, wait.event);
        for more in [&wait.note, &wait.reference].into_iter().flatten() {
            said.push_str(&format!("; {more}"));
        }
        if let Some(until) = &wait.until {
            said.push_str(&format!("; until {until}"));
        }
        match &wait.settled {
            None => said.push_str(". It stands"),
            Some(settled) => {
                let answer: Vec<&str> = [&settled.note, &settled.reference]
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .collect();
                said.push_str(&format!(
                    ". Settled by {}: {}",
                    settled.by,
                    answer.join("; ")
                ));
            }
        }
        part(&wait.kind, said);
    }
    for branch in &report.branches {
        part(
            "branch",
            match &branch.merged_as {
                Some(commit) => format!(
                    "{} was merged as {commit}; it can be the result: --delivered code={commit}",
                    branch.name
                ),
                None => format!("{}: no commit was found that merged it", branch.name),
            },
        );
    }
    for answer in &report.answers {
        let mut said = format!("{} {}", answer.answer, answer.work);
        if let Some(reason) = &answer.reason {
            said.push_str(&format!(": {reason}"));
        }
        if answer.answer == "separately" {
            said.push_str(&match &answer.looked {
                Some(looked) => format!(". Looked at: {looked}"),
                None => ". No other agent has looked at it".to_string(),
            });
        }
        part("answer", said);
    }
    part(
        "open on the same items and unanswered",
        report.unanswered.join(", "),
    );
    for twice in &report.said_twice {
        part("said twice", twice.clone());
    }
    for rev in &report.revalidations {
        let mut detail = format!(
            "{} {} by {}: {}",
            rev.marker,
            rev.verdict.as_str(),
            rev.by,
            rev.note
        );
        if rev.self_only {
            detail.push_str(" (self-only)");
        }
        part("revalidation", detail);
    }
    if let Some(brief) = &report.brief {
        crate::say!(
            false,
            "\n{}:\n{}",
            view::brief_head(brief),
            brief.text.trim_end()
        );
    }
    if let Some(draft) = &report.draft {
        crate::say!(
            false,
            "\ndraft of {}, {}:\n{}",
            draft.by,
            draft.at,
            draft.text.trim_end()
        );
    }
    for event in report.record.iter().flatten() {
        crate::say!(
            false,
            "\n{}",
            serde_json::to_string_pretty(event).unwrap_or_default()
        );
    }
}

pub(crate) fn run(args: &WorkGetArgs) -> u8 {
    match get(args) {
        Ok(Got {
            mut report,
            here,
            mut ground,
        }) => {
            if args.json {
                let shown = crate::json_out::data_showing("works get", &mut report, |report| {
                    if let Some(holder) = &mut report.work.holder {
                        holder.seen = "x".repeat(holder.seen.len());
                    }
                });
                if let Some(holder) = ground.as_mut().and_then(|ground| ground.holder.as_mut()) {
                    holder.place = shown;
                }
            } else {
                say(&report, &here);
            }
            if let Some(ground) = ground {
                note::answer(ground);
            }
            0
        }
        Err(e) => e.emit("canon works get", args.json),
    }
}
