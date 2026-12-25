//! `canon items replace`, `defer` and `mark`: each writes one line about an item, or about a whole source.
//!
//! A repeat after a lost answer carries the same key, and the id of the line comes from the key, so the line an earlier call
//! left is found among the lines themselves.

use std::path::{Path, PathBuf};

use canon_model::{ItemContent, ItemEvent, SessionId, Sha, WorkId};
use canon_store::code_commit;
use canon_store::git::GitCall;
use chrono::Utc;
use rusqlite::params;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::Lines;
use crate::cli::items::{ItemDeferArgs, ItemMarkArgs, ItemReplaceArgs};
use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::cli_error::{failed, refused, CliError};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::works::hold::{self, Caller};
use crate::works::items::{Items, LeftOut, SCENARIOS};
use crate::works::place::{writer, Place};
use crate::works::record::{self, Ids, Recorder};
use crate::works::report::WorkLine;
use crate::works::{act, find, found, view};

/// What an `items replace`, `items defer` or `items mark` recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemLineReport {
    /// The id of the line's record.
    pub id: String,
    /// What it says: `same`, `changed_into`, `split`, `dropped`, `source_dropped`, `deferred`, `note`, `changed` or `looked`.
    pub event: String,
    /// The item it is about; absent for a whole source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The source, when it is about all of its items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The items the old one became, or those that take the place of a dropped one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    /// The works that name the item, for a line that changes what it means or where it is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub works: Vec<WorkLine>,
    /// The scenarios right below it, for the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scenarios: Vec<String>,
    /// The milestones of the roadmap that name it, for the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<String>,
}

impl Report for ItemLineReport {}

fn not_found(field: &str, why: String, hint: &str) -> CliError {
    refused("ITEM_NOT_FOUND", why)
        .field(field)
        .hint(atip::Hint::text(hint))
}

fn conflict(field: &str, why: String, hint: &str) -> CliError {
    refused("ITEM_LINE_CONFLICT", why)
        .field(field)
        .hint(atip::Hint::text(hint))
}

/// The words a printed form has where a reference belongs.
const EMPTY_PLACES: [&str; 8] = [
    "decision",
    "reference",
    "ref",
    "id",
    "number",
    "why",
    "...",
    "\u{2026}",
];

/// Refuses a `--decision` that is only the empty place of a printed form. The rest of its form is its domain.
pub(crate) fn check_decision(given: Option<&str>) -> Result<(), CliError> {
    let Some(given) = given else {
        return Ok(());
    };
    let named = given
        .strip_prefix("decision:")
        .or_else(|| given.strip_prefix("evidence:"))
        .or_else(|| given.split_once("://").map(|(_, rest)| rest))
        .unwrap_or(given);
    if !EMPTY_PLACES
        .iter()
        .any(|empty| named.eq_ignore_ascii_case(empty))
    {
        return Ok(());
    }
    Err(refused(
        "INPUT_INVALID",
        format!("`{given}` names no decision: it is the empty place of the form"),
    )
    .reason("VALIDATOR")
    .field("/decision")
    .hint(atip::Hint::text(
        "put the decision itself there: its number, its address, the commit or the evidence somebody can open",
    )))
}

/// The items a split names, which are two or more.
pub(crate) fn check_split(given: &[String]) -> Result<(), CliError> {
    let first = given.first();
    if first.is_none() || given.iter().any(|item| Some(item) != first) {
        return Ok(());
    }
    Err(refused(
        "INPUT_INVALID",
        "an item is split into two or more, and one is named",
    )
    .reason("VALIDATOR")
    .field("/split")
    .hint(atip::Hint::text(
        "write `--split <item>` once for each part; for one new item use `--same` or `--changed`",
    )))
}

/// One call that writes a line.
struct Call<'a> {
    place: Place,
    items: Items,
    left_out: Vec<LeftOut>,
    lines: Lines,
    caller: Caller,
    session: SessionId,
    key: Option<&'a str>,
    asked: Value,
}

