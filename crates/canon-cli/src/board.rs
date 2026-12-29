//! `canon board`: single-answer product board reading from one repository snapshot (`canon-0-75-board` F1 & F2).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use canon_gate::spec_coverage::{change_subjects, latest_subjects, subject_change_ids};
use canon_gate::{GateContext, GateCtx};
use canon_model::work_event::{Deliverable, WorkState};
use canon_model::{paths, ChangeDecision, ChangeId, SubjectStatus};
use canon_policy::SchemaRegistry;
use canon_store::git::GitCall;
use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::cli::top::BoardArgs;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::directives::list::DirectiveLine;
use crate::directives::DirectiveState;
use crate::items::{Fate, Lines, States};
use crate::reports::Report;
use crate::roadmap::count::{
    counted_items, judge, ChangeSeen, Counted, Judgement, Known, MilestoneState, Tree, Unread,
    WorkSeen,
};
use crate::roadmap::status_check::read_status_extras;
use crate::roadmap::{
    contained_text, load_roadmap_section, milestones, RoadmapHealth, StatusHealth,
    DEFAULT_CANON_ROADMAP_PATH,
};
use crate::status::{StatusReport, SubjectSummary};
use crate::works::compare::{ItemRef, DIRECTIVE};
use crate::works::db::one_moment;
use crate::works::items::{is_issue, Items};
use crate::works::list::{all_for_board, overdue, BoardWorkRow};
use crate::works::place::{self, db_error, Place};
use crate::works::report::{AlreadyDone, Holder, Wait};
use crate::works::{find, notices, view};

/// Maximum number of recent timeline entries included in a board snapshot.
const TIMELINE_LIMIT: usize = 50;

/// Overall health of the product board snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardHealth {
    Ok,
    Degraded,
    Blocked,
}

impl BoardHealth {
    const fn as_str(self) -> &'static str {
        match self {
            BoardHealth::Ok => "ok",
            BoardHealth::Degraded => "degraded",
            BoardHealth::Blocked => "blocked",
        }
    }
}

/// Counts of work integrity alert flags across the board.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardAlertSummary {
    pub total: usize,
    pub unverified_link: usize,
    pub unknown_activity: usize,
    pub empty_evidence_close: usize,
    pub directive_backref_missing: usize,
}

/// Rollup counts across works, milestones, subjects, directives, blockers, and alerts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSummary {
    pub works_total: usize,
    pub works_open: usize,
    pub works_blocked: usize,
    pub works_closed: usize,
    pub milestones_total: usize,
    pub milestones_done: usize,
    pub milestones_late: usize,
    pub subjects_total: usize,
    pub subjects_blocked: usize,
    pub directives_total: usize,
    pub directives_open: usize,
    pub blockers_total: usize,
    pub unlinked_works: usize,
    pub open_asks: usize,
    pub overdue_waits: usize,
    pub alerts: BoardAlertSummary,
}

/// One unsettled question (`ask`) standing on an open work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardOpenAsk {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub question: String,
    pub blocking: bool,
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub where_ref: Option<String>,
}

/// Reference to a milestone a work belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneRef {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub id: String,
}

/// One work row on the board, with waits, memberships, quiet bucket, and integrity alert flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardWork {
    pub id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Absent for a private work the caller may not read, or an undescribed import without a title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    #[serde(rename = "for", default, skip_serializing_if = "Vec::is_empty")]
    pub for_repos: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Holder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_asks: Vec<BoardOpenAsk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<BoardMilestoneRef>,
    /// Quiet bucket computed from `movedAt` relative to `asOf`: `lt1h`, `lt1d`, `older`, or `unknown`.
    pub quiet: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overdue: Vec<Wait>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    pub unknown_milestone: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub already_done: Option<AlreadyDone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stale_meaning: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    pub unverified_link: bool,
    pub unknown_activity: bool,
    pub empty_evidence_close: bool,
    pub directive_backref_missing: bool,
}

/// One typed link listed on a milestone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneLink {
    pub kind: String,
    #[serde(rename = "ref")]
    pub link_ref: String,
    pub status: String,
    pub partial: bool,
}

/// One change adopted or linked by a milestone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestoneChange {
    pub slug: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    pub status: String,
    pub partial: bool,
    pub blocked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_ids: Vec<String>,
}

/// One milestone evaluated from the single board snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardMilestone {
    pub id: String,
    pub title: String,
    pub order: u64,
    pub state: MilestoneState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lacks: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_at: Option<String>,
    pub late: bool,
    pub partial: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished_depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub directives: Vec<String>,
    pub remaining: usize,
    pub counted: Counted,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub work_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<BoardMilestoneLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<BoardMilestoneChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blockers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<Unread>,
}

/// One subject row summarized for the board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardSubject {
    pub id: String,
    pub title: String,
    pub status: String,
    pub scenarios: usize,
    pub excluded: usize,
    pub covered: usize,
    pub evidenced: usize,
    pub validated: usize,
    pub reviewed: usize,
    pub failing: usize,
    pub divergent: usize,
    pub open_blockers: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
}

/// Summary counts across evaluated directives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDirectiveSummary {
    pub total: usize,
    pub open: usize,
    pub in_work: usize,
    pub settled: usize,
    pub done: usize,
    pub answered: usize,
    pub nothing: usize,
    pub unknown: usize,
}

/// Directive rollup and individual directive lines on the board.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardDirectives {
    pub summary: BoardDirectiveSummary,
    pub items: Vec<DirectiveLine>,
}

/// One aggregated blocker across works, milestones, or subjects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardBlocker {
    pub source: String,
    pub id: String,
    pub kind: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// One recent activity event on the board timeline, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardTimelineEvent {
    pub at: String,
    pub kind: String,
    pub work_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    pub summary: String,
}

/// The `canon board` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoardReport {
    pub as_of: String,
    pub repository: String,
    pub health: BoardHealth,
    pub summary: BoardSummary,
    pub works: Vec<BoardWork>,
    pub milestones: Vec<BoardMilestone>,
    pub subjects: Vec<BoardSubject>,
    pub directives: BoardDirectives,
    pub blockers: Vec<BoardBlocker>,
    pub unlinked_works: Vec<String>,
    pub timeline: Vec<BoardTimelineEvent>,
    pub unread: Vec<Unread>,
    pub uncounted_private: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stages: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions_waiting: Option<Value>,
}

impl Report for BoardReport {}

/// Optional metadata read directly from the raw roadmap JSON document for each milestone.
#[derive(Debug, Default)]
struct RawMilestoneExtra {
    target: Option<String>,
    owner: Option<String>,
    priority: Option<String>,
    stage: Option<String>,
    lacks: Option<String>,
    done_at: Option<String>,
    directives: Vec<String>,
    specs: Vec<String>,
    statements: Vec<String>,
}

