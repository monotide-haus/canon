//! Scenario lifecycle integrity (`ScenarioStateCheck`) and deleted test target detection
//! (`TestTargetCheck`) for `canon-gate` (#219, #285).
//!
//! - [`ScenarioStateCheck`] runs unconditionally and fails closed with
//!   [`FailureClass::MalformedEvidence`] whenever `.canon/ledger/kind=scenario_state/` holds two
//!   or more distinct records for one `(project_id, scenario_id)` (a fork across branches) or any
//!   supersession cycle across `superseded_by` edges.
//! - [`TestTargetCheck`] runs unconditionally (independent of `staleness.mode` and `code_tree`,
//!   mirroring [`crate::artifact_store::ArtifactStoreCheck`]). It walks the latest winning
//!   `Faithful` evidence record per `(subject, role)` cell, skipping undeclared/tombstoned,
//!   `set_aside`, and `scenario_state`-closed scenarios. For every attachment carrying
//!   `test_file: Some(rel_path)`, it verifies `rel_path` stays inside the repository, exists as a
//!   regular file, and still contains `test_symbol` when present, emitting
//!   [`FailureClass::StaleEvidence`] otherwise. On a server the file is the one the commit it judges
//!   holds ([`canon_store::code_commit`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use canon_model::{EvidenceRecord, EvidenceVerdict, ProjectId, ScenarioId, ScenarioState};
use canon_store::code_commit;
use canon_store::fold_latest_by_key;
use chrono::{DateTime, Utc};

use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};
use crate::spec_coverage::latest_scenario;

/// Unconditional check rejecting forked `scenario_state` records (two distinct records for one
/// `(project_id, scenario_id)`) and supersession cycles.
#[derive(Debug)]
pub struct ScenarioStateCheck;

impl GateCheck for ScenarioStateCheck {
    fn name(&self) -> &'static str {
        "scenario-state"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        validate_scenario_states(&ctx.scenario_states)
    }
}

