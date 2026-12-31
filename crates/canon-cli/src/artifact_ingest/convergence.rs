//! Writing one regime's trajectory, and converging this driver's own older copies of it.

use super::identity::{ARTIFACT_INGEST_TAG, trajectory_content_digest, trajectory_derivation_key};
use super::outcome::ConvergenceConflict;
use super::regime_evidence::RegimeEvidence;
use canon_learn::{
    LearnError, StrategyItem, StrategyStore, Trajectory, TrajectoryId, TrajectoryStore,
    TrajectoryVerdict, distill_namespace,
};
use canon_model::ids::{RegimeKey, RunId};

/// What [`run`](super::run) does with one freshly-derived regime group — resolved
/// BEFORE any store write by [`plan_trajectory`], so the decision is
/// unit-testable against a plain slice of already-stored trajectories.
pub(crate) enum PersistPlan {
    /// The row this pass would write to already carries the identical
    /// FULL identity ([`trajectory_content_digest`]), and this driver has
    /// no superseded duplicate left in the namespace: the module doc's
    /// write-time idempotence, an unchanged corpus writing nothing at all
    /// — no raw write, no distilled-tier re-derivation.
    SkipDuplicate,
    /// Same: nothing to WRITE, the canonical row is already current. But
    /// this driver's own superseded rows ([`superseded_driver_ids`]) still
    /// sit in the namespace, so the pass must still converge it
    /// ([`rebuild_namespace_converged`]) — otherwise a stale sibling's
    /// `StrategyItem` keeps being served beside the fresh one until the
    /// corpus happens to change (s41 (`review-hardening`), re-review
    /// finding 1). Counted as a skipped duplicate exactly like
    /// [`PersistPlan::SkipDuplicate`], never as a persist: no `Trajectory`
    /// row is written.
    ///
    /// Since s42 (`close-the-open-loops`) this arm is normally ONE-SHOT
    /// per namespace rather than a standing state. Convergence now
    /// DELETES the superseded rows ([`rebuild_namespace_converged`])
    /// instead of stepping around them, so the next pass over an
    /// unchanged corpus finds [`superseded_driver_ids`] empty and takes
    /// [`PersistPlan::SkipDuplicate`] — writing nothing and deleting
    /// nothing.
    ///
    /// With ONE deliberate exception: a superseded row whose
    /// independently-written provenance the canonical row does not carry
    /// is KEPT ([`RowProvenance`], module doc), so
    /// [`superseded_driver_ids`] stays non-empty and this arm stands
    /// until an operator resolves the disagreement. That is the intended
    /// reading — the condition really has not been converged — and it
    /// costs nothing: the rebuild it drives is a fixpoint that rewrites
    /// byte-identical strategy rows, and the pass re-reports the conflict
    /// ([`ArtifactIngestOutcome::convergence_conflicts`](super::outcome::ArtifactIngestOutcome::convergence_conflicts)) instead of
    /// quietly forgetting it.
    ConvergeDistilled,
    /// A first derivation of this logical verdict set — a new row
    /// beside whatever the namespace already holds.
    Fresh(Trajectory),
    /// A RE-derivation of a logical verdict set this driver already
    /// wrote, whose text has changed — the SAME row, rewritten.
    Supersede(Trajectory),
}

/// The row this driver treats as CANONICAL for one logical verdict set
/// under one regime: the smallest [`canon_learn::TrajectoryId`] among the
/// rows in `existing` that
///
/// 1. sit under the SAME `regime_key` — `existing` is exactly that
///    namespace's rows, from
///    [`canon_learn::TrajectoryStore::query_by_regime_key`];
/// 2. carry the [`ARTIFACT_INGEST_TAG`]: this driver overwrites only its
///    OWN derivations, never a fixture, a webhook write, or a future
///    writer's row, however closely the verdicts match; and
/// 3. share `derivation` ([`trajectory_derivation_key`]) — the same
///    logical verdict set, i.e. an answer to the same question.
///
/// `None` when this driver has never written this verdict set into the
/// namespace: nothing of its own to replace, so the plan mints a row.
///
/// Rung 3's tie-break — smallest id — keys on the ID rather than
/// `recorded_at` because the id is IMMUTABLE across rewrites while
/// `recorded_at` is overwritten with each pass's `latest_at`: a timestamp
/// rule could hand the slot to a DIFFERENT row next pass and oscillate
/// between two, each keeping stale text forever, whereas picking the
/// smallest id is a fixed point by construction. No tie is possible — a
/// `TrajectoryId` identifies the row.
///
/// A pure function of the STORED rows, never of the pass's freshly
/// rendered text. That is what lets the write side ([`plan_trajectory`])
/// and the distill side ([`rebuild_namespace_converged`]) agree on which
/// row is canonical without passing any state between them — and what
/// makes the choice recomputable by any later reader of the namespace.
fn canonical_driver_row(existing: &[Trajectory], derivation: &str) -> Option<TrajectoryId> {
    existing
        .iter()
        .filter(|stored| stored.tags.iter().any(|tag| tag == ARTIFACT_INGEST_TAG))
        .filter(|stored| {
            trajectory_derivation_key(&stored.regime_key, &stored.verdicts) == derivation
        })
        .map(|stored| stored.id)
        .min()
}

/// Every row in `existing` the canonical rule SUPERSEDES: a row this
/// driver wrote that is not the canonical member of its own logical
/// verdict set. Expressed as the exact negation of
/// [`canonical_driver_row`] rather than by restating the smallest-id rule,
/// so the row the plan writes to and the rows the distiller is denied can
/// never drift apart.
///
/// Empty for every namespace a post-s38 canon produced on its own — this
/// driver writes ONE row per `(regime_key, derivation key)` and supersedes
/// it in place — so the ordinary path pays one `is_empty` check. It is
/// non-empty for an UPGRADED store: a pre-s38 pass compared a digest that
/// ignored rendered text, so a renderer change appended a second row for
/// one verdict set instead of replacing the first (s41
/// (`review-hardening`), re-review finding 1 — the earlier slice assumed
/// that set was always a singleton, which no such store honours).
///
/// s42 (`close-the-open-loops`): these ids are the CANDIDATES for
/// deletion from the raw tier ([`plan_raw_convergence`]), not merely rows
/// kept out of the distiller's input. The set this function names is
/// unchanged — rows carrying [`ARTIFACT_INGEST_TAG`] that lost the
/// smallest-id tie-break inside their own derivation group — and it is
/// still exactly the set the distiller is denied. What deletion needs on
/// top of it is [`RowProvenance`]'s bar: sharing a derivation key proves
/// the rows answer the same question, never that they carry the same
/// independently-written verdict or attribution.
///
/// Quadratic in a namespace's row count, over a handful of rows per
/// regime and only inside a persist step that already does file I/O per
/// row — cheaper than the `BTreeMap` that would avoid it, and it keeps
/// ONE statement of the rule.
fn superseded_driver_ids(existing: &[Trajectory]) -> Vec<TrajectoryId> {
    existing
        .iter()
        .filter(|stored| stored.tags.iter().any(|tag| tag == ARTIFACT_INGEST_TAG))
        .filter(|stored| {
            canonical_driver_row(
                existing,
                &trajectory_derivation_key(&stored.regime_key, &stored.verdicts),
            ) != Some(stored.id)
        })
        .map(|stored| stored.id)
        .collect()
}

