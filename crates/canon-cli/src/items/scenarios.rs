//! Which scenarios are built, and when each was last reviewed. A scenario is built when its evidence is faithful, a current
//! review signs it, and every change its flow tags name has shipped. The gate judges the first two and the history of the
//! subjects the third.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use canon_gate::artifact_store::{check_bound_files, Binder, FileStatus};
use canon_gate::freshness::{current_checks, latest_evidence, scenario_evidence};
use canon_gate::lint::{At, Level, RuleId};
use canon_gate::review_gate::{review_gap, wants_distinct_actor};
use canon_gate::scenario_lifecycle::{missing_tests, TestTargetCheck};
use canon_gate::spec_coverage::{latest_scenario, SpecCoverageCheck};
use canon_gate::{FailureClass, GateCheck, GateContext, GateCtx, StalenessCheck, Violation};
use canon_model::{
    paths, ChangeId, EvidenceRecord, EvidenceVerdict, ProjectId, RecordKind, Scenario, ScenarioId,
    TaskId,
};
use canon_policy::SchemaRegistry;
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};

use super::Lines;
use crate::change_state::ShipTime;
use crate::works::items::{Items, OldPlace, SCENARIOS};

/// What the records say of the scenarios, by the ids of their items.
#[derive(Debug, Default)]
pub(crate) struct Scenarios {
    built: HashMap<String, Built>,
    reviewed: HashMap<String, DateTime<Utc>>,
    /// Those a person retired or superseded: nobody builds them.
    closed: HashSet<String>,
    /// The records, kept for what is asked only later: what the gate says of evidence, and the first time a change shipped.
    /// `None` where neither can be asked.
    later: Option<Later>,
}

#[derive(Debug)]
struct Later {
    repo: PathBuf,
    ctx: RefCell<GateContext>,
}

/// What is known of a scenario that is built.
#[derive(Debug)]
struct Built {
    /// The digest of its last evidence.
    evidence: String,
    /// When each change its flow tags name shipped.
    shipped: Vec<(ChangeId, ShipTime)>,
}

/// What `canon gate check` says of the evidence of some built scenarios, by the ids of their items.
#[derive(Debug, Default)]
pub(crate) struct Gate {
    /// Those whose evidence it refuses as stale.
    pub(crate) stale: HashSet<String>,
    /// The tests the evidence of the others names that are not there, which it only tells.
    pub(crate) missing_tests: HashMap<String, Vec<String>>,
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
    let now = ctx.policy.lint.settings_at(At::Now);
    let rule = RuleId::REVIEW_MISSING;
    let distinct_actor = now.rule(rule).level != Level::Off && wants_distinct_actor(now, rule);
    if !is_faithful || review_gap(ctx, scenario, distinct_actor).is_some() {
        return None;
    }
    let mut evidence = scenario_evidence(ctx, scenario);
    evidence.retain(|record| record.verification_verdict().is_some());
    latest_evidence(&evidence).map(digest)
}

/// The items judged at once, by their short ids.
type Pass<'a> = HashMap<&'a str, (&'a str, &'a ProjectId)>;

/// Whether a record of `project` about `scenario` is about one of `pass`; one that names no project is of every root.
fn is_in(pass: &Pass<'_>, project: Option<&ProjectId>, scenario: Option<&ScenarioId>) -> bool {
    scenario
        .and_then(|scenario| pass.get(scenario.as_str()))
        .is_some_and(|(_, root)| project.is_none_or(|project| project == *root))
}

