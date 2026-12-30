//! `canon works open`: comparing a new work with those there are, and recording it. `canon works describe` goes the same way for
//! a work that was brought in, which is there already and lacks what an opening says.
//!
//! The refusals come in one order, whatever else is wrong: the items, the deliverables, the search, the trial, a finished
//! result, the works that ask, the answers. Each has a code of its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use canon_model::work_event::{
    AnswerKind, Assignment, Deliverable, ReopenReason, Reopening, SearchFound, SearchNote, Trial,
    WorkAnswer, WorkKind, WorkOpening, WorkRow, WorkState,
};
use canon_model::{WorkContent, WorkId};
use chrono::Utc;
use rusqlite::params;

use super::arguments::at;
use super::compare::{
    compare, forget_opening, note_opening, works_with, Asked, Comparison, ItemRef, Overlap,
};
use super::db::one_moment;
use super::event::without_search;
use super::find::{self, Found};
use super::place::{db_error, writer, Place};
use super::record::{self, Ids, Recorder};
use super::report::{rows_of, RowsLeft, SameWords, WorkOpenReport};
use super::target::{self, Named};
use super::{describe, found, hold, lines, view};
use crate::cli::works::{KindArg, WorkOpenArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::roadmap::membership::{Membership, Roadmaps};

impl From<KindArg> for WorkKind {
    fn from(kind: KindArg) -> Self {
        match kind {
            KindArg::Build => WorkKind::Build,
            KindArg::Documentation => WorkKind::Documentation,
            KindArg::Research => WorkKind::Research,
            KindArg::Survey => WorkKind::Survey,
            KindArg::Fix => WorkKind::Fix,
        }
    }
}

const ROWS: [Deliverable; 9] = [
    Deliverable::Text,
    Deliverable::Code,
    Deliverable::Tests,
    Deliverable::Measurement,
    Deliverable::Review,
    Deliverable::Release,
    Deliverable::Table,
    Deliverable::Decision,
    Deliverable::Rows,
];

/// The deliverable called `name`.
pub(crate) fn deliverable(name: &str) -> Option<Deliverable> {
    ROWS.into_iter().find(|row| row.as_str() == name)
}

/// Splits each `<row>=<value>`. The check of the argument saw to it that the row is one there is.
pub(crate) fn pairs(given: &[String]) -> Vec<(Deliverable, &str)> {
    given
        .iter()
        .filter_map(|pair| {
            let (row, value) = pair.split_once('=')?;
            Some((deliverable(row)?, value.trim()))
        })
        .collect()
}

const LARGER_KINDS: &str = "add `--work-kind build`, `documentation`, `research` or `survey`";

/// What of the arguments needs no repository.
pub(crate) fn check(args: &WorkOpenArgs) -> Result<(), CliError> {
    crate::authors::check_arguments(
        args.author.actor.as_deref(),
        args.author.session_id.as_ref(),
    )?;
    if let Some(title) = &args.title {
        crate::scaffold::one_line("title", title)?;
    }
    super::arguments::check_answers(&args.answer)?;
    crate::directives::check_numbers("/directive", &args.directive)?;
    if args.for_repository.len() > 1 && args.for_repository.iter().any(|name| name == target::NONE)
    {
        return Err(refused(
            "INPUT_INVALID",
            "the work is for no repository and for one too",
        )
        .field("/forRepository")
        .hint(atip::Hint::text(
            "name the repositories, or `--for-repository none` alone",
        )));
    }
    let small = args.work_kind.is_none_or(|kind| kind == KindArg::Fix);
    if small && (args.items.len() > 1 || args.rows.is_some()) {
        return Err(refused(
            "INPUT_INVALID",
            "a fix is about one item and has no list: a larger work names its kind",
        )
        .field(if args.items.len() > 1 {
            "/items"
        } else {
            "/rows"
        })
        .hint(atip::Hint::text(LARGER_KINDS)));
    }
    if small {
        let given = pairs(&args.deliver);
        let mut named: BTreeSet<&str> = given
            .iter()
            .map(|(_, performer)| *performer)
            .filter(|performer| !matches!(*performer, "" | "none"))
            .collect();
        // whoever opens a fix delivers its code, when nothing else is said of it
        if !given.iter().any(|(row, _)| *row == Deliverable::Code) {
            named.extend(args.author.actor.as_deref().map(str::trim));
        }
        if named.len() > 1 {
            return Err(refused(
                "INPUT_INVALID",
                format!(
                    "a fix is done by one, and {} share this one: a work of several names its kind",
                    named.into_iter().collect::<Vec<_>>().join(" and ")
                ),
            )
            .field("/deliver")
            .hint(atip::Hint::text(LARGER_KINDS)));
        }
    }
    if let Some(reason) = &args.off_roadmap {
        crate::scaffold::one_line("offRoadmap", reason)?;
        if reason.is_empty() {
            return Err(refused("INPUT_INVALID", "`--off-roadmap` says no reason")
                .field("/offRoadmap")
                .hint(atip::Hint::text(
                    "say in one line why the work is on no milestone",
                )));
        }
    }
    Ok(())
}

/// The names of `rows` as a list in a sentence.
pub(crate) fn names(rows: &[Deliverable]) -> String {
    rows.iter()
        .map(|row| format!("`{}`", row.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Who delivers what. A fix needs no `--deliver`: whoever opens it delivers its code.
fn assignments(
    kind: WorkKind,
    given: &[String],
    opener: &str,
) -> Result<Vec<Assignment>, CliError> {
    let mut performers: BTreeMap<Deliverable, BTreeSet<&str>> = BTreeMap::new();
    for (row, performer) in pairs(given) {
        performers.entry(row).or_default().insert(performer);
    }
    if kind == WorkKind::Fix {
        performers
            .entry(Deliverable::Code)
            .or_insert_with(|| BTreeSet::from([opener]));
    }
    let missing: Vec<Deliverable> = rows_of(kind)
        .iter()
        .copied()
        .filter(|row| !performers.contains_key(row))
        .collect();
    if let Some(first) = missing.first() {
        return Err(at(refused(
            "WORK_DELIVERABLE_REQUIRED",
            format!(
                "a work of the kind `{}` says of each of its rows who delivers it, and nothing is said of {}",
                kind.as_str(),
                names(&missing)
            ),
        ), "/deliver")
        .expected(missing.iter().map(|row| row.as_str()))
        .hint(atip::Hint::text(format!(
            "add `--deliver {row}=<actor>`, or `--deliver {row}=none` when the work does not need it",
            row = first.as_str()
        ))));
    }
    let nobody: Vec<Deliverable> = performers
        .iter()
        .filter(|(_, named)| named.contains(""))
        .map(|(row, _)| *row)
        .collect();
    if let Some(first) = nobody.first() {
        return Err(refused(
            "WORK_PERFORMER_REQUIRED",
            format!("nobody delivers {}", names(&nobody)),
        )
        .field("/deliver")
        .hint(atip::Hint::text(format!(
            "write `--deliver {row}=<actor>`, or `--deliver {row}=none` when the work does not need it",
            row = first.as_str()
        ))));
    }
    if let Some((row, named)) = performers.iter().find(|(_, named)| named.len() > 1) {
        let named: Vec<&str> = named.iter().copied().collect();
        return Err(refused(
            "WORK_PERFORMER_CONFLICT",
            format!(
                "`{}` has {} performers: {}",
                row.as_str(),
                named.len(),
                named.join(", ")
            ),
        )
        .field("/deliver")
        .hint(atip::Hint::text(
            "one of them delivers it here; open a second work for what the other does",
        )));
    }
    Ok(performers
        .into_iter()
        .map(|(row, named)| Assignment {
            row,
            performer: named
                .into_iter()
                .next()
                .filter(|performer| *performer != "none")
                .map(str::to_string),
        })
        .collect())
}

/// The search notes that `--closest`, `--looked` with `--words`, and `--able` give for the rows somebody delivers, and the
/// rows of which they say nothing.
pub(crate) fn notes(
    [closest, able, looked, words]: [&[String]; 4],
    assignments: &[Assignment],
) -> (Vec<SearchNote>, Vec<Deliverable>) {
    let group = |given: &[String]| {
        let mut by_row: BTreeMap<Deliverable, Vec<String>> = BTreeMap::new();
        for (row, value) in pairs(given) {
            if !value.is_empty() {
                by_row.entry(row).or_default().push(value.to_string());
            }
        }
        by_row
    };
    let closest = group(closest);
    let able = group(able);
    let mut looked = group(looked);
    let mut words = group(words);
    let mut notes = Vec::new();
    let mut missing = Vec::new();
    for assignment in assignments.iter().filter(|held| held.performer.is_some()) {
        let row = assignment.row;
        let found: Vec<&String> = closest
            .get(&row)
            .or_else(|| able.get(&row))
            .into_iter()
            .flatten()
            .collect();
        if !found.is_empty() {
            notes.extend(found.into_iter().map(|closest| SearchNote {
                row,
                found: SearchFound::Closest {
                    closest: closest.clone(),
                },
            }));
            continue;
        }
        match (looked.remove(&row), words.remove(&row)) {
            (Some(places), Some(words)) => notes.push(SearchNote {
                row,
                found: SearchFound::Nothing { places, words },
            }),
            _ => missing.push(row),
        }
    }
    (notes, missing)
}

/// What was looked for before, for each deliverable somebody delivers. A fix needs none, and keeps what it was given.
fn searches(
    args: &WorkOpenArgs,
    kind: WorkKind,
    assignments: &[Assignment],
) -> Result<Vec<SearchNote>, CliError> {
    let given = [&args.closest, &args.able, &args.looked, &args.searched].map(Vec::as_slice);
    let (notes, missing) = notes(given, assignments);
    let Some(first) = missing.first().filter(|_| kind != WorkKind::Fix) else {
        return Ok(notes);
    };
    let row = first.as_str();
    Err(at(refused(
        "WORK_SEARCH_REQUIRED",
        format!(
            "nothing says what there is already for {}: neither the closest thing, nor where and by which words nothing was found",
            names(&missing)
        ),
    ), "/closest")
    .expected(missing.iter().map(|row| row.as_str()))
    .hint(atip::Hint::text(format!(
        "look with `canon works search <word>...`, then add `--closest {row}=<place>`, or `--looked {row}=<place> --words {row}='<words>'`"
    ))))
}

fn trials(args: &WorkOpenArgs) -> Result<Vec<Trial>, CliError> {
    let tried: HashMap<Deliverable, &str> = pairs(&args.tried).into_iter().collect();
    let gave: HashMap<Deliverable, &str> = pairs(&args.gave).into_iter().collect();
    pairs(&args.able)
        .into_iter()
        .map(|(row, reference)| {
            let said = |of: &HashMap<Deliverable, &str>| {
                of.get(&row)
                    .filter(|said| !said.is_empty())
                    .map(|said| (*said).to_string())
            };
            if let (Some(input), Some(outcome)) = (said(&tried), said(&gave)) {
                Ok(Trial {
                    row,
                    reference: reference.to_string(),
                    input,
                    outcome,
                })
            } else {
                    let row = row.as_str();
                    Err(at(refused(
                        "WORK_TRIAL_REQUIRED",
                        format!("`{reference}` may already do `{row}`, and nothing says what it gave when it was tried"),
                    ), "/able")
                    .hint(atip::Hint::text(format!(
                        "try it on the same input, then add `--tried {row}='<input>' --gave {row}='<outcome>'`"
                    ))))
            }
        })
        .collect()
}

/// `--answer <answer>:<work>` and `--because <reason>:<work>`, whose domain is checked.
pub(crate) fn answer_kind(name: &str) -> Option<AnswerKind> {
    Some(match name {
        "join" => AnswerKind::Join,
        "use" => AnswerKind::Use,
        "rest" => AnswerKind::Rest,
        "split" => AnswerKind::Split,
        "separately" => AnswerKind::Separately,
        _ => return None,
    })
}

fn reopen_reason(name: &str) -> Option<ReopenReason> {
    Some(match name {
        "after" => ReopenReason::After,
        "omitted" => ReopenReason::Omitted,
        "wrong" => ReopenReason::Wrong,
        "changed" => ReopenReason::Changed,
        "conflicts" => ReopenReason::Conflicts,
        _ => return None,
    })
}

/// One `--answer`, and the work it names when there is one.
struct Answer<'a> {
    kind: AnswerKind,
    given: &'a str,
    work: Option<Found>,
}

fn answers<'a>(place: &Place, args: &'a WorkOpenArgs) -> Result<Vec<Answer<'a>>, CliError> {
    let mut answers = Vec::new();
    for given in &args.answer {
        if let Some((kind, work)) = given.split_once(':') {
            if let Some(kind) = answer_kind(kind) {
                answers.push(Answer {
                    kind,
                    given: work,
                    work: find::anywhere(place, work)?,
                });
            }
        }
    }
    Ok(answers)
}

/// `--because`: the reason, the work as it was given, and the work when there is one.
type Because<'a> = (ReopenReason, &'a str, Option<Found>);

