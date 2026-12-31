//! `canon scenarios retire | supersede <SCENARIO_ID>` (#219, #285): a human retires a scenario
//! whose behavior was intentionally removed, or supersedes it with one or more active replacement
//! scenarios.
//!
//! Each decision is one committed [`ScenarioState`] record (`kind=scenario_state`, natural key
//! `(project_id, scenario_id)`). Nothing is deleted from `.feature` files or the append-only
//! ledger. Closed scenarios are excluded from `canon-gate` (`ScenarioFold`, `StalenessCheck`,
//! `ArtifactStoreCheck`, `TestTargetCheck`), from brief flow coverage (`brief_check::flow_scenarios`),
//! and from `dangling` reference counts in `canon query` and `canon status`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::lint::{At, Options, RuleId};
use canon_gate::{GateContext, GateCtx};
use canon_model::{
    Actor, ApprovalRelay, Envelope, ProjectId, RecordKind, RoleId, ScenarioDecision, ScenarioId,
    ScenarioState,
};
use canon_policy::SchemaRegistry;
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::store::Store;
use canon_store::tier::TierQuery;
use chrono::{DateTime, SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize as _, Serialize};

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use crate::inventory::SyncCtx;
use crate::scenario_batch as batch;

/// The scenario lifecycle leaf that runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaf {
    Retire,
    Supersede,
}

impl Leaf {
    pub const fn decision(self) -> ScenarioDecision {
        match self {
            Leaf::Retire => ScenarioDecision::Retired,
            Leaf::Supersede => ScenarioDecision::Superseded,
        }
    }

    const fn word(self) -> &'static str {
        match self {
            Leaf::Retire => "retire",
            Leaf::Supersede => "supersede",
        }
    }

    pub const fn command(self) -> &'static str {
        match self {
            Leaf::Retire => "canon scenarios retire",
            Leaf::Supersede => "canon scenarios supersede",
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Leaf::Retire => "scenarios retire",
            Leaf::Supersede => "scenarios supersede",
        }
    }
}

/// Inputs to `canon scenarios retire | supersede`.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    pub scenario: &'a ScenarioId,
    pub project: Option<&'a ProjectId>,
    pub by: &'a [ScenarioId],
    pub reason: &'a str,
    pub refs: &'a [String],
    pub approver: &'a str,
    pub relayed_via: Option<&'a str>,
    pub relay_ref: Option<&'a str>,
    pub actor: Option<&'a str>,
    pub session: Option<&'a canon_model::SessionId>,
    pub dry_run: bool,
    pub json: bool,
}

/// How many historical records of this scenario stay intact in the ledger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordsKept {
    pub evidence: usize,
    pub reviews: usize,
    pub divergences: usize,
}

/// Inputs to `canon scenarios amend`.
#[derive(Debug, Clone, Copy)]
pub struct AmendCall<'a> {
    pub scenario: &'a ScenarioId,
    pub project: Option<&'a ProjectId>,
    pub reason: &'a str,
    pub refs: &'a [String],
    pub approver: &'a str,
    pub relayed_via: Option<&'a str>,
    pub relay_ref: Option<&'a str>,
    pub actor: Option<&'a str>,
    pub session: Option<&'a canon_model::SessionId>,
    pub dry_run: bool,
    pub json: bool,
}

/// Report emitted by `canon scenarios retire`, `canon scenarios supersede`, and `canon scenarios amend`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioStateReport {
    pub project_id: String,
    pub scenario_id: String,
    /// `retired` or `superseded`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub superseded_by: Vec<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub approver: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrects_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    pub at: String,
    pub records_kept: RecordsKept,
    /// True when the scenario is still declared in a `.feature` file.
    pub feature_present: bool,
    /// True when an identical decision was already recorded and nothing was written.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unchanged: bool,
    /// True under `--dry-run`: nothing was written.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

impl crate::reports::Report for ScenarioStateReport {}

// ------------------------------------------------------------------------------------------------ reading states

/// Every `scenario_state` record in the local ledger, unfolded, for a caller with no loaded
/// [`canon_gate::GateContext`] (one with a context passes its `scenario_states`). Empty when the
/// ledger cannot be read, matching [`crate::change_state::local_states`]; a call is a scan, so a
/// command reads once and passes the records down.
pub(crate) fn local_states(repo: &Path) -> Vec<ScenarioState> {
    let ctx = GateCtx::from_repo(repo);
    let Ok(read) =
        GitTier::new(&ctx.ledger_root).read_shared(&TierQuery::kind(RecordKind::ScenarioState))
    else {
        return Vec::new();
    };
    read.records
        .iter()
        .filter_map(|raw| ScenarioState::deserialize(&raw.0).ok())
        .collect()
}

/// Every `(project_id, scenario_id)` that carries at least one of `states`.
pub(crate) fn closed_scenario_keys(states: &[ScenarioState]) -> BTreeSet<(&str, &str)> {
    states
        .iter()
        .map(|s| (s.project_id.as_str(), s.scenario_id.as_str()))
        .collect()
}

/// Latest effective `ScenarioState` (chain tip) for `(project, scenario)`, when closed.
pub(crate) fn closed_scenario_for<'a>(
    states: &'a [ScenarioState],
    project: &ProjectId,
    scenario: &ScenarioId,
) -> Option<&'a ScenarioState> {
    let group: Vec<&ScenarioState> = states
        .iter()
        .filter(|s| &s.project_id == project && &s.scenario_id == scenario)
        .collect();
    if group.is_empty() {
        return None;
    }
    canon_gate::scenario_lifecycle::resolve_scenario_state_tip(&group)
        .ok()
        .or_else(|| group.last().copied())
}

