//! The workflow violations one gate run reports, over the open and the shipped changes, and its notes on concurrent
//! events.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::lint::At;
use canon_model::{ChangeId, SubjectStatus, WorkflowEvent, WorkflowEventKind};
use chrono::{DateTime, Utc};

use super::completion::{
    WaivedRequirement, change_completion_violations, leveled, waived_in_adopted_subject,
};
use super::define::Definitions;
use super::demands::{DiffDemands, change_exists_in_repo, diff_demands};
use super::record::{Context, TAGGED_KINDS};
use super::violations::{definition_and_lock_violations, event_violations};
use super::waivers::counted;
use crate::brief_check::FlowChangesIndex;
use crate::gate::GateTriggerClaim;
use crate::record_scope::Elsewhere;

/// What `gate check` says without failing of the records of writers who did not see each other
/// ([`super::concurrent`]), for every change of `judged` that is not closed.
pub fn concurrent_notes(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    judged: impl Fn(&ChangeId) -> bool,
) -> Vec<String> {
    let records = gate_ctx.records();
    // events that cannot be read are a violation of the gate's own, said there
    let Ok(events) = super::record::read_events(repo, records) else {
        return Vec::new();
    };
    if !super::concurrent::possible(&events) {
        return Vec::new();
    }
    let Ok(defs) = Definitions::load(repo) else {
        return Vec::new();
    };
    let flows = FlowChangesIndex::lazy();
    let ctx = Context::new(repo, defs, events, records, &flows);
    let changes: BTreeSet<&ChangeId> = ctx.events.iter().map(|e| &e.change_id).collect();
    changes
        .into_iter()
        .filter(|change| judged(change) && !gate_ctx.set_aside.is_closed(change))
        .flat_map(|change| super::concurrent::notes(&ctx, change, &ctx.change_events(change)))
        .collect()
}

/// What `canon gate check` enforces for workflows: definition and `.canon/workflows.lock` integrity (whenever
/// `workflows.root` is configured or any record names a workflow), ledger event integrity (duplicate `seq`,
/// trigger waiver authorization, unapproved `skip` of non-skippable steps, self-`verify`, cross-role session
/// collision, missing required evidence, artifact digest/`requiredKeys`), the `roles` and `separate` rules of the
/// versions each open change has events under ([`super::roles::violations`]), and full step completion for every
/// active change of a `shipped` subject that follows a workflow.
pub fn gate_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
) -> Vec<canon_gate::Violation> {
    gate_violations_with_scope(repo, gate_ctx, None, None, &[], None).0
}