/// The two independently-written fields a stored
/// [`canon_learn::Trajectory`] carries that this driver's DERIVATION does
/// not determine — written after it, by someone else, and therefore free
/// to differ between two rows [`trajectory_derivation_key`] calls equal.
///
/// - `verdict_record`: S7's rolled-up outcome+reward. Every freshly
///   constructed row starts `TrajectoryVerdict::pending()`; a covering
///   value arrives later through
///   [`canon_learn::mark_trajectory_verdict`] — [`run`](super::run)'s own persist
///   loop, or the S7 webhook receiver, aimed at ONE id.
/// - `run_id`: the dispatched run a `--run` pass was executing inside,
///   stamped by [`plan_trajectory`] onto the row that pass writes and
///   onto no other. Two passes under two runs therefore attribute two
///   different rows.
///
/// A named pair rather than two comparisons at the call site, and
/// [`RowProvenance::of`] destructures `Trajectory` EXHAUSTIVELY, so a
/// field added to that type later fails to compile here until someone
/// answers "is this independently written, and must the delete bar see
/// it?". The bar it feeds is irreversible, and silently defaulting that
/// question to "no" is exactly how this defect class was introduced.
#[derive(Debug, Clone, PartialEq)]
struct RowProvenance {
    verdict_record: TrajectoryVerdict,
    run_id: Option<RunId>,
}

impl RowProvenance {
    fn of(row: &Trajectory) -> Self {
        // Exhaustive on purpose (see this type's doc) — never a
        // two-field pick that a new `Trajectory` field slips past.
        let Trajectory {
            verdict_record,
            run_id,
            ..
        } = row;
        Self {
            verdict_record: *verdict_record,
            run_id: *run_id,
        }
    }

    /// Every claim `self` makes that `canonical` does not also make —
    /// empty exactly when deleting the row `self` describes destroys
    /// nothing the canonical row still carries.
    ///
    /// A field is NOT a claim when it holds its unset value: the exact
    /// `TrajectoryVerdict::pending()` default (`Pending` at reward 0.5,
    /// which is what a row nobody ever marked reads back as — see
    /// `ParquetTrajectoryStore`'s `None`-outcome decode), or no `run_id`
    /// at all. Otherwise it must equal the canonical row's value
    /// EXACTLY, reward included: `CrnPromotionGate` folds
    /// `verdict_record.reward` as its sample value, so two rows agreeing
    /// on `Success` at different rewards are two different pieces of
    /// promotion evidence.
    ///
    /// The comparison is deliberately asymmetric. A canonical row that
    /// carries MORE than the loser is fine — the loser then claims
    /// nothing the store loses — while a loser carrying more is the
    /// conflict. That asymmetry is the whole safety property:
    /// `claims_beyond` is empty only when the canonical row subsumes the
    /// row about to be deleted.
    ///
    /// Rendered as lines rather than a bool so the report names WHICH
    /// fact disagrees and what each row holds, in this fixed field order
    /// — the output is operator-facing bytes, so its order is the
    /// source's, never a map's iteration.
    fn claims_beyond(&self, canonical: &Self) -> Vec<String> {
        let mut claims = Vec::new();
        if self.verdict_record != TrajectoryVerdict::pending()
            && self.verdict_record != canonical.verdict_record
        {
            claims.push(format!(
                "verdict_record `{}` at reward {:.3}, where the canonical row records `{}` at reward {:.3}",
                self.verdict_record.outcome, self.verdict_record.reward, canonical.verdict_record.outcome, canonical.verdict_record.reward
            ));
        }
        match (self.run_id, canonical.run_id) {
            (Some(mine), Some(theirs)) if mine != theirs => {
                claims.push(format!(
                    "run_id `{mine}`, where the canonical row records `{theirs}`"
                ));
            }
            (Some(mine), None) => claims.push(format!(
                "run_id `{mine}`, where the canonical row records no run"
            )),
            // Agreeing ids, or no attribution of my own to lose.
            (Some(_), Some(_)) | (None, _) => {}
        }
        claims
    }
}

/// Decides — without writing anything — what the raw tier's convergence
/// for one regime should do: which rows the distiller may see, which
/// superseded copies may be deleted, and which must be kept and reported.
///
/// s42 (`close-the-open-loops`) task 2.2, hardened by its own re-review
/// (`ReviewRuns` finding 1). s41 computed [`superseded_driver_ids`] and
/// only filtered it out of the distiller's input, because
/// `canon_learn::TrajectoryStore` held no deletion primitive; now that
/// `delete_by_id` exists the raw layer can converge too — but supersession
/// alone does not authorize a delete. The module doc's "The derivation key
/// is NOT enough to authorize that delete" states why; [`RowProvenance`]
/// states the bar; this function applies it.
///
/// PURE with respect to the store: the only call it makes is the read.
/// Separating the decision from the writes is what lets
/// [`rebuild_namespace_converged`] order those writes safely — a planner
/// that deleted as it went could not be run before the strategy rebuild.
///
/// Every s41 invariant survives, because the superseded SET is unchanged
/// and the new bar only ever shrinks what is deleted:
///
/// 1. a row this driver did not write is NEVER deleted and NEVER
///    withheld — an untagged row, or one whose
///    [`trajectory_derivation_key`] differs, is not in the set at all
///    ([`canonical_driver_row`] rungs 2 and 3);
/// 2. the canonical id is stable across passes — deletion only ever
///    removes NON-minimal ids from a derivation group, so the group's
///    minimum, which is exactly what [`canonical_driver_row`] returns, is
///    the same id before and after, and a KEPT conflict cannot move it
///    either (it too is non-minimal); and
/// 3. a converged namespace deletes nothing — one pass empties the
///    deletable set, and the pass after it takes
///    [`PersistPlan::SkipDuplicate`] unless a conflict was kept, in which
///    case [`PersistPlan::ConvergeDistilled`] stands and this function
///    re-reports the same conflict over a byte-identical rebuild.
///
/// Both output lists are sorted by [`canon_learn::TrajectoryId`], which
/// identifies a row and so is a TOTAL order over a namespace.
/// `query_by_regime_key` reads a directory, whose order is the
/// filesystem's: unsorted, the reported conflict lines would differ
/// between two passes over identical bytes, and a partially-failed delete
/// would leave a different survivor set each attempt.
fn plan_raw_convergence(
    trajectory_store: &dyn TrajectoryStore,
    regime_key: &RegimeKey,
) -> Result<RawConvergence, LearnError> {
    let mut rows = trajectory_store.query_by_regime_key(regime_key)?;
    let superseded = superseded_driver_ids(&rows);
    let mut deletable = Vec::new();
    let mut conflicts = Vec::new();
    for losing in rows.iter().filter(|row| superseded.contains(&row.id)) {
        let derivation = trajectory_derivation_key(&losing.regime_key, &losing.verdicts);
        // Unreachable by construction: `superseded_driver_ids` selected
        // this row precisely BECAUSE `canonical_driver_row` over this same
        // slice returned a different id for this same derivation, so both
        // lookups resolve. Written as a skip rather than an `expect`
        // because `rows` is store-supplied data, and the safe reading of
        // "I cannot find this row's canonical partner" is to leave the row
        // alone — it stays withheld from the distiller either way.
        let Some(canonical) = canonical_driver_row(&rows, &derivation)
            .and_then(|id| rows.iter().find(|row| row.id == id))
        else {
            continue;
        };
        let claims = RowProvenance::of(losing).claims_beyond(&RowProvenance::of(canonical));
        if claims.is_empty() {
            deletable.push(losing.id);
        } else {
            conflicts.push(ConvergenceConflict {
                regime_key: regime_key.as_str().to_string(),
                canonical_id: canonical.id.to_string(),
                retained_id: losing.id.to_string(),
                claims,
            });
        }
    }
    deletable.sort_unstable();
    conflicts.sort_by(|left, right| left.retained_id.cmp(&right.retained_id));
    rows.retain(|row| !superseded.contains(&row.id));
    Ok(RawConvergence {
        retained: rows,
        deletable,
        conflicts,
    })
}

/// What [`plan_raw_convergence`] decided, as a named triple rather than a
/// positional tuple: the three lists mean entirely different things to
/// the caller — one is distiller input, one is a delete list, one is an
/// operator report — and a bare tuple would let a caller distill the
/// wrong one.
struct RawConvergence {
    /// The regime's rows the distiller may see: every row that is NOT
    /// superseded, in `query_by_regime_key` order. Superseded rows are
    /// excluded whether or not they were deletable — s41's rule, unchanged
    /// by s42: a kept conflict is kept, not served.
    retained: Vec<Trajectory>,
    /// The superseded ids whose provenance the canonical row subsumes, so
    /// deleting them destroys nothing the store still holds
    /// ([`RowProvenance::claims_beyond`] empty). Sorted by id. Empty for
    /// every namespace a post-s38 canon produced on its own.
    deletable: Vec<TrajectoryId>,
    /// The superseded rows the bar REFUSED to delete, one report each,
    /// sorted by the kept row's id.
    conflicts: Vec<ConvergenceConflict>,
}