impl<'a> Call<'a> {
    fn begin(
        repo: &RepoArgs,
        author: &AuthorArgs,
        key: &'a KeyArgs,
        asked: Value,
    ) -> Result<Call<'a>, CliError> {
        let (caller, session) = writer(author)?;
        let repo = resolve_repo_root(repo);
        let (items, left_out) = Items::read_apart(&repo)?;
        let place = Place::enter_with(&repo, &items, &left_out, &caller)?;
        Ok(Call {
            lines: Lines::read(&repo)?,
            place,
            items,
            left_out,
            caller,
            session,
            key: key.idempotency_key.as_deref(),
            asked,
        })
    }

    fn repo(&self) -> &Path {
        &self.place.repo
    }

    /// The line an earlier call with the same key left.
    fn earlier(&self) -> Result<Option<ItemEvent>, CliError> {
        if self.key.is_none() {
            return Ok(None);
        }
        let id = Ids::of(&self.place, self.key, &self.asked).item_event()?;
        let earlier = self.lines.get(id).cloned();
        if earlier.is_none() && self.place.repeat {
            return Err(failed(
                "INTERNAL",
                "an earlier call with this key was recorded, and its line is not there",
            ));
        }
        Ok(earlier)
    }

    /// Records the line `say` gives, unless an earlier call with the same key did. Gives the line, and whether it is new.
    fn record(
        &mut self,
        say: impl FnOnce(&Self) -> Result<ItemContent, CliError>,
    ) -> Result<(ItemEvent, bool), CliError> {
        if let Some(earlier) = self.earlier()? {
            self.place.answered()?;
            return Ok((earlier, false));
        }
        let content = say(self)?;
        let seq = match content.item() {
            Some(item) => self.lines.next(item),
            None => self.lines.next_of_source(content.source()),
        };
        let commit = crate::git_rev::resolve_rev(self.repo(), code_commit::head())
            .ok()
            .and_then(|commit| Sha::parse(&commit).ok());
        let recorder = Recorder::new(self.repo(), &self.caller, self.session.clone());
        let id = Ids::of(&self.place, self.key, &self.asked).item_event()?;
        let event = recorder.item_event(id, seq, commit, content);
        record::write_line(&self.place, &event)?;
        self.place.answered()?;
        Ok((event, true))
    }

    fn is_item(&self, id: &str) -> bool {
        self.items.items.iter().any(|item| item.id == id)
    }

    /// Refuses `id` when its source does not read, so that nobody can say whether it is there.
    fn require_read(&self, field: &str, id: &str) -> Result<(), CliError> {
        let source = id.split('#').next().unwrap_or_default();
        match self.left_out.iter().find(|left| left.source == source) {
            None => Ok(()),
            Some(left) => Err(refused(
                "ITEM_SOURCE_INVALID",
                format!("nobody can say whether `{id}` is there: {}", left.error),
            )
            .field(field)),
        }
    }

    /// Refuses an item that is not in the files now.
    fn require_new(&self, field: &str, id: &str) -> Result<(), CliError> {
        if self.is_item(id) {
            return Ok(());
        }
        self.require_read(field, id)?;
        Err(not_found(
            field,
            format!("there is no item `{id}`, so nothing can go there"),
            "write the new item into its file first; `canon items list` shows the items there are",
        ))
    }

    /// Refuses an item that is neither in the files nor in a line.
    fn require_known(&self, id: &str) -> Result<(), CliError> {
        if self.is_item(id) || self.lines.knows(id) {
            return Ok(());
        }
        self.require_read("/item", id)?;
        Err(not_found(
            "/item",
            format!("there is no item `{id}`, and no line speaks of one"),
            "`canon items list` shows the items there are",
        ))
    }

    /// Refuses a word that would change nothing: the item is dropped, and that comes before it.
    fn require_not_dropped(&self, id: &str) -> Result<(), CliError> {
        match self.lines.dropped(id) {
            None => Ok(()),
            Some(line) => Err(conflict(
                "/item",
                format!(
                    "`{id}` is dropped since {}, so this would change nothing",
                    line.envelope.at.date_naive()
                ),
                &format!("when it is to be built after all, say first that it came back: `canon items replace {id} --same {id}`"),
            )),
        }
    }

    /// The items as they were where this branch left the default one; none when git shows no such commit.
    fn before(&self) -> Result<Option<Items>, CliError> {
        let Some(commit) = fork(self.repo()) else {
            return Ok(None);
        };
        Items::read_apart_at(self.repo(), &commit).map(|(items, _)| Some(items))
    }

    /// The ids of the works that name an item of `names`, its own repository's first.
    fn works(&self, names: &[&str]) -> Result<Vec<WorkLine>, CliError> {
        let conn = self.place.db.conn();
        let sql = |error: rusqlite::Error| CliError::from(crate::works::db::DbError::from(error));
        let mut about = conn
            .prepare_cached("SELECT target.work FROM target JOIN work ON work.key = target.work WHERE target.repository = ?1 AND target.item = ?2 AND work.state <> 'withdrawn'")
            .map_err(sql)?;
        let mut keys: Vec<i64> = Vec::new();
        for name in names {
            let found = about
                .query_map(params![self.place.here, name], |row| row.get(0))
                .map_err(sql)?;
            for key in found {
                let key = key.map_err(sql)?;
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
        let mut works = Vec::with_capacity(keys.len());
        for key in keys {
            let work = find::load(&self.place, key)?;
            if self.place.shows(&work.repository, work.private) {
                works.push(view::line(&self.place, &work)?);
            }
        }
        works.sort_by(|a, b| (&a.repository, &a.id).cmp(&(&b.repository, &b.id)));
        Ok(works)
    }

    /// The report of `event`, with what names `item` when the line asks for a look at it.
    fn report(&self, event: &ItemEvent) -> Result<ItemLineReport, CliError> {
        let content = &event.content;
        let mut report = ItemLineReport {
            id: event.event_id.to_string(),
            event: content.name().to_string(),
            item: content.item().map(str::to_string),
            source: match content {
                ItemContent::SourceDropped { source, .. } => Some(source.clone()),
                _ => None,
            },
            to: content.leads_to().to_vec(),
            works: Vec::new(),
            scenarios: Vec::new(),
            milestones: Vec::new(),
        };
        let gone;
        let names: Vec<&str> = match content {
            ItemContent::Deferred { .. }
            | ItemContent::Note { .. }
            | ItemContent::Looked { .. } => return Ok(report),
            ItemContent::SourceDropped { source, .. } => {
                gone = self.before()?.unwrap_or_default();
                let mut names: Vec<&str> = Vec::new();
                for item in self.items.items.iter().chain(&gone.items) {
                    if item.source == *source && !names.contains(&item.id.as_str()) {
                        names.push(&item.id);
                    }
                }
                names
            }
            _ => self.lines.names(content.item().unwrap_or_default()),
        };
        report.works = self.works(&names)?;
        // the briefs may still link the sections as they were
        let before = if names.iter().all(|name| self.is_item(name)) {
            None
        } else {
            self.before()?
        };
        for items in [Some(&self.items), before.as_ref()].into_iter().flatten() {
            for scenario in items.items.iter().filter(|item| item.source == SCENARIOS) {
                let is_below = scenario.above.iter().any(|up| names.contains(&up.as_str()));
                if is_below && !report.scenarios.contains(&scenario.id) {
                    report.scenarios.push(scenario.id.clone());
                }
            }
        }
        report.milestones = milestones(self.repo(), &names);
        Ok(report)
    }
}

/// The commit where the code that is judged left the default branch; its own commit where there is no default branch.
fn fork(repo: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        let out = GitCall::new(repo).args(args).run().ok()?.stdout_trimmed();
        (!out.is_empty()).then_some(out)
    };
    let head = git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{}^{{commit}}", code_commit::head()),
    ])?;
    let base = [
        "refs/remotes/origin/HEAD",
        "refs/heads/main",
        "refs/heads/master",
    ]
    .iter()
    .find_map(|name| {
        git(&[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ])
    });
    match base {
        Some(base) => git(&["merge-base", &base, &head]),
        None => Some(head),
    }
}

