//! Helper lookups, milestone event readers, and roadmap/work/subject builders for `canon board`.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use canon_gate::GateContext;
use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
use canon_model::work_event::WorkState;
use canon_model::{
    ChangeDecision, MilestoneContent, MilestoneEvent, MilestoneHealth, RecordKind, paths,
};
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize as _;
use serde_json::Value;

use super::types::{BoardDesign, BoardDesignSection, BoardSubject};
use crate::cli_error::CliError;
use crate::items::{Fate, Lines, States};
use crate::roadmap::count::{ChangeSeen, Unread, WorkSeen};
use crate::roadmap::{DEFAULT_CANON_ROADMAP_PATH, contained_text};
use crate::status::{StatusReport, SubjectSummary};
use crate::works::compare::{DIRECTIVE, ItemRef};
use crate::works::db::one_moment;
use crate::works::items::design::Progress;
use crate::works::items::{Item, Items, is_issue};
use crate::works::place::{Place, db_error};
use crate::works::report::Wait;
use crate::works::{find, view};

/// How the design among `items` and what is built of it stand, and what could not be read for it; no board without a section
/// that is to be built.
pub(crate) fn build_design(
    repo: &Path,
    items: &[Item],
    states: &States,
) -> (Option<BoardDesign>, Vec<Unread>) {
    let mut designs = states.designs(repo, items);
    let mut board = BoardDesign::default();
    for item in items {
        let Some(design) = designs.sections.remove(&item.id) else {
            continue;
        };
        board.sections += 1;
        match design.progress {
            Progress::Built => {
                board.built += 1;
                if !design.text_ahead.is_empty() {
                    board.text_changed_since += 1;
                } else if !design.code_changed.is_empty() {
                    board.code_changed_since += 1;
                }
            }
            Progress::PartlyBuilt => board.partly_built += 1,
            Progress::InWork => board.in_work += 1,
            Progress::TextFirst => board.text_first += 1,
            Progress::Unchecked => board.unchecked += 1,
        }
        if design.is_out_of_step() {
            board.out_of_step.push(BoardDesignSection {
                id: item.id.clone(),
                title: item.title.clone(),
                path: item.path.clone(),
                line: item.line,
                design,
            });
        }
    }
    let unread = designs.not_compared.into_iter().map(|out| Unread {
        name: out.repository,
        reason: out.reason,
    });
    ((board.sections > 0).then_some(board), unread.collect())
}

/// Optional metadata read directly from the raw roadmap JSON document for each milestone.
/// Does not read manual `doneAt`; completion timestamps are derived from closed works, shipped
/// subjects, and release tags.
#[derive(Debug, Default)]
pub(crate) struct RawMilestoneExtra {
    pub(crate) target: Option<String>,
    pub(crate) owner: Option<String>,
    pub(crate) priority: Option<String>,
    pub(crate) stage: Option<String>,
    pub(crate) lacks: Option<String>,
    pub(crate) directives: Vec<String>,
    pub(crate) specs: Vec<String>,
    pub(crate) statements: Vec<String>,
}

/// Optional top-level and per-milestone metadata read directly from the raw roadmap JSON document.
#[derive(Debug, Default)]
pub(crate) struct RawRoadmapExtras {
    pub(crate) stages: Option<Value>,
    pub(crate) milestones: HashMap<String, RawMilestoneExtra>,
}

/// Summarized append-only `milestone_event` ledger history for one milestone.
#[derive(Debug, Default)]
pub(crate) struct MilestoneEventSummary {
    pub(crate) reschedule_count: usize,
    pub(crate) declared_health: Option<MilestoneHealth>,
    pub(crate) first_target_set_at: Option<DateTime<Utc>>,
    pub(crate) latest_target: Option<NaiveDate>,
    pub(crate) latest_target_at: Option<DateTime<Utc>>,
    pub(crate) events: Vec<MilestoneEvent>,
}