/// Optional top-level and per-milestone metadata read directly from the raw roadmap JSON document.
#[derive(Debug, Default)]
struct RawRoadmapExtras {
    stages: Option<Value>,
    milestones: HashMap<String, RawMilestoneExtra>,
}

/// Read optional metadata fields (`stages`, and per-milestone `target`, `owner`, `priority`,
/// `stage`, `lacks`, `doneAt`, `links.directives/specs/statements`) from the repository's roadmap
/// file when present.
fn read_raw_roadmap_extras(repo: &Path, roadmap_path: &Path) -> RawRoadmapExtras {
    let mut out = RawRoadmapExtras::default();
    let Ok(Some(Ok(raw))) = contained_text(repo, roadmap_path) else {
        return out;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };
    out.stages = doc.get("stages").filter(|v| v.is_array()).cloned();
    let Some(items) = doc.get("milestones").and_then(Value::as_array) else {
        return out;
    };
    for entry in items {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(Value::as_str) else {
            continue;
        };
        let mut extra = RawMilestoneExtra {
            target: obj
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_string),
            owner: obj.get("owner").and_then(Value::as_str).map(str::to_string),
            priority: obj
                .get("priority")
                .and_then(Value::as_str)
                .map(str::to_string),
            stage: obj
                .get("stage")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            lacks: obj
                .get("lacks")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            done_at: obj
                .get("doneAt")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            directives: Vec::new(),
            specs: Vec::new(),
            statements: Vec::new(),
        };
        let add_strings = |val: Option<&Value>, dest: &mut Vec<String>| {
            if let Some(arr) = val.and_then(Value::as_array) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.is_empty() && !dest.iter().any(|existing| existing == s) {
                            dest.push(s.to_string());
                        }
                    }
                }
            }
        };
        add_strings(obj.get("directives"), &mut extra.directives);
        if let Some(links) = obj.get("links").and_then(Value::as_object) {
            add_strings(links.get("directives"), &mut extra.directives);
            add_strings(links.get("specs"), &mut extra.specs);
            add_strings(links.get("statements"), &mut extra.statements);
        }
        out.milestones.insert(id.to_string(), extra);
    }
    out
}

/// Resolve the roadmap path used for raw metadata extraction.
fn resolve_roadmap_path(repo: &Path, section_path: Option<&Path>) -> PathBuf {
    if let Some(path) = section_path {
        return path.to_path_buf();
    }
    let default_canon = PathBuf::from(DEFAULT_CANON_ROADMAP_PATH);
    if matches!(contained_text(repo, &default_canon), Ok(Some(_))) {
        return default_canon;
    }
    PathBuf::from("spec/roadmap.json")
}

/// Whether a stop is still in force at `now`.
fn wait_stands(wait: &Wait, now: DateTime<Utc>) -> bool {
    let until = wait
        .until
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));
    wait.settled.is_none() && until.is_none_or(|until| until > now)
}

/// Quiet bucket computed from `moved_at` relative to `now`.
fn quiet_bucket(moved_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(at) = moved_at else {
        return "unknown".to_string();
    };
    let secs = now.signed_duration_since(at).num_seconds();
    if secs < 3600 {
        "lt1h".to_string()
    } else if secs < 86_400 {
        "lt1d".to_string()
    } else {
        "older".to_string()
    }
}

/// Works lookup cache for milestone judgement over an already-opened [`Place`].
struct BoardWorkLookup<'p> {
    place: &'p Place,
    now: DateTime<Utc>,
    held_up: HashSet<String>,
    seen: RefCell<HashMap<String, Option<WorkSeen>>>,
    failed: RefCell<Option<CliError>>,
}

impl<'p> BoardWorkLookup<'p> {
    fn new(place: &'p Place, now: DateTime<Utc>) -> Result<Self, CliError> {
        let mut held_up = HashSet::new();
        let _moment = one_moment(place.db.conn())?;
        let sql = |error: rusqlite::Error| db_error(&error.into());
        let keys: Vec<i64> = place
            .db
            .conn()
            .prepare(
                "SELECT DISTINCT work.key FROM event JOIN work ON work.key = event.work
                 WHERE work.state = 'open' AND json_extract(event.body, '$.event') = 'block'",
            )
            .and_then(|mut found| {
                let keys = found.query_map([], |row| row.get(0))?;
                keys.collect()
            })
            .map_err(sql)?;
        for key in keys {
            let found = find::load(place, key)?;
            let waits = view::waits(&found);
            held_up.extend(
                waits
                    .into_iter()
                    .filter(|wait| wait.kind == "block" && wait_stands(wait, now))
                    .map(|wait| wait.on),
            );
        }
        Ok(Self {
            place,
            now,
            held_up,
            seen: RefCell::default(),
            failed: RefCell::default(),
        })
    }

    fn read(&self, name: &str) -> Result<Option<WorkSeen>, CliError> {
        let Some(found) = find::anywhere(self.place, name)? else {
            return Ok(None);
        };
        if found.hidden {
            return Ok(None);
        }
        let state = found.state();
        let is_waiting = || {
            view::waits(&found)
                .into_iter()
                .any(|wait| wait.kind != "block" && wait_stands(&wait, self.now))
        };
        let is_held_up = || {
            let former = view::former_ids(&found);
            std::iter::once(&found.id).chain(&former).any(|id| {
                self.held_up.contains(id)
                    || self.held_up.contains(&format!("{}:{id}", found.repository))
            })
        };
        let opening = found.work.opening().map(|(_, opening)| opening);
        let about = opening
            .into_iter()
            .flat_map(|opening| &opening.targets)
            .map(|target| ItemRef::parse(target, &found.repository))
            .filter(|item| item.repository == self.place.here)
            .map(|item| item.item)
            .collect();
        Ok(Some(WorkSeen {
            blocked: state == WorkState::Open && (is_waiting() || is_held_up()),
            repository: (found.repository != self.place.here).then(|| found.repository.clone()),
            title: found.work.title().map(str::to_string),
            id: found.id,
            state,
            about,
        }))
    }

    fn get(&self, name: &str) -> Option<WorkSeen> {
        if let Some(seen) = self.seen.borrow().get(name) {
            return seen.clone();
        }
        let seen = self.read(name).unwrap_or_else(|error| {
            self.failed.borrow_mut().get_or_insert(error);
            None
        });
        self.seen
            .borrow_mut()
            .insert(name.to_string(), seen.clone());
        seen
    }
}

