//! `canon ingest-records [--repo <dir>] [--watch]` (S14
//! `s14-artifact-ingest-cli`): the artifact/verdict half of canon's
//! join-spine driver — the exact "future `canon ingest-records` artifact-ingest
//! CLI wiring" `crates/canon-ingest/src/artifact_registry.rs`'s own doc
//! comment and the s4-artifact-ingest and s6-role-strategy-memory
//! tasks lists' honesty notes name as a DEFERRED residual —
//! (adapters -> derive -> persist, with a documented seam for whatever
//! couldn't be persisted) over `ArtifactAdapter`/canon-learn.
//!
//! # The S4 dependency boundary (frozen, never crossed here)
//! `canon-ingest` stays canon-store-free at runtime (S4 task 0.1) —
//! this module is where the two meet. Two adapter shapes, fed two
//! different ways:
//! - **`Path`-source adapters** (`ledger`/`divergence`)
//!   resolve their own root from the `canon.yaml`-configured
//!   [`canon_model::files::canon_yaml::ArtifactSourceConfig`] and scan it directly —
//!   [`canon_ingest::artifact_registry::resolve_and_parse`]'s existing
//!   config-driven scan path, unchanged, is the ONLY thing this module
//!   calls for them.
//! - **`Records`-source adapters** (`review`/`divergence-native`) cannot be
//!   driven by that config-driven scan at all — `resolve_and_parse`
//!   returns [`canon_ingest::artifact_registry::ArtifactDispatchOutcome::UnsupportedSource`]
//!   for them, by design (the P1 silent-drop `ReviewS4Full` fixed).
//!   THIS driver is what `artifact_registry`'s own doc comment names as
//!   the missing piece: it reads canon's own `Review`/`Divergence`
//!   records straight off `canon-store`'s `Store` (opened
//!   ONCE, up front, by [`crate::stores::open_store_for_read`]; a store
//!   opens only for a kind this pass reads) through
//!   [`canon_store::store::Store::query`], the same read path `canon query`
//!   uses, and hands the resulting
//!   `Vec<RawRecord>` to [`canon_ingest::ArtifactAdapter::parse`]
//!   directly as [`canon_ingest::ArtifactSourceHandle::Records`] —
//!   `canon-ingest` itself never touches `canon-store`.
//!
//! Every adapter's contribution (or its absence, and why) is reported
//! in [`ArtifactIngestOutcome::adapters`] — a `Records`-source adapter
//! whose read failed degrades to `status: "unavailable"` with the
//! reason, it is NEVER folded into a silent zero-events outcome
//! indistinguishable from "nothing to report" (the exact collapse
//! `ArtifactDispatchOutcome::UnsupportedSource` exists to prevent one
//! layer down — this driver extends that same discipline to its own
//! records-source read step).
//!
//! # Verdict derivation and persistence
//! Every collected [`canon_ingest::ArtifactEvent`] is folded through
//! [`canon_ingest::verdict::derive_verdict`] +
//! [`canon_ingest::verdict::attach_regime_key`] (S4's own frozen,
//! table-driven mapping — this module adds no verdict logic of its
//! own), grouped by the resulting `regime_key` into
//! [`canon_learn::Trajectory`]s, and persisted via
//! [`canon_learn::store_trajectory`] into the SAME
//! `ParquetTrajectoryStore` (under the `canon.yaml`-configured
//! `learn.root`, `canon_learn::LearnConfig::root`) that `canon
//! retrieve` and `canon-report`'s marts already read — no second store,
//! no new seam in `canon-learn` was needed (`store_trajectory`/
//! `Trajectory::new`/`distill_namespace` are already public API,
//! `crates/canon-learn/tests/fixture_round_trip.rs` already proves the
//! exact store->distill->rebuild->search round trip this module drives
//! with SYNTHETIC data; this module is the real-data caller that test's
//! own doc comment names as the deferred residual). Immediately after a
//! successful persist, [`rebuild_namespace_converged`] re-derives that
//! regime's distilled `StrategyItem`s too — without this, S9's
//! `mart_role_memory` (which reads ONLY the distilled tier,
//! `stg_strategy_items`) would stay empty even after a successful
//! ingest, defeating this whole change's purpose.
//!
//! `regime_key`'s `<hash>` component is
//! [`canon_ingest::digest::content_digest`] of the source event's
//! own [`event_identity`] (`scenario:<id>@<project_id>` /
//! `scenario:<id>@-` when the event names no project) — the same digest primitive plan cursor
//! file names use (not a new hashing scheme) to give related events sharing one
//! identity (e.g. an open review finding and its later remediation on
//! ONE project's scenario) the identical `regime_key`, folding them
//! onto ONE trajectory exactly as [`canon_learn::Trajectory`]'s own doc
//! comment describes. The project half is load-bearing: a `Scenario`'s
//! identity is the PAIR `(project_id, scenario_id)`, so without it two
//! projects defining one scenario id folded onto one regime (see
//! [`join_key_identity`]).
//!
//! Write-time idempotence (S4 tasks.md group 6) IS
//! enforced here, over the trajectory's FULL identity
//! ([`trajectory_content_digest`]: an identity-shape version, the
//! `regime_key`, the ordered `VerdictRow` contents, AND the rendered
//! `task`/`context` — reusing the SAME [`content_digestNone`](canon_ingest::digest::content_digest) primitive
//! `regime_key`'s own `<hash>` component uses, not a new hashing
//! scheme). Before persisting, [`run`] compares that identity against
//! every trajectory already recorded under the EXACT SAME `regime_key`
//! and skips the persist when one matches (counted,
//! `ArtifactIngestOutcome::trajectories_skipped_duplicate`) rather than
//! double-writing — a repeat `canon ingest-records` pass over an
//! UNCHANGED corpus re-derives the identical identity
//! (`canon_ingest::scanner::scan_dir`'s deterministic byte-lexical file
//! order, plus [`group_by_regime`]'s total data-derived sort, means the
//! SAME `VerdictRow` sequence AND the same rendered bytes every pass)
//! and persists nothing new.
//!
//! # A rebuild supersedes this driver's own older derivation
//! Folding the RENDERED text into that identity is what makes an
//! UPGRADE converge. The pre-s38 digest covered only `regime_key` +
//! ordered verdict rows and was compared BEFORE the text was rendered,
//! so every trajectory written before s38/s39 kept its digest across
//! the text change, was skipped as a duplicate on the next pass, and
//! re-distilled its old ingest-driver prose forever — an upgrading user
//! never gained evidence lines, antecedents, or joined scenario titles
//! unless they deleted `.canon/learn` by hand. Hand-deleting a store is
//! not an upgrade path, so it is not this driver's contract.
//!
//! A fresher identity ALONE would only double the corpus, though: the
//! stale row still sits in the namespace and a distill pass folds every
//! row handed to it. So the identity is split in two.
//! [`trajectory_derivation_key`] names the LOGICAL verdict set
//! (`regime_key` + the ordered rows — the pre-s38 digest's exact shape,
//! deliberately unversioned so it still recognizes rows written by any
//! earlier canon), and a re-derivation of a logical verdict set this
//! driver already wrote REPLACES that row rather than landing beside it,
//! by reusing the stored row's own [`canon_learn::TrajectoryId`].
//! [`plan_trajectory`] states the rule and why that id is the stable
//! choice. A genuinely NEW verdict set (a different or additional
//! verdict folded onto the same `regime_key`) is still a FRESH row
//! alongside the untouched prior ones — the raw tier stays append-only
//! across DISTINCT derivations (design decision 3); the only bytes this
//! driver ever overwrites are its own previous answer to the identical
//! question.
//!
//! ## Two stored copies of one verdict set converge too
//! s41 (`review-hardening`) first stated that rule for a SINGLE stale
//! row, arguing the candidate set could never be larger because this
//! driver writes one row per verdict set. The re-review rejected the
//! argument, and rightly: a pre-s38 pass appended a SECOND row whenever
//! the renderer changed under it (its digest ignored rendered text), so
//! an upgrading user really can hold two rows for one verdict set — and
//! then whichever sibling happened to carry the fresh text made the
//! duplicate check return before supersession ran, stranding the other
//! row's pre-s38 prose in the distilled tier forever.
//!
//! So the whole candidate set converges, on ONE rule stated in ONE place
//! ([`canonical_driver_rowNone`](convergence::canonical_driver_row)): among this driver's own rows sharing a
//! derivation key, the SMALLEST id is CANONICAL and every other is
//! SUPERSEDED. [`plan_trajectory`] keeps the canonical row current — it
//! skips a pass only when the CANONICAL row itself already carries the
//! freshly rendered identity, never because a sibling does — and
//! [`rebuild_namespace_converged`] distills what supersession left and
//! removes the superseded rows it is allowed to remove, so one logical
//! verdict set becomes one strategy set instead of one per stored copy.
//! One pass converges any number of copies: the rule is a pure function
//! of the stored rows, so both halves pick the same canonical row
//! without passing any state.
//!
//! ## …and the superseded rows are removed, not merely withheld
//! s41 could only withhold them. `canon_learn::TrajectoryStore` had no
//! deletion primitive at all, so an upgraded namespace's raw row COUNT
//! could never shrink and N stored copies of one verdict set stayed N
//! files forever — every tier a reader consumed converged while the raw
//! layer accumulated. s42 (`close-the-open-loops`) added
//! `canon_learn::TrajectoryStore::delete_by_id` and
//! [`rebuild_namespace_converged`] uses it, so the raw layer converges
//! too.
//!
//! That destroys something, which is worth naming plainly. A superseded
//! row's bytes were the audit trail of what an EARLIER canon rendered for
//! this verdict set, and once deleted three things stop resolving: a
//! `source_trajectory_ids` provenance pointer in a strategy promoted
//! (git-tracked, front-matter) before this convergence rule existed, back
//! when a superseded copy could still be distilled; a
//! `canon_learn::mark_trajectory_verdict` aimed at that id from the S7
//! webhook path, which now fails loud rather than marking a row nothing
//! reads; and the row's own line in S9's `stg_trajectories`, so the
//! funnel's verdict count stops counting one logical verdict set once per
//! stored copy.
//!
//! ### The derivation key is NOT enough to authorize that delete
//! Being superseded means only that the canonical row answers the same
//! QUESTION: same `regime_key`, same ordered `VerdictRow`s (that IS
//! [`trajectory_derivation_key`]), same [`ARTIFACT_INGEST_TAGNone`](identity::ARTIFACT_INGEST_TAG). It says
//! nothing about the two fields a stored row carries that no derivation
//! determines, because both are written independently and LATER
//! ([`RowProvenanceNone`](convergence::RowProvenance)): S7's rolled-up `verdict_record` (outcome+reward,
//! written back by `canon_learn::mark_trajectory_verdict` — this
//! driver's own persist loop, or the S7 webhook receiver) and the
//! `run_id` a `--run` pass stamped. Both are deliberately outside
//! [`trajectory_content_digest`] AND [`trajectory_derivation_key`], for
//! reasons stated at each, so two rows CAN share a derivation key and
//! still disagree about them.
//!
//! Deleting on the derivation key alone would therefore destroy real
//! evidence, not an old rendering. `canon strategies promote` reads exactly
//! these fields off `query_by_regime_key`'s rows — `OccurrencePromotionGate`
//! folds `verdict_record.outcome` (one `Failure` resets its success
//! streak) and `CrnPromotionGate` folds `verdict_record.reward` — so
//! dropping a losing row recorded `Failure` while the canonical row holds
//! `Success` removes the contradiction the gate was refusing on, and
//! turns a refusal into a promotion. And dropping a losing row's `run_id`
//! can remove this regime's last trajectory attributing that run, which
//! is the row `mart_flywheel_funnel`'s attribution stage joins on
//! (`(run_id, role)`) — the canonical row does not answer for it, because
//! attribution is stamped per WRITE, not per verdict set.
//!
//! So the delete carries a SECOND bar, on top of supersession
//! ([`RawConvergenceNone`](convergence::RawConvergence)): a superseded row is removed only when every
//! independently-written field it carries is also carried by the
//! canonical row — either unset on the loser (`Pending` at the default
//! reward; no `run_id`), i.e. no claim at all, or byte-for-byte the
//! canonical row's own value. For those rows, and only those, the
//! original statement holds exactly: no verdict evidence is lost, only an
//! older RENDERING of evidence the canonical row still carries verbatim.
//!
//! A superseded row that fails the bar is KEPT — not merged, not
//! deleted, and reported
//! ([`ArtifactIngestOutcome::convergence_conflicts`]). Keeping it is the
//! conservative direction on purpose: a `Failure` and a `Success` for one
//! verdict set have no lossless merge, so any automatic resolution is a
//! choice about promotion evidence made by a garbage collector, whereas
//! the cost of keeping the row is one parquet file and one standing
//! report line an operator can act on. It stays withheld from the
//! distiller exactly as s41 left it, so its stale prose is still served
//! to nobody; the raw file simply survives until a human decides which
//! verdict is true. The convergence is a fixpoint either way — a kept
//! conflict is re-reported, never re-deleted, and the distilled tier it
//! rebuilds is byte-identical every pass.
//!
//! And s41 had already denied superseded rows every tier a reader
//! consumes, so nothing served to an agent could cite them before the
//! delete either; what changes is that the deletable ones stop costing
//! bytes and stop inflating a raw-tier count. A row this driver did not
//! write is never a candidate ([`canonical_driver_rowNone`](convergence::canonical_driver_row) rung 2), so no
//! fixture, no webhook write and no future writer's evidence is reachable
//! down this path.
//!
//! # Documented seam
//! A `Records`-source adapter's read genuinely CAN fail — no live
//! `tiers.pg` DSN (s29 design D6: the printed reason now names the
//! configured `dsn_env`/`bucket_env`, never a bare guess), `canon.yaml`
//! missing/unreadable, or `review`/`divergence-native`
//! simply unrouted — that adapter alone degrades to zero events
//! (reported, never silent, see above) while every `Path`-source
//! adapter and the persistence step still run normally. A genuinely
//! MALFORMED `canon.yaml` (bad YAML/policy syntax, an invalid pg
//! schema, a non-forward aging rule, …) is NOT this per-adapter
//! degrade, though (s29 design D6): it fails the WHOLE `canon ingest
//! artifacts` command loud, exactly like every other write command's
//! contract — "lenient" describes rung reachability only, config
//! correctness always stays loud. `canon-learn`'s own parquet store
//! has no analogous "unreachable" failure mode (`ParquetTrajectoryStore::open`
//! never fails — it is a bare `PathBuf`, directories are created lazily
//! on write), so, with no whole-batch unwritten
//! fallback, this driver's persistence step degrades per-trajectory: an
//! unregistered role (`canon.yaml` `learn.roles`) is skipped and
//! counted (`ArtifactIngestOutcome::trajectories_skipped_unregistered_role`),
//! never a fatal error for the rest of the batch.
//!
//! # S15 P4: native verdict adapters (design D7)
//! Two more `Records`-source adapters, `review`/`divergence-native`,
//! read canon's OWN `Review`/`Divergence` tiers (never a raw
//! ledger/divergence-manifest artifact) into verdicts — tagged
//! [`canon_ingest::artifact_registry::ArtifactAdapterEntry::native_verdict`]
//! `true`. They are driven ONLY when
//! `ArtifactSourceConfig::native_records` is `true` — [`run`] validates
//! ([`validate_artifact_source_config`]) that this switch is
//! XOR-exclusive with `ledger_root`/`divergences_root`
//! BEFORE any adapter read runs (spec `native-record-flywheel`
//! Requirement 3: the raw and native paths' verdict rows differ
//! slightly, so [`trajectory_content_digest`] would not dedupe them,
//! silently double-counting the same evidence). A `native_verdict:
//! true` entry with the switch off reports `status: "disabled"`
//! (never `"unavailable"`, reserved for a genuine read failure) and is
//! skipped entirely. Their
//! events carry `detail["native_kind"]` (`"review"` |
//! `"divergence"`, plus `"status"` for the latter) instead of a
//! `derive_verdict`-mapped [`canon_ingest::ArtifactEventKind`] (always
//! `NonVerdict` for these two) — [`derive_verdict_for_event`] reads
//! that tag to dispatch to
//! [`canon_ingest::verdict::derive_native_review_verdict`]/
//! [`canon_ingest::verdict::derive_native_divergence_verdict`] instead
//! of [`canon_ingest::verdict::derive_verdict`], then rejoins the SAME
//! `attach_regime_key` + grouping + `trajectory_content_digest` +
//! `store_trajectory` + [`rebuild_namespace_converged`] path every
//! other event already uses.
//!
//! # s39: the antecedent join (`joined-evidence-grounding`)
//! The verdict derivation above is a FILTER. An event
//! [`derive_verdict_for_event`] scores `None` for — most plainly an
//! `open`/`deferred` native divergence, which
//! [`canon_ingest::verdict::derive_native_divergence_verdict`] maps to
//! `None` CORRECTLY, because an open finding is not an outcome yet —
//! never reaches the accumulator, and its prose goes with it. On
//! canon's own corpus that discards the richest evidence the repo
//! holds: the `open` ship-blocker findings, each a file-and-line
//! locator plus a symptom and a remedy, while what survives is the bare
//! resolution narrative ("Fixed and independently re-verified+attested
//! at `<sha>`"). canon distilled THAT it got fixed and threw away WHAT
//! was broken — and both halves were already parsed, in the same batch,
//! in the same `Vec`, one loop before the drop.
//!
//! s39 (`joined-evidence-grounding`) closes that read-side, over the
//! join spine, with no new record kind and no extra tier read:
//! [`index_antecedents`] indexes every prose-bearing NON-verdict event
//! by its [`event_identity`] before the accumulation loop runs, and
//! each verdict-bearing event absorbs ([`antecedents_before`]) the
//! indexed events on its OWN identity at or before it in time. That
//! identity carries the `project_id` for a scenario-keyed event, and it
//! is the SAME string [`regime_hash`] digests — so "shares my join key"
//! and "would have folded onto my regime" can never disagree, and one
//! project's finding can never attach to another project's verdict. A
//! `resolved` divergence therefore distills together with the `open`
//! findings it closed, rendered as a visibly distinct block in the
//! trajectory's `context` ([`RegimeEvidence::trajectory_textNone`](regime_evidence::RegimeEvidence::trajectory_text)).
//!
//! Nothing about verdict derivation moves. An open finding still mints
//! no verdict, no reward and no trajectory of its own — it contributes
//! evidence TEXT to a trajectory some OTHER event's verdict created.
//!
//! # s42: attributing a trajectory to its dispatched run
//! [`run`] takes an OPTIONAL [`RunId`] — `canon ingest-records --run`,
//! s42 (`close-the-open-loops`) task 3.2 — and stamps it onto every
//! trajectory this pass WRITES ([`plan_trajectory`]). That closes s40
//! task 3.1, which asked `mart_flywheel_funnel`'s `applied` stage to
//! count "a resolved trajectory joined to its own run" and was left open
//! as unimplementable: this driver mints a trajectory from an ARTIFACT,
//! so it had no run in hand, and `canon_learn::Trajectory` carried no
//! run id to put one in.
//!
//! The value is PASSED, never derived. Nothing here consults the wall
//! clock, the authoring role, or the newest file in `.canon/dispatch/` to
//! decide which run an artifact "probably" belongs to — an ingest outside
//! a dispatched run leaves the field absent and the mart falls back to
//! its labelled proxy. A `Some` is admitted against this repo's own
//! dispatch manifests ([`resolve_dispatched_run`]) before any adapter
//! read runs, so a typo'd run id fails the pass rather than stamping an
//! attribution that silently joins to nothing.
//!
//! Attribution is outside BOTH write-identity digests
//! ([`trajectory_content_digest`], [`trajectory_derivation_key`]) — it
//! describes the write, not what the trajectory says, and folding it in
//! would break the idempotence this module's own contract rests on.
//! [`plan_trajectory`] states that in full.

