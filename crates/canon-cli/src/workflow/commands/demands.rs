//! What the diff itself demands: the changes it touches and the workflows its paths trigger, whether or not an event
//! names them.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::lint::{Level, RuleId};
use canon_model::files::canon_yaml::WorkflowTrigger;
use canon_model::{ChangeId, RecordKind, SubjectStatus, WorkflowEvent};
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};

use super::completion::{WaivedRequirement, change_completion_violations};
use super::progress::StepStatus;
use super::record::Context;
use super::status::change_tags;
use super::tags::{brief_touched_paths, brief_workflow_tag, claimed_paths};
use super::waivers::{valid_waived_triggers, valid_waivers, waived_trigger};
use crate::cli_error::CliError;
use crate::gate::GateTriggerClaim;

/// One field of the record file at `path`, when the file is there and parses.
fn record_field(repo: &Path, path: &str, field: &str) -> Option<String> {
    let text = canon_store::eio::read_to_string(repo.join(path)).ok()?;
    let value = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    Some(value.get(field)?.as_str()?.to_string())
}

/// Candidate changes appearing in `diff_paths` via `.canon/changes/<slug>/...` or
/// `.canon/ledger/kind=workflow_event/...`.
fn change_id_from_ledger_path(repo: &Path, path: &str) -> Option<ChangeId> {
    if let Some(cid) = record_field(repo, path, "change_id").and_then(|s| ChangeId::parse(&s).ok())
    {
        return Some(cid);
    }
    let file_name = path.rsplit('/').next()?;
    let (slug, _) = file_name.split_once('_')?;
    ChangeId::parse(slug).ok()
}

/// The change whose brief or workflow record stands at `path`.
fn change_at(repo: &Path, path: &str) -> Option<ChangeId> {
    if let Some(rest) = path.strip_prefix(".canon/changes/") {
        match rest.split_once('/') {
            Some((slug, "brief.md")) => ChangeId::parse(slug).ok(),
            _ => None,
        }
    } else if path.starts_with(".canon/ledger/kind=workflow_event/") && path.ends_with(".json") {
        change_id_from_ledger_path(repo, path)
    } else {
        None
    }
}

/// The changes the triggers `diff` raises can be asked of when no change is named: none where it raises none.
pub(crate) fn changes_of_diff(repo: &Path, diff: &crate::gate_diff::Diff) -> Vec<ChangeId> {
    // settings that do not read are told by the checks
    let raises = super::define::config(repo).map_or(true, |config| {
        !super::define::matching_triggers(&config.triggers, &diff.paths).is_empty()
    });
    if !raises {
        return Vec::new();
    }
    let found: BTreeSet<ChangeId> = diff
        .paths
        .iter()
        .filter_map(|path| change_at(repo, path))
        .collect();
    found.into_iter().collect()
}

/// What a violation says first of a trigger the `hits` of a range raise: its id, a few of the files, what it requires.
fn raised(trigger: &WorkflowTrigger, hits: &[String]) -> String {
    let sample: Vec<&str> = hits.iter().take(3).map(String::as_str).collect();
    let required: Vec<&str> = trigger
        .require_workflows
        .iter()
        .map(|w| w.0.as_str())
        .collect();
    format!(
        "diff matched workflow trigger `{}` (files: {}) requiring [{}]",
        trigger.id,
        sample.join(", "),
        required.join(", ")
    )
}

/// The violation of a trigger that no change answers.
fn trigger_violation(trigger: &WorkflowTrigger, message: String) -> canon_gate::Violation {
    canon_gate::Violation::new(
        canon_gate::FailureClass::UncoveredCell,
        format!("workflow trigger:{}", trigger.id),
        message,
    )
    .process()
}

/// Says of what a trigger `matched` that the pull request has no open change to ask, and how to link one.
fn no_open_change(matched: &str) -> String {
    format!(
        "{matched}, and no open change is linked to the pull request — link the one that answers it: `canon changes link <change> --url <address>`, with the address of the pull request"
    )
}