/// Refusal for commands that must not write to a retired or superseded scenario (`scenarios create`,
/// `evidence add`): `SCENARIO_CONFLICT`, reason `ALREADY_CLOSED`.
pub(crate) fn closed_refusal(
    states: &[ScenarioState],
    project: &ProjectId,
    scenario: &ScenarioId,
) -> Option<CliError> {
    let state = closed_scenario_for(states, project, scenario)?;
    let id = scenario.as_str();
    let replacement_hint = if state.superseded_by.is_empty() {
        format!(
            "scenario `{id}` is retired; pick a new scenario id if behavior is being re-introduced"
        )
    } else {
        let targets: Vec<&str> = state.superseded_by.iter().map(ScenarioId::as_str).collect();
        format!(
            "scenario `{id}` was superseded by {}; use one of its replacement scenario ids instead",
            targets.join(", ")
        )
    };
    Some(
        crate::cli_error::refused(
            "SCENARIO_CONFLICT",
            format!(
                "scenario `{id}` (project `{}`) is {} (decided by {}: {}), so nothing was written for it",
                project.as_str(),
                state.state.as_str(),
                state.approver,
                state.reason
            ),
        )
        .reason("ALREADY_CLOSED")
        .hint(atip::Hint::text(replacement_hint)),
    )
}

// ------------------------------------------------------------------------------------------------ validation & execution

fn check_call(leaf: Leaf, call: &Call<'_>) -> Result<(), CliError> {
    let one_line = |text: &str| !text.trim().is_empty() && !text.contains(['\n', '\r']);
    let command = leaf.command();
    if !one_line(call.approver) {
        return Err(crate::cli_error::refused(
            "APPROVAL_INVALID",
            "--approver must name the human who decided, one non-empty line",
        )
        .field("/approver")
        .hint(atip::Hint::text(format!(
            "pass the human's own name and run `{command}` again"
        ))));
    }
    if !one_line(call.reason) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "--reason must be the human's words, one non-empty line",
        )
        .field("/reason")
        .hint(atip::Hint::text(format!(
            "pass the reason the human gave and run `{command}` again"
        ))));
    }
    if call.refs.iter().any(|r| !one_line(r)) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "--ref must be one non-empty line",
        )
        .field("/ref")
        .hint(atip::Hint::text(format!(
            "give a link, a commit, a file or an issue reference with --ref, then run `{command}` again"
        ))));
    }
    if leaf == Leaf::Supersede && call.by.is_empty() {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`canon scenarios supersede` requires at least one `--by <SCENARIO_ID>` replacement",
        )
        .field("/by")
        .hint(atip::Hint::text(
            "pass one or more active replacement scenario ids with `--by <SCENARIO_ID>`",
        )));
    }
    Ok(())
}

fn authorize(root: &Path, leaf: Leaf, call: &Call<'_>) -> Result<Option<ApprovalRelay>, CliError> {
    let id = call.scenario.as_str();
    let by_part = if leaf == Leaf::Supersede {
        " --by <replacement-id>"
    } else {
        ""
    };
    let human_call = format!(
        "canon scenarios {} {id}{by_part} --reason \"<their words>\" --approver <their name>",
        leaf.word()
    );
    let relay_call = format!(
        "{human_call} --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
    );
    let call_args = crate::relay::Call {
        via: call.relayed_via,
        actor: call.actor,
        approver: Some(call.approver),
        note: Some(call.reason),
        relay_ref: call.relay_ref,
    };
    crate::relay::authorize(leaf.command(), &human_call, &relay_call, root, call_args).map(
        |relay| {
            relay.map(|relay| ApprovalRelay {
                approver: Some(call.approver.to_string()),
                answer: Some(call.reason.to_string()),
                ..relay
            })
        },
    )
}

fn dedup_preserve_order(ids: &[ScenarioId]) -> Vec<ScenarioId> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    out
}

fn same_values(existing: &ScenarioState, leaf: Leaf, call: &Call<'_>, by: &[ScenarioId]) -> bool {
    let refs_eq = existing
        .refs
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>()
        == call
            .refs
            .iter()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
    let relay_ref_same = match (call.relayed_via, call.relay_ref.map(str::trim)) {
        (Some(_), Some(src)) => existing
            .quoted_from
            .as_ref()
            .is_some_and(|q| q.source == src),
        (None, _) => existing.relay.is_none(),
        _ => false,
    };
    existing.state == leaf.decision()
        && existing.reason == call.reason
        && existing.approver == call.approver
        && refs_eq
        && existing.superseded_by == by
        && relay_ref_same
}

fn surface_of(id: &ScenarioId) -> &str {
    let s = id.as_str();
    s.rsplit_once('.').map_or(s, |(surface, _)| surface)
}