/// [`gate_violations`] extended with PR-level `--diff` paths and/or the changes the caller names (0.59 F4: `--change
/// <CHANGE_ID>`; 0.63: the open changes linked to a pull request, `pull_request`), with the waivers among the answers
/// to the requirements the diff met, and who the requirements the diff raised were asked of where not all were.
/// `gate_ctx` holds every record, or those some changes turn on with `elsewhere`, what the others name.
pub(crate) fn gate_violations_with_scope(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    elsewhere: Option<&Elsewhere>,
    diff: Option<&crate::gate_diff::Diff>,
    explicit: &[ChangeId],
    pull_request: Option<&crate::links::PullRequestRef>,
) -> (
    Vec<canon_gate::Violation>,
    Vec<WaivedRequirement>,
    Vec<GateTriggerClaim>,
) {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let records = gate_ctx.records();
    let events = match super::record::read_events(repo, records) {
        Ok(events) => events,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflow_event",
                    format!("the workflow events cannot be read: {}", error.message()),
                )],
                Vec::new(),
                Vec::new(),
            );
        }
    };
    let tags = TAGGED_KINDS
        .into_iter()
        .filter_map(|kind| records.ledger(kind).ok())
        .flat_map(|read| &read.records)
        .filter_map(|raw| raw.0.get("workflow")?.as_str().map(str::to_string));
    let mut named = super::record::named_versions(&events, tags);
    let mut scales = super::record::judged_scales(&events);
    if let Some(elsewhere) = elsewhere {
        named.extend(elsewhere.versions.iter().cloned());
        scales.extend(elsewhere.scales.iter().cloned());
    }
    let config = match super::define::config(repo) {
        Ok(config) => config,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflows",
                    format!(
                        "the workflow configuration cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
                Vec::new(),
            );
        }
    };
    if config.root.is_none() && config.triggers.is_empty() && named.is_empty() && scales.is_empty()
    {
        let mut out = Vec::new();
        for change in explicit {
            if !change_exists_in_repo(repo, records, change) {
                out.push(canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` does not exist in this repository",
                        change.as_str()
                    ),
                ));
            }
        }
        return (out, Vec::new(), Vec::new());
    }
    let defs = match Definitions::load(repo) {
        Ok(defs) => defs,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    class,
                    "workflows",
                    format!(
                        "the workflow definitions cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
                Vec::new(),
            );
        }
    };
    let mut out = definition_and_lock_violations(&defs, &named, &scales, "");
    let mut waived = Vec::new();
    let mut claims = Vec::new();
    if defs.configured {
        let flows = FlowChangesIndex::lazy();
        let wf_ctx = Context::new(repo, defs, events, records, &flows);
        // Collect per-change requirements: (require_unconditional, forced_all_workflows). What the diff forces is known
        // before the events are judged, since a retired version it asks for is read again.
        let mut scoped: BTreeMap<ChangeId, (bool, BTreeSet<String>)> = BTreeMap::new();
        let mut scope_violations: Vec<canon_gate::Violation> = Vec::new();
        let mut explicit_valid = Vec::new();
        for change in explicit {
            if !change_exists_in_repo(repo, records, change) {
                scope_violations.push(canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` does not exist in this repository",
                        change.as_str()
                    ),
                ));
            } else if gate_ctx.set_aside.is_closed(change) {
                scope_violations.push(canon_gate::Violation::new(
                    class,
                    format!("workflow {}", change.as_str()),
                    format!(
                        "change `{}` is closed (`set_aside`) and cannot satisfy a scoped gate check",
                        change.as_str()
                    ),
                ));
            } else {
                explicit_valid.push(change.clone());
                scoped
                    .entry(change.clone())
                    .or_insert_with(|| (true, BTreeSet::new()))
                    .0 = true;
            }
        }
        let mut demands = diff.map_or_else(DiffDemands::default, |diff| {
            let named = (!explicit.is_empty()).then_some(explicit_valid);
            diff_demands(repo, gate_ctx, &wf_ctx, diff, named, pull_request)
        });
        waived = std::mem::take(&mut demands.waived);
        claims = std::mem::take(&mut demands.claims);
        scope_violations.extend(leveled(
            gate_ctx,
            At::Now,
            std::mem::take(&mut demands.violations),
        ));
        for (change, forced_all) in demands.forced {
            let entry = scoped
                .entry(change)
                .or_insert_with(|| (true, BTreeSet::new()));
            entry.0 = true;
            entry.1.extend(forced_all);
        }
        for change in demands.own {
            scoped
                .entry(change)
                .or_insert_with(|| (true, BTreeSet::new()))
                .0 = true;
        }
        let shipped = shipped_judged(repo, gate_ctx, &flows);
        for change in shipped.keys() {
            scoped
                .entry(change.clone())
                .or_insert_with(|| (false, BTreeSet::new()));
        }
        let released = released_versions(&wf_ctx, &demands.asked);
        out.extend(event_violations(
            repo,
            gate_ctx,
            &wf_ctx.defs,
            &wf_ctx.events,
            "",
            &released,
        ));
        out.extend(super::roles::violations(
            &wf_ctx,
            |change| !gate_ctx.set_aside.is_closed(change),
            "",
            &released,
        ));
        out.append(&mut scope_violations);
        for (change, (require_unconditional, forced_all)) in scoped {
            let mut found = change_completion_violations(
                repo,
                &wf_ctx,
                &change,
                "",
                require_unconditional,
                &forced_all,
            );
            if !require_unconditional {
                found.retain(|v| !waived_in_adopted_subject(gate_ctx, &change, v));
            }
            for (workflow, note) in demands.notes.get(&change).into_iter().flatten() {
                let steps = format!("workflow {}:{workflow}:", change.as_str());
                for violation in found.iter_mut().filter(|v| v.subject.starts_with(&steps)) {
                    violation.detail.push_str(note);
                }
            }
            // What a caller names is judged as it stands; a shipped change by when its subject said it was done.
            let at = match shipped.get(&change) {
                Some(claimed) if !require_unconditional => At::Record(*claimed),
                _ => At::Now,
            };
            out.extend(leveled(gate_ctx, at, found));
        }
    } else {
        out.extend(event_violations(
            repo,
            gate_ctx,
            &defs,
            &events,
            "",
            &BTreeMap::new(),
        ));
    }
    (out, waived, claims)
}

