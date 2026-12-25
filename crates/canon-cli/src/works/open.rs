//! `canon works open`: comparing a new work with those there are, and recording it.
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

use super::compare::{
    compare, forget_opening, note_opening, target, Asked, Comparison, ItemRef, Overlap, Target,
};
use super::find::{self, Found};
use super::place::{db_error, writer, Place};
use super::record::{self, Ids, Recorder};
use super::report::{rows_of, RowsLeft, WorkOpenReport};
use super::{lines, view};
use crate::cli::works::{KindArg, WorkOpenArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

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
        .hint(atip::Hint::text(
            "add `--work-kind build`, `documentation`, `research` or `survey`",
        )));
    }
    Ok(())
}

/// The names of `rows` as a list in a sentence.
fn names(rows: &[Deliverable]) -> String {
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
        return Err(refused(
            "WORK_DELIVERABLE_REQUIRED",
            format!(
                "a work of the kind `{}` says of each of its rows who delivers it, and nothing is said of {}",
                kind.as_str(),
                names(&missing)
            ),
        )
        .field("/deliver")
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

/// What was looked for before, for each deliverable somebody delivers. A fix needs none, and keeps what it was given.
fn searches(
    args: &WorkOpenArgs,
    kind: WorkKind,
    assignments: &[Assignment],
) -> Result<Vec<SearchNote>, CliError> {
    let group = |given: &[String]| {
        let mut by_row: BTreeMap<Deliverable, Vec<String>> = BTreeMap::new();
        for (row, value) in pairs(given) {
            if !value.is_empty() {
                by_row.entry(row).or_default().push(value.to_string());
            }
        }
        by_row
    };
    let closest = group(&args.closest);
    let able = group(&args.able);
    let mut looked = group(&args.looked);
    let mut words = group(&args.searched);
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
            _ if kind == WorkKind::Fix => {}
            _ => missing.push(row),
        }
    }
    let Some(first) = missing.first() else {
        return Ok(notes);
    };
    let row = first.as_str();
    Err(refused(
        "WORK_SEARCH_REQUIRED",
        format!(
            "nothing says what there is already for {}: neither the closest thing, nor where and by which words nothing was found",
            names(&missing)
        ),
    )
    .field("/closest")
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
                    Err(refused(
                        "WORK_TRIAL_REQUIRED",
                        format!("`{reference}` may already do `{row}`, and nothing says what it gave when it was tried"),
                    )
                    .field("/able")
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
        return Ok(refused(code, format!("{what}: {one}")).field(field));
    }
    let details = told
        .into_iter()
        .map(|one| refused(code, one).field(field))
        .collect();
    Ok(refused(code, format!("{} times: {what}", asking.len()))
        .field(field)
        .details(details))
}

/// Refuses while a finished result asks why it is opened again.
fn require_reason(
    place: &Place,
    comparison: &Comparison,
    because: Option<&Found>,
) -> Result<(), CliError> {
    let mut finished: Vec<&Overlap> = comparison
        .overlaps
        .iter()
        .filter(|held| held.asks() && held.state == WorkState::Closed.as_str())
        .collect();
    if finished.is_empty() || because.is_some_and(|found| found.state() == WorkState::Closed) {
        return Ok(());
    }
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
        "a finished result is about the same thing",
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
    refused("WORK_ANSWER_INVALID", message)
        .field(field)
        .hint(atip::Hint::text(hint))
}

/// Refuses an answer that names nothing that can be opened, or that does not fit what it names.
fn check_answers(
    args: &WorkOpenArgs,
    answers: &[Answer<'_>],
    because: Option<&(ReopenReason, &str, Option<Found>)>,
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

/// What is left of `list` when the finished work `of` did a part of it.
fn rest_of(
    place: &Place,
    list: Vec<WorkRow>,
    of: &Found,
) -> Result<(Vec<WorkRow>, RowsLeft), CliError> {
    let mut held: HashMap<ItemRef, (Option<String>, Option<String>)> = HashMap::new();
    let mut rows = place
        .db
        .conn()
        .prepare_cached("SELECT repository, id, version, state FROM row WHERE work = ?1")
        .map_err(|error| db_error(&error.into()))?;
    let found = rows
        .query_map([of.key], |row| {
            Ok((
                ItemRef {
                    repository: row.get(0)?,
                    item: row.get(1)?,
                },
                (row.get(2)?, row.get(3)?),
            ))
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|error| db_error(&error.into()))?;
    held.extend(found);
    let is_open = of.state() == WorkState::Open;
    let mut left = RowsLeft {
        of: of.id.clone(),
        open: 0,
        changed: 0,
        cannot_be_told: 0,
    };
    let kept = list
        .into_iter()
        .filter(|row| {
            let Some((version, state)) = held.get(&ItemRef::of_row(&row.id, &place.here)) else {
                left.open += 1;
                return true;
            };
            // what an open work has on its list it does itself
            if is_open {
                return false;
            }
            if !matches!(state.as_deref(), Some("done" | "not_applicable")) {
                left.open += 1;
                return true;
            }
            match (version, &row.version) {
                (Some(before), Some(now)) if before == now => false,
                (Some(_), Some(_)) => {
                    left.changed += 1;
                    true
                }
                _ => {
                    left.cannot_be_told += 1;
                    false
                }
            }
        })
        .collect();
    Ok((kept, left))
}

/// The work a list is taken on from: the finished one it is opened again after, or the one it does the rest of.
fn taken_on<'a>(
    because: Option<&'a (ReopenReason, &str, Option<Found>)>,
    answers: &'a [Answer<'_>],
) -> Option<&'a Found> {
    match because {
        // a result that is wrong or in conflict is done again as far as the list of the new work goes
        Some((ReopenReason::After | ReopenReason::Omitted | ReopenReason::Changed, _, work)) => {
            work.as_ref()
        }
        Some(_) => None,
        None => answers
            .iter()
            .find(|answer| answer.kind == AnswerKind::Rest)
            .and_then(|answer| answer.work.as_ref()),
    }
}

fn targets(place: &Place, items: &[String]) -> Result<Vec<(ItemRef, String)>, CliError> {
    let mut targets: Vec<(ItemRef, String)> = Vec::new();
    for given in items {
        let item = ItemRef::parse(given, &place.here);
        if targets.iter().any(|(held, _)| *held == item) {
            continue;
        }
        let readable = place
            .covered
            .iter()
            .any(|held| held.name == item.repository && held.readable);
        let found = if readable {
            target(place.db.conn(), &item)?
        } else {
            Target::None
        };
        match found {
            Target::Item { title } => targets.push((item, title)),
            Target::NotRead { reason } => {
                return Err(refused(
                    "ITEM_SOURCE_INVALID",
                    format!("nobody can say whether `{given}` is there: {reason}"),
                )
                .field("/items"))
            }
            Target::None => {
                return Err(
                    refused("ITEM_NOT_FOUND", format!("there is no item `{given}`"))
                        .field("/items")
                        .hint(atip::Hint::text(
                            "`canon items list` shows the items there are; a heading becomes one with `{#name}` at its end",
                        )),
                )
            }
        }
    }
    Ok(targets)
}

/// What of the call is the same in a repeat of it.
fn asked_for(args: &WorkOpenArgs, list: &[WorkRow]) -> serde_json::Value {
    serde_json::json!({
        "call": "works open", "items": args.items, "kind": args.work_kind.map(|kind| WorkKind::from(kind).as_str()),
        "title": args.title, "list": list, "deliver": args.deliver, "closest": args.closest, "looked": args.looked,
        "words": args.searched, "able": args.able, "tried": args.tried, "gave": args.gave, "answer": args.answer,
        "reason": args.reason, "because": args.because, "directive": args.directive, "branch": args.branch,
        "private": args.private, "noClaim": args.no_claim, "work": args.work,
    })
}

fn open(args: &WorkOpenArgs) -> Result<(WorkOpenReport, bool), CliError> {
    let (caller, session) = writer(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let list = match &args.rows {
        Some(file) => lines::rows(&repo, file)?,
        None => Vec::new(),
    };
    let asked_for = asked_for(args, &list);
    let mut place = Place::enter(&repo, Some(&caller))?;
    let ids = Ids::of(&place, args.key.idempotency_key.as_deref(), &asked_for);
    let repeat = record::is_repeat(&place, &ids)?;
    let id = match &args.work {
        Some(id) => WorkId::parse(id)
            .map_err(|error| refused("INPUT_INVALID", error.to_string()).field("/work"))?,
        None => ids.work()?,
    };
    let first = ids.event(0)?;

    let targets = targets(&place, &args.items)?;
    let kind = args.work_kind.map_or(WorkKind::Fix, WorkKind::from);
    let deliverables = assignments(kind, &args.deliver, &caller.actor)?;
    let search = searches(args, kind, &deliverables)?;
    let trial = trials(args)?;

    let asked = Asked {
        targets: targets.iter().map(|(item, _)| item.clone()).collect(),
        list: list
            .iter()
            .map(|row| ItemRef::of_row(&row.id, &place.here))
            .collect(),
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
        if find::here(&place, id.as_str())?.is_some() {
            if let (None, Some(key)) = (&args.work, &args.key.idempotency_key) {
                return Err(record::key_conflict(key));
            }
            return Err(
                refused("INPUT_INVALID", format!("there is a work {id} already")).field("/work"),
            );
        }
        require_reason(
            &place,
            &comparison,
            because.as_ref().and_then(|(_, _, work)| work.as_ref()),
        )?;
        require_answers(&place, &comparison, &answers)?;
        check_answers(args, &answers, because.as_ref())?;
    }
    let (list, rows) = match taken_on(because.as_ref(), &answers) {
        Some(of) if !list.is_empty() && !view::list(of).is_empty() => {
            let (list, rows) = rest_of(&place, list, of)?;
            (list, Some(rows))
        }
        _ => (list, None),
    };
    if let (true, false, Some(rows)) = (list.is_empty(), repeat, &rows) {
        return Err(invalid(
            "/rows",
            format!("nothing of the list is left: the work {} has every row, and none is known to have changed", rows.of),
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
        .or_else(|| targets.first().map(|(_, title)| title.clone()))
        .unwrap_or_default();
    let hold = (!args.no_claim).then_some(1);
    let shown = comparison
        .overlaps
        .iter()
        .filter(|held| !held.asks())
        .map(|held| view::overlapping(&place, held))
        .collect::<Result<Vec<_>, _>>()?;
    let count = |count: usize| (count > 0).then_some(count);
    let report = WorkOpenReport {
        id: id.to_string(),
        title: title.clone(),
        kind,
        hold,
        this_folder_alone: hold.is_some() && !place.served,
        rows,
        shown,
        not_compared: comparison.not_compared.clone(),
        not_compared_there: count(comparison.not_compared_there),
        closed_repositories: count(comparison.closed_repositories),
        overlap_there: comparison.overlap_there,
    };
    if repeat {
        return Ok((report, false));
    }

    let recorder = Recorder::new(&repo, &caller, session);
    let mut events = vec![recorder.event(
        first,
        id.clone(),
        1,
        hold,
        WorkContent::Open(Box::new(WorkOpening {
            work_kind: kind,
            title,
            targets: targets
                .iter()
                .map(|(item, _)| view::item(item, &place.here))
                .collect(),
            list,
            deliverables,
            search,
            trial,
            directives: args.directive.clone(),
            branches: args.branch.clone(),
            reopens: because.and_then(|(reason, _, work)| {
                let result = WorkId::parse(&work?.id).ok()?;
                Some(Reopening { result, reason })
            }),
            not_compared: comparison.not_compared.clone(),
        })),
    )];
    for (at, answer) in answers.iter().enumerate() {
        let Some(work) = &answer.work else { continue };
        let other = WorkId::parse(&work.id)
            .map_err(|error| crate::cli_error::failed("INTERNAL", error.to_string()))?;
        events.push(
            recorder.event(
                ids.event(at + 1)?,
                id.clone(),
                u32::try_from(at + 2).unwrap_or(u32::MAX),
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
    note(&mut place, id.as_str(), &asked, &comparison)?;
    if let Err(error) = record::write(&place, &events, args.private.then_some(WorkState::Open)) {
        let _ = forget_opening(place.db.conn(), &place.here, id.as_str());
        return Err(error);
    }
    Ok((report, true))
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

fn say(report: &WorkOpenReport) {
    crate::say!(
        false,
        "opened {}  {} ({}){}",
        report.id,
        report.title,
        report.kind.as_str(),
        match report.hold {
            Some(hold) if report.this_folder_alone => format!(
                ". You hold it (number {hold}); no server keeps it, so it is known in this folder alone"
            ),
            Some(hold) => format!(". You hold it (number {hold})"),
            None => ". Nobody holds it".to_string(),
        }
    );
    if let Some(rows) = &report.rows {
        crate::say!(
            false,
            "rows after {}: {} open, {} changed{}",
            rows.of,
            rows.open,
            rows.changed,
            match rows.cannot_be_told {
                0 => String::new(),
                rows => format!("; {rows} finished ones have no version, so canon cannot tell whether they changed and left them out"),
            }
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
    match open(args) {
        Ok((report, new)) => {
            if !new {
                crate::json_out::mark_unchanged();
            }
            if args.json {
                crate::json_out::data("works open", &report);
            } else {
                say(&report);
            }
            0
        }
        Err(e) => e.emit("canon works open", args.json),
    }
}
