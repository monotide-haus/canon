//! What `canon items replace`, `defer` and `mark` share: each writes one line about an item, or about a whole source.
//!
//! A repeat after a lost answer carries the same key, and the id of the line comes from the key, so the line an earlier call
//! left is found among the lines themselves.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_model::{ItemContent, ItemEvent, SessionId, Sha};
use canon_store::code_commit;
use canon_store::git::GitCall;
use rusqlite::params;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::{Fate, Lines, scenarios};
use crate::cli::works::KeyArgs;
use crate::cli::{AuthorArgs, RepoArgs};
use crate::cli_error::{CliError, failed, refused};
use crate::context::resolve_repo_root;
use crate::json_out::Report;
use crate::works::db::one_moment;
use crate::works::hold::Caller;
use crate::works::items::{Items, LeftOut, SCENARIOS};
use crate::works::place::{Place, writer};
use crate::works::record::{self, Ids, Recorder};
use crate::works::report::WorkLine;
use crate::works::{find, view};

/// What an `items replace`, `items defer` or `items mark` recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ItemLineReport {
    /// The id of the line's record; absent with `--dry-run`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Whether nothing was written because of `--dry-run`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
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

pub(crate) fn not_found(field: &str, why: String, hint: &str) -> CliError {
    refused("ITEM_NOT_FOUND", why)
        .field(field)
        .hint(atip::Hint::text(hint))
}

pub(crate) fn conflict(field: &str, why: String, hint: &str) -> CliError {
    refused("ITEM_LINE_CONFLICT", why)
        .field(field)
        .hint(atip::Hint::text(hint))
}

/// The words a printed form has where a reference belongs.
pub(crate) const EMPTY_PLACES: [&str; 8] = [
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
        "`--decision` names no decision: it is the empty place of the form",
    )
    .reason("VALIDATOR")
    .field("/decision")
    .hint(atip::Hint::text(
        "put the decision itself there: its number, its address, the commit or the evidence somebody can open",
    )))
}

/// One call that writes a line.
pub(crate) struct Call<'a> {
    pub(crate) place: Place,
    pub(crate) items: Items,
    pub(crate) left_out: Vec<LeftOut>,
    pub(crate) lines: Lines,
    pub(crate) caller: Caller,
    session: SessionId,
    key: Option<&'a str>,
    asked: Value,
    /// Whether the call only says what it would write (`--dry-run`): it is refused as the call that writes is.
    pub(crate) dry_run: bool,
    /// The commit that is judged, set once a line may be written: both are found out once for all the lines of a call.
    ready: OnceCell<Option<Sha>>,
    /// The commit where the range of `--diff` begins.
    base: Option<String>,
    /// [`Self::before`], read at most once.
    before: OnceCell<Option<Items>>,
}