/// Read all `milestone_event` records from the repository's shared ledger and summarize them by
/// `milestone_id`, ordered chronologically by `(at, event_id)`.
pub(crate) fn read_milestone_events(
    repo: &Path,
) -> (HashMap<String, MilestoneEventSummary>, Vec<Unread>) {
    let mut unread = Vec::new();
    let read = match GitTier::new(repo.join(paths::LEDGER_DIR))
        .read_shared(&TierQuery::kind(RecordKind::MilestoneEvent))
    {
        Ok(read) => read,
        Err(error) => {
            unread.push(Unread {
                name: paths::LEDGER_DIR.to_string(),
                reason: error.to_string(),
            });
            return (HashMap::new(), unread);
        }
    };
    for violation in read.violations {
        unread.push(Unread {
            name: violation.subject,
            reason: violation.detail,
        });
    }
    let mut by_milestone: HashMap<String, Vec<MilestoneEvent>> = HashMap::new();
    for record in &read.records {
        match MilestoneEvent::deserialize(&record.0) {
            Ok(event) => {
                by_milestone
                    .entry(event.milestone_id.clone())
                    .or_default()
                    .push(event);
            }
            Err(error) => {
                let id = record.0["event_id"]
                    .as_str()
                    .unwrap_or("milestone_event")
                    .to_string();
                unread.push(Unread {
                    name: id,
                    reason: error.to_string(),
                });
            }
        }
    }

    let mut summaries = HashMap::with_capacity(by_milestone.len());
    for (id, mut events) in by_milestone {
        events.sort_by_key(MilestoneEvent::place);
        let mut summary = MilestoneEventSummary::default();
        for event in &events {
            match &event.content {
                MilestoneContent::TargetSet { target, .. } => {
                    if summary.first_target_set_at.is_none() {
                        summary.first_target_set_at = Some(event.envelope.at);
                    }
                    summary.latest_target = Some(*target);
                    summary.latest_target_at = Some(event.envelope.at);
                }
                MilestoneContent::TargetSlipped { from, to, .. } => {
                    if to > from {
                        summary.reschedule_count += 1;
                    }
                    if summary.first_target_set_at.is_none() {
                        summary.first_target_set_at = Some(event.envelope.at);
                    }
                    summary.latest_target = Some(*to);
                    if to != from || summary.latest_target_at.is_none() {
                        summary.latest_target_at = Some(event.envelope.at);
                    }
                }
                MilestoneContent::TargetPulledIn { to, .. } => {
                    if summary.first_target_set_at.is_none() {
                        summary.first_target_set_at = Some(event.envelope.at);
                    }
                    summary.latest_target = Some(*to);
                    summary.latest_target_at = Some(event.envelope.at);
                }
                MilestoneContent::HealthDeclared { health, .. } => {
                    summary.declared_health = Some(*health);
                }
            }
        }
        summary.events = events;
        summaries.insert(id, summary);
    }
    (summaries, unread)
}

