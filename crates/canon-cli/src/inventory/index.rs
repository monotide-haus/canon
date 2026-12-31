//! The scenario index on disk: its record shapes, whether it is current, its latest fold and its write lock.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use canon_model::ids::SpecDigest;
use canon_model::{ProjectId, RecordKind, Scenario, ScenarioId, ScenarioStep, paths};
use canon_store::file_lock::{FileLock, FileLockError};
use canon_store::fold_latest_by_key;
use canon_store::git_tier::{GitTier, SharedRead};
use canon_store::tier::{StoreError, TierQuery};
use serde::Deserialize as _;

use super::InventoryError;
use super::corpus::feature_file_scan;
use super::refresh::split_pre_0_17;
use super::sync::SyncCtx;

/// What a scenario record and the scan of its scenario are compared by to tell a stale index ([`stale_roots_against`](super::refresh::stale_roots_against)),
/// as one digest.
fn shape(
    source: &SpecDigest,
    scenario: Option<&SpecDigest>,
    tested: Option<&SpecDigest>,
    steps: &[ScenarioStep],
) -> String {
    canon_store::partition::content_digest(&serde_json::json!([source, scenario, tested, steps]))
}

/// [`shape`] of an index record.
pub(crate) fn record_shape(record: &Scenario) -> String {
    shape(
        &record.source_digest,
        record.scenario_digest.as_ref(),
        record.steps_digest.as_ref(),
        &record.steps,
    )
}

/// Each scenario of the `.feature` file at `path` with its [`shape`]; none when the file holds no scenario.
pub(crate) fn file_shapes(path: &Path) -> Vec<(String, String)> {
    let Some(file) = feature_file_scan(path) else {
        return Vec::new();
    };
    file.scan
        .scenarios
        .iter()
        .filter(|candidate| ScenarioId::parse(&candidate.scenario_id).is_ok())
        .map(|candidate| {
            let id = &candidate.scenario_id;
            let steps = file.steps.as_ref().ok().and_then(|steps| steps.get(id));
            let shape = shape(
                &file.source_digest,
                file.scenario_digests.get(id),
                file.steps_digests.get(id),
                steps.map_or(&[], Vec::as_slice),
            );
            (id.clone(), shape)
        })
        .collect()
}

/// Whether the scenario index holds what the `.feature` files say: then [`overlay_stale_index`](super::refresh::overlay_stale_index) adds nothing to a ledger
/// and [`unrefreshable_roots`](super::refresh::unrefreshable_roots) refuses no root. `live` is the [`shape`] of each indexed scenario whose latest record is no
/// removal, by `(project, scenario)`; `files` what [`file_shapes`] gave of each `.feature` file.
pub(crate) fn index_is_current(
    repo: &Path,
    live: &BTreeMap<(&str, &str), &str>,
    files: &HashMap<PathBuf, &[(String, String)]>,
) -> bool {
    let Ok(sync) = SyncCtx::from_repo(repo) else {
        return true;
    };
    let Ok(roots) = sync.spec_roots(None) else {
        return true;
    };
    let (old, roots) = split_pre_0_17(&sync.repo, roots);
    if !old.is_empty() {
        return false;
    }
    let mut corpus: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for root in &roots {
        let id = root.id.as_str();
        let ids = corpus.entry(id).or_default();
        for path in canon_fmt::util::feature_files(&root.root) {
            let Some(shapes) = files.get(&path) else {
                return false;
            };
            for (scenario, shape) in *shapes {
                if live.get(&(id, scenario.as_str())) != Some(&shape.as_str()) {
                    return false;
                }
                ids.insert(scenario);
            }
        }
    }
    live.keys()
        .all(|(project, scenario)| corpus.get(project).is_none_or(|ids| ids.contains(scenario)))
}

