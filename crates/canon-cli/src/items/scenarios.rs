//! Which scenarios are built, and when each was last reviewed. A scenario is built when its evidence is faithful, a current
//! review signs it, and every change its flow tags name has shipped. The gate judges the first two and the history of the
//! subjects the third.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use canon_gate::freshness::{current_checks, latest_evidence, scenario_evidence};
use canon_gate::policy::TestTargetsMode;
use canon_gate::review_gate::{active_require_review, review_gap};
use canon_gate::scenario_lifecycle::{test_targets, TestTargetCheck};
use canon_gate::spec_coverage::{latest_scenario, SpecCoverageCheck};
use canon_gate::{
    ArtifactStoreCheck, FailureClass, GateCheck, GateContext, GateCtx, StalenessCheck,
};
use canon_model::{
    paths, ChangeId, EvidenceRecord, EvidenceVerdict, ProjectId, RecordKind, Scenario, ScenarioId,
};
use canon_policy::SchemaRegistry;
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};

use super::Lines;
use crate::works::items::{Items, OldPlace, SCENARIOS};

/// What the records say of the scenarios, by the ids of their items.
#[derive(Debug, Default)]
pub(crate) struct Scenarios {
    built: HashMap<String, Built>,
    reviewed: HashMap<String, DateTime<Utc>>,
    /// Those a person retired or superseded: nobody builds them.
    closed: HashSet<String>,
    /// Of the built ones, those whose evidence the gate refuses as stale: no ground for a row that is built by scenarios
    /// alone. Found only where there is such a row.
    stale: HashSet<String>,
    /// Of the built ones, the tests their evidence names that are not there, which the gate only tells.
    missing_tests: HashMap<String, Vec<String>>,
}

/// What is known of a scenario that is built.
#[derive(Debug)]
struct Built {
    /// The digest of its last evidence.
    evidence: String,
    /// When the last of the changes its flow tags name shipped.
    shipped_at: DateTime<Utc>,
}

/// The project and the scenario of an item's id, `scenario#<root>/<id>`.
fn key(item: &str) -> Option<(ProjectId, ScenarioId)> {
    let (_, name) = item.split_once('#')?;
    let (root, id) = name.split_once('/')?;
    Some((ProjectId::parse(root).ok()?, ScenarioId::parse(id).ok()?))
}

/// Whether some subject ever shipped. Before that no scenario is built, so its evidence need not be read.
fn has_shipped(records: &Snapshot) -> Result<bool, String> {
    let mut history = records
        .history(RecordKind::Subject)
        .map_err(|error| error.to_string())?;
    Ok(history.any(|side| {
        side.records
            .iter()
            .any(|subject| subject.0["status"] == "shipped")
    }))
}

fn digest(record: &EvidenceRecord) -> String {
    record.envelope.digest.clone().unwrap_or_else(|| {
        serde_json::to_value(record)
            .and_then(|record| canon_model::record_jcs_digest(&record))
            .unwrap_or_default()
    })
}

/// The digest of the last evidence of a scenario whose evidence is faithful and reviewed.
fn proven(ctx: &GateContext, scenario: &Scenario) -> Option<String> {
    let checks = current_checks(ctx, scenario);
    let is_faithful = !checks.is_empty()
        && checks
            .iter()
            .all(|pin| pin.effective_verdict() == Some(EvidenceVerdict::Faithful));
    let distinct_actor = active_require_review(ctx).is_some_and(|(rule, _)| rule.distinct_actor);
    if !is_faithful || review_gap(ctx, scenario, distinct_actor).is_some() {
        return None;
    }
    let mut evidence = scenario_evidence(ctx, scenario);
    evidence.retain(|record| record.verification_verdict().is_some());
    latest_evidence(&evidence).map(digest)
}