/// Validate `states` for conflicting duplicates per `(project_id, scenario_id)` and for
/// supersession cycles across `superseded_by` edges.
pub fn validate_scenario_states(states: &[ScenarioState]) -> Vec<Violation> {
    if states.is_empty() {
        return Vec::new();
    }
    let mut violations = Vec::new();

    // 1. Detect forks: two or more distinct records for the same `(project_id, scenario_id)`.
    let mut by_key: BTreeMap<(&ProjectId, &ScenarioId), Vec<&ScenarioState>> = BTreeMap::new();
    for state in states {
        by_key
            .entry((&state.project_id, &state.scenario_id))
            .or_default()
            .push(state);
    }

    for ((project_id, scenario_id), group) in &by_key {
        let mut distinct_digests: BTreeSet<String> = BTreeSet::new();
        let mut states_seen: BTreeSet<&str> = BTreeSet::new();
        for record in group {
            let dig = record
                .envelope
                .digest
                .clone()
                .or_else(|| {
                    serde_json::to_value(record)
                        .ok()
                        .and_then(|v| canon_model::record_jcs_digest(&v).ok())
                })
                .unwrap_or_default();
            distinct_digests.insert(dig);
            states_seen.insert(record.state.as_str());
        }
        if distinct_digests.len() > 1 {
            let state_list: Vec<&str> = states_seen.into_iter().collect();
            let dig_list: Vec<&str> = distinct_digests
                .iter()
                .map(|d| d.get(..19).unwrap_or(d.as_str()))
                .collect();
            violations.push(Violation::new(
                FailureClass::MalformedEvidence,
                scenario_id.as_str(),
                format!(
                    "conflicting scenario_state records for `{}` (project `{}`): {} distinct decisions ({}) [{}] — resolve the fork in `.canon/ledger/kind=scenario_state/`",
                    scenario_id.as_str(),
                    project_id.as_str(),
                    distinct_digests.len(),
                    state_list.join(", "),
                    dig_list.join(", "),
                ),
            ));
        }
    }

    // 2. Detect cycles across `superseded_by` edges per `project_id`.
    let mut adj: BTreeMap<&ProjectId, BTreeMap<&ScenarioId, BTreeSet<&ScenarioId>>> =
        BTreeMap::new();
    for state in states {
        let entry = adj
            .entry(&state.project_id)
            .or_default()
            .entry(&state.scenario_id)
            .or_default();
        for next in &state.superseded_by {
            entry.insert(next);
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Color {
        White,
        Gray,
        Black,
    }

    fn dfs<'a>(
        node: &'a ScenarioId,
        graph: &BTreeMap<&'a ScenarioId, BTreeSet<&'a ScenarioId>>,
        color: &mut BTreeMap<&'a ScenarioId, Color>,
        stack: &mut Vec<&'a ScenarioId>,
        cycles: &mut BTreeSet<Vec<String>>,
    ) {
        color.insert(node, Color::Gray);
        stack.push(node);
        if let Some(neighbors) = graph.get(node) {
            for &next in neighbors {
                match color.get(next).copied().unwrap_or(Color::White) {
                    Color::White => dfs(next, graph, color, stack, cycles),
                    Color::Gray => {
                        if let Some(pos) = stack.iter().position(|n| *n == next) {
                            let mut ring: Vec<String> = stack[pos..]
                                .iter()
                                .map(|id| id.as_str().to_string())
                                .collect();
                            // Canonicalize cycle rotation for deterministic reporting.
                            if let Some((min_idx, _)) =
                                ring.iter().enumerate().min_by(|(_, a), (_, b)| a.cmp(b))
                            {
                                ring.rotate_left(min_idx);
                            }
                            cycles.insert(ring);
                        }
                    }
                    Color::Black => {}
                }
            }
        }
        stack.pop();
        color.insert(node, Color::Black);
    }

    for (project_id, graph) in &adj {
        let mut color: BTreeMap<&ScenarioId, Color> = BTreeMap::new();
        let mut stack: Vec<&ScenarioId> = Vec::new();
        let mut cycles: BTreeSet<Vec<String>> = BTreeSet::new();
        for &node in graph.keys() {
            if color.get(node).copied().unwrap_or(Color::White) == Color::White {
                dfs(node, graph, &mut color, &mut stack, &mut cycles);
            }
        }
        for ring in cycles {
            let subject = ring.first().cloned().unwrap_or_default();
            let mut chain = ring.clone();
            if let Some(first) = ring.first() {
                chain.push(first.clone());
            }
            violations.push(Violation::new(
                FailureClass::MalformedEvidence,
                subject,
                format!(
                    "supersession cycle in scenario_state (project `{}`): {} — remove the cyclic record in `.canon/ledger/kind=scenario_state/`",
                    project_id.as_str(),
                    chain.join(" -> "),
                ),
            ));
        }
    }

    violations.sort_by(|a, b| (&a.subject, &a.detail).cmp(&(&b.subject, &b.detail)));
    violations
}

/// Unconditional check verifying that every latest passing (`Faithful`) evidence cell carrying a
/// bound `test_file` (and optional `test_symbol`) still has that test file and symbol present in
/// the repository (#285).
#[derive(Debug)]
pub struct TestTargetCheck;

impl GateCheck for TestTargetCheck {
    fn name(&self) -> &'static str {
        "test-targets"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        let green = latest_active_green_records(ctx);
        if green.is_empty() {
            return Vec::new();
        }
        let repo = &ctx.ctx.repo;
        let canonical_repo = repo.canonicalize().ok();
        let mut content_cache: HashMap<PathBuf, Option<String>> = HashMap::new();
        let mut committed: HashMap<&str, bool> = HashMap::new();
        let mut violations = Vec::new();

        for (subject, record) in green {
            let mut seen_targets: BTreeSet<(&str, Option<&str>)> = BTreeSet::new();
            for attachment in &record.attachments {
                let Some(rel_path) = attachment.test_file.as_deref() else {
                    continue;
                };
                let symbol = attachment.test_symbol.as_deref();
                if !seen_targets.insert((rel_path, symbol)) {
                    continue;
                }
                let case_label = attachment
                    .case
                    .as_deref()
                    .map_or_default(|c| format!(" (case `{c}`)"));

                // Keyed as the file would lie in a checkout, so its text is read once however many cells bind it.
                let in_commit = *committed.entry(rel_path).or_insert_with(|| {
                    let held = code_commit::committed(repo, rel_path).ok().flatten();
                    if let Some(bytes) = held {
                        content_cache.insert(repo.join(rel_path), String::from_utf8(bytes).ok());
                        return true;
                    }
                    false
                });
                let resolved = if in_commit {
                    Some(repo.join(rel_path))
                } else {
                    resolve_safe_repo_file(repo, canonical_repo.as_deref(), rel_path)
                };
                let Some(resolved) = resolved else {
                    violations.push(Violation::new(
                        FailureClass::StaleEvidence,
                        subject.clone(),
                        format!(
                            "bound test file `{rel_path}`{case_label} is missing or outside the repository — re-run and re-attest with `canon evidence add`, or retire/supersede the scenario if removed intentionally"
                        ),
                    ));
                    continue;
                };

                if let Some(sym) = symbol {
                    let text = content_cache
                        .entry(resolved.clone())
                        .or_insert_with(|| std::fs::read_to_string(&resolved).ok());
                    let found = text.as_deref().is_some_and(|body| body.contains(sym));
                    if !found {
                        violations.push(Violation::new(
                            FailureClass::StaleEvidence,
                            subject.clone(),
                            format!(
                                "bound test target `{sym}` is no longer present in `{rel_path}`{case_label} — the backing test was deleted or renamed; re-run and re-attest with `canon evidence add`, or retire/supersede the scenario"
                            ),
                        ));
                    }
                }
            }
        }

        violations.sort_by(|a, b| (&a.subject, &a.detail).cmp(&(&b.subject, &b.detail)));
        violations
    }
}