/// The milestones of the roadmap whose `links.items` has one of `names`. A roadmap that does not read names none here:
/// `canon roadmap check` says what is wrong with it.
fn milestones(repo: &Path, names: &[&str]) -> Vec<String> {
    let path: PathBuf = crate::roadmap::load_roadmap_section(repo)
        .ok()
        .flatten()
        .unwrap_or_default()
        .path;
    let roadmap: Value = crate::git_rev::read_text(repo, &crate::roadmap::normalize_rel_str(&path))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let named = |milestone: &&Value| {
        let items = milestone["links"]["items"].as_array();
        items.is_some_and(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .any(|item| names.contains(&item))
        })
    };
    roadmap["milestones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(named)
        .filter_map(|milestone| milestone["id"].as_str().map(str::to_string))
        .collect()
}

/// What an `items replace` of the item `item` says.
fn went(call: &Call<'_>, args: &ItemReplaceArgs, item: &str) -> Result<ItemContent, CliError> {
    if !call.is_item(item) && !call.lines.knows(item) {
        let was_there = call
            .before()?
            .is_some_and(|before| before.items.iter().any(|held| held.id == item));
        if !was_there {
            call.require_read("/item", item)?;
            return Err(not_found(
                "/item",
                format!("there is no item `{item}`, there was none where this branch left the default one, and no line speaks of one"),
                "`canon items list` shows the items there are; write the old id as it was there",
            ));
        }
    }
    let (field, to): (&str, &[String]) = match (&args.same, &args.changed) {
        (Some(to), _) => ("/same", std::slice::from_ref(to)),
        (None, Some(to)) => ("/changed", std::slice::from_ref(to)),
        (None, None) if args.dropped => ("/by", &args.by),
        (None, None) => ("/split", &args.split),
    };
    for to in to {
        call.require_new(field, to)?;
        if to == item {
            // an item that came back, or a part that kept the id
            if args.same.is_some() || !args.split.is_empty() {
                continue;
            }
            return Err(conflict(
                field,
                format!("`{item}` cannot take its own place"),
                &format!("when it kept its id and means something else, use `canon items mark {item} --changed --decision <decision>`"),
            ));
        }
        if call.lines.leads(to, item) {
            return Err(conflict(
                field,
                format!("the lines lead from `{to}` back to `{item}`, so nobody could follow them to an end"),
                &format!("when `{to}` is there again under its old id, say that first: `canon items replace {to} --same {to}`"),
            ));
        }
    }
    let item = item.to_string();
    if let Some(to) = args.same.clone() {
        return Ok(ItemContent::Same { item, to });
    }
    if let Some(to) = args.changed.clone() {
        return Ok(ItemContent::ChangedInto { item, to });
    }
    if args.dropped {
        return Ok(ItemContent::Dropped {
            item,
            decision: args.decision.clone().unwrap_or_default(),
            by: each_once(&args.by),
        });
    }
    Ok(ItemContent::Split {
        item,
        to: each_once(&args.split),
    })
}

