//! `canon inventory sync`: the context of a run, each root's sync and the outcome it reports.

use canon_store::tier::Tier;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_fmt::Violation;
use canon_gate::GateCtx;
use canon_model::{Actor, ProjectId, RecordKind, ScenarioId, paths};
use canon_store::git_tier::GitTier;
use canon_store::tier::StoreError;

use super::InventoryError;
use super::corpus::{ScannedScenario, scan_feature_corpus_detailed};
use super::index::{latest_index, lock_index};
use super::plan::plan_one_root;
use super::roots::{SpecRoot, default_root_id, load_spec_roots};
use crate::context::resolve_repo_root;

/// Rebindable roots inventory-sync reads through (design D3,
/// spec-ledger-selftest Req 2) — composes over [`GateCtx`]'s own
/// two-constructor pattern (`from_repo`/`from_fixture`) rather than a
/// second, hand-rolled copy of its `<repo>/canon.yaml` `tiers.git.root`
/// resolution / default `.canon/ledger` layout: inventory-sync and the
/// gate read the SAME ledger. [`SyncCtx::spec_roots`] is the ONE
/// `specs.roots[]` resolver both constructors run through —
/// [`run_sync_with_ctx`] is the ONE downstream sync entry point a
/// production `canon inventory sync` run (`SyncCtx::from_repo`) and a
/// fixture-corpus `canon selftest` run (`SyncCtx::from_fixture`) both
/// call; neither branches on which constructor built its `ctx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncCtx {
    /// The repo root `canon.yaml`'s `specs:` section resolves against.
    pub repo: PathBuf,
    /// The `GitTier` root `Scenario` index records are read/written
    /// through — identical resolution [`GateCtx`] uses.
    pub ledger_root: PathBuf,
}

impl SyncCtx {
    /// Production binding: `ledger_root` is `.canon/ledger`
    /// exactly as [`GateCtx::from_repo`] says (reused directly, never a
    /// second copy of that resolution), after the check that a present
    /// `canon.yaml` has a usable `storage:` setting and none of the removed keys.
    pub fn from_repo(repo: impl Into<PathBuf>) -> Result<Self, InventoryError> {
        let gate_ctx = GateCtx::from_repo(repo);
        let canon_yaml = gate_ctx.repo.join("canon.yaml");
        if canon_yaml.exists() {
            crate::stores::read_storage(&canon_yaml)?;
        }
        Ok(Self {
            repo: gate_ctx.repo,
            ledger_root: gate_ctx.ledger_root,
        })
    }

    /// Fixture binding (spec-ledger-selftest Req 2's "fixture constructor
    /// runs fully offline against a tempdir" scenario): every root under
    /// one fresh tempdir, the identical `.canon/ledger` default layout
    /// [`GateCtx::from_fixture`] uses. Never reads a `canon.yaml` at all
    /// for `ledger_root` (there is none in a fresh fixture dir);
    /// [`SyncCtx::spec_roots`] below still probes for one through the
    /// SAME resolver `from_repo` uses — absent, so it falls back to the
    /// single default root, the identical fail-soft semantics
    /// `load_spec_roots` always applies, never a fixture-only special
    /// case.
    pub fn from_fixture(fixture_dir: impl Into<PathBuf>) -> Self {
        let gate_ctx = GateCtx::from_fixture(fixture_dir);
        Self {
            repo: gate_ctx.repo,
            ledger_root: gate_ctx.ledger_root,
        }
    }

    /// Resolve this ctx's `specs.roots[]` (design D3) — the SAME
    /// [`load_spec_roots`] fail-soft/fail-loud resolver for both
    /// constructors above; `spec_root_override` bypasses config
    /// resolution ENTIRELY (matching `canon inventory sync
    /// --spec-root`'s existing CLI contract) before it ever reads
    /// `canon.yaml`.
    pub fn spec_roots(
        &self,
        spec_root_override: Option<&Path>,
    ) -> Result<Vec<SpecRoot>, InventoryError> {
        match spec_root_override {
            Some(dir) => {
                let root = if dir.is_absolute() {
                    dir.to_path_buf()
                } else {
                    self.repo.join(dir)
                };
                Ok(vec![SpecRoot {
                    id: default_root_id(),
                    root,
                }])
            }
            None => load_spec_roots(&self.repo.join("canon.yaml")),
        }
    }
}