struct Candidate<'a> {
    subject: String,
    role: Option<String>,
    at: DateTime<Utc>,
    schema: u32,
    digest: String,
    scenario: bool,
    record: &'a EvidenceRecord,
}

impl Candidate<'_> {
    fn is_skipped_scenario(&self, ctx: &GateContext) -> bool {
        let (true, Some(project), Some(scenario)) = (
            self.scenario,
            &self.record.project_id,
            &self.record.scenario_id,
        ) else {
            return false;
        };
        if ctx.set_aside.is_set_aside(project, scenario)
            || ctx.is_scenario_closed(project, scenario)
        {
            return true;
        }
        latest_scenario(ctx, project, scenario).is_none()
            && (!ctx.scenarios.is_empty()
                || ctx
                    .tombstoned_scenarios
                    .contains(&(project.clone(), scenario.clone())))
    }
}

fn latest_active_green_records(ctx: &GateContext) -> Vec<(String, &EvidenceRecord)> {
    let stamps = &ctx.evidence_index().stamps;
    let candidates = ctx.evidence.iter().enumerate().flat_map(|(i, record)| {
        let role = record
            .envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string());
        let digest = match &stamps[i] {
            Some(stamp) => stamp.digest.clone(),
            None => canon_store::partition::content_digest(
                &serde_json::to_value(record).unwrap_or_default(),
            ),
        };
        CellSubject::all_of(record).map(move |subject| Candidate {
            scenario: matches!(subject, CellSubject::Scenario(_)),
            subject: subject.as_str().to_string(),
            role: role.clone(),
            at: record.envelope.at,
            schema: record.envelope.schema,
            digest: digest.clone(),
            record,
        })
    });

    fold_latest_by_key(
        candidates,
        |c| (c.subject.clone(), c.role.clone()),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .filter(|c| c.record.verification_verdict() == Some(EvidenceVerdict::Faithful))
    .filter(|c| !c.is_skipped_scenario(ctx))
    .filter(|c| c.record.attachments.iter().any(|a| a.test_file.is_some()))
    .map(|c| (c.subject, c.record))
    .collect()
}

/// Validate `rel_path` is a safe repository-relative file inside `repo` that currently exists as
/// a regular file (rejecting absolute paths, `..`, backslashes, NUL bytes, and symlinks escaping
/// `canonical_repo`).
fn resolve_safe_repo_file(
    repo: &Path,
    canonical_repo: Option<&Path>,
    rel_path: &str,
) -> Option<PathBuf> {
    if rel_path.is_empty() || rel_path.contains('\0') || rel_path.contains('\\') {
        return None;
    }
    let path = Path::new(rel_path);
    if path.is_absolute() {
        return None;
    }
    if !path
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let joined = repo.join(path);
    let canonical = joined.canonicalize().ok()?;
    let root = canonical_repo?;
    if !canonical.starts_with(root) {
        return None;
    }
    let meta = std::fs::metadata(&canonical).ok()?;
    meta.is_file().then_some(canonical)
}