/// Whether `canon.yaml` configures at least one file-based workflow trigger (`workflows.triggers`).
///
/// # Errors
/// Fails closed if `canon.yaml` cannot be read or its `workflows:` section is malformed.
pub(crate) fn has_triggers(repo: &Path) -> Result<bool, CliError> {
    super::define::config(repo).map(|config| !config.triggers.is_empty())
}

/// What `range` holds against a pull request no change is linked to: one violation for each trigger it raises. `range` is
/// not read where the repository has no trigger.
///
/// # Errors
/// What the settings or the range refuse with.
pub(crate) fn unlinked_violations(
    repo: &Path,
    range: &str,
) -> Result<Vec<canon_gate::Violation>, CliError> {
    let triggers = super::define::config(repo)?.triggers;
    if triggers.is_empty() {
        return Ok(Vec::new());
    }
    let diff = crate::gate_diff::read(repo, range)?;
    Ok(super::define::matching_triggers(&triggers, &diff.paths)
        .into_iter()
        .map(|(trigger, hits)| {
            let matched = raised(trigger, &hits);
            trigger_violation(trigger, no_open_change(&matched))
        })
        .collect())
}

/// The changes of a diff: those whose brief or workflow records it holds, closed ones left out, and apart from them the
/// ones left out because their subject is shipped, each with that subject.
fn candidate_changes_from_diff(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    diff_paths: &[String],
) -> (Vec<ChangeId>, Vec<(ChangeId, String)>) {
    let mut shipped_changes: BTreeMap<String, String> = BTreeMap::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        if subject.status == SubjectStatus::Shipped {
            for cid in canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject) {
                shipped_changes
                    .entry(cid.as_str().to_string())
                    .or_insert_with(|| subject.subject_id.as_str().to_string());
            }
        }
    }
    let mut new_changes_in_diff: BTreeSet<String> = BTreeSet::new();
    for path in diff_paths {
        if path.starts_with(".canon/ledger/kind=change/")
            && path.ends_with(".json")
            && let Some(cid) = change_id_from_ledger_path(repo, path)
        {
            new_changes_in_diff.insert(cid.as_str().to_string());
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    let mut left_out = Vec::new();
    for path in diff_paths {
        let Some(cid) = change_at(repo, path) else {
            continue;
        };
        if gate_ctx.set_aside.is_closed(&cid) || !seen.insert(cid.as_str().to_string()) {
            continue;
        }
        match shipped_changes.get(cid.as_str()) {
            Some(subject) if !new_changes_in_diff.contains(cid.as_str()) => {
                left_out.push((cid, subject.clone()));
            }
            _ => out.push(cid),
        }
    }
    (out, left_out)
}

pub(crate) fn change_exists_in_repo(repo: &Path, records: &Snapshot, change: &ChangeId) -> bool {
    if repo
        .join(".canon/changes")
        .join(change.as_str())
        .join("brief.md")
        .is_file()
    {
        return true;
    }
    if crate::stores::read_storage(&repo.join("canon.yaml")).is_err() {
        return false;
    }
    records.ledger(RecordKind::Change).is_ok_and(|read| {
        read.records.iter().any(|raw| {
            raw.0.get("change_id").and_then(serde_json::Value::as_str) == Some(change.as_str())
        })
    })
}

/// One change of a pull request as its triggers judge it.
struct Candidate {
    change: ChangeId,
    events: Vec<WorkflowEvent>,
    waived: BTreeSet<String>,
    /// The waivers its completion goes by, one for one pull request included however old: what its brief lists is not
    /// held to these.
    waived_for_brief: BTreeSet<String>,
    /// Finished before the pull request, which records nothing on it: it is asked nothing.
    finished: bool,
    /// Every subject of it is shipped.
    shipped: bool,
    /// The files its brief says are its own ([`claimed_paths`]); `None` when the brief does not read.
    paths: Option<Vec<String>>,
}

/// What a change answers a trigger with.
struct Answer {
    /// What a report calls it.
    what: &'static str,
    /// Whether this pull request recorded any of it.
    new: bool,
    /// When it was given: the newest of the records that make it.
    at: Option<DateTime<Utc>>,
}

/// One change of a pull request before one trigger.
struct Side<'c, 'h> {
    candidate: &'c Candidate,
    answer: Option<Answer>,
    /// Whether the files it lists may leave another change out.
    releases: bool,
    /// Set where its answer is all that keeps it from that.
    stale: Option<Stale<'h>>,
    asked: bool,
}

/// Why an answer is not known to cover the files its change lists.
#[derive(Clone, Copy)]
enum Stale<'h> {
    /// It is older than the first change of this file.
    Older(&'h str),
    /// The dates to compare could not be read.
    Undated,
}

/// What the triggers a pull request fires ask of its changes.
#[derive(Default)]
pub(crate) struct DiffDemands {
    /// The workflows of an unmet trigger, on each change that still owes it.
    pub(crate) forced: BTreeMap<ChangeId, BTreeSet<String>>,
    /// The changes asked for what they started or claim, whatever the others answered.
    pub(crate) own: Vec<ChangeId>,
    /// Every workflow a fired trigger names and a change did not waive: a retired version among them is read again.
    pub(crate) asked: BTreeMap<ChangeId, BTreeSet<String>>,
    /// What the report of a forced step ends with, by change and workflow.
    pub(crate) notes: BTreeMap<ChangeId, BTreeMap<String, String>>,
    /// The unmet triggers no change is left to ask, whatever the policy says of their rule.
    pub(crate) violations: Vec<canon_gate::Violation>,
    pub(crate) waived: Vec<WaivedRequirement>,
    /// The triggers that the `touches` of the briefs left a change out of.
    pub(crate) claims: Vec<GateTriggerClaim>,
}

impl Candidate {
    /// Whether its `touches` names `file`, by the path matching of `touches`.
    fn lists(&self, file: &str) -> bool {
        self.paths.iter().flatten().any(|entry| {
            crate::brief_refs::glob_matches(entry.strip_prefix("./").unwrap_or(entry), file)
        })
    }

    /// The file of `hits` it lists whose first change, by `dates`, is the latest, with that time: an answer older than it
    /// has not seen every file. `None` where one of the files it lists has no date.
    fn last_arrival<'h>(
        &self,
        hits: &'h [String],
        dates: &BTreeMap<String, i64>,
    ) -> Option<(&'h str, i64)> {
        let mut last = None;
        for file in hits.iter().filter(|file| self.lists(file)) {
            let first = *dates.get(file)?;
            if last.is_none_or(|(_, at)| first > at) {
                last = Some((file.as_str(), first));
            }
        }
        last
    }

    /// Whether its own `touches` holds it to `trigger`, whatever a range changes.
    fn held_by_brief(&self, trigger: &WorkflowTrigger) -> bool {
        !self.waived_for_brief.contains(&trigger.id)
            && self
                .paths
                .iter()
                .flatten()
                .any(|path| super::define::trigger_matches_path(trigger, path))
    }
}

