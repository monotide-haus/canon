//! `canon milestones list` and `get`, and what `canon roadmap check` looks up of the items and works a roadmap names. The
//! state of an item is what [`States`] says and nothing else; how a milestone follows from it is [`super::count`]'s.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;

use canon_gate::spec_coverage::{change_subjects, latest_subjects};
use canon_gate::GateContext;
use canon_model::work_event::WorkState;
use canon_model::{ChangeId, SubjectStatus};
use canon_policy::SchemaRegistry;
use canon_store::git::GitCall;
use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::count::{
    counted_items, judge, progress_of, ChangeSeen, Counted, Judgement, Known, Left,
    MilestoneProgress, MilestoneState, Tree, Unread, WorkSeen,
};
use super::cpm::{self, CpmMilestoneInput, MilestoneCpm};
use super::document::{self, Milestone};
use super::events::{summarize_by_milestone, MilestoneEventSummary};
use super::{
    collect_live_changes, contained_text, is_design_ref, load_effective_roadmap_section,
    normalize_rel_str, RoadmapUnchecked, DESIGN_PATTERN,
};
use crate::cli::milestones::{MilestoneGetArgs, MilestoneListArgs};
use crate::cli_error::{refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::checked_ctx;
use crate::items::{Fate, Ground, Judged, Lines, Ref, States};
use crate::paging::PageMeta;
use crate::reports::Report;
use crate::works::compare::ItemRef;
use crate::works::db::one_moment;
use crate::works::items::{is_issue, Items, LeftOut};
use crate::works::place::{self, db_error, Place};
use crate::works::report::Wait;
use crate::works::target::may_be_there;
use crate::works::{find, view};

/// One milestone and what its state says.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneLine {
    pub id: String,
    pub title: String,
    pub order: u64,
    pub state: MilestoneState,
    /// Target completion date (`YYYY-MM-DD`), preferring the latest `milestone_event` ledger target over `spec/roadmap.json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Milestone owner declared in `spec/roadmap.json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// What the state was counted from.
    pub counted: Counted,
    /// Conservation-of-total progress breakdown (`done + in_progress + open + deferred + dropped + unverified + unknown == total`).
    pub progress: MilestoneProgress,
    /// The counted works that wait for something or that another work blocks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocked: Vec<String>,
    /// The milestones of `dependsOn` that are not done.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unfinished_depends_on: Vec<String>,
    /// Transitive root blockers computed via CPM from this milestone and its unfinished upstream dependencies.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub root_blockers: Vec<String>,
    /// The works and scenarios of the counted items that nobody has looked at since their meaning changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_looked_at_since: Vec<Ref>,
    /// What could not be read; with one or more the state is `unknown`, and `counted` holds what was read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<Unread>,
    /// How many repositories the caller may not read, when an open work of one of them is about a counted item. The state is
    /// then `unknown`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_repositories: Option<usize>,
}

/// The `milestones list` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneListReport {
    pub milestones: Vec<MilestoneLine>,
    /// How many private works there are that the caller may not read; no state of an item counts them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_not_counted: Option<usize>,
}

impl Report for MilestoneListReport {}

/// The `milestones get` report.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneReport {
    pub milestone: MilestoneLine,
    /// The documents `design` names, each `<path>.md` or `<path>.md#<section>`. They explain it and count for no state.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(inner(pattern(DESIGN_PATTERN)))]
    pub design: Vec<String>,
    /// What is counted and not finished, one by one.
    pub left: Vec<Left>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub private_not_counted: Option<usize>,
}

impl Report for MilestoneReport {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// The items of a repository and the works about them.
struct Named {
    items: Items,
    left_out: Vec<LeftOut>,
    place: Place,
}

impl Named {
    fn read(repo: &Path) -> Result<Named, CliError> {
        let (items, left_out) = Items::read_apart(repo)?;
        let place = Place::with_items(repo, &items, &left_out)?;
        Ok(Named {
            items,
            left_out,
            place,
        })
    }

