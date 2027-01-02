//! The records one root's sync would write: the tags each scenario resolves to, what changed and what was removed.

use std::cell::LazyCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_fmt::Violation;
use canon_model::{
    Actor, Envelope, ProjectId, ProofLevel, RecordKind, Scenario, ScenarioId, SubjectId,
};
use chrono::Utc;

use super::InventoryError;
use super::corpus::{ScannedScenario, fresh_stubs};
use super::index::removed_from_corpus;
use super::refresh::first_three;
use super::roots::SpecRoot;
use super::sync::RootSyncOutcome;
use crate::scaffold::resolve_feature_path;
use crate::subject::enum_membership_in;

/// Resolve a scanned scenario's `@subject:` tag(s) into the optional
/// [`SubjectId`](canon_model::SubjectId) join, FAIL-SOFT (s36 task 6.2). Zero tags → `None`
/// (the untagged common case). A single tag → `Some` when it parses as
/// a kebab-case subject slug; a malformed value pushes ONE counted
/// diagnostic and yields `None` — the scenario is still indexed, just
/// without the join. Two-or-more tags → a counted "first wins"
/// diagnostic, then the FIRST tag is resolved as above. Never aborts;
/// only the join is dropped.
fn resolve_subject_tag(
    scanned: &ScannedScenario,
    root_id: &ProjectId,
    diagnostics: &mut Vec<String>,
) -> Option<SubjectId> {
    let first = scanned.subject_tags.first()?;
    if scanned.subject_tags.len() > 1 {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` carries {} `@subject:` tags — a scenario joins at most one subject, so the first (`{}`) wins and the rest are ignored",
            scanned.scenario_id.as_str(),
            root_id.as_str(),
            scanned.subject_tags.len(),
            first
        ));
    }
    if let Ok(id) = SubjectId::parse(first) {
        Some(id)
    } else {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` has a malformed `@subject:{}` tag (not a kebab-case subject slug) — indexed without the subject join",
            scanned.scenario_id.as_str(),
            root_id.as_str(),
            first
        ));
        None
    }
}

/// The subject [`resolve_subject_tag`] gives `scanned`, for a caller that tells nobody of a bad tag.
pub(crate) fn subject_of(scanned: &ScannedScenario, root_id: &ProjectId) -> Option<SubjectId> {
    resolve_subject_tag(scanned, root_id, &mut Vec::new())
}

/// The vocabulary's enums, resolved on first need and once per plan: a
/// root with no `@lane:`/`@case:` tag never loads the vocabulary, and a
/// root with many loads it once, not per tag.
struct VocabEnums<'a> {
    repo: &'a Path,
    enums: std::cell::OnceCell<BTreeMap<String, Vec<String>>>,
}

impl<'a> VocabEnums<'a> {
    fn lazy(repo: &'a Path) -> Self {
        Self {
            repo,
            enums: std::cell::OnceCell::new(),
        }
    }

    fn get(&self) -> &BTreeMap<String, Vec<String>> {
        self.enums
            .get_or_init(|| canon_vocab::resolve_snapshot(self.repo, None).0.enums)
    }
}