/// Items of this repository touched by open non-private works in repositories the caller may not read.
fn held_closed(place: &Place) -> Result<(HashSet<String>, usize), CliError> {
    let closed: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| !held.readable)
        .map(|held| held.name.as_str())
        .collect();
    if closed.is_empty() {
        return Ok((HashSet::new(), 0));
    }
    let names = Value::from(closed.as_slice()).to_string();
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let items = place
        .db
        .conn()
        .prepare(
            "SELECT DISTINCT target.item FROM target JOIN work ON work.key = target.work
             JOIN repository ON repository.id = work.repository
             WHERE target.repository = ?1 AND work.state = 'open' AND NOT work.private
               AND repository.name IN (SELECT value FROM json_each(?2))",
        )
        .and_then(|mut found| {
            let items = found.query_map([place.here.as_str(), &names], |row| row.get(0))?;
            items.collect()
        })
        .map_err(sql)?;
    Ok((items, closed.len()))
}

/// Collect live change slugs from `.canon/changes/` and adopted subjects.
fn collect_live_changes(repo: &Path, ctx: &GateContext) -> BTreeSet<String> {
    let mut live = BTreeSet::new();
    let changes_dir = repo.join(paths::CHANGES_DIR);
    if let Ok(entries) = std::fs::read_dir(&changes_dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.is_empty() && !name.starts_with('.') {
                        live.insert(name.to_string());
                    }
                }
            }
        }
    }
    for subject in latest_subjects(ctx) {
        for cid in subject_change_ids(ctx, subject) {
            live.insert(cid.as_str().to_string());
        }
    }
    live
}

/// Metadata collected for changes referenced by milestones.
#[derive(Debug, Default)]
struct ChangeMeta {
    seen: ChangeSeen,
    approved_at: Option<String>,
    ticket: Option<String>,
    subject: Option<String>,
    decision: Option<ChangeDecision>,
}

/// Read git tags in `repo`; returns `None` on a server or when git tags cannot be listed.
fn read_git_tags(repo: &Path, needs_tags: bool) -> Option<HashMap<String, Option<DateTime<Utc>>>> {
    if crate::served::served() {
        return None;
    }
    if !needs_tags {
        return Some(HashMap::new());
    }
    let out = GitCall::new(repo)
        .args([
            "for-each-ref",
            "--format=%(refname:lstrip=2)\t%(creatordate:iso-strict)",
            "refs/tags",
        ])
        .run()
        .ok()?;
    let mut map = HashMap::new();
    for line in out.stdout_trimmed().lines() {
        let mut parts = line.splitn(2, '\t');
        let Some(name) = parts.next().filter(|s| !s.is_empty()) else {
            continue;
        };
        let at = parts
            .next()
            .and_then(|s| DateTime::parse_from_rfc3339(s.trim()).ok())
            .map(|dt| dt.with_timezone(&Utc));
        map.insert(name.to_string(), at);
    }
    Some(map)
}

/// Whether `target` (an opening target on a work in `place.here`) cannot be verified.
fn has_unverified_target(place: &Place, items: &Items, lines: &Lines, targets: &[String]) -> bool {
    for target in targets {
        if target.starts_with(DIRECTIVE) || target.contains("://") {
            continue;
        }
        let parsed = ItemRef::parse(target, &place.here);
        if parsed.repository == place.here {
            if is_issue(&parsed.item) && !items.has_issue_source() {
                continue;
            }
            let known_item = items.items.iter().any(|item| item.id == parsed.item)
                || items.retired.contains_key(&parsed.item)
                || !matches!(lines.fate(&parsed.item), Fate::Here | Fate::Unknown);
            if !known_item {
                return true;
            }
        } else {
            let covered_readable = place
                .covered
                .iter()
                .any(|c| c.name == parsed.repository && c.readable && c.not_ready.is_none());
            if !covered_readable {
                return true;
            }
        }
    }
    false
}

/// Build `BoardSubject` entries from `StatusReport::subjects`.
fn build_subjects(status: &StatusReport) -> Vec<BoardSubject> {
    status.subjects.iter().map(subject_row).collect()
}

fn subject_row(summary: &SubjectSummary) -> BoardSubject {
    let mut reasons = summary.red.clone();
    if summary.open_blockers > 0 && !reasons.iter().any(|r| r.contains("blocker")) {
        reasons.push(format!("{} open blocker(s)", summary.open_blockers));
    }
    for brief in &summary.briefs {
        if !brief.approved && brief.enforced {
            let name = brief.change.as_deref().unwrap_or(&summary.id);
            let msg = format!("unapproved brief: {name}");
            if !reasons.contains(&msg) {
                reasons.push(msg);
            }
        }
    }
    if summary.divergent > 0 && !reasons.iter().any(|r| r.contains("divergent")) {
        reasons.push(format!("{} divergent scenario(s)", summary.divergent));
    }
    if !summary.missing_cases.is_empty() && !reasons.iter().any(|r| r.contains("missing")) {
        reasons.push(format!(
            "{} missing failure case(s)",
            summary.missing_cases.len()
        ));
    }
    if summary.stale_reviews > 0 && !reasons.iter().any(|r| r.contains("stale")) {
        reasons.push(format!("{} stale review(s)", summary.stale_reviews));
    }
    BoardSubject {
        id: summary.id.clone(),
        title: summary.title.clone(),
        status: summary.status.to_string(),
        scenarios: summary.scenarios,
        excluded: summary.excluded,
        covered: summary.evidenced,
        evidenced: summary.evidenced,
        validated: summary.validated,
        reviewed: summary.reviewed,
        failing: summary.divergent,
        divergent: summary.divergent,
        open_blockers: summary.open_blockers,
        reasons,
    }
}

/// Deduplicate `Unread` notices while preserving first-seen order.
fn push_unread(dest: &mut Vec<Unread>, seen: &mut HashSet<(String, String)>, unread: Unread) {
    if seen.insert((unread.name.clone(), unread.reason.clone())) {
        dest.push(unread);
    }
}