    /// Whether the works of every repository there is are in the database of this run.
    fn is_every_work_read(&self) -> bool {
        // a server that runs a call it told nothing of the works knows other repositories this run cannot see
        (place::is_told() || !crate::served::served())
            && self
                .place
                .covered
                .iter()
                .all(|held| held.readable && held.not_ready.is_none())
    }
}

/// Whether a stop is in force: nobody ended it, and its time, when it has one, is not over.
fn stands(wait: &Wait) -> bool {
    let until = wait.until.as_deref();
    let until = until.and_then(|until| DateTime::parse_from_rfc3339(until).ok());
    wait.settled.is_none() && until.is_none_or(|until| until > Utc::now())
}

/// The works by the names a roadmap gives them, each read once.
struct Works<'p> {
    place: Option<&'p Place>,
    /// The names standing blocks of other works say they keep from going on.
    held_up: HashSet<String>,
    seen: RefCell<HashMap<String, Option<WorkSeen>>>,
    failed: RefCell<Option<CliError>>,
}

impl<'p> Works<'p> {
    fn new(place: Option<&'p Place>) -> Result<Works<'p>, CliError> {
        let mut held_up = HashSet::new();
        if let Some(place) = place {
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
                let waits = view::waits(&found).into_iter();
                held_up.extend(
                    waits
                        .filter(|wait| wait.kind == "block" && stands(wait))
                        .map(|wait| wait.on),
                );
            }
        }
        Ok(Works {
            place,
            held_up,
            seen: RefCell::default(),
            failed: RefCell::default(),
        })
    }

