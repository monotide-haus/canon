//! `canon board`: single-answer product board reading from one repository snapshot (`canon-0-75-board` F1 & F2).

mod delta;
mod helpers;
mod portfolio;
mod types;

pub(crate) use delta::parse_since;
pub use delta::{parse_since_arg, parse_since_shape_only};
pub(crate) use portfolio::{PortfolioBuilder, print_portfolio_human};
pub use types::*;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use canon_gate::spec_coverage::{change_subjects, latest_subjects};
use canon_gate::{GateContext, GateCtx};
use canon_model::work_event::{Deliverable, WaitKind, WorkState};
use canon_model::{ChangeDecision, ChangeId, SubjectStatus, WorkContent};
use canon_policy::SchemaRegistry;
use chrono::{DateTime, NaiveDate, Utc};

use self::helpers::{
    BoardWorkLookup, ChangeMeta, build_design, build_subjects, collect_live_changes,
    has_unverified_target, held_closed, is_work_held_up, push_unread, quiet_bucket, read_git_tags,
    read_milestone_events, read_raw_roadmap_extras, resolve_roadmap_path, standing_block_targets,
};
use crate::cli::top::BoardArgs;
use crate::cli_error::{CliError, CliErrorExt as _, refused};
use crate::context::resolve_repo_root;
use crate::directives::DirectiveState;
use crate::items::{Lines, States};
use crate::roadmap::count::{
    ChangeSeen, Judgement, Known, MilestoneState, Tree, Unread, counted_items, judge,
};
use crate::roadmap::cpm::{self, CpmMilestoneInput};
use crate::roadmap::status_check::read_status_extras;
use crate::roadmap::{RoadmapHealth, StatusHealth, load_roadmap_section, milestones};
use crate::works::compare::ItemRef;
use crate::works::items::Items;
use crate::works::list::{BoardWorkRow, all_for_board, overdue};
use crate::works::place::{self, Place};
use crate::works::{notices, view};

/// Maximum number of recent timeline entries included in a board snapshot.
const TIMELINE_LIMIT: usize = 50;

/// Assemble the single-snapshot board report for `args`.
fn build(args: &BoardArgs) -> Result<BoardReport, CliError> {
    let repo = resolve_repo_root(&args.repo);
    build_for_repo(&repo, &args.directives, args.since.as_deref())
}