/// One root's sync outcome. A non-empty `violations` (S11 fmt gaps) or
/// `sync_errors` (a duplicate-key corpus fault the frozen
/// `FmtFailureClass` can't express) means this root's materialization
/// was ABORTED WHOLE-ROOT (spec: "sync writes zero `Scenario` records
/// for it") — `written` is always `0` in that case (`scanned` reflects
/// what the pre-abort scan saw: `0` on an S11 abort that precedes the
/// scan, the scanned count on a post-scan duplicate abort).
#[derive(Debug, Clone)]
pub struct RootSyncOutcome {
    pub id: ProjectId,
    pub root: PathBuf,
    /// Scenarios found by the gherkin scan, whether or not they
    /// resulted in a new write (logical idempotence may no-op most of
    /// them).
    pub scanned: usize,
    /// Records this run wrote, tombstones included.
    pub written: usize,
    /// Of `written`: tombstones for scenarios the corpus no longer
    /// declares ([`sync_one_root`]).
    pub removed: usize,
    pub violations: Vec<Violation>,
    /// Per-root sync-level abort reasons the frozen
    /// [`canon_fmt::FmtFailureClass`] deliberately cannot express (its
    /// 11 classes are the audited S11 gap set, "no more, no less") —
    /// today, a duplicate `(project_id, scenario_id)` in this root's
    /// scan. Like `violations`, non-empty means WHOLE-ROOT abort (0
    /// writes); unlike a config fault it aborts only THIS root, so
    /// sibling roots still materialize and the CLI still exits `1`.
    pub sync_errors: Vec<String>,
    /// The feature files with no scenario yet, relative to the root: they are not indexed, and abort nothing.
    pub left_out: Vec<PathBuf>,
    /// Fail-SOFT per-scenario tag diagnostics (s36 task 6.2): a
    /// malformed `@subject:<id>` value (rejected by [`SubjectId`](canon_model::SubjectId)'s
    /// grammar) or two-or-more `@subject:` tags on one scenario. Unlike
    /// `violations`/`sync_errors`, these NEVER abort — the scenario is
    /// still indexed (a malformed/duplicate tag simply leaves
    /// `Scenario.subject_id` unset, first-tag-wins on a duplicate), so
    /// they do NOT flip [`RootSyncOutcome::is_clean`] and the sync still
    /// exits `0`; they are counted and printed so an author sees the
    /// dropped join. Mirrors how the gherkin scan treats an unrecognized
    /// tag as a soft skip, never a hard corpus error.
    pub tag_diagnostics: Vec<String>,
}

impl RootSyncOutcome {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty() && self.sync_errors.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SyncOutcome {
    pub roots: Vec<RootSyncOutcome>,
    /// A `--dry-run` preview: `written` counts what the sync would write.
    pub dry_run: bool,
}

impl SyncOutcome {
    pub fn is_clean(&self) -> bool {
        self.roots.iter().all(RootSyncOutcome::is_clean)
    }

