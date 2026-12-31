//! Scenario lifecycle integrity (`ScenarioStateCheck`) and deleted test target detection
//! (`TestTargetCheck`) for `canon-gate` (#219, #285).
//!
//! - [`ScenarioStateCheck`] runs unconditionally and fails closed with
//!   [`FailureClass::MalformedEvidence`] whenever `.canon/ledger/kind=scenario_state/` holds two
//!   or more distinct records for one `(project_id, scenario_id)` (a fork across branches) or any
//!   supersession cycle across `superseded_by` edges.
//! - [`TestTargetCheck`] runs unconditionally (independent of the level of `evidence-stale` and `code_tree`,
//!   mirroring [`crate::artifact_store::ArtifactStoreCheck`]). It walks the latest winning
//!   `Faithful` evidence record per `(subject, role)` cell, skipping undeclared/tombstoned,
//!   `set_aside`, and `scenario_state`-closed scenarios. For every attachment carrying
//!   `test_file: Some(rel_path)`, it verifies `rel_path` stays inside the repository, exists as a
//!   regular file, and still contains `test_symbol` when present, emitting
//!   [`FailureClass::StaleEvidence`] otherwise. On a server the file is the one the commit it judges
//!   holds ([`canon_store::code_commit`]).
//! - [`test_targets`] (0.68, `docs/design/050-test-targets.md`) judges what the file rule cannot: a case
//!   whose report named no file, looked up by name in the tree ([`crate::test_tree`]), and a Rust
//!   symbol that survives only inside a longer word. What is missing is a violation of the lint rule
//!   `test-missing` ([`TestTargetCheck`]), at its level; what cannot be told, `canon gate check`
//!   says as an advisory.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use canon_model::{
    EvidenceAttachment, EvidenceRecord, EvidenceVerdict, ProjectId, ReportFormat, ScenarioId,
    ScenarioState,
};
use canon_store::code_commit;
use canon_store::fold_latest_by_key;
use chrono::{DateTime, Utc};
use quick_xml::events::{BytesStart, Event};

use crate::artifact_store::working_tree_path;
use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};
use crate::lint::{At, Level, RuleId};
use crate::spec_coverage::latest_scenario;
use crate::test_tree::{Look, TestTree};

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

/// Compute the canonical content digest of a `ScenarioState` record.
pub fn scenario_state_digest(record: &ScenarioState) -> String {
    record
        .envelope
        .digest
        .clone()
        .or_else(|| {
            serde_json::to_value(record)
                .ok()
                .and_then(|v| canon_model::record_jcs_digest(&v).ok())
        })
        .unwrap_or_default()
}

