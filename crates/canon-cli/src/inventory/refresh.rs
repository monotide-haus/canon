//! Keeping the index true to the corpus for readers: the overlay over a gate context, the refresh of stale roots and the
//! roots a refresh refuses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_gate::GateContext;
use canon_model::{Actor, ProjectId, RecordKind, Scenario, ScenarioId};
use canon_store::git_tier::GitTier;
use canon_store::snapshot::Snapshot;

use super::InventoryError;
use super::corpus::{ScannedScenario, fresh_stubs, scan_feature_corpus_detailed};
use super::index::{fold_index, latest_index, lock_index, removed_from_corpus};
use super::plan::{held_scenarios, plan_checked_root, plan_one_root, root_refusal, subject_of};
use super::roots::SpecRoot;
use super::sync::{SyncCtx, corpus_ids, sync_one_root};
use crate::context::resolve_repo_root;

/// Lay the scenario index a refresh would write over `ctx`, in memory:
/// what a reader sees after [`refresh_stale_index`], for a command that
/// must leave the ledger as it found it (`canon scenarios create` writes only
/// a `.feature` file, and its `meta.next` is read from the specs it just
/// wrote). A root the refresh would refuse is left as it is: the readers
/// fail closed on it ([`unrefreshable_roots`]).
pub fn overlay_stale_index(ctx: &mut GateContext) {
    overlay_index_only(ctx, Overlay::Refresh);
    // The same read serves every command that grades requirements: what a closed change sets aside (0.42).
    crate::set_aside::attach(ctx);
}

/// The index `canon migrate`'s preview judges reviews against: the stale index as [`overlay_stale_index`] reads it, and a
/// root still on the pre-0.17 layout read where its corpus is now (`<root>/features/`), so the preview judges its reviews
/// as the run that moves it will.
pub(crate) fn overlay_migration_index(ctx: &mut GateContext) {
    overlay_index_only(ctx, Overlay::Migration);
    crate::set_aside::attach(ctx);
}

/// The index over a context that holds the scenario records of some changes alone ([`crate::record_scope::Judged`]): every other
/// scenario is laid over it from the `.feature` files, as its record says it or a refresh would write it. `current` says that
/// the index on disk holds what those files say: no root is then judged. `false` when one is refused: what it holds is told
/// only by every record.
#[must_use]
pub(crate) fn overlay_picked(ctx: &mut GateContext, current: bool) -> bool {
    if !overlay_index_only(ctx, Overlay::Picked { current }) {
        return false;
    }
    crate::set_aside::attach(ctx);
    true
}

/// The scenarios of the `.feature` files, each with the subject it names.
pub(crate) fn scenario_owners(repo: &Path) -> Vec<(String, Option<String>)> {
    let roots = super::load_spec_roots(&repo.join("canon.yaml")).unwrap_or_default();
    let owner = |root: &SpecRoot, scanned: &ScannedScenario| {
        let subject = subject_of(scanned, &root.id);
        let scenario = scanned.scenario_id.as_str().to_string();
        (
            scenario,
            subject.map(|subject| subject.as_str().to_string()),
        )
    };
    let mut owners = Vec::new();
    for root in &roots {
        let scanned = scan_feature_corpus_detailed(&root.root);
        owners.extend(scanned.iter().map(|scanned| owner(root, scanned)));
    }
    owners
}