fn read_states(registry: &Store) -> Result<Vec<ScenarioState>, CliError> {
    let read = registry
        .query(&TierQuery::kind(RecordKind::ScenarioState))
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    read.records
        .into_iter()
        .map(|raw| {
            serde_json::from_value::<ScenarioState>(raw.0).map_err(|e| {
                crate::read_cause::repo_error(format!(
                    "a stored scenario_state record is malformed: {e}"
                ))
                .hint(atip::Hint::text(
                    crate::served::or("fix or remove the malformed record in `.canon/ledger/kind=scenario_state/`, then run the command again", "the server keeps that record: whoever runs the server repairs it"),
                ))
            })
        })
        .collect()
}

fn load_context(root: &Path) -> Result<GateContext, CliError> {
    GateContext::load(
        GateCtx::from_repo(root),
        &SchemaRegistry::load(),
        Utc::now(),
    )
    .map_err(|e| {
        crate::read_cause::config_error(e.to_string()).hint(atip::Hint::text(format!(
            "fix {}{}, then run the command again",
            crate::served::place("canon.yaml", "canon.yaml"),
            crate::served::or(" (`canon init-check` names the problem)", "")
        )))
    })
}

fn resolve_project_root(
    sync: &SyncCtx,
    ctx: &GateContext,
    explicit: Option<&ProjectId>,
    scenario_id: &ScenarioId,
    states: &[ScenarioState],
) -> Result<(ProjectId, crate::inventory::SpecRoot), CliError> {
    let roots = sync
        .spec_roots(None)
        .map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    if let Some(project) = explicit {
        let found = roots
            .into_iter()
            .find(|r| &r.id == project)
            .ok_or_else(|| {
                crate::cli_error::refused(
                "SPEC_ROOT_NOT_FOUND",
                format!(
                    "no configured `specs.roots[]` entry has id `{}`",
                    project.as_str()
                ),
            )
            .field("/project")
            .hint(atip::Hint::text(
                "pass --project <id> naming a configured spec root (`specs.roots[]` in canon.yaml)",
            ))
            })?;
        return Ok((found.id.clone(), found));
    }
    if roots.len() == 1 {
        let only = roots.into_iter().next().expect("len == 1");
        return Ok((only.id.clone(), only));
    }
    // Multiple roots: infer if exactly one root holds the scenario in `.feature`, ledger history,
    // tombstones, or existing `scenario_state`.
    let mut matching: Vec<crate::inventory::SpecRoot> = Vec::new();
    for root in &roots {
        let in_feature = crate::inventory::scan_feature_corpus(&root.root)
            .into_iter()
            .any(|(id, _, _)| &id == scenario_id);
        let in_ledger = scenario_in_history(ctx, &root.id, scenario_id)
            || states
                .iter()
                .any(|s| s.project_id == root.id && &s.scenario_id == scenario_id);
        if in_feature || in_ledger {
            matching.push(root.clone());
        }
    }
    if matching.len() == 1 {
        let only = matching.into_iter().next().expect("len == 1");
        return Ok((only.id.clone(), only));
    }
    let ids: Vec<&str> = roots.iter().map(|r| r.id.as_str()).collect();
    Err(crate::cli_error::refused(
        "SPEC_ROOT_REQUIRED",
        format!(
            "{} configured `specs.roots[]` entries (ids: {}); pass `--project <id>` to select which one owns `{}`",
            roots.len(),
            ids.join(", "),
            scenario_id.as_str()
        ),
    )
    .field("/project")
    .hint(atip::Hint::text(
        "pass --project <id> naming a configured spec root (`specs.roots[]` in canon.yaml)",
    )))
}

fn scenario_in_history(ctx: &GateContext, project: &ProjectId, scenario: &ScenarioId) -> bool {
    ctx.tombstoned_scenarios
        .contains(&(project.clone(), scenario.clone()))
        || ctx
            .scenarios
            .iter()
            .any(|s| &s.project_id == project && &s.scenario_id == scenario)
        || kept_in(ctx, project, scenario) != RecordsKept::default()
}

fn kept_in(ctx: &GateContext, project: &ProjectId, scenario: &ScenarioId) -> RecordsKept {
    let evidence = ctx.evidence.iter().chain(&ctx.audits).filter_map(|e| {
        let project = e.project_id.as_ref().map(ProjectId::as_str);
        Some((
            RecordKind::Evidence,
            project,
            e.scenario_id.as_ref()?.as_str(),
        ))
    });
    let reviews = ctx.reviews.iter().filter_map(|r| {
        let scenario = r.scenario_id.as_ref()?.as_str();
        Some((RecordKind::Review, Some(r.project_id.as_str()), scenario))
    });
    let divergences = ctx.divergences.iter().map(|d| {
        let project = Some(d.project_id.as_str());
        (RecordKind::Divergence, project, d.scenario_id.as_str())
    });
    records_kept(
        evidence.chain(reviews).chain(divergences),
        project,
        scenario,
    )
}

/// Whether a record that names the spec root `named` is of `project`: evidence written before records named a spec root names
/// none, and is of every one.
pub(crate) fn of_root(named: Option<&str>, project: &str) -> bool {
    named.is_none_or(|named| named == project)
}

/// How many of `records`, each its kind, spec root and scenario, are of `scenario` in spec root `project`: what closing it
/// keeps, and what keeps its number taken once no `.feature` file declares it.
pub(crate) fn records_kept<'a>(
    records: impl IntoIterator<Item = (RecordKind, Option<&'a str>, &'a str)>,
    project: &ProjectId,
    scenario: &ScenarioId,
) -> RecordsKept {
    let mut kept = RecordsKept::default();
    for (kind, of, named) in records {
        if named != scenario.as_str() || !of_root(of, project.as_str()) {
            continue;
        }
        match kind {
            RecordKind::Evidence => kept.evidence += 1,
            RecordKind::Review => kept.reviews += 1,
            RecordKind::Divergence => kept.divergences += 1,
            _ => {}
        }
    }
    kept
}