/// The ids `place` may have had. Where no source reads its file, it was an item of a source that is configured no more, or of any
/// when the file is gone: a file that is there holds sections that are no items.
fn ids_of<'a>(place: &'a OldPlace, items: &'a Items, lines: &'a Lines) -> Vec<&'a str> {
    if !place.ids.is_empty() {
        return place.ids.iter().map(String::as_str).collect();
    }
    let within = format!("{}/{}", place.path, place.anchor);
    let headings = items.items.iter().filter(|item| item.line.is_some());
    headings
        .map(|item| item.id.as_str())
        .chain(lines.ids())
        .filter(|id| {
            id.split_once('#').is_some_and(|(source, name)| {
                (name == place.anchor || name == within)
                    && (place.is_file_gone || !items.sources.iter().any(|held| held.id == source))
            })
        })
        .collect()
}

/// The scenarios right below each id: those whose brief links it, where it is now or where it was. An item has those of every
/// name it had ([`Lines::names`]).
pub(crate) fn below(items: &Items, lines: &Lines) -> HashMap<String, Vec<String>> {
    let old: HashMap<&str, Vec<&str>> = items
        .old_places
        .iter()
        .map(|(change, places)| {
            let ids = places.iter().flat_map(|place| ids_of(place, items, lines));
            (change.as_str(), ids.collect())
        })
        .collect();
    let mut below: HashMap<String, Vec<String>> = HashMap::new();
    for scenario in items.items.iter().filter(|item| item.source == SCENARIOS) {
        let changes = items.changes.get(&scenario.id).into_iter().flatten();
        let before = changes
            .filter_map(|change| old.get(change.as_str()))
            .flatten()
            .copied();
        for above in scenario.above.iter().map(String::as_str).chain(before) {
            let held = below.entry(above.to_string()).or_default();
            if held.last() != Some(&scenario.id) {
                held.push(scenario.id.clone());
            }
        }
    }
    below
}

impl Scenarios {
    /// What the records of `repo` say of the scenarios among `items`. `with_reviews`: the times of the reviews are wanted too.
    ///
    /// # Errors
    /// Why the records cannot be read.
    pub(crate) fn read(
        repo: &Path,
        items: &Items,
        with_reviews: bool,
    ) -> Result<Scenarios, String> {
        let mut found = Scenarios::default();
        let scenarios: Vec<&str> = items
            .items
            .iter()
            .filter(|item| item.source == SCENARIOS)
            .map(|item| item.id.as_str())
            .collect();
        if scenarios.is_empty() {
            return Ok(found);
        }
        let records = Snapshot::new(&repo.join(paths::LEDGER_DIR));
        if !with_reviews && !has_shipped(&records)? {
            return Ok(found);
        }
        let ctx = GateContext::load_over(
            GateCtx::from_repo(repo),
            records,
            &SchemaRegistry::load(),
            Utc::now(),
        )
        .map_err(|error| error.to_string())?;

        let mut reviewed: HashMap<(&ProjectId, &ScenarioId), DateTime<Utc>> = HashMap::new();
        for review in &ctx.reviews {
            if let Some(scenario) = &review.scenario_id {
                let at = reviewed
                    .entry((&review.project_id, scenario))
                    .or_insert(review.envelope.at);
                *at = (*at).max(review.envelope.at);
            }
        }
        // the changes each one waits for, once nothing else is missing
        let mut waiting: Vec<(&str, String, Vec<ChangeId>)> = Vec::new();
        for item in scenarios {
            let Some((project, id)) = key(item) else {
                continue;
            };
            if let Some(at) = reviewed.get(&(&project, &id)) {
                found.reviewed.insert(item.to_string(), *at);
            }
            if ctx.is_scenario_closed(&project, &id) {
                found.closed.insert(item.to_string());
                continue;
            }
            let mut changes: Vec<ChangeId> = items
                .changes
                .get(item)
                .into_iter()
                .flatten()
                .filter_map(|change| ChangeId::parse(change).ok())
                .collect();
            changes.retain(|change| !ctx.set_aside.is_closed(change));
            if changes.is_empty() {
                continue;
            }
            let proof =
                latest_scenario(&ctx, &project, &id).and_then(|scenario| proven(&ctx, scenario));
            if let Some(proof) = proof {
                waiting.push((item, proof, changes));
            }
        }
        let candidates: BTreeSet<ChangeId> = waiting
            .iter()
            .flat_map(|(_, _, changes)| changes.iter().cloned())
            .collect();
        let shipped = crate::change_state::shipped_of_many(repo, &ctx, &candidates);
        let by_scenarios = items.rows.values().any(|row| row.is_by_scenarios);
        for (item, evidence, changes) in waiting {
            let times = changes.iter().map(|change| shipped.get(change).copied());
            let last = times
                .collect::<Option<Vec<_>>>()
                .and_then(|times| times.into_iter().max());
            if let Some(shipped_at) = last {
                let built = Built {
                    evidence,
                    shipped_at,
                };
                found.built.insert(item.to_string(), built);
            }
        }
        if by_scenarios && !found.built.is_empty() {
            found.judge_as_the_gate(repo, ctx);
        }
        Ok(found)
    }

