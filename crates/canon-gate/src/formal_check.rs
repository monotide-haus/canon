//! Formal verification evidence checks (`EvidenceCheck`):
//!
//! 1. **Model digest staleness** ([`model_digest_violations`]): when a latest passing verification
//!    record carries a formal `check` (`simulation`, `model_check`, or `proof`), canon hashes the
//!    referenced `model_path` (from the named commit via git when `CANON_CODE_COMMIT` is set, or
//!    from the repository working tree otherwise) and emits `stale-evidence` if the file is
//!    missing ([`MODEL_MISSING`]) or its sha256 digest differs from `check.model_digest`
//!    ([`MODEL_CHANGED`]). Legacy records (`check: None`) and plain `test` checks perform no I/O
//!    and never emit violations.
//! 2. **Removed properties and added assumptions** ([`formal_changes`], [`formal_changes_scoped`]):
//!    for each `(subject, role)` verification cell (matching canon's one-active-record-per-cell
//!    ledger model; a scenario with multiple `@formal(...)` tags can back each across distinct
//!    roles), compares the latest passing (`Faithful`) record against its formal baseline — the
//!    newest passing formal record at or before the latest signed scenario review (if any), or the
//!    earliest earlier passing formal record when no signed review exists yet. Comparing against
//!    that baseline ensures repeated unreviewed attestations cannot wash out a dropped property or
//!    a newly introduced assumption, while non-passing (`Divergent`/`NotApplicable`) records do
//!    not falsely report properties as removed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use canon_model::{
    EvidenceCheck, EvidenceRecord, EvidenceVerdict, ProjectId, ReviewOutcome, SpecDigest,
};
use canon_store::code_commit;
use canon_store::fold_latest_by_key;
use canon_store::partition::content_digest;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::context::GateContext;
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};
use crate::spec_coverage::latest_scenario;

/// Violation `reason` when the model file referenced by a formal check has changed since
/// attestation (`model_digest` mismatch).
pub const MODEL_CHANGED: &str = "model_changed";

/// Violation `reason` when the model file referenced by a formal check is missing or unreadable.
pub const MODEL_MISSING: &str = "model_missing";

/// A previously verified formal property or theorem that is no longer verified by the cell's
/// latest evidence record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct RemovedProperty {
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub model_path: String,
    pub property: String,
}

/// An explicit assumption introduced on a formal check since the cell's reviewed (or earliest)
/// formal baseline.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct AddedAssumption {
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub model_path: String,
    pub property: String,
    pub assumption: String,
}

/// Summary of unreviewed formal-check weakenings surfaced at the top of `canon gate check`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FormalChanges {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_properties: Vec<RemovedProperty>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_assumptions: Vec<AddedAssumption>,
}

impl FormalChanges {
    /// Whether no formal property was removed and no assumption was added.
    pub fn is_empty(&self) -> bool {
        self.removed_properties.is_empty() && self.added_assumptions.is_empty()
    }
}

/// Validate that `model_path` is a safe repository-relative `/`-separated path (no absolute root,
/// backslashes, control characters, leading/trailing whitespace, Windows drive prefix, or `.`/`..`
/// segments).
pub fn is_safe_model_path(path: &str) -> bool {
    if path.is_empty()
        || path.trim() != path
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
        || path
            .split('/')
            .next()
            .is_some_and(|first| first.contains(':'))
    {
        return false;
    }
    let mut saw_normal = false;
    for component in Path::new(path).components() {
        match component {
            Component::Normal(seg) if !seg.is_empty() => saw_normal = true,
            _ => return false,
        }
    }
    saw_normal
}