/// The changes every subject of which is shipped: what they list leaves no other change out.
fn shipped_only(gate_ctx: &canon_gate::GateContext) -> BTreeSet<ChangeId> {
    let mut every: BTreeMap<ChangeId, bool> = BTreeMap::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        let shipped = subject.status == SubjectStatus::Shipped;
        for change in canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject) {
            *every.entry(change).or_insert(true) &= shipped;
        }
    }
    every
        .into_iter()
        .filter_map(|(change, shipped)| shipped.then_some(change))
        .collect()
}

/// Who of `sides` a trigger raised by the files `hits` is asked of (0.73): every one while one of the files is named by no
/// change whose `touches` may leave others out, else those that name one and those whose brief does not read. Returns the
/// files no such change names.
fn ask<'h>(sides: &mut [Side<'_, '_>], hits: &'h [String]) -> Vec<&'h str> {
    let unlisted: Vec<&str> = hits
        .iter()
        .map(String::as_str)
        .filter(|file| !sides.iter().any(|s| s.releases && s.candidate.lists(file)))
        .collect();
    for side in sides {
        side.asked = !unlisted.is_empty()
            || side.candidate.paths.is_none()
            || hits.iter().any(|file| side.candidate.lists(file));
    }
    unlisted
}

/// The records that settle every step of the `required` workflows as a trigger asks for them (every step selected, a
/// skip only of a step that lets itself be skipped), by workflow; `None` while one is open.
fn steps_answer(
    ctx: &Context<'_>,
    candidate: &Candidate,
    required: &[&str],
) -> Option<Vec<Vec<String>>> {
    let level = ctx.level(&candidate.change).ok()?;
    let mut done = Vec::with_capacity(required.len());
    for workflow in required {
        let effective = ctx.defs.effective.get(*workflow)?;
        let all_steps = super::progress::selected(effective, None);
        let progress = super::progress::covered(
            &ctx.repo,
            &ctx.defs,
            effective,
            &candidate.events,
            level.as_ref(),
            &all_steps,
        );
        let mut records = Vec::new();
        for step in progress.steps {
            match step.status {
                StepStatus::Done | StepStatus::NotNeeded => {}
                StepStatus::Skipped if effective.step(&step.step).is_none_or(|s| s.skippable) => {}
                _ => return None,
            }
            records.extend(step.event);
            records.extend(step.decided_by);
            records.extend(step.verified_by);
            records.extend(step.verified_roles.into_values());
        }
        done.push(records);
    }
    Some(done)
}