/// Resolve one vocabulary-classified axis tag (`@lane:`, `@case:`) into
/// the scenario's optional classification, fail-soft like
/// [`resolve_subject_tag`]. `axis` names both the tag namespace and the
/// vocabulary enum it is checked against. The first tag wins; a
/// malformed shape or a value outside the repo's activated enum drops
/// only that classification, with a counted diagnostic.
fn resolve_axis_tag(
    axis: &str,
    tags: &[String],
    scenario_id: &ScenarioId,
    root_id: &ProjectId,
    enums: &VocabEnums,
    diagnostics: &mut Vec<String>,
) -> Option<String> {
    let first = tags.first()?;
    if tags.len() > 1 {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` carries {} `@{axis}:` tags — a scenario has at most one {axis}, so the first (`{}`) wins and the rest are ignored",
            scenario_id.as_str(),
            root_id.as_str(),
            tags.len(),
            first
        ));
    }
    if SubjectId::parse(first).is_err() {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` has a malformed `@{axis}:{}` tag (not a kebab-case {axis} slug) — indexed without the {axis}",
            scenario_id.as_str(),
            root_id.as_str(),
            first
        ));
        return None;
    }
    if let Some(detail) = enum_membership_in(enums.get(), axis, first) {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` has an invalid `@{axis}:{}` tag ({detail}) — indexed without the {axis}",
            scenario_id.as_str(),
            root_id.as_str(),
            first
        ));
        return None;
    }
    Some(first.clone())
}

/// Resolve the scenario's `@proof:` tag (0.56) into its [`ProofLevel`], fail-soft like
/// [`resolve_axis_tag`]. The set is closed (`package|stack|live`) and is not the vocabulary's: the
/// first tag wins, and a value outside the set drops only the classification, with a diagnostic
/// (the scenario is then read as `package`; `canon scenarios create --proof` refuses it earlier).
fn resolve_proof_tag(
    tags: &[String],
    scenario_id: &ScenarioId,
    root_id: &ProjectId,
    diagnostics: &mut Vec<String>,
) -> Option<ProofLevel> {
    let first = tags.first()?;
    if tags.len() > 1 {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` carries {} `@proof:` tags — a scenario has at most one proof, so the first (`{}`) wins and the rest are ignored",
            scenario_id.as_str(),
            root_id.as_str(),
            tags.len(),
            first
        ));
    }
    let level = ProofLevel::parse(first);
    if level.is_none() {
        diagnostics.push(format!(
            "scenario `{}` under root `{}` has an invalid `@proof:{}` tag (expected one of: {}) — indexed without the proof, so it reads as `package`",
            scenario_id.as_str(),
            root_id.as_str(),
            first,
            ProofLevel::allowed().replace('|', ", ")
        ));
    }
    level
}

/// What a root's files say against syncing it ([`root_refusal`]). The paths are relative to the root.
#[derive(Default)]
pub(crate) struct Refusal {
    pub(crate) violations: Vec<Violation>,
    pub(crate) sync_errors: Vec<String>,
    /// The files the violations and sync errors are about, in path order.
    pub(crate) files: BTreeSet<PathBuf>,
    /// The violations of the feature files with no scenario yet ([`fresh_stubs`]): such a file is left out of the index and
    /// refuses nothing.
    pub(crate) left_out: Vec<Violation>,
}

impl Refusal {
    /// Whether the root refuses to sync.
    pub(crate) fn refuses(&self) -> bool {
        !self.violations.is_empty() || !self.sync_errors.is_empty()
    }

    /// A file with no scenario is fresh only while the index has none of it. One whose scenarios are among `gone`, live in
    /// the index and in no file, was emptied: its violation stands, so that they do not leave the index unsaid.
    pub(crate) fn keep_emptied(&mut self, spec_root: &SpecRoot, gone: &[&ScenarioId]) {
        for mut stub in std::mem::take(&mut self.left_out) {
            let held = held_scenarios(spec_root, &stub.path, gone);
            if held.is_empty() {
                self.left_out.push(stub);
                continue;
            }
            if self.violations.is_empty() {
                // duplicates are told once the format holds
                self.sync_errors.clear();
                self.files.clear();
            }
            stub.detail = format!(
                "{}; the index still holds scenario(s) of it ({}): restore them, or remove the file",
                stub.detail,
                first_three(&held)
            );
            self.files.insert(stub.path.clone());
            self.violations.push(stub);
        }
    }
}

/// Those of `gone` whose file is `stub`: the one their id names, `kind=feature/area=<area>/<surface>.feature`.
pub(crate) fn held_scenarios(
    spec_root: &SpecRoot,
    stub: &Path,
    gone: &[&ScenarioId],
) -> Vec<String> {
    let file = spec_root.root.join(stub);
    gone.iter()
        .filter(|id| resolve_feature_path(spec_root, id.area(), id.surface()) == file)
        .map(|id| id.as_str().to_string())
        .collect()
}