fn is_same(found: &Found, overlap: &Overlap) -> bool {
    found.repository == overlap.repository && found.id == overlap.work
}

/// The refusal over the works `asking`: each with who holds it, what is shared, and where to open it. An error lists its
/// `details` only when there are two or more, so a single work is told in the message.
fn asks(
    place: &Place,
    code: &'static str,
    field: &str,
    what: &str,
    asking: &[&Overlap],
) -> Result<CliError, CliError> {
    let mut told = Vec::new();
    for overlap in asking {
        let overlapping = view::overlapping(place, overlap)?;
        told.push(format!(
            "{}. Shared: {}. Open it: `canon works get {}`",
            view::text(&overlapping.work),
            overlapping.shared.join("; "),
            overlap.work
        ));
    }
    if let [one] = told.as_slice() {
        return Ok(at(refused(code, format!("{what}: {one}")), field));
    }
    let details = told
        .into_iter()
        .map(|one| at(refused(code, one), field))
        .collect();
    Ok(at(
        refused(code, format!("{} times: {what}", asking.len())),
        field,
    )
    .details(details))
}

/// The finished works that ask why their result is opened again.
fn finished(comparison: &Comparison) -> Vec<&Overlap> {
    comparison
        .overlaps
        .iter()
        .filter(|held| held.asks() && held.state == WorkState::Closed.as_str())
        .collect()
}