/// The feature files with no scenario yet of every root, each with its root, without the emptied ones the index still has
/// scenarios of: their root is refused for those ([`root_refusal`]). None where the settings or the index cannot be read,
/// which the checks tell.
pub(crate) fn fresh_stubs_of(repo: &Path) -> Vec<(ProjectId, PathBuf)> {
    if !repo.join("canon.yaml").is_file() {
        return Vec::new();
    }
    let Ok(ctx) = SyncCtx::from_repo(repo) else {
        return Vec::new();
    };
    let Ok(roots) = ctx.spec_roots(None) else {
        return Vec::new();
    };
    let stubs: Vec<(&SpecRoot, PathBuf)> = roots
        .iter()
        .flat_map(|root| {
            fresh_stubs(&root.root)
                .into_iter()
                .map(move |stub| (root, stub))
        })
        .collect();
    if stubs.is_empty() {
        return Vec::new();
    }
    let Ok(latest) = latest_index(&GitTier::new(&ctx.ledger_root)) else {
        return Vec::new();
    };
    let scans: Vec<Vec<ScannedScenario>> = roots
        .iter()
        .map(|root| scan_feature_corpus_detailed(&root.root))
        .collect();
    let corpus = corpus_ids(&roots, &scans);
    stubs
        .into_iter()
        .filter(|(root, stub)| {
            let gone: Vec<&ScenarioId> = removed_from_corpus(&latest, &root.id, &corpus[&root.id])
                .into_iter()
                .map(|scenario| &scenario.scenario_id)
                .collect();
            held_scenarios(root, stub, &gone).is_empty()
        })
        .map(|(root, stub)| (root.id.clone(), root.root.join(stub)))
        .collect()
}

/// What [`overlay_index_only`] lays an index over a context for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlay {
    /// [`overlay_stale_index`]
    Refresh,
    /// [`overlay_migration_index`]
    Migration,
    /// [`overlay_picked`]
    Picked { current: bool },
}

/// Whether every root could be laid over `ctx`.
fn overlay_index_only(ctx: &mut GateContext, what: Overlay) -> bool {
    let repo = ctx.ctx.repo.clone();
    let Ok(sync) = SyncCtx::from_repo(&repo) else {
        return true;
    };
    let Ok(roots) = sync.spec_roots(None) else {
        return true;
    };
    let (old, mut roots) = split_pre_0_17(&sync.repo, roots);
    // a file with no scenario is told fresh from emptied by the whole index alone, which picked records do not hold
    if what == (Overlay::Picked { current: false })
        && roots.iter().any(|root| !fresh_stubs(&root.root).is_empty())
    {
        return false;
    }
    let mut whole = old.is_empty();
    if what == Overlay::Migration {
        roots.extend(old.into_iter().map(|(root, _)| SpecRoot {
            root: root.root.join(canon_fmt::util::PRE_0_17_FEATURES_DIR),
            id: root.id,
        }));
    }
    let Ok(existing) = ctx.records().ledger(RecordKind::Scenario) else {
        return true;
    };
    let folded = fold_index(existing);
    let (stale, corpus) = stale_roots_against(&folded, &roots);
    let actor = Actor::new_unattributed("canon-inventory-sync");
    let mut written: Vec<Scenario> = Vec::new();
    for StaleRoot {
        root,
        scanned,
        files,
        ..
    } in &stale
    {
        let (ids, files) = (&corpus[&root.id], Some(files));
        let plan = if what == (Overlay::Picked { current: true }) {
            Ok(plan_checked_root(
                &folded, &repo, root, scanned, ids, &actor, files,
            ))
        } else {
            let folded = || Ok(std::borrow::Cow::Borrowed(&folded));
            plan_one_root(folded, &repo, root, scanned, ids, &actor, files)
        };
        let Some(plan) = plan.ok().filter(|plan| plan.outcome.is_clean()) else {
            whole = false;
            continue;
        };
        written.extend(plan.records);
    }
    // One pass: a plan holds one record per `(project_id, scenario_id)`
    // (D5), so replacing every replaced key at once equals replacing them
    // one record at a time, and the pushes keep the plans' order.
    let replaced: BTreeSet<(&ProjectId, &ScenarioId)> = written
        .iter()
        .map(|r| (&r.project_id, &r.scenario_id))
        .collect();
    ctx.scenarios
        .retain(|s| !replaced.contains(&(&s.project_id, &s.scenario_id)));
    ctx.tombstoned_scenarios
        .retain(|key| !replaced.contains(&(&key.0, &key.1)));
    ctx.tombstoned_scenarios.extend(
        written
            .iter()
            .filter(|r| r.removed)
            .map(|r| (r.project_id.clone(), r.scenario_id.clone())),
    );
    ctx.scenarios
        .extend(written.into_iter().filter(|r| !r.removed));
    // The overlay normally runs before any derived read; invalidating keeps
    // that an optimisation, not a precondition (0.29 D2).
    ctx.invalidate_derived();
    whole
}