/// Resolve the tip of a linear `corrects_digest` amendment chain for one `(project_id, scenario_id)`.
///
/// Returns `Ok(tip)` when `group` contains either a single unique record (with no `corrects_digest`)
/// or a single linear chain of append-only amendments where each amending record references the digest
/// of its unique predecessor and preserves `state` and `superseded_by`. Returns `Err(reason)` on a
/// fork, dangling `corrects_digest`, mutated decision, or cycle.
pub fn resolve_scenario_state_tip<'a>(
    group: &[&'a ScenarioState],
) -> Result<&'a ScenarioState, String> {
    let mut by_digest: BTreeMap<String, &'a ScenarioState> = BTreeMap::new();
    for &record in group {
        let dig = scenario_state_digest(record);
        by_digest.entry(dig).or_insert(record);
    }
    if by_digest.is_empty() {
        return Err("empty scenario_state group".to_string());
    }
    if by_digest.len() == 1 {
        let (&ref dig, &only) = by_digest.iter().next().expect("len == 1");
        if let Some(target) = only.corrects_digest.as_deref() {
            return Err(format!(
                "scenario_state record `{}` declares `corrects_digest: {target}` with no matching predecessor",
                dig.get(..19).unwrap_or(dig.as_str())
            ));
        }
        return Ok(only);
    }

    let mut roots: Vec<(&String, &'a ScenarioState)> = Vec::new();
    let mut child_of: BTreeMap<&str, (&String, &'a ScenarioState)> = BTreeMap::new();
    for (dig, &record) in &by_digest {
        match record.corrects_digest.as_deref() {
            None => roots.push((dig, record)),
            Some(parent) => {
                if !by_digest.contains_key(parent) {
                    return Err(format!(
                        "dangling `corrects_digest: {}` (predecessor record not found)",
                        parent.get(..19).unwrap_or(parent)
                    ));
                }
                if child_of.insert(parent, (dig, record)).is_some() {
                    return Err(format!(
                        "multiple amendments point to the same predecessor `{}`",
                        parent.get(..19).unwrap_or(parent)
                    ));
                }
            }
        }
    }

    if roots.len() != 1 {
        let states_seen: BTreeSet<&str> = by_digest.values().map(|r| r.state.as_str()).collect();
        let state_list: Vec<&str> = states_seen.into_iter().collect();
        let dig_list: Vec<&str> = by_digest
            .keys()
            .map(|d| d.get(..19).unwrap_or(d.as_str()))
            .collect();
        return Err(format!(
            "{} distinct decisions ({}) [{}]",
            by_digest.len(),
            state_list.join(", "),
            dig_list.join(", ")
        ));
    }

    let (root_dig, root) = roots[0];
    let mut cur_dig = root_dig;
    let mut cur = root;
    let mut visited = 1usize;
    while let Some(&(next_dig, next_rec)) = child_of.get(cur_dig.as_str()) {
        if next_rec.state != root.state || next_rec.superseded_by != root.superseded_by {
            return Err(format!(
                "amendment `{}` changed decision state or superseded_by from the original record",
                next_dig.get(..19).unwrap_or(next_dig.as_str())
            ));
        }
        cur_dig = next_dig;
        cur = next_rec;
        visited += 1;
        if visited > by_digest.len() {
            return Err("cycle in `corrects_digest` amendment chain".to_string());
        }
    }

    if visited != by_digest.len() {
        return Err("disconnected or cyclic `corrects_digest` amendment chain".to_string());
    }
    Ok(cur)
}

/// Return the effective (latest tip) `ScenarioState` record for each `(project_id, scenario_id)`.
pub fn latest_scenario_states(states: &[ScenarioState]) -> Vec<&ScenarioState> {
    let mut by_key: BTreeMap<(&ProjectId, &ScenarioId), Vec<&ScenarioState>> = BTreeMap::new();
    for state in states {
        by_key
            .entry((&state.project_id, &state.scenario_id))
            .or_default()
            .push(state);
    }
    by_key
        .into_values()
        .filter_map(|group| {
            resolve_scenario_state_tip(&group)
                .ok()
                .or_else(|| group.last().copied())
        })
        .collect()
}

/// Validate `states` for conflicting duplicates per `(project_id, scenario_id)` and for
/// supersession cycles across `superseded_by` edges.
pub fn validate_scenario_states(states: &[ScenarioState]) -> Vec<Violation> {
    if states.is_empty() {
        return Vec::new();
    }
    let mut violations = Vec::new();

    // 1. Detect forks or invalid amendment chains per `(project_id, scenario_id)`.
    let mut by_key: BTreeMap<(&ProjectId, &ScenarioId), Vec<&ScenarioState>> = BTreeMap::new();
    for state in states {
        by_key
            .entry((&state.project_id, &state.scenario_id))
            .or_default()
            .push(state);
    }

    for ((project_id, scenario_id), group) in &by_key {
        if let Err(reason) = resolve_scenario_state_tip(group) {
            violations.push(Violation::new(
                FailureClass::MalformedEvidence,
                scenario_id.as_str(),
                format!(
                    "conflicting scenario_state records for `{}` (project `{}`): {reason} — resolve the fork in `.canon/ledger/kind=scenario_state/`",
                    scenario_id.as_str(),
                    project_id.as_str(),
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

/// Unconditional check that the tests behind every latest passing (`Faithful`) evidence cell are
/// still in the repository: the bound `test_file` and `test_symbol` (#285), and, unless
/// `test-missing` is off, what [`test_targets`] finds missing.
#[derive(Debug)]
pub struct TestTargetCheck;

impl GateCheck for TestTargetCheck {
    fn name(&self) -> &'static str {
        "test-targets"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        let mut violations: Vec<Violation> = missing_tests(ctx).into_iter().map(|(subject, test, level)| {
            Violation::new(
                FailureClass::StaleEvidence,
                subject,
                format!("{test} — the backing test was deleted or renamed; re-run and re-attest with `canon evidence add`, or retire/supersede the scenario"),
            )
            .lint(RuleId::TEST_MISSING, level)
        }).collect();
        let repo = &ctx.ctx.repo;
        let canonical_repo = repo.canonicalize().ok();
        let mut content_cache: HashMap<PathBuf, Option<String>> = HashMap::new();
        let mut committed: HashMap<&str, bool> = HashMap::new();

        for (subject, record) in latest_active_green_records(ctx) {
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

    let faithful_by_role = fold_latest_by_key(
        candidates,
        |c| (c.subject.clone(), c.role.clone()),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .filter(|c| c.record.verification_verdict() == Some(EvidenceVerdict::Faithful))
    .filter(|c| !c.is_skipped_scenario(ctx));

    fold_latest_by_key(
        faithful_by_role,
        |c| c.subject.clone(),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .map(|c| (c.subject, c.record))
    .collect()
}

/// What the latest passing records say of tests in the part `test-missing` decides about (0.68): what the file
/// rule of [`TestTargetCheck`] passes.
#[derive(Debug, Default)]
pub struct TargetFindings {
    /// By subject: each test its records name that is not there, as a clause naming it, with when the newest of those records
    /// was written.
    pub missing: BTreeMap<String, BTreeMap<String, DateTime<Utc>>>,
    /// Subjects with a test canon could not look up.
    pub untold: BTreeSet<String>,
}

impl TargetFindings {
    fn miss(&mut self, subject: &str, test: String, at: DateTime<Utc>) {
        let newest = self
            .missing
            .entry(subject.to_string())
            .or_default()
            .entry(test)
            .or_insert(at);
        *newest = at.max(*newest);
    }
}

/// The tests of [`TargetFindings::missing`] with their subject, each at the level `test-missing` has for the evidence that
/// names it. At `off` no tree is read.
pub fn missing_tests(ctx: &GateContext) -> Vec<(&str, &str, Level)> {
    if ctx.policy.lint.now(RuleId::TEST_MISSING).level == Level::Off {
        return Vec::new();
    }
    test_targets(ctx)
        .missing
        .iter()
        .flat_map(|(subject, tests)| tests.iter().map(move |(test, at)| (subject, test, *at)))
        .filter_map(|(subject, test, at)| {
            // The rule has no option: when the evidence was recorded is all it turns on.
            let level = ctx.lint(RuleId::TEST_MISSING, || At::Record(at), subject, |_| true)?;
            Some((subject.as_str(), test.as_str(), level))
        })
        .collect()
}

/// [`TargetFindings`] of `ctx`, found once: the tree is listed and read once for every record together.
pub fn test_targets(ctx: &GateContext) -> &TargetFindings {
    ctx.derived.test_targets.get_or_init(|| find_targets(ctx))
}

fn find_targets(ctx: &GateContext) -> TargetFindings {
    let repo = &ctx.ctx.repo;
    let canonical_repo = repo.canonicalize().ok();
    let green = latest_active_green_records(ctx);
    let mut found = TargetFindings::default();
    // The cases that are named by name only, and the reports that say whose they are, each read once.
    let mut by_name: Vec<(&str, &str, &str, DateTime<Utc>)> = Vec::new();
    let mut reports: HashMap<&str, Option<CargoReport>> = HashMap::new();
    let mut texts: HashMap<&str, Option<String>> = HashMap::new();
    for (subject, record) in &green {
        for attachment in &record.attachments {
            let (Some(format), Some(case)) = (attachment.format, attachment.case.as_deref()) else {
                continue;
            };
            if let Some(rel_path) = attachment.test_file.as_deref() {
                // A function renamed by adding to its name: the old name is still in the file, inside the new one.
                let Some(symbol) = attachment.test_symbol.as_deref().filter(|symbol| {
                    rel_path.ends_with(".rs")
                        && case.trim_end_matches("()").rsplit("::").next() == Some(*symbol)
                }) else {
                    continue;
                };
                let text = texts
                    .entry(rel_path)
                    .or_insert_with(|| target_text(repo, canonical_repo.as_deref(), rel_path));
                if text
                    .as_deref()
                    .is_some_and(|text| text.contains(symbol) && !has_word(text, symbol))
                {
                    found.miss(
                        subject,
                        format!("bound test target `{symbol}` is only part of a longer word in `{rel_path}`"),
                        record.envelope.at,
                    );
                }
            } else if format == ReportFormat::Junit {
                reports.entry(&attachment.sha256).or_insert_with(|| {
                    report_bytes(repo, attachment).and_then(|b| read_report(&b))
                });
                by_name.push((subject, case, &attachment.sha256, record.envelope.at));
            } else {
                found.untold.insert(subject.clone());
            }
        }
    }
    if by_name.is_empty() {
        return found;
    }
    let tree = TestTree::read(repo, by_name.iter().map(|&(_, case, _, _)| case));
    for (subject, case, sha256, at) in by_name {
        let report = reports.get(sha256).and_then(Option::as_ref);
        match look_up(tree.as_ref(), report, case) {
            (Look::Found, _) => {}
            (Look::Untold, _) => {
                found.untold.insert(subject.to_string());
            }
            (Look::Gone, package) => {
                found.miss(
                    subject,
                    format!("test `{case}` of package `{package}` is nowhere in the tree"),
                    at,
                );
            }
        }
    }
    found
}

/// What the tree says of `case` in every package its report names for it, with the package it is gone from.
fn look_up<'r>(
    tree: Option<&TestTree<'_>>,
    report: Option<&'r CargoReport>,
    case: &str,
) -> (Look, &'r str) {
    let (Some(tree), Some(report)) = (tree, report) else {
        return (Look::Untold, "");
    };
    let Some(packages) = report.cases.get(case) else {
        return (Look::Untold, "");
    };
    // Another runner's `classname` is no package of the tree; a cargo report of a package that was removed says so by
    // being nextest's.
    if packages.is_empty()
        || !(report.nextest || packages.iter().any(|package| tree.has_package(package)))
    {
        return (Look::Untold, "");
    }
    let mut all = Look::Found;
    for package in packages {
        match tree.look_up(package, case) {
            Look::Gone => return (Look::Gone, package),
            Look::Untold => all = Look::Untold,
            Look::Found => {}
        }
    }
    (all, "")
}

/// What a JUnit report says of whose its cases are.
#[derive(Debug, Default)]
struct CargoReport {
    /// The report is `cargo nextest`'s by its name.
    nextest: bool,
    /// By case name: the packages the `classname`s of that name start with.
    cases: HashMap<String, BTreeSet<String>>,
}

fn read_report(bytes: &[u8]) -> Option<CargoReport> {
    let attribute = |element: &BytesStart<'_>, name: &str| {
        element
            .try_get_attribute(name)
            .ok()
            .flatten()?
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .ok()
            .map(std::borrow::Cow::into_owned)
    };
    let mut reader = quick_xml::Reader::from_str(std::str::from_utf8(bytes).ok()?);
    let mut report = CargoReport::default();
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "testsuites" => {
                    report.nextest |= attribute(&e, "name").as_deref() == Some("nextest-run");
                }
                "testcase" => {
                    let packages = report.cases.entry(attribute(&e, "name")?).or_default();
                    // `package`, or `package::binary`.
                    let class = attribute(&e, "classname").unwrap_or_default();
                    if let Some(package) = class.split("::").next().filter(|p| !p.is_empty()) {
                        packages.insert(package.to_string());
                    }
                }
                _ => {}
            },
            Event::Eof => return Some(report),
            _ => {}
        }
    }
}

/// The package names a stored JUnit report associates with `case_name` (the `classname` prefix
/// before `::`), when the report blob is readable.
pub(crate) fn junit_case_packages(
    repo: &Path,
    attachment: &EvidenceAttachment,
    case_name: &str,
) -> Option<BTreeSet<String>> {
    let bytes = report_bytes(repo, attachment)?;
    let report = read_report(&bytes)?;
    report.cases.get(case_name).cloned()
}

/// The bytes of the report behind `attachment`: the stored blob, else, for a record from before the store, the file it
/// named while that still has the recorded digest.
fn report_bytes(repo: &Path, attachment: &EvidenceAttachment) -> Option<Vec<u8>> {
    let blob = repo
        .join(canon_model::paths::ARTIFACTS_SHA256_DIR)
        .join(&attachment.sha256);
    std::fs::read(blob).ok().or_else(|| {
        let bytes = code_commit::committed(repo, &attachment.path)
            .ok()
            .flatten()
            .or_else(|| std::fs::read(working_tree_path(repo, &attachment.path)?).ok())?;
        (canon_model::sha256_hex(&bytes) == attachment.sha256).then_some(bytes)
    })
}

/// The text of the test file at `rel_path`, as the judged tree holds it.
fn target_text(repo: &Path, canonical_repo: Option<&Path>, rel_path: &str) -> Option<String> {
    match code_commit::committed(repo, rel_path).ok().flatten() {
        Some(bytes) => String::from_utf8(bytes).ok(),
        None => {
            std::fs::read_to_string(resolve_safe_repo_file(repo, canonical_repo, rel_path)?).ok()
        }
    }
}

/// Whether `text` holds `word` with no identifier character on either side.
fn has_word(text: &str, word: &str) -> bool {
    let inside = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(word).any(|(at, _)| {
        !text[..at].ends_with(inside) && !text[at + word.len()..].starts_with(inside)
    })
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