/// Refuses while a finished result asks why it is opened again. The reason names one of those that ask.
fn require_reason(
    place: &Place,
    comparison: &Comparison,
    because: Option<&Because<'_>>,
) -> Result<(), CliError> {
    let mut finished = finished(comparison);
    let named = because.and_then(|(_, _, work)| work.as_ref());
    if finished.is_empty()
        || named.is_some_and(|named| finished.iter().any(|held| is_same(named, held)))
    {
        return Ok(());
    }
    let what = match because {
        None => "a finished result is about the same thing".to_string(),
        Some((_, given, _)) => {
            format!("a finished result is about the same thing, and `{given}` is not that one")
        }
    };
    // the current result first, then the last one
    let mut order = HashMap::new();
    for overlap in &finished {
        let held = view::overlapping(place, overlap)?.work;
        order.insert(
            overlap.work.clone(),
            (held.current, ended_at(place, overlap)?),
        );
    }
    finished.sort_by(|a, b| order[&b.work].cmp(&order[&a.work]));
    let first = &finished[0].work;
    Err(asks(
        place,
        "WORK_REOPEN_REASON_REQUIRED",
        "/because",
        &what,
        &finished,
    )?
    .expected(["after", "omitted", "wrong", "changed", "conflicts"].map(|why| format!("{why}:{first}")))
    .hint(atip::Hint::text(format!(
        "open the result. If it does not do, add `--because <why>:{first}`: `after` (something happened since), `omitted` (it left a part out), `wrong`, `changed` (a decision it stands on), `conflicts` (with another result)"
    ))))
}

fn ended_at(place: &Place, overlap: &Overlap) -> Result<Option<String>, CliError> {
    place
        .db
        .conn()
        .prepare_cached("SELECT work.ended_at FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND work.id = ?2")
        .and_then(|mut at| {
            at.query_row(params![overlap.repository, overlap.work], |row| row.get(0))
        })
        .map_err(|error| db_error(&error.into()))
}