/// Read the raw blob bytes of `model_path` at the judged code snapshot: via
/// `git cat-file --batch --follow-symlinks` when `CANON_CODE_COMMIT` is active (rejecting
/// directories and escaping symlinks), or directly from `repo` after canonicalizing inside `repo`.
pub fn read_model_bytes(repo: &Path, model_path: &str) -> Option<Vec<u8>> {
    if !is_safe_model_path(model_path) {
        return None;
    }
    if let Some(rev) = code_commit::named() {
        return code_commit::committed_at(repo, rev, model_path)
            .ok()
            .flatten();
    }
    let canonical_repo = std::fs::canonicalize(repo).ok()?;
    let candidate = std::fs::canonicalize(repo.join(model_path)).ok()?;
    if !candidate.starts_with(&canonical_repo) || !candidate.is_file() {
        return None;
    }
    std::fs::read(&candidate).ok()
}

/// Compute the 64 lowercase hex sha256 digest of `model_path` in `repo`, if readable.
pub fn current_model_digest(repo: &Path, model_path: &str) -> Option<SpecDigest> {
    let bytes = read_model_bytes(repo, model_path)?;
    Some(SpecDigest::of(&bytes))
}

struct CellEntry<'a> {
    subject: String,
    role: Option<String>,
    scenario: bool,
    project_id: Option<ProjectId>,
    scenario_id: Option<String>,
    at: DateTime<Utc>,
    schema: u32,
    digest: String,
    record: &'a EvidenceRecord,
}

impl CellEntry<'_> {
    fn is_inactive_scenario(&self, ctx: &GateContext) -> bool {
        if !self.scenario {
            return false;
        }
        let (Some(project), Some(scenario)) = (&self.record.project_id, &self.record.scenario_id)
        else {
            return false;
        };
        let undeclared = latest_scenario(ctx, project, scenario).is_none()
            && (!ctx.scenarios.is_empty()
                || ctx
                    .tombstoned_scenarios
                    .contains(&(project.clone(), scenario.clone())));
        undeclared
            || ctx.set_aside.is_set_aside(project, scenario)
            || ctx.is_scenario_closed(project, scenario)
    }
}

fn verification_entries_of<'a>(
    ctx: &GateContext,
    records: impl Iterator<Item = (&'a EvidenceRecord, Option<&'a str>)>,
) -> Vec<CellEntry<'a>> {
    records
        .filter(|(record, _)| record.verification_verdict().is_some())
        .flat_map(|(record, known_digest)| {
            let role = record
                .envelope
                .actor
                .role
                .as_ref()
                .map(|r| r.as_str().to_string());
            let digest = match known_digest {
                Some(digest) => digest.to_string(),
                None => content_digest(&serde_json::to_value(record).unwrap_or_default()),
            };
            let project_id = record.project_id.clone();
            let scenario_id = record
                .scenario_id
                .as_ref()
                .map(|id| id.as_str().to_string());
            CellSubject::all_of(record).map(move |subject| CellEntry {
                scenario: matches!(subject, CellSubject::Scenario(_)),
                subject: subject.as_str().to_string(),
                role: role.clone(),
                project_id: project_id.clone(),
                scenario_id: scenario_id.clone(),
                at: record.envelope.at,
                schema: record.envelope.schema,
                digest: digest.clone(),
                record,
            })
        })
        .filter(|entry| !entry.is_inactive_scenario(ctx))
        .collect()
}

fn ledger_verification_entries(ctx: &GateContext) -> Vec<CellEntry<'_>> {
    let stamps = ctx
        .evidence_index()
        .stamps
        .iter()
        .map(|stamp| stamp.as_ref().map(|s| s.digest.as_str()));
    verification_entries_of(ctx, ctx.evidence.iter().zip(stamps))
}

fn history_verification_entries(ctx: &GateContext) -> Vec<CellEntry<'_>> {
    let ledger_stamps = ctx
        .evidence_index()
        .stamps
        .iter()
        .map(|stamp| stamp.as_ref().map(|s| s.digest.as_str()));
    let ledger = ctx.evidence.iter().zip(ledger_stamps);
    let archive = crate::history::archived_evidence(ctx)
        .iter()
        .map(|record| (record, None));
    verification_entries_of(ctx, ledger.chain(archive))
}

