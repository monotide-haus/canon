//! `canon works-import`: bringing in the works of another tool, all of them or none.
//!
//! The file has one JSON object a line. Every line is checked before anything is written, and each thing that is wrong is told
//! with its line and its field, so that whoever made the file can mend it at once. A line becomes one event
//! ([`WorkImport`]); who holds the work, its draft and its brief are read from that event and never from whoever ran this.
//!
//! The same line again adds nothing. A line that says something else than the work that is there is refused, since the work may
//! have gone on.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use canon_model::work_event::WorkImport;
use canon_model::{SessionId, WorkContent, WorkEvent, WorkId};
use chrono::DateTime;
use serde_json::{Map, Value, json};

use super::close::is_elsewhere;
use super::compare::is_repository;
use super::find;
use super::place::{Place, writer};
use super::record::{self, Ids, Recorder};
use super::report::{ImportProblem, WorksImportReport};
use crate::cli::works::WorksImportArgs;
use crate::cli_error::{CliError, CliErrorExt as _, failed, refused};
use crate::context::resolve_repo_root;

/// What the value of a field is.
#[derive(Clone, Copy)]
enum Is {
    /// Text that says something.
    Word,
    /// Text, taken as it is.
    Text,
    /// An RFC 3339 time.
    Time,
    /// A time, or a date, which is its midnight in UTC.
    Date,
    Number,
    Words,
    End,
    One(&'static [Field]),
    Many(&'static [Field]),
}

struct Field {
    name: &'static str,
    is: Is,
    is_required: bool,
}

const fn need(name: &'static str, is: Is) -> Field {
    Field {
        name,
        is,
        is_required: true,
    }
}

const fn may(name: &'static str, is: Is) -> Field {
    Field {
        name,
        is,
        is_required: false,
    }
}

const LINE: &[Field] = &[
    need("id", Is::Word),
    may("formerIds", Is::Words),
    need("title", Is::Word),
    need("openedAt", Is::Time),
    need("forRepositories", Is::Words),
    may("receiver", Is::Word),
    may(
        "holder",
        Is::One(&[
            need("actor", Is::Word),
            need("session", Is::Word),
            need("number", Is::Number),
            need("seenAt", Is::Time),
        ]),
    ),
    may("lastNumber", Is::Number),
    may(
        "released",
        Is::One(&[need("at", Is::Time), may("note", Is::Text)]),
    ),
    may("shifts", Is::Number),
    may(
        "draft",
        Is::One(&[
            need("by", Is::Word),
            need("at", Is::Time),
            need("text", Is::Text),
        ]),
    ),
    may(
        "brief",
        Is::One(&[
            need("from", Is::Word),
            may("to", Is::Word),
            need("at", Is::Time),
            need("text", Is::Text),
        ]),
    ),
    may(
        "asks",
        Is::Many(&[
            need("whom", Is::Word),
            may("reference", Is::Text),
            may("note", Is::Text),
            may("at", Is::Time),
        ]),
    ),
    may(
        "waits",
        Is::Many(&[
            need("what", Is::Word),
            may("reference", Is::Text),
            may("note", Is::Text),
            may("until", Is::Date),
        ]),
    ),
    may("directives", Is::Words),
    may("branches", Is::Words),
    may(
        "ended",
        Is::One(&[
            need("at", Is::Time),
            need("how", Is::End),
            may("reason", Is::Text),
            may("results", Is::Words),
        ]),
    ),
];

/// What is wrong with a line: the field and why.
type Wrong = Vec<(String, String)>;

/// `openedAt` as a record writes it: `opened_at`.
fn recorded_name(name: &str) -> String {
    let mut recorded = String::with_capacity(name.len() + 1);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            recorded.push('_');
        }
        recorded.push(c.to_ascii_lowercase());
    }
    recorded
}

fn inside(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_string()
    } else {
        format!("{path}.{name}")
    }
}

