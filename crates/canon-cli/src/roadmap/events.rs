//! `canon milestones reschedule` and `canon milestones health`, plus ledger reading for `milestone_event` records.

use std::collections::HashMap;
use std::path::Path;

use canon_model::envelope::{Envelope, RecordKind};
use canon_model::{
    paths, Actor, MilestoneContent, MilestoneEvent, MilestoneEventId, MilestoneHealth, RoleId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::TierQuery;
use chrono::{DateTime, NaiveDate, Utc};
use schemars::JsonSchema;
use serde::{Deserialize as _, Serialize};
use serde_json::Value;

use super::{load_effective_roadmap_section, normalize_rel_str, resolve_contained_file};
use crate::cli::milestones::{MilestoneHealthArgs, MilestoneRescheduleArgs};
use crate::cli_error::{failed, refused, CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::reports::Report;
use crate::works::place::writer;

/// Output payload of `canon milestones reschedule` and `canon milestones health`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneEventReport {
    pub event_id: String,
    pub milestone_id: String,
    /// `target_set`, `target_slipped`, `target_pulled_in`, or `health_declared`.
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health: Option<MilestoneHealth>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub roadmap_updated: bool,
}

impl Report for MilestoneEventReport {}

/// Aggregated schedule and health summary for one milestone, computed from its `milestone_event` records.
#[derive(Debug, Clone, Default)]
pub struct MilestoneEventSummary {
    pub reschedule_count: usize,
    pub declared_health: Option<MilestoneHealth>,
    pub first_target_set_at: Option<DateTime<Utc>>,
    pub latest_target: Option<NaiveDate>,
    pub events: Vec<MilestoneEvent>,
}

/// Read every `milestone_event` record in `repo`, ordered by `(at, event_id)`.
pub fn load_milestone_events(repo: &Path) -> Vec<MilestoneEvent> {
    let ledger = repo.join(paths::LEDGER_DIR);
    let Ok(read) = GitTier::new(ledger).read_shared(&TierQuery::kind(RecordKind::MilestoneEvent))
    else {
        return Vec::new();
    };
    let mut events = Vec::with_capacity(read.records.len());
    for record in &read.records {
        if let Ok(event) = MilestoneEvent::deserialize(&record.0) {
            events.push(event);
        }
    }
    events.sort_by_key(MilestoneEvent::place);
    events
}

/// Group `milestone_event` records of `repo` by `milestone_id` with reschedule counts, latest declared health, and
/// earliest target-set timestamp.
pub fn summarize_by_milestone(repo: &Path) -> HashMap<String, MilestoneEventSummary> {
    let mut by_id: HashMap<String, MilestoneEventSummary> = HashMap::new();
    for event in load_milestone_events(repo) {
        let summary = by_id.entry(event.milestone_id.clone()).or_default();
        match &event.content {
            MilestoneContent::TargetSet { target, .. } => {
                if summary.first_target_set_at.is_none() {
                    summary.first_target_set_at = Some(event.envelope.at);
                }
                summary.latest_target = Some(*target);
            }
            MilestoneContent::TargetSlipped { from, to, .. } => {
                if to > from {
                    summary.reschedule_count += 1;
                }
                summary.latest_target = Some(*to);
            }
            MilestoneContent::TargetPulledIn { to, .. } => {
                summary.latest_target = Some(*to);
            }
            MilestoneContent::HealthDeclared { health, .. } => {
                summary.declared_health = Some(*health);
            }
        }
        summary.events.push(event);
    }
    by_id
}

pub(crate) fn parse_target_date(raw: &str) -> Result<NaiveDate, CliError> {
    if raw.len() == 10 {
        if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            return Ok(date);
        }
    }
    Err(refused(
        "INPUT_INVALID",
        format!("`--target` must be a valid calendar date in `YYYY-MM-DD` format, got `{raw}`"),
    )
    .field("/target")
    .hint(atip::Hint::text(
        "pass a date such as `--target 2027-02-15`",
    )))
}

fn build_actor(author: &crate::cli::AuthorArgs) -> Result<Actor, CliError> {
    let (caller, session) = writer(author)?;
    let role = crate::role::Role::current(None);
    let actor = match role.and_then(|role| RoleId::parse(role.as_str()).ok()) {
        Some(role) => Actor::new(&caller.actor, role),
        None => Actor::new_unattributed(&caller.actor),
    };
    Ok(actor.with_session(session))
}