/// Puts into `gate` what the four checks that call evidence stale say of the scenarios of `pass`, whose records are `ctx`'s.
fn judge(repo: &Path, ctx: &GateContext, pass: &Pass<'_>, gate: &mut Gate) {
    if ctx.policy.lint.staleness_reads_the_time() {
        crate::works::note::for_now();
    }
    let mut violations: Vec<Violation> = StalenessCheck.run(ctx);
    violations.extend(TestTargetCheck.run(ctx));
    // of the spec coverage rules only a required CI run calls evidence stale
    if ctx.policy.lint.now(RuleId::CI_RUN).level != Level::Off {
        violations.extend(SpecCoverageCheck.run(ctx));
    }
    // under advisory mode the gate only tells of a process problem
    let warns = matches!(
        crate::advisory::mode(repo, ctx.now),
        crate::advisory::Mode::On(_)
    );
    let mut refused: HashSet<String> = violations
        .into_iter()
        .filter(|violation| violation.class == FailureClass::StaleEvidence)
        .filter(|violation| violation.blocks() && !(warns && violation.is_lint()))
        .map(|violation| violation.subject)
        .collect();
    for check in check_bound_files(ctx) {
        if check.status != FileStatus::Failed {
            continue;
        }
        let file = check.file;
        // the check names a record with a task by the task, and its scenario rests on it too
        if file.binder == Binder::Evidence {
            let binding = ctx.evidence.iter().filter(|record| {
                record
                    .task_id
                    .as_ref()
                    .is_some_and(|task| task.as_str() == file.subject)
                    && record.attachments.iter().any(|attachment| {
                        attachment.path == file.path && attachment.sha256 == file.sha256
                    })
            });
            let scenarios = binding.filter_map(|record| record.scenario_id.as_ref());
            refused.extend(scenarios.map(|id| id.as_str().to_string()));
        }
        refused.insert(file.subject);
    }
    let mut missing: HashMap<&str, Vec<String>> = HashMap::new();
    for (id, test, level) in missing_tests(ctx) {
        if level == Level::Warn {
            missing.entry(id).or_default().push(test.to_string());
        }
    }
    for (id, (item, _)) in pass {
        if refused.contains(*id) {
            gate.stale.insert((*item).to_string());
        } else if let Some(tests) = missing.remove(*id) {
            gate.missing_tests.insert((*item).to_string(), tests);
        }
    }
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
        let mut ctx = GateContext::load_over(
            GateCtx::from_repo(repo),
            records,
            &SchemaRegistry::load(),
            Utc::now(),
        )
        .map_err(|error| error.to_string())?;
        crate::brief_findings::attach(&mut ctx);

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
        for (item, evidence, changes) in waiting {
            let times = changes
                .into_iter()
                .map(|change| shipped.get(&change).map(|time| (change, *time)));
            if let Some(shipped) = times.collect::<Option<Vec<_>>>() {
                let built = Built { evidence, shipped };
                found.built.insert(item.to_string(), built);
            }
        }
        let mut times = found.built.values().flat_map(|built| &built.shipped);
        if items.rows.values().any(|row| row.is_by_scenarios) || times.any(|(_, at)| !at.is_first) {
            found.later = Some(Later {
                repo: repo.to_path_buf(),
                ctx: RefCell::new(ctx),
            });
        }
        Ok(found)
    }

    /// What `canon gate check` says of the evidence of those of `wanted` that are built. It looks at the records of those alone,
    /// and reads nothing when none is built.
    pub(crate) fn as_the_gate(&self, wanted: &BTreeSet<&str>) -> Gate {
        let mut gate = Gate::default();
        let built: Vec<(&str, ProjectId, ScenarioId)> = wanted
            .iter()
            .filter(|item| self.built.contains_key(**item))
            .filter_map(|item| key(item).map(|(project, id)| (*item, project, id)))
            .collect();
        let Some(later) = self.later.as_ref().filter(|_| !built.is_empty()) else {
            return gate;
        };
        // the gate names a scenario by its short id: where two roots have it, each root is judged by itself
        let mut seen = HashSet::new();
        let by_root = !built.iter().all(|(_, _, id)| seen.insert(id));
        let mut passes: BTreeMap<Option<&ProjectId>, Pass<'_>> = BTreeMap::new();
        for (item, project, id) in &built {
            let pass = passes.entry(by_root.then_some(project)).or_default();
            pass.insert(id.as_str(), (item, project));
        }

        let repo = later.repo.as_path();
        let mut ctx = later.ctx.borrow_mut();
        ctx.code_tree = crate::reverify::CodeTreeMemo::lazy()
            .get(repo)
            .map(str::to_string);
        let mut records = std::mem::take(&mut ctx.evidence);
        let reviews = std::mem::take(&mut ctx.reviews);
        let count = passes.len();
        for (number, pass) in passes.values().enumerate() {
            let is_of = |record: &EvidenceRecord| {
                is_in(
                    pass,
                    record.project_id.as_ref(),
                    record.scenario_id.as_ref(),
                )
            };
            // the checks take the last record of a task too, so a task of these is read whole
            let tasks: HashSet<TaskId> = records
                .iter()
                .filter(|record| is_of(record))
                .filter_map(|record| record.task_id.clone())
                .collect();
            let is_read = |record: &EvidenceRecord| {
                is_of(record)
                    || record.task_id.as_ref().is_some_and(|task| {
                        tasks.contains(task)
                            && record
                                .scenario_id
                                .as_ref()
                                .is_none_or(|id| !pass.contains_key(id.as_str()))
                    })
            };
            ctx.evidence = if number + 1 == count {
                let mut all = std::mem::take(&mut records);
                all.retain(is_read);
                all
            } else {
                records.iter().filter(|r| is_read(r)).cloned().collect()
            };
            ctx.reviews = reviews
                .iter()
                .filter(|review| is_in(pass, Some(&review.project_id), review.scenario_id.as_ref()))
                .cloned()
                .collect();
            ctx.invalidate_derived();
            judge(repo, &ctx, pass, &mut gate);
        }
        gate
    }

    /// The digest of the evidence that shows that the scenario `item` is built.
    pub(crate) fn proof(&self, item: &str) -> Option<&str> {
        self.built.get(item).map(|built| built.evidence.as_str())
    }

    /// When the scenario `item` was built: when its change shipped, however often it was evidenced since.
    pub(crate) fn shipped_at(&self, item: &str) -> Option<DateTime<Utc>> {
        let shipped = &self.built.get(item)?.shipped;
        let first = |(change, time): &(ChangeId, ShipTime)| {
            let earlier = self
                .later
                .as_ref()
                .filter(|_| !time.is_first)
                .and_then(|later| {
                    crate::change_state::first_ship(&later.repo, &later.ctx.borrow(), change)
                });
            earlier.unwrap_or(time.at)
        };
        shipped.iter().map(first).max()
    }

    pub(crate) fn is_closed(&self, item: &str) -> bool {
        self.closed.contains(item)
    }

    /// Whether `item` was reviewed after `at`.
    pub(crate) fn is_reviewed_since(&self, item: &str, at: DateTime<Utc>) -> bool {
        self.reviewed.get(item).is_some_and(|review| *review > at)
    }
}