    pub fn total_written(&self) -> usize {
        self.roots.iter().map(|r| r.written).sum()
    }
}

/// `canon inventory sync [--spec-root <dir>]` (module doc). `spec_root`
/// overrides config resolution ENTIRELY — syncs exactly the one ad hoc
/// root at that directory, under the SAME stable literal id the
/// absent-`specs:` default uses, ignoring `canon.yaml`'s `specs:`
/// section altogether. Builds a production [`SyncCtx::from_repo`] and
/// delegates to [`run_sync_with_ctx`] — the CLI's own behavior/exit
/// codes are unchanged, now routed through the same seam a
/// fixture-corpus `canon selftest` run drives.
///
/// Holds the repo's scenario-index lock ([`lock_index`]) for the whole
/// run, so it never interleaves with another sync or a reader's
/// [`refresh_stale_index`](super::refresh::refresh_stale_index).
pub fn run_sync(repo: &Path, spec_root: Option<&Path>) -> Result<SyncOutcome, InventoryError> {
    let outcome = rebuild(repo, spec_root)?;
    if outcome.is_clean() && outcome.total_written() == 0 {
        crate::json_out::mark_unchanged();
    }
    Ok(outcome)
}

/// [`run_sync`] as one step of a larger command (`canon migrate`): the same
/// sync, without marking the whole run unchanged when this step wrote nothing.
pub fn rebuild(repo: &Path, spec_root: Option<&Path>) -> Result<SyncOutcome, InventoryError> {
    sync_repo(repo, spec_root, false)
}

/// [`run_sync`] under `--dry-run`: the same validation and the same
/// decisions, but no lock file and no record written.
pub fn preview_sync(repo: &Path, spec_root: Option<&Path>) -> Result<SyncOutcome, InventoryError> {
    sync_repo(repo, spec_root, true)
}

fn sync_repo(
    repo: &Path,
    spec_root: Option<&Path>,
    dry_run: bool,
) -> Result<SyncOutcome, InventoryError> {
    let repo = resolve_repo_root(repo);
    let ctx = SyncCtx::from_repo(&repo)?;
    if !dry_run {
        // The first things a sync writes: the index lock, then the scenario records. Refused before either.
        for target in [
            ctx.repo.join(paths::SCENARIO_INDEX_LOCK_FILE),
            ctx.ledger_root
                .join(format!("kind={}", RecordKind::Scenario.as_str())),
        ] {
            crate::write_mode::check_writable(&target).map_err(|cause| {
                InventoryError::Unavailable(crate::write_mode::unwritable(&target, &cause))
            })?;
        }
    }
    // A `specs:` section that is wrong is refused before the lock file exists: a refused call writes nothing. The roots are read again under the lock.
    if !dry_run {
        ctx.spec_roots(spec_root)?;
    }
    let _lock = if dry_run {
        None
    } else {
        Some(lock_index(&ctx.repo)?)
    };
    sync_with_ctx(&ctx, spec_root, dry_run)
}

/// The ONE downstream sync entry point (module doc / spec-ledger-selftest
/// Req 2's "no downstream sync code branches on which constructor built
/// its ctx" scenario): [`run_sync`] (production, [`SyncCtx::from_repo`])
/// and `canon selftest`'s inventory fixtures ([`SyncCtx::from_fixture`])
/// both call this exact function, unconditionally. Takes no lock itself:
/// a fixture run owns its fresh scratch directory, and [`run_sync`]
/// holds the lock around this call.
pub fn run_sync_with_ctx(
    ctx: &SyncCtx,
    spec_root_override: Option<&Path>,
) -> Result<SyncOutcome, InventoryError> {
    sync_with_ctx(ctx, spec_root_override, false)
}

fn sync_with_ctx(
    ctx: &SyncCtx,
    spec_root_override: Option<&Path>,
    dry_run: bool,
) -> Result<SyncOutcome, InventoryError> {
    let roots = ctx.spec_roots(spec_root_override)?;
    let tier = GitTier::new(&ctx.ledger_root);
    // Never an agent-authored attestation — a deterministic
    // materializer over the `.feature` corpus, mirroring
    // `canon-gate`'s own `Actor::new_unattributed("canon-gate")` for
    // its typed-task compile path (never an agent-authored record).
    let actor = Actor::new_unattributed("canon-inventory-sync");
    let scans: Vec<Vec<ScannedScenario>> = roots
        .iter()
        .map(|root| scan_feature_corpus_detailed(&root.root))
        .collect();
    let corpus = corpus_ids(&roots, &scans);

    let mut outcomes = Vec::with_capacity(roots.len());
    for (index, (spec_root, scanned)) in roots.iter().zip(&scans).enumerate() {
        // `inventory-second-root` (a debug build's test seam, `incomplete::injected_stop`): the store fails while the second root is indexed.
        let injected = (!dry_run && index == 1)
            .then(|| crate::incomplete::injected_stop("inventory-second-root"))
            .flatten();
        let result = if let Some(stop) = injected {
            Err(InventoryError::Store(StoreError::Io(stop)))
        } else if dry_run {
            plan_one_root(
                || latest_index(&tier).map(std::borrow::Cow::Owned),
                &ctx.repo,
                spec_root,
                scanned,
                &corpus[&spec_root.id],
                &actor,
                None,
            )
            .map(|plan| plan.outcome)
        } else {
            sync_one_root(
                &tier,
                &ctx.repo,
                spec_root,
                scanned,
                &corpus[&spec_root.id],
                &actor,
                None,
            )
        };
        let outcome = match result {
            Ok(outcome) => outcome,
            // A store error after an earlier root was indexed: the sync stopped part-way, and what it wrote stays.
            Err(InventoryError::Store(cause))
                if outcomes
                    .iter()
                    .any(|done: &RootSyncOutcome| done.written > 0) =>
            {
                return Err(InventoryError::Stopped {
                    indexed: outcomes.iter().map(|done| done.written).sum(),
                    cause: cause.to_string(),
                });
            }
            Err(other) => return Err(other),
        };
        outcomes.push(outcome);
    }
    Ok(SyncOutcome {
        roots: outcomes,
        dry_run,
    })
}

/// Every scenario id the `.feature` corpus declares, per project, over
/// all of `roots` — what a tombstone is decided against. A union across
/// roots that share one id, so two roots misconfigured under one
/// `project_id` never mark each other's scenarios removed. `scans[i]` is
/// `roots[i]`'s scan.
pub(crate) fn corpus_ids(
    roots: &[SpecRoot],
    scans: &[Vec<ScannedScenario>],
) -> BTreeMap<ProjectId, BTreeSet<ScenarioId>> {
    let mut ids: BTreeMap<ProjectId, BTreeSet<ScenarioId>> = BTreeMap::new();
    for (root, scanned) in roots.iter().zip(scans) {
        ids.entry(root.id.clone())
            .or_default()
            .extend(scanned.iter().map(|s| s.scenario_id.clone()));
    }
    ids
}

pub(crate) fn sync_one_root(
    tier: &GitTier,
    repo: &Path,
    spec_root: &SpecRoot,
    scanned: &[ScannedScenario],
    project_corpus: &BTreeSet<ScenarioId>,
    actor: &Actor,
    only: Option<&BTreeSet<PathBuf>>,
) -> Result<RootSyncOutcome, InventoryError> {
    let plan = plan_one_root(
        || latest_index(tier).map(std::borrow::Cow::Owned),
        repo,
        spec_root,
        scanned,
        project_corpus,
        actor,
        only,
    )?;
    for record in &plan.records {
        tier.write(record)?;
    }
    Ok(plan.outcome)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use canon_model::Scenario;
    use canon_model::ids::SpecDigest;
    use canon_store::tier::TierQuery;
    use tempfile::TempDir;

    pub(crate) fn write(dir: &Path, rel: &str, content: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn provenance_comment() -> String {
        "  # canon: {\"schema\":1,\"at\":\"2026-07-10T00:00:00Z\",\"actor\":{\"agent_id\":\"canon-fmt\"}}".to_string()
    }

    /// A single well-formed `.feature` file under `<root>/kind=feature/`,
    /// with a provenance comment on both headers (so `canon-fmt::check`
    /// reports zero violations) and one scenario tag/header pair.
    pub(crate) fn write_clean_feature(
        root: &Path,
        area: &str,
        surface: &str,
        nn: &str,
        title: &str,
    ) {
        let text = format!(
            "Feature: {area} {surface}\n{prov}\n\n  @{area}.{surface}.{nn}\n  Scenario: {title}\n{prov}\n    Given a precondition\n",
            prov = provenance_comment()
        );
        write(
            root,
            &format!("kind=feature/area={area}/{surface}.feature"),
            &text,
        );
    }

    /// Like [`write_clean_feature`] but appends `extra_tags` (e.g.
    /// `@subject:payments-core`) to the scenario's tag line (s36 task
    /// 6.2).
    pub(crate) fn write_feature_with_tags(
        root: &Path,
        area: &str,
        surface: &str,
        nn: &str,
        title: &str,
        extra_tags: &str,
    ) {
        let text = format!(
            "Feature: {area} {surface}\n{prov}\n\n  @{area}.{surface}.{nn} {extra_tags}\n  Scenario: {title}\n{prov}\n    Given a precondition\n",
            prov = provenance_comment()
        );
        write(
            root,
            &format!("kind=feature/area={area}/{surface}.feature"),
            &text,
        );
    }

    pub(crate) fn only_scenario(repo: &Path) -> Scenario {
        let gate_ctx = GateCtx::from_repo(repo);
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(
            result.records.len(),
            1,
            "expected exactly one Scenario record"
        );
        serde_json::from_value(result.records[0].0.clone()).unwrap()
    }

    pub(crate) fn record_json(repo: &Path) -> serde_json::Value {
        let gate_ctx = GateCtx::from_repo(repo);
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(
            result.records.len(),
            1,
            "expected exactly one Scenario record"
        );
        result.records[0].0.clone()
    }

    // ---- specs.roots[] config resolution (task 3.1) ----

    #[test]
    fn a_clean_root_materializes_one_scenario_per_scenario_id_with_correct_digest_and_title() {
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
        assert_eq!(outcome.total_written(), 1);

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(result.records.len(), 1);
        let record: Scenario = serde_json::from_value(result.records[0].0.clone()).unwrap();
        assert_eq!(record.project_id, ProjectId::parse("root").unwrap());
        assert_eq!(
            record.scenario_id,
            ScenarioId::parse("world.hotdeal.01").unwrap()
        );
        assert_eq!(record.title, "Opening the hotdeal overlay");
        let bytes = std::fs::read(
            repo.path()
                .join(".canon/specs/kind=feature/area=world/hotdeal.feature"),
        )
        .unwrap();
        assert_eq!(record.source_digest, SpecDigest::of(&bytes));
    }

    #[test]
    fn a_validation_violation_aborts_the_whole_root_zero_writes() {
        let repo = TempDir::new().unwrap();
        // No provenance comment on either header -> MissingProvenance
        // violation (S11 `canon-fmt::check`).
        write(
            &repo.path().join(paths::SPECS_DIR),
            "kind=feature/world/hotdeal.feature",
            "Feature: world hotdeal\n\n  @world.hotdeal.01\n  Scenario: Opening the hotdeal overlay\n    Given a precondition\n",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(!outcome.is_clean());
        assert_eq!(outcome.total_written(), 0);
        assert!(!outcome.roots[0].violations.is_empty());

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert!(
            result.records.is_empty(),
            "an aborted root must write zero Scenario records"
        );
    }

    #[test]
    fn resync_of_an_unchanged_corpus_writes_zero_new_records() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );

        let first = run_sync(repo.path(), None).unwrap();
        assert_eq!(first.total_written(), 1);
        let second = run_sync(repo.path(), None).unwrap();
        assert_eq!(
            second.total_written(),
            0,
            "an unchanged corpus must re-sync as a no-op"
        );

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(
            result.records.len(),
            1,
            "still exactly one record after two syncs"
        );
    }

    /// The index is written without a sync, so a crash can leave a file empty or cut short: it does not parse, its scenario
    /// counts as not indexed, and the next sync writes it again.
    #[test]
    fn an_index_file_cut_short_is_written_again() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        run_sync(repo.path(), None).unwrap();
        let ledger = GateCtx::from_repo(repo.path()).ledger_root;
        let index = std::fs::read_dir(ledger.join("kind=scenario"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let whole = std::fs::read(&index).unwrap();
        std::fs::write(&index, &whole[..whole.len() / 2]).unwrap();

        assert_eq!(run_sync(repo.path(), None).unwrap().total_written(), 1);
        let result = GitTier::new(&ledger)
            .read(&TierQuery::kind(RecordKind::Scenario))
            .unwrap();
        assert_eq!(result.records.len(), 1, "the scenario is indexed again");
    }

    #[test]
    fn a_changed_feature_file_produces_exactly_one_new_record() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        run_sync(repo.path(), None).unwrap();

        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay v2",
        );
        let second = run_sync(repo.path(), None).unwrap();
        assert_eq!(
            second.total_written(),
            1,
            "a changed .feature file must append exactly one new record"
        );

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(
            result.records.len(),
            1,
            "the ledger holds one record per scenario: the new generation"
        );
        assert_eq!(
            tier.read_history(RecordKind::Scenario)
                .unwrap()
                .records
                .len(),
            2,
            "the prior record is moved to the archive alongside, never overwritten"
        );
    }