/// The latest generation of every indexed scenario, per `(project_id,
/// scenario_id)` — tombstones included, since a removed latest
/// generation is exactly what a re-added scenario must supersede. The
/// fold [`sync_one_root`](super::sync::sync_one_root) writes against and [`stale_roots`](super::refresh::stale_roots) compares
/// with, so the two never disagree about what the index holds.
///
/// Each record's OWN content digest and format generation ride along
/// into the fold (s21 D3: the tie-break needs a real digest, never just
/// `at`; `s38-evidence-bearing-memory`: an equal-`at` tie is decided by
/// `envelope.schema` FIRST) — `content_digest` over the record's raw
/// JSON, the same digest `GitTier`/`PgTier` writes already compute.
pub(crate) fn latest_index(
    tier: &GitTier,
) -> Result<BTreeMap<(ProjectId, ScenarioId), Scenario>, InventoryError> {
    let existing = tier.read_shared(&TierQuery::kind(RecordKind::Scenario))?;
    Ok(fold_index(&existing))
}

/// [`latest_index`] of the scenario records already read.
pub(crate) fn fold_index(existing: &SharedRead) -> BTreeMap<(ProjectId, ScenarioId), Scenario> {
    let indexed: Vec<(Scenario, String)> = existing
        .records
        .iter()
        .filter_map(|raw| {
            Scenario::deserialize(&raw.0)
                .ok()
                .map(|scenario| (scenario, canon_store::partition::content_digest(&raw.0)))
        })
        .collect();
    fold_latest_by_key(
        indexed,
        |(scenario, _)| (scenario.project_id.clone(), scenario.scenario_id.clone()),
        |(scenario, _)| scenario.envelope.at,
        |(scenario, _)| scenario.envelope.schema,
        |(_, digest)| digest.as_str(),
    )
    .into_iter()
    .map(|(key, (scenario, _))| (key, scenario))
    .collect()
}

/// The scenarios of project `id` the index still holds live (latest
/// generation not removed) but `corpus` no longer declares: what a sync
/// of that project marks removed.
pub(crate) fn removed_from_corpus<'a>(
    latest: &'a BTreeMap<(ProjectId, ScenarioId), Scenario>,
    id: &ProjectId,
    corpus: &BTreeSet<ScenarioId>,
) -> Vec<&'a Scenario> {
    latest
        .values()
        .filter(|scenario| {
            &scenario.project_id == id
                && !scenario.removed
                && !corpus.contains(&scenario.scenario_id)
        })
        .collect()
}

/// How long a writer of the scenario index waits for another one to
/// finish before giving up.
const INDEX_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a writer of the scenario index waits: [`INDEX_LOCK_WAIT`], or the milliseconds of `CANON_TEST_INDEX_LOCK_WAIT_MS` in a debug build
/// (the tests' way to reach the end of the wait without waiting thirty seconds).
fn index_lock_wait() -> std::time::Duration {
    #[cfg(debug_assertions)]
    if let Some(millis) = std::env::var("CANON_TEST_INDEX_LOCK_WAIT_MS")
        .ok()
        .and_then(|text| text.parse::<u64>().ok())
    {
        return std::time::Duration::from_millis(millis);
    }
    INDEX_LOCK_WAIT
}

/// The repo's scenario-index lock ([`paths::SCENARIO_INDEX_LOCK_FILE`]),
/// held until this value is dropped.
///
/// An OS advisory lock on the file ([`canon_store::file_lock`]: `flock`
/// on Unix, `LockFileEx` on Windows), not the file's existence: closing
/// the file releases it, and so does the holder's death, however it
/// died, so a killed sync never leaves a stale lock behind and the file
/// itself is never deleted. Waiting is bounded ([`INDEX_LOCK_WAIT`],
/// polled), and running out is [`InventoryError::Locked`], naming the
/// file.
pub(crate) struct IndexLock {
    _lock: FileLock,
}

/// Take [`IndexLock`] for the repo rooted at `repo`.
pub(crate) fn lock_index(repo: &Path) -> Result<IndexLock, InventoryError> {
    match FileLock::acquire(
        &repo.join(paths::SCENARIO_INDEX_LOCK_FILE),
        index_lock_wait(),
    ) {
        Ok(lock) => Ok(IndexLock { _lock: lock }),
        Err(FileLockError::Busy(waited)) => Err(InventoryError::Locked(format!(
            "another canon process has been writing the scenario index for {}s (it holds `{}`); retry once it finishes",
            waited.as_secs(),
            paths::SCENARIO_INDEX_LOCK_FILE
        ))),
        Err(FileLockError::Io(e)) => Err(StoreError::from(e).into()),
    }
}