/// The members of `object` as a record writes them, with what is wrong added to `wrong`.
fn members(
    object: &Map<String, Value>,
    fields: &'static [Field],
    path: &str,
    wrong: &mut Wrong,
) -> Map<String, Value> {
    for name in object.keys() {
        if !fields.iter().any(|field| field.name == name) {
            let why = match name.as_str() {
                "private" => "a private work is not brought in",
                _ => "canon does not know this field",
            };
            wrong.push((inside(path, name), why.to_string()));
        }
    }
    let mut recorded = Map::new();
    for field in fields {
        let path = inside(path, field.name);
        match object.get(field.name) {
            None if field.is_required => wrong.push((path, "it is missing".to_string())),
            None => {}
            Some(value) => {
                recorded.insert(
                    recorded_name(field.name),
                    read(value, field.is, &path, wrong),
                );
            }
        }
    }
    recorded
}

/// `value` as a record writes it, with what is wrong added to `wrong`.
fn read(value: &Value, is: Is, path: &str, wrong: &mut Wrong) -> Value {
    let expected = match (is, value) {
        (Is::Word, Value::String(text)) if !text.trim().is_empty() => return value.clone(),
        (Is::Text, Value::String(_)) => return value.clone(),
        (Is::Time, Value::String(text)) if DateTime::parse_from_rfc3339(text).is_ok() => {
            return value.clone();
        }
        (Is::Date, Value::String(text)) => match canon_model::timestamp::parse(text) {
            Ok(at) => return json!(at),
            Err(_) => "it is no RFC 3339 time and no date",
        },
        (Is::Number, Value::Number(number))
            if number
                .as_u64()
                .is_some_and(|number| u32::try_from(number).is_ok()) =>
        {
            return value.clone();
        }
        (Is::End, Value::String(how)) if matches!(how.as_str(), "closed" | "withdrawn") => {
            return value.clone();
        }
        (Is::Words, Value::Array(words)) => {
            for (at, word) in words.iter().enumerate() {
                read(word, Is::Word, &format!("{path}.{at}"), wrong);
            }
            return value.clone();
        }
        (Is::One(fields), Value::Object(object)) => {
            return Value::Object(members(object, fields, path, wrong));
        }
        (Is::Many(fields), Value::Array(all)) => {
            let mut read = Vec::with_capacity(all.len());
            for (at, one) in all.iter().enumerate() {
                let path = format!("{path}.{at}");
                match one {
                    Value::Object(object) => {
                        read.push(Value::Object(members(object, fields, &path, wrong)));
                    }
                    _ => wrong.push((path, "it is no object".to_string())),
                }
            }
            return Value::Array(read);
        }
        (Is::Word, _) => "it is no text, or an empty one",
        (Is::Text, _) => "it is no text",
        (Is::Time, _) => "it is no RFC 3339 time",
        (Is::Date, _) => "it is no RFC 3339 time and no date",
        (Is::Number, _) => "it is no whole number from 0",
        (Is::End, _) => "it is neither `closed` nor `withdrawn`",
        (Is::Words | Is::Many(_), _) => "it is no list",
        (Is::One(_), _) => "it is no object",
    };
    wrong.push((path.to_string(), expected.to_string()));
    Value::Null
}