/// The same, one tier up: what a full [`rebuild_namespace_converged`]
/// pass left in each tier.
#[cfg_attr(test, derive(Debug))]
pub(crate) struct NamespaceConvergence {
    /// The freshly distilled items now in the strategy tier.
    pub(crate) items: Vec<StrategyItem>,
    /// How many raw rows the pass actually deleted
    /// ([`RawConvergence::deletable`]'s length, reached only after the
    /// strategy rebuild committed) — the raw tier's own convergence is
    /// not a distilled-tier concern, but this is the boundary `run`
    /// reports from.
    pub(crate) rows_deleted: usize,
    /// [`RawConvergence::conflicts`], passed straight through to
    /// [`ArtifactIngestOutcome::convergence_conflicts`](super::outcome::ArtifactIngestOutcome::convergence_conflicts).
    pub(crate) conflicts: Vec<ConvergenceConflict>,
}

/// `canon_learn::rebuild_namespace` over the CONVERGED row set
/// ([`plan_raw_convergence`]), so one logical verdict set distills into
/// one strategy set instead of one per stored copy — and then, and only
/// then, removes the raw copies that convergence made redundant.
///
/// Why the convergence lives here rather than in `canon-learn`: it is
/// stated in [`ARTIFACT_INGEST_TAG`] and [`trajectory_derivation_key`],
/// which are THIS driver's semantics. `canon-learn` cannot name the rows
/// one of its callers superseded without importing them, so its own
/// `rebuild_namespace` necessarily distills every row it is given; this
/// function is that same delete-rebuild with the caller's own convergence
/// applied first — to its own input, and then to the raw tier.
///
/// # The order of the three writes is the retry contract
/// Plan, then rebuild the strategy namespace, then delete the raw
/// duplicates. s42 shipped that last step FIRST and made the operation
/// non-retriable (`ReviewRuns` finding 2): the raw duplicate is the ONLY
/// condition that selects [`PersistPlan::ConvergeDistilled`], so deleting
/// it before the rebuild committed meant a failed
/// `delete_for_regime_key` or `append` returned with the trigger already
/// gone — an unchanged retry then took [`PersistPlan::SkipDuplicate`] and
/// left the strategy namespace empty or half-rebuilt forever, with
/// nothing in the store to say so.
///
/// In this order every failure point leaves a store an unchanged retry
/// still converges:
///
/// - the read or the plan fails: nothing was written at all;
/// - `delete_for_regime_key` or any `append` fails: the raw duplicates
///   are all still there, so the next pass plans the identical
///   convergence and rebuilds from scratch (the rebuild is a
///   delete-then-append over the whole namespace, so a half-written
///   strategy tier is fully replaced, not appended to);
/// - a `delete_by_id` fails partway: the strategy tier is already correct
///   and the remaining duplicates keep selecting `ConvergeDistilled`, so
///   the retry re-runs a byte-identical rebuild and deletes the rest.
///
/// Both halves are fixpoints, which is what makes those retries free:
/// `delete_for_regime_key` then re-append, with
/// `canon_learn::distill_namespace` deriving every field including the
/// `canon_learn::StrategyId`, rewrites byte-identical `<id>.parquet`
/// rows; and the raw half converges one step later — the first call
/// deletes the deletable superseded rows, every call after it finds
/// nothing left to delete (a kept conflict is re-reported, never
/// re-deleted).
///
/// The `?` on each delete is a genuine failure, never a routine miss:
/// every id came out of `query_by_regime_key` for THIS `regime_key` in
/// this same call, so `delete_by_id`'s loud
/// `canon_learn::LearnError::UnknownTrajectoryRow` can only mean the store
/// changed underneath the pass.
///
/// A `StrategyRef` some `Run` recorded against an item that leaves the
/// distilled tier stops resolving — the same, already-documented
/// consequence any re-derivation from changed evidence has
/// (`canon-report`'s `mart_flywheel_funnel` notes it), and the price of
/// not serving stale guidance.
pub(crate) fn rebuild_namespace_converged(
    trajectory_store: &dyn TrajectoryStore,
    strategy_store: &dyn StrategyStore,
    regime_key: &RegimeKey,
) -> Result<NamespaceConvergence, LearnError> {
    let raw = plan_raw_convergence(trajectory_store, regime_key)?;

    strategy_store.delete_for_regime_key(regime_key)?;
    let items = distill_namespace(regime_key, &raw.retained);
    for item in &items {
        strategy_store.append(item)?;
    }

    // Last, and only now. Until this loop runs, the duplicates are what
    // makes an unchanged retry converge again; after it, the strategy
    // namespace they were needed for is already committed.
    for id in &raw.deletable {
        trajectory_store.delete_by_id(regime_key, id)?;
    }
    Ok(NamespaceConvergence {
        items,
        rows_deleted: raw.deletable.len(),
        conflicts: raw.conflicts,
    })
}