/// Read optional metadata fields (`stages`, and per-milestone `target`, `owner`, `priority`,
/// `stage`, `lacks`, `links.directives/specs/statements`) from the repository's roadmap file when
/// present.
pub(crate) fn read_raw_roadmap_extras(repo: &Path, roadmap_path: &Path) -> RawRoadmapExtras {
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
            directives: Vec::new(),
            specs: Vec::new(),
            statements: Vec::new(),
        };
        let add_strings = |val: Option<&Value>, dest: &mut Vec<String>| {
            if let Some(arr) = val.and_then(Value::as_array) {
                for item in arr {
                    if let Some(s) = item.as_str()
                        && !s.is_empty()
                        && !dest.iter().any(|existing| existing == s)
                    {
                        dest.push(s.to_string());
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
pub(crate) fn resolve_roadmap_path(repo: &Path, section_path: Option<&Path>) -> PathBuf {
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
pub(crate) fn wait_stands(wait: &Wait, now: DateTime<Utc>) -> bool {
    let until = wait
        .until
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));
    wait.settled.is_none() && until.is_none_or(|until| until > now)
}

/// Quiet bucket computed from `moved_at` relative to `now`.
pub(crate) fn quiet_bucket(moved_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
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

/// Collect work IDs currently held up by standing `block` events on any open work in the DB.
pub(crate) fn standing_block_targets(
    place: &Place,
    now: DateTime<Utc>,
) -> Result<HashSet<String>, CliError> {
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
    Ok(held_up)
}

/// Whether `found` is targeted by any standing `block` event recorded in `held_up`.
pub(crate) fn is_work_held_up(found: &find::Found, held_up: &HashSet<String>) -> bool {
    let former = view::former_ids(found);
    std::iter::once(&found.id)
        .chain(&former)
        .any(|id| held_up.contains(id) || held_up.contains(&format!("{}:{id}", found.repository)))
}

/// Works lookup cache for milestone judgement over an already-opened [`Place`].
pub(crate) struct BoardWorkLookup<'p> {
    place: &'p Place,
    now: DateTime<Utc>,
    held_up: HashSet<String>,
    seen: RefCell<HashMap<String, Option<WorkSeen>>>,
    pub(crate) failed: RefCell<Option<CliError>>,
}

impl<'p> BoardWorkLookup<'p> {
    pub(crate) fn new(place: &'p Place, now: DateTime<Utc>, held_up: HashSet<String>) -> Self {
        Self {
            place,
            now,
            held_up,
            seen: RefCell::default(),
            failed: RefCell::default(),
        }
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
        let opening = found.work.opening().map(|(_, opening)| opening);
        let about = opening
            .into_iter()
            .flat_map(|opening| &opening.targets)
            .map(|target| ItemRef::parse(target, &found.repository))
            .filter(|item| item.repository == self.place.here)
            .map(|item| item.item)
            .collect();
        Ok(Some(WorkSeen {
            blocked: state == WorkState::Open
                && (is_waiting() || is_work_held_up(&found, &self.held_up)),
            repository: (found.repository != self.place.here).then(|| found.repository.clone()),
            title: found.work.title().map(str::to_string),
            id: found.id,
            state,
            about,
        }))
    }

    pub(crate) fn get(&self, name: &str) -> Option<WorkSeen> {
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
pub(crate) fn held_closed(place: &Place) -> Result<(HashSet<String>, usize), CliError> {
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
pub(crate) fn collect_live_changes(repo: &Path, ctx: &GateContext) -> BTreeSet<String> {
    let mut live = BTreeSet::new();
    let changes_dir = repo.join(paths::CHANGES_DIR);
    if let Ok(entries) = std::fs::read_dir(&changes_dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|ft| ft.is_dir())
                && let Some(name) = entry.file_name().to_str()
                && !name.is_empty()
                && !name.starts_with('.')
            {
                live.insert(name.to_string());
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
pub(crate) struct ChangeMeta {
    pub(crate) seen: ChangeSeen,
    pub(crate) approved_at: Option<String>,
    pub(crate) ticket: Option<String>,
    pub(crate) subject: Option<String>,
    pub(crate) decision: Option<ChangeDecision>,
}

/// Read git tags in `repo`.
///
/// On a server with a named code commit (`canon_store::code_commit::named().is_some()`), reads
/// mirrored release tags under `refs/canon/tags` instead of returning `None`. Returns `None` on a
/// server without a named code commit or when git tags cannot be listed.
pub(crate) fn read_git_tags(
    repo: &Path,
    needs_tags: bool,
) -> Option<HashMap<String, Option<DateTime<Utc>>>> {
    let (ref_prefix, format) = if crate::served::served() {
        canon_store::code_commit::named()?;
        (
            "refs/canon/tags",
            "--format=%(refname:lstrip=3)\t%(creatordate:iso-strict)",
        )
    } else {
        (
            "refs/tags",
            "--format=%(refname:lstrip=2)\t%(creatordate:iso-strict)",
        )
    };
    if !needs_tags {
        return Some(HashMap::new());
    }
    let out = GitCall::new(repo)
        .args(["for-each-ref", format, ref_prefix])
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
pub(crate) fn has_unverified_target(
    place: &Place,
    items: &Items,
    lines: &Lines,
    targets: &[String],
) -> bool {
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
pub(crate) fn build_subjects(status: &StatusReport) -> Vec<BoardSubject> {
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
pub(crate) fn push_unread(
    dest: &mut Vec<Unread>,
    seen: &mut HashSet<(String, String)>,
    unread: Unread,
) {
    if seen.insert((unread.name.clone(), unread.reason.clone())) {
        dest.push(unread);
    }
}