fn is_one_word(text: &str) -> bool {
    !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// What a line says that its shape does not show to be wrong.
fn check(import: &WorkImport, wrong: &mut Wrong) {
    let mut say = |field: String, why: &str| wrong.push((field, why.to_string()));
    if crate::scaffold::one_line("title", &import.title).is_err() {
        say("title".into(), "it is one line, and holds a line break");
    }
    for (at, id) in import.former_ids.iter().enumerate() {
        if WorkId::parse(id).is_err() {
            say(format!("formerIds.{at}"), "it is no id of a work");
        }
    }
    for (at, name) in import.for_repositories.iter().enumerate() {
        if !is_repository(name) {
            say(format!("forRepositories.{at}"), "it is no `<owner>/<name>`");
        }
    }
    for (at, number) in import.directives.iter().enumerate() {
        if !is_one_word(number) || number.chars().count() > 64 {
            say(
                format!("directives.{at}"),
                "it is the number of a directive, one word, and never what somebody said",
            );
        } else if crate::directives::bare(number) != number {
            say(
                format!("directives.{at}"),
                "it is the number of a directive alone, without `directive:` before it",
            );
        }
    }
    for (at, branch) in import.branches.iter().enumerate() {
        let is_branch = branch
            .split_once(':')
            .is_some_and(|(repository, name)| is_repository(repository) && !name.is_empty());
        if !is_branch || !is_one_word(branch) {
            say(
                format!("branches.{at}"),
                "it is no `<owner>/<name>:<branch>`",
            );
        }
    }
    match (&import.holder, import.last_number) {
        (None, None) => say(
            "lastNumber".into(),
            "it is missing, and nobody holds the work: the next hold could not get a higher number",
        ),
        (Some(holder), Some(last)) if last != holder.number => say(
            "lastNumber".into(),
            "it is another number than the one of the holder",
        ),
        _ => {}
    }
    if let Some(holder) = &import.holder {
        if !crate::relay::is_token(&holder.actor) {
            say("holder.actor".into(), "it is no single word");
        }
        if SessionId::parse(&holder.session).is_err() {
            say("holder.session".into(), "it is no id of a session");
        }
        if holder.number == 0 {
            say("holder.number".into(), "the number of a hold is 1 or more");
        }
        if import.ended.is_some() {
            say("ended".into(), "somebody holds the work, so it is not over");
        }
        if import.released.is_some() {
            say(
                "released".into(),
                "somebody holds the work, so it was not let go of",
            );
        }
    }
    for (at, result) in import
        .ended
        .iter()
        .flat_map(|ended| &ended.results)
        .enumerate()
    {
        let is_commit =
            (7..=64).contains(&result.len()) && result.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_commit && !is_elsewhere(result) {
            say(
                format!("ended.results.{at}"),
                "it is no `<owner>/<name>#<number>`, no commit and no address",
            );
        }
    }
}

/// A line that reads.
struct Line {
    number: usize,
    id: WorkId,
    import: WorkImport,
}

/// Gives each question and each wait the id a `settle` names. It comes from the id of the work, so the same line gives the same.
fn name_stops(ids: &Ids<'_>, recorded: &mut Map<String, Value>) -> Result<(), CliError> {
    let mut at = 0;
    for list in ["asks", "waits"] {
        for stop in recorded
            .get_mut(list)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            at += 1;
            stop["id"] = json!(ids.event(at)?);
        }
    }
    Ok(())
}

fn ids_of<'a>(place: &Place, id: &'a str) -> Ids<'a> {
    Ids::of(place, Some(id), &json!({ "call": "works-import" }))
}

/// The line, or what is wrong with it.
fn line(
    place: &Place,
    number: usize,
    text: &[u8],
) -> Result<Result<Line, Vec<ImportProblem>>, CliError> {
    let whole = |reason: String| {
        vec![ImportProblem {
            line: number,
            id: None,
            field: None,
            reason,
        }]
    };
    let object = match serde_json::from_slice(text) {
        Ok(Value::Object(object)) => object,
        Ok(_) => return Ok(Err(whole("it is no JSON object".to_string()))),
        Err(error) => return Ok(Err(whole(format!("it is no JSON: {error}")))),
    };
    let id = object.get("id").and_then(Value::as_str).map(str::to_string);
    let mut wrong = Vec::new();
    let mut recorded = members(&object, LINE, "", &mut wrong);
    recorded.remove("id");
    let work = id.as_deref().and_then(|id| WorkId::parse(id).ok());
    if work.is_none() && !wrong.iter().any(|(field, _)| field == "id") {
        wrong.push((
            "id".into(),
            "it is no id of a work: 1 to 128 letters, digits and `._~:@-`".into(),
        ));
    }
    if let (Some(work), true) = (work, wrong.is_empty()) {
        name_stops(&ids_of(place, work.as_str()), &mut recorded)?;
        let import: WorkImport = serde_json::from_value(Value::Object(recorded))
            .map_err(|error| failed("INTERNAL", error.to_string()))?;
        check(&import, &mut wrong);
        if wrong.is_empty() {
            return Ok(Ok(Line {
                number,
                id: work,
                import,
            }));
        }
    }
    Ok(Err(wrong
        .into_iter()
        .map(|(field, reason)| ImportProblem {
            line: number,
            id: id.clone(),
            field: Some(field),
            reason,
        })
        .collect()))
}