/// Refuses while an open or a withdrawn work about the same thing has no answer.
fn require_answers(
    place: &Place,
    comparison: &Comparison,
    answers: &[Answer<'_>],
) -> Result<(), CliError> {
    let asking: Vec<&Overlap> = comparison
        .overlaps
        .iter()
        .filter(|held| held.asks() && held.state != WorkState::Closed.as_str())
        .filter(|held| {
            !answers
                .iter()
                .any(|answer| answer.work.as_ref().is_some_and(|work| is_same(work, held)))
        })
        .collect();
    let Some(first) = asking.first() else {
        return Ok(());
    };
    let unknown: Vec<&str> = answers
        .iter()
        .filter(|answer| answer.work.is_none())
        .map(|answer| answer.given)
        .collect();
    let what = if unknown.is_empty() {
        "a work about the same thing needs an answer".to_string()
    } else {
        format!(
            "a work about the same thing needs an answer, and {} names no work",
            unknown.join(", ")
        )
    };
    let id = &first.work;
    Err(asks(place, "WORK_ANSWER_REQUIRED", "/answer", &what, &asking)?
        .expected(["join", "use", "rest", "split", "separately"].map(|kind| format!("{kind}:{id}")))
        .hint(atip::Hint::text(format!(
            "add one answer for each: `--answer join:{id}`, `use` (its result), `rest` (only what it leaves), `split` (the deliverables), or `--answer separately:{id} --reason '<why>'`"
        ))))
}

fn invalid(field: &str, message: String, hint: String) -> CliError {
    at(refused("WORK_ANSWER_INVALID", message), field).hint(atip::Hint::text(hint))
}

/// Refuses an answer that names nothing that can be opened, or that does not fit what it names.
fn check_answers(
    args: &WorkOpenArgs,
    answers: &[Answer<'_>],
    because: Option<&Because<'_>>,
    comparison: &Comparison,
) -> Result<(), CliError> {
    let mut seen = BTreeSet::new();
    for answer in answers {
        let Some(work) = &answer.work else {
            return Err(invalid(
                "/answer",
                format!("`{}` names no work", answer.given),
                "`canon works search` and `canon works list` show the works there are".to_string(),
            ));
        };
        if work.state() == WorkState::Closed {
            return Err(invalid(
                "/answer",
                format!(
                    "the work {} is closed, and a finished result takes a reason and no answer",
                    work.id
                ),
                format!(
                    "write `--because <after|omitted|wrong|changed|conflicts>:{}`",
                    work.id
                ),
            ));
        }
        if !seen.insert((&work.repository, &work.id)) {
            return Err(invalid(
                "/answer",
                format!("the work {} has two answers", work.id),
                "give one answer for each work".to_string(),
            ));
        }
        if answer.kind == AnswerKind::Separately && args.reason.is_none() {
            return Err(invalid(
                "/reason",
                format!(
                    "nothing says why the work is done separately from {}",
                    work.id
                ),
                "add `--reason '<why>'`; another agent reads it later, and nothing waits for that"
                    .to_string(),
            ));
        }
    }
    if let Some((_, given, work)) = because {
        let problem = match work {
            None => format!("`{given}` names no work"),
            Some(work) if work.state() != WorkState::Closed => {
                format!(
                    "the work {} is {} and has no finished result",
                    work.id,
                    work.state().as_str()
                )
            }
            Some(work) if finished(comparison).is_empty() => {
                return Err(invalid(
                    "/because",
                    format!(
                        "the work {} is not about the same thing, and no finished one is",
                        work.id
                    ),
                    "leave out `--because`".to_string(),
                ))
            }
            Some(_) => return Ok(()),
        };
        return Err(invalid(
            "/because",
            problem,
            "name a closed work; one that is open or withdrawn takes `--answer`".to_string(),
        ));
    }
    Ok(())
}

/// A work that has rows of the list already.
struct Earlier {
    key: i64,
    id: String,
    is_open: bool,
}

/// The works a list is taken on from, those that count for a row first: the open ones the new work does the rest of, then the
/// finished ones that share something with it, the last closed first. None for a work that takes nothing on.
fn taken_on(
    place: &Place,
    comparison: &Comparison,
    because: Option<&Because<'_>>,
    answers: &[Answer<'_>],
) -> Result<Vec<Earlier>, CliError> {
    let rest: Vec<&Found> = answers
        .iter()
        .filter(|answer| answer.kind == AnswerKind::Rest)
        .filter_map(|answer| answer.work.as_ref())
        .filter(|work| work.state() == WorkState::Open && !work.hidden)
        .collect();
    let mut earlier: Vec<Earlier> = rest
        .iter()
        .map(|work| Earlier {
            key: work.key,
            id: work.id.clone(),
            is_open: true,
        })
        .collect();
    let takes = match because {
        // a result that is wrong or in conflict is done again as far as the list of the new work goes
        Some((reason, ..)) => !matches!(reason, ReopenReason::Wrong | ReopenReason::Conflicts),
        None => !rest.is_empty(),
    };
    if !takes {
        return Ok(earlier);
    }
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let mut closed = place
        .db
        .conn()
        .prepare_cached("SELECT work.key, work.ended_at FROM work JOIN repository ON repository.id = work.repository WHERE repository.name = ?1 AND work.id = ?2")
        .map_err(sql)?;
    let mut finished: Vec<(Option<String>, Earlier)> = Vec::new();
    for overlap in &comparison.overlaps {
        if overlap.state != WorkState::Closed.as_str() {
            continue;
        }
        let (key, ended_at) = closed
            .query_row(params![overlap.repository, overlap.work], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(sql)?;
        finished.push((
            ended_at,
            Earlier {
                key,
                id: overlap.work.clone(),
                is_open: false,
            },
        ));
    }
    finished.sort_by(|(a, one), (b, two)| (b, two.key).cmp(&(a, one.key)));
    earlier.extend(finished.into_iter().map(|(_, work)| work));
    Ok(earlier)
}

/// Whether a work finished a row it says `state` of.
pub(crate) fn is_row_done(state: Option<&str>) -> bool {
    matches!(state, Some("done" | "not_applicable"))
}

/// Whether a row at `now` is the one that was at `before`; `None` when either names no version.
pub(crate) fn same_version(before: Option<&str>, now: Option<&str>) -> Option<bool> {
    Some(before? == now?)
}

/// What the first of the works that have a row says of it.
struct Known {
    /// Its place among those works.
    by: usize,
    version: Option<String>,
    is_done: bool,
}

/// What is left of `list` after the works `earlier`; `None` when they have none of its rows. `named` is the work the reason
/// names.
fn rest_of(
    place: &Place,
    list: &[WorkRow],
    of_row: impl Fn(&WorkRow) -> ItemRef,
    earlier: &[Earlier],
    named: Option<&str>,
) -> Result<Option<(Vec<WorkRow>, RowsLeft)>, CliError> {
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let mut known: HashMap<ItemRef, Known> = HashMap::new();
    let mut rows = place
        .db
        .conn()
        .prepare_cached("SELECT repository, id, version, state FROM row WHERE work = ?1")
        .map_err(sql)?;
    for (by, work) in earlier.iter().enumerate() {
        let found = rows
            .query_map([work.key], |row| {
                Ok((
                    ItemRef {
                        repository: row.get(0)?,
                        item: row.get(1)?,
                    },
                    row.get(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(sql)?;
        for row in found {
            let (id, version, state) = row.map_err(sql)?;
            known.entry(id).or_insert(Known {
                by,
                version,
                is_done: is_row_done(state.as_deref()),
            });
        }
    }
    let mut counted = BTreeSet::new();
    let (mut open, mut changed, mut cannot_be_told) = (0, 0, 0);
    let mut kept = Vec::new();
    for row in list {
        let Some(known) = known.get(&of_row(row)) else {
            open += 1;
            kept.push(row.clone());
            continue;
        };
        counted.insert(known.by);
        // what an open work has on its list it does itself
        if earlier[known.by].is_open {
            continue;
        }
        if !known.is_done {
            open += 1;
            kept.push(row.clone());
            continue;
        }
        match same_version(known.version.as_deref(), row.version.as_deref()) {
            Some(true) => {}
            Some(false) => {
                changed += 1;
                kept.push(row.clone());
            }
            None => cannot_be_told += 1,
        }
    }
    let mut also: Vec<String> = counted.iter().map(|by| earlier[*by].id.clone()).collect();
    if also.is_empty() {
        return Ok(None);
    }
    let of = also.iter().position(|id| Some(id.as_str()) == named);
    let of = also.remove(of.unwrap_or(0));
    let left = RowsLeft {
        of,
        also,
        open,
        changed,
        cannot_be_told,
    };
    Ok(Some((kept, left)))
}

/// The words a work is looked for by in other repositories: those of the search, and without one those of the title.
fn words_of<'a>(searched: &'a [String], title: &'a str) -> Vec<&'a str> {
    let said: Vec<&str> = pairs(searched)
        .into_iter()
        .map(|(_, words)| words)
        .collect();
    let said = if said.is_empty() { vec![title] } else { said };
    let mut words: Vec<&str> = Vec::new();
    for word in said.into_iter().flat_map(str::split_whitespace) {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// The works in other repositories the caller may read that have all of `words`, but for those the comparison names already.
fn same_words(
    place: &Place,
    comparison: &Comparison,
    words: &[&str],
) -> Result<Option<SameWords>, CliError> {
    const SHOWN: usize = 3;
    let others: Vec<(&str, bool)> = place
        .covered
        .iter()
        .filter(|held| held.readable && held.name != place.here)
        .map(|held| (held.name.as_str(), place.may_write(&held.name)))
        .collect();
    if others.is_empty() {
        return Ok(None);
    }
    let mut found = works_with(place.db.conn(), &others, words)?;
    found.retain(|hit| {
        !comparison
            .overlaps
            .iter()
            .any(|held| held.repository == hit.repository && held.work == hit.id)
    });
    if found.is_empty() {
        return Ok(None);
    }
    let works = found
        .iter()
        .take(SHOWN)
        .map(|hit| view::line(place, &find::load(place, hit.key)?))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(SameWords {
        words: words.iter().map(ToString::to_string).collect(),
        works,
        more: found.len().checked_sub(SHOWN).filter(|more| *more > 0),
    }))
}

/// What of the call is the same in a repeat of it.
fn asked_for(args: &WorkOpenArgs, describes: Option<&str>, list: &[WorkRow]) -> serde_json::Value {
    let mut asked = serde_json::json!({
        "call": if describes.is_some() { "works describe" } else { "works open" }, "id": describes, "items": args.items, "kind": args.work_kind.map(|kind| WorkKind::from(kind).as_str()),
        "title": args.title, "list": list, "deliver": args.deliver, "closest": args.closest, "looked": args.looked,
        "words": args.searched, "able": args.able, "tried": args.tried, "gave": args.gave, "answer": args.answer,
        "reason": args.reason, "because": args.because, "directive": args.directive, "branch": args.branch,
        "private": args.private, "noClaim": args.no_claim, "work": args.work, "forRepository": args.for_repository,
    });
    if let Some(reason) = &args.off_roadmap {
        asked["offRoadmap"] = reason.as_str().into();
    }
    if !args.milestone.is_empty() {
        asked["milestone"] = serde_json::json!(args.milestone);
    }
    if let Some(estimate) = args.estimate_raw_min {
        asked["estimateRawMin"] = estimate.into();
    }
    asked
}

/// The reason of `--off-roadmap` as far as the opening keeps it: for a work that no milestone is known to have. A work that one
/// has keeps none, and the answer says so.
///
/// # Errors
/// Explicit `--milestone` bindings against unknown or unreadable roadmaps are refused with `MILESTONE_NOT_FOUND`.
/// A work on items of a repository that asks which milestone it belongs to is refused when none applies and no reason is
/// said. When not everything that could name one was read, nothing is asked.
fn kept_reason(
    place: &Place,
    args: &WorkOpenArgs,
    there: Option<&Found>,
    id: &str,
    targets: &[ItemRef],
    for_repositories: &[String],
) -> Result<Option<String>, CliError> {
    let mut roadmaps = Roadmaps::new(place);
    let default_repo =
        crate::roadmap::membership::default_roadmap_repo(&place.here, for_repositories);
    if !args.milestone.is_empty() {
        roadmaps.validate_direct(default_repo, &args.milestone)?;
    }
    let membership = roadmaps.judge_with_direct(
        &place.here,
        there.map(|there| there.key),
        id,
        targets,
        for_repositories,
        &args.milestone,
    )?;
    if args.off_roadmap.is_some() {
        if membership.milestones.is_empty() {
            return Ok(args.off_roadmap.clone());
        }
        crate::json_out::warn_at(
            "WORK_OFF_ROADMAP_UNUSED",
            Some("/offRoadmap"),
            format!(
                "`--off-roadmap` is not recorded: the work {id} is of a milestone, {}",
                membership.text(&place.here).unwrap_or_default()
            ),
        );
        return Ok(None);
    }
    if membership != Membership::default() {
        return Ok(None);
    }
    let requiring = roadmaps.requiring(targets, for_repositories);
    if requiring.is_empty() {
        return Ok(None);
    }
    let requiring = requiring.into_iter().collect::<Vec<_>>().join(", ");
    Err(at(
        refused(
            "WORK_MILESTONE_REQUIRED",
            format!("{requiring} asks which milestone a work belongs to, and none applies to this one"),
        ),
        "/items",
    )
    .hint(atip::Hint::text(
        "pass `--milestone <id>`, name an item that a milestone counts (`canon milestones list` shows the milestones), or add `--off-roadmap '<why>'`",
    )))
}

/// `came` and then `given`, each once.
fn joined(came: Option<&[String]>, given: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in came.into_iter().flatten().chain(given) {
        if !all.contains(one) {
            all.push(one.clone());
        }
    }
    all
}

/// Known parts of `directive` visible to the caller in `place.db` (from `directive` works and `directive_line` events).
fn known_directive_parts(place: &Place, directive: &str) -> Result<Vec<String>, CliError> {
    let mut parts = BTreeSet::new();
    let escaped = directive
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let like_pattern = format!("{escaped}/%");
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let mut work_parts = place
        .db
        .conn()
        .prepare_cached(
            "SELECT DISTINCT directive.number, repository.name, work.private
         FROM directive
         JOIN work ON work.key = directive.work
         JOIN repository ON repository.id = work.repository
         WHERE directive.number LIKE ?1 ESCAPE '\\'",
        )
        .map_err(sql)?;
    let rows = work_parts
        .query_map([&like_pattern], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })
        .map_err(sql)?;
    for row in rows {
        let (number, repo, is_private) = row.map_err(sql)?;
        let visible = place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.shows(is_private));
        if visible && crate::directives::wholes(&number).any(|whole| whole == directive) {
            parts.insert(number);
        }
    }
    let mut line_rows = place
        .db
        .conn()
        .prepare_cached(
            "SELECT repository.name, directive_line.body
         FROM directive_line
         JOIN repository ON repository.id = directive_line.repository",
        )
        .map_err(sql)?;
    let lines = line_rows
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql)?;
    for row in lines {
        let (repo, body) = row.map_err(sql)?;
        let readable = place
            .covered
            .iter()
            .find(|held| held.name == repo)
            .is_some_and(|held| held.readable);
        if !readable {
            continue;
        }
        if let Ok(event) = serde_json::from_str::<canon_model::DirectiveEvent>(&body) {
            let number = crate::directives::bare(&event.directive);
            if crate::directives::wholes(number).any(|whole| whole == directive) {
                parts.insert(number.to_string());
            }
        }
    }
    Ok(parts.into_iter().collect())
}

/// Validates directive targets and refuses bare whole-directive references when numbered parts already exist.
fn require_directive_parts(
    place: &Place,
    directives: &[String],
    items: &[String],
) -> Result<(), CliError> {
    let mut to_check: Vec<(&str, &str)> = directives
        .iter()
        .map(|number| ("/directive", number.as_str()))
        .collect();
    for item in items {
        if let Some(number) = item.strip_prefix(super::compare::DIRECTIVE) {
            crate::directives::check_number("/items", number)?;
            to_check.push(("/items", number));
        }
    }
    for (field, number) in to_check {
        let parts = known_directive_parts(place, number)?;
        if let Some(first) = parts.first() {
            return Err(refused(
                "INPUT_INVALID",
                format!(
                    "directive `{number}` already has numbered parts ({}); name a specific part instead of the whole directive",
                    parts.join(", ")
                ),
            )
            .reason("DIRECTIVE_PART_REQUIRED")
            .field(field)
            .expected(parts.clone())
            .hint(atip::Hint::text(format!(
                "pass a specific part such as `--directive {first}` (or `directive:{first}` for a no-repository target)"
            ))));
        }
    }
    Ok(())
}

/// Opens a work or, when `describes` names one that was brought in, says of that one what an opening says.
pub(crate) fn open(
    args: &WorkOpenArgs,
    describes: Option<&str>,
) -> Result<(WorkOpenReport, bool), CliError> {
    let (caller, session) = writer(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let list = match &args.rows {
        Some(file) => lines::rows(&repo, file)?,
        None => Vec::new(),
    };
    let asked_for = asked_for(args, describes, &list);
    let mut place = Place::enter_without_items(&repo, Some(&caller))?;
    let moment = one_moment(place.db.conn())?;
    let ids = Ids::of(&place, args.key.idempotency_key.as_deref(), &asked_for);
    let repeat = record::is_repeat(&place, &ids)?;
    let there = describes
        .map(|given| found::here(&place, "/id", given))
        .transpose()?;
    let id = match (&there, &args.work) {
        (Some(there), _) => WorkId::parse(&there.id)
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))?,
        (None, Some(id)) => WorkId::parse(id)
            .map_err(|error| refused("INPUT_INVALID", error.to_string()).field("/work"))?,
        (None, None) => ids.work()?,
    };
    let first = ids.event(0)?;
    if let (Some(there), false) = (&there, repeat) {
        describe::require_describable(&place, there, &caller)?;
        if let (Some(existing), Some(given)) = (
            there
                .work
                .opening()
                .and_then(|(_, opening)| opening.estimate_raw_min),
            args.estimate_raw_min,
        ) {
            if existing != given {
                return Err(invalid(
                    "/estimateRawMin",
                    format!(
                        "raw estimate of work {} is immutable once recorded ({existing} min)",
                        there.id
                    ),
                    "omit `--estimate-raw-min` or pass the existing estimate".to_string(),
                ));
            }
        }
    }
    let import = there.as_ref().and_then(|there| there.work.import());

    let came = import.map(|import| import.for_repositories.as_slice());
    let whose = target::whose(&place, &args.for_repository, came)?;
    let whose = whose.as_deref();
    if !repeat {
        require_directive_parts(&place, &args.directive, &args.items)?;
    }
    target::check_rows(&place, whose, &list)?;
    let targets = target::targets(&place, whose, &args.items)?;
    let kind = args.work_kind.map_or(WorkKind::Fix, WorkKind::from);
    let deliverables = assignments(kind, &args.deliver, &caller.actor)?;
    let search = if there.is_some() {
        // the work is under way, so what there was before it is not asked
        Vec::new()
    } else {
        searches(args, kind, &deliverables)?
    };
    let trial = trials(args)?;

    // a description of a brought-in work is asked for none
    let unsearched: Vec<Deliverable> = match there {
        Some(_) => Vec::new(),
        None => without_search(&deliverables, &search)
            .map(|(row, _)| row)
            .collect(),
    };

    let asked = Asked {
        targets: targets.iter().map(|named| named.item.clone()).collect(),
        list: list.iter().map(target::rows(&place, whose)).collect(),
        deliverables: deliverables
            .iter()
            .filter(|held| held.performer.is_some())
            .map(|held| held.row)
            .collect(),
    };
    let answers = answers(&place, args)?;
    let because = match args
        .because
        .as_deref()
        .and_then(|given| given.split_once(':'))
    {
        Some((reason, work)) => reopen_reason(reason)
            .map(|reason| Ok::<_, CliError>((reason, work, find::anywhere(&place, work)?)))
            .transpose()?,
        None => None,
    };
    let compared = |place: &Place| -> Result<Comparison, CliError> {
        let mut comparison = compare(place.db.conn(), &asked, &place.covered)?;
        // of a repeat, the work itself is there already
        comparison
            .overlaps
            .retain(|held| !(held.repository == place.here && held.work == id.as_str()));
        Ok(comparison)
    };
    let comparison = compared(&place)?;
    if !repeat {
        if there.is_none() && find::here(&place, id.as_str())?.is_some() {
            if let (None, Some(key)) = (&args.work, &args.key.idempotency_key) {
                return Err(record::key_conflict(key));
            }
            return Err(
                refused("INPUT_INVALID", format!("there is a work {id} already")).field("/work"),
            );
        }
        require_reason(&place, &comparison, because.as_ref())?;
        require_answers(&place, &comparison, &answers)?;
        check_answers(args, &answers, because.as_ref(), &comparison)?;
    }
    // of a repeat the first record stands: only a reason it does not hold is judged again, to say that it was not used
    let is_to_judge = !repeat
        || args.off_roadmap.is_some()
            && !find::here(&place, id.as_str())?.is_some_and(|held| {
                let opening = held.work.opening();
                opening.is_some_and(|(_, opening)| opening.off_roadmap.is_some())
            });
    let for_repos = whose.unwrap_or(&[]);
    let off_roadmap = if is_to_judge {
        kept_reason(
            &place,
            args,
            there.as_ref(),
            id.as_str(),
            &asked.targets,
            for_repos,
        )?
    } else {
        None
    };
    let earlier = if list.is_empty() {
        Vec::new()
    } else {
        taken_on(&place, &comparison, because.as_ref(), &answers)?
    };
    let named = because
        .as_ref()
        .and_then(|(_, _, work)| Some(work.as_ref()?.id.as_str()));
    let (list, rows) = match rest_of(&place, &list, target::rows(&place, whose), &earlier, named)? {
        Some((left, rows)) => (left, Some(rows)),
        None => (list, None),
    };
    if let (true, false, Some(rows)) = (list.is_empty(), repeat, &rows) {
        return Err(invalid(
            "/rows",
            format!(
                "nothing of the list is left: {} has every row, and none is known to have changed",
                rows.names()
            ),
            "give the rows that are to be done again, or a version with each row so that canon sees which changed".to_string(),
        ));
    }
    if args.private && place.private.is_none() {
        return Err(refused(
            "WORK_PRIVATE_DENIED",
            if place.served {
                "this server keeps no backup folder, so a private work would be lost with its database"
            } else {
                "no server keeps this repository, so a private work would be known in this folder alone"
            },
        )
        .field("/private")
        .hint(atip::Hint::text(
            "open the work without `--private`, or on a server whose settings name a backup folder",
        )));
    }

    let title = args
        .title
        .clone()
        .or_else(|| Some(import?.title.clone()))
        .or_else(|| {
            let first = targets.first()?;
            let title = first.title.clone();
            Some(title.unwrap_or_else(|| view::item(&first.item, &place.here)))
        })
        .unwrap_or_default();
    let hold = match &there {
        None => (!args.no_claim).then_some(1),
        Some(there) => match there
            .work
            .events
            .iter()
            .find(|event| event.event_id == first)
        {
            Some(described) => described.hold,
            None => hold::read(place.db.conn(), &place.here, &there.id)?
                .filter(|held| held.is_of(&caller))
                .map(|held| held.number),
        },
    };
    let written = |named: &Named| {
        let address = named.address.clone();
        address.unwrap_or_else(|| view::item(&named.item, &place.here))
    };
    let shown = comparison
        .overlaps
        .iter()
        .filter(|held| !held.asks())
        .map(|held| view::overlapping(&place, held))
        .collect::<Result<Vec<_>, _>>()?;
    let same_words = same_words(&place, &comparison, &words_of(&args.searched, &title))?;
    let count = |count: usize| (count > 0).then_some(count);
    let report = WorkOpenReport {
        id: id.to_string(),
        title: title.clone(),
        kind,
        hold,
        this_folder_alone: hold.is_some() && !place.served,
        rows,
        not_verified: targets
            .iter()
            .filter(|named| named.is_unverified)
            .map(written)
            .collect(),
        shown,
        same_words,
        not_compared: comparison.not_compared.clone(),
        not_compared_there: count(comparison.not_compared_there),
        closed_repositories: count(comparison.closed_repositories),
        overlap_there: comparison.overlap_there,
        private_overlap_in: comparison.private_overlaps.iter().cloned().collect(),
        estimate_raw_min: args.estimate_raw_min,
    };
    drop(moment);
    if repeat {
        place.answered()?;
        warn_unsearched(&unsearched, &report.id, report.same_words.as_ref());
        return Ok((report, false));
    }
    record::require_writable(&place, id.as_str(), args.private)?;

    let recorder = Recorder::new(&repo, &caller, session);
    let before = there.as_ref().map_or(0, |there| {
        let numbers = there.work.events.iter().map(|event| event.seq);
        numbers.max().unwrap_or(0)
    });
    let directives_of_import: Option<Vec<String>> = import.map(|import| {
        let numbers = import.directives.iter();
        numbers
            .map(|number| crate::directives::bare(number).to_string())
            .collect()
    });
    let opening = Box::new(WorkOpening {
        work_kind: kind,
        title,
        for_repositories: whose.map(<[String]>::to_vec),
        targets: targets.iter().map(written).collect(),
        list,
        deliverables,
        search,
        trial,
        directives: joined(directives_of_import.as_deref(), &args.directive),
        branches: joined(import.map(|import| &*import.branches), &args.branch),
        reopens: because.and_then(|(reason, _, work)| {
            let result = WorkId::parse(&work?.id).ok()?;
            Some(Reopening { result, reason })
        }),
        not_compared: comparison.not_compared.clone(),
        off_roadmap,
        milestones: crate::roadmap::membership::canonical_milestone_refs(
            &place.here,
            crate::roadmap::membership::default_roadmap_repo(&place.here, for_repos),
            &args.milestone,
        ),
        estimate_raw_min: args.estimate_raw_min,
    });
    let content = if there.is_some() {
        WorkContent::Describe(opening)
    } else {
        WorkContent::Open(opening)
    };
    let mut events =
        vec![recorder.event(first, id.clone(), before.saturating_add(1), hold, content)];
    for (at, answer) in answers.iter().enumerate() {
        let Some(work) = &answer.work else { continue };
        let other = WorkId::parse(&work.id)
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))?;
        events.push(
            recorder.event(
                ids.event(at + 1)?,
                id.clone(),
                before.saturating_add(u32::try_from(at + 2).unwrap_or(u32::MAX)),
                hold,
                WorkContent::Answer(WorkAnswer {
                    other,
                    answer: answer.kind,
                    reference: if work.repository == place.here {
                        work.id.clone()
                    } else {
                        format!("{}:{}", work.repository, work.id)
                    },
                    reason: args
                        .reason
                        .clone()
                        .filter(|_| answer.kind == AnswerKind::Separately || answers.len() == 1),
                }),
            ),
        );
    }
    place.settle()?;
    record::note_key(&place, &ids)?;
    note(&mut place, id.as_str(), &asked, &comparison)?;
    if let Err(error) = record::write(&place, &events, args.private.then_some(WorkState::Open)) {
        let _ = forget_opening(place.db.conn(), &place.here, id.as_str());
        return Err(error);
    }
    warn_unsearched(&unsearched, &report.id, report.same_words.as_ref());
    Ok((report, true))
}

/// Says of which rows an opening has no search record, and how an opening says it.
pub(crate) fn warn_unsearched(rows: &[Deliverable], id: &str, same_words: Option<&SameWords>) {
    let Some(first) = rows.first() else {
        return;
    };
    let row = first.as_str();
    let mut message = format!(
        "nothing says what there is already for {}; say it with `canon works searched {id}` and `--closest {row}=<place>` for the closest thing there is, or `--looked {row}=<place>` with `--words {row}='<words>'` where you found nothing",
        names(rows)
    );
    if let Some(same) = same_words {
        let works: Vec<String> = same
            .works
            .iter()
            .map(|work| match &work.repository {
                Some(repository) => format!("{repository}:{}", work.id),
                None => work.id.clone(),
            })
            .collect();
        message.push_str(". Works with the same words: ");
        message.push_str(&works.join(", "));
    }
    crate::json_out::warn_at("WORK_SEARCH_NOT_GIVEN", Some("/closest"), message);
}

/// Notes the opening for the runs that cannot see its record yet, when nothing about the same thing came in between.
fn note(place: &mut Place, id: &str, asked: &Asked, before: &Comparison) -> Result<(), CliError> {
    let Place {
        db, covered, here, ..
    } = place;
    let conflict = |message: String| {
        refused("WORK_OPEN_CONFLICT", message).hint(atip::Hint::text(
            "run the same command again in a moment: by then the other work is there to be answered",
        ))
    };
    let tx = db.write()?;
    let mut now = compare(&tx, asked, covered)?;
    now.overlaps
        .retain(|held| !(held.repository == *here && held.work == id));
    if now.overlaps != before.overlaps {
        return Err(conflict(
            "another work about the same thing was recorded while this one was compared"
                .to_string(),
        ));
    }
    if let Some(until) = note_opening(&tx, here, id, asked, Utc::now())? {
        return Err(conflict(format!(
            "another work about the same thing is being opened now; without its record it stops counting at {}",
            until.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        )));
    }
    tx.commit().map_err(|error| db_error(&error.into()))
}

pub(crate) fn say(report: &WorkOpenReport, done: &str) {
    crate::say!(
        false,
        "{done} {}  {} ({}){}",
        report.id,
        report.title,
        report.kind.as_str(),
        match report.hold {
            Some(hold) if report.this_folder_alone => format!(
                ". You hold it (number {hold}); no server keeps it, so it is known in this folder alone"
            ),
            Some(hold) => format!(". You hold it (number {hold})"),
            None if done == "opened" => ". Nobody holds it".to_string(),
            None => ". You do not hold it".to_string(),
        }
    );
    if let Some(rows) = &report.rows {
        crate::say!(
            false,
            "rows after {}: {} open, {} changed{}",
            rows.names(),
            rows.open,
            rows.changed,
            match rows.cannot_be_told {
                0 => String::new(),
                rows => format!("; {rows} finished ones have no version, so canon cannot tell whether they changed and left them out"),
            }
        );
    }
    if !report.not_verified.is_empty() {
        crate::say!(
            false,
            "nobody could look whether these are there, since this server does not have their repository: {}",
            report.not_verified.join(", ")
        );
    }
    for held in &report.shown {
        crate::say!(
            false,
            "see also {}. Shared: {}",
            view::text(&held.work),
            held.shared.join("; ")
        );
    }
    if let Some(same) = &report.same_words {
        for work in &same.works {
            crate::say!(
                false,
                "see also {}. The same words: {}",
                view::text(work),
                same.words.join(" ")
            );
        }
        if let Some(more) = same.more {
            crate::say!(
                false,
                "{more} more with these words: `canon works search` shows them"
            );
        }
    }
    for out in &report.not_compared {
        crate::say!(
            false,
            "not compared: {}{}: {}",
            out.repository,
            out.source
                .as_ref()
                .or(out.work.as_ref())
                .map_or_default(|part| format!(", {part}")),
            out.reason
        );
    }
    for repository in &report.private_overlap_in {
        crate::say!(
            false,
            "{repository} has a private work about the same thing; whoever may write there can say more"
        );
    }
    if let Some(closed) = report.closed_repositories {
        crate::say!(
            false,
            "{closed} repositories you may not read{}{}",
            if report.overlap_there {
                "; one of them has a work about the same thing"
            } else {
                ""
            },
            report
                .not_compared_there
                .map_or_default(|count| format!("; {count} part(s) of them were not compared"))
        );
    }
}

pub(crate) fn run(args: &WorkOpenArgs) -> u8 {
    match open(args, None) {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works open", &report);
            } else {
                say(&report, "opened");
            }
            0
        }
        Err(e) => e.emit("canon works open", args.json),
    }
}