/// Check whether `target` is reachable from any node in `starts` via `superseded_by` edges in
/// `states` for `project`.
fn creates_cycle(
    states: &[ScenarioState],
    project: &ProjectId,
    target: &ScenarioId,
    starts: &[ScenarioId],
) -> bool {
    let mut adj: BTreeMap<&ScenarioId, Vec<&ScenarioId>> = BTreeMap::new();
    for s in states {
        if &s.project_id == project {
            adj.entry(&s.scenario_id)
                .or_default()
                .extend(s.superseded_by.iter());
        }
    }
    let mut visited: BTreeSet<&ScenarioId> = BTreeSet::new();
    let mut stack: Vec<&ScenarioId> = starts.iter().collect();
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        if !visited.insert(node) {
            continue;
        }
        if let Some(nexts) = adj.get(node) {
            stack.extend(nexts.iter().copied());
        }
    }
    false
}

/// Run `canon scenarios retire | supersede`. Exit `0` when written (or unchanged / dry-run), `2`
/// when refused with nothing written.
pub fn run(repo: &Path, leaf: Leaf, call: &Call<'_>) -> u8 {
    let root = resolve_repo_root(repo);
    let relay = match authorize(&root, leaf, call) {
        Ok(relay) => relay,
        Err(error) => return error.emit(leaf.command(), call.json),
    };
    if let Err(error) = check_call(leaf, call) {
        return error.emit(leaf.command(), call.json);
    }
    match execute(&root, leaf, call, relay) {
        Ok(()) => 0,
        Err(error) => error.emit(leaf.command(), call.json),
    }
}