/// The fields in which two imports differ, as the file names them: `holder.number`, and of a list its name alone.
fn differing(there: &WorkImport, now: &WorkImport) -> Result<Vec<String>, CliError> {
    let members = |import: &WorkImport| {
        serde_json::to_value(import).map_err(|error| failed("INTERNAL", error.to_string()))
    };
    let mut names = Vec::new();
    differing_in(LINE, &members(there)?, &members(now)?, "", &mut names);
    Ok(names)
}

fn differing_in(
    fields: &'static [Field],
    there: &Value,
    now: &Value,
    path: &str,
    names: &mut Vec<String>,
) {
    for field in fields {
        let recorded = recorded_name(field.name);
        let path = inside(path, field.name);
        match (field.is, there.get(&recorded), now.get(&recorded)) {
            (_, there, now) if there == now => {}
            (Is::One(fields), Some(there), Some(now)) => {
                differing_in(fields, there, now, &path, names);
            }
            _ => names.push(path),
        }
    }
}

/// What becomes of a line beside the works there are.
enum Beside {
    New,
    Same,
    Wrong(Wrong),
}

fn beside(place: &Place, line: &Line) -> Result<Beside, CliError> {
    let id = line.id.as_str();
    let mut wrong = Vec::new();
    let mut is_there = false;
    for work in find::known_as(place, id)? {
        if work.id != id {
            wrong.push((
                "id".to_string(),
                format!("the work {} had this id before", work.id),
            ));
            continue;
        }
        is_there = true;
        match work.work.import() {
            Some(there) => {
                for field in differing(there, &line.import)? {
                    wrong.push((
                        field,
                        "the work is here already, and this says something else".to_string(),
                    ));
                }
            }
            None => wrong.push((
                "id".to_string(),
                "a work with this id was opened here".to_string(),
            )),
        }
    }
    for (at, former) in line.import.former_ids.iter().enumerate() {
        for work in find::known_as(place, former)? {
            if work.id != id {
                wrong.push((
                    format!("formerIds.{at}"),
                    format!("the work {} is known by this id", work.id),
                ));
            }
        }
    }
    Ok(if !wrong.is_empty() {
        Beside::Wrong(wrong)
    } else if is_there {
        Beside::Same
    } else {
        Beside::New
    })
}

/// The lines of the file that read, and what is wrong with the others and between them.
fn lines(place: &Place, bytes: &[u8]) -> Result<(Vec<Line>, usize, Vec<ImportProblem>), CliError> {
    let mut read = Vec::new();
    let mut problems = Vec::new();
    let mut count = 0;
    let mut given: HashMap<String, usize> = HashMap::new();
    for (at, text) in bytes.split(|byte| *byte == b'\n').enumerate() {
        if text.trim_ascii().is_empty() {
            continue;
        }
        count += 1;
        let line = match line(place, at + 1, text)? {
            Ok(line) => line,
            Err(wrong) => {
                problems.extend(wrong);
                continue;
            }
        };
        let former = line.import.former_ids.iter().enumerate();
        let ids = std::iter::once(("id".to_string(), line.id.to_string()))
            .chain(former.map(|(at, id)| (format!("formerIds.{at}"), id.clone())));
        for (field, id) in ids {
            if let Some(before) = given.insert(id, line.number) {
                problems.push(ImportProblem {
                    line: line.number,
                    id: Some(line.id.to_string()),
                    field: Some(field),
                    reason: format!("line {before} gives this id too"),
                });
            }
        }
        read.push(line);
    }
    Ok((read, count, problems))
}

fn bytes_of(file: &Path) -> Result<Vec<u8>, CliError> {
    let invalid = |why: String| {
        refused("WORK_FILE_INVALID", format!("`{}`: {why}", file.display())).field("/file")
    };
    let bytes = std::fs::read(file).map_err(|error| invalid(error.to_string()))?;
    if bytes.trim_ascii().is_empty() {
        return Err(invalid("it is empty".to_string()));
    }
    Ok(bytes)
}