fn persist_event(repo: &Path, event: &MilestoneEvent) -> Result<(), CliError> {
    let config = repo.join("canon.yaml");
    crate::write_mode::check_kinds_writable(&config, &[RecordKind::MilestoneEvent])?;
    let store = crate::stores::open_store(&config)
        .map_err(|error| crate::read_cause::store_cli_error(&error))?;
    store.persist(event).map_err(|error| {
        failed(
            "WRITE_FAILED",
            format!("the milestone event could not be recorded: {error}"),
        )
        .hint(atip::Hint::text(crate::served::operators(
            "check that `.canon/ledger` is writable and has space, then run the command again",
        )))
    })?;
    Ok(())
}

fn missing_milestone(id: &str) -> CliError {
    refused(
        "MILESTONE_NOT_FOUND",
        format!("there is no milestone `{id}`"),
    )
    .field("/id")
    .hint(atip::Hint::text(
        "`canon milestones list` shows the milestones there are",
    ))
}

fn reschedule(args: &MilestoneRescheduleArgs) -> Result<MilestoneEventReport, CliError> {
    let new_target = parse_target_date(&args.target)?;
    if args.reason.trim().is_empty() {
        return Err(refused("INPUT_INVALID", "`--reason` must not be empty")
            .field("/reason")
            .hint(atip::Hint::text(
                "state why the milestone target date is being set or moved",
            )));
    }
    crate::items::say::check_decision(args.decision.as_deref())?;
    let actor = build_actor(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let cfg = load_effective_roadmap_section(&repo)?.unwrap_or_default();
    let rel_name = normalize_rel_str(&cfg.path);
    let roadmap_file = resolve_contained_file(&repo, &cfg.path).map_err(|why| {
        refused(
            "ROADMAP_INVALID",
            format!("`{rel_name}` cannot be opened: {why}"),
        )
    })?;
    let (raw, disk_file) = match roadmap_file {
        Some(file) if canon_store::code_commit::named().is_none() => {
            let text = canon_store::eio::read_to_string(&file).map_err(|error| {
                refused(
                    "ROADMAP_INVALID",
                    format!("`{rel_name}` does not read: {error}"),
                )
            })?;
            (text, Some(file))
        }
        _ => match canon_store::code_commit::committed(&repo, &rel_name) {
            Ok(Some(bytes)) => {
                let text = String::from_utf8(bytes).map_err(|error| {
                    refused(
                        "ROADMAP_INVALID",
                        format!("`{rel_name}` is not valid UTF-8: {error}"),
                    )
                })?;
                (text, None)
            }
            Ok(None) => return Err(missing_milestone(&args.id)),
            Err(error) => {
                return Err(refused(
                    "ROADMAP_INVALID",
                    format!("`{rel_name}` does not read: {error}"),
                ));
            }
        },
    };
    let mut doc: Value = serde_json::from_str(&raw).map_err(|error| {
        refused(
            "ROADMAP_INVALID",
            format!("`{rel_name}` is not valid JSON: {error}"),
        )
    })?;

    let roadmap_prior = {
        let milestones = doc
            .get_mut("milestones")
            .and_then(Value::as_array_mut)
            .ok_or_else(|| {
                refused(
                    "ROADMAP_INVALID",
                    format!("`{rel_name}` has no `milestones` array"),
                )
            })?;
        let entry = milestones
            .iter_mut()
            .find_map(|item| {
                let obj = item.as_object_mut()?;
                (obj.get("id").and_then(Value::as_str) == Some(args.id.as_str())).then_some(obj)
            })
            .ok_or_else(|| missing_milestone(&args.id))?;
        let prior = entry
            .get("target")
            .and_then(Value::as_str)
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok());
        entry.insert("target".to_string(), Value::String(args.target.clone()));
        prior
    };
    let prior_target = summarize_by_milestone(&repo)
        .get(&args.id)
        .and_then(|summary| summary.latest_target)
        .or(roadmap_prior);

    let content = match prior_target {
        Some(from) if new_target < from => MilestoneContent::TargetPulledIn {
            from,
            to: new_target,
            reason: args.reason.clone(),
            decision: args.decision.clone(),
        },
        Some(from) => MilestoneContent::TargetSlipped {
            from,
            to: new_target,
            reason: args.reason.clone(),
            decision: args.decision.clone(),
        },
        None => MilestoneContent::TargetSet {
            target: new_target,
            reason: Some(args.reason.clone()),
        },
    };
    let event_name = content.name().to_string();
    let event_id = MilestoneEventId::new();
    let record = MilestoneEvent {
        envelope: Envelope::current(RecordKind::MilestoneEvent, Utc::now(), actor)
            .with_authority(crate::authority::for_policy(&repo)),
        event_id,
        milestone_id: args.id.clone(),
        content,
    };
    persist_event(&repo, &record)?;

    let roadmap_updated = if let Some(file) = disk_file {
        let mut rendered = serde_json::to_string_pretty(&doc)
            .map_err(|error| failed("INTERNAL", format!("cannot format roadmap JSON: {error}")))?;
        rendered.push('\n');
        std::fs::write(&file, rendered).map_err(|error| {
            failed(
                "WRITE_FAILED",
                format!("cannot update `{rel_name}` with the new target date: {error}"),
            )
        })?;
        true
    } else {
        false
    };

    Ok(MilestoneEventReport {
        event_id: event_id.to_string(),
        milestone_id: args.id.clone(),
        event: event_name,
        target: prior_target.is_none().then(|| args.target.clone()),
        from: prior_target.map(|d| d.format("%Y-%m-%d").to_string()),
        to: prior_target.map(|_| args.target.clone()),
        reason: Some(args.reason.clone()),
        decision: prior_target.and_then(|_| args.decision.clone()),
        health: None,
        note: None,
        roadmap_updated,
    })
}