/// Renders one regime group's text and decides how it lands in the
/// store (ReviewCore).
///
/// The rendering happens HERE, before the duplicate check, which is
/// the half of the upgrade fix that is easy to lose: the pre-s38 code
/// compared digests first and returned early, so the text it was about
/// to write never entered the comparison at all.
///
/// # The supersession rule
/// A candidate supersedes the CANONICAL row for its logical verdict set
/// ([`canonical_driver_row`] states the three rungs and why the tie-break
/// is the smallest id), and the duplicate skip is scoped to that same row:
/// a pass writes nothing only when the row it WOULD have rewritten already
/// carries the freshly rendered identity.
///
/// Scoping it that way is the whole of s41's re-review fix. Asking
/// whether ANY stored row carried the identity let a sibling that already
/// held the current text answer for a canonical row that did not — so the
/// stale canonical row was never rewritten, and (since the skip returns
/// before any rebuild) the distilled tier kept both. When this driver has
/// no row of its own for the verdict set, the question stays "any row",
/// deliberately: a row it may NOT replace (a fixture, a webhook write)
/// already saying exactly this is still a duplicate, and appending a
/// second copy beside it would distill the same strategy twice.
///
/// Reusing the canonical id is what makes the write REPLACE instead of
/// append: the shipped `canon_learn::ParquetTrajectoryStore` keys one file
/// per `<regime_key>/<id>.parquet`, so `canon_learn::store_trajectory`
/// lands on the same row. The raw tier still stays append-only across
/// DISTINCT derivations (design decision 3) — a genuinely new verdict set
/// is always a new row, and the only bytes a write here overwrites are
/// this driver's own previous answer to the identical question. What s42
/// (`close-the-open-loops`) changed is the other direction: the extra
/// copies an OLDER canon appended for a SINGLE verdict set are now removed
/// by [`rebuild_namespace_converged`] rather than left in place and
/// stepped around, so after one pass this plan runs against a namespace
/// holding at most one row of its own per verdict set — except for a copy
/// the delete refused because it carries provenance the canonical row
/// does not ([`RowProvenance`]), which stays until an operator resolves
/// it. Either way the plan is unaffected: it only ever reads and writes
/// the CANONICAL row.
///
/// # `run_id` is stamped here, and only from `run_id`
/// `run_id` is the DISPATCHED RUN this pass was told it is executing
/// inside (s42 (`close-the-open-loops`) task 3.2, `canon ingest
/// artifacts --run`), stamped onto the candidate and onto nothing else.
/// It is never derived from a timestamp, a role, or the newest manifest
/// in `.canon/dispatch/`: `mart_flywheel_funnel`'s attribution stage
/// reads this field as a claim that the run carried the guidance this
/// trajectory answers, and a guessed run would make the mart assert a
/// relationship the corpus does not hold.
///
/// It is deliberately absent from both digests above, so it changes
/// NOTHING about this function's decision. Two consequences, both
/// intended:
///
/// - Write-time idempotence is unaffected. A pass inside a dispatch and
///   a pass outside one, over the same corpus, still recognize each
///   other's rows as duplicates — if attribution joined
///   [`trajectory_content_digest`], every dispatched ingest would derive
///   a fresh identity for unchanged evidence and rewrite the whole
///   namespace. [`trajectory_derivation_key`] must exclude it for a
///   second, stronger reason: that key is UNVERSIONED so it can still
///   recognize rows written by any earlier canon, and widening it would
///   orphan every trajectory an upgrading user holds.
/// - Only a row this pass actually WRITES gets stamped. A
///   [`PersistPlan::SkipDuplicate`]/[`PersistPlan::ConvergeDistilled`]
///   pass returns before the candidate is built, so a stored row keeps
///   whatever attribution it already had. That is the honest reading: a
///   pass that derived nothing new did not produce that trajectory, and
///   overwriting a real earlier attribution with the current run would
///   be a fabrication in the opposite direction.
pub(crate) fn plan_trajectory(
    existing: &[Trajectory],
    regime_key: &RegimeKey,
    evidence: &RegimeEvidence,
    run_id: Option<&RunId>,
) -> Result<PersistPlan, LearnError> {
    let (task, context) = evidence.trajectory_text(regime_key);
    let identity = trajectory_content_digest(regime_key, &evidence.rows, &task, &context);
    let carries_identity = |stored: &Trajectory| {
        trajectory_content_digest(
            &stored.regime_key,
            &stored.verdicts,
            &stored.task,
            &stored.context,
        ) == identity
    };

    let derivation = trajectory_derivation_key(regime_key, &evidence.rows);
    let canonical = canonical_driver_row(existing, &derivation);
    let already_persisted = match canonical {
        Some(id) => existing
            .iter()
            .any(|stored| stored.id == id && carries_identity(stored)),
        None => existing.iter().any(carries_identity),
    };
    if already_persisted {
        // Two arms, because the namespace can still hold this driver's own
        // superseded copies even when the canonical row is already
        // current: a pre-s38 pass appended a second row for one verdict
        // set whenever the renderer changed under it. Those copies are
        // DELETED by the convergence `ConvergeDistilled` asks for (s42
        // (`close-the-open-loops`)), so this arm fires at most once per
        // namespace — the pass after it sees a clean set, returns
        // `SkipDuplicate`, and writes and deletes nothing.
        //
        // The trigger asks about the whole NAMESPACE, not just this verdict
        // set, because the convergence it asks for is regime-wide:
        // whichever of a regime's groups notices the duplicates converges
        // all of them, and a group whose own set is clean pays one
        // `is_empty` check.
        return Ok(if superseded_driver_ids(existing).is_empty() {
            PersistPlan::SkipDuplicate
        } else {
            PersistPlan::ConvergeDistilled
        });
    }

    let trajectory = Trajectory::new(
        canonical.unwrap_or_default(),
        regime_key.clone(),
        task,
        context,
        evidence.rows.clone(),
        evidence.latest_at,
        vec![ARTIFACT_INGEST_TAG.to_string()],
    )?
    .with_run_id(run_id.copied());
    Ok(if canonical.is_some() {
        PersistPlan::Supersede(trajectory)
    } else {
        PersistPlan::Fresh(trajectory)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_ingest::regime_evidence::AntecedentIndex;
    use crate::artifact_ingest::regime_evidence::group_by_regime;
    use crate::artifact_ingest::regime_evidence::index_antecedents;
    use crate::artifact_ingest::tests::APP_FINDING;
    use crate::artifact_ingest::tests::RESOLUTION;
    use crate::artifact_ingest::tests::derived_from;
    use crate::artifact_ingest::tests::native_divergence;
    use crate::artifact_ingest::tests::regime;
    use canon_ingest::verdict::VerdictRow;
    use canon_learn::ParquetStrategyStore;
    use canon_learn::ParquetTrajectoryStore;
    use canon_learn::VerdictOutcome;
    use std::collections::BTreeMap;
    use std::path::Path;
    use std::path::PathBuf;

    // ── ReviewCore: identity, supersession, and total order ──

    /// The exact shape a PRE-s38 `canon ingest-records` pass left in
    /// a store: this release's `regime_key` and its ordered verdict
    /// rows, under text that described the DRIVER rather than the
    /// evidence.
    ///
    /// `id` is a parameter because the canonical-row rule keys on the
    /// SMALLEST id: a test seeding two of these has to pin which one is
    /// canonical rather than leave it to `TrajectoryId::new()`'s clock.
    fn pre_s38_trajectory(id: TrajectoryId, key: &RegimeKey, rows: Vec<VerdictRow>) -> Trajectory {
        Trajectory::new(
            id,
            key.clone(),
            format!(
                "{} verdict(s) derived from canon-ingest artifact adapters for regime {}",
                rows.len(),
                key.as_str()
            ),
            format!(
                "{} verdict(s) derived from canon-ingest artifact adapters",
                rows.len()
            ),
            rows,
            "2026-07-14T21:38:36Z".parse().unwrap(),
            vec![ARTIFACT_INGEST_TAG.to_string()],
        )
        .expect("a dev-role trajectory under a dev regime")
    }

    #[test]
    fn an_upgraded_store_converges_onto_the_new_text_without_deleting_anything() {
        // The BLOCKER, end to end over a REAL store. `rm -rf
        // .canon/learn` was the development workaround for this; it is
        // not the contract, so an upgrade has to converge on its own.
        let dir = tempfile::tempdir().unwrap();
        let store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let stale = pre_s38_trajectory(TrajectoryId::new(), &key, evidence.rows.clone());
        let stale_id = stale.id;
        store.append(&stale).unwrap();

        let plan = plan_trajectory(
            &store.query_by_regime_key(&key).unwrap(),
            &key,
            evidence,
            None,
        )
        .unwrap();
        let PersistPlan::Supersede(fresh) = plan else {
            panic!(
                "a stored pre-s38 derivation of this exact verdict set must be superseded — not skipped as a duplicate, not appended beside"
            )
        };
        assert_eq!(
            fresh.id, stale_id,
            "supersession reuses the stored row's own id: that is what makes the write REPLACE it"
        );
        store.append(&fresh).unwrap();

        let after = store.query_by_regime_key(&key).unwrap();
        assert_eq!(
            after.len(),
            1,
            "the namespace converged rather than doubling — a second row would be distilled beside the first: {after:#?}"
        );
        assert!(
            after[0].context.contains(RESOLUTION) && after[0].context.contains(APP_FINDING),
            "the s38/s39 evidence text replaced the driver-describing prose: {}",
            after[0].context
        );
        assert!(
            !after[0].task.contains("canon-ingest artifact adapters")
                && !after[0].context.contains("canon-ingest artifact adapters"),
            "no pre-s38 prose survives to be re-distilled: {:?}",
            (&after[0].task, &after[0].context)
        );

        // …and the pass AFTER that writes nothing at all: supersession
        // is a one-time upgrade, never a rewrite on every ingest.
        assert!(matches!(
            plan_trajectory(&after, &key, evidence, None).unwrap(),
            PersistPlan::SkipDuplicate
        ));
    }

    /// s42 (`close-the-open-loops`) task 3.2: a pass told which run it is
    /// executing inside stamps that run onto the trajectory it writes, and
    /// a pass told nothing stamps nothing. The absent case is the one that
    /// matters most — it is what makes the field a claim rather than
    /// decoration.
    #[test]
    fn a_dispatched_run_is_stamped_onto_the_written_trajectory_and_only_when_given() {
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");
        let run_id = RunId::new();

        let PersistPlan::Fresh(attributed) =
            plan_trajectory(&[], &key, evidence, Some(&run_id)).unwrap()
        else {
            panic!("an empty namespace mints a fresh row")
        };
        assert_eq!(attributed.run_id, Some(run_id));

        let PersistPlan::Fresh(unattributed) = plan_trajectory(&[], &key, evidence, None).unwrap()
        else {
            panic!("an empty namespace mints a fresh row")
        };
        assert_eq!(
            unattributed.run_id, None,
            "an ingest outside a dispatch must record no run, never a guessed one"
        );
    }

    /// Attribution must not perturb write-time idempotence. If `run_id`
    /// reached [`trajectory_content_digest`], a dispatched pass over an
    /// UNCHANGED corpus would derive a fresh identity for evidence it had
    /// already persisted and rewrite the whole namespace on every
    /// dispatch — and a pass under a DIFFERENT run would keep doing so
    /// forever. Both digests are asserted directly, because that is where
    /// the mistake would live; the plan's own decision is asserted too,
    /// because that is what a reader cares about.
    #[test]
    fn attribution_is_outside_both_write_identity_digests() {
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let PersistPlan::Fresh(stored) =
            plan_trajectory(&[], &key, evidence, Some(&RunId::new())).unwrap()
        else {
            panic!("an empty namespace mints a fresh row")
        };
        let unattributed = stored.clone().with_run_id(None);

        let digest = |t: &Trajectory| {
            trajectory_content_digest(&t.regime_key, &t.verdicts, &t.task, &t.context)
        };
        assert_eq!(
            digest(&stored),
            digest(&unattributed),
            "the full identity must not see run_id"
        );
        assert_eq!(
            trajectory_derivation_key(&stored.regime_key, &stored.verdicts),
            trajectory_derivation_key(&unattributed.regime_key, &unattributed.verdicts),
            "the UNVERSIONED derivation key must not see run_id either — widening it would orphan every upgrading user's rows"
        );

        // The consequence, stated as behaviour: a second pass under a
        // DIFFERENT run recognizes the stored row and writes nothing.
        let existing = [stored];
        assert!(
            matches!(
                plan_trajectory(&existing, &key, evidence, Some(&RunId::new())).unwrap(),
                PersistPlan::SkipDuplicate
            ),
            "a re-ingest of unchanged evidence under another run must stay a no-op"
        );
    }

    /// Two ids whose ORDER is pinned rather than left to the clock —
    /// `seeded_id(1) < seeded_id(2)`, so a test can say which row the
    /// canonical rule must pick.
    fn seeded_id(nth: u8) -> TrajectoryId {
        TrajectoryId::parse(&format!("01JZ{}{nth}", "0".repeat(21)))
            .expect("a 26-char Crockford-base32 ULID")
    }

    /// The s39-joined evidence group every supersession test here derives
    /// from: one `divergence-native` resolution carrying its own antecedent.
    fn resolved_divergence_evidence(key: &RegimeKey) -> BTreeMap<RegimeKey, RegimeEvidence> {
        let scenario = "platformer.session.04";
        let events = vec![
            native_divergence(scenario, "open", Some(APP_FINDING), "2026-07-14T20:50:34Z"),
            native_divergence(
                scenario,
                "resolved",
                Some(RESOLUTION),
                "2026-07-14T21:38:36Z",
            ),
        ];
        let index = index_antecedents(&events);
        group_by_regime(vec![derived_from(&index, key, &events[1])])
    }

    /// A row already carrying EXACTLY what this pass renders — the
    /// sibling whose presence used to short-circuit the whole plan.
    fn current_trajectory(
        id: TrajectoryId,
        key: &RegimeKey,
        evidence: &RegimeEvidence,
    ) -> Trajectory {
        let (task, context) = evidence.trajectory_text(key);
        Trajectory::new(
            id,
            key.clone(),
            task,
            context,
            evidence.rows.clone(),
            evidence.latest_at,
            vec![ARTIFACT_INGEST_TAG.to_string()],
        )
        .expect("a dev-role trajectory under a dev regime")
    }

    /// Both stores read back in `read_dir` order, so every cross-pass
    /// comparison sorts by id first — an unsorted `assert_eq!` would fail
    /// on filesystem ordering rather than on content.
    fn rows_by_id(store: &ParquetTrajectoryStore, key: &RegimeKey) -> Vec<Trajectory> {
        let mut rows = store
            .query_by_regime_key(key)
            .expect("a real parquet store reads back what it wrote");
        rows.sort_by_key(|row| row.id);
        rows
    }

    fn items_by_id(store: &ParquetStrategyStore, key: &RegimeKey) -> Vec<StrategyItem> {
        let mut items = store
            .query_by_regime_key(key)
            .expect("a real parquet store reads back what it wrote");
        items.sort_by_key(|item| item.id);
        items
    }

    /// One persist pass of [`run`]'s own loop against a REAL store pair:
    /// plan against what the store actually holds, write only when the
    /// plan says to, then re-derive the distilled tier through
    /// [`rebuild_namespace_converged`] on exactly the branches `run` does.
    /// `append` stands in for `canon_learn::store_trajectory`, which only
    /// adds the role-registry check — identical for these registered-role
    /// rows, and it keeps the test free of a `canon.yaml`.
    fn drive_one_pass(
        trajectory_store: &ParquetTrajectoryStore,
        strategy_store: &ParquetStrategyStore,
        key: &RegimeKey,
        evidence: &RegimeEvidence,
        run_id: Option<&RunId>,
    ) -> PersistPlan {
        let existing = trajectory_store
            .query_by_regime_key(key)
            .expect("a real parquet store reads back what it wrote");
        let plan = plan_trajectory(&existing, key, evidence, run_id)
            .expect("a dev-role trajectory under a dev regime");
        match &plan {
            PersistPlan::SkipDuplicate => {}
            PersistPlan::ConvergeDistilled => {
                rebuild_namespace_converged(trajectory_store, strategy_store, key)
                    .expect("the distilled tier re-derives");
            }
            PersistPlan::Fresh(trajectory) | PersistPlan::Supersede(trajectory) => {
                trajectory_store
                    .append(trajectory)
                    .expect("a real parquet store accepts the write");
                rebuild_namespace_converged(trajectory_store, strategy_store, key)
                    .expect("the distilled tier re-derives");
            }
        }
        plan
    }

    #[test]
    fn two_stale_copies_of_one_verdict_set_converge_to_one_current_distilled_strategy() {
        // ReReviewCore on s41: the smallest-id rule only ever converged a
        // SINGLE stale row. A pre-s38 pass appended a second row for one
        // verdict set whenever the renderer changed under it (its digest
        // ignored rendered text), and the pass after that rewrote the
        // smallest row and then skipped forever — leaving the sibling's
        // driver-describing prose to be distilled beside the fresh answer.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, losing_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&pre_s38_trajectory(
                canonical_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();
        trajectory_store
            .append(&pre_s38_trajectory(losing_id, &key, evidence.rows.clone()))
            .unwrap();

        let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
        assert!(
            matches!(&plan, PersistPlan::Supersede(fresh) if fresh.id == canonical_id),
            "the smallest-id row of the candidate set is the one rewritten"
        );

        let rows = rows_by_id(&trajectory_store, &key);
        assert_eq!(
            rows.len(),
            1,
            "the raw layer converges too (s42): the superseded copy is DELETED, not left beside the canonical row — {rows:#?}"
        );
        assert_eq!(
            rows[0].id, canonical_id,
            "and the row that survives is the canonical one, the smallest id"
        );
        assert!(
            rows[0].context.contains(RESOLUTION) && rows[0].context.contains(APP_FINDING),
            "the canonical row carries this release's evidence text: {}",
            rows[0].context
        );
        assert!(
            trajectory_store.find_by_id(&losing_id).unwrap().is_none(),
            "the superseded sibling is gone from the store entirely, not merely withheld from the distiller"
        );

        // The distilled tier is the ONLY tier `canon retrieve`,
        // `mart_role_memory` and promotion read, and it converged: one
        // strategy per verdict, sourced from the canonical row, with no
        // pre-s38 prose anywhere in it.
        let distilled = items_by_id(&strategy_store, &key);
        assert_eq!(
            distilled.len(),
            evidence.rows.len(),
            "one distilled strategy per verdict — not one per stored copy of the verdict set: {distilled:#?}"
        );
        for item in &distilled {
            assert_eq!(
                item.source_trajectory_ids,
                vec![canonical_id],
                "every distilled item cites the canonical row"
            );
            assert!(
                item.content.contains(RESOLUTION),
                "the distilled content is this release's evidence text: {}",
                item.content
            );
            assert!(
                !item.title.contains("canon-ingest artifact adapters")
                    && !item.content.contains("canon-ingest artifact adapters"),
                "no pre-s38 prose reaches a retrieved strategy: {:?}",
                (&item.title, &item.content)
            );
        }

        // Two further passes write nothing, supersede nothing and delete
        // nothing: the canonical row already says this and the namespace
        // holds no superseded sibling any more, so the plan settles on
        // `SkipDuplicate` — the s42 convergence is one-shot, not a rebuild
        // this driver pays on every pass forever.
        for pass in 2..=3 {
            let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
            assert!(
                matches!(plan, PersistPlan::SkipDuplicate),
                "pass {pass} must write no raw row and converge nothing"
            );
            assert_eq!(
                rows_by_id(&trajectory_store, &key),
                rows,
                "pass {pass} perturbed the raw tier"
            );
            assert_eq!(
                items_by_id(&strategy_store, &key),
                distilled,
                "pass {pass} perturbed the distilled tier"
            );
        }
    }

    #[test]
    fn a_sibling_carrying_the_fresh_text_no_longer_shadows_a_stale_canonical_row() {
        // The half of ReReviewCore's finding the duplicate check caused
        // directly: with one of the two copies already current, `any stored
        // row carries this identity` returned before supersession ran, so
        // the STALE row was never rewritten and no rebuild ever ran.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, current_sibling_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&pre_s38_trajectory(
                canonical_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();
        trajectory_store
            .append(&current_trajectory(current_sibling_id, &key, evidence))
            .unwrap();

        let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
        assert!(
            matches!(&plan, PersistPlan::Supersede(fresh) if fresh.id == canonical_id),
            "a sibling's current text answers for itself, never for the canonical row"
        );

        let rows = rows_by_id(&trajectory_store, &key);
        assert_eq!(
            rows.len(),
            1,
            "the current-text sibling is this driver's own superseded copy, so it is deleted too: {rows:#?}"
        );
        assert_eq!(
            rows[0].id, canonical_id,
            "the smallest id survives whichever copy happened to hold the fresh text"
        );
        assert!(
            rows[0].context.contains(RESOLUTION),
            "no stale text is left under this verdict set: {}",
            rows[0].context
        );

        let distilled = items_by_id(&strategy_store, &key);
        assert_eq!(
            distilled.len(),
            evidence.rows.len(),
            "the logical verdict set distills ONCE even though two copies of it were stored: {distilled:#?}"
        );
        assert_eq!(distilled[0].source_trajectory_ids, vec![canonical_id]);

        let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
        assert!(
            matches!(plan, PersistPlan::SkipDuplicate),
            "the converged store persists, supersedes and deletes nothing"
        );
        assert_eq!(rows_by_id(&trajectory_store, &key), rows);
        assert_eq!(items_by_id(&strategy_store, &key), distilled);
    }

    #[test]
    fn an_already_distilled_stale_sibling_is_deleted_and_leaves_the_strategy_tier_with_no_raw_write()
     {
        // The seeding where nothing needs WRITING and everything still needs
        // converging: the canonical row is already current (a store whose
        // ids are not in append order, or one an earlier pass already
        // rewrote), while a stale sibling's strategy is ALREADY sitting in
        // the distilled tier. The pre-fix skip returned before any rebuild,
        // so that strategy was served until the corpus happened to change.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, stale_sibling_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&current_trajectory(canonical_id, &key, evidence))
            .unwrap();
        trajectory_store
            .append(&pre_s38_trajectory(
                stale_sibling_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();

        // What an earlier canon's unfiltered rebuild left behind: BOTH rows
        // distilled, side by side.
        let rows_before = rows_by_id(&trajectory_store, &key);
        for item in distill_namespace(&key, &rows_before) {
            strategy_store.append(&item).unwrap();
        }
        assert_eq!(
            items_by_id(&strategy_store, &key).len(),
            2,
            "the tier starts polluted, which is the whole premise"
        );

        let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
        assert!(
            matches!(plan, PersistPlan::ConvergeDistilled),
            "there is nothing to write — and still something to converge"
        );
        assert_eq!(
            rows_by_id(&trajectory_store, &key),
            vec![rows_before[0].clone()],
            "the stale sibling is deleted; the canonical row's own bytes are neither written nor rewritten on this path"
        );

        let distilled = items_by_id(&strategy_store, &key);
        assert_eq!(
            distilled.len(),
            evidence.rows.len(),
            "the stale sibling's strategy left the tier: {distilled:#?}"
        );
        assert_eq!(distilled[0].source_trajectory_ids, vec![canonical_id]);
        assert!(
            !distilled[0]
                .title
                .contains("canon-ingest artifact adapters")
                && !distilled[0]
                    .content
                    .contains("canon-ingest artifact adapters"),
            "no pre-s38 prose is retrievable any more: {:?}",
            (&distilled[0].title, &distilled[0].content)
        );
    }

    #[test]
    fn convergence_never_deletes_or_withholds_a_row_this_driver_did_not_write() {
        // The filter's boundary, and since s42 (`close-the-open-loops`) the
        // boundary of an IRREVERSIBLE operation: convergence touches only
        // THIS driver's own non-canonical copies. An untagged row sharing
        // the verdict set is someone else's evidence — never rewritten (the
        // plan's rung 2), never dropped from the distilled tier, and never
        // deleted from the raw one.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, losing_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&pre_s38_trajectory(
                canonical_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();
        trajectory_store
            .append(&pre_s38_trajectory(losing_id, &key, evidence.rows.clone()))
            .unwrap();
        let foreign = Trajectory::new(
            TrajectoryId::new(),
            key.clone(),
            "seeded by a fixture",
            "prose this driver never wrote",
            evidence.rows.clone(),
            "2026-07-14T21:38:36Z".parse().unwrap(),
            vec!["fixture".to_string()],
        )
        .unwrap();
        trajectory_store.append(&foreign).unwrap();

        drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);

        let distilled = items_by_id(&strategy_store, &key);
        assert_eq!(
            distilled.len(),
            2,
            "one strategy for the canonical row and one for the foreign row, and nothing else: {distilled:#?}"
        );
        let sources: Vec<&TrajectoryId> = distilled
            .iter()
            .flat_map(|item| &item.source_trajectory_ids)
            .collect();
        assert!(
            sources.contains(&&foreign.id),
            "the untagged row still distills: {distilled:#?}"
        );
        assert!(
            sources.contains(&&canonical_id),
            "the canonical row still distills: {distilled:#?}"
        );
        assert!(
            !sources.contains(&&losing_id),
            "only this driver's superseded copy is withheld: {distilled:#?}"
        );

        let rows = rows_by_id(&trajectory_store, &key);
        assert!(
            rows.contains(&foreign),
            "the untagged row's own bytes survive the pass byte for byte: {rows:#?}"
        );
        assert!(
            !rows.iter().any(|row| row.id == losing_id),
            "…while this driver's own superseded copy is deleted, so the two outcomes are genuinely distinguished: {rows:#?}"
        );
    }

    /// Every `*.parquet` file under a store root, as `(path, bytes)`
    /// sorted by path. The RAW-TIER observable s42
    /// (`close-the-open-loops`) task 2.3 is about: decoded rows cannot
    /// tell a namespace that DELETED its duplicates from one that merely
    /// withheld them from the distiller, and neither can a distilled-item
    /// count. Files can.
    fn parquet_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        collect_parquet_files(root, &mut out);
        out.sort_by(|left, right| left.0.cmp(&right.0));
        out
    }

    fn collect_parquet_files(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let path = entry.expect("a readable tempdir entry").path();
            if path.is_dir() {
                collect_parquet_files(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "parquet") {
                let bytes = std::fs::read(&path).expect("a readable parquet file");
                out.push((path, bytes));
            }
        }
    }

    #[test]
    fn two_stored_copies_of_one_verdict_set_converge_to_exactly_one_raw_file() {
        // s42 (`close-the-open-loops`) task 2.3. s41 converged every tier a
        // reader consumes while the raw layer kept N files for N copies
        // forever, because `TrajectoryStore` had no deletion primitive at
        // all. The observable that separates "withheld" from "removed" is
        // the file count, not the distilled-item count — so this asserts on
        // files, against a real `ParquetTrajectoryStore`.
        let dir = tempfile::tempdir().unwrap();
        let traj_root = dir.path().join("trajectories");
        let trajectory_store = ParquetTrajectoryStore::open(&traj_root);
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, losing_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&pre_s38_trajectory(
                canonical_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();
        trajectory_store
            .append(&pre_s38_trajectory(losing_id, &key, evidence.rows.clone()))
            .unwrap();
        assert_eq!(
            parquet_files(&traj_root).len(),
            2,
            "two files is the premise: an upgraded store really does hold both copies"
        );

        drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);

        let converged = parquet_files(&traj_root);
        assert_eq!(
            converged.len(),
            1,
            "the raw layer converges to ONE file per logical verdict set, not merely to one distilled item"
        );
        let canonical_stem = canonical_id.to_string();
        assert_eq!(
            converged[0].0.file_stem().and_then(|stem| stem.to_str()),
            Some(canonical_stem.as_str()),
            "and the surviving file is the canonical row's — the smallest id, unchanged by the deletion"
        );

        // A repeat pass over an unchanged corpus writes and deletes NOTHING:
        // byte-identical files under identical names. Comparing the bytes
        // rather than the count is what makes "writes nothing" mean it — a
        // rewrite with fresh content would keep the count at one.
        let plan = drive_one_pass(&trajectory_store, &strategy_store, &key, evidence, None);
        assert!(
            matches!(plan, PersistPlan::SkipDuplicate),
            "a converged namespace has nothing left to converge"
        );
        assert_eq!(
            parquet_files(&traj_root),
            converged,
            "a repeat pass perturbed the raw layer"
        );
    }

    #[test]
    fn a_convergence_pass_reports_the_raw_rows_it_deleted_rather_than_destroying_them_silently() {
        // Deletion is the one thing this driver does that an operator
        // cannot undo, so it is counted and printed on the same "reported,
        // never silent" discipline every other skip and degrade here
        // follows (s42 (`close-the-open-loops`)).
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        for nth in 1..=3 {
            trajectory_store
                .append(&pre_s38_trajectory(
                    seeded_id(nth),
                    &key,
                    evidence.rows.clone(),
                ))
                .unwrap();
        }

        let first = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");
        assert_eq!(
            first.rows_deleted, 2,
            "three copies of one verdict set converge to one, and the two removals are reported"
        );

        let second = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");
        assert_eq!(
            second.rows_deleted, 0,
            "a converged namespace reports no further deletion — the count is not a running total"
        );
        assert_eq!(
            second.items, first.items,
            "…and re-derives a byte-identical distilled tier, so the raw delete is a fixpoint too"
        );
    }

    #[test]
    fn a_trajectory_this_driver_did_not_write_is_never_superseded() {
        // Rung 2 of the supersession rule. A fixture-seeded or
        // webhook-written row carrying the same verdict set belongs to
        // someone else; overwriting it would destroy evidence this
        // driver never produced.
        let key = regime("platformer", "41fdd8c5");
        let resolution = native_divergence(
            "platformer.session.04",
            "resolved",
            Some(RESOLUTION),
            "2026-07-14T21:38:36Z",
        );
        let by_regime = group_by_regime(vec![derived_from(
            &AntecedentIndex::new(),
            &key,
            &resolution,
        )]);
        let evidence = by_regime.get(&key).unwrap();

        let foreign = Trajectory::new(
            TrajectoryId::new(),
            key.clone(),
            "seeded by a fixture",
            "prose this driver never wrote",
            evidence.rows.clone(),
            "2026-07-14T21:38:36Z".parse().unwrap(),
            vec!["fixture".to_string()],
        )
        .unwrap();
        let foreign_id = foreign.id;

        let PersistPlan::Fresh(minted) =
            plan_trajectory(std::slice::from_ref(&foreign), &key, evidence, None).unwrap()
        else {
            panic!("an untagged row is not this driver's to replace")
        };
        assert_ne!(
            minted.id, foreign_id,
            "a fresh row lands beside it, leaving the untagged row's bytes untouched"
        );
    }

    #[test]
    fn a_superseded_copy_carrying_its_own_verdict_is_kept_and_reported_never_deleted() {
        // BLOCKER regression (s42 re-review, `ReviewRuns` finding 1).
        // `verdict_record` is written back AFTER derivation, so two rows
        // sharing a derivation key can carry OPPOSITE outcomes. Deleting
        // the loser removed the contradiction `canon strategies promote`
        // refuses on — `OccurrencePromotionGate` resets its success
        // streak on one `Failure` — turning a refusal into a promotion.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, dissenting_id, silent_id) = (seeded_id(1), seeded_id(2), seeded_id(3));
        trajectory_store
            .append(
                &pre_s38_trajectory(canonical_id, &key, evidence.rows.clone())
                    .with_verdict_record(TrajectoryVerdict::new(VerdictOutcome::Success, 0.9)),
            )
            .unwrap();
        trajectory_store
            .append(
                &pre_s38_trajectory(dissenting_id, &key, evidence.rows.clone())
                    .with_verdict_record(TrajectoryVerdict::new(VerdictOutcome::Failure, 0.3)),
            )
            .unwrap();
        // …and a copy claiming nothing at all: never marked, never
        // attributed. That one really IS only an older rendering, so it
        // is still deleted — the bar narrows the delete, it does not
        // disable it.
        trajectory_store
            .append(&pre_s38_trajectory(silent_id, &key, evidence.rows.clone()))
            .unwrap();

        let converged = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");

        assert_eq!(
            converged.rows_deleted, 1,
            "only the copy whose provenance the canonical row subsumes may be deleted"
        );
        let surviving: Vec<TrajectoryId> = rows_by_id(&trajectory_store, &key)
            .into_iter()
            .map(|row| row.id)
            .collect();
        assert_eq!(
            surviving,
            vec![canonical_id, dissenting_id],
            "the dissenting row survives; the silent duplicate does not"
        );

        // The observable a promotion gate reads: `query_by_regime_key`
        // still returns BOTH outcomes, so the contradiction is still
        // there to refuse on.
        let outcomes: Vec<VerdictOutcome> = rows_by_id(&trajectory_store, &key)
            .iter()
            .map(|row| row.verdict_record.outcome)
            .collect();
        assert_eq!(
            outcomes,
            vec![VerdictOutcome::Success, VerdictOutcome::Failure],
            "deleting the losing Failure would turn this regime's refusal into a promotion"
        );

        // Kept is not served: the retained loser is still withheld from
        // the distiller, exactly as s41 left it.
        let canonical_row = rows_by_id(&trajectory_store, &key)
            .into_iter()
            .find(|row| row.id == canonical_id)
            .expect("it survives");
        assert_eq!(
            converged.items,
            distill_namespace(&key, std::slice::from_ref(&canonical_row)),
            "a kept conflict is kept, not served — the distiller still sees the canonical row alone"
        );

        // And it is REPORTED, naming both rows and the disagreeing fact:
        // this driver refuses to pick, so an operator has to be able to.
        assert_eq!(converged.conflicts.len(), 1, "{:#?}", converged.conflicts);
        let conflict = &converged.conflicts[0];
        assert_eq!(conflict.retained_id, dissenting_id.to_string());
        assert_eq!(conflict.canonical_id, canonical_id.to_string());
        assert_eq!(conflict.regime_key, key.as_str());
        assert_eq!(
            conflict.claims.len(),
            1,
            "one disagreeing field, one line: {:#?}",
            conflict.claims
        );
        assert!(
            conflict.claims[0].contains("failure") && conflict.claims[0].contains("success"),
            "the report must name BOTH verdicts, or the operator cannot tell which row to remove: {}",
            conflict.claims[0]
        );

        // A repeat pass re-reports the identical conflict over a
        // byte-identical rebuild and deletes nothing further: a kept row
        // is a STANDING condition, never a one-shot warning that is then
        // forgotten.
        let again = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");
        assert_eq!(again.rows_deleted, 0);
        assert_eq!(again.conflicts, converged.conflicts);
        assert_eq!(again.items, converged.items);
    }

    #[test]
    fn a_superseded_copy_carrying_its_own_run_attribution_is_kept_and_reported() {
        // The other independently-written field, same blocker.
        // `plan_trajectory` stamps `run_id` onto the row a `--run` pass
        // WRITES and onto no other, so a namespace really can hold an
        // attributed loser beside an unattributed canonical row —
        // and deleting it erases that run's only line in
        // `mart_flywheel_funnel`'s attribution stage.
        let dir = tempfile::tempdir().unwrap();
        let trajectory_store = ParquetTrajectoryStore::open(dir.path().join("trajectories"));
        let strategy_store = ParquetStrategyStore::open(dir.path().join("strategies"));
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        let (canonical_id, attributed_id) = (seeded_id(1), seeded_id(2));
        let run_id = RunId::new();
        trajectory_store
            .append(&pre_s38_trajectory(
                canonical_id,
                &key,
                evidence.rows.clone(),
            ))
            .unwrap();
        trajectory_store
            .append(
                &pre_s38_trajectory(attributed_id, &key, evidence.rows.clone())
                    .with_run_id(Some(run_id)),
            )
            .unwrap();

        let converged = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");

        assert_eq!(
            converged.rows_deleted, 0,
            "the only superseded copy carries an attribution the canonical row does not"
        );
        assert_eq!(
            rows_by_id(&trajectory_store, &key)
                .into_iter()
                .map(|row| row.run_id)
                .collect::<Vec<_>>(),
            vec![None, Some(run_id)],
            "the attributed row survives verbatim"
        );
        assert_eq!(converged.conflicts.len(), 1, "{:#?}", converged.conflicts);
        assert!(
            converged.conflicts[0].claims[0].contains(&run_id.to_string()),
            "the report names the run that would have been erased, and that the canonical row records none: {:#?}",
            converged.conflicts[0].claims
        );

        // An AGREEING attribution is not a conflict: subsumption, not
        // equality, is the bar, so the ordinary converged case still
        // deletes.
        let agreeing = seeded_id(4);
        trajectory_store
            .append(&pre_s38_trajectory(agreeing, &key, evidence.rows.clone()))
            .unwrap();
        let converged = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the namespace converges");
        assert_eq!(
            converged.rows_deleted, 1,
            "an unattributed copy beside an unattributed canonical row claims nothing"
        );
        assert_eq!(
            converged.conflicts.len(),
            1,
            "…and the attributed one is still kept and still reported"
        );
    }

    /// A `StrategyStore` whose `delete_for_regime_key` — the FIRST write
    /// [`rebuild_namespace_converged`] makes — fails on demand.
    /// Everything else delegates to a real `ParquetStrategyStore`, so
    /// clearing the fault and retrying exercises the genuine path rather
    /// than a second stub.
    struct FlakyStrategyStore {
        inner: ParquetStrategyStore,
        fail: std::cell::Cell<bool>,
    }

    impl StrategyStore for FlakyStrategyStore {
        fn append(&self, item: &StrategyItem) -> Result<(), LearnError> {
            self.inner.append(item)
        }

        fn query_by_regime_key(
            &self,
            regime_key: &RegimeKey,
        ) -> Result<Vec<StrategyItem>, LearnError> {
            self.inner.query_by_regime_key(regime_key)
        }

        fn delete_for_regime_key(&self, regime_key: &RegimeKey) -> Result<usize, LearnError> {
            if self.fail.get() {
                return Err(LearnError::Parquet("simulated strategy-tier outage".into()));
            }
            self.inner.delete_for_regime_key(regime_key)
        }

        fn find_by_id(
            &self,
            id: &canon_learn::StrategyId,
        ) -> Result<Option<StrategyItem>, LearnError> {
            self.inner.find_by_id(id)
        }

        fn mark_demoted(
            &self,
            id: &canon_learn::StrategyId,
            demotion: canon_learn::DemotionEvidence,
        ) -> Result<(), LearnError> {
            self.inner.mark_demoted(id, demotion)
        }
    }

    #[test]
    fn a_failed_strategy_rebuild_leaves_a_store_an_unchanged_retry_still_converges() {
        // BLOCKER regression (s42 re-review, `ReviewRuns` finding 2). The
        // raw duplicate is the ONLY condition that selects
        // `ConvergeDistilled`. s42 shipped the raw delete FIRST, so a
        // failed strategy rebuild returned with the trigger already gone:
        // an unchanged retry took `SkipDuplicate` and never repaired the
        // empty or half-rebuilt distilled tier — permanently, with
        // nothing in the store to say so.
        let dir = tempfile::tempdir().unwrap();
        let traj_root = dir.path().join("trajectories");
        let trajectory_store = ParquetTrajectoryStore::open(&traj_root);
        let strategy_store = FlakyStrategyStore {
            inner: ParquetStrategyStore::open(dir.path().join("strategies")),
            fail: std::cell::Cell::new(true),
        };
        let key = regime("platformer", "41fdd8c5");
        let by_regime = resolved_divergence_evidence(&key);
        let evidence = by_regime
            .get(&key)
            .expect("the group is keyed by the regime it was built with");

        // The canonical row is already CURRENT and a stale sibling sits
        // beside it — the exact seeding whose only remaining work is
        // convergence, so `ConvergeDistilled` is what the plan must keep
        // selecting across the failure.
        let (canonical_id, losing_id) = (seeded_id(1), seeded_id(2));
        trajectory_store
            .append(&current_trajectory(canonical_id, &key, evidence))
            .unwrap();
        trajectory_store
            .append(&pre_s38_trajectory(losing_id, &key, evidence.rows.clone()))
            .unwrap();
        let before = parquet_files(&traj_root);
        assert_eq!(
            before.len(),
            2,
            "two copies of one verdict set is the premise"
        );

        rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect_err("the strategy tier is down");

        assert_eq!(
            parquet_files(&traj_root),
            before,
            "a failed rebuild must not have deleted a raw byte — the duplicate IS what makes the retry converge"
        );
        let existing = trajectory_store.query_by_regime_key(&key).unwrap();
        assert!(
            matches!(
                plan_trajectory(&existing, &key, evidence, None).unwrap(),
                PersistPlan::ConvergeDistilled
            ),
            "an UNCHANGED retry must still select convergence, never skip as an already-converged duplicate"
        );

        // Fault cleared, same corpus, nothing else changed: the retry
        // rebuilds the distilled tier AND finishes the raw convergence.
        strategy_store.fail.set(false);
        let repaired = rebuild_namespace_converged(&trajectory_store, &strategy_store, &key)
            .expect("the retry converges");
        assert_eq!(
            repaired.rows_deleted, 1,
            "the duplicate kept for exactly this reason is deleted once the rebuild committed"
        );
        assert!(
            !repaired.items.is_empty(),
            "…and the distilled tier the whole convergence exists to repair is populated"
        );
        assert_eq!(
            parquet_files(&traj_root).len(),
            1,
            "the raw layer converges on the retry, not before it"
        );
    }
}