/// When the required workflows were done: each by the newest of its records in `done`, all of them by the earliest of
/// those, so that one fresh workflow does not vouch for an old one.
fn completed_at(events: &[WorkflowEvent], done: &[Vec<String>]) -> Option<DateTime<Utc>> {
    done.iter()
        .filter_map(|records| {
            events
                .iter()
                .filter(|event| records.contains(&event.event_id.to_string()))
                .map(|event| event.envelope.at)
                .max()
        })
        .min()
}

/// Whether `candidate` started a workflow or claims a required file: a recorded step or scale judgement, a workflow its
/// brief or records name, or a path its brief lists that fires a trigger it has not waived. A waiver is not a start, nor
/// is its withdrawal.
fn started(repo: &Path, ctx: &Context<'_>, candidate: &Candidate) -> bool {
    if candidate
        .events
        .iter()
        .any(|e| waived_trigger(e).is_none() && e.withdraws.is_empty())
        || brief_workflow_tag(repo, &candidate.change).is_some()
        || !change_tags(ctx, &candidate.change).is_empty()
    {
        return true;
    }
    // What cannot be read is judged, and completion says why.
    let Ok((touched, _)) = brief_touched_paths(repo, ctx, &candidate.change) else {
        return true;
    };
    super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
        .iter()
        .any(|(trigger, _)| !candidate.waived.contains(&trigger.id))
}

/// Whether a waiver event's `--one-pr` scope covers the pull request being checked.
///
/// - Lasting waivers (`waived_once == None`) always apply.
/// - Waivers bound to an explicit pull request (`waived_pr == Some(pr)`) apply strictly to that pull request
///   (matching `pull_request`), and never leak to another pull request or an un-scoped `--diff` check.
/// - Legacy git-mode `--one-pr` waivers (`waived_pr == None`) apply only when the event was added by this diff.
fn one_pr_matches(
    event: &WorkflowEvent,
    is_recorded: &impl Fn(&WorkflowEvent) -> bool,
    pull_request: Option<&crate::links::PullRequestRef>,
) -> bool {
    if event.waived_once.is_none() {
        return true;
    }
    match (event.waived_pr.as_deref(), pull_request) {
        (Some(waived_pr), Some(asked)) => {
            crate::links::parse_pull_request(waived_pr).is_ok_and(|parsed| parsed.matches(asked))
        }
        (Some(_), None) => false,
        (None, _) => is_recorded(event),
    }
}