fn import(args: &WorksImportArgs) -> Result<WorksImportReport, CliError> {
    let (caller, session) = writer(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let bytes = bytes_of(&args.file)?;
    let mut place = Place::enter(&repo, None)?;
    let (lines, works, mut problems) = lines(&place, &bytes)?;
    let count = |has: fn(&WorkImport) -> usize| lines.iter().map(|line| has(&line.import)).sum();
    let mut report = WorksImportReport {
        works,
        open: count(|import| usize::from(import.ended.is_none())),
        held: count(|import| usize::from(import.holder.is_some())),
        drafts: count(|import| usize::from(import.draft.is_some())),
        asks: count(|import| import.asks.len()),
        waits: count(|import| import.waits.len()),
        added: 0,
        same: 0,
        sha256: crate::brief_approve::sha256_hex(&bytes),
        problems: Vec::new(),
    };
    let mut new: BTreeMap<WorkId, WorkImport> = BTreeMap::new();
    for line in lines {
        match beside(&place, &line)? {
            Beside::New => {
                new.insert(line.id, line.import);
            }
            Beside::Same => report.same += 1,
            Beside::Wrong(wrong) => {
                problems.extend(wrong.into_iter().map(|(field, reason)| ImportProblem {
                    line: line.number,
                    id: Some(line.id.to_string()),
                    field: Some(field),
                    reason,
                }));
            }
        }
    }
    if !problems.is_empty() {
        problems.sort_by_key(|problem| problem.line);
        report.problems = problems;
        return Ok(report);
    }
    let Some(first) = new.keys().next() else {
        return Ok(report);
    };
    record::require_writable(&place, first.as_str(), false)?;
    report.added = new.len();
    if args.dry_run.dry_run {
        return Ok(report);
    }
    let recorder = Recorder::new(&repo, &caller, session);
    let events = new
        .into_iter()
        .map(|(work, import)| {
            let id = ids_of(&place, work.as_str()).event(0)?;
            let content = WorkContent::Import(Box::new(import));
            Ok(recorder.event(id, work, 1, None, content))
        })
        .collect::<Result<Vec<WorkEvent>, CliError>>()?;
    place.settle()?;
    record::write(&place, &events, None)?;
    Ok(report)
}

fn say(report: &WorksImportReport, is_preview: bool) {
    const SHOWN: usize = 50;
    for problem in report.problems.iter().take(SHOWN) {
        crate::say!(
            false,
            "line {}{}{}: {}",
            problem.line,
            problem.id.as_ref().map_or_default(|id| format!(", {id}")),
            problem
                .field
                .as_ref()
                .map_or_default(|field| format!(", {field}")),
            problem.reason
        );
    }
    if let Some(more @ 1..) = report.problems.len().checked_sub(SHOWN) {
        crate::say!(false, "and {more} more (all with --json)");
    }
    crate::say!(
        false,
        "{} works: {} open, {} held, {} drafts, {} questions, {} waits. sha256 {}",
        report.works,
        report.open,
        report.held,
        report.drafts,
        report.asks,
        report.waits,
        report.sha256
    );
    if report.problems.is_empty() {
        crate::say!(
            false,
            "{} {}, {} are there already and say the same",
            report.added,
            if is_preview {
                "would be added"
            } else {
                "added"
            },
            report.same
        );
    }
}

pub(crate) fn run(args: &WorksImportArgs) -> u8 {
    let report = match import(args) {
        Ok(report) => report,
        Err(error) => return error.emit("canon works-import", args.json),
    };
    if !args.json {
        say(&report, args.dry_run.dry_run);
    }
    if !report.problems.is_empty() {
        let mut lines: Vec<usize> = report.problems.iter().map(|problem| problem.line).collect();
        lines.dedup();
        let error = failed(
            "WORKS_IMPORT_FAILED",
            format!(
                "{} of the {} works cannot be brought in, and nothing was recorded",
                lines.len(),
                report.works
            ),
        )
        .hint(atip::Hint::text(
            "`data.problems` names the line, the field and the reason; mend them where the file is made, then run this again",
        ));
        return error.emit_with_data("canon works-import", args.json, &report);
    }
    if report.added == 0 {
        crate::json_out::mark_unchanged();
    }
    if args.json {
        crate::json_out::data("works-import", &report);
    }
    0
}