fn each_once(given: &[String]) -> Vec<String> {
    let mut once: Vec<String> = Vec::with_capacity(given.len());
    for item in given {
        if !once.contains(item) {
            once.push(item.clone());
        }
    }
    once
}

/// What an `items replace --source` says.
fn source_went(
    call: &Call<'_>,
    source: &str,
    args: &ItemReplaceArgs,
) -> Result<ItemContent, CliError> {
    let is_of = |items: &Items| items.sources.iter().any(|held| held.id == source);
    let is_known = is_of(&call.items)
        || call.left_out.iter().any(|left| left.source == source)
        || call.lines.knows_source(source)
        || call.before()?.is_some_and(|before| is_of(&before));
    if !is_known {
        return Err(not_found(
            "/source",
            format!("there is no source `{source}`, and there was none where this branch left the default one"),
            "`canon items list` shows the sources there are",
        ));
    }
    Ok(ItemContent::SourceDropped {
        source: source.to_string(),
        decision: args.decision.clone().unwrap_or_default(),
    })
}

fn replace(args: &ItemReplaceArgs) -> Result<(ItemLineReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "items replace", "item": args.item, "source": args.source, "same": args.same, "changed": args.changed,
        "split": args.split, "dropped": args.dropped, "decision": args.decision, "by": args.by,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    let (event, new) = call.record(|call| match (&args.item, &args.source) {
        (Some(item), _) => went(call, args, item),
        (None, source) => source_went(call, source.as_deref().unwrap_or_default(), args),
    })?;
    Ok((call.report(&event)?, new))
}