/// Why a root refuses to sync; no violation and no sync error when it syncs. A `canon format` violation anywhere in the
/// root aborts it, except that of a feature file with no scenario yet, which is only left out; so does a `scenario_id` scanned more than once WITHIN
/// its scan (D5: exactly one index record per `(project_id,
/// scenario_id)`, so no winning title/source_digest can be picked).
/// That is a per-root corpus authoring fault, parallel to a format
/// abort: NOT a `FmtFailureClass` (frozen to the 11 audited gaps, never
/// a 12th) and NOT an `InventoryError` (that would short-circuit sibling
/// roots and mis-map to the exit-2 config lane instead of the exit-1
/// root-abort lane). [`sync_one_root`](super::sync::sync_one_root) and [`unrefreshable_roots`](super::refresh::unrefreshable_roots) both
/// decide through this one function.
pub(crate) fn root_refusal(spec_root: &SpecRoot, scanned: &[ScannedScenario]) -> Refusal {
    let mut report = crate::served::fmt_check(&spec_root.root);
    let mut refusal = Refusal::default();
    if !report.is_clean() {
        let stubs = fresh_stubs(&spec_root.root);
        let (left_out, violations) = std::mem::take(&mut report.violations)
            .into_iter()
            .partition(|violation| stubs.contains(&violation.path));
        refusal.left_out = left_out;
        report.violations = violations;
    }
    if !report.violations.is_empty() {
        refusal.files = report.violations.iter().map(|v| v.path.clone()).collect();
        refusal.violations = report.violations;
        return refusal;
    }
    let mut seen: BTreeSet<&ScenarioId> = BTreeSet::new();
    let mut dups: BTreeSet<&ScenarioId> = BTreeSet::new();
    for s in scanned {
        if !seen.insert(&s.scenario_id) {
            dups.insert(&s.scenario_id);
        }
    }
    refusal.files = scanned
        .iter()
        .filter(|s| dups.contains(&s.scenario_id))
        .map(|s| canon_fmt::util::relative(&spec_root.root, &s.path))
        .collect();
    refusal.sync_errors = dups
        .iter()
        .map(|id| {
            format!(
                "scenario_id `{}` is scanned more than once under root `{}` — deduplicate the `.feature` corpus{} (D5: exactly one index record per (project_id, scenario_id))",
                id.as_str(),
                spec_root.id.as_str(),
                crate::served::within(".canon/specs")
            )
        })
        .collect();
    refusal
}

/// What syncing one root decides: its outcome and the records it would write.
pub(crate) struct RootPlan {
    pub(crate) outcome: RootSyncOutcome,
    pub(crate) records: Vec<Scenario>,
}