use canon_learn::TrajectoryStore;
mod convergence;
mod identity;
mod outcome;
mod records;
mod regime_evidence;
mod scenario_titles;
mod source_config;

use crate::context::resolve_repo_root;
use crate::dispatch::DispatchError;
use crate::stores::StoreCliError;
use canon_ingest::artifact_adapter::{ArtifactEvent, ArtifactJoinKey, ArtifactSourceHandle};
use canon_ingest::artifact_registry::{ArtifactDispatchOutcome, ArtifactSourceKind};
use canon_ingest::verdict::{attach_regime_key, VerdictRow};
use canon_learn::{
    mark_trajectory_verdict, store_trajectory, LearnConfig, LearnError, ParquetStrategyStore,
    ParquetTrajectoryStore, RewardRegistry, RoleRegistry, VerdictOutcome,
};
use canon_model::envelope::RecordKind;
use canon_model::ids::{RegimeKey, RunId};
use canon_model::records::RunStatus;
use canon_store::store::Store;
use convergence::{plan_trajectory, rebuild_namespace_converged, PersistPlan};
use identity::{
    event_identity, event_project_id, join_key_identity, regime_hash, repo_label,
    trajectory_content_digest, trajectory_derivation_key,
};
pub use outcome::{
    format_human, format_json, ArtifactAdapterSummary, ArtifactIngestOutcome, ConvergenceConflict,
    PersistedTrajectory,
};
use records::{read_kind_records, read_records_for};
use regime_evidence::{
    antecedents_before, derive_verdict_for_event, group_by_regime, index_antecedents,
    DerivedVerdict,
};
use scenario_titles::ScenarioTitleIndex;
pub(crate) use source_config::load_artifact_source_config;
pub use source_config::removed_artifact_key;
use source_config::validate_artifact_source_config;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum ArtifactIngestError {
    #[error(transparent)]
    Learn(#[from] LearnError),
    #[error(transparent)]
    RegimeKey(#[from] canon_model::ids::JoinKeyError),
    /// `canon.yaml`'s `storage:` setting cannot be used, or it still holds a
    /// removed placement key — surfaced by `main.rs` as a refusal.
    #[error(transparent)]
    Open(#[from] StoreCliError),
    /// `canon.yaml`'s `artifacts:` section still sets a key canon
    /// removed (`openspec_root`, 0.54) — refused, never read as absent,
    /// and surfaced as `CONFIG_INVALID` with reason `ARTIFACTS`.
    #[error("canon.yaml `artifacts.{0}` was removed in canon 0.54.0 and is no longer read; remove the key")]
    RemovedKey(&'static str),
    /// `artifacts.native_records: true` configured together with ANY
    /// raw-artifact path field (`ledger_root`/`divergences_root`) —
    /// design D7's XOR, rejected by
    /// [`validate_artifact_source_config`] BEFORE any adapter read
    /// runs (spec `native-record-flywheel` Requirement 3), surfaced by
    /// `main.rs` as a nonzero exit exactly like `Learn`/`RegimeKey`.
    #[error("canon.yaml artifacts config: {0}")]
    ConfigXor(String),
    /// A store the pass writes cannot be written, known before anything was
    /// changed (`WRITE_DENIED` or `WRITE_INVALID`).
    #[error("{}", .0.message())]
    Unavailable(crate::cli_error::CliError),
    /// `--run <RunId>` (s42 (`close-the-open-loops`) task 3.2) names a
    /// run this repo has no dispatch manifest for — rejected by
    /// [`resolve_dispatched_run`] BEFORE any adapter read runs.
    ///
    /// The same admission bar, against the same path, that `canon
    /// runs end` applies (`crate::dispatch::DispatchError::
    /// NoSuchRun`): only a run this repo actually dispatched can be
    /// attributed. Accepting a well-formed-but-unknown ULID would let a
    /// typo stamp every trajectory of the pass with an attribution
    /// pointing at nothing, which `mart_flywheel_funnel` would then
    /// silently drop on the join — a wrong claim that reads exactly like
    /// no claim, and the one failure mode this whole field exists to
    /// avoid.
    #[error(
        "--run `{run_id}` has no dispatch manifest at {path} — only a run begun by `canon runs create` on this repo can be attributed; omit --run to ingest without attribution"
    )]
    UnknownRun { run_id: String, path: String },
    /// `--run <RunId>` names a manifest that exists but is not a `Run`
    /// record this driver can read — s42 (`close-the-open-loops`)
    /// re-review (`ReviewAttribution` finding 1). Covers every way
    /// `crate::dispatch::read_dispatched_manifest`'s first two rungs can
    /// fail: an entry at that path that is a DIRECTORY, a permission or
    /// I/O failure, and bytes that do not deserialize as a `Run`
    /// (truncated, hand-edited, or a foreign JSON document that merely
    /// happens to be named `<run_id>.json`).
    ///
    /// Deliberately NOT folded into [`ArtifactIngestError::UnknownRun`]:
    /// "this repo never began that run" and "the record of that run is
    /// damaged" are different operator problems with different fixes,
    /// and the pre-hardening code could not tell them apart at all
    /// because it probed with `metadata` and never opened the file.
    #[error(
        "--run `{run_id}`'s dispatch manifest at {path} is not a readable Run record ({detail}) — attribution is only ever taken from the manifest `canon runs create` wrote; repair or remove it, or omit --run to ingest without attribution"
    )]
    UnreadableRunManifest {
        run_id: String,
        path: String,
        detail: String,
    },
    /// `--run <RunId>` names a manifest whose OWN `run_id` is a
    /// different run — `crate::dispatch::read_dispatched_manifest`'s
    /// third rung, the same `DispatchError::RunIdMismatch` `canon
    /// runs end` refuses a close on.
    ///
    /// The filename is the dispatch side-channel's only index, so a
    /// copied or hand-renamed manifest would otherwise let one run's
    /// identity answer for another's — and here that answer is stamped
    /// onto EVERY trajectory the pass writes, which is a false
    /// attribution rather than a failed one.
    #[error(
        "--run `{run_id}`'s dispatch manifest at {path} records run_id `{found}` — the filename is that side-channel's only index, so admitting it would attribute every trajectory of this pass to a run you did not name"
    )]
    MisfiledRunManifest {
        run_id: String,
        path: String,
        found: String,
    },
    /// `--run <RunId>` names a readable, correctly-filed manifest whose
    /// run was never DISPATCHED: `canon_model::records::RunStatus::
    /// Pending`, the one state that means no execution ever started.
    ///
    /// This driver's lifecycle rung is deliberately WEAKER than `canon
    /// runs end`'s, which admits only `(Running, ended_at: None)`.
    /// `end` MUTATES the run, so it needs the single closeable state;
    /// this pass only reads an attribution target, and a run that
    /// already closed (or was aborted) genuinely executed — trajectories
    /// derived inside it belong to it, and refusing them would make a
    /// wrapper that closes its run before a final ingest unable to
    /// attribute anything. `Pending` is the one status where attributing
    /// would assert an execution that never happened.
    #[error(
        "--run `{run_id}` records status `pending` at {path} — a pending run was never dispatched, so no execution exists for this pass's trajectories to belong to; {begin}omit --run to ingest without attribution", begin = crate::served::or("begin the run with `canon runs create`, or ", "")
    )]
    RunNeverDispatched { run_id: String, path: String },
}