fn defer(args: &ItemDeferArgs) -> Result<(ItemLineReport, bool), CliError> {
    let until = args.until.date_naive();
    let asked = serde_json::json!({
        "call": "items defer", "item": args.item, "until": until, "reason": args.reason,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    let (event, new) = call.record(|call| {
        call.require_known(&args.item)?;
        call.require_not_dropped(&args.item)?;
        let today = Utc::now().date_naive();
        if until < today {
            return Err(refused(
                "ITEM_DATE_INVALID",
                format!("{until} is past, so `{}` would not be put off", args.item),
            )
            .field("/until")
            .hint(atip::Hint::text(format!(
                "name a day from {today} (UTC) on; the item is put off until that day is over"
            ))));
        }
        Ok(ItemContent::Deferred {
            item: args.item.clone(),
            until,
            reason: args.reason.clone(),
        })
    })?;
    Ok((call.report(&event)?, new))
}

/// The work `given` as whoever looked at `item` for it names it.
fn looked_for(call: &Call<'_>, item: &str, given: &str) -> Result<WorkId, CliError> {
    let place = &call.place;
    let work = found::readable(place, "/for", given)?;
    let names = call.lines.names(item);
    let before = call.lines.became(item);
    let mut is_about = place
        .db
        .conn()
        .prepare_cached("SELECT 1 FROM target WHERE work = ?1 AND repository = ?2 AND item = ?3")
        .map_err(crate::works::db::DbError::from)?;
    let mut is_about_it = false;
    for name in names.iter().chain(before.iter().map(|(from, _)| from)) {
        is_about_it |= is_about
            .exists(params![work.key, place.here, name])
            .map_err(crate::works::db::DbError::from)?;
    }
    if work.hidden || !is_about_it {
        return Err(refused(
            "WORK_NOT_FOUND",
            format!("no work `{given}` is about `{item}`"),
        )
        .field("/for")
        .hint(atip::Hint::text(format!(
            "`canon works list --item {item}` shows the works about it"
        ))));
    }
    let holder = hold::read(place.db.conn(), &work.repository, &work.id)?
        .filter(|held| !held.is_of(&call.caller))
        .and_then(|held| held.holder(Utc::now(), place.silent_after))
        .filter(|holder| !holder.silent);
    if let Some(holder) = holder {
        return Err(refused(
            "WORK_HOLD_CONFLICT",
            format!(
                "{} holds the work {} and looks at it",
                holder.actor, work.id
            ),
        )
        .field("/for")
        .hint(atip::Hint::text(
            "whoever works on it says that it still fits; anybody may once nobody holds it",
        )));
    }
    WorkId::parse(&work.id).map_err(|error| failed("INTERNAL", error.to_string()))
}

fn mark(args: &ItemMarkArgs) -> Result<(ItemLineReport, bool), CliError> {
    let asked = serde_json::json!({
        "call": "items mark", "item": args.item, "note": args.note, "changed": args.changed, "looked": args.looked,
        "reason": args.reason, "decision": args.decision, "for": args.for_work,
    });
    let mut call = Call::begin(&args.repo, &args.author, &args.key, asked)?;
    let (event, new) = call.record(|call| {
        call.require_known(&args.item)?;
        let item = args.item.clone();
        if args.note {
            call.require_not_dropped(&item)?;
            return Ok(ItemContent::Note {
                item,
                reason: args.reason.clone().unwrap_or_default(),
            });
        }
        if args.changed {
            return Ok(ItemContent::Changed {
                item,
                decision: args.decision.clone().unwrap_or_default(),
            });
        }
        let work = looked_for(call, &item, args.for_work.as_deref().unwrap_or_default())?;
        Ok(ItemContent::Looked { item, work })
    })?;
    Ok((call.report(&event)?, new))
}

fn say(report: &ItemLineReport) {
    let what = report
        .item
        .clone()
        .or_else(|| {
            report
                .source
                .as_ref()
                .map(|id| format!("every item of {id}"))
        })
        .unwrap_or_default();
    let to = report.to.join(", ");
    crate::say!(
        false,
        "{what}: {}",
        match report.event.as_str() {
            "same" if report.item.as_deref() == Some(to.as_str()) => "it came back".to_string(),
            "same" => format!("it is {to} now, and keeps its results"),
            "changed_into" => format!("it became {to}, with another meaning"),
            "split" => format!("it is split into {to}"),
            "dropped" if !to.is_empty() => format!("it is dropped for {to}"),
            "dropped" | "source_dropped" => "dropped".to_string(),
            "deferred" => "put off".to_string(),
            "note" => "there is nothing to build".to_string(),
            "changed" => "it means something else now".to_string(),
            _ => "looked at".to_string(),
        }
    );
    for work in &report.works {
        crate::say!(false, "  work {}", view::text(work));
    }
    for (what, ids) in [
        ("scenario", &report.scenarios),
        ("milestone", &report.milestones),
    ] {
        for id in ids {
            crate::say!(false, "  {what} {id}");
        }
    }
}

pub(crate) fn run_replace(args: &ItemReplaceArgs) -> u8 {
    act::emit("canon items replace", args.json, replace(args), say)
}

pub(crate) fn run_defer(args: &ItemDeferArgs) -> u8 {
    act::emit("canon items defer", args.json, defer(args), say)
}

pub(crate) fn run_mark(args: &ItemMarkArgs) -> u8 {
    act::emit("canon items mark", args.json, mark(args), say)
}