/// One configured root's validate → materialize pass over its `scanned`
/// corpus (module doc). A fresh index read per root keeps the fold
/// correct even if two roots were misconfigured to share a
/// `project_id` — every candidate is checked against the LATEST
/// already-committed state, never a snapshot taken before this run
/// started.
///
/// A scenario the index still holds live for this project but
/// `project_corpus` (every id this run's roots under that project
/// declare, [`corpus_ids`](super::sync::corpus_ids)) no longer carries gets a tombstone: a new
/// generation of its latest record with `removed: true`, so every
/// reader stops grading and counting it. A root that aborts writes no
/// tombstone either.
///
/// `only` scopes the MATERIALIZATION of scanned scenarios to those
/// `.feature` files (a reader's stale-index refresh,
/// [`refresh_stale_index`](super::refresh::refresh_stale_index)). Validation, the duplicate check and the
/// tombstones still cover the whole root, so a scoped run refuses and
/// removes exactly what a full `canon inventory sync` would.
///
/// Decide what syncing `spec_root` writes against the index as it stands
/// (`folded`, read when the root is not refused or has a file with no scenario), without writing.
/// [`sync_one_root`](super::sync::sync_one_root) writes it; [`overlay_stale_index`](super::refresh::overlay_stale_index) only reads it.
pub(crate) fn plan_one_root<'f>(
    folded: impl FnOnce() -> Result<
        std::borrow::Cow<'f, BTreeMap<(ProjectId, ScenarioId), Scenario>>,
        InventoryError,
    >,
    repo: &Path,
    spec_root: &SpecRoot,
    scanned: &[ScannedScenario],
    project_corpus: &BTreeSet<ScenarioId>,
    actor: &Actor,
    only: Option<&BTreeSet<PathBuf>>,
) -> Result<RootPlan, InventoryError> {
    let mut refusal = root_refusal(spec_root, scanned);
    // the index says whether a file with no scenario is a fresh one
    let index = if refusal.refuses() && refusal.left_out.is_empty() {
        None
    } else {
        Some(folded()?)
    };
    if let Some(index) = &index
        && !refusal.left_out.is_empty()
    {
        let gone: Vec<&ScenarioId> = removed_from_corpus(index, &spec_root.id, project_corpus)
            .into_iter()
            .map(|scenario| &scenario.scenario_id)
            .collect();
        refusal.keep_emptied(spec_root, &gone);
    }
    let refused = refusal.refuses();
    let left_out = refusal.left_out.into_iter().map(|v| v.path).collect();
    let Some(index) = index.filter(|_| !refused) else {
        let outcome = RootSyncOutcome {
            id: spec_root.id.clone(),
            root: spec_root.root.clone(),
            scanned: if refusal.violations.is_empty() {
                scanned.len()
            } else {
                0
            },
            written: 0,
            removed: 0,
            violations: refusal.violations,
            sync_errors: refusal.sync_errors,
            left_out,
            tag_diagnostics: Vec::new(),
        };
        return Ok(RootPlan {
            outcome,
            records: Vec::new(),
        });
    };

    let mut plan = plan_checked_root(
        &index,
        repo,
        spec_root,
        scanned,
        project_corpus,
        actor,
        only,
    );
    plan.outcome.left_out = left_out;
    Ok(plan)
}