/// Whether `event` was newly recorded for this pull request (either added in the git diff, or bound to this PR via `waived_pr`).
fn is_new_for_pr(
    event: &WorkflowEvent,
    is_recorded: &impl Fn(&WorkflowEvent) -> bool,
    pull_request: Option<&crate::links::PullRequestRef>,
) -> bool {
    is_recorded(event)
        || (event.waived_once.is_some()
            && event.waived_pr.as_deref().is_some_and(|waived_pr| {
                pull_request.is_some_and(|asked| {
                    crate::links::parse_pull_request(waived_pr)
                        .is_ok_and(|parsed| parsed.matches(asked))
                })
            }))
}

/// Judge the triggers `diff` fires (0.62.3): each is asked once of the pull request. `named` is the one change `--change`
/// judges alone (empty when it cannot be judged). `pull_request`: `--pull-request` named one, so a change is found by its
/// link too and `--one-pr --pull-request <PR>` waivers match against it.
///
/// A trigger is asked of every change while one of its files is named by the `touches` of no change that may leave others
/// out, else of those that name one ([`ask`]). A change may where it still owes the workflow and is asked for it, or
/// answered after the range first changed the files it names, and never where its subjects are all shipped. It is met when
/// one of those asked answers it, with a waiver or every required step, by a record the pull request adds; or when some of
/// them answers it and none that still owes it lacks an answer.
pub(crate) fn diff_demands(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    ctx: &Context<'_>,
    diff: &crate::gate_diff::Diff,
    named: Option<Vec<ChangeId>>,
    pull_request: Option<&crate::links::PullRequestRef>,
) -> DiffDemands {
    let of_pull_request = pull_request.is_some();
    let mut demands = DiffDemands::default();
    let fired = super::define::matching_triggers(&ctx.defs.config.triggers, &diff.paths);
    let alone = named.is_some();
    if fired.is_empty() || named.as_ref().is_some_and(Vec::is_empty) {
        return demands;
    }
    let (changes, left_out) = match named {
        Some(changes) => (changes, Vec::new()),
        None => candidate_changes_from_diff(repo, gate_ctx, &diff.paths),
    };
    // The event ids and the changes this pull request adds.
    let recorded: BTreeSet<String> = diff
        .added
        .iter()
        .filter(|path| path.starts_with(".canon/ledger/kind=workflow_event/"))
        .filter_map(|path| record_field(repo, path, "event_id"))
        .collect();
    let introduced: BTreeSet<ChangeId> = diff
        .added
        .iter()
        .filter_map(|path| {
            if let Some(rest) = path.strip_prefix(".canon/changes/") {
                rest.strip_suffix("/brief.md")
                    .and_then(|slug| ChangeId::parse(slug).ok())
            } else if path.starts_with(".canon/ledger/kind=change/") {
                change_id_from_ledger_path(repo, path)
            } else {
                None
            }
        })
        .collect();
    let is_recorded = |event: &WorkflowEvent| recorded.contains(&event.event_id.to_string());
    let shipped = shipped_only(gate_ctx);
    // Read once, and only where a change answered and lists a file.
    let dates = OnceCell::new();
    let candidates: Vec<Candidate> = changes
        .into_iter()
        .map(|change| {
            let events = ctx.change_events(&change);
            // A waiver for one pull request answers nothing this one's files raise unless this one adds it or matches `waived_pr`.
            let waived = valid_waivers(&ctx.defs, &events)
                .filter(|(id, event)| {
                    one_pr_matches(event, &is_recorded, pull_request)
                        || !fired.iter().any(|(trigger, _)| trigger.id == *id)
                })
                .map(|(id, _)| id.to_string())
                .collect();
            // `--change` judges the change it names, finished or not.
            let finished = !alone
                && !introduced.contains(&change)
                && events.iter().any(|e| e.step.is_some())
                && !events.iter().any(is_recorded)
                && change_completion_violations(repo, ctx, &change, "", true, &BTreeSet::new())
                    .is_empty();
            let paths = claimed_paths(repo, ctx, &change);
            Candidate {
                shipped: shipped.contains(&change),
                waived_for_brief: valid_waived_triggers(&ctx.defs, &events),
                change,
                events,
                waived,
                finished,
                paths,
            }
        })
        .collect();
    let not_counted: String = left_out
        .iter()
        .map(|(change, subject)| {
            format!(
                "; `{}` is not counted because its subject `{subject}` is shipped: open a new change under the subject (`canon changes create`), or reopen it (`canon subjects move {subject} --to verifying --reason <why>`)",
                change.as_str()
            )
        })
        .collect();
    for (trigger, hits) in &fired {
        let required: Vec<&str> = trigger
            .require_workflows
            .iter()
            .map(|w| w.0.as_str())
            .collect();
        let mut sides: Vec<Side<'_, '_>> = candidates
            .iter()
            .map(|candidate| {
                let waived = candidate.waived.contains(&trigger.id);
                let answer = if waived {
                    let waivers: Vec<&WorkflowEvent> = valid_waivers(&ctx.defs, &candidate.events)
                        .filter(|(id, event)| {
                            *id == trigger.id && one_pr_matches(event, &is_recorded, pull_request)
                        })
                        .map(|(_, event)| event)
                        .collect();
                    Some(Answer {
                        what: "the waiver",
                        new: waivers
                            .iter()
                            .any(|event| is_new_for_pr(event, &is_recorded, pull_request)),
                        at: waivers.iter().map(|event| event.envelope.at).max(),
                    })
                } else {
                    steps_answer(ctx, candidate, &required).map(|done| Answer {
                        what: "what is done",
                        new: done.iter().flatten().any(|id| recorded.contains(id)),
                        at: completed_at(&candidate.events, &done),
                    })
                };
                // One change has nobody to leave out.
                let lists = candidates.len() > 1
                    && !candidate.shipped
                    && hits.iter().any(|file| candidate.lists(file));
                // An answer given before a file was first changed cannot have seen it.
                let stale = answer.as_ref().filter(|_| lists).and_then(|answer| {
                    // Steps done after a waiver answer too: the newer of the two counts.
                    let steps = waived
                        .then(|| steps_answer(ctx, candidate, &required))
                        .flatten()
                        .and_then(|done| completed_at(&candidate.events, &done));
                    let arrival = dates
                        .get_or_init(|| crate::gate_diff::first_changed(repo, diff))
                        .as_ref()
                        .and_then(|dates| candidate.last_arrival(hits, dates));
                    match (answer.at.max(steps), arrival) {
                        (Some(at), Some((_, first))) if at.timestamp() >= first => None,
                        (Some(_), Some((file, _))) => Some(Stale::Older(file)),
                        _ => Some(Stale::Undated),
                    }
                });
                // With no answer it releases while it is asked and owes one.
                let releases =
                    lists && stale.is_none() && (answer.is_some() || !candidate.finished);
                Side {
                    candidate,
                    releases,
                    stale,
                    answer,
                    asked: false,
                }
            })
            .collect();
        let unlisted = ask(&mut sides, hits);
        let names = |of: fn(&Side<'_, '_>) -> bool| -> Vec<String> {
            sides
                .iter()
                .filter(|side| of(side))
                .map(|side| side.candidate.change.as_str().to_string())
                .collect()
        };
        let asked_names = names(|side| {
            side.asked && (!side.candidate.finished || side.releases || side.stale.is_some())
        });
        let answered_before = names(|side| matches!(side.stale, Some(Stale::Older(_))));
        let undated = names(|side| matches!(side.stale, Some(Stale::Undated)));
        let not_asked: Vec<String> = sides
            .iter()
            .filter(|side| {
                !side.asked && !side.candidate.finished && !side.candidate.held_by_brief(trigger)
            })
            .map(|side| side.candidate.change.as_str().to_string())
            .collect();
        // Whose the files are, for a pull request with changes to divide them between.
        let whose = match unlisted.first() {
            _ if candidates.len() < 2 => String::new(),
            Some(file) => {
                let kept: String = sides
                    .iter()
                    .filter(|side| side.candidate.lists(file))
                    .filter_map(|side| {
                        let change = side.candidate.change.as_str();
                        Some(match side.stale? {
                            Stale::Older(newer) => format!("; the answer of `{change}` is older than the first change of `{newer}`, which its `touches:` lists, so every change is asked"),
                            Stale::Undated => format!("; the dates could not be read to say whether the answer of `{change}` is newer than the files its `touches:` lists, so every change is asked"),
                        })
                    })
                    .collect();
                if kept.is_empty() {
                    format!(
                        "; `{file}` is in the `touches:` of no open change, so every change is asked: list each file in the `touches:` of the brief of the change it is part of, and that change alone is asked"
                    )
                } else {
                    kept
                }
            }
            None => format!(
                "; asked of `{}`, whose brief's `touches:` names the files",
                asked_names.join("`, `")
            ),
        };
        if !(not_asked.is_empty() && answered_before.is_empty() && undated.is_empty()) {
            demands.claims.push(GateTriggerClaim {
                trigger: trigger.id.clone(),
                asked: asked_names,
                not_asked,
                answered_before,
                undated,
            });
        }
        // Each change with an answer: what answers, and whether this pull request recorded any of it.
        let mut answers: Vec<(&ChangeId, &str, bool)> = Vec::new();
        let mut owing: Vec<&ChangeId> = Vec::new();
        let asked: Vec<&Candidate> = sides
            .iter()
            .filter(|side| side.asked)
            .map(|side| side.candidate)
            .collect();
        for side in sides.into_iter().filter(|side| side.asked) {
            let candidate = side.candidate;
            if !candidate.waived.contains(&trigger.id) {
                demands
                    .asked
                    .entry(candidate.change.clone())
                    .or_default()
                    .extend(required.iter().map(|w| (*w).to_string()));
            }
            match side.answer {
                Some(answer) => answers.push((&candidate.change, answer.what, answer.new)),
                None if !candidate.finished => owing.push(&candidate.change),
                None => {}
            }
        }
        // The waivers for one pull request that an earlier or different one added.
        let mut lapsed = String::new();
        for candidate in &asked {
            for (id, event) in valid_waivers(&ctx.defs, &candidate.events) {
                if id == trigger.id
                    && event.waived_once.is_some()
                    && !one_pr_matches(event, &is_recorded, pull_request)
                {
                    let change = candidate.change.as_str();
                    let event_id = &event.event_id;
                    lapsed.push_str(&if let Some(pr) = event.waived_pr.as_deref() {
                        if pull_request.is_some() {
                            format!("; the waiver of `{id}` on `{change}` (event {event_id}) covers only pull request {pr}: record a new waiver for this pull request")
                        } else {
                            format!("; the waiver of `{id}` on `{change}` (event {event_id}) covers only pull request {pr}: pass `--pull-request {pr}` or record a new waiver")
                        }
                    } else if crate::served::served() {
                        format!("; the waiver of `{id}` on `{change}` (event {event_id}) is for one pull request without `--pull-request`, and a server cannot tell which one added it: record one with `--one-pr --pull-request <PR>` or without `--one-pr`")
                    } else {
                        format!("; the waiver of `{id}` on `{change}` (event {event_id}) covered only the pull request that added it: record a new one")
                    });
                }
            }
        }
        let shared = diff.unshared.is_none() && answers.iter().any(|(_, _, new)| *new);
        if shared || (!answers.is_empty() && owing.is_empty()) {
            for candidate in &asked {
                let waiver = valid_waivers(&ctx.defs, &candidate.events)
                    .filter(|(id, event)| {
                        *id == trigger.id && one_pr_matches(event, &is_recorded, pull_request)
                    })
                    .last();
                if let Some((_, event)) = waiver {
                    demands.waived.push(WaivedRequirement {
                        trigger: trigger.id.clone(),
                        change: candidate.change.clone(),
                        role: event.workflow_role.clone().unwrap_or_default(),
                        reason: event.waive_reason.clone(),
                        asks_reason: !trigger.waive_reasons.is_empty(),
                        rationale: event.rationale.clone().unwrap_or_default(),
                    });
                }
            }
            continue;
        }
        if owing.is_empty() {
            let matched = raised(trigger, hits);
            let unlinked = candidates.is_empty() && left_out.is_empty() && of_pull_request;
            let message = if unlinked {
                no_open_change(&matched)
            } else if candidates.is_empty() && left_out.is_empty() {
                format!(
                    "{matched}, but no change was named or found in the diff — pass `--change <slug>` or include the change's workflow events"
                )
            } else {
                let finished: Vec<String> = candidates
                    .iter()
                    .filter(|c| c.finished)
                    .map(|c| format!("`{}`", c.change.as_str()))
                    .collect();
                let finished = if finished.is_empty() {
                    String::new()
                } else {
                    format!(
                        "; finished before it and not asked again: {} — record the steps or a waiver on one of them, or open a new change",
                        finished.join(", ")
                    )
                };
                format!(
                    "{matched}, and no change of this pull request answers it{finished}{whose}{lapsed}{not_counted}"
                )
            };
            let violation = trigger_violation(trigger, message);
            // With no open change linked there is nothing a rule of the process is about: no level reaches it (#480).
            demands.violations.push(if unlinked {
                violation
            } else {
                violation.lint(RuleId::WORKFLOW_TRIGGER, Level::Error)
            });
            continue;
        }
        // `--change` names one change: its report says what it always said.
        let why = if alone {
            format!("{whose}{lapsed}")
        } else if let Some(reason) = diff.unshared {
            format!(
                "; {reason}, so each change of this pull request answers trigger `{}` for itself{whose}{lapsed}{not_counted}",
                trigger.id
            )
        } else {
            let older: String = answers
                .iter()
                .map(|(change, what, _)| {
                    let change = change.as_str();
                    format!("; {what} on `{change}` was recorded before this pull request and covers `{change}` alone")
                })
                .collect();
            format!(
                "; one change of this pull request with these steps, or a waiver, answers trigger `{}`{older}{whose}{lapsed}{not_counted}",
                trigger.id
            )
        };
        for change in owing {
            demands
                .forced
                .entry(change.clone())
                .or_default()
                .extend(required.iter().map(|w| (*w).to_string()));
            let notes = demands.notes.entry(change.clone()).or_default();
            for workflow in &required {
                notes
                    .entry((*workflow).to_string())
                    .or_default()
                    .push_str(&why);
            }
        }
    }
    for candidate in &candidates {
        let lacks_a_waiver = fired
            .iter()
            .any(|(trigger, _)| !candidate.waived.contains(&trigger.id));
        if !candidate.finished
            && lacks_a_waiver
            && !demands.forced.contains_key(&candidate.change)
            && started(repo, ctx, candidate)
        {
            demands.own.push(candidate.change.clone());
        }
    }
    demands
}