/// One root's stale part of the scenario index ([`stale_roots`]).
struct StaleRoot {
    root: SpecRoot,
    /// The root's scan, reused by the sync that refreshes it.
    scanned: Vec<ScannedScenario>,
    /// Every `.feature` file holding a scenario whose latest `Scenario`
    /// generation is missing, removed, or carries another
    /// `source_digest` or `scenario_digest` than the file has now. A
    /// generation written before 0.15 has no `scenario_digest`, so its
    /// file is stale even though its bytes are unchanged: the sync
    /// rewrites it, as [`sync_one_root`] would. A file with no scenario
    /// has nothing to index and is never stale.
    files: BTreeSet<PathBuf>,
    /// Scenarios the index still holds live for this root's project
    /// that no `.feature` file declares any more — what a full sync
    /// marks removed ([`removed_from_corpus`]).
    removed: Vec<ScenarioId>,
}

/// Every root whose index differs from what `canon inventory sync` would
/// leave, with the per-project corpus ids ([`corpus_ids`]) that was
/// judged against. Two differences count: a scanned scenario the index
/// lacks or holds at another `source_digest` or `scenario_digest`, and
/// an indexed scenario the corpus no longer declares — the indexed id
/// set and the corpus id set of a project must be equal.
fn stale_roots(tier: &GitTier, roots: &[SpecRoot]) -> Result<StaleScan, InventoryError> {
    Ok(stale_roots_against(&latest_index(tier)?, roots))
}

type StaleScan = (Vec<StaleRoot>, BTreeMap<ProjectId, BTreeSet<ScenarioId>>);

/// [`stale_roots`] against an index already folded ([`latest_index`]).
fn stale_roots_against(
    latest: &BTreeMap<(ProjectId, ScenarioId), Scenario>,
    roots: &[SpecRoot],
) -> (Vec<StaleRoot>, BTreeMap<ProjectId, BTreeSet<ScenarioId>>) {
    let scans: Vec<Vec<ScannedScenario>> = roots
        .iter()
        .map(|root| scan_feature_corpus_detailed(&root.root))
        .collect();
    let corpus = corpus_ids(roots, &scans);

    let mut stale = Vec::new();
    for (root, scanned) in roots.iter().zip(scans) {
        let files: BTreeSet<PathBuf> = scanned
            .iter()
            .filter(|candidate| {
                !latest
                    .get(&(root.id.clone(), candidate.scenario_id.clone()))
                    .is_some_and(|record| {
                        !record.removed
                            && record.source_digest == candidate.source_digest
                            && record.scenario_digest == candidate.scenario_digest
                            && record.steps_digest == candidate.steps_digest
                            && record.steps == candidate.steps
                    })
            })
            .map(|candidate| candidate.path.clone())
            .collect();
        let removed: Vec<ScenarioId> = removed_from_corpus(latest, &root.id, &corpus[&root.id])
            .into_iter()
            .map(|scenario| scenario.scenario_id.clone())
            .collect();
        if !files.is_empty() || !removed.is_empty() {
            stale.push(StaleRoot {
                root: root.clone(),
                scanned,
                files,
                removed,
            });
        }
    }
    (stale, corpus)
}

/// At most three of `items`, then how many more.
pub(crate) fn first_three(items: &[String]) -> String {
    match items.len() {
        0..=3 => items.join(", "),
        n => format!("{}, +{} more", items[..3].join(", "), n - 3),
    }
}