/// [`plan_one_root`] for a root whose files are known to sync.
pub(crate) fn plan_checked_root(
    folded: &BTreeMap<(ProjectId, ScenarioId), Scenario>,
    repo: &Path,
    spec_root: &SpecRoot,
    scanned: &[ScannedScenario],
    project_corpus: &BTreeSet<ScenarioId>,
    actor: &Actor,
    only: Option<&BTreeSet<PathBuf>>,
) -> RootPlan {
    let mut records = Vec::new();
    // Fail-soft tag diagnostics accumulate across the whole root but
    // never abort it (see `RootSyncOutcome::tag_diagnostics`).
    let mut tag_diagnostics = Vec::new();
    let enums = VocabEnums::lazy(repo);
    // one policy for one plan, read when the first record needs it
    let authority = LazyCell::new(|| crate::authority::for_policy(repo));
    for candidate in scanned
        .iter()
        .filter(|candidate| only.is_none_or(|only| only.contains(&candidate.path)))
    {
        // Resolve BEFORE the idempotence check so a persistently
        // malformed/duplicate tag is reported on EVERY sync run, not
        // just the write that first introduced it.
        let subject_id = resolve_subject_tag(candidate, &spec_root.id, &mut tag_diagnostics);
        let lane = resolve_axis_tag(
            "lane",
            &candidate.lane_tags,
            &candidate.scenario_id,
            &spec_root.id,
            &enums,
            &mut tag_diagnostics,
        );
        let case = resolve_axis_tag(
            "case",
            &candidate.case_tags,
            &candidate.scenario_id,
            &spec_root.id,
            &enums,
            &mut tag_diagnostics,
        );
        let proof = resolve_proof_tag(
            &candidate.proof_tags,
            &candidate.scenario_id,
            &spec_root.id,
            &mut tag_diagnostics,
        );
        let proof_invalid = match (proof, candidate.proof_tags.first()) {
            (None, Some(raw)) => Some(raw.clone()),
            _ => None,
        };
        let mut namespaces = std::collections::BTreeSet::new();
        for namespace in &candidate.unknown_namespace_tags {
            namespaces.insert(namespace);
        }
        for namespace in namespaces {
            tag_diagnostics.push(format!(
                "scenario `{}` under root `{}` carries an unrecognized `@{}:` tag namespace — canon ignores it; use a recognized axis or a plain runner tag",
                candidate.scenario_id.as_str(),
                spec_root.id.as_str(),
                namespace
            ));
        }
        if let Some(error) = &candidate.steps_error {
            let shown = candidate
                .path
                .strip_prefix(repo)
                .unwrap_or(&candidate.path)
                .display()
                .to_string();
            let diagnostic = format!(
                "`{shown}` was refused by the Gherkin parser ({error}); its scenarios are indexed without steps"
            );
            if !tag_diagnostics.contains(&diagnostic) {
                tag_diagnostics.push(diagnostic);
            }
        }
        let key = (spec_root.id.clone(), candidate.scenario_id.clone());
        // The subject join joins the idempotence key: a record written
        // before this field existed (or before the tag was added) gets
        // rewritten to carry the join, even if title/digest match.
        let unchanged = folded.get(&key).is_some_and(|latest| {
            !latest.removed
                && latest.source_digest == candidate.source_digest
                && latest.scenario_digest == candidate.scenario_digest
                && latest.steps_digest == candidate.steps_digest
                && latest.title == candidate.title
                && latest.subject_id == subject_id
                && latest.lane.as_deref() == lane.as_deref()
                && latest.case.as_deref() == case.as_deref()
                && latest.proof == proof
                && latest.proof_invalid == proof_invalid
                && latest.steps == candidate.steps
        });
        if unchanged {
            continue;
        }
        let mut record = Scenario::new(
            Envelope::current(RecordKind::Scenario, Utc::now(), actor.clone())
                .with_authority(String::clone(&authority)),
            spec_root.id.clone(),
            candidate.scenario_id.clone(),
            candidate.title.clone(),
            "",
            candidate.source_digest.clone(),
        );
        record
            .scenario_digest
            .clone_from(&candidate.scenario_digest);
        record.steps_digest.clone_from(&candidate.steps_digest);
        record.lane = lane;
        record.case = case;
        record.proof = proof;
        record.proof_invalid = proof_invalid;
        record.subject_id = subject_id;
        record.steps.clone_from(&candidate.steps);
        records.push(record);
    }

    let mut removed = 0;
    for gone in removed_from_corpus(folded, &spec_root.id, project_corpus) {
        let mut tombstone = gone.clone();
        tombstone.envelope = Envelope::current(RecordKind::Scenario, Utc::now(), actor.clone())
            .with_authority(String::clone(&authority));
        tombstone.removed = true;
        records.push(tombstone);
        removed += 1;
    }

    let outcome = RootSyncOutcome {
        id: spec_root.id.clone(),
        root: spec_root.root.clone(),
        scanned: scanned.len(),
        written: records.len(),
        removed,
        violations: Vec::new(),
        sync_errors: Vec::new(),
        left_out: Vec::new(),
        tag_diagnostics,
    };
    RootPlan { outcome, records }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_gate::GateCtx;
    use canon_model::paths;
    use canon_store::fold_latest_by_key;
    use canon_store::git_tier::GitTier;
    use canon_store::tier::Tier;
    use canon_store::tier::TierQuery;
    use tempfile::TempDir;

    use crate::inventory::sync::run_sync;
    use crate::inventory::sync::tests::{
        only_scenario, record_json, write_clean_feature, write_feature_with_tags,
    };

    #[test]
    fn a_tagged_scenario_round_trips_the_subject_join() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@subject:payments-core",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(
            outcome.is_clean(),
            "a well-formed subject tag is never a violation"
        );
        assert!(
            outcome.roots[0].tag_diagnostics.is_empty(),
            "a well-formed single tag emits no diagnostic"
        );
        assert_eq!(outcome.total_written(), 1);

        let record = only_scenario(repo.path());
        assert_eq!(
            record.subject_id,
            Some(SubjectId::parse("payments-core").unwrap()),
            "the @subject: tag populates the join on the materialized record"
        );
    }

    #[test]
    fn an_untagged_scenario_leaves_the_subject_join_unset() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(outcome.is_clean());
        assert!(outcome.roots[0].tag_diagnostics.is_empty());
        assert_eq!(outcome.total_written(), 1);

        let record = only_scenario(repo.path());
        assert_eq!(
            record.subject_id, None,
            "an untagged scenario carries no subject join"
        );
        // Additive-field guarantee: no spurious key on the wire.
        assert!(
            !record_json(repo.path())
                .as_object()
                .unwrap()
                .contains_key("subject_id"),
            "an unset subject_id never reserializes a spurious key"
        );
    }

    #[test]
    fn a_malformed_subject_tag_is_counted_but_the_scenario_is_still_indexed_without_the_join() {
        let repo = TempDir::new().unwrap();
        // `Bad_Slug` is a single whitespace token (so the scan pairs it)
        // but not a kebab-case subject slug (underscore + uppercase).
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@subject:Bad_Slug",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(
            outcome.is_clean(),
            "a malformed tag is fail-soft, never a whole-root abort"
        );
        assert_eq!(outcome.total_written(), 1, "the scenario is still indexed");
        assert_eq!(
            outcome.roots[0].tag_diagnostics.len(),
            1,
            "the malformed tag is counted as one named diagnostic"
        );
        assert!(outcome.roots[0].tag_diagnostics[0].contains("Bad_Slug"));

        let record = only_scenario(repo.path());
        assert_eq!(
            record.subject_id, None,
            "a malformed tag drops the join but keeps the record"
        );
    }

    #[test]
    fn two_subject_tags_on_one_scenario_first_wins_with_a_counted_diagnostic() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@subject:first-subject @subject:second-subject",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(
            outcome.is_clean(),
            "multiple tags are fail-soft, never a whole-root abort"
        );
        assert_eq!(outcome.total_written(), 1);
        assert_eq!(
            outcome.roots[0].tag_diagnostics.len(),
            1,
            "the duplicate is counted once"
        );
        assert!(
            outcome.roots[0].tag_diagnostics[0].contains("first-subject"),
            "the diagnostic names the winning tag"
        );

        let record = only_scenario(repo.path());
        assert_eq!(
            record.subject_id,
            Some(SubjectId::parse("first-subject").unwrap()),
            "the first @subject: tag wins"
        );
    }

    #[test]
    fn a_lane_tag_round_trips_the_lane_join() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@lane:process",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(outcome.is_clean());
        assert!(outcome.roots[0].tag_diagnostics.is_empty());
        let record = only_scenario(repo.path());
        assert_eq!(record.lane.as_deref(), Some("process"));
    }

    #[test]
    fn two_lane_tags_first_wins_with_a_counted_diagnostic() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@lane:behavior @lane:design",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert_eq!(outcome.roots[0].tag_diagnostics.len(), 1);
        assert!(outcome.roots[0].tag_diagnostics[0].contains("behavior"));
        assert_eq!(only_scenario(repo.path()).lane.as_deref(), Some("behavior"));
    }

    #[test]
    fn malformed_lane_is_dropped_with_a_counted_diagnostic() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@lane:Bad_Lane",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert_eq!(outcome.roots[0].tag_diagnostics.len(), 1);
        assert!(outcome.roots[0].tag_diagnostics[0].contains("Bad_Lane"));
        assert_eq!(only_scenario(repo.path()).lane, None);
    }

    #[test]
    fn a_case_tag_round_trips_and_a_value_outside_the_vocabulary_is_dropped() {
        let repo = TempDir::new().unwrap();
        std::fs::create_dir_all(repo.path().join(".canon/vocab/canon.core")).unwrap();
        std::fs::write(
            repo.path().join(".canon/vocab/canon.core/plugin.yaml"),
            "id: canon.core\nversion: \"0.1.0\"\nkind: core\nexports:\n  enums: enums.yaml\n",
        )
        .unwrap();
        std::fs::write(
            repo.path().join(".canon/vocab/canon.core/enums.yaml"),
            "enums:\n  case: [happy, failure, edge]\n",
        )
        .unwrap();

        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@case:failure",
        );
        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(
            outcome.roots[0].tag_diagnostics.is_empty(),
            "{:?}",
            outcome.roots[0].tag_diagnostics
        );
        assert_eq!(only_scenario(repo.path()).case.as_deref(), Some("failure"));

        // A case the repo never declared must not count toward
        // `case-missing`: dropped, with a named diagnostic, and the
        // re-synced record no longer carries the old case.
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@case:sad",
        );
        let outcome = run_sync(repo.path(), None).unwrap();
        assert_eq!(outcome.roots[0].tag_diagnostics.len(), 1);
        assert!(
            outcome.roots[0].tag_diagnostics[0].contains("@case:sad"),
            "{}",
            outcome.roots[0].tag_diagnostics[0]
        );
        let gate_ctx = GateCtx::from_repo(repo.path());
        let result = GitTier::new(&gate_ctx.ledger_root)
            .read(&TierQuery::kind(RecordKind::Scenario))
            .unwrap();
        let latest = fold_latest_by_key(
            result
                .records
                .iter()
                .filter_map(|r| serde_json::from_value::<Scenario>(r.0.clone()).ok())
                .collect::<Vec<_>>(),
            |s: &Scenario| (s.project_id.clone(), s.scenario_id.clone()),
            |s: &Scenario| s.envelope.at,
            |s: &Scenario| s.envelope.schema,
            |_: &Scenario| "",
        );
        let key = (
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("world.hotdeal.01").unwrap(),
        );
        assert_eq!(latest.get(&key).unwrap().case, None);
    }

    #[test]
    fn unknown_namespace_is_counted_once_per_scenario_and_namespace() {
        let repo = TempDir::new().unwrap();
        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@foo:bar @foo:baz @p2",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert_eq!(outcome.roots[0].tag_diagnostics.len(), 1);
        assert!(outcome.roots[0].tag_diagnostics[0].contains("@foo:"));
        assert_eq!(outcome.roots[0].written, 1, "the scenario is still indexed");
        assert!(outcome.is_clean(), "{:?}", outcome.roots);
    }

    #[test]
    fn a_resync_after_adding_a_subject_tag_rewrites_the_record_to_carry_the_join() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        run_sync(repo.path(), None).unwrap();

        write_feature_with_tags(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
            "@subject:payments-core",
        );
        let second = run_sync(repo.path(), None).unwrap();
        assert_eq!(
            second.total_written(),
            1,
            "adding a subject tag changes the file bytes, so a new record is appended"
        );

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        let latest = fold_latest_by_key(
            result
                .records
                .iter()
                .filter_map(|r| serde_json::from_value::<Scenario>(r.0.clone()).ok())
                .collect::<Vec<_>>(),
            |s: &Scenario| (s.project_id.clone(), s.scenario_id.clone()),
            |s: &Scenario| s.envelope.at,
            |s: &Scenario| s.envelope.schema,
            |_: &Scenario| "",
        );
        let key = (
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("world.hotdeal.01").unwrap(),
        );
        assert_eq!(
            latest.get(&key).unwrap().subject_id,
            Some(SubjectId::parse("payments-core").unwrap())
        );
    }
}