/// Assemble the single-snapshot board report for `args`.
fn build(args: &BoardArgs) -> Result<BoardReport, CliError> {
    crate::fields::select(
        "board",
        crate::cli::fields_text(&args.fields).as_deref(),
        None,
    )?;
    crate::directives::check_numbers("/directives", &args.directives)?;

    let repo = resolve_repo_root(&args.repo);
    let now = Utc::now();
    let today = now.date_naive();
    let as_of = view::time(now);

    // Single snapshot read of items, works DB, item states, ledger status, and roadmap.
    let (items, left_out) = Items::read_apart(&repo)?;
    let mut place = Place::with_items(&repo, &items, &left_out)?;
    place.items = items;

    let states = States::of(&repo, &place.items, Lines::read(&repo)?, Some(&place))?;
    let work_rows = all_for_board(&place)?;
    let hidden_count = work_rows.iter().filter(|row| row.found.hidden).count();
    let uncounted_private = states.private_not_counted.max(hidden_count);

    let status_report = crate::status::resolve_for_status(&repo);
    let gate_ctx = GateContext::load(GateCtx::from_repo(&repo), &SchemaRegistry::load(), now).ok();

    let roadmap_section = load_roadmap_section(&repo)?;
    let roadmap_path = resolve_roadmap_path(
        &repo,
        roadmap_section.as_ref().map(|sec| sec.path.as_path()),
    );
    let raw_extras = read_raw_roadmap_extras(&repo, &roadmap_path);
    let milestones_doc = milestones::roadmap(&repo)?.unwrap_or_default();

    // Optional status file pass-through (`layers`, `rows`, `questionsWaiting`).
    let status_extras = roadmap_section
        .as_ref()
        .and_then(|sec| sec.status_path.as_deref())
        .and_then(|status_path| read_status_extras(&repo, status_path));

    // Unread source notices accumulated across items, states, and directives.
    let mut unread = Vec::new();
    let mut unread_seen = HashSet::new();
    for out in &left_out {
        push_unread(
            &mut unread,
            &mut unread_seen,
            Unread {
                name: out.source.clone(),
                reason: out.error.to_string(),
            },
        );
    }
    for out in &states.not_compared {
        push_unread(
            &mut unread,
            &mut unread_seen,
            Unread {
                name: match &out.work {
                    Some(work) => format!("{}, {work}", out.repository),
                    None => out.repository.clone(),
                },
                reason: out.reason.clone(),
            },
        );
    }

    // Collect every directive number referenced by works, milestones, or `--directives`.
    let mut directive_numbers: BTreeSet<String> = BTreeSet::new();
    for number in &args.directives {
        let bare = crate::directives::bare(number);
        if !bare.is_empty() {
            directive_numbers.insert(bare.to_string());
        }
    }
    for row in &work_rows {
        if !row.found.hidden {
            for number in row.found.work.directives() {
                if !number.is_empty() {
                    directive_numbers.insert(number.to_string());
                }
            }
        }
    }
    for extra in raw_extras.milestones.values() {
        for number in &extra.directives {
            let bare = crate::directives::bare(number);
            if !bare.is_empty() {
                directive_numbers.insert(bare.to_string());
            }
        }
    }

    // Keep place/item unread separate from directive unread so unrelated directive sources
    // do not mark local milestones partial.
    let place_unread = unread.clone();

    let (directives, directive_state_by_number, work_linked_directives) =
        if directive_numbers.is_empty() {
            (BoardDirectives::default(), HashMap::new(), HashMap::new())
        } else {
            let numbers_vec: Vec<String> = directive_numbers.into_iter().collect();
            let numbers_ref: Vec<&str> = numbers_vec.iter().map(String::as_str).collect();
            let read = crate::directives::read::read(&repo, numbers_ref.iter().copied())?;
            let (lines, dir_unread) = crate::directives::list::lines(&read, &numbers_ref, true);
            for item in dir_unread {
                push_unread(&mut unread, &mut unread_seen, item);
            }
            let mut summary = BoardDirectiveSummary {
                total: lines.len(),
                ..BoardDirectiveSummary::default()
            };
            let mut state_map: HashMap<String, DirectiveState> = HashMap::new();
            let mut work_links: HashMap<String, BTreeSet<String>> = HashMap::new();
            for line in &lines {
                match line.state {
                    DirectiveState::Open => summary.open += 1,
                    DirectiveState::InWork => summary.in_work += 1,
                    DirectiveState::Settled => summary.settled += 1,
                    DirectiveState::Done => summary.done += 1,
                    DirectiveState::Answered => summary.answered += 1,
                    DirectiveState::Nothing => summary.nothing += 1,
                    DirectiveState::Unknown => summary.unknown += 1,
                }
                state_map.insert(line.directive.clone(), line.state);
                for work in line.works.iter().chain(&line.beside) {
                    if work.repository.is_none() {
                        work_links
                            .entry(work.id.clone())
                            .or_default()
                            .insert(line.directive.clone());
                    }
                }
                for into in &line.into {
                    if let Some(counted) = &into.counted {
                        for item in counted {
                            for wid in &item.works {
                                if !wid.contains(':') {
                                    work_links
                                        .entry(wid.clone())
                                        .or_default()
                                        .insert(line.directive.clone());
                                }
                            }
                        }
                    }
                }
            }
            (
                BoardDirectives {
                    summary,
                    items: lines,
                },
                state_map,
                work_links,
            )
        };

    // Build BoardWork rows, unlinked open works, and timeline events.
    let mut works = Vec::with_capacity(work_rows.len());
    let mut unlinked_works: Vec<String> = Vec::new();
    let mut timeline: Vec<BoardTimelineEvent> = Vec::new();
    let mut milestone_works: HashMap<String, Vec<String>> = HashMap::new();

    for BoardWorkRow {
        found,
        line,
        membership,
        already_done,
        draft_at,
    } in &work_rows
    {
        // Hidden private works are omitted from `works`, `summary.works*`, `blockers`,
        // `unlinkedWorks`, and `timeline`; they are counted only in `uncountedPrivate`.
        if found.hidden {
            continue;
        }
        let state = found.state();
        let opening = found.work.opening();
        let kind = opening.map(|(_, o)| o.work_kind.as_str().to_string());
        let title = found.work.title().map(str::to_string);
        let asked_by = opening
            .map(|(ev, _)| ev.envelope.actor.agent_id.clone())
            .or_else(|| {
                found
                    .work
                    .events
                    .first()
                    .map(|e| e.envelope.actor.agent_id.clone())
            });
        let for_repos = found
            .work
            .for_repositories()
            .map_or_default(<[String]>::to_vec);
        let code = {
            let mut entries: Vec<String> = found
                .work
                .closings()
                .flat_map(|(_, closing)| &closing.results)
                .filter(|r| matches!(r.row, Deliverable::Code | Deliverable::Tests))
                .map(view::result)
                .collect();
            for imported_res in &line.results {
                if (imported_res.starts_with("code:") || imported_res.starts_with("tests:"))
                    && !entries.contains(imported_res)
                {
                    entries.push(imported_res.clone());
                }
            }
            entries
        };
        let refs = {
            let mut entries = Vec::new();
            for item in line
                .about
                .iter()
                .chain(view::former_ids(found).iter())
                .chain(line.results.iter())
            {
                if !entries.contains(item) {
                    entries.push(item.clone());
                }
            }
            entries
        };
        let opened_at = view::opened_at(found);
        let moved_dt = found.work.moved_at();
        let moved_at = moved_dt.map(view::time);
        let closed_at = found
            .work
            .end()
            .filter(|e| e.state == WorkState::Closed)
            .map(|e| view::time(e.at));
        let holder = line.holder.clone();
        let claimed_at = holder.as_ref().map(|h| h.since.clone());
        let checkpoint_at = draft_at
            .clone()
            .or_else(|| holder.as_ref().map(|h| h.seen.clone()));

        let mut standing_waits = view::waits(found);
        standing_waits.retain(|w| w.settled.is_none());
        let overdue_waits = overdue(found, &standing_waits, now);
        let open_asks: Vec<BoardOpenAsk> = standing_waits
            .iter()
            .filter(|w| w.kind == "ask")
            .map(|w| BoardOpenAsk {
                to: (!w.on.is_empty()).then(|| w.on.clone()),
                question: w.note.clone().unwrap_or_else(|| w.on.clone()),
                blocking: true,
                where_ref: w.reference.clone(),
            })
            .collect();

        let work_milestones: Vec<BoardMilestoneRef> = membership
            .milestones
            .iter()
            .map(|m| {
                if m.repository == place.here {
                    milestone_works
                        .entry(m.id.clone())
                        .or_default()
                        .push(found.id.clone());
                }
                BoardMilestoneRef {
                    repo: Some(m.repository.clone()),
                    id: m.id.clone(),
                }
            })
            .collect();

        let work_directives: Vec<String> = found.work.directives().map(str::to_string).collect();
        let branches = found.work.branches().to_vec();
        let unknown_milestone = membership.milestones_unknown.is_some();
        let stale_meaning = notices::not_looked_at(&place, found)?;

        // 4 integrity alert flags.
        let unverified_link = unknown_milestone
            || opening.is_some_and(|(_, o)| {
                has_unverified_target(&place, &place.items, states.lines(), &o.targets)
            });
        let unknown_activity = state == WorkState::Open
            && moved_at.is_none()
            && checkpoint_at.is_none()
            && claimed_at.is_none();
        let empty_evidence_close = state == WorkState::Closed && view::results(found).is_empty();
        let directive_backref_missing = {
            let declared: BTreeSet<&str> = work_directives.iter().map(String::as_str).collect();
            let linked = work_linked_directives.get(&found.id);
            let missing_forward = declared
                .iter()
                .any(|d| !linked.is_some_and(|set| set.contains(*d)));
            let missing_reverse =
                linked.is_some_and(|set| set.iter().any(|d| !declared.contains(d.as_str())));
            missing_forward || missing_reverse
        };

        // Timeline entries.
        let label = title.as_deref().unwrap_or(&found.id);
        if let Some(at) = &opened_at {
            timeline.push(BoardTimelineEvent {
                at: at.clone(),
                kind: "work_opened".to_string(),
                work_id: found.id.clone(),
                actor: asked_by.clone(),
                summary: format!("opened: {label}"),
            });
        }
        if let Some(h) = &holder {
            timeline.push(BoardTimelineEvent {
                at: h.since.clone(),
                kind: "work_claimed".to_string(),
                work_id: found.id.clone(),
                actor: Some(h.actor.clone()),
                summary: format!("claimed by {}: {label}", h.actor),
            });
        }
        if let Some(at) = &draft_at {
            timeline.push(BoardTimelineEvent {
                at: at.clone(),
                kind: "work_checkpoint".to_string(),
                work_id: found.id.clone(),
                actor: holder.as_ref().map(|h| h.actor.clone()),
                summary: format!("checkpoint saved: {label}"),
            });
        }
        if let Some(end) = found.work.end() {
            let kind_name = match end.state {
                WorkState::Closed => "work_closed",
                WorkState::Withdrawn => "work_withdrawn",
                WorkState::Open => "work_moved",
            };
            timeline.push(BoardTimelineEvent {
                at: view::time(end.at),
                kind: kind_name.to_string(),
                work_id: found.id.clone(),
                actor: Some(end.event.envelope.actor.agent_id.clone()),
                summary: format!("{}: {label}", end.state.as_str()),
            });
        } else if let Some(at) = &moved_at {
            if opened_at.as_deref() != Some(at.as_str()) {
                timeline.push(BoardTimelineEvent {
                    at: at.clone(),
                    kind: "work_moved".to_string(),
                    work_id: found.id.clone(),
                    actor: found
                        .work
                        .events
                        .last()
                        .map(|e| e.envelope.actor.agent_id.clone()),
                    summary: format!("updated: {label}"),
                });
            }
        }

        if state == WorkState::Open && work_milestones.is_empty() {
            unlinked_works.push(found.id.clone());
        }

        works.push(BoardWork {
            id: found.id.clone(),
            state: state.as_str().to_string(),
            kind,
            title,
            repository: Some(found.repository.clone()),
            asked_by,
            for_repos,
            code,
            refs,
            opened_at,
            moved_at,
            closed_at,
            holder,
            claimed_at,
            checkpoint_at,
            open_asks,
            milestones: work_milestones,
            quiet: quiet_bucket(moved_dt, now),
            waits: standing_waits,
            overdue: overdue_waits,
            directives: work_directives,
            branches,
            unknown_milestone,
            already_done: already_done.clone(),
            stale_meaning,
            private: found.private,
            unverified_link,
            unknown_activity,
            empty_evidence_close,
            directive_backref_missing,
        });
    }

    // Sort timeline newest-first and cap at TIMELINE_LIMIT.
    timeline.sort_by(|a, b| {
        b.at.cmp(&a.at)
            .then_with(|| a.work_id.cmp(&b.work_id))
            .then_with(|| a.kind.cmp(&b.kind))
    });
    timeline.truncate(TIMELINE_LIMIT);

    // Evaluate subjects.
    let subjects = build_subjects(&status_report);
    let subject_by_id: HashMap<&str, &BoardSubject> =
        subjects.iter().map(|s| (s.id.as_str(), s)).collect();

    // Evaluate milestones from the single snapshot.
    let mut ledger_subjects: HashMap<String, SubjectStatus> = HashMap::new();
    let mut subject_shipped_at: HashMap<String, DateTime<Utc>> = HashMap::new();
    let mut change_meta: BTreeMap<String, ChangeMeta> = BTreeMap::new();
    if let Some(ctx) = &gate_ctx {
        for subject in latest_subjects(ctx) {
            let sid = subject.subject_id.as_str().to_string();
            if subject.status == SubjectStatus::Shipped {
                subject_shipped_at.insert(sid.clone(), subject.envelope.at);
            }
            ledger_subjects.insert(sid, subject.status);
        }
        let live = collect_live_changes(&repo, ctx);
        let named: BTreeSet<ChangeId> = milestones_doc
            .iter()
            .flat_map(|m| &m.links.changes)
            .filter(|c| live.contains(*c))
            .filter_map(|c| ChangeId::parse(c).ok())
            .collect();
        let shipped = crate::change_state::shipped_of_many(&repo, ctx, &named);
        for cid in &named {
            let owning_subjects = change_subjects(ctx, cid);
            let started = owning_subjects
                .iter()
                .any(|s| matches!(s.status, SubjectStatus::Building | SubjectStatus::Verifying));
            let first_subject = owning_subjects
                .first()
                .map(|s| s.subject_id.as_str().to_string());
            let mut approved_at = None;
            let mut ticket = None;
            let mut latest_decision = None;
            let mut states_for_change: Vec<_> = ctx
                .change_states
                .iter()
                .filter(|cs| &cs.change_id == cid)
                .collect();
            states_for_change.sort_by(|a, b| {
                a.envelope
                    .at
                    .cmp(&b.envelope.at)
                    .then_with(|| a.envelope.digest.cmp(&b.envelope.digest))
            });
            for cs in states_for_change {
                latest_decision = Some(cs.state);
                if cs.state == ChangeDecision::Approved {
                    approved_at = Some(view::time(cs.envelope.at));
                }
                if ticket.is_none() {
                    ticket = cs
                        .quoted_from
                        .as_ref()
                        .map(|q| q.source.clone())
                        .or_else(|| cs.refs.first().cloned());
                }
            }
            // Fallback to brief approval token from StatusReport when no ChangeState approval record exists.
            if approved_at.is_none() {
                for subj in &status_report.subjects {
                    for brief in &subj.briefs {
                        if brief.change.as_deref() == Some(cid.as_str()) {
                            if let Some(approval) = &brief.approval {
                                if let Some(tok) = crate::brief::approved_at_token(approval) {
                                    approved_at = Some(tok.to_string());
                                }
                            }
                        }
                    }
                }
            }
            change_meta.insert(
                cid.as_str().to_string(),
                ChangeMeta {
                    seen: ChangeSeen {
                        shipped: shipped.contains_key(cid),
                        started,
                    },
                    approved_at,
                    ticket,
                    subject: first_subject,
                    decision: latest_decision,
                },
            );
        }
    }

    let milestones = if milestones_doc.is_empty() {
        Vec::new()
    } else {
        let lookup = BoardWorkLookup::new(&place, now)?;
        let (held, closed) = held_closed(&place)?;
        let every_work_read = (place::is_told() || !crate::served::served())
            && place
                .covered
                .iter()
                .all(|h| h.readable && h.not_ready.is_none())
            && states.not_compared.is_empty();
        let needs_tags = milestones_doc.iter().any(|m| m.links.release.is_some());
        let tags = read_git_tags(&repo, needs_tags);
        let lines_ref = states.lines();
        let judged_fn = |id: &str| states.judged(id);
        let held_closed_fn = |id: &str| {
            let is_held = !held.is_empty()
                && lines_ref
                    .names(id)
                    .into_iter()
                    .chain(lines_ref.became(id).into_iter().map(|(from, _)| from))
                    .any(|name| held.contains(name));
            is_held.then_some(closed)
        };
        let known = Known {
            here: place.here.as_str(),
            tree: Tree::of(&place.items.items, place.items.has_issue_source()),
            lines: lines_ref,
            judged: &judged_fn,
            unread: place_unread,
            work: &|name| lookup.get(name),
            every_work_read,
            subject: &|id| ledger_subjects.get(id).copied(),
            change: &|id| change_meta.get(id).map(|m| m.seen),
            held_closed: &held_closed_fn,
            has_tag: &|tag| tags.as_ref().map(|t| t.contains_key(tag)),
        };
        let all_counted: Vec<String> = milestones_doc
            .iter()
            .flat_map(|m| counted_items(&m.links.items, &known).0)
            .collect();
        states.ask(all_counted.iter().map(String::as_str));

        let judgements: Vec<Judgement> = milestones_doc
            .iter()
            .map(|m| judge(&m.links, &known))
            .collect();
        if let Some(error) = lookup.failed.take() {
            return Err(error);
        }

        let done_ids: HashSet<&str> = milestones_doc
            .iter()
            .zip(&judgements)
            .filter(|(_, j)| j.state == MilestoneState::Done)
            .map(|(m, _)| m.id.as_str())
            .collect();

        let work_closed_at: HashMap<&str, DateTime<Utc>> = works
            .iter()
            .filter_map(|w| {
                let dt = w
                    .closed_at
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.with_timezone(&Utc))?;
                Some((w.id.as_str(), dt))
            })
            .collect();

        let mut built = Vec::with_capacity(milestones_doc.len());
        for (milestone, judgement) in milestones_doc.iter().zip(judgements) {
            let extra = raw_extras.milestones.get(&milestone.id);
            let target = extra.and_then(|e| e.target.clone());
            let owner = extra.and_then(|e| e.owner.clone());
            let priority = extra.and_then(|e| e.priority.clone());
            let stage = extra.and_then(|e| e.stage.clone());
            let lacks = extra.and_then(|e| e.lacks.clone());
            let late = judgement.state != MilestoneState::Done
                && target
                    .as_deref()
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                    .is_some_and(|d| d < today);
            let has_work_or_item_links = !milestone.links.items.is_empty()
                || !milestone.links.works.is_empty()
                || !milestone.links.chains.is_empty();
            let partial = !judgement.not_read.is_empty()
                || judgement.closed_repositories.is_some()
                || (uncounted_private > 0 && has_work_or_item_links);
            let unfinished_depends_on: Vec<String> = milestone
                .depends_on
                .iter()
                .filter(|id| !done_ids.contains(id.as_str()))
                .cloned()
                .collect();

            // Linked work IDs (from membership + explicit links.works / links.chains).
            let mut work_ids: Vec<String> = milestone_works
                .get(&milestone.id)
                .cloned()
                .unwrap_or_default();
            for name in milestone.links.works.iter().chain(&milestone.links.chains) {
                if let Some(seen) = lookup.get(name) {
                    if !work_ids.contains(&seen.id) {
                        work_ids.push(seen.id);
                    }
                }
            }

            // Build typed links.
            let mut links = Vec::new();
            for item_ref in &milestone.links.items {
                let parsed = ItemRef::parse(item_ref, &place.here);
                let (st, link_partial) = if parsed.repository == place.here {
                    let j = states.judged(&parsed.item);
                    (
                        j.state.as_str().to_string(),
                        !judgement.not_read.is_empty() || uncounted_private > 0,
                    )
                } else {
                    ("external".to_string(), true)
                };
                links.push(BoardMilestoneLink {
                    kind: "item".to_string(),
                    link_ref: item_ref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            for wref in &milestone.links.works {
                let (st, link_partial) = match lookup.get(wref) {
                    Some(seen) => (seen.state.as_str().to_string(), false),
                    None => ("unknown".to_string(), true),
                };
                links.push(BoardMilestoneLink {
                    kind: "work".to_string(),
                    link_ref: wref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            for cref in &milestone.links.chains {
                let (st, link_partial) = match lookup.get(cref) {
                    Some(seen) => (seen.state.as_str().to_string(), false),
                    None => ("unknown".to_string(), true),
                };
                links.push(BoardMilestoneLink {
                    kind: "chain".to_string(),
                    link_ref: cref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            for sref in &milestone.links.canon {
                let (st, link_partial) = match subject_by_id.get(sref.as_str()) {
                    Some(subj) => (subj.status.clone(), false),
                    None => match ledger_subjects.get(sref) {
                        Some(st) => (format!("{st:?}").to_ascii_lowercase(), false),
                        None => ("unknown".to_string(), true),
                    },
                };
                links.push(BoardMilestoneLink {
                    kind: "subject".to_string(),
                    link_ref: sref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            for ch_ref in &milestone.links.changes {
                let (st, link_partial) = match change_meta.get(ch_ref) {
                    Some(meta) if meta.seen.shipped => ("shipped".to_string(), false),
                    Some(meta) if meta.seen.started => ("in_progress".to_string(), false),
                    Some(_) => ("planned".to_string(), false),
                    None => ("unknown".to_string(), true),
                };
                links.push(BoardMilestoneLink {
                    kind: "change".to_string(),
                    link_ref: ch_ref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            if let Some(rel) = &milestone.links.release {
                let tag = format!("{}{}", rel.tag_prefix, rel.version);
                let (st, link_partial) = match &tags {
                    Some(map) if map.contains_key(&tag) => ("exists".to_string(), false),
                    Some(_) => ("missing".to_string(), false),
                    None => ("unknown".to_string(), true),
                };
                links.push(BoardMilestoneLink {
                    kind: "release".to_string(),
                    link_ref: tag,
                    status: st,
                    partial: link_partial,
                });
            }
            let milestone_directives = extra.map_or_else(Vec::new, |e| e.directives.clone());
            for dref in &milestone_directives {
                let bare = crate::directives::bare(dref);
                let (st, link_partial) = match directive_state_by_number.get(bare) {
                    Some(ds) => (ds.as_str().to_string(), *ds == DirectiveState::Unknown),
                    None => ("unknown".to_string(), true),
                };
                links.push(BoardMilestoneLink {
                    kind: "directive".to_string(),
                    link_ref: dref.clone(),
                    status: st,
                    partial: link_partial,
                });
            }
            if let Some(ex) = extra {
                for spec in &ex.specs {
                    links.push(BoardMilestoneLink {
                        kind: "spec".to_string(),
                        link_ref: spec.clone(),
                        status: "linked".to_string(),
                        partial: false,
                    });
                }
                for stmt in &ex.statements {
                    links.push(BoardMilestoneLink {
                        kind: "statement".to_string(),
                        link_ref: stmt.clone(),
                        status: "linked".to_string(),
                        partial: false,
                    });
                }
            }

            // Build changes rows for this milestone.
            let changes: Vec<BoardMilestoneChange> = milestone
                .links
                .changes
                .iter()
                .map(|slug| {
                    let meta = change_meta.get(slug);
                    let subj = meta.and_then(|m| m.subject.clone());
                    let subj_blocked = subj
                        .as_deref()
                        .and_then(|id| subject_by_id.get(id))
                        .is_some_and(|s| s.open_blockers > 0 || !s.reasons.is_empty());
                    let status = match meta {
                        Some(m) if m.seen.shipped => "shipped",
                        Some(m) if m.decision == Some(ChangeDecision::Deferred) => "deferred",
                        Some(m) if m.decision == Some(ChangeDecision::Dropped) => "dropped",
                        Some(m) if m.seen.started => "in_progress",
                        Some(_) => "planned",
                        None => "unknown",
                    };
                    BoardMilestoneChange {
                        slug: slug.clone(),
                        approved_at: meta.and_then(|m| m.approved_at.clone()),
                        ticket: meta.and_then(|m| m.ticket.clone()),
                        subject: subj,
                        status: status.to_string(),
                        partial: meta.is_none() || partial,
                        blocked: subj_blocked || !judgement.blocked.is_empty(),
                        work_ids: work_ids.clone(),
                    }
                })
                .collect();

            let done_at = if judgement.state == MilestoneState::Done {
                extra.and_then(|e| e.done_at.clone()).or_else(|| {
                    let mut latest: Option<DateTime<Utc>> = None;
                    let mut consider = |dt: DateTime<Utc>| {
                        if latest.is_none_or(|prev| dt > prev) {
                            latest = Some(dt);
                        }
                    };
                    for wid in &work_ids {
                        if let Some(&dt) = work_closed_at.get(wid.as_str()) {
                            consider(dt);
                        }
                    }
                    for sref in &milestone.links.canon {
                        if let Some(&dt) = subject_shipped_at.get(sref) {
                            consider(dt);
                        }
                    }
                    for ch_ref in &milestone.links.changes {
                        if let Some(subj) =
                            change_meta.get(ch_ref).and_then(|m| m.subject.as_deref())
                        {
                            if let Some(&dt) = subject_shipped_at.get(subj) {
                                consider(dt);
                            }
                        }
                    }
                    if let Some(rel) = &milestone.links.release {
                        let tag = format!("{}{}", rel.tag_prefix, rel.version);
                        if let Some(Some(dt)) = tags.as_ref().and_then(|m| m.get(&tag)) {
                            consider(*dt);
                        }
                    }
                    latest.map(view::time)
                })
            } else {
                None
            };

            built.push(BoardMilestone {
                id: milestone.id.clone(),
                title: milestone.title.clone(),
                order: milestone.order,
                state: judgement.state,
                target,
                owner,
                priority,
                stage,
                lacks,
                done_at,
                late,
                partial,
                depends_on: milestone.depends_on.clone(),
                unfinished_depends_on,
                directives: milestone_directives,
                remaining: judgement.left.len(),
                counted: judgement.counted,
                work_ids,
                links,
                changes,
                blockers: judgement.blocked,
                unread: judgement.not_read,
            });
        }
        built
    };

    // Aggregate blockers across works, milestones, and subjects.
    let mut blockers = Vec::new();
    for work in &works {
        for over in &work.overdue {
            blockers.push(BoardBlocker {
                source: "work".to_string(),
                id: work.id.clone(),
                kind: "overdue_wait".to_string(),
                summary: format!(
                    "overdue {}: {}",
                    over.kind,
                    over.note.as_deref().unwrap_or(&over.on)
                ),
                target: Some(over.on.clone()),
            });
        }
        for ask in &work.open_asks {
            blockers.push(BoardBlocker {
                source: "work".to_string(),
                id: work.id.clone(),
                kind: "open_ask".to_string(),
                summary: ask.question.clone(),
                target: ask.to.clone(),
            });
        }
        for wait in &work.waits {
            if wait.kind != "ask" && !work.overdue.iter().any(|o| o.event == wait.event) {
                blockers.push(BoardBlocker {
                    source: "work".to_string(),
                    id: work.id.clone(),
                    kind: wait.kind.clone(),
                    summary: wait.note.clone().unwrap_or_else(|| wait.on.clone()),
                    target: Some(wait.on.clone()),
                });
            }
        }
    }
    for milestone in &milestones {
        for wid in &milestone.blockers {
            blockers.push(BoardBlocker {
                source: "milestone".to_string(),
                id: milestone.id.clone(),
                kind: "milestone_blocked".to_string(),
                summary: format!("milestone `{}` blocked by work `{wid}`", milestone.id),
                target: Some(wid.clone()),
            });
        }
    }
    for subject in &subjects {
        if subject.open_blockers > 0 || !subject.reasons.is_empty() {
            let reason = subject
                .reasons
                .first()
                .cloned()
                .unwrap_or_else(|| format!("{} open blocker(s)", subject.open_blockers));
            blockers.push(BoardBlocker {
                source: "subject".to_string(),
                id: subject.id.clone(),
                kind: "subject_blocker".to_string(),
                summary: reason,
                target: None,
            });
        }
    }

    // Summary counts.
    let mut alerts = BoardAlertSummary::default();
    let mut works_open = 0usize;
    let mut works_blocked = 0usize;
    let mut works_closed = 0usize;
    let mut open_asks = 0usize;
    let mut overdue_waits = 0usize;
    for w in &works {
        match w.state.as_str() {
            "open" => {
                works_open += 1;
                if !w.waits.is_empty() || !w.open_asks.is_empty() || !w.overdue.is_empty() {
                    works_blocked += 1;
                }
            }
            "closed" => works_closed += 1,
            _ => {}
        }
        open_asks += w.open_asks.len();
        overdue_waits += w.overdue.len();
        if w.unverified_link {
            alerts.unverified_link += 1;
        }
        if w.unknown_activity {
            alerts.unknown_activity += 1;
        }
        if w.empty_evidence_close {
            alerts.empty_evidence_close += 1;
        }
        if w.directive_backref_missing {
            alerts.directive_backref_missing += 1;
        }
    }
    alerts.total = alerts.unverified_link
        + alerts.unknown_activity
        + alerts.empty_evidence_close
        + alerts.directive_backref_missing;

    let milestones_done = milestones
        .iter()
        .filter(|m| m.state == MilestoneState::Done)
        .count();
    let milestones_late = milestones.iter().filter(|m| m.late).count();
    let subjects_blocked = subjects
        .iter()
        .filter(|s| s.open_blockers > 0 || !s.reasons.is_empty())
        .count();

    let summary = BoardSummary {
        works_total: works.len(),
        works_open,
        works_blocked,
        works_closed,
        milestones_total: milestones.len(),
        milestones_done,
        milestones_late,
        subjects_total: subjects.len(),
        subjects_blocked,
        directives_total: directives.summary.total,
        directives_open: directives.summary.open,
        blockers_total: blockers.len(),
        unlinked_works: unlinked_works.len(),
        open_asks,
        overdue_waits,
        alerts,
    };

    let roadmap_degraded = status_report.roadmap.as_ref().is_some_and(|rm| {
        rm.roadmap_health == RoadmapHealth::Invalid
            || matches!(rm.status_health, StatusHealth::Stale | StatusHealth::Broken)
    });
    let health = if summary.blockers_total > 0
        || summary.works_blocked > 0
        || summary.subjects_blocked > 0
    {
        BoardHealth::Blocked
    } else if summary.milestones_late > 0
        || !unread.is_empty()
        || uncounted_private > 0
        || summary.overdue_waits > 0
        || summary.alerts.total > 0
        || roadmap_degraded
        || !status_report.examined
    {
        BoardHealth::Degraded
    } else {
        BoardHealth::Ok
    };

    Ok(BoardReport {
        as_of,
        repository: place.here,
        health,
        summary,
        works,
        milestones,
        subjects,
        directives,
        blockers,
        unlinked_works,
        timeline,
        unread,
        uncounted_private,
        stages: raw_extras.stages,
        layers: status_extras.as_ref().and_then(|e| e.layers.clone()),
        rows: status_extras.as_ref().and_then(|e| e.rows.clone()),
        questions_waiting: status_extras
            .as_ref()
            .and_then(|e| e.questions_waiting.clone()),
    })
}

/// Concise human-readable output for `canon board`.
fn print_human(report: &BoardReport) {
    println!(
        "board {} [{}]  as of {}",
        report.repository,
        report.health.as_str(),
        report.as_of
    );
    let s = &report.summary;
    println!(
        "  works: {} open ({} blocked), {} closed / {} total",
        s.works_open, s.works_blocked, s.works_closed, s.works_total
    );
    println!(
        "  milestones: {} done, {} late / {} total",
        s.milestones_done, s.milestones_late, s.milestones_total
    );
    println!(
        "  subjects: {} total ({} blocked)  directives: {} open / {} total  blockers: {}",
        s.subjects_total,
        s.subjects_blocked,
        s.directives_open,
        s.directives_total,
        s.blockers_total
    );
    if report.uncounted_private > 0 {
        println!("  private works not counted: {}", report.uncounted_private);
    }
    if !report.unread.is_empty() {
        println!("  unread sources ({}):", report.unread.len());
        for item in &report.unread {
            println!("    - {}: {}", item.name, item.reason);
        }
    }
    if !report.blockers.is_empty() {
        println!("  blockers ({}):", report.blockers.len());
        for blocker in report.blockers.iter().take(10) {
            println!(
                "    - [{} {}] {}: {}",
                blocker.source, blocker.id, blocker.kind, blocker.summary
            );
        }
    }
    if !report.milestones.is_empty() {
        println!("  milestones:");
        for m in &report.milestones {
            let mut flags = Vec::new();
            if m.late {
                flags.push("late");
            }
            if m.partial {
                flags.push("partial");
            }
            let suffix = if flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", flags.join(", "))
            };
            println!(
                "    - {} ({}) {}  remaining={}{}",
                m.id,
                m.title,
                m.state.as_str(),
                m.remaining,
                suffix
            );
        }
    }
}

pub(crate) fn run(args: &BoardArgs) -> u8 {
    match build(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("board", &report);
                return 0;
            }
            print_human(&report);
            0
        }
        Err(e) => e.emit("canon board", args.json),
    }
}