/// A writer's stale-index refresh (0.16 D2): `canon subjects move`,
/// `canon reviews scenario`, `canon evidence add` and the other commands that
/// record something call this, so an edited, added or deleted scenario never
/// needs a separate `canon inventory sync` step. They call it LAST: once the
/// call is past every refusal and about to write what it was asked to write
/// (0.35, spec 8.2 and 12.2: a refused call writes nothing), and until then
/// they read the index as this refresh would leave it, in memory
/// ([`overlay_stale_index`]). `canon subjects get` calls it once the subject
/// is found, as the cache effect its `effectNote` declares. The read commands
/// (`canon gate check`, `canon status`) do not call it: a `read` command
/// writes nothing (0.27), so they grade the index in memory too.
///
/// It runs the same materialization `canon inventory sync` runs
/// ([`sync_one_root`]), scoped to the changed files, plus the same
/// tombstones for scenarios no feature file declares any more, and says
/// what it did in ONE stderr line prefixed with `command` (stderr, so a
/// `--json` stdout stays parseable). Silent when nothing is stale. Never
/// writes into a directory without `canon.yaml`, and never fails the
/// caller: a config error is the caller's own to report, and a root
/// that refuses to sync (format violations, a duplicate id) is named
/// with the command that shows why. The commands that grade or advance
/// (`gate check`, the ship guard, `status`) then fail closed on
/// [`unrefreshable_roots`].
///
/// The staleness check runs without a lock, so a fresh index costs no
/// waiting. A stale one is rewritten under the repo's scenario-index
/// lock ([`lock_index`]), shared with `canon inventory sync`, and
/// staleness is checked again once the lock is held: a refresh that
/// waited for another writer finds its work done and stays silent
/// instead of indexing the same change twice.
///
/// A root still on the pre-0.17 layout is not refreshed at all: one
/// stderr line names it and `canon migrate` ([`pre_0_17_detail`]), and
/// the readers that grade fail closed on it ([`unrefreshable_roots`]).
///
/// The index is derived from the `.feature` files, so rebuilding it is
/// not the kind of write a read-only command must avoid: it changes no
/// authored record, and grading a stale index would answer about specs
/// that no longer exist.
pub fn refresh_stale_index(repo: &Path, command: &str) {
    let repo = resolve_repo_root(repo);
    if !repo.join("canon.yaml").is_file() {
        return;
    }
    let Ok(ctx) = SyncCtx::from_repo(&repo) else {
        return;
    };
    let Ok(roots) = ctx.spec_roots(None) else {
        return;
    };
    let (old, roots) = split_pre_0_17(&ctx.repo, roots);
    for (_, detail) in &old {
        crate::warn_err!(
            "LAYOUT_MIGRATION_REQUIRED",
            "{command}: {}; its scenario index is NOT refreshed",
            detail
        );
    }
    // the record index mostly answers this without a scenario record being opened
    if crate::record_scope::scenario_index_vouched(&ctx.repo, &ctx.ledger_root) {
        return;
    }
    let tier = GitTier::new(&ctx.ledger_root);
    let checked = |tier: &GitTier| match stale_roots(tier, &roots) {
        Ok(stale) => Some(stale),
        Err(e) => {
            crate::warn_err!(
                "SCENARIO_INDEX_CHECK_FAILED",
                "{command}: could not check the scenario index for staleness: {e}"
            );
            None
        }
    };
    match checked(&tier) {
        Some((stale, _)) if !stale.is_empty() => {}
        _ => return,
    }
    // The repository write lock first (it is the outermost one; a writer already holds it), then the index's own.
    let _repo_lock = match crate::write_lock::hold(&ctx.repo) {
        Ok(lock) => lock,
        Err(e) => {
            crate::warn_err!(
                "SCENARIO_INDEX_NOT_REFRESHED",
                "{command}: the scenario index is stale but was not refreshed: {}",
                e.message()
            );
            return;
        }
    };
    let _lock = match lock_index(&ctx.repo) {
        Ok(lock) => lock,
        Err(e) => {
            crate::warn_err!(
                "SCENARIO_INDEX_NOT_REFRESHED",
                "{command}: the scenario index is stale but was not refreshed: {e}"
            );
            return;
        }
    };
    let Some((stale, corpus)) = checked(&tier) else {
        return;
    };
    if stale.is_empty() {
        return;
    }

    let files: Vec<String> = stale
        .iter()
        .flat_map(|stale| stale.files.iter())
        .map(|path| {
            path.strip_prefix(&ctx.repo)
                .unwrap_or(path)
                .display()
                .to_string()
        })
        .collect();
    let removed: Vec<String> = stale
        .iter()
        .flat_map(|stale| stale.removed.iter().map(|id| id.as_str().to_string()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let actor = Actor::new_unattributed("canon-inventory-sync");
    let (mut written, mut diagnostics, mut refused) = (0usize, 0usize, Vec::new());
    for StaleRoot {
        root,
        scanned,
        files,
        ..
    } in &stale
    {
        match sync_one_root(
            &tier,
            &ctx.repo,
            root,
            scanned,
            &corpus[&root.id],
            &actor,
            Some(files),
        ) {
            Ok(outcome) if outcome.is_clean() => {
                written += outcome.written;
                diagnostics += outcome.tag_diagnostics.len();
            }
            Ok(outcome) => refused.push(format!(
                "root `{}` ({} format violation(s), {} sync error(s))",
                outcome.id,
                outcome.violations.len(),
                outcome.sync_errors.len()
            )),
            Err(e) => refused.push(format!("root `{}` ({e})", root.id)),
        }
    }

    crate::record_scope::wrote(&ctx.ledger_root, RecordKind::Scenario);

    let mut what = Vec::new();
    if !files.is_empty() {
        what.push(format!(
            "{} changed feature file(s) ({})",
            files.len(),
            first_three(&files)
        ));
    }
    if !removed.is_empty() {
        what.push(format!(
            "{} scenario(s) no longer in any feature file ({})",
            removed.len(),
            first_three(&removed)
        ));
    }
    let verb = if refused.len() == stale.len() {
        "found the scenario index stale for"
    } else {
        "refreshed the scenario index from"
    };
    let mut line = format!(
        "{command}: {verb} {}: {written} record(s) written",
        what.join(" and ")
    );
    if diagnostics > 0 {
        line.push_str(&format!(", {diagnostics} tag diagnostic(s)"));
    }
    if !refused.is_empty() {
        line.push_str(&format!("; NOT refreshed: {}", refused.join(", ")));
    }
    if diagnostics > 0 || !refused.is_empty() {
        line.push_str(" — `canon inventory sync` lists them");
    }
    if refused.is_empty() {
        crate::warn_err!("SCENARIO_INDEX_REFRESHED", "{line}");
    } else {
        crate::warn_err!("SCENARIO_INDEX_NOT_REFRESHED", "{line}");
    }
}

/// A configured spec root every grading reader must refuse: its scenario
/// index is stale and cannot be refreshed (the `NOT refreshed` case of
/// [`refresh_stale_index`]), because its `.feature` files changed but
/// the root has format violations or a duplicate id, or because the
/// root is still on the pre-0.17 layout (`pre_0_17`), which is never
/// read. Either way every reader would be reading an index the corpus
/// is not in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnrefreshableRoot {
    pub id: ProjectId,
    pub violations: usize,
    pub sync_errors: usize,
    /// The files the violations and sync errors are about, as a message names them, in path order.
    pub files: Vec<String>,
    /// Why the root is refused for its layout ([`pre_0_17_detail`]):
    /// `Some` for a root still holding `.feature` files under the
    /// pre-0.17 `features/` directory, whatever the index holds.
    pub pre_0_17: Option<String>,
}

impl UnrefreshableRoot {
    /// The gate's violation for this root (0.16 M6, fail closed): an
    /// `uncovered-cell` naming the root, the class the ship gate already
    /// uses for "this subject's scenarios cannot be counted" (`scenario`
    /// routed away), because the root's scenarios cannot be graded at
    /// all. `prefix` is prepended to the detail (the transition, for the
    /// ship guard).
    pub fn violation(&self, prefix: &str) -> canon_gate::Violation {
        let detail = match &self.pre_0_17 {
            Some(detail) => format!("{prefix}{detail}; until then its scenarios are not graded"),
            None => format!(
                "{prefix}the scenario index for spec root `{}` is stale and could not be refreshed ({} format violation(s), {} sync error(s){}), so its changed .feature files are not graded; `canon inventory sync` lists the problems to fix",
                self.id.as_str(),
                self.violations,
                self.sync_errors,
                if self.files.is_empty() {
                    String::new()
                } else {
                    format!(" in {}", first_three(&self.files))
                }
            ),
        };
        canon_gate::Violation::new(
            canon_gate::FailureClass::UncoveredCell,
            self.id.as_str(),
            detail,
        )
    }
}

/// Why `root` is refused for its layout, or `None` when it holds no
/// `.feature` file under the pre-0.17 `features/` directory (0.17 D1,
/// [`canon_fmt::util::pre_0_17_feature_file`]). Names the root by id and
/// repo-relative path, and `canon migrate`; on a server by its id, its key under `specs.roots` in canon.yaml, alone.
pub fn pre_0_17_detail(repo: &Path, root: &SpecRoot) -> Option<String> {
    let first = canon_fmt::util::pre_0_17_feature_file(&root.root)?;
    let id = root.id.as_str();
    if crate::served::served() {
        return Some(format!(
            "spec root `{id}` of canon.yaml is on a layout canon no longer reads (whoever runs the server upgrades the repository)"
        ));
    }
    let shown = root.root.strip_prefix(repo).unwrap_or(&root.root);
    Some(canon_fmt::util::pre_0_17_layout_detail(
        &format!("`{id}` (`{}`)", shown.display()),
        &first,
    ))
}

/// `roots` split into those on the pre-0.17 layout (with
/// [`pre_0_17_detail`]) and the rest, each in configured order.
pub(crate) fn split_pre_0_17(
    repo: &Path,
    roots: Vec<SpecRoot>,
) -> (Vec<(SpecRoot, String)>, Vec<SpecRoot>) {
    let mut old = Vec::new();
    let mut current = Vec::new();
    for root in roots {
        match pre_0_17_detail(repo, &root) {
            Some(detail) => old.push((root, detail)),
            None => current.push(root),
        }
    }
    (old, current)
}

/// Every configured spec root a grading reader must refuse
/// ([`UnrefreshableRoot`]): the ONE decision `canon gate check`, the
/// `verifying → shipped` guard of `canon subjects move`, and `canon
/// status` fail closed on (0.16 M6, 0.17 D1), so none of them grades or
/// advances on an index the `.feature` corpus is not in. Readers that
/// only report (`query`, `context`) keep the stderr line of
/// [`refresh_stale_index`] instead. It reads the same layout check, the
/// same staleness and the same refusal ([`root_refusal`]) the refresh
/// acts on, and writes nothing. A pre-0.17 root is listed whatever the
/// index holds. Otherwise empty without `canon.yaml`, or when the config
/// or the index cannot be read: the caller reports those itself.
pub fn unrefreshable_roots(repo: &Path, records: &Snapshot) -> Vec<UnrefreshableRoot> {
    let repo = resolve_repo_root(repo);
    if !repo.join("canon.yaml").is_file() {
        return Vec::new();
    }
    let Ok(ctx) = SyncCtx::from_repo(&repo) else {
        return Vec::new();
    };
    let Ok(roots) = ctx.spec_roots(None) else {
        return Vec::new();
    };
    let (old, roots) = split_pre_0_17(&ctx.repo, roots);
    let mut refused: Vec<UnrefreshableRoot> = old
        .into_iter()
        .map(|(root, detail)| UnrefreshableRoot {
            id: root.id,
            violations: 0,
            sync_errors: 0,
            files: Vec::new(),
            pre_0_17: Some(detail),
        })
        .collect();
    let Ok(existing) = records.ledger(RecordKind::Scenario) else {
        return refused;
    };
    let latest = fold_index(existing);
    let (stale, _) = stale_roots_against(&latest, &roots);
    refused.extend(stale.iter().filter_map(|stale| {
        let mut refusal = root_refusal(&stale.root, &stale.scanned);
        refusal.keep_emptied(&stale.root, &stale.removed.iter().collect::<Vec<_>>());
        refusal.refuses().then(|| UnrefreshableRoot {
            id: stale.root.id.clone(),
            violations: refusal.violations.len(),
            sync_errors: refusal.sync_errors.len(),
            files: refusal
                .files
                .iter()
                .map(|path| file_name(&ctx.repo, &stale.root.root.join(path)))
                .collect(),
            pre_0_17: None,
        })
    }));
    refused
}

/// How a message names the file at `path`: from the repository, where it lies in it; on a server by the id of its text.
pub(crate) fn file_name(repo: &Path, path: &Path) -> String {
    crate::served::text_at(repo, path.strip_prefix(repo).unwrap_or(path)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_gate::GateCtx;
    use tempfile::TempDir;

    use crate::inventory::sync::run_sync;
    use crate::inventory::sync::tests::{write, write_clean_feature};

    /// Write `<repo>/canon.yaml` naming one root `root: specs`, with a
    /// clean feature under its pre-0.17 `features/kind=feature/` dir.
    fn pre_0_17_repo() -> TempDir {
        let repo = TempDir::new().unwrap();
        write(
            repo.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app\n      root: specs\n",
        );
        write_clean_feature(
            &repo.path().join("specs/features"),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        repo
    }

    #[test]
    fn a_pre_0_17_root_aborts_sync_naming_the_root_and_canon_migrate() {
        let repo = pre_0_17_repo();
        let outcome = run_sync(repo.path(), None).unwrap();
        assert!(!outcome.is_clean());
        assert_eq!(outcome.total_written(), 0);
        let violations = &outcome.roots[0].violations;
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(
            violations[0].class,
            canon_fmt::FmtFailureClass::LayoutGrammar
        );
        assert!(
            violations[0].detail.contains("`canon migrate`"),
            "{}",
            violations[0].detail
        );
    }

    #[test]
    fn a_pre_0_17_root_is_unrefreshable_even_with_an_empty_index() {
        let repo = pre_0_17_repo();
        let records = Snapshot::new(&GateCtx::from_repo(repo.path()).ledger_root);
        let refused = unrefreshable_roots(repo.path(), &records);
        assert_eq!(refused.len(), 1, "{refused:?}");
        let detail = refused[0]
            .pre_0_17
            .as_deref()
            .expect("refused for its layout");
        assert!(
            detail.contains("`app`") && detail.contains("`specs`"),
            "{detail}"
        );
        let violation = refused[0].violation("");
        assert_eq!(violation.class, canon_gate::FailureClass::UncoveredCell);
        assert!(
            violation.detail.contains("`canon migrate`"),
            "{}",
            violation.detail
        );
    }

    #[test]
    fn a_root_moved_back_to_the_pre_0_17_layout_is_never_tombstoned_by_a_refresh() {
        let repo = TempDir::new().unwrap();
        write(
            repo.path(),
            "canon.yaml",
            "specs:\n  roots:\n    - id: app\n      root: specs\n",
        );
        write_clean_feature(
            &repo.path().join("specs"),
            "world",
            "hotdeal",
            "01",
            "Opening the hotdeal overlay",
        );
        assert_eq!(run_sync(repo.path(), None).unwrap().total_written(), 1);
        std::fs::create_dir_all(repo.path().join("specs/features")).unwrap();
        std::fs::rename(
            repo.path().join("specs/kind=feature"),
            repo.path().join("specs/features/kind=feature"),
        )
        .unwrap();

        refresh_stale_index(repo.path(), "canon test");
        let tier = GitTier::new(&GateCtx::from_repo(repo.path()).ledger_root);
        let latest = latest_index(&tier).unwrap();
        assert_eq!(latest.len(), 1);
        assert!(
            latest.values().all(|scenario| !scenario.removed),
            "a refused root writes no tombstone"
        );
    }
}