    #[test]
    fn sync_derives_the_index_from_features_alone_ignoring_any_inventory_dir() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join(paths::SPECS_DIR),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        // A present, WELL-FORMED `inventory/` dir carrying real
        // `covered_by` data -- sync must never read this to populate
        // the index.
        write(
            &repo.path().join(paths::SPECS_DIR),
            "inventory/kind=inventory/area=world/surface=hub/hub.yaml",
            "schema: 1\nkind: inventory\nat: \"2026-07-10T00:00:00Z\"\nactor:\n  agent_id: canon-fmt-test\nworld.hub.hub-header:\n  upstream:\n    pin: 9c93d024b\n    file: routes/world/hub/index.tsx\n    symbol: RouteComponent\n    lines: \"1-10\"\n  covered_by: [world.hotdeal.01]\n",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(outcome.is_clean());
        assert_eq!(
            outcome.total_written(),
            1,
            "the inventory/ file must not itself produce a Scenario record"
        );

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(result.records.len(), 1);
        let obj = result.records[0].0.as_object().unwrap();
        assert!(
            !obj.contains_key("covered"),
            "the core index must never carry a covered field"
        );
        assert!(
            !obj.contains_key("surface_ref"),
            "the core index must never carry a surface_ref field"
        );
    }

    #[test]
    fn two_roots_sharing_a_scenario_id_stay_distinct() {
        let repo = TempDir::new().unwrap();
        write_clean_feature(
            &repo.path().join("apps/a/specs"),
            "world",
            "hotdeal",
            "01",
            "App A's hotdeal",
        );
        write_clean_feature(
            &repo.path().join("apps/b/specs"),
            "world",
            "hotdeal",
            "01",
            "App B's hotdeal",
        );
        write(
            repo.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app-a\n      root: apps/a/specs\n    - id: app-b\n      root: apps/b/specs\n",
        );

        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(outcome.is_clean());
        assert_eq!(outcome.total_written(), 2);

        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(result.records.len(), 2);
        let project_ids: std::collections::BTreeSet<String> = result
            .records
            .iter()
            .map(|r| r.0["project_id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            project_ids,
            std::collections::BTreeSet::from(["app-a".to_string(), "app-b".to_string()])
        );
    }

    #[test]
    fn spec_root_override_bypasses_config_and_syncs_exactly_that_directory() {
        let repo = TempDir::new().unwrap();
        // A configured (but unused, since --spec-root overrides it)
        // root that would fail validation if it were ever read.
        write(
            &repo.path().join("configured"),
            "kind=feature/world/broken.feature",
            "Feature: broken\n\n  @world.broken.01\n  Scenario: no provenance\n    Given x\n",
        );
        write(
            repo.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: configured\n      root: configured\n",
        );
        write_clean_feature(
            &repo.path().join("ad-hoc"),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );

        let outcome = run_sync(repo.path(), Some(Path::new("ad-hoc"))).unwrap();
        assert!(
            outcome.is_clean(),
            "the configured (broken) root must never be read when --spec-root overrides it"
        );
        assert_eq!(outcome.roots.len(), 1);
        assert_eq!(
            outcome.roots[0].id,
            ProjectId::parse("root").unwrap(),
            "the override uses the same stable literal default id"
        );
        assert_eq!(outcome.total_written(), 1);
    }

    #[test]
    fn a_duplicate_scenario_id_in_one_root_aborts_that_root_but_siblings_continue() {
        let repo = TempDir::new().unwrap();
        let prov = provenance_comment();
        // Root `app-dup`: two well-formed features declaring the SAME
        // scenario_id `world.hotdeal.01` — passes S11 `canon-fmt::check`
        // (which never dedups scenario_ids) but violates D5's
        // one-record-per-key contract, so this root aborts (0 writes)
        // via `sync_errors`, NOT a frozen `FmtFailureClass` violation.
        let dup_root = repo.path().join("apps/dup/specs");
        write(
            &dup_root,
            "kind=feature/area=world/hotdeal.feature",
            &format!(
                "Feature: world hotdeal\n{prov}\n\n  @world.hotdeal.01\n  Scenario: First\n{prov}\n    Given x\n"
            ),
        );
        write(
            &dup_root,
            "kind=feature/area=world/hotdeal-again.feature",
            &format!(
                "Feature: world hotdeal again\n{prov}\n\n  @world.hotdeal.01\n  Scenario: Second\n{prov}\n    Given y\n"
            ),
        );
        // Root `app-ok`: a clean, distinct root that must still materialize.
        write_clean_feature(
            &repo.path().join("apps/ok/specs"),
            "world",
            "coupon",
            "02",
            "Applying the coupon",
        );
        write(
            repo.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app-dup\n      root: apps/dup/specs\n    - id: app-ok\n      root: apps/ok/specs\n",
        );

        // run_sync does NOT short-circuit (returns Ok, not Err): the
        // duplicate is a per-root abort, never a whole-sync InventoryError.
        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(
            !outcome.is_clean(),
            "a duplicate-key root makes the whole outcome unclean (CLI exit 1)"
        );

        let dup = outcome
            .roots
            .iter()
            .find(|r| r.id == ProjectId::parse("app-dup").unwrap())
            .unwrap();
        assert!(!dup.is_clean());
        assert!(
            dup.violations.is_empty(),
            "a duplicate scenario_id is NOT a frozen FmtFailureClass violation"
        );
        assert!(
            !dup.sync_errors.is_empty(),
            "the duplicate is reported as a per-root sync-level error"
        );
        assert_eq!(dup.written, 0, "the aborted root writes zero records");

        let ok = outcome
            .roots
            .iter()
            .find(|r| r.id == ProjectId::parse("app-ok").unwrap())
            .unwrap();
        assert!(
            ok.is_clean(),
            "the sibling clean root still materializes despite the other root's abort"
        );
        assert_eq!(ok.written, 1);

        // Only the clean sibling's single record persists in the tier.
        let gate_ctx = GateCtx::from_repo(repo.path());
        let tier = GitTier::new(&gate_ctx.ledger_root);
        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(
            result.records.len(),
            1,
            "only the clean sibling root's record is written"
        );
        let record: Scenario = serde_json::from_value(result.records[0].0.clone()).unwrap();
        assert_eq!(record.project_id, ProjectId::parse("app-ok").unwrap());
    }

    // ---- @subject: tag → Scenario.subject_id join (s36 task 6.2) ----
}
