//! Whom the lint rules about scenarios ask, and since when what they miss is missing.
//!
//! # Time
//! A rule about a record judges it by the time it was written. A rule about something that is not there has no such record,
//! so it takes the one that claims the thing: the subject's, from when it is at the status and holds the changes it has now,
//! or the scenario, when that was written later. Evidence recorded again moves neither.

use std::collections::{BTreeMap, BTreeSet};

use canon_model::{Change, ChangeId, Scenario, Subject, SubjectId, SubjectStatus};
use chrono::{DateTime, Utc};

use crate::context::GateContext;
use crate::lint::{At, Level, RuleId, Scope, Settings, RULES};
use crate::spec_coverage::{latest_changes, latest_subjects};

/// The status of every subject, by its id.
pub(crate) type Statuses<'a> = BTreeMap<&'a str, SubjectStatus>;

pub(crate) fn statuses(ctx: &GateContext) -> Statuses<'_> {
    latest_subjects(ctx)
        .into_iter()
        .map(|subject| (subject.subject_id.as_str(), subject.status))
        .collect()
}

/// The status of the subject of `scenario`; `None` for one without a subject or with one no record carries.
pub(crate) fn status_of(statuses: &Statuses<'_>, scenario: &Scenario) -> Option<SubjectStatus> {
    statuses
        .get(scenario.subject_id.as_ref()?.as_str())
        .copied()
}

/// Whether `settings` leave the lane of `scenario` out.
pub fn is_excluded(settings: &Settings, scenario: &Scenario) -> bool {
    scenario
        .lane
        .as_ref()
        .is_some_and(|lane| settings.exclude_lanes().contains(lane))
}

/// Whether the scope of `rule` under `settings` holds what a subject at `status` owns; a rule without a scope asks about all.
pub fn covers(settings: &Settings, rule: RuleId, status: Option<SubjectStatus>) -> bool {
    match settings.rule(rule).options.scope() {
        None | Some(Scope::All) => true,
        Some(scope) => status.is_some_and(|status| scope.covers(status)),
    }
}

/// Whether `rule` under `settings` asks about `scenario`, whose subject is at `status`.
pub fn asks(
    settings: &Settings,
    rule: RuleId,
    scenario: &Scenario,
    status: Option<SubjectStatus>,
) -> bool {
    covers(settings, rule, status) && !is_excluded(settings, scenario)
}

/// When `scenario` was written, for a rule about the scenario itself.
pub(crate) fn scenario_at(ctx: &GateContext, scenario: &Scenario) -> DateTime<Utc> {
    written(ctx, scenario).unwrap_or(scenario.envelope.at)
}

fn written(ctx: &GateContext, scenario: &Scenario) -> Option<DateTime<Utc>> {
    ctx.scenario_times()
        .get(&(scenario.project_id.clone(), scenario.scenario_id.clone()))
        .copied()
}

/// Since when something `scenario` owes is missing (module doc).
pub fn missing_since(ctx: &GateContext, scenario: &Scenario) -> DateTime<Utc> {
    let claimed = scenario
        .subject_id
        .as_ref()
        .and_then(|subject| claimed_at(ctx, subject));
    match (claimed, written(ctx, scenario)) {
        (Some(claimed), Some(written)) => claimed.max(written),
        (Some(at), None) | (None, Some(at)) => at,
        (None, None) => scenario.envelope.at,
    }
}

/// When `subject` came to the status and the changes it has now (module doc); `None` when no record carries it.
pub fn claimed_at(ctx: &GateContext, subject: &SubjectId) -> Option<DateTime<Utc>> {
    ctx.subject_claims().get(subject).copied()
}

/// The time a rule asks a write that puts `subject` at `target` about: now, or, for a subject that is there already and is
/// only read, that of `recorded`.
pub fn at_target(
    subject: &Subject,
    target: SubjectStatus,
    recorded: impl FnOnce() -> DateTime<Utc>,
) -> At {
    if subject.status == target {
        At::Record(recorded())
    } else {
        At::Now
    }
}

/// [`claimed_at`] of every subject.
pub(crate) fn claims(ctx: &GateContext) -> BTreeMap<SubjectId, DateTime<Utc>> {
    let mut versions: BTreeMap<&SubjectId, Vec<&Subject>> = BTreeMap::new();
    for subject in ctx
        .subjects
        .iter()
        .chain(crate::history::archived_subjects(ctx))
    {
        versions
            .entry(&subject.subject_id)
            .or_default()
            .push(subject);
    }
    let mut changes: BTreeMap<&ChangeId, Vec<&Change>> = BTreeMap::new();
    for change in ctx
        .changes
        .iter()
        .chain(crate::history::archived_changes(ctx))
    {
        changes.entry(&change.change_id).or_default().push(change);
    }
    let current = latest_changes(ctx);
    latest_subjects(ctx)
        .into_iter()
        .map(|latest| {
            let held = |subject: &Subject| -> BTreeSet<ChangeId> {
                subject.change_ids.iter().cloned().collect()
            };
            let now = held(latest);
            let own = began(
                versions.get(&latest.subject_id).map_or(&[], Vec::as_slice),
                |version| version.envelope.at,
                |version| version.status == latest.status && held(version) == now,
            );
            // A change can name the subject from its own side.
            let named = current
                .iter()
                .filter(|change| {
                    change.subject_ids.contains(&latest.subject_id)
                        && !now.contains(&change.change_id)
                })
                .filter_map(|change| {
                    began(
                        changes.get(&change.change_id).map_or(&[], Vec::as_slice),
                        |version| version.envelope.at,
                        |version| version.subject_ids.contains(&latest.subject_id),
                    )
                })
                .max();
            let at = own.max(named).unwrap_or(latest.envelope.at);
            (latest.subject_id.clone(), at)
        })
        .collect()
}

/// The time of the first version of the unbroken run that ends with the newest one and that `holds` is true of.
fn began<T>(
    versions: &[&T],
    at: impl Fn(&T) -> DateTime<Utc>,
    holds: impl Fn(&T) -> bool,
) -> Option<DateTime<Utc>> {
    let mut versions = versions.to_vec();
    versions.sort_by_key(|version| at(version));
    versions
        .into_iter()
        .rev()
        .take_while(|version| holds(version))
        .last()
        .map(at)
}

/// The rule that counts a scenario of a subject no record carries, and its level: a scenario no scope of subject statuses can
/// place is one item, of the strictest rule that asked for such a scope, the first in [`RULES`] where two are as strict.
pub(crate) fn missing_subject(ctx: &GateContext, scenario: &Scenario) -> Option<(RuleId, Level)> {
    let id = scenario.scenario_id.as_str();
    let mut strictest: Option<(RuleId, Level)> = None;
    for rule in RULES
        .iter()
        .map(|spec| spec.id)
        .filter(|rule| rule.spec().judges_corpus)
    {
        let level = ctx.lint(
            rule,
            || At::Record(scenario_at(ctx, scenario)),
            id,
            |settings| {
                let lists = |rule: RuleId| {
                    settings
                        .rule(rule)
                        .options
                        .scope()
                        .is_some_and(Scope::lists_statuses)
                };
                match rule {
                    RuleId::EVIDENCE_MISSING
                    | RuleId::EVIDENCE_DIVERGENT
                    | RuleId::CASE_MISSING => lists(rule),
                    // These never placed a scenario by their own scope: they count one where evidence is asked for by status.
                    _ => lists(RuleId::EVIDENCE_STEPS),
                }
            },
        );
        if let Some(level) = level.filter(|level| strictest.is_none_or(|(_, most)| *level > most)) {
            strictest = Some((rule, level));
        }
    }
    strictest
}