/// Admits `--run <RunId>` (s42 (`close-the-open-loops`) task 3.2) by
/// resolving the dispatch manifest [`crate::dispatch::begin`] wrote for
/// it, at the SAME `<repo>/.canon/dispatch/<run_id>.json` path
/// [`crate::dispatch::end`] resolves a close through, and holding it to
/// the SAME typed admission contract — literally the same function,
/// [`crate::dispatch::read_dispatched_manifest`], not a second statement
/// of it here.
///
/// That function's three rungs, restated only in terms of what each one
/// means for ATTRIBUTION (it states them in full):
///
/// 1. the manifest must be readable — absence alone is
///    [`ArtifactIngestError::UnknownRun`] ("this repo never began that
///    run"); a DIRECTORY at that path, a permission failure, or bytes
///    that are not a `Run` document are
///    [`ArtifactIngestError::UnreadableRunManifest`];
/// 2. it must deserialize as a typed
///    [`canon_model::records::Run`] — same variant; and
/// 3. its OWN `run_id` must equal the id the operator typed, else
///    [`ArtifactIngestError::MisfiledRunManifest`].
///
/// Then ONE rung of this driver's own: the run must have been DISPATCHED,
/// i.e. anything but [`RunStatus::Pending`]
/// ([`ArtifactIngestError::RunNeverDispatched`]). Deliberately weaker
/// than `runs end`'s `(Running, ended_at: None)` predicate, and the
/// variant's own doc says why: `end` mutates the run and so needs the
/// single closeable state, while this pass only reads an attribution
/// target, and a closed or aborted run genuinely executed.
///
/// Until s42's re-review (`ReviewAttribution` finding 1) this was a bare
/// `std::fs::metadata` probe, which succeeds for all three of a
/// directory, a truncated JSON file, and a valid `Run` filed under
/// somebody else's id — and the unchecked id was then stamped onto every
/// trajectory the pass wrote. A false attribution is worse than none:
/// `mart_flywheel_funnel` would assert a relationship the corpus does not
/// hold, which is the one failure mode this whole field exists to avoid.
/// Reading the file is affordable precisely because it is read once, per
/// pass, before any adapter runs.
///
/// Still a filesystem read rather than a tier read, for the reason it
/// always was: the manifest is written unconditionally by `dispatch
/// begin` and survives `runs end` (which rewrites it in place),
/// whereas the tier write s42 task 1.1 adds is documented as degrading to
/// manifest-only when the progress store is down. Gating attribution on the
/// tier would make a correct `--run` fail on exactly the repos that
/// degraded.
fn resolve_dispatched_run(repo: &Path, run_id: Option<&RunId>) -> Result<(), ArtifactIngestError> {
    let Some(run_id) = run_id else { return Ok(()) };
    let manifest_path = repo
        .join(crate::dispatch::DISPATCH_DIR)
        .join(format!("{run_id}.json"));
    let run = match crate::dispatch::read_dispatched_manifest(&manifest_path, *run_id) {
        Ok(run) => run,
        Err(DispatchError::NoSuchRun {
            run_id: named,
            path,
        }) => {
            return Err(ArtifactIngestError::UnknownRun {
                run_id: named,
                path,
            })
        }
        Err(DispatchError::RunIdMismatch {
            path,
            expected,
            found,
        }) => {
            return Err(ArtifactIngestError::MisfiledRunManifest {
                run_id: expected,
                path,
                found,
            });
        }
        Err(DispatchError::Unreadable { path, detail }) => {
            return Err(ArtifactIngestError::UnreadableRunManifest {
                run_id: run_id.to_string(),
                path,
                detail,
            });
        }
        // `Denied` and `ManifestUnavailable` — a permission failure, an error a
        // repeat can pass — plus, exhaustively, any variant
        // `read_dispatched_manifest` does not construct today. A manifest the
        // run cannot be attributed from is unusable for attribution however
        // it failed, and the wrapped error carries the diagnosis verbatim.
        Err(other) => {
            return Err(ArtifactIngestError::UnreadableRunManifest {
                run_id: run_id.to_string(),
                path: manifest_path.display().to_string(),
                detail: other.to_string(),
            });
        }
    };
    if run.status == RunStatus::Pending {
        return Err(ArtifactIngestError::RunNeverDispatched {
            run_id: run_id.to_string(),
            path: manifest_path.display().to_string(),
        });
    }
    Ok(())
}