/// Emit `stale-evidence` violations for every latest passing `(subject, role)` verification cell
/// whose formal `check` references a model file that is missing or whose sha256 digest no longer
/// matches `check.model_digest`.
pub fn model_digest_violations(ctx: &GateContext) -> Vec<Violation> {
    let latest = fold_latest_by_key(
        ledger_verification_entries(ctx),
        |e| (e.subject.clone(), e.role.clone()),
        |e| e.at,
        |e| e.schema,
        |e| e.digest.as_str(),
    );

    let mut digest_cache: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut violations = Vec::new();

    for entry in latest.into_values() {
        if entry.record.verification_verdict() != Some(EvidenceVerdict::Faithful) {
            continue;
        }
        let Some(check) = entry.record.check.as_ref() else {
            continue;
        };
        if !check.is_formal() {
            continue;
        }
        let (Some(model_path), Some(recorded_digest)) = (check.model_path(), check.model_digest())
        else {
            continue;
        };
        let actual_digest = digest_cache
            .entry(model_path.to_string())
            .or_insert_with(|| {
                current_model_digest(&ctx.ctx.repo, model_path)
                    .map(|digest| digest.as_str().to_string())
            });
        let property = check.property_name().unwrap_or("<unknown>");
        let kind = check.kind().as_str();
        match actual_digest.as_deref() {
            None => {
                let detail = format!(
                    "formal {kind} check for `{property}` references model `{model_path}`, which is missing or unreadable"
                );
                violations.push(
                    Violation::new(FailureClass::StaleEvidence, entry.subject, detail)
                        .with_reason(MODEL_MISSING),
                );
            }
            Some(actual) if actual != recorded_digest => {
                let short_recorded = recorded_digest.get(..12).unwrap_or(recorded_digest);
                let short_actual = actual.get(..12).unwrap_or(actual);
                let detail = format!(
                    "formal {kind} check for `{property}` in `{model_path}` is stale: recorded model_digest {short_recorded} does not match current {short_actual}"
                );
                violations.push(
                    Violation::new(FailureClass::StaleEvidence, entry.subject, detail)
                        .with_reason(MODEL_CHANGED),
                );
            }
            Some(_) => {}
        }
    }

    violations
}

fn latest_signed_review_at(
    ctx: &GateContext,
    project_id: Option<&ProjectId>,
    scenario_id: Option<&str>,
) -> Option<DateTime<Utc>> {
    let project_id = project_id?;
    let scenario_id = scenario_id?;
    crate::history::review_history(ctx)
        .filter(|review| review.outcome == ReviewOutcome::Signed && !review.is_plan())
        .filter(|review| {
            review
                .scenario_id
                .as_ref()
                .is_some_and(|s| s.as_str() == scenario_id)
        })
        .filter(|review| *project_id == review.project_id)
        .map(|review| review.envelope.at)
        .max()
}

/// Compute unreviewed `removed_properties` and `added_assumptions` across all active cells.
pub fn formal_changes(ctx: &GateContext) -> FormalChanges {
    formal_changes_scoped(ctx, |_| true)
}