/// Assemble a single-repository board report for an explicit repository path.
pub(crate) fn build_for_repo(
    repo: &std::path::Path,
    directives_arg: &[String],
    since_arg: Option<&str>,
) -> Result<BoardReport, CliError> {
    crate::directives::check_numbers("/directives", directives_arg)?;

    let now = Utc::now();
    let today = now.date_naive();
    let as_of = view::time(now);

    // Single snapshot read of items, works DB, item states, ledger status, and roadmap.
    let (items, left_out) = Items::read_apart(repo)?;
    let mut place = Place::with_items(repo, &items, &left_out)?;
    place.items = items;

    let states = States::of(repo, &place.items, Lines::read(repo)?, Some(&place))?;
    let work_rows = all_for_board(&place)?;
    let hidden_count = work_rows.iter().filter(|row| row.found.hidden).count();
    let uncounted_private = states.private_not_counted.max(hidden_count);

    let status_report = crate::status::resolve_for_status(repo);
    let gate_ctx = GateContext::load(GateCtx::from_repo(repo), &SchemaRegistry::load(), now).ok();

    let roadmap_section = load_roadmap_section(repo)?;
    let roadmap_path =
        resolve_roadmap_path(repo, roadmap_section.as_ref().map(|sec| sec.path.as_path()));
    let raw_extras = read_raw_roadmap_extras(repo, &roadmap_path);
    let milestones_doc = milestones::roadmap(repo)?.unwrap_or_default();
    let (milestone_events, milestone_event_unread) = read_milestone_events(repo);
    let held_up = standing_block_targets(&place, now)?;

    let since_dt = match since_arg {
        Some(raw) => {
            let spec = delta::parse_since(raw)
                .map_err(|msg| refused("INPUT_INVALID", msg).field("/since"))?;
            Some(spec.resolve(now))
        }
        None => None,
    };

    // Optional status file pass-through (`layers`, `rows`, `questionsWaiting`).
    let status_extras = roadmap_section
        .as_ref()
        .and_then(|sec| sec.status_path.as_deref())
        .and_then(|status_path| read_status_extras(repo, status_path));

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
    for item in milestone_event_unread {
        push_unread(&mut unread, &mut unread_seen, item);
    }

    // Collect every directive number referenced by works, milestones, or `--directives`.
    let mut directive_numbers: BTreeSet<String> = BTreeSet::new();
    for number in directives_arg {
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
            let read = crate::directives::read::read(repo, numbers_ref.iter().copied())?;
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
                    DirectiveState::NeedsVerification => summary.needs_verification += 1,
                    DirectiveState::Standing => summary.standing += 1,
                    DirectiveState::Merged => summary.merged += 1,
                    DirectiveState::Released => summary.released += 1,
                    DirectiveState::Deployed => summary.deployed += 1,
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

    // Build BoardWork rows, unlinked open works, off-roadmap works, and timeline events.
    let mut works = Vec::with_capacity(work_rows.len());
    let mut unlinked_works: Vec<String> = Vec::new();
    let mut off_roadmap_works: Vec<String> = Vec::new();
    let mut timeline: Vec<BoardTimelineEvent> = Vec::new();
    let mut milestone_works: HashMap<String, Vec<String>> = HashMap::new();
    let mut blocked_work_ids: HashSet<String> = HashSet::new();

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
        let receiver = found.work.receiver().map(str::to_string);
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
        let results = line.results.clone();
        let opened_at = view::opened_at(found);
        let moved_dt = found.work.moved_at();
        let moved_at = moved_dt.map(view::time);
        let closed_at = found
            .work
            .end()
            .filter(|e| e.state == WorkState::Closed)
            .map(|e| view::time(e.at));
        let closed_by = found.work.end().and_then(|e| match &e.event.content {
            WorkContent::Close(_) => Some(e.event.envelope.actor.agent_id.clone()),
            _ => None,
        });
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
                    let work_ref = if found.repository == place.here {
                        found.id.clone()
                    } else {
                        format!("{}:{}", found.repository, found.id)
                    };
                    let entry = milestone_works.entry(m.id.clone()).or_default();
                    if !entry.contains(&work_ref) {
                        entry.push(work_ref);
                    }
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
        } else if let Some(at) = &moved_at
            && opened_at.as_deref() != Some(at.as_str())
        {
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

        let off_roadmap = found
            .work
            .off_roadmap()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_string);

        if state == WorkState::Open {
            let own_blocked = standing_waits.iter().any(|w| w.kind != "block")
                || !open_asks.is_empty()
                || overdue_waits.iter().any(|w| w.kind != "block");
            if own_blocked || is_work_held_up(found, &held_up) {
                blocked_work_ids.insert(found.id.clone());
            }
            if work_milestones.is_empty() {
                if off_roadmap.is_some() {
                    off_roadmap_works.push(found.id.clone());
                } else {
                    unlinked_works.push(found.id.clone());
                }
            }
        }

        works.push(BoardWork {
            id: found.id.clone(),
            state: state.as_str().to_string(),
            kind,
            title,
            repository: Some(found.repository.clone()),
            asked_by,
            receiver,
            for_repos,
            code,
            results,
            refs,
            opened_at,
            moved_at,
            closed_at,
            closed_by,
            holder,
            claimed_at,
            checkpoint_at,
            open_asks,
            milestones: work_milestones,
            off_roadmap,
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
        let live = collect_live_changes(repo, ctx);
        let named: BTreeSet<ChangeId> = milestones_doc
            .iter()
            .flat_map(|m| &m.links.changes)
            .filter(|c| live.contains(*c))
            .filter_map(|c| ChangeId::parse(c).ok())
            .collect();
        let shipped = crate::change_state::shipped_of_many(repo, ctx, &named);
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
                        if brief.change.as_deref() == Some(cid.as_str())
                            && let Some(approval) = &brief.approval
                            && let Some(tok) = crate::brief::approved_at_token(approval)
                        {
                            approved_at = Some(tok.to_string());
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
        let lookup = BoardWorkLookup::new(&place, now, held_up);
        let (held, closed) = held_closed(&place)?;
        let every_work_read = (place::is_told() || !crate::served::served())
            && place
                .covered
                .iter()
                .all(|h| h.readable && h.not_ready.is_none())
            && states.not_compared.is_empty();
        let needs_tags = milestones_doc.iter().any(|m| m.links.release.is_some());
        let tags = read_git_tags(repo, needs_tags);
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

        let direct_by_milestone = milestones::direct_works_by_milestone(&place)?;
        let effective_links: Vec<_> = milestones_doc
            .iter()
            .map(|m| {
                let mut links = m.links.clone();
                if let Some(direct) = direct_by_milestone.get(&m.id) {
                    for work_ref in direct {
                        if !links.works.contains(work_ref) {
                            links.works.push(work_ref.clone());
                        }
                    }
                }
                links
            })
            .collect();

        let judgements: Vec<Judgement> = effective_links
            .iter()
            .map(|links| judge(links, &known))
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

        let mut work_closed_at: HashMap<String, DateTime<Utc>> = HashMap::new();
        for w in &works {
            let Some(dt) = w
                .closed_at
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc))
            else {
                continue;
            };
            if w.repository.as_deref().is_none_or(|r| r == place.here) {
                work_closed_at.insert(w.id.clone(), dt);
            }
            if let Some(repo_name) = &w.repository {
                work_closed_at.insert(format!("{repo_name}:{}", w.id), dt);
            }
        }

        let mut built = Vec::with_capacity(milestones_doc.len());
        for ((milestone, eff_links), judgement) in
            milestones_doc.iter().zip(&effective_links).zip(judgements)
        {
            let ev_summary = milestone_events.get(&milestone.id);
            let extra = raw_extras.milestones.get(&milestone.id);
            let target = ev_summary
                .and_then(|s| s.latest_target)
                .map(|d| d.format("%Y-%m-%d").to_string())
                .or_else(|| extra.and_then(|e| e.target.clone()));
            let owner = extra.and_then(|e| e.owner.clone());
            let priority = extra.and_then(|e| e.priority.clone());
            let stage = extra.and_then(|e| e.stage.clone());
            let lacks = extra.and_then(|e| e.lacks.clone());
            let late = judgement.state != MilestoneState::Done
                && target
                    .as_deref()
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                    .is_some_and(|d| d < today);
            let has_work_or_item_links = !eff_links.items.is_empty()
                || !eff_links.works.is_empty()
                || !eff_links.chains.is_empty();
            let partial = !judgement.not_read.is_empty()
                || judgement.closed_repositories.is_some()
                || (uncounted_private > 0 && has_work_or_item_links);
            let unfinished_depends_on: Vec<String> = milestone
                .depends_on
                .iter()
                .filter(|id| !done_ids.contains(id.as_str()))
                .cloned()
                .collect();

            // Linked work IDs (from membership + explicit/direct links.works / links.chains).
            let mut work_ids: Vec<String> = milestone_works
                .get(&milestone.id)
                .cloned()
                .unwrap_or_default();
            for name in eff_links.works.iter().chain(&eff_links.chains) {
                if let Some(seen) = lookup.get(name) {
                    let work_ref = if name.contains(':') {
                        name.clone()
                    } else {
                        seen.id
                    };
                    if !work_ids.contains(&work_ref) {
                        work_ids.push(work_ref);
                    }
                }
            }

            // Build typed links.
            let mut links = Vec::new();
            for item_ref in &eff_links.items {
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
            for wref in &eff_links.works {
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

            let done_dt = if judgement.state == MilestoneState::Done {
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
                for item_ref in &eff_links.items {
                    let parsed = ItemRef::parse(item_ref, &place.here);
                    if parsed.repository == place.here
                        && let Some(dt) = states.built_at(&parsed.item)
                    {
                        consider(dt);
                    }
                }
                for item_id in counted_items(&eff_links.items, &known).0 {
                    if let Some(dt) = states.built_at(&item_id) {
                        consider(dt);
                    }
                }
                for sref in &milestone.links.canon {
                    if let Some(&dt) = subject_shipped_at.get(sref) {
                        consider(dt);
                    }
                }
                for ch_ref in &milestone.links.changes {
                    if let Some(subj) = change_meta.get(ch_ref).and_then(|m| m.subject.as_deref())
                        && let Some(&dt) = subject_shipped_at.get(subj)
                    {
                        consider(dt);
                    }
                }
                if let Some(rel) = &milestone.links.release {
                    let tag = format!("{}{}", rel.tag_prefix, rel.version);
                    if let Some(Some(dt)) = tags.as_ref().and_then(|m| m.get(&tag)) {
                        consider(*dt);
                    }
                }
                latest
            } else {
                None
            };
            let done_at = done_dt.map(view::time);

            let declared_health = ev_summary.and_then(|s| s.declared_health);
            let reschedule_count = ev_summary.map_or(0, |s| s.reschedule_count);
            let target_date = target
                .as_deref()
                .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
            let retroactive_target = judgement.state == MilestoneState::Done
                && done_dt.is_some_and(|done| {
                    ev_summary.is_some_and(|s| {
                        s.first_target_set_at.is_some_and(|at| at > done)
                            || s.latest_target_at.is_some_and(|at| at > done)
                    })
                });
            let on_time = if judgement.state == MilestoneState::Done && !retroactive_target {
                match (done_dt, target_date) {
                    (Some(done), Some(t)) => Some(done.date_naive() <= t),
                    _ => None,
                }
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
                declared_health,
                reschedule_count,
                retroactive_target,
                on_time,
                on_critical_path: false,
                total_float_days: None,
                free_float_days: None,
                computed_risk: None,
                root_blockers: Vec::new(),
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
        let cpm_inputs: Vec<CpmMilestoneInput> = built
            .iter()
            .map(|m| CpmMilestoneInput {
                id: m.id.clone(),
                state: m.state,
                target: m
                    .target
                    .as_deref()
                    .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()),
                done_at: m
                    .done_at
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| d.with_timezone(&Utc)),
                depends_on: m.depends_on.clone(),
                blockers: m.blockers.clone(),
                declared_health: m.declared_health,
                late: m.late,
            })
            .collect();
        let mut cpm_map = cpm::analyze(&cpm_inputs, today);
        for m in &mut built {
            if let Some(metrics) = cpm_map.remove(&m.id) {
                m.on_critical_path = metrics.on_critical_path;
                m.total_float_days = metrics.total_float_days;
                m.free_float_days = metrics.free_float_days;
                m.computed_risk = Some(metrics.computed_risk);
                m.root_blockers = metrics.root_blockers;
            }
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
    let mut waits_by_kind = BoardWaitKindSummary::default();
    let mut works_open = 0usize;
    let mut works_blocked = 0usize;
    let mut works_closed = 0usize;
    let mut open_asks = 0usize;
    let mut overdue_waits = 0usize;
    let mut overdue_due = 0usize;
    for w in &works {
        match w.state.as_str() {
            "open" => {
                works_open += 1;
                if blocked_work_ids.contains(&w.id) {
                    works_blocked += 1;
                }
                for wait in &w.waits {
                    if wait.kind == "wait" {
                        match wait.wait_kind.unwrap_or(WaitKind::Other) {
                            WaitKind::Due => waits_by_kind.due += 1,
                            WaitKind::Work => waits_by_kind.work += 1,
                            WaitKind::Release => waits_by_kind.release += 1,
                            WaitKind::Window => waits_by_kind.window += 1,
                            WaitKind::Person => waits_by_kind.person += 1,
                            WaitKind::DeployWindow => waits_by_kind.deploy_window += 1,
                            WaitKind::Other => waits_by_kind.other += 1,
                        }
                    }
                }
            }
            "closed" => works_closed += 1,
            _ => {}
        }
        open_asks += w.open_asks.len();
        overdue_waits += w.overdue.len();
        overdue_due += w
            .overdue
            .iter()
            .filter(|wait| wait.kind == "wait" && wait.wait_kind == Some(WaitKind::Due))
            .count();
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
    alerts.unestimated_open = work_rows
        .iter()
        .filter(|row| {
            !row.found.hidden
                && row.found.state() == WorkState::Open
                && row
                    .found
                    .work
                    .opening()
                    .and_then(|(_, o)| o.estimate_raw_min)
                    .is_none()
        })
        .count();
    alerts.total = alerts.unverified_link
        + alerts.unknown_activity
        + alerts.empty_evidence_close
        + alerts.directive_backref_missing;

    let milestones_done = milestones
        .iter()
        .filter(|m| m.state == MilestoneState::Done)
        .count();
    let milestones_late = milestones.iter().filter(|m| m.late).count();
    let milestones_unknown = milestones
        .iter()
        .filter(|m| m.state == MilestoneState::Unknown)
        .count();
    let milestones_on_time = milestones
        .iter()
        .filter(|m| m.on_time == Some(true))
        .count();
    let milestones_on_time_judged = milestones.iter().filter(|m| m.on_time.is_some()).count();
    let milestones_missing_target = milestones
        .iter()
        .filter(|m| m.state != MilestoneState::Done && m.target.is_none())
        .count();
    let milestones_retroactive_target = milestones.iter().filter(|m| m.retroactive_target).count();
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
        milestones_unknown,
        milestones_on_time,
        milestones_on_time_judged,
        milestones_missing_target,
        milestones_retroactive_target,
        subjects_total: subjects.len(),
        subjects_blocked,
        directives_total: directives.summary.total,
        directives_open: directives.summary.open,
        blockers_total: blockers.len(),
        unlinked_works: unlinked_works.len(),
        off_roadmap_works: off_roadmap_works.len(),
        open_asks,
        overdue_waits,
        overdue_due,
        waits_by_kind,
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

    let stale_threshold_hours = roadmap_section
        .as_ref()
        .and_then(|sec| sec.stale_ask_hours)
        .unwrap_or(delta::DEFAULT_STALE_ASK_HOURS);
    let stale_asks = delta::compute_stale_asks(&work_rows, now, stale_threshold_hours);
    let (board_delta, burnup) = match since_dt {
        Some(since) => {
            let (d, b) = delta::compute_delta_and_burnup(
                since,
                now,
                &work_rows,
                &milestones,
                &milestone_events,
            );
            (Some(d), Some(b))
        }
        None => (None, None),
    };
    let hot_sheet =
        delta::compute_hot_sheet(&summary, &milestones, &stale_asks, board_delta.as_ref());

    let mut daily_map: std::collections::BTreeMap<String, (usize, usize)> =
        std::collections::BTreeMap::new();
    for w in &works {
        if let Some(opened) = w.opened_at.as_deref() {
            let in_window = since_dt.is_none_or(|since| {
                chrono::DateTime::parse_from_rfc3339(opened)
                    .map_or(true, |dt| dt.with_timezone(&chrono::Utc) >= since)
            });
            if in_window && let Some(day) = opened.get(..10) {
                daily_map.entry(day.to_string()).or_default().0 += 1;
            }
        }
        if let Some(closed) = w.closed_at.as_deref() {
            let in_window = since_dt.is_none_or(|since| {
                chrono::DateTime::parse_from_rfc3339(closed)
                    .map_or(true, |dt| dt.with_timezone(&chrono::Utc) >= since)
            });
            if in_window && let Some(day) = closed.get(..10) {
                daily_map.entry(day.to_string()).or_default().1 += 1;
            }
        }
    }
    let daily: Vec<crate::works::report::DailyWorkCount> = daily_map
        .into_iter()
        .map(
            |(date, (opened, closed))| crate::works::report::DailyWorkCount {
                date,
                opened,
                closed,
            },
        )
        .collect();
    let workflow_skips =
        crate::works::closing_query::collect_workflow_skips(&place.repo, since_dt, None);

    let calibration = Some(crate::roadmap::calibration::calibrate_board_works(
        &place.here,
        &work_rows,
    ));
    let (design, unread_commits) = build_design(repo, &place.items.items, &states);
    for out in unread_commits {
        push_unread(&mut unread, &mut unread_seen, out);
    }

    Ok(BoardReport {
        as_of,
        repository: place.here,
        health,
        summary,
        works,
        milestones,
        design,
        subjects,
        directives,
        blockers,
        unlinked_works,
        off_roadmap_works,
        timeline,
        unread,
        uncounted_private,
        stale_asks,
        delta: board_delta,
        burnup,
        calibration,
        hot_sheet,
        daily,
        workflow_skips,
        stages: raw_extras.stages.map(BoardPassthrough),
        layers: status_extras
            .as_ref()
            .and_then(|e| e.layers.clone())
            .map(BoardPassthrough),
        rows: status_extras
            .as_ref()
            .and_then(|e| e.rows.clone())
            .map(BoardPassthrough),
        questions_waiting: status_extras
            .as_ref()
            .and_then(|e| e.questions_waiting.clone())
            .map(BoardPassthrough),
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
    println!("  completed: {}", report.hot_sheet.completed);
    println!("  at risk:   {}", report.hot_sheet.at_risk_or_blocked);
    println!("  decisions: {}", report.hot_sheet.needs_decision);
    let s = &report.summary;
    println!(
        "  works: {} open ({} blocked), {} closed / {} total",
        s.works_open, s.works_blocked, s.works_closed, s.works_total
    );
    println!(
        "  milestones: {} done, {} late, {} unknown / {} total",
        s.milestones_done, s.milestones_late, s.milestones_unknown, s.milestones_total
    );
    if let Some(design) = &report.design {
        println!(
            "  design: {} built ({} whose text changed since, {} whose code alone did), {} partly built, {} being built, {} written only, {} not checked / {} sections",
            design.built,
            design.text_changed_since,
            design.code_changed_since,
            design.partly_built,
            design.in_work,
            design.text_first,
            design.unchecked,
            design.sections
        );
    }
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
    if !args.repos.is_empty() {
        return match portfolio::build_local(args) {
            Ok(report) => {
                crate::json_out::set_repo_unused();
                if args.json {
                    crate::json_out::data("board", &report);
                    return 0;
                }
                print_portfolio_human(&report);
                0
            }
            Err(e) => e.emit("canon board", args.json),
        };
    }
    let result = (|| {
        if let Some(chosen) = crate::fields::choose_output(
            "board",
            Some("BoardReport"),
            crate::cli::fields_text(&args.fields).as_deref(),
            None,
        )? {
            chosen.activate();
        }
        build(args)
    })();
    match result {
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