fn execute(
    root: &Path,
    leaf: Leaf,
    call: &Call<'_>,
    relay: Option<ApprovalRelay>,
) -> Result<(), CliError> {
    // before anything is read: a batch that writes keeps every other writer out from its first judgement on
    batch::hold(root)?;
    let canon_yaml = resolve_canon_yaml(root);
    let registry = crate::stores::open_store(&canon_yaml)
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let sync =
        SyncCtx::from_repo(root).map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    let mut ctx = load_context(root)?;
    crate::inventory::overlay_stale_index(&mut ctx);
    let mut states = read_states(&registry)?;
    states.extend(batch::judged(root));

    let (project_id, spec_root) =
        resolve_project_root(&sync, &ctx, call.project, call.scenario, &states)?;
    let scenario_id = call.scenario;
    let id = scenario_id.as_str();
    let by = if leaf == Leaf::Supersede {
        dedup_preserve_order(call.by)
    } else {
        Vec::new()
    };

    // Scan live `.feature` corpus for `project_id` once.
    let mut live_by_id: BTreeMap<ScenarioId, Vec<String>> = BTreeMap::new();
    for path in canon_fmt::util::feature_files(&spec_root.root) {
        let Some(file) = crate::inventory::feature_file_scan(&path) else {
            continue;
        };
        for s in &file.scan.scenarios {
            if let Ok(parsed) = ScenarioId::parse(&s.scenario_id) {
                live_by_id.insert(parsed, s.case_tags.clone());
            }
        }
    }
    let feature_present = live_by_id.contains_key(scenario_id);

    // 1. Check existing `scenario_state` records for `(project_id, scenario_id)`: detect forks first.
    let existing_for_key: Vec<&ScenarioState> = states
        .iter()
        .filter(|s| s.project_id == project_id && &s.scenario_id == scenario_id)
        .collect();
    let existing = if existing_for_key.is_empty() {
        None
    } else {
        match canon_gate::scenario_lifecycle::resolve_scenario_state_tip(&existing_for_key) {
            Ok(tip) => Some(tip),
            Err(why) => {
                return Err(crate::cli_error::refused(
                    "SCENARIO_CONFLICT",
                    format!(
                        "scenario `{id}` (project `{}`) has conflicting scenario_state records in `.canon/ledger/kind=scenario_state/`: {why}",
                        project_id.as_str(),
                    ),
                )
                .reason("FORKED_STATE")
                .hint(atip::Hint::text(
                    crate::served::operators("inspect `.canon/ledger/kind=scenario_state/` and remove the conflicting duplicate before recording another decision"),
                )));
            }
        }
    };
    let unchanged = match existing {
        Some(prev) if same_values(prev, leaf, call, &by) => true,
        Some(prev) => {
            return Err(crate::cli_error::refused(
                "SCENARIO_CONFLICT",
                format!(
                    "scenario `{id}` (project `{}`) is already {} (decided by {}: {}), so nothing was written",
                    project_id.as_str(),
                    prev.state.as_str(),
                    prev.approver,
                    prev.reason
                ),
            )
            .reason("ALREADY_CLOSED")
            .hint(atip::Hint::text(
                "a retired or superseded scenario is terminal; pass the identical arguments for an idempotent no-op or pick a different scenario id",
            )));
        }
        None => false,
    };

    let mut tolerance = crate::advisory::Tolerance::of(root);
    if !unchanged {
        // 2. Target scenario must exist in `.feature`, ledger history, or index.
        if !feature_present && !scenario_in_history(&ctx, &project_id, scenario_id) {
            return Err(crate::cli_error::refused(
                "SCENARIO_NOT_FOUND",
                format!(
                    "scenario `{id}` does not exist in project `{}` (neither declared in `.feature` files nor referenced by any ledger record)",
                    project_id.as_str()
                ),
            )
            .field("/id")
            .hint(atip::Hint::text(crate::served::or(
                "check the scenario id against `.feature` files or `canon query --kind evidence`",
                "check the scenario id against `canon query --kind evidence` or the feature texts (`canon texts list`, then `canon texts get <id>`)",
            ))));
        }

        // 3. Supersede-specific validations: no self-supersede, every replacement active, no cycles.
        if leaf == Leaf::Supersede {
            if by.iter().any(|rep| rep == scenario_id) {
                return Err(crate::cli_error::refused(
                    "SCENARIO_CONFLICT",
                    format!("scenario `{id}` cannot supersede itself"),
                )
                .reason("SELF_SUPERSEDE")
                .field("/by")
                .hint(atip::Hint::text(
                    "pass one or more active replacement scenario ids distinct from the superseded scenario",
                )));
            }
            for rep in &by {
                if !live_by_id.contains_key(rep) {
                    return Err(crate::cli_error::refused(
                        "SCENARIO_NOT_FOUND",
                        format!(
                            "replacement scenario `{}` is not declared in any `.feature` file under project `{}`",
                            rep.as_str(),
                            project_id.as_str()
                        ),
                    )
                    .field("/by")
                    .hint(atip::Hint::text(
                        "create the replacement scenario first (`canon scenarios create`), then run `canon scenarios supersede`",
                    )));
                }
                if let Some(closed_rep) = states
                    .iter()
                    .find(|s| s.project_id == project_id && &s.scenario_id == rep)
                {
                    return Err(crate::cli_error::refused(
                        "SCENARIO_CONFLICT",
                        format!(
                            "replacement scenario `{}` is already {} and cannot replace `{id}`",
                            rep.as_str(),
                            closed_rep.state.as_str()
                        ),
                    )
                    .reason("REPLACEMENT_NOT_ACTIVE")
                    .field("/by")
                    .hint(atip::Hint::text(
                        "point `--by` at an active scenario that has not been retired or superseded",
                    )));
                }
            }
            if creates_cycle(&states, &project_id, scenario_id, &by) {
                return Err(crate::cli_error::refused(
                    "SCENARIO_CONFLICT",
                    format!("superseding `{id}` by the requested replacement(s) creates a cycle"),
                )
                .reason("CYCLE")
                .field("/by")
                .hint(atip::Hint::text(
                    "point `--by` at an active replacement scenario that does not transitively supersede this scenario",
                )));
            }
        }

        // 4. Surface required-case guard (e.g. `@case:failure`), on what the surface is left with: a batch closes
        // all it names, whatever their order (#468).
        let target_surface = surface_of(scenario_id);
        let closed_by_batch = batch::closes(root, &project_id);
        let closed_in_project: BTreeSet<&ScenarioId> = states
            .iter()
            .filter(|s| s.project_id == project_id)
            .map(|s| &s.scenario_id)
            .chain(&closed_by_batch)
            .collect();
        let remaining_active: Vec<(&ScenarioId, &Vec<String>)> = live_by_id
            .iter()
            .filter(|(sid, _)| {
                *sid != scenario_id
                    && surface_of(sid) == target_surface
                    && !closed_in_project.contains(sid)
                    && !ctx.set_aside.is_set_aside(&project_id, sid)
            })
            .collect();

        if !remaining_active.is_empty() {
            let target_cases = live_by_id.get(scenario_id).map_or(&[][..], Vec::as_slice);
            let policy_cases: &[String] = match &ctx.policy.lint.now(RuleId::CASE_MISSING).options {
                Options::CaseMissing { cases, .. } => cases,
                _ => &[],
            };
            let surface_uses_cases = !target_cases.is_empty()
                || remaining_active.iter().any(|(_, tags)| !tags.is_empty());
            let required: Vec<String> = if !policy_cases.is_empty() {
                policy_cases.to_vec()
            } else if surface_uses_cases {
                vec!["failure".to_string()]
            } else {
                Vec::new()
            };
            for req in &required {
                if target_cases.iter().any(|c| c == req)
                    && !remaining_active
                        .iter()
                        .any(|(_, tags)| tags.iter().any(|c| c == req))
                {
                    let refusal = crate::cli_error::refused(
                        "SCENARIO_CONFLICT",
                        format!(
                            "{} `{id}` would leave feature surface `{target_surface}` with {} active scenario(s) and no `@case:{req}` scenario",
                            leaf.word(),
                            remaining_active.len(),
                        ),
                    )
                    .reason("MISSING_REQUIRED_CASE")
                    .hint(atip::Hint::text(format!(
                        "add another `@case:{req}` scenario on `{target_surface}` first, or retire/supersede the remaining active scenarios on `{target_surface}` so the whole surface closes{}",
                        crate::served::or(
                            " (one `--input` batch can name them all)",
                            "; a canon server judges each element of an `--input` batch alone, so name the ones with that case last",
                        ),
                    )));
                    tolerance.judge(RuleId::CASE_MISSING, At::Now, refusal, id)?;
                }
            }
        }

        // 5. Write-mode guard.
        crate::write_mode::check_kinds_writable(&canon_yaml, &[RecordKind::ScenarioState])?;
    }

    let kept = kept_in(&ctx, &project_id, scenario_id);

    let (stored, at): (ScenarioState, DateTime<Utc>) =
        if let (true, Some(prev)) = (unchanged, existing) {
            (prev.clone(), prev.envelope.at)
        } else {
            let now = Utc::now();
            let resolved_session = crate::authors::resolve_optional_session(call.session)?;
            let actor = if let Some(r) = &relay {
                let base = RoleId::parse(r.role.clone()).map_or_else(
                    |_| Actor::new_unattributed(&r.actor),
                    |role| Actor::new(&r.actor, role),
                );
                match resolved_session {
                    Some(session) => session.attribute(base),
                    None => base,
                }
            } else {
                let base = Actor::new_unattributed(call.approver);
                match resolved_session {
                    Some(session) => session.attribute(base),
                    None => base,
                }
            };
            let relay_source = relay.as_ref().and_then(|_| call.relay_ref.map(str::trim));
            let authority = crate::authority::for_decision(relay_source);
            let mut stored = ScenarioState::new(
                Envelope::current(RecordKind::ScenarioState, now, actor).with_authority(authority),
                project_id.clone(),
                scenario_id.clone(),
                leaf.decision(),
                call.reason,
                call.refs.to_vec(),
                call.approver,
                by,
            );
            if relay.is_some() {
                stored.on_behalf_of = Some(call.approver.trim().to_string());
                stored.quoted_from = crate::relay::quoted_from_of(&crate::relay::Call {
                    via: call.relayed_via,
                    actor: call.actor,
                    approver: Some(call.approver),
                    note: Some(call.reason),
                    relay_ref: call.relay_ref,
                });
            }
            stored.relay = relay;
            stored.envelope.advisory = tolerance.mark();

            let persisted = if call.dry_run || batch::judging() {
                registry.check_persist::<ScenarioState>()
            } else {
                registry.persist(&stored).map(drop)
            };
            persisted.map_err(|e| {
                let message = format!("failed to record scenario_state: {e}; nothing was written");
                crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message)
                    .hint(atip::Hint::text(crate::served::operators(&format!(
                        "check that the ledger directory is writable, then run `{}` again",
                        leaf.command()
                    ))))
            })?;
            batch::note(root, &stored, call.dry_run);
            tolerance.say(leaf.command());
            (stored, now)
        };

    let probe_path = format!(
        ".canon/ledger/kind=scenario_state/{}_{}_00000000.json",
        project_id.as_str(),
        scenario_id.as_str()
    );
    let gitignored = GitCall::new(root)
        .args(["check-ignore", "-q", &probe_path])
        .run()
        .is_ok();
    if gitignored {
        crate::json_out::warn(
            "SCENARIO_STATE_GITIGNORED",
            crate::served::or(
                "`.gitignore` ignores `.canon/ledger/kind=scenario_state/`; add `!.canon/ledger/kind=scenario_state/` so other checkouts and CI see this decision",
                "the server's repository ignores its records of scenario decisions; whoever runs the server removes that ignore rule",
            )
            .to_string(),
        );
    }

    let report = ScenarioStateReport {
        project_id: project_id.as_str().to_string(),
        scenario_id: id.to_string(),
        state: stored.state.as_str().to_string(),
        superseded_by: stored
            .superseded_by
            .iter()
            .map(|s| s.as_str().to_string())
            .collect(),
        reason: stored.reason.clone(),
        refs: stored.refs.clone(),
        approver: stored.approver.clone(),
        corrects_digest: stored.corrects_digest.clone(),
        correction_reason: stored.correction_reason.clone(),
        relay: stored.relay.clone(),
        at: at.to_rfc3339_opts(SecondsFormat::Secs, true),
        records_kept: kept,
        feature_present,
        unchanged,
        dry_run: call.dry_run,
    };

    if unchanged {
        crate::json_out::mark_unchanged();
    }

    use crate::status::{NextStep, StepActor};
    let role = crate::role::Role::current(None).unwrap_or(crate::role::Role::Orchestrator);
    let steps = vec![
        NextStep {
            command: "canon status".into(),
            why: format!(
                "see where the repo stands now that scenario `{}` is {}",
                report.scenario_id, report.state
            ),
            actor: StepActor::Agent,
            role: Some(role),
        },
        NextStep {
            command: "canon gate check".into(),
            why: "run the gate: it evaluates only active scenarios".into(),
            actor: StepActor::Agent,
            role: Some(role),
        },
    ];
    let after = crate::next::After::fixed(steps);
    if call.json {
        crate::json_out::data_with_next_and_meta(
            leaf.id(),
            &report,
            &after,
            serde_json::Value::Null,
        );
    } else {
        let mut out = String::new();
        let verb = if call.dry_run {
            format!("would mark `{id}` {}", report.state)
        } else if unchanged {
            format!("`{id}` is already {} (unchanged)", report.state)
        } else {
            format!("marked `{id}` {}", report.state)
        };
        out.push_str(&format!(
            "{}: {verb} (project `{}`)\n",
            leaf.command(),
            report.project_id
        ));
        if !report.superseded_by.is_empty() {
            out.push_str(&format!(
                "  superseded by: {}\n",
                report.superseded_by.join(", ")
            ));
        }
        out.push_str(&format!(
            "  approver: {}\n  reason: {}\n",
            report.approver, report.reason
        ));
        if feature_present {
            out.push_str(&format!("  note: scenario lines are still in `.feature`; you may delete them{} and run `canon inventory sync`\n", crate::served::within(".canon/specs")));
        }
        if gitignored {
            out.push_str(crate::served::or(
                "  warning (SCENARIO_STATE_GITIGNORED): `.gitignore` ignores `.canon/ledger/kind=scenario_state/`; add `!.canon/ledger/kind=scenario_state/`\n",
                "  warning (SCENARIO_STATE_GITIGNORED): the server's repository ignores its records of scenario decisions; whoever runs the server removes that ignore rule\n",
            ));
        }
        for line in after.lines() {
            out.push_str(&format!("{line}\n"));
        }
        print!("{out}");
    }
    Ok(())
}