impl<'a> Call<'a> {
    pub(crate) fn begin(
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
            lines: Lines::read(&repo)?.marked(&items),
            place,
            items,
            left_out,
            caller,
            session,
            key: key.idempotency_key.as_deref(),
            asked,
            dry_run: false,
            ready: OnceCell::new(),
            base: None,
            before: OnceCell::new(),
        })
    }

    /// Takes the items there were where `range` begins for those there were before.
    ///
    /// # Errors
    /// `GATE_DIFF_INVALID` for a range git cannot resolve.
    pub(crate) fn compare_with(&mut self, range: &str) -> Result<(), CliError> {
        self.base = Some(crate::gate_diff::start(self.repo(), range)?);
        Ok(())
    }

    /// Where the items there were before are read, for a message.
    pub(crate) fn before_is(&self) -> &'static str {
        if self.base.is_some() {
            "where the range begins"
        } else {
            "where this branch left the default one"
        }
    }

    fn repo(&self) -> &Path {
        &self.place.repo
    }

    /// Where the ids of what this call records come from.
    pub(crate) fn ids(&self) -> Ids<'_> {
        Ids::of(&self.place, self.key, &self.asked)
    }

    /// Whether a repeat of this call can be told from another one: it carries a key.
    pub(crate) fn is_repeatable(&self) -> bool {
        self.key.is_some()
    }

    /// The commit that is judged; none in a repository without one.
    pub(crate) fn commit(&self) -> Option<Sha> {
        crate::git_rev::resolve_rev(self.repo(), code_commit::head())
            .ok()
            .and_then(|commit| Sha::parse(&commit).ok())
    }

    pub(crate) fn recorder(&self) -> Recorder {
        Recorder::new(self.repo(), &self.caller, self.session.clone())
    }

    /// Of a call that writes a line for each of several items: the one that comes next is about `item`, so that the id its
    /// key gives it is its own.
    pub(crate) fn about(&mut self, item: &str) {
        self.asked["item"] = item.into();
    }

    /// The line an earlier call with the same key left, when its line is among the lines.
    pub(crate) fn kept(&self) -> Result<Option<ItemEvent>, CliError> {
        if self.key.is_none() {
            return Ok(None);
        }
        let id = self.ids().item_event()?;
        Ok(self.lines.get(id).cloned())
    }

    /// The line an earlier call with the same key left.
    fn earlier(&self) -> Result<Option<ItemEvent>, CliError> {
        let earlier = self.kept()?;
        if earlier.is_none() && self.key.is_some() && self.place.repeat {
            return Err(failed(
                "INTERNAL",
                "an earlier call with this key was recorded, and its line is not there",
            ));
        }
        Ok(earlier)
    }

    /// Records the line `say` gives, unless an earlier call with the same key did. Gives the line, and whether it is new.
    /// A dry run records nothing and looks at no key.
    pub(crate) fn record(
        &mut self,
        say: impl FnOnce(&Self) -> Result<ItemContent, CliError>,
    ) -> Result<(ItemEvent, bool), CliError> {
        if let Some(earlier) = (!self.dry_run)
            .then(|| self.earlier())
            .transpose()?
            .flatten()
        {
            self.place.answered()?;
            return Ok((earlier, false));
        }
        let content = say(self)?;
        let seq = match content.item() {
            Some(item) => self.lines.next(item),
            None => self.lines.next_of_source(content.source()),
        };
        let commit = if let Some(commit) = self.ready.get() {
            commit.clone()
        } else {
            record::check_line(&self.place)?;
            self.ready.get_or_init(|| self.commit()).clone()
        };
        let id = self.ids().item_event()?;
        let event = self.recorder().item_event(id, seq, commit, content);
        if !self.dry_run {
            record::write_line(&self.place, &event)?;
            self.place.answered()?;
        }
        Ok((event, !self.dry_run))
    }

    pub(crate) fn is_item(&self, id: &str) -> bool {
        self.items.items.iter().any(|item| item.id == id)
    }

    /// Refuses `id` when its source does not read, so that nobody can say whether it is there.
    pub(crate) fn require_read(&self, field: &str, id: &str) -> Result<(), CliError> {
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
    pub(crate) fn require_new(&self, field: &str, id: &str) -> Result<(), CliError> {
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
    fn require_known(&self, field: &str, id: &str) -> Result<(), CliError> {
        if self.is_item(id) || self.lines.knows(id) {
            return Ok(());
        }
        self.require_read(field, id)?;
        Err(not_found(
            field,
            format!("there is no item `{id}`, and no line speaks of one"),
            "`canon items list` shows the items there are",
        ))
    }

    /// Refuses a word about an id that is not there under this id any more: it would be lost beside what is said of the item it
    /// became. A part of a split that kept the id is there.
    pub(crate) fn require_here(&self, field: &str, id: &str) -> Result<(), CliError> {
        let listed = |ids: &[String]| {
            let ids: Vec<String> = ids.iter().map(|id| format!("`{id}`")).collect();
            ids.join(", ")
        };
        let (why, instead) = match self.lines.fate(id) {
            Fate::Here => return self.require_known(field, id),
            Fate::Split(parts) if parts.iter().any(|part| part == id) => return Ok(()),
            Fate::Same(to) | Fate::Became(to) => (
                format!("`{id}` is `{to}` now"),
                format!("say it of `{to}`; "),
            ),
            Fate::Split(parts) => (
                format!("`{id}` is split into {}", listed(&parts)),
                "say it of the part it is about; ".to_string(),
            ),
            Fate::Dropped { by } if by.is_empty() => (format!("`{id}` is dropped"), String::new()),
            Fate::Dropped { by } => (
                format!("`{id}` is dropped for {}", listed(&by)),
                "say it of what takes its place; ".to_string(),
            ),
            Fate::Unknown => (
                format!(
                    "the lines about `{id}` lead back to where they began, so nobody can say which item it is now"
                ),
                String::new(),
            ),
        };
        Err(conflict(
            field,
            format!("{why}, so this would change nothing"),
            &format!(
                "{instead}when `{id}` itself is there again, say that first: `canon items replace {id} --same {id}`"
            ),
        ))
    }

    /// The items as they were where the range of `--diff` begins, or else where this branch left the default one; none when git
    /// shows no such commit.
    pub(crate) fn before(&self) -> Result<Option<&Items>, CliError> {
        if let Some(before) = self.before.get() {
            return Ok(before.as_ref());
        }
        let before = match self.base.clone().or_else(|| fork(self.repo())) {
            Some(commit) => Some(Items::read_apart_at(self.repo(), &commit)?.0),
            None => None,
        };
        Ok(self.before.get_or_init(|| before).as_ref())
    }

    /// The ids of the works that name an item of `names`, its own repository's first.
    fn works(&self, names: &[&str]) -> Result<Vec<WorkLine>, CliError> {
        let conn = self.place.db.conn();
        let _moment = one_moment(conn)?;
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
    pub(crate) fn report(&self, event: &ItemEvent) -> Result<ItemLineReport, CliError> {
        let content = &event.content;
        let mut report = ItemLineReport {
            id: (!self.dry_run).then(|| event.event_id.to_string()),
            dry_run: self.dry_run,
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
        let names: Vec<&str> = match content {
            ItemContent::Deferred { .. }
            | ItemContent::Note { .. }
            | ItemContent::Looked { .. } => return Ok(report),
            ItemContent::SourceDropped { source, .. } => {
                let before = self.before()?.into_iter().flat_map(|before| &before.items);
                before
                    .filter(|item| item.source == *source && !self.is_item(&item.id))
                    .map(|item| item.id.as_str())
                    .collect()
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
        let mut below = scenarios::below(&self.items, &self.lines);
        let now = names.iter().filter_map(|name| below.remove(*name));
        let mut scenarios: BTreeSet<String> = now.flatten().collect();
        let then = before.into_iter().flat_map(|before| &before.items);
        for scenario in then.filter(|item| item.source == SCENARIOS) {
            if scenario.above.iter().any(|up| names.contains(&up.as_str())) {
                scenarios.insert(scenario.id.clone());
            }
        }
        report.scenarios = scenarios.into_iter().collect();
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
    let path: PathBuf = crate::roadmap::load_effective_roadmap_section(repo)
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

pub(crate) fn say(report: &ItemLineReport) {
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
    let what = if report.dry_run {
        format!("{what} (dry run, nothing written)")
    } else {
        what
    };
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