/// Compute unreviewed `removed_properties` and `added_assumptions` for subjects matched by `keep`.
pub fn formal_changes_scoped(ctx: &GateContext, keep: impl Fn(&str) -> bool) -> FormalChanges {
    // Fast path: if neither the ledger nor the archive carries any formal check, avoid opening
    // review history or grouping records.
    let has_formal = crate::history::evidence_history(ctx)
        .iter()
        .any(|record| record.check.as_ref().is_some_and(EvidenceCheck::is_formal));
    if !has_formal {
        return FormalChanges::default();
    }

    let mut grouped: BTreeMap<(String, Option<String>), Vec<CellEntry<'_>>> = BTreeMap::new();
    for entry in history_verification_entries(ctx) {
        if !keep(&entry.subject) {
            continue;
        }
        grouped
            .entry((entry.subject.clone(), entry.role.clone()))
            .or_default()
            .push(entry);
    }

    let mut removed_properties = BTreeSet::new();
    let mut added_assumptions = BTreeSet::new();

    for ((subject, role), mut history) in grouped {
        if history.len() < 2 {
            continue;
        }
        history.sort_by(|a, b| {
            (a.at, a.schema, a.digest.as_str()).cmp(&(b.at, b.schema, b.digest.as_str()))
        });
        let Some((curr, earlier)) = history.split_last() else {
            continue;
        };
        // Only a passing (`Faithful`) record can represent a replacement check whose property was
        // dropped or whose assumptions grew; a `Divergent` / `NotApplicable` run is already flagged
        // by verdict checks and must not falsely report removed properties.
        if curr.record.verification_verdict() != Some(EvidenceVerdict::Faithful) {
            continue;
        }

        let signed_review_at =
            latest_signed_review_at(ctx, curr.project_id.as_ref(), curr.scenario_id.as_deref());
        // If a signed review strictly follows the latest evidence record, its formal changes have
        // been reviewed.
        if signed_review_at.is_some_and(|review_at| curr.at < review_at) {
            continue;
        }

        let earlier_formal: Vec<&CellEntry<'_>> = earlier
            .iter()
            .filter(|entry| {
                entry.record.verification_verdict() == Some(EvidenceVerdict::Faithful)
                    && entry
                        .record
                        .check
                        .as_ref()
                        .is_some_and(EvidenceCheck::is_formal)
            })
            .collect();
        if earlier_formal.is_empty() {
            continue;
        }

        // Baseline: newest passing formal record at or before the latest signed review, else the
        // earliest passing formal record. Repeating an unreviewed attestation cannot reset this
        // baseline.
        let baseline = signed_review_at
            .and_then(|review_at| {
                earlier_formal
                    .iter()
                    .rev()
                    .find(|entry| entry.at <= review_at)
                    .copied()
            })
            .or_else(|| earlier_formal.first().copied());

        let Some(baseline) = baseline else {
            continue;
        };
        let Some(base_check) = baseline.record.check.as_ref() else {
            continue;
        };
        let (Some(base_path), Some(base_prop)) =
            (base_check.model_path(), base_check.property_name())
        else {
            continue;
        };

        match curr.record.check.as_ref().filter(|c| c.is_formal()) {
            None => {
                removed_properties.insert(RemovedProperty {
                    subject,
                    role,
                    model_path: base_path.to_string(),
                    property: base_prop.to_string(),
                });
            }
            Some(curr_check) => {
                let curr_path = curr_check.model_path().unwrap_or("");
                let curr_prop = curr_check.property_name().unwrap_or("");
                if curr_path != base_path || curr_prop != base_prop {
                    removed_properties.insert(RemovedProperty {
                        subject: subject.clone(),
                        role: role.clone(),
                        model_path: base_path.to_string(),
                        property: base_prop.to_string(),
                    });
                }
                let base_assumptions: BTreeSet<&str> = base_check
                    .assumptions()
                    .iter()
                    .map(String::as_str)
                    .collect();
                for assumption in curr_check.assumptions() {
                    if !base_assumptions.contains(assumption.as_str()) {
                        added_assumptions.insert(AddedAssumption {
                            subject: subject.clone(),
                            role: role.clone(),
                            model_path: curr_path.to_string(),
                            property: curr_prop.to_string(),
                            assumption: assumption.clone(),
                        });
                    }
                }
            }
        }
    }

    FormalChanges {
        removed_properties: removed_properties.into_iter().collect(),
        added_assumptions: added_assumptions.into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_model::{Actor, Envelope, ProvenanceRef, RecordKind, Review, RoleId, ScenarioId};
    use canon_policy::SchemaRegistry;
    use canon_store::git_tier::GitTier;
    use canon_store::tier::Tier as _;
    use tempfile::TempDir;

    use crate::context::GateCtx;

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn evidence_with_check(
        at: &str,
        scenario: &str,
        verdict: EvidenceVerdict,
        check: Option<EvidenceCheck>,
    ) -> EvidenceRecord {
        let mut record = EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                ts(at),
                Actor::new("tester", RoleId::parse("implementer").unwrap()),
            ),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            verdict,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        if let Some(check) = check {
            record = record.with_check(check);
        }
        record
    }

    fn sim_check(path: &str, digest: &str, property: &str, assumptions: &[&str]) -> EvidenceCheck {
        EvidenceCheck::Simulation {
            tool: "quint".to_string(),
            model_path: path.to_string(),
            model_digest: digest.to_string(),
            property: property.to_string(),
            samples: Some(1000),
            max_steps: Some(50),
            seed: None,
            assumptions: assumptions.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn model_digest_matches_is_clean_and_modification_or_removal_marks_stale() {
        let dir = TempDir::new().unwrap();
        let model_rel = "specs/models/lock.qnt";
        let model_abs = dir.path().join(model_rel);
        std::fs::create_dir_all(model_abs.parent().unwrap()).unwrap();
        let initial = b"module lock { val inv = true }\n";
        std::fs::write(&model_abs, initial).unwrap();
        let digest = SpecDigest::of(initial).as_str().to_string();

        let ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&ctx.ledger_root);
        tier.write(&evidence_with_check(
            "2026-06-01T00:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(sim_check(model_rel, &digest, "inv", &[])),
        ))
        .unwrap();

        let registry = SchemaRegistry::load();
        let loaded = GateContext::load(ctx.clone(), &registry, ts("2026-06-01T01:00:00Z")).unwrap();
        assert!(model_digest_violations(&loaded).is_empty());

        // Edit the model file: digest mismatch -> stale-evidence (model_changed).
        std::fs::write(&model_abs, b"module lock { val inv = false }\n").unwrap();
        let loaded = GateContext::load(ctx.clone(), &registry, ts("2026-06-01T02:00:00Z")).unwrap();
        let violations = model_digest_violations(&loaded);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
        assert_eq!(violations[0].subject, "lock.safety.01");
        assert_eq!(violations[0].reason.as_deref(), Some(MODEL_CHANGED));

        // Remove the model file -> stale-evidence (model_missing).
        std::fs::remove_file(&model_abs).unwrap();
        let loaded = GateContext::load(ctx, &registry, ts("2026-06-01T03:00:00Z")).unwrap();
        let violations = model_digest_violations(&loaded);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
        assert_eq!(violations[0].reason.as_deref(), Some(MODEL_MISSING));
    }

    #[test]
    fn legacy_and_plain_test_records_emit_no_model_digest_violations() {
        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&ctx.ledger_root);
        tier.write(&evidence_with_check(
            "2026-06-01T00:00:00Z",
            "auth.login.01",
            EvidenceVerdict::Faithful,
            None,
        ))
        .unwrap();
        tier.write(&evidence_with_check(
            "2026-06-01T01:00:00Z",
            "auth.login.02",
            EvidenceVerdict::Faithful,
            Some(EvidenceCheck::Test),
        ))
        .unwrap();

        let loaded =
            GateContext::load(ctx, &SchemaRegistry::load(), ts("2026-06-01T02:00:00Z")).unwrap();
        assert!(model_digest_violations(&loaded).is_empty());
        assert!(formal_changes(&loaded).is_empty());
    }

    #[test]
    fn removed_properties_and_added_assumptions_survive_repeated_attestation_and_clear_on_review() {
        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&ctx.ledger_root);
        let d = "a".repeat(64);

        // Baseline at t1: checks inv_a with assumption A1.
        tier.write(&evidence_with_check(
            "2026-06-01T00:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(sim_check("specs/lock.qnt", &d, "inv_a", &["A1"])),
        ))
        .unwrap();
        // t2: switches to inv_b and adds assumption A2.
        tier.write(&evidence_with_check(
            "2026-06-01T01:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(sim_check("specs/lock.qnt", &d, "inv_b", &["A1", "A2"])),
        ))
        .unwrap();
        // t3: repeated identical attestation without review must NOT wash away the changes.
        tier.write(&evidence_with_check(
            "2026-06-01T02:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(sim_check("specs/lock.qnt", &d, "inv_b", &["A1", "A2"])),
        ))
        .unwrap();

        let registry = SchemaRegistry::load();
        let loaded = GateContext::load(ctx.clone(), &registry, ts("2026-06-01T03:00:00Z")).unwrap();
        let changes = formal_changes(&loaded);
        assert_eq!(
            changes.removed_properties,
            vec![RemovedProperty {
                subject: "lock.safety.01".to_string(),
                role: Some("implementer".to_string()),
                model_path: "specs/lock.qnt".to_string(),
                property: "inv_a".to_string(),
            }]
        );
        assert_eq!(
            changes.added_assumptions,
            vec![AddedAssumption {
                subject: "lock.safety.01".to_string(),
                role: Some("implementer".to_string()),
                model_path: "specs/lock.qnt".to_string(),
                property: "inv_b".to_string(),
                assumption: "A2".to_string(),
            }]
        );

        // Signed review at t4 clears those reviewed changes.
        let review = Review::new(
            Envelope::new(
                1,
                RecordKind::Review,
                ts("2026-06-01T04:00:00Z"),
                Actor::new("rev-1", RoleId::parse("reviewer").unwrap()),
            ),
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("lock.safety.01").unwrap(),
            "rev-1",
            "pin-1",
            ProvenanceRef::OriginalSpecRef("specs/lock.feature".into()),
        );
        tier.write(&review).unwrap();
        let loaded = GateContext::load(ctx.clone(), &registry, ts("2026-06-01T05:00:00Z")).unwrap();
        assert!(formal_changes(&loaded).is_empty());

        // t5: dropping formal check back to Test after review surfaces inv_b as removed.
        tier.write(&evidence_with_check(
            "2026-06-01T06:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(EvidenceCheck::Test),
        ))
        .unwrap();
        let loaded = GateContext::load(ctx, &registry, ts("2026-06-01T07:00:00Z")).unwrap();
        let changes = formal_changes(&loaded);
        assert_eq!(changes.removed_properties.len(), 1);
        assert_eq!(changes.removed_properties[0].property, "inv_b");
        assert!(changes.added_assumptions.is_empty());
    }

    #[test]
    fn divergent_record_does_not_falsely_report_removed_properties() {
        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_repo(dir.path());
        let tier = GitTier::new(dir.path());
        let registry = SchemaRegistry::load();

        tier.write(&evidence_with_check(
            "2026-06-01T01:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Faithful,
            Some(EvidenceCheck::Simulation {
                tool: "quint".into(),
                model_path: "specs/models/lock.qnt".into(),
                model_digest: "a".repeat(64),
                property: "inv_a".into(),
                samples: None,
                max_steps: None,
                seed: None,
                assumptions: vec![],
            }),
        ))
        .unwrap();

        // A failing Divergent run with no check does not remove inv_a.
        tier.write(&evidence_with_check(
            "2026-06-01T02:00:00Z",
            "lock.safety.01",
            EvidenceVerdict::Divergent,
            None,
        ))
        .unwrap();

        let loaded = GateContext::load(ctx, &registry, ts("2026-06-01T03:00:00Z")).unwrap();
        assert!(formal_changes(&loaded).is_empty());
    }

    #[test]
    fn directory_model_path_reports_model_missing() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join("specs/models")).unwrap();
        assert!(read_model_bytes(dir.path(), "specs/models").is_none());
    }

    #[test]
    fn unsafe_model_paths_are_rejected() {
        for bad in [
            "",
            " specs/model.qnt",
            "specs/model.qnt ",
            "/etc/passwd",
            "../secret.qnt",
            "specs/../secret.qnt",
            "specs\\model.qnt",
            "specs/./model.qnt",
            "specs/model.qnt/",
            "specs/model.qnt\n",
            "specs/model.qnt\r",
            "C:/specs/model.qnt",
        ] {
            assert!(!is_safe_model_path(bad), "expected rejection for {bad:?}");
        }
        assert!(is_safe_model_path("specs/models/lock.qnt"));
        assert!(is_safe_model_path("proofs/Safety.lean"));
    }
}