    /// What `canon gate check` says of the evidence of the built ones: which it refuses as stale, and which tests it only
    /// says are missing.
    fn judge_as_the_gate(&mut self, repo: &Path, mut ctx: GateContext) {
        let now = ctx.now;
        ctx.code_tree = crate::reverify::CodeTreeMemo::lazy()
            .get(repo)
            .map(str::to_string);
        // under advisory mode the gate only tells of a process problem
        let warns = matches!(
            crate::advisory::mode(repo, now),
            crate::advisory::Mode::On(_)
        );
        let checks: [&dyn GateCheck; 4] = [
            &StalenessCheck,
            &TestTargetCheck,
            &ArtifactStoreCheck,
            &SpecCoverageCheck,
        ];
        let refused: HashSet<String> = checks
            .iter()
            .flat_map(|check| check.run(&ctx))
            .filter(|violation| violation.class == FailureClass::StaleEvidence)
            .filter(|violation| !(warns && violation.is_process()))
            .map(|violation| violation.subject)
            .collect();
        let missing = match ctx.policy.test_targets {
            TestTargetsMode::Warn => Some(&test_targets(&ctx).missing),
            TestTargetsMode::Require => None,
        };
        for item in self.built.keys() {
            let Some((_, id)) = key(item) else {
                continue;
            };
            if refused.contains(id.as_str()) {
                self.stale.insert(item.clone());
            } else if let Some(tests) = missing.and_then(|missing| missing.get(id.as_str())) {
                let tests = tests.iter().cloned().collect();
                self.missing_tests.insert(item.clone(), tests);
            }
        }
    }

    /// The digest of the evidence that shows that the scenario `item` is built.
    pub(crate) fn proof(&self, item: &str) -> Option<&str> {
        self.built.get(item).map(|built| built.evidence.as_str())
    }

    /// When the scenario `item` was built: when its change shipped, however often it was evidenced since.
    pub(crate) fn shipped_at(&self, item: &str) -> Option<DateTime<Utc>> {
        self.built.get(item).map(|built| built.shipped_at)
    }

    /// Whether the gate refuses the evidence of the built scenario `item` as stale.
    pub(crate) fn is_stale(&self, item: &str) -> bool {
        self.stale.contains(item)
    }

    /// The tests the evidence of the built scenario `item` names that are not there, while the gate only says so.
    pub(crate) fn missing_tests(&self, item: &str) -> &[String] {
        self.missing_tests.get(item).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn is_closed(&self, item: &str) -> bool {
        self.closed.contains(item)
    }

    /// Whether `item` was reviewed after `at`.
    pub(crate) fn is_reviewed_since(&self, item: &str, at: DateTime<Utc>) -> bool {
        self.reviewed.get(item).is_some_and(|review| *review > at)
    }
}