    fn read(&self, name: &str) -> Result<Option<WorkSeen>, CliError> {
        let Some(place) = self.place else {
            return Ok(None);
        };
        let Some(found) = find::anywhere(place, name)? else {
            return Ok(None);
        };
        let state = found.state();
        let is_waiting = || {
            let mut waits = view::waits(&found).into_iter();
            waits.any(|wait| wait.kind != "block" && stands(&wait))
        };
        let is_held_up = || {
            let former = view::former_ids(&found);
            // a block of another repository names the work with its repository before it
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
            .filter(|item| item.repository == place.here)
            .map(|item| item.item)
            .collect();
        Ok(Some(WorkSeen {
            blocked: state == WorkState::Open && (is_waiting() || is_held_up()),
            repository: (found.repository != place.here).then(|| found.repository.clone()),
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

/// The items of this repository that an open work of a repository the caller may not read is about, and how many such
/// repositories there are. A private work is left out: as in every state, it counts for whoever may write there alone.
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
    let names = serde_json::Value::from(closed.as_slice()).to_string();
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

/// The subjects and changes the milestones `asked` count.
#[derive(Default)]
struct Ledger {
    subjects: HashMap<String, SubjectStatus>,
    changes: BTreeMap<String, ChangeSeen>,
}

impl Ledger {
    fn read(repo: &Path, asked: &[&Milestone]) -> Result<Ledger, CliError> {
        // those that count items have no use for a subject
        let counting = || asked.iter().filter(|held| held.links.items.is_empty());
        if counting().all(|held| held.links.canon.is_empty() && held.links.changes.is_empty()) {
            return Ok(Ledger::default());
        }
        let ctx = GateContext::load(checked_ctx(repo)?, &SchemaRegistry::load(), Utc::now())
            .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
        let subjects = latest_subjects(&ctx)
            .into_iter()
            .map(|subject| (subject.subject_id.as_str().to_string(), subject.status))
            .collect();
        let live = collect_live_changes(repo, &ctx);
        let named: BTreeSet<ChangeId> = counting()
            .flat_map(|held| &held.links.changes)
            .filter(|change| live.contains(*change))
            .filter_map(|change| ChangeId::parse(change).ok())
            .collect();
        let shipped = crate::change_state::shipped_of_many(repo, &ctx, &named);
        let changes = named
            .into_iter()
            .map(|change| {
                let seen = ChangeSeen {
                    shipped: shipped.contains_key(&change),
                    started: change_subjects(&ctx, &change).iter().any(|subject| {
                        matches!(
                            subject.status,
                            SubjectStatus::Building | SubjectStatus::Verifying
                        )
                    }),
                };
                (change.as_str().to_string(), seen)
            })
            .collect();
        Ok(Ledger { subjects, changes })
    }
}

/// Direct milestone-to-work bindings (`WorkOpening.milestones`) indexed for `place.here`, keyed by milestone id.
/// Each entry is a work identifier resolvable by [`find::anywhere`] (`<id>` for local works, `<repo>:<id>` for covered repos).
pub(crate) fn direct_works_by_milestone(
    place: &Place,
) -> Result<HashMap<String, Vec<String>>, CliError> {
    let readable: Vec<&str> = place
        .covered
        .iter()
        .filter(|held| held.readable)
        .map(|held| held.name.as_str())
        .collect();
    if readable.is_empty() {
        return Ok(HashMap::new());
    }
    let readable_json = serde_json::Value::from(readable.as_slice()).to_string();
    let sql = |error: rusqlite::Error| db_error(&error.into());
    let rows: Vec<(String, String, String, bool)> = place
        .db
        .conn()
        .prepare_cached(
            "SELECT work_milestone.milestone, repository.name, work.id, work.private
             FROM work_milestone
             JOIN work ON work.key = work_milestone.work
             JOIN repository ON repository.id = work.repository
             WHERE work_milestone.repository = ?1
               AND repository.name IN (SELECT value FROM json_each(?2))
             ORDER BY work.opened_at ASC, work.key ASC",
        )
        .and_then(|mut stmt| {
            let mapped = stmt.query_map([place.here.as_str(), &readable_json], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
            mapped.collect()
        })
        .map_err(sql)?;
    let mut by_milestone: HashMap<String, Vec<String>> = HashMap::new();
    for (milestone, work_repo, work_id, private) in rows {
        if private && !place.may_write(&work_repo) {
            continue;
        }
        let work_ref = if work_repo == place.here {
            work_id
        } else {
            format!("{work_repo}:{work_id}")
        };
        let entry = by_milestone.entry(milestone).or_default();
        if !entry.contains(&work_ref) {
            entry.push(work_ref);
        }
    }
    Ok(by_milestone)
}

/// The tags of the code; on a canon server, reads `refs/canon/tags` when a code commit is named, else `None`.
fn tags(repo: &Path, asked: &[&Milestone]) -> Result<Option<HashSet<String>>, CliError> {
    if asked.iter().all(|held| held.links.release.is_none()) {
        return Ok(Some(HashSet::new()));
    }
    if crate::served::served() {
        if canon_store::code_commit::named().is_none() {
            return Ok(None);
        }
        let listed = GitCall::new(repo)
            .args([
                "for-each-ref",
                "--format=%(refname:lstrip=3)\t%(creatordate:iso-strict)",
                "refs/canon/tags",
            ])
            .run()
            .map_err(|error| {
                crate::read_cause::repo_error(format!("git cannot list the server tags: {error}"))
            })?;
        return Ok(Some(
            listed
                .stdout_trimmed()
                .lines()
                .filter_map(|line| line.split('\t').next())
                .filter(|tag| !tag.is_empty())
                .map(str::to_string)
                .collect(),
        ));
    }
    let listed = GitCall::new(repo)
        .args(["for-each-ref", "--format=%(refname:lstrip=2)", "refs/tags"])
        .run()
        .map_err(|error| {
            crate::read_cause::repo_error(format!("git cannot list the tags: {error}"))
        })?;
    Ok(Some(
        listed
            .stdout_trimmed()
            .lines()
            .map(str::to_string)
            .collect(),
    ))
}

/// The judgement of each of `asked`, in their order, and how many private works no state counted.
fn judge_all(repo: &Path, asked: &[&Milestone]) -> Result<(Vec<Judgement>, usize), CliError> {
    let names_any = asked.iter().any(|held| {
        let links = &held.links;
        !(links.items.is_empty() && links.works.is_empty() && links.chains.is_empty())
    });
    let named = if names_any {
        Some(Named::read(repo)?)
    } else if !asked.is_empty() && repo.join("canon.yaml").exists() {
        Named::read(repo).ok()
    } else {
        None
    };
    let direct_by_milestone = match &named {
        Some(named) => direct_works_by_milestone(&named.place)?,
        None => HashMap::new(),
    };
    let states = match &named {
        Some(named) => Some(States::of(
            repo,
            &named.items,
            Lines::read(repo)?,
            Some(&named.place),
        )?),
        None => None,
    };
    let ledger = Ledger::read(repo, asked)?;
    let tags = tags(repo, asked)?;
    let works = Works::new(named.as_ref().map(|named| &named.place))?;

    let mut unread = Vec::new();
    for out in named.iter().flat_map(|named| &named.left_out) {
        unread.push(Unread {
            name: out.source.clone(),
            reason: out.error.to_string(),
        });
    }
    for out in states.iter().flat_map(|states| &states.not_compared) {
        unread.push(Unread {
            name: match &out.work {
                Some(work) => format!("{}, {work}", out.repository),
                None => out.repository.clone(),
            },
            reason: out.reason.clone(),
        });
    }
    let every_work_read = named.as_ref().is_none_or(Named::is_every_work_read)
        && states
            .as_ref()
            .is_none_or(|states| states.not_compared.is_empty());

    let no_lines = Lines::default();
    let lines = states.as_ref().map_or(&no_lines, States::lines);
    let judged = |id: &str| match &states {
        Some(states) => states.judged(id),
        None => Judged::default(),
    };
    let (held, closed) = match &named {
        Some(named) => held_closed(&named.place)?,
        None => (HashSet::new(), 0),
    };
    let held_closed = |id: &str| {
        // under any id it has or had, as the state looks for its open works
        let is_held = !held.is_empty()
            && (lines.names(id).into_iter())
                .chain(lines.became(id).into_iter().map(|(from, _)| from))
                .any(|name| held.contains(name));
        is_held.then_some(closed)
    };
    let known = Known {
        here: named.as_ref().map_or("", |named| named.place.here.as_str()),
        tree: Tree::of(
            named
                .as_ref()
                .map_or(&[][..], |named| named.items.items.as_slice()),
            named
                .as_ref()
                .is_some_and(|named| named.items.has_issue_source()),
        ),
        lines,
        judged: &judged,
        unread,
        work: &|name| works.get(name),
        every_work_read,
        subject: &|id| ledger.subjects.get(id).copied(),
        change: &|id| ledger.changes.get(id).copied(),
        held_closed: &held_closed,
        has_tag: &|tag| tags.as_ref().map(|tags| tags.contains(tag)),
    };
    // the gate is then asked about what is below the counted items alone
    if let Some(states) = &states {
        let counted: Vec<String> = asked
            .iter()
            .flat_map(|milestone| counted_items(&milestone.links.items, &known).0)
            .collect();
        states.ask(counted.iter().map(String::as_str));
    }
    let judgements = asked
        .iter()
        .map(|milestone| {
            if let Some(direct) = direct_by_milestone.get(&milestone.id) {
                let mut merged = milestone.links.clone();
                for work_ref in direct {
                    if !merged.works.contains(work_ref) {
                        merged.works.push(work_ref.clone());
                    }
                }
                judge(&merged, &known)
            } else {
                judge(&milestone.links, &known)
            }
        })
        .collect();
    if let Some(error) = works.failed.take() {
        return Err(error);
    }
    let private = states.map_or(0, |states| states.private_not_counted);
    Ok((judgements, private))
}

/// The milestones of the roadmap of `repo`, by their order; `None` when there is no file.
pub(crate) fn roadmap(repo: &Path) -> Result<Option<Vec<Milestone>>, CliError> {
    let cfg = load_effective_roadmap_section(repo)?.unwrap_or_default();
    let name = normalize_rel_str(&cfg.path);
    let invalid = |why: String| {
        refused("ROADMAP_INVALID", format!("`{name}` does not read: {why}")).hint(atip::Hint::text(
            "`canon roadmap check` says what is wrong with it",
        ))
    };
    match contained_text(repo, &cfg.path).map_err(invalid)? {
        None => Ok(None),
        Some(read) => {
            let text = read.map_err(|error| invalid(error.to_string()))?;
            document::parse(&text).map(Some).map_err(invalid)
        }
    }
}

/// The ids of `milestones` whose computed state is [`MilestoneState::Done`].
pub(crate) fn done_ids(repo: &Path, milestones: &[Milestone]) -> HashSet<String> {
    let asked: Vec<&Milestone> = milestones.iter().collect();
    let Ok((judgements, _)) = judge_all(repo, &asked) else {
        return HashSet::new();
    };
    asked
        .iter()
        .zip(judgements)
        .filter(|(_, judgement)| judgement.state == MilestoneState::Done)
        .map(|(milestone, _)| milestone.id.clone())
        .collect()
}

fn trimmed_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn effective_target(
    milestone: &Milestone,
    ev_summary: Option<&MilestoneEventSummary>,
) -> Option<String> {
    ev_summary
        .and_then(|summary| summary.latest_target)
        .map(|date| date.format("%Y-%m-%d").to_string())
        .or_else(|| trimmed_non_empty(milestone.target.as_deref()))
}

fn analyze_schedule(
    repo: &Path,
    asked: &[&Milestone],
    judgements: &[Judgement],
) -> (HashMap<String, Option<String>>, HashMap<String, MilestoneCpm>) {
    let milestone_events = summarize_by_milestone(repo);
    let today = Utc::now().date_naive();
    let mut targets = HashMap::with_capacity(asked.len());
    let mut cpm_inputs = Vec::with_capacity(asked.len());
    for (milestone, judgement) in asked.iter().zip(judgements) {
        let ev_summary = milestone_events.get(&milestone.id);
        let target = effective_target(milestone, ev_summary);
        let target_date = target
            .as_deref()
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        let late =
            judgement.state != MilestoneState::Done && target_date.is_some_and(|d| d < today);
        targets.insert(milestone.id.clone(), target);
        cpm_inputs.push(CpmMilestoneInput {
            id: milestone.id.clone(),
            state: judgement.state,
            target: target_date,
            done_at: None,
            depends_on: milestone.depends_on.clone(),
            blockers: judgement.blocked.clone(),
            declared_health: ev_summary.and_then(|s| s.declared_health),
            late,
        });
    }
    let cpm_map = cpm::analyze(&cpm_inputs, today);
    (targets, cpm_map)
}

fn line(
    milestone: &Milestone,
    judgement: Judgement,
    done: &HashSet<&str>,
    target: Option<String>,
    root_blockers: Vec<String>,
) -> (MilestoneLine, Vec<Left>) {
    let unfinished = milestone.depends_on.iter();
    let progress = progress_of(&judgement);
    let line = MilestoneLine {
        id: milestone.id.clone(),
        title: milestone.title.clone(),
        order: milestone.order,
        state: judgement.state,
        target,
        owner: trimmed_non_empty(milestone.owner.as_deref()),
        counted: judgement.counted,
        progress,
        blocked: judgement.blocked,
        unfinished_depends_on: unfinished
            .filter(|id| !done.contains(id.as_str()))
            .cloned()
            .collect(),
        root_blockers,
        not_looked_at_since: judgement.not_looked_at_since,
        not_read: judgement.not_read,
        closed_repositories: judgement.closed_repositories,
    };
    (line, judgement.left)
}

/// The ids of those of `asked` that are done.
fn done<'m>(asked: &[&'m Milestone], judgements: &[Judgement]) -> HashSet<&'m str> {
    asked
        .iter()
        .zip(judgements)
        .filter(|(_, judgement)| judgement.state == MilestoneState::Done)
        .map(|(milestone, _)| milestone.id.as_str())
        .collect()
}

fn list(args: &MilestoneListArgs) -> Result<(MilestoneListReport, PageMeta), CliError> {
    let page = args.page.page();
    crate::paging::resume("milestones list", &page)?;
    let repo = resolve_repo_root(&args.repo);
    let milestones = roadmap(&repo)?.unwrap_or_default();
    let asked: Vec<&Milestone> = milestones.iter().collect();
    let (judgements, private) = judge_all(&repo, &asked)?;
    let done = done(&asked, &judgements);
    let (mut targets, mut cpm_map) = analyze_schedule(&repo, &asked, &judgements);
    let lines = asked
        .iter()
        .zip(judgements)
        .map(|(milestone, judgement)| {
            let target = targets.remove(&milestone.id).flatten();
            let root_blockers = cpm_map
                .remove(&milestone.id)
                .map_or_default(|entry| entry.root_blockers);
            line(milestone, judgement, &done, target, root_blockers).0
        })
        .collect();
    let (milestones, meta) = crate::paging::paginate(
        "milestones list",
        lines,
        |line: &MilestoneLine| line.id.clone(),
        &page,
    )?;
    let report = MilestoneListReport {
        milestones,
        private_not_counted: Some(private).filter(|count| *count > 0),
    };
    Ok((report, meta))
}

/// `None` when the roadmap has no milestone with the id.
fn get(args: &MilestoneGetArgs) -> Result<Option<MilestoneReport>, CliError> {
    let repo = resolve_repo_root(&args.repo);
    let milestones = roadmap(&repo)?.unwrap_or_default();
    let id = args.id.as_str();
    let Some(milestone) = milestones.iter().find(|held| held.id == id) else {
        return Ok(None);
    };
    // Collect the milestone and its transitive local `dependsOn` closure so `unfinishedDependsOn`
    // and CPM `rootBlockers` match `milestones list` and `board`.
    let by_id: HashMap<&str, &Milestone> = milestones
        .iter()
        .map(|held| (held.id.as_str(), held))
        .collect();
    let mut asked = vec![milestone];
    let mut seen: HashSet<&str> = HashSet::from([milestone.id.as_str()]);
    let mut queue: VecDeque<&Milestone> = VecDeque::from([milestone]);
    while let Some(current) = queue.pop_front() {
        for dep in &current.depends_on {
            if let Some(&dep_ms) = by_id.get(dep.as_str()) {
                if seen.insert(dep_ms.id.as_str()) {
                    asked.push(dep_ms);
                    queue.push_back(dep_ms);
                }
            }
        }
    }
    let (judgements, private) = judge_all(&repo, &asked)?;
    let done = done(&asked, &judgements);
    let (mut targets, mut cpm_map) = analyze_schedule(&repo, &asked, &judgements);
    let Some(judgement) = judgements.into_iter().next() else {
        unreachable!("one judgement for each milestone asked for, and the first is this one")
    };
    // an entry of the wrong form is `roadmap check`'s to say
    let design = milestone
        .design
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str())
        .filter(|entry| is_design_ref(entry))
        .map(str::to_string)
        .collect();
    let target = targets.remove(&milestone.id).flatten();
    let root_blockers = cpm_map
        .remove(&milestone.id)
        .map_or_default(|entry| entry.root_blockers);
    let (milestone, left) = line(milestone, judgement, &done, target, root_blockers);
    Ok(Some(MilestoneReport {
        milestone,
        design,
        left,
        private_not_counted: Some(private).filter(|count| *count > 0),
    }))
}

/// What a state was counted from, in one line.
fn counted_text(counted: &Counted) -> String {
    match counted {
        Counted::Items(sum) => format!(
            "{} item(s) named = {} built + {} in work + {} open + {} deferred + {} dropped + {} nothing to build",
            sum.named, sum.built, sum.in_work, sum.open, sum.deferred, sum.dropped, sum.note
        ),
        Counted::Works { named, finished } => format!("{finished} of {named} work(s) closed"),
        Counted::Subjects { named, shipped } => {
            format!("{shipped} of {named} subject(s) and change(s) shipped")
        }
        Counted::Release { tag, exists } => format!(
            "counted by its release alone: the tag {tag} is {}there",
            if *exists { "" } else { "not " }
        ),
        Counted::Nothing => "there is nothing to count".to_string(),
    }
}

fn say(line: &MilestoneLine) {
    println!("{}  {}  {}", line.id, line.title, line.state.as_str());
    let meta: Vec<String> = [
        line.target.as_deref().map(|t| format!("target: {t}")),
        line.owner.as_deref().map(|o| format!("owner: {o}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !meta.is_empty() {
        println!("  {}", meta.join("  "));
    }
    println!("  {}", counted_text(&line.counted));
    if !line.blocked.is_empty() {
        println!("  blocked: {}", line.blocked.join(", "));
    }
    if !line.unfinished_depends_on.is_empty() {
        println!(
            "  depends on unfinished: {}",
            line.unfinished_depends_on.join(", ")
        );
    }
    if !line.root_blockers.is_empty() {
        println!("  root blockers: {}", line.root_blockers.join(", "));
    }
    if !line.not_looked_at_since.is_empty() {
        println!(
            "  not looked at since it changed: {}",
            line.not_looked_at_since.len()
        );
    }
    if !line.not_read.is_empty() {
        println!("  not read: {}", line.not_read.len());
        for unread in &line.not_read {
            println!("    {}: {}", unread.name, unread.reason);
        }
    }
    if let Some(closed) = line.closed_repositories {
        println!(
            "  {closed} repositories you may not read; an open work of one is about a counted item"
        );
    }
}

fn ground_text(ground: &Ground) -> String {
    match ground {
        Ground::Line { id, event, until } => match until {
            Some(until) => format!("{event} until {until} (line {id})"),
            None => format!("{event} (line {id})"),
        },
        Ground::Work { id, .. } => format!("work {id}"),
        Ground::Retired { source } => format!("retired in `{source}`"),
        Ground::Scenario { id, evidence } => format!("{id} (evidence {evidence})"),
        Ground::Row { work, proof, .. } => format!("row of work {work}: {proof}"),
    }
}

fn left_text(left: &Left) -> String {
    match left {
        Left::Item {
            id, state, grounds, ..
        } => {
            let grounds: Vec<String> = grounds.iter().map(ground_text).collect();
            format!("{id}  {}  {}", state.as_str(), grounds.join(", "))
                .trim_end()
                .to_string()
        }
        Left::Work { id, title, .. } => {
            format!("work {id}  {}", title.as_deref().unwrap_or_default())
        }
        Left::Subject { id, status } => format!("subject {id}  {status:?}").to_lowercase(),
        Left::Change { id } => format!("change {id}"),
        Left::Release { tag } => format!("tag {tag}"),
    }
}

pub(crate) fn run_list(args: &MilestoneListArgs) -> u8 {
    match list(args) {
        Ok((report, meta)) => {
            if args.json {
                crate::json_out::data_with_meta("milestones list", &report, meta.to_json());
                return 0;
            }
            for line in &report.milestones {
                say(line);
            }
            if report.milestones.is_empty() {
                println!("no milestone");
            }
            if let Some(line) = meta.human_line() {
                println!("{line}");
            }
            if let Some(count) = report.private_not_counted {
                println!("{count} private work(s) you may not read are not counted");
            }
            0
        }
        Err(e) => e.emit("canon milestones list", args.json),
    }
}

pub(crate) fn run_get(args: &MilestoneGetArgs) -> u8 {
    match get(args) {
        Ok(Some(report)) => {
            if args.json {
                crate::json_out::data("milestones get", &report);
                return 0;
            }
            say(&report.milestone);
            for entry in &report.design {
                println!("  design: {entry}");
            }
            for left in &report.left {
                println!("  left: {}", left_text(left));
            }
            if let Some(count) = report.private_not_counted {
                println!("{count} private work(s) you may not read are not counted");
            }
            0
        }
        // said here: `list` answers no such code
        Ok(None) => refused(
            "MILESTONE_NOT_FOUND",
            format!("there is no milestone `{}`", args.id),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "`canon milestones list` shows the milestones there are",
        ))
        .emit("canon milestones get", args.json),
        Err(e) => e.emit("canon milestones get", args.json),
    }
}

/// An id a roadmap names, with its place in the document.
pub(crate) struct Mention {
    pub(crate) pointer: String,
    pub(crate) name: String,
}

/// Why an id of `links.items` or `links.works` is none.
pub(crate) struct Missing {
    pub(crate) code: &'static str,
    pub(crate) pointer: String,
    pub(crate) message: String,
}

/// Which of the named items and works are none, and which works were not looked up. An item whose line or retired mark
/// leads to items that are there, or drops it, is there. Of an item of a repository that may not be read, nothing is said.
/// A work that is not found is none only where a server read every repository.
///
/// # Errors
/// The items, the lines or the works cannot be read.
pub(crate) fn missing(
    repo: &Path,
    items: &[Mention],
    works: &[Mention],
) -> Result<(Vec<Missing>, Vec<RoadmapUnchecked>), CliError> {
    let named = Named::read(repo)?;
    let lines = Lines::read(repo)?.marked(&named.items);
    let here: HashSet<&str> = named
        .items
        .items
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let is_there = |id: &str| here.contains(id) || matches!(lines.fate(id), Fate::Dropped { .. });
    // an issue of the git host is not missing: nobody can look it up
    let is_of_host = |id: &str| is_issue(id) && !named.items.has_issue_source();
    let none = |id: &str| {
        let source = id.split('#').next().unwrap_or_default();
        match named.left_out.iter().find(|held| held.source == source) {
            Some(held) => format!("its source does not read: {}", held.error),
            None => "there is no such item".to_string(),
        }
    };
    let mut missing = Vec::new();
    for mention in items {
        let item = ItemRef::parse(&mention.name, &named.place.here);
        let id = item.item.as_str();
        let why = if item.repository == named.place.here {
            match lines.fate(id) {
                Fate::Dropped { .. } => None,
                Fate::Unknown => Some("the lines about it lead back to where they began".into()),
                Fate::Here => (!here.contains(id) && !is_of_host(id)).then(|| none(id)),
                Fate::Same(to) | Fate::Became(to) => (!here.contains(to.as_str()))
                    .then(|| format!("it is `{to}` now, and {}", none(&to))),
                Fate::Split(parts) => (parts.iter().find(|part| !is_there(part)))
                    .map(|part| format!("`{part}` is a part of it, and {}", none(part))),
            }
        } else {
            (!may_be_there(&named.place, &item)?).then(|| "there is no such item".to_string())
        };
        if let Some(why) = why {
            missing.push(Missing {
                code: "ROADMAP_UNKNOWN_ITEM",
                pointer: mention.pointer.clone(),
                message: format!("linked item `{}`: {why}", mention.name),
            });
        }
    }
    let is_each_read = named.place.served && named.is_every_work_read();
    let mut not_checked = Vec::new();
    for mention in works {
        if find::anywhere(&named.place, &mention.name)?.is_some() {
            continue;
        }
        if is_each_read {
            missing.push(Missing {
                code: "ROADMAP_UNKNOWN_WORK",
                pointer: mention.pointer.clone(),
                message: format!("linked work `{}`: no one work has this id", mention.name),
            });
        } else {
            not_checked.push(RoadmapUnchecked {
                path: mention.pointer.clone(),
                message: format!(
                    "linked work `{}`: not checked, since not the works of every repository were read",
                    mention.name
                ),
            });
        }
    }
    Ok((missing, not_checked))
}