/// Run `canon scenarios amend`: append a provenance/approver correction to an existing closed
/// `scenario_state` without deleting or rewriting the prior record.
pub fn run_amend(repo: &Path, call: &AmendCall<'_>) -> u8 {
    const CMD: &str = "canon scenarios amend";
    let root = resolve_repo_root(repo);
    let one_line = |text: &str| !text.trim().is_empty() && !text.contains(['\n', '\r']);
    let id = call.scenario.as_str();
    let human_call = format!(
        "canon scenarios amend {id} --approver <their name> --reason \"<why the approver is amended>\""
    );
    let relay_call = format!(
        "{human_call} --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
    );
    let relay_args = crate::relay::Call {
        via: call.relayed_via,
        actor: call.actor,
        approver: Some(call.approver),
        note: Some(call.reason),
        relay_ref: call.relay_ref,
    };
    let relay = match crate::relay::authorize(CMD, &human_call, &relay_call, &root, relay_args) {
        Ok(relay) => relay.map(|relay| ApprovalRelay {
            approver: Some(call.approver.to_string()),
            answer: Some(call.reason.to_string()),
            ..relay
        }),
        Err(error) => return error.emit(CMD, call.json),
    };
    if !one_line(call.approver) {
        return crate::cli_error::refused(
            "APPROVAL_INVALID",
            "--approver must name the human who decided, one non-empty line",
        )
        .field("/approver")
        .hint(atip::Hint::text(
            "pass the human's own name and run `canon scenarios amend` again",
        ))
        .emit(CMD, call.json);
    }
    if !one_line(call.reason) {
        return crate::cli_error::refused(
            "INPUT_INVALID",
            "--reason must explain why the approver is amended, one non-empty line",
        )
        .field("/reason")
        .hint(atip::Hint::text(
            "pass the reason for the correction and run `canon scenarios amend` again",
        ))
        .emit(CMD, call.json);
    }
    if call.refs.iter().any(|r| !one_line(r)) {
        return crate::cli_error::refused(
            "INPUT_INVALID",
            "--ref must be one non-empty line",
        )
        .field("/ref")
        .hint(atip::Hint::text(
            "give a link, a commit, a file or an issue reference with --ref, then run `canon scenarios amend` again",
        ))
        .emit(CMD, call.json);
    }
    match execute_amend(&root, call, relay) {
        Ok(()) => 0,
        Err(error) => error.emit(CMD, call.json),
    }
}