/// One scan -> derive-verdict -> persist pass over every registered
/// `ArtifactAdapter` (module doc).
///
/// `run_id` is the dispatched run this pass is executing inside, from
/// `canon ingest-records --run` (s42 (`close-the-open-loops`) task
/// 3.2). `None` — the overwhelming case, and every pre-s42 invocation —
/// means the trajectories this pass writes record NO run, rather than one
/// guessed from the clock or from `.canon/dispatch/`'s newest entry. A
/// `Some` is admitted against this repo's own dispatch manifests
/// ([`resolve_dispatched_run`], which reads and validates the manifest as
/// a typed `Run` through `runs end`'s own contract) BEFORE any
/// adapter read runs, so an unknown, damaged, misfiled or never-dispatched
/// run fails the whole pass loud instead of stamping an attribution that
/// joins to nothing — or, worse, one that joins to the wrong run.
/// [`plan_trajectory`] states where the value lands and why it is outside
/// both write-identity digests.
fn run_pass(
    repo: &Path,
    run_id: Option<&RunId>,
    dry_run: bool,
) -> Result<ArtifactIngestOutcome, ArtifactIngestError> {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = repo.join("canon.yaml");
    let canon_yaml_text = std::fs::read_to_string(&canon_yaml_path).unwrap_or_default();

    resolve_dispatched_run(&repo, run_id)?;
    let artifact_config = load_artifact_source_config(&repo, &canon_yaml_text);
    if let Some(key) = removed_artifact_key(&canon_yaml_text) {
        return Err(ArtifactIngestError::RemovedKey(key));
    }
    validate_artifact_source_config(&artifact_config)?;
    // `LearnConfig::from_manifest`'s own contract (crates/canon-learn/
    // src/config.rs): a genuinely ABSENT `learn:` section (or an empty
    // `canon.yaml`) already resolves to `Ok(LearnConfig::default())`
    // inside `from_manifest` itself — that clean-default case is NOT
    // touched here. Only a malformed `learn:` section (bad YAML, an
    // invalid `roles:`/`promotion:` kebab-slug `RoleId`, a non-positive
    // `promotion.<role>.n_min`/`window_days`) reaches `Err`, and that
    // MUST fail this whole pass loud (`?` into `ArtifactIngestError::
    // Learn`, surfaced by `main.rs` as a nonzero exit) rather than
    // silently falling back to `LearnConfig::default()` and persisting
    // this run's trajectories into `<repo>/.canon/learn` — the wrong
    // store whenever the repo configured a different `learn.root`.
    let learn_config = LearnConfig::from_manifest(&canon_yaml_text)?;

    // ONE store opened up front: a malformed `storage:` setting (or a
    // removed placement key) fails the WHOLE command loud here,
    // matching the contract of the other ingest drivers; `canon.yaml`
    // missing/unreadable degrades every `Records`-source adapter to
    // "unavailable" (the pre-existing "documented seam" posture). A
    // store opens on first use, so only the kinds a pass reads open one.
    let (store, missing_config_reason): (Option<Store>, Option<String>) =
        match crate::stores::open_store_for_read(&canon_yaml_path) {
            Ok(store) => (Some(store), None),
            Err(StoreCliError::ReadCanonYaml { path, source }) => {
                (None, Some(format!("reading `{path}`: {source}")))
            }
            Err(other) => return Err(other.into()),
        };

    // s39: ONE read of the `Scenario` ledger index for the whole pass —
    // never one per event — through the exact read path every
    // `Records`-source adapter above uses ([`read_kind_records`]).
    //
    // A missing/unreadable `canon.yaml`, an unrouted `scenario` kind, or
    // an unreachable routed rung degrades to an EMPTY index and a
    // NORMAL run: this join only ever enriches text a trajectory would
    // have carried anyway, so its absence cannot add, drop, or alter a
    // single verdict or trajectory. That is what makes it different from
    // an adapter read failure, which loses evidence outright and
    // therefore MUST surface as `status: "unavailable"` in
    // `ArtifactIngestOutcome::adapters` (module doc's "documented
    // seam") — there is no adapter here to report, and inventing one
    // would misreport a read no registry entry owns. A genuinely
    // MALFORMED `canon.yaml` still fails the whole command loud, above,
    // before this line is ever reached.
    let scenario_titles = read_kind_records(
        RecordKind::Scenario,
        store.as_ref(),
        missing_config_reason.as_deref(),
    )
    .map_or_default(|records| ScenarioTitleIndex::from_records(&records));

    let mut adapters = Vec::new();
    let mut all_events: Vec<ArtifactEvent> = Vec::new();

    for entry in canon_ingest::artifact_registry::registry() {
        match entry.source_kind {
            ArtifactSourceKind::Path => {
                match canon_ingest::artifact_registry::resolve_and_parse(entry, &artifact_config) {
                    ArtifactDispatchOutcome::Parsed(parsed) => {
                        adapters.push(ArtifactAdapterSummary {
                            adapter_id: entry.adapter_id(),
                            source_kind: "path",
                            status: "read",
                            events_parsed: parsed.events.len(),
                            malformed: parsed.skipped,
                            unavailable_reason: None,
                        });
                        all_events.extend(parsed.events);
                    }
                    // Never reachable for a `Path`-kind entry today
                    // (`resolve_and_parse` only returns this for
                    // `Records`-kind entries) — handled anyway so a future
                    // registry change can never silently regress into the
                    // exact zero-events collapse this type exists to
                    // prevent.
                    ArtifactDispatchOutcome::UnsupportedSource { adapter_id, reason } => {
                        adapters.push(ArtifactAdapterSummary {
                            adapter_id,
                            source_kind: "path",
                            status: "unavailable",
                            events_parsed: 0,
                            malformed: 0,
                            unavailable_reason: Some(reason.to_string()),
                        });
                    }
                }
            }
            ArtifactSourceKind::Records => {
                if entry.native_verdict && !artifact_config.native_records {
                    // A native-verdict adapter (`review`/`divergence-native`,
                    // S15 P4) with the switch off is DISABLED, not
                    // unavailable — `"unavailable"` is reserved for a
                    // genuine read failure below.
                    adapters.push(ArtifactAdapterSummary {
                        adapter_id: entry.adapter_id(),
                        source_kind: "records",
                        status: "disabled",
                        events_parsed: 0,
                        malformed: 0,
                        unavailable_reason: None,
                    });
                    continue;
                }
                match read_records_for(
                    entry.adapter_id(),
                    store.as_ref(),
                    missing_config_reason.as_deref(),
                ) {
                    Ok(raws) => {
                        let parsed = entry.adapter.parse(&ArtifactSourceHandle::Records(raws));
                        adapters.push(ArtifactAdapterSummary {
                            adapter_id: entry.adapter_id(),
                            source_kind: "records",
                            status: "read",
                            events_parsed: parsed.events.len(),
                            malformed: parsed.skipped,
                            unavailable_reason: None,
                        });
                        all_events.extend(parsed.events);
                    }
                    Err(reason) => {
                        adapters.push(ArtifactAdapterSummary {
                            adapter_id: entry.adapter_id(),
                            source_kind: "records",
                            status: "unavailable",
                            events_parsed: 0,
                            malformed: 0,
                            unavailable_reason: Some(reason),
                        });
                    }
                }
            }
        }
    }

    let label = repo_label(&repo);
    // Built BEFORE the accumulation loop over the SAME `all_events`:
    // that loop's `else { continue }` is precisely where a prose-bearing
    // non-verdict event would otherwise be dropped unread (s39
    // `joined-evidence-grounding`, module doc).
    let antecedent_index = index_antecedents(&all_events);
    let mut derived: Vec<DerivedVerdict> = Vec::new();
    for event in &all_events {
        let Some(row) = derive_verdict_for_event(event) else {
            continue;
        };
        let area = event.area.clone().unwrap_or_else(|| "unscoped".to_string());
        let identity = event_identity(event);
        let hash = regime_hash(&identity);
        let verdict = attach_regime_key(
            row,
            event.join_key.clone(),
            &label,
            &area,
            &hash,
            event.trust_level.clone(),
        )?;
        derived.push(DerivedVerdict {
            regime_key: verdict.regime_key,
            row: verdict.row,
            at: event.at,
            join_key: event.join_key.as_str().to_string(),
            // s39: resolved HERE, the one place holding both the
            // once-read index and the event's own `detail` `project_id`.
            scenario_title: scenario_titles
                .title_for(&event.join_key, event_project_id(event))
                .map(str::to_string),
            kind_label: event.display_label(),
            evidence_line: event.evidence_line(),
            antecedents: antecedents_before(&antecedent_index, &identity, event.at),
        });
    }
    let verdicts_derived = derived.len();
    let by_regime = group_by_regime(derived);

    let learn_root = repo.join(&learn_config.root);
    let trajectory_store = ParquetTrajectoryStore::open(learn_root.join("trajectories"));
    let strategy_store = ParquetStrategyStore::open(learn_root.join("strategies"));
    let role_registry = RoleRegistry::from_config(&learn_config);
    // S7's per-role reward table (`dev`'s ported weighted composite plus
    // the five provisional roles); an unregistered role falls back to
    // `default_reward_fn` rather than erroring, so every trajectory
    // always has SOME reward function.
    let reward_registry = RewardRegistry::builtin();

    let mut trajectories_persisted = Vec::new();
    let mut trajectories_skipped_unregistered_role = 0usize;
    let mut trajectories_skipped_duplicate = 0usize;
    let mut trajectories_converged_deleted = 0usize;
    // `by_regime` is a `BTreeMap`, so this accumulates in regime show
    // order, and each regime's own contribution is already sorted by the
    // kept row's id (`plan_raw_convergence`) — the whole list is
    // data-ordered, and two passes over one unchanged store print
    // byte-identical lines.
    let mut convergence_conflicts: Vec<ConvergenceConflict> = Vec::new();
    let mut strategy_items_rebuilt = 0usize;
    let mut trajectories_marked = 0usize;
    let mut trajectories_left_pending = 0usize;
    for (regime_key, evidence) in by_regime {
        let verdict_count = evidence.rows.len();
        let existing = trajectory_store.query_by_regime_key(&regime_key)?;
        let plan = plan_trajectory(&existing, &regime_key, &evidence, run_id)?;
        // The trajectory and strategy stores are local files: refused before the first write, nothing changed.
        if !dry_run && !matches!(plan, PersistPlan::SkipDuplicate) {
            for target in [
                learn_root.join("trajectories"),
                learn_root.join("strategies"),
            ] {
                crate::write_mode::check_writable(&target).map_err(|cause| {
                    ArtifactIngestError::Unavailable(crate::write_mode::unwritable(&target, &cause))
                })?;
            }
        }
        let (trajectory, superseded) = match plan {
            PersistPlan::SkipDuplicate => {
                trajectories_skipped_duplicate += 1;
                continue;
            }
            PersistPlan::ConvergeDistilled if dry_run => {
                trajectories_skipped_duplicate += 1;
                continue;
            }
            PersistPlan::ConvergeDistilled => {
                // Nothing to write — the row this pass would have rewritten
                // already carries this exact text — but this driver's own
                // superseded copies are still in the namespace, so the pass
                // converges it anyway: the copies whose provenance the
                // canonical row also carries are deleted from the raw
                // tier, the rest are kept and reported, and the distilled
                // tier is re-derived from what supersession left. Without
                // this the stale sibling's strategy keeps being served for
                // as long as the corpus happens not to change, and its
                // bytes never go away at all.
                //
                // Deliberately NOT behind `store_trajectory`'s role-registry
                // gate, unlike the persist path below. That gate exists to
                // reject WRITING a trajectory for an unregistered role
                // ("fail loud at write time", `canon_learn::RoleRegistry`),
                // and this arm writes none. The deletion s42
                // (`close-the-open-loops`) added is not a write either: it
                // removes rows the store ALREADY accepted, which this arm
                // can only reach when ≥2 of them carry this driver's own
                // tag under this regime — so the namespace is demonstrably
                // one it wrote, and the role in question is the one those
                // rows were already stored under. Gating garbage collection
                // on a registry the rows predate would strand exactly the
                // upgraded namespaces this path exists for.
                trajectories_skipped_duplicate += 1;
                let converged =
                    rebuild_namespace_converged(&trajectory_store, &strategy_store, &regime_key)?;
                trajectories_converged_deleted += converged.rows_deleted;
                convergence_conflicts.extend(converged.conflicts);
                strategy_items_rebuilt += converged.items.len();
                continue;
            }
            PersistPlan::Fresh(trajectory) => (trajectory, false),
            PersistPlan::Supersede(trajectory) => (trajectory, true),
        };

        let stored = if dry_run {
            trajectory
                .role()
                .and_then(|role| role_registry.validate(&role))
        } else {
            store_trajectory(&role_registry, &trajectory_store, &trajectory)
        };
        match stored {
            Ok(()) => {
                trajectories_persisted.push(PersistedTrajectory {
                    regime_key: regime_key.as_str().to_string(),
                    verdict_count,
                    superseded,
                });
                // Resolve the covering verdict+reward from the SAME
                // `VerdictRow`(s) this trajectory was just built from,
                // then write it back — closing S7 design D2's two-phase
                // reward-write model at the one call site that has both
                // halves in hand. `compute_for_trajectory` is documented
                // as "the shape `mark_trajectory_verdict`'s caller
                // typically wants" (`reward.rs`); before this wiring
                // existed every artifact-derived trajectory stayed
                // `Pending` forever, so no promotion gate could ever see
                // a corroborating sample. The role is known-registered
                // here — `store_trajectory` above already rejected an
                // unregistered one — so the `?` is a genuine
                // store/parse failure, not a routine miss.
                match reward_registry.compute_for_trajectory(&trajectory)? {
                    // `Pending` is the unset default; marking it is
                    // rejected by design. Leave the trajectory pending
                    // for a later covering signal (the S7 webhook
                    // receiver's PR/CI path) and count it.
                    (VerdictOutcome::Pending, _) => trajectories_left_pending += 1,
                    _ if dry_run => trajectories_marked += 1,
                    (outcome, reward) => {
                        // Marked BEFORE the distilled-tier rebuild
                        // deliberately: `mark_verdict` is the ONLY path
                        // allowed to rewrite a stored trajectory, and a
                        // rebuild must leave those bytes untouched
                        // (asserted by `parquet_trajectory`'s own
                        // round-trip test).
                        mark_trajectory_verdict(
                            &trajectory_store,
                            &trajectory.id,
                            outcome,
                            reward,
                        )?;
                        trajectories_marked += 1;
                    }
                }
                if dry_run {
                    continue;
                }
                let converged =
                    rebuild_namespace_converged(&trajectory_store, &strategy_store, &regime_key)?;
                trajectories_converged_deleted += converged.rows_deleted;
                convergence_conflicts.extend(converged.conflicts);
                strategy_items_rebuilt += converged.items.len();
            }
            Err(LearnError::UnregisteredRole(_)) => {
                trajectories_skipped_unregistered_role += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }

    Ok(ArtifactIngestOutcome {
        dry_run,
        adapters,
        verdicts_derived,
        trajectories_persisted,
        trajectories_skipped_unregistered_role,
        trajectories_skipped_duplicate,
        trajectories_converged_deleted,
        convergence_conflicts,
        strategy_items_rebuilt,
        trajectories_marked,
        trajectories_left_pending,
    })
}

/// One `canon ingest-records` pass ([`run_pass`]); a pass that persisted,
/// converged and marked nothing found the records already ingested and is
/// marked unchanged ([`crate::json_out::mark_unchanged`]).
pub fn run(
    repo: &Path,
    run_id: Option<&RunId>,
    dry_run: bool,
) -> Result<ArtifactIngestOutcome, ArtifactIngestError> {
    let outcome = run_pass(repo, run_id, dry_run)?;
    if outcome.trajectories_persisted.is_empty()
        && outcome.trajectories_converged_deleted == 0
        && outcome.trajectories_marked == 0
    {
        crate::json_out::mark_unchanged();
    }
    Ok(outcome)
}

/// canon artifact-ingest's shared-contract selftest entry point (Wave-3
/// `canon selftest` aggregator, per-crate registration — unblocks S4
/// 7.4). Wraps this driver's pure write-identity invariants —
/// `regime_hash` (12-hex, deterministic, sensitive to the whole
/// `event_identity` including its project half) and
/// `trajectory_content_digest` (deterministic, regime show-sensitive,
/// verdict-content-and-order-sensitive, and rendered-text-sensitive) —
/// as in-memory checks over synthetic keys/verdicts. No filesystem or
/// network read, side-effect-free against the real repo.
///
/// `Ok(n)` = checks passed; `Err(_)` = one line per failure, never panics.
pub fn selftest() -> Result<usize, Vec<String>> {
    use canon_ingest::verdict::{Becomes, Polarity};
    use canon_model::ids::{RoleId, ScenarioId};

    let mut passed = 0;
    let mut failures = Vec::new();

    let scen_a = ArtifactJoinKey::Scenario(
        ScenarioId::parse("world.firstbuy-hotdeal.26").expect("valid scenario id"),
    );
    let scen_b = ArtifactJoinKey::Scenario(
        ScenarioId::parse("world.firstbuy-hotdeal.27").expect("valid scenario id"),
    );
    let ident = |key: &ArtifactJoinKey, project: Option<&str>| {
        regime_hash(&join_key_identity(key, project))
    };
    let h = ident(&scen_a, Some("world"));
    if h.len() == 12
        && h == ident(&scen_a, Some("world"))
        && h != ident(&scen_b, Some("world"))
        // Two projects defining one scenario id are two regimes, and a
        // project-less event is a third — never silently either.
        && h != ident(&scen_a, Some("acme"))
        && h != ident(&scen_a, None)
    {
        passed += 1;
    } else {
        failures.push(
            "regime-hash: not a deterministic 12-hex digest sensitive to the full event identity"
                .to_string(),
        );
    }

    let key = RegimeKey::parse(canon_model::ids::regime_key(
        "dev",
        "acme-repo",
        "world",
        "abc123",
    ))
    .expect("valid regime key");
    let key2 = RegimeKey::parse(canon_model::ids::regime_key(
        "dev",
        "acme-repo",
        "world",
        "def456",
    ))
    .expect("valid regime key");
    let vr = |role: &str, p: Polarity, b: Becomes| VerdictRow {
        role: RoleId::parse(role).expect("valid role"),
        polarity: p,
        becomes: b,
    };
    let guardrail = || vec![vr("dev", Polarity::Failure, Becomes::GuardrailCandidate)];
    let strategy = || vec![vr("dev", Polarity::Success, Becomes::StrategyCandidate)];

    let guard = guardrail();
    let strat = strategy();
    let mut both = guardrail();
    both.extend(strategy());
    let mut reversed = strategy();
    reversed.extend(guardrail());

    if trajectory_content_digest(&key, &guard, "t", "c")
        == trajectory_content_digest(&key, &guard, "t", "c")
        && trajectory_content_digest(&key, &guard, "t", "c")
            != trajectory_content_digest(&key2, &guard, "t", "c")
    {
        passed += 1;
    } else {
        failures.push(
            "trajectory-digest-determinism: not deterministic or not regime show-sensitive"
                .to_string(),
        );
    }

    let content_differs = trajectory_content_digest(&key, &guard, "t", "c")
        != trajectory_content_digest(&key, &strat, "t", "c");
    let order_differs = trajectory_content_digest(&key, &both, "t", "c")
        != trajectory_content_digest(&key, &reversed, "t", "c");
    // The upgrade half (ReviewCore): a rebuild that changes ONLY the
    // rendered text must mint a different identity, or the stale row is
    // skipped as a duplicate and re-distilled forever.
    let text_differs = trajectory_content_digest(&key, &guard, "t", "c")
        != trajectory_content_digest(&key, &guard, "t", "c2")
        && trajectory_content_digest(&key, &guard, "t", "c")
            != trajectory_content_digest(&key, &guard, "t2", "c");
    // …while the derivation key stays blind to it, which is what lets
    // the rebuild find the row it replaces.
    let derivation_stable = trajectory_derivation_key(&key, &guard)
        == trajectory_derivation_key(&key, &guard)
        && trajectory_derivation_key(&key, &guard) != trajectory_derivation_key(&key, &strat);
    if content_differs && order_differs && text_differs && derivation_stable {
        passed += 1;
    } else {
        failures.push("trajectory-digest-sensitivity: not sensitive to verdict content, order, or rendered text".to_string());
    }

    if failures.is_empty() {
        Ok(passed)
    } else {
        Err(failures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_ingest::regime_evidence::AntecedentIndex;
    use canon_ingest::artifact_adapter::ArtifactEventKind as Kind;
    use chrono::DateTime;
    use chrono::Utc;

    pub(crate) fn verdict_row(
        role: &str,
        polarity: canon_ingest::verdict::Polarity,
        becomes: canon_ingest::verdict::Becomes,
    ) -> VerdictRow {
        VerdictRow {
            role: canon_model::ids::RoleId::parse(role).unwrap(),
            polarity,
            becomes,
        }
    }

    pub(crate) fn regime(area: &str, hash: &str) -> RegimeKey {
        RegimeKey::parse(canon_model::ids::regime_key("dev", "acme-repo", area, hash)).unwrap()
    }

    pub(crate) fn finding(text: &str) -> serde_json::Value {
        serde_json::json!({"detail": text})
    }

    /// The two real `SHIP-BLOCKER` findings canon's own divergence
    /// corpus carries on `platformer.session.04`, and the resolution
    /// record that closed them — the exact shape s39
    /// (`joined-evidence-grounding`) exists to distill as ONE strategy.
    pub(crate) const APP_FINDING: &str = "SHIP-BLOCKER examples/platformer/src/App.tsx:45-46 calls sim.setPaused() inside a React updater";

    pub(crate) const RESOLUTION: &str = "Fixed and independently re-verified+attested at 505a668e";

    /// One `ArtifactEvent` shaped the way the `divergence-native`
    /// adapter emits them. `status` drives BOTH the display label and
    /// whether a verdict is derived at all (`open` derives none), which
    /// is the exact split the antecedent join keys off; `prose: None`
    /// produces the label-only event that must never be absorbed.
    pub(crate) fn native_divergence(
        join_key: &str,
        status: &str,
        prose: Option<&str>,
        at: &str,
    ) -> ArtifactEvent {
        let mut detail = serde_json::json!({"native_kind": "divergence", "status": status});
        if let Some(text) = prose {
            detail["detail"] = serde_json::json!(text);
        }
        ArtifactEvent {
            adapter_id: "divergence-native",
            join_key: ArtifactJoinKey::Scenario(
                canon_model::ids::ScenarioId::parse(join_key.to_string()).unwrap(),
            ),
            kind: Kind::NonVerdict,
            authoring_role: Some(canon_model::ids::RoleId::parse("dev").unwrap()),
            area: Some("platformer".to_string()),
            trust_level: None,
            at: at.parse().unwrap(),
            detail,
        }
    }

    /// [`run`]'s own per-event accumulation step minus the live store —
    /// the same `join_key`/`display_label`/`evidence_line`/antecedent
    /// wiring, so these tests exercise the shipped join rather than
    /// hand-written strings.
    pub(crate) fn derived_from(
        index: &AntecedentIndex,
        regime: &RegimeKey,
        event: &ArtifactEvent,
    ) -> DerivedVerdict {
        DerivedVerdict {
            regime_key: regime.clone(),
            row: verdict_row(
                "dev",
                canon_ingest::verdict::Polarity::Success,
                canon_ingest::verdict::Becomes::StrategyCandidate,
            ),
            at: event.at,
            join_key: event.join_key.as_str().to_string(),
            scenario_title: None,
            kind_label: event.display_label(),
            evidence_line: event.evidence_line(),
            antecedents: antecedents_before(index, &event_identity(event), event.at),
        }
    }

    pub(crate) fn scenario_key(id: &str) -> ArtifactJoinKey {
        ArtifactJoinKey::Scenario(canon_model::ids::ScenarioId::parse(id.to_string()).unwrap())
    }

    /// `--run` is admitted against this repo's own dispatch manifests, at
    /// the same path `canon runs end` resolves a close through. A
    /// well-formed ULID naming no dispatch is a LOUD failure: stamping it
    /// would produce an attribution `mart_flywheel_funnel` drops on the
    /// join, which reads exactly like no attribution at all.
    #[test]
    fn an_unknown_run_is_rejected_and_an_absent_flag_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let unknown = RunId::new();

        let err = resolve_dispatched_run(dir.path(), Some(&unknown))
            .expect_err("no manifest exists for this run");
        let ArtifactIngestError::UnknownRun { run_id, path } = &err else {
            panic!("expected UnknownRun, got {err:?}")
        };
        assert_eq!(
            run_id,
            &unknown.to_string(),
            "the error names the run the operator typed"
        );
        assert!(
            path.ends_with(&format!("{unknown}.json")),
            "and the exact path consulted: {path}"
        );

        resolve_dispatched_run(dir.path(), None)
            .expect("no --run at all is the ordinary, always-admissible case");

        // A manifest that really is this run's dispatch record admits it.
        // A bare `"{}"` used to be enough — the bar was `metadata`, so
        // any entry at that path passed — which is the hole
        // `a_run_manifest_is_admitted_only_after_it_deserializes_as_that_exact_dispatched_run`
        // covers.
        let dispatch_dir = dir.path().join(crate::dispatch::DISPATCH_DIR);
        std::fs::create_dir_all(&dispatch_dir).unwrap();
        std::fs::write(
            dispatch_dir.join(format!("{unknown}.json")),
            run_manifest(unknown, RunStatus::Running),
        )
        .unwrap();
        resolve_dispatched_run(dir.path(), Some(&unknown)).expect("a dispatched run is admissible");
    }

    // ── s42 re-review: provenance-preserving convergence, a retriable
    //    rebuild order, and a typed `--run` admission ──

    /// A `Run` manifest of exactly the shape `canon runs create`
    /// writes — serialized through the real `canon_model::records::Run`,
    /// so a test cannot accidentally assert against a JSON shape the
    /// record type does not produce.
    fn run_manifest(run_id: RunId, status: RunStatus) -> String {
        let at: DateTime<Utc> = "2026-07-14T21:38:36Z"
            .parse()
            .expect("a fixed RFC3339 instant");
        let actor = canon_model::envelope::Actor::new(
            "canon".to_string(),
            canon_model::ids::RoleId::parse("dev").unwrap(),
        );
        let run = canon_model::records::Run::new(
            canon_model::envelope::Envelope::current(RecordKind::Run, at, actor),
            run_id,
            None,
            None,
            status,
            at,
            None,
        );
        serde_json::to_string_pretty(&run).expect("a Run is always serializable")
    }

    #[test]
    fn a_run_manifest_is_admitted_only_after_it_deserializes_as_that_exact_dispatched_run() {
        // SHOULD-FIX regression (s42 re-review, `ReviewAttribution`
        // finding 1). The bar was `std::fs::metadata`, which succeeds for
        // a DIRECTORY, for truncated or foreign JSON, and for a valid
        // `Run` filed under somebody else's id — and the unchecked id was
        // then stamped onto every trajectory the pass wrote. A false
        // attribution is worse than none.
        let dir = tempfile::tempdir().unwrap();
        let dispatch_dir = dir.path().join(crate::dispatch::DISPATCH_DIR);
        std::fs::create_dir_all(&dispatch_dir).unwrap();

        let as_dir = RunId::new();
        std::fs::create_dir(dispatch_dir.join(format!("{as_dir}.json"))).unwrap();
        let err = resolve_dispatched_run(dir.path(), Some(&as_dir))
            .expect_err("a directory is not a dispatch manifest");
        assert!(
            matches!(err, ArtifactIngestError::UnreadableRunManifest { .. }),
            "expected UnreadableRunManifest, got {err:?}"
        );

        // The exact bytes the pre-hardening admission accepted verbatim.
        let malformed = RunId::new();
        std::fs::write(dispatch_dir.join(format!("{malformed}.json")), "{}").unwrap();
        let err = resolve_dispatched_run(dir.path(), Some(&malformed))
            .expect_err("an empty JSON object is not a Run");
        let ArtifactIngestError::UnreadableRunManifest { run_id, path, .. } = &err else {
            panic!("expected UnreadableRunManifest, got {err:?}")
        };
        assert_eq!(
            run_id,
            &malformed.to_string(),
            "the error names the run the operator typed"
        );
        assert!(
            path.ends_with(&format!("{malformed}.json")),
            "and the exact path consulted: {path}"
        );

        let filed_under = RunId::new();
        let impostor = RunId::new();
        std::fs::write(
            dispatch_dir.join(format!("{filed_under}.json")),
            run_manifest(impostor, RunStatus::Running),
        )
        .unwrap();
        let err = resolve_dispatched_run(dir.path(), Some(&filed_under))
            .expect_err("a misfiled manifest must not be admitted");
        let ArtifactIngestError::MisfiledRunManifest { found, .. } = &err else {
            panic!("expected MisfiledRunManifest, got {err:?}")
        };
        assert_eq!(
            found,
            &impostor.to_string(),
            "the error names the run the manifest actually records, not the one asked for"
        );

        let never_ran = RunId::new();
        std::fs::write(
            dispatch_dir.join(format!("{never_ran}.json")),
            run_manifest(never_ran, RunStatus::Pending),
        )
        .unwrap();
        let err = resolve_dispatched_run(dir.path(), Some(&never_ran))
            .expect_err("a pending run never executed");
        assert!(
            matches!(err, ArtifactIngestError::RunNeverDispatched { .. }),
            "expected RunNeverDispatched, got {err:?}"
        );

        // The two states that ARE admissible: the run this pass is
        // executing inside, and one a wrapper closed before its final
        // ingest. `runs end`'s stricter `(Running, ended_at: None)`
        // predicate is deliberately NOT this driver's bar — `end`
        // mutates the run, this only reads an attribution target.
        for status in [RunStatus::Running, RunStatus::Succeeded] {
            let admissible = RunId::new();
            std::fs::write(
                dispatch_dir.join(format!("{admissible}.json")),
                run_manifest(admissible, status),
            )
            .unwrap();
            resolve_dispatched_run(dir.path(), Some(&admissible))
                .expect("a dispatched run is admissible");
        }
    }
}