pub(crate) fn check_health_note(note: &str) -> Result<(), CliError> {
    if note.trim().is_empty() {
        return Err(refused("INPUT_INVALID", "`--note` must not be empty")
            .field("/note")
            .hint(atip::Hint::text(
                "add a short note explaining the milestone health",
            )));
    }
    Ok(())
}

fn health(args: &MilestoneHealthArgs) -> Result<MilestoneEventReport, CliError> {
    check_health_note(&args.note)?;
    let note = args.note.trim();
    let actor = build_actor(&args.author)?;
    let repo = resolve_repo_root(&args.repo);
    let milestones = super::milestones::roadmap(&repo)?.unwrap_or_default();
    if !milestones.iter().any(|held| held.id == args.id) {
        return Err(missing_milestone(&args.id));
    }
    let health_val: MilestoneHealth = args.health.into();
    let content = MilestoneContent::HealthDeclared {
        health: health_val,
        note: note.to_string(),
    };
    let event_name = content.name().to_string();
    let event_id = MilestoneEventId::new();
    let record = MilestoneEvent {
        envelope: Envelope::current(RecordKind::MilestoneEvent, Utc::now(), actor)
            .with_authority(crate::authority::for_policy(&repo)),
        event_id,
        milestone_id: args.id.clone(),
        content,
    };
    persist_event(&repo, &record)?;

    Ok(MilestoneEventReport {
        event_id: event_id.to_string(),
        milestone_id: args.id.clone(),
        event: event_name,
        target: None,
        from: None,
        to: None,
        reason: None,
        decision: None,
        health: Some(health_val),
        note: Some(note.to_string()),
        roadmap_updated: false,
    })
}

pub fn run_reschedule(args: &MilestoneRescheduleArgs) -> u8 {
    match reschedule(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("milestones reschedule", &report);
                return 0;
            }
            match (&report.from, &report.to, &report.target) {
                (Some(from), Some(to), _) => {
                    println!(
                        "{}: target moved {} -> {} ({})",
                        report.milestone_id, from, to, report.event_id
                    );
                }
                (_, _, Some(target)) => {
                    println!(
                        "{}: target set to {} ({})",
                        report.milestone_id, target, report.event_id
                    );
                }
                _ => {
                    println!(
                        "{}: {} ({})",
                        report.milestone_id, report.event, report.event_id
                    );
                }
            }
            0
        }
        Err(error) => error.emit("canon milestones reschedule", args.json),
    }
}

pub fn run_health(args: &MilestoneHealthArgs) -> u8 {
    match health(args) {
        Ok(report) => {
            if args.json {
                crate::json_out::data("milestones health", &report);
                return 0;
            }
            if let Some(h) = report.health {
                println!(
                    "{}: health declared {} ({})",
                    report.milestone_id,
                    h.as_str(),
                    report.event_id
                );
            }
            0
        }
        Err(error) => error.emit("canon milestones health", args.json),
    }
}
