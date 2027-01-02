//! `canon inventory sync [--spec-root <dir>]` (s15 P3a,
//! `inventory-materialization` spec, tasks 3.1/3.4/3.5): the GENERAL
//! feature-corpus → ledger indexer. For EACH configured
//! `specs.roots[]` entry (`canon.yaml`, design D3):
//!
//! 1. Validate with `canon-fmt::check` (S11) — ANY violation ABORTS
//!    THE WHOLE ROOT, writing zero `Scenario` records for it and
//!    reporting the violation(s); never a partial sync.
//! 2. Scan `kind=feature/` via the extended `canon_fmt::gherkin::scan`
//!    (task 3.2) — each tag paired with its header's label as `title`,
//!    `source_digest` a sha256 over the `.feature` file's raw bytes, and
//!    `scenario_digest` a sha256 over that one scenario's meaning
//!    (`canon_fmt::gherkin::scenario_digests`, 0.15 D1).
//! 3. Materialize ONE `Scenario` index record per `(project_id,
//!    scenario_id)` via the normal append-only `GitTier::write`.
//!    Idempotence is LOGICAL (design D5): fold latest-per-key first
//!    (`canon_store::fold_latest_by_key`), no-op when the candidate's
//!    digests/title/tags/steps already match the latest folded record.
//!    The steps (0.30 `record-links`) are read with the `gherkin` crate
//!    ([`canon_fmt::steps`]); a file it refuses is indexed without them and
//!    the sync says so.
//!
//! # General index — never `upstream`/`InventoryEntry.covered_by`
//! The index derives ONLY from the `.feature` corpus — this module
//! NEVER reads an `upstream`/`InventoryEntry.covered_by` inventory (a
//! donor porting concern, not core canon, which is a
//! general spec-planning tool). A root's `inventory/` directory, if
//! present, is validated by `canon-fmt::check` as ordinary S11 corpus
//! hygiene — orthogonal to what `sync` indexes; `covered`/`surface_ref`
//! were dropped from `canon_model::Scenario` (task 3.3) precisely
//! because no general populator exists for them — that enrichment is
//! plugin-extensible (a future s16 porting plugin's own
//! foreign-namespace overlay record), never a core sync-populated
//! field.

mod corpus;
mod index;
mod plan;
mod refresh;
mod report;
mod roots;
mod sync;

use canon_store::tier::StoreError;

pub use corpus::{
    FeatureFileScan, ScannedScenario, feature_file_scan, scan_feature_corpus,
    scan_feature_corpus_detailed,
};
pub(crate) use corpus::{spec_sources, steps_digests};
pub(crate) use index::{file_shapes, index_is_current, record_shape};
pub use refresh::{
    UnrefreshableRoot, overlay_stale_index, pre_0_17_detail, refresh_stale_index,
    unrefreshable_roots,
};
pub(crate) use refresh::{
    file_name, fresh_stubs_of, overlay_migration_index, overlay_picked, scenario_owners,
};
pub use report::{InventoryRootReport, InventorySyncReport, format_human, format_json};
pub use roots::{
    SpecRoot, check_spec_root, load_spec_roots, require_spec_root, resolve_project_id,
};
pub use sync::{
    RootSyncOutcome, SyncCtx, SyncOutcome, preview_sync, rebuild, run_sync, run_sync_with_ctx,
};

#[derive(Debug, thiserror::Error)]
pub enum InventoryError {
    /// A PRESENT `canon.yaml` `specs:` section is malformed, or an
    /// entry's `id` doesn't parse as a [`ProjectId`](canon_model::ProjectId) — fail loud rather
    /// than silently falling back to the default root or the wrong
    /// corpus (spec: "config resolution ... does NOT fall back to the
    /// default root").
    #[error("{0}")]
    Config(String),
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A present `canon.yaml` whose `storage:` setting cannot be used, or that
    /// still holds a removed placement key.
    #[error(transparent)]
    Storage(#[from] crate::stores::StoreCliError),
    /// Another canon process held the repo's scenario-index lock for
    /// longer than a writer waits ([`lock_index`](index::lock_index)).
    #[error("{0}")]
    Locked(String),
    /// A store the sync writes cannot be written, known before anything was
    /// changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(crate::cli_error::CliError),
    /// The record store failed after `indexed` records of earlier spec roots were written: the sync stopped part-way and they stay.
    #[error(
        "the store failed after {indexed} record(s) of the spec roots before this one were indexed: {cause}"
    )]
    Stopped { indexed: usize, cause: String },
}