/// Whether a workflow that one of `versions`, the versions the records name, the scale, a trigger or a brief asks for has no
/// definition that holds. A change that follows such a workflow is held by the name of the workflow and not by its own.
pub(crate) fn names_undefined(repo: &Path, versions: &BTreeSet<String>) -> bool {
    // what cannot be read is said whoever is judged
    let Ok(defs) = Definitions::load(repo) else {
        return false;
    };
    if !defs.configured {
        return false;
    }
    let undefined = |key: &str| !defs.effective.contains_key(key);
    let scale = defs.scale.iter().filter_map(|scale| scale.def.as_ref());
    let levels = scale.flat_map(|scale| &scale.levels);
    let triggers = &defs.config.triggers;
    levels
        .flat_map(|level| &level.always)
        .chain(triggers.iter().flat_map(|one| &one.require_workflows))
        .any(|named| undefined(&named.0))
        || versions.iter().any(|key| undefined(key))
        || crate::pull_request::brief_slugs(repo)
            .filter_map(|slug| ChangeId::parse(&slug).ok())
            .filter_map(|change| super::tags::brief_workflow_tag(repo, &change))
            .any(|key| undefined(&key))
}

/// The versions `change` released, `events` being its events: retired (with no scale level, trigger or brief asking for them),
/// or explicitly closed via `canon workflows close` on a shipped/adopted change.
pub fn released_of(
    ctx: &Context<'_>,
    change: &ChangeId,
    events: &[WorkflowEvent],
) -> BTreeSet<String> {
    let mut released: BTreeSet<String> = super::progress::closures(events)
        .into_keys()
        .map(str::to_string)
        .collect();
    let retired = super::progress::retirements(events);
    if !retired.is_empty()
        && let Ok(asked) = ctx.asked_for(change)
    {
        released.extend(
            retired
                .into_keys()
                .filter(|old| !asked.asks(old))
                .map(str::to_string),
        );
    }
    released
}

/// The versions each change released ([`released_of`]): the gate judges no record of them again. A version the diff's
/// `forced` triggers ask for is not released by retirement (explicit `close` stays released).
pub(crate) fn released_versions(
    ctx: &Context<'_>,
    forced: &BTreeMap<ChangeId, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let releasing: BTreeSet<&ChangeId> = ctx
        .events
        .iter()
        .filter(|event| {
            matches!(
                event.event,
                WorkflowEventKind::Retire | WorkflowEventKind::Close
            )
        })
        .map(|event| &event.change_id)
        .collect();
    releasing
        .into_iter()
        .map(|change| {
            let events = ctx.change_events(change);
            let closed: BTreeSet<&str> = super::progress::closures(&events).into_keys().collect();
            let mut released = released_of(ctx, change, &events);
            if let Some(asked) = forced.get(change) {
                released.retain(|old| !asked.contains(old) || closed.contains(old.as_str()));
            }
            (change.as_str().to_string(), released)
        })
        .collect()
}

/// The changes every `canon gate check` judges: those that govern a shipped subject, closed ones left out, each with when that
/// subject was shipped with it.
fn shipped_judged(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    flows: &FlowChangesIndex,
) -> BTreeMap<ChangeId, DateTime<Utc>> {
    let mut judged = BTreeMap::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_ctx) {
        if subject.status != SubjectStatus::Shipped {
            continue;
        }
        let changes = canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject);
        let governing = crate::brief::governing(repo, gate_ctx, flows, subject, &changes);
        let claimed = canon_gate::asked::claimed_at(gate_ctx, &subject.subject_id)
            .unwrap_or(subject.envelope.at);
        for change in governing.judged() {
            if !gate_ctx.set_aside.is_closed(&change) {
                let at = judged.entry(change).or_insert(claimed);
                *at = claimed.max(*at);
            }
        }
    }
    judged
}

/// The changes a plain `canon gate check` did not judge and `--change` would fail: not closed, not governing a shipped
/// subject, with a workflow event of their own that is not withdrawn and an unsettled step (#380). Empty when the
/// workflows cannot be read: the check has already failed on that.
pub fn unjudged_unsettled(repo: &Path, gate_ctx: &canon_gate::GateContext) -> Vec<ChangeId> {
    let records = gate_ctx.records();
    let (Ok(events), Ok(defs)) = (
        super::record::read_events(repo, records),
        Definitions::load(repo),
    ) else {
        return Vec::new();
    };
    if !defs.configured {
        return Vec::new();
    }
    let with_events: BTreeSet<ChangeId> = counted(&events).map(|e| e.change_id.clone()).collect();
    if with_events.is_empty() {
        return Vec::new();
    }
    let flows = FlowChangesIndex::lazy();
    let judged = shipped_judged(repo, gate_ctx, &flows);
    let wf_ctx = Context::new(repo, defs, events, records, &flows);
    with_events
        .into_iter()
        .filter(|change| !judged.contains_key(change) && !gate_ctx.set_aside.is_closed(change))
        .filter(|change| {
            let found =
                change_completion_violations(repo, &wf_ctx, change, "", true, &BTreeSet::new());
            leveled(gate_ctx, At::Now, found)
                .iter()
                .any(canon_gate::Violation::blocks)
        })
        .collect()
}