fn execute_amend(
    root: &Path,
    call: &AmendCall<'_>,
    relay: Option<ApprovalRelay>,
) -> Result<(), CliError> {
    const CMD: &str = "canon scenarios amend";
    batch::hold(root)?;
    let canon_yaml = resolve_canon_yaml(root);
    let registry = crate::stores::open_store(&canon_yaml)
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    let sync =
        SyncCtx::from_repo(root).map_err(|e| crate::read_cause::config_error(e.to_string()))?;
    let mut ctx = load_context(root)?;
    crate::inventory::overlay_stale_index(&mut ctx);
    let mut states = read_states(&registry)?;
    states.extend(batch::judged(root));

    let (project_id, spec_root) =
        resolve_project_root(&sync, &ctx, call.project, call.scenario, &states)?;
    let scenario_id = call.scenario;
    let id = scenario_id.as_str();

    let feature_present = canon_fmt::util::feature_files(&spec_root.root)
        .into_iter()
        .filter_map(|path| crate::inventory::feature_file_scan(&path))
        .any(|file| {
            file.scan
                .scenarios
                .iter()
                .any(|s| s.scenario_id == scenario_id.as_str())
        });

    let existing_for_key: Vec<&ScenarioState> = states
        .iter()
        .filter(|s| s.project_id == project_id && &s.scenario_id == scenario_id)
        .collect();
    if existing_for_key.is_empty() {
        return Err(crate::cli_error::refused(
            "SCENARIO_NOT_FOUND",
            format!(
                "scenario `{id}` (project `{}`) has no recorded `scenario_state` to amend",
                project_id.as_str()
            ),
        )
        .field("/id")
        .hint(atip::Hint::text(
            "retire or supersede the scenario first (`canon scenarios retire` or `canon scenarios supersede`)",
        )));
    }
    let tip = canon_gate::scenario_lifecycle::resolve_scenario_state_tip(&existing_for_key)
        .map_err(|why| {
            crate::cli_error::refused(
                "SCENARIO_CONFLICT",
                format!(
                    "scenario `{id}` (project `{}`) has conflicting scenario_state records in `.canon/ledger/kind=scenario_state/`: {why}",
                    project_id.as_str(),
                ),
            )
            .reason("FORKED_STATE")
            .hint(atip::Hint::text(crate::served::operators(
                "inspect `.canon/ledger/kind=scenario_state/` and resolve the fork before amending",
            )))
        })?;

    let relay_ref_same = match (call.relayed_via, call.relay_ref.map(str::trim)) {
        (Some(_), Some(src)) => tip.quoted_from.as_ref().is_some_and(|q| q.source == src),
        (None, _) => tip.relay.is_none(),
        _ => false,
    };
    let unchanged = tip.approver == call.approver
        && tip.correction_reason.as_deref() == Some(call.reason)
        && relay_ref_same;

    let kept = kept_in(&ctx, &project_id, scenario_id);
    let (stored, at) = if unchanged {
        (tip.clone(), tip.envelope.at)
    } else {
        crate::write_mode::check_kinds_writable(&canon_yaml, &[RecordKind::ScenarioState])?;
        let now = Utc::now();
        let resolved_session = crate::authors::resolve_optional_session(call.session)?;
        let actor = if let Some(r) = &relay {
            let base = RoleId::parse(r.role.clone()).map_or_else(
                |_| Actor::new_unattributed(&r.actor),
                |role| Actor::new(&r.actor, role),
            );
            match resolved_session {
                Some(session) => session.attribute(base),
                None => base,
            }
        } else {
            let base = Actor::new_unattributed(call.approver);
            match resolved_session {
                Some(session) => session.attribute(base),
                None => base,
            }
        };
        let relay_source = relay.as_ref().and_then(|_| call.relay_ref.map(str::trim));
        let authority = crate::authority::for_decision(relay_source);
        let tip_digest = canon_gate::scenario_lifecycle::scenario_state_digest(tip);
        let mut refs = tip.refs.clone();
        for extra in call.refs {
            if !refs.iter().any(|existing| existing == extra) {
                refs.push(extra.clone());
            }
        }
        let mut stored = ScenarioState::new(
            Envelope::current(RecordKind::ScenarioState, now, actor).with_authority(authority),
            project_id.clone(),
            scenario_id.clone(),
            tip.state,
            tip.reason.clone(),
            refs,
            call.approver,
            tip.superseded_by.clone(),
        );
        stored.corrects_digest = Some(tip_digest);
        stored.correction_reason = Some(call.reason.to_string());
        if relay.is_some() {
            stored.on_behalf_of = Some(call.approver.trim().to_string());
            stored.quoted_from = crate::relay::quoted_from_of(&crate::relay::Call {
                via: call.relayed_via,
                actor: call.actor,
                approver: Some(call.approver),
                note: Some(call.reason),
                relay_ref: call.relay_ref,
            });
        }
        stored.relay = relay;

        let persisted = if call.dry_run || batch::judging() {
            registry.check_persist::<ScenarioState>()
        } else {
            registry.persist(&stored).map(drop)
        };
        persisted.map_err(|e| {
            let message = format!("failed to record scenario_state amendment: {e}; nothing was written");
            crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message)
                .hint(atip::Hint::text(crate::served::operators(
                    "check that the ledger directory is writable, then run `canon scenarios amend` again",
                )))
        })?;
        batch::note(root, &stored, call.dry_run);
        (stored, now)
    };

    let report = ScenarioStateReport {
        project_id: project_id.as_str().to_string(),
        scenario_id: id.to_string(),
        state: stored.state.as_str().to_string(),
        superseded_by: stored
            .superseded_by
            .iter()
            .map(|s| s.as_str().to_string())
            .collect(),
        reason: stored.reason.clone(),
        refs: stored.refs.clone(),
        approver: stored.approver.clone(),
        corrects_digest: stored.corrects_digest.clone(),
        correction_reason: stored.correction_reason.clone(),
        relay: stored.relay.clone(),
        at: at.to_rfc3339_opts(SecondsFormat::Secs, true),
        records_kept: kept,
        feature_present,
        unchanged,
        dry_run: call.dry_run,
    };

    if unchanged {
        crate::json_out::mark_unchanged();
    }

    use crate::status::{NextStep, StepActor};
    let role = crate::role::Role::current(None).unwrap_or(crate::role::Role::Orchestrator);
    let steps = vec![NextStep {
        command: "canon gate check".into(),
        why: "verify the amendment chain passes the gate cleanly".into(),
        actor: StepActor::Agent,
        role: Some(role),
    }];
    let after = crate::next::After::fixed(steps);
    if call.json {
        crate::json_out::data_with_next_and_meta(
            "scenarios amend",
            &report,
            &after,
            serde_json::Value::Null,
        );
    } else {
        let verb = if call.dry_run {
            format!("would amend `{id}` ({})", report.state)
        } else if unchanged {
            format!("`{id}` is already amended (unchanged)")
        } else {
            format!("amended `{id}` ({})", report.state)
        };
        println!("{CMD}: {verb} (project `{}`)", report.project_id);
        println!("  approver: {}", report.approver);
        if let Some(why) = &report.correction_reason {
            println!("  correction: {why}");
        }
        for line in after.lines() {
            println!("{line}");
        }
    }
    Ok(())
}
