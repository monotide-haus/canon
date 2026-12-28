//! What a `canon ingest-records` pass answers, and how it is printed.

use crate::json_out::Report;
use schemars::JsonSchema;
use serde::Serialize;

/// One registered adapter's contribution to this pass — mirrors
/// a per-adapter summary shape, generalized
/// with a `status` field so a `Records`-source read failure is a
/// visible, distinct outcome (module doc's "documented seam"), never
/// collapsed into the same zero-events shape an unconfigured
/// `Path`-source adapter reports.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactAdapterSummary {
    pub adapter_id: &'static str,
    /// `"path"` | `"records"` (mirrors [`ArtifactSourceKindNone`](canon_ingest::artifact_registry::ArtifactSourceKind)).
    pub source_kind: &'static str,
    /// `"read"` (this adapter's source was actually reached, whether
    /// or not it was configured/had records) | `"unavailable"` (a
    /// `Records`-source read failed before `parse` ever ran) |
    /// `"disabled"` (a `native_verdict: true` entry, S15 P4, whose
    /// `ArtifactSourceConfig::native_records` switch is off — never
    /// `"unavailable"`, which is reserved for a genuine read failure).
    pub status: &'static str,
    pub events_parsed: usize,
    pub malformed: usize,
    /// `Some(reason)` only when `status == "unavailable"`.
    pub unavailable_reason: Option<String>,
}

/// One regime showed trajectory this pass persisted.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersistedTrajectory {
    pub regime_key: String,
    pub verdict_count: usize,
    /// `true` when this write REPLACED this driver's own earlier
    /// derivation of the same logical verdict set in place
    /// ([`plan_trajectoryNone`](super::convergence::plan_trajectory)) rather than appending a new row — the
    /// upgrade path the module doc describes. Reported per row rather
    /// than as a second top-level counter, so the tally
    /// [`format_human`] prints can never desync from the rows it
    /// describes.
    pub superseded: bool,
}

/// One superseded copy the raw convergence KEPT rather than deleted,
/// because it carries an independently-written field the canonical row
/// does not (module doc, "The derivation key is NOT enough to authorize
/// that delete"). s42 (`close-the-open-loops`) re-review, `ReviewRuns`
/// finding 1.
///
/// A report, never a resolution. Both rows stay exactly as they are, so
/// `canon strategies promote` keeps reading the contradiction off
/// `query_by_regime_key` — which is the whole point: the alternative
/// this replaced silently deleted the loser and changed what the gate
/// saw.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConvergenceConflict {
    /// The namespace both rows sit under.
    pub regime_key: String,
    /// The row the smallest-id rule keeps
    /// ([`canonical_driver_rowNone`](super::convergence::canonical_driver_row)) — the one whose provenance the kept
    /// row was compared against.
    pub canonical_id: String,
    /// The superseded row that survived the delete. Still withheld from
    /// the distiller exactly as s41 left it: kept is not served.
    pub retained_id: String,
    /// Every claim `retained_id` makes that `canonical_id` does not,
    /// one line per disagreeing field in [`RowProvenanceNone`](super::convergence::RowProvenance)'s fixed field
    /// order ([`RowProvenance::claims_beyondNone`](super::convergence::RowProvenance::claims_beyond)). Never empty — an empty
    /// list IS the deletable case, and no conflict is constructed for it.
    pub claims: Vec<String>,
}

/// One `canon ingest-records` pass's outcome.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactIngestOutcome {
    /// A `--dry-run` preview: nothing was written; the counts are what a
    /// real pass would do (convergence of superseded copies is not previewed).
    pub dry_run: bool,
    pub adapters: Vec<ArtifactAdapterSummary>,
    pub verdicts_derived: usize,
    pub trajectories_persisted: Vec<PersistedTrajectory>,
    /// A trajectory whose `regime_key` role is not registered in this
    /// repo's `canon_learn::RoleRegistry` (`canon.yaml` `learn.roles`,
    /// or the built-in set) — skipped and counted (module doc's
    /// "documented seam"), never a fatal error for the rest of the
    /// batch.
    pub trajectories_skipped_unregistered_role: usize,
    /// A trajectory whose FULL identity (identity-shape version +
    /// `regime_key` + ordered `VerdictRow` contents + the rendered
    /// `task`/`context`) already matches a trajectory this exact
    /// `regime_key` holds ([`trajectory_content_digestNone`](super::identity::trajectory_content_digest)) — skipped and
    /// counted (module doc's write-time idempotence), never a
    /// double-write of an unchanged corpus. A row whose verdict set
    /// matches but whose TEXT does not is not this: it is superseded in
    /// place, see [`PersistedTrajectory::superseded`].
    pub trajectories_skipped_duplicate: usize,
    /// Raw `Trajectory` rows this pass DELETED as this driver's own
    /// superseded copies whose independently-written provenance the
    /// canonical row also carries ([`RawConvergence::deletableNone`](super::convergence::RawConvergence::deletable)) — s42
    /// (`close-the-open-loops`).
    ///
    /// Reported rather than left silent, on the same "reported, never
    /// silent" discipline every other degrade and skip in this outcome
    /// follows. It is the only counter here that names bytes that no
    /// longer exist, so an operator seeing it non-zero should read the
    /// module doc's account of what a deleted row makes unresolvable. It
    /// is non-zero at most ONCE per namespace per upgrade: a namespace a
    /// post-s38 canon produced on its own has no superseded copies to
    /// remove, and one converging pass empties an upgraded one of every
    /// copy it is allowed to remove — the rest are reported in
    /// [`ArtifactIngestOutcome::convergence_conflicts`] and never
    /// counted here.
    pub trajectories_converged_deleted: usize,
    /// Superseded copies this pass REFUSED to delete because they carry
    /// a `verdict_record` or `run_id` the canonical row does not — s42
    /// (`close-the-open-loops`) re-review (`ReviewRuns` finding 1). One
    /// entry per kept row, ordered by regime key then by the kept row's
    /// own id, so a repeat pass prints byte-identical lines.
    ///
    /// Empty for every store this driver produced on its own, and for
    /// every ordinary upgrade: the losing copies a pre-s38 pass appended
    /// were never marked and never attributed, so they claim nothing.
    /// A non-empty entry means two stored rows disagree about a fact
    /// `canon strategies promote` reads (module doc), and the disagreement is
    /// STANDING — it is re-reported every pass until an operator removes
    /// the row they judge wrong, because this driver will not pick for
    /// them.
    pub convergence_conflicts: Vec<ConvergenceConflict>,
    /// Sum of every regime's freshly-distilled `StrategyItem` count
    /// ([`NamespaceConvergence::itemsNone`](super::convergence::NamespaceConvergence::items)) — the count that actually lands
    /// in `stg_strategy_items`, i.e. what makes S9's `mart_role_memory`
    /// non-empty.
    pub strategy_items_rebuilt: usize,
    /// Trajectories whose covering verdict+reward was RESOLVED and
    /// written back in this same pass
    /// ([`canon_learn::RewardRegistry::compute_for_trajectory`] +
    /// [`canon_learn::mark_trajectory_verdict`]). Every freshly
    /// constructed `Trajectory` starts `VerdictOutcome::Pending` (S7
    /// design D2's two-phase reward-write model), and S7's promotion
    /// gates read `verdict_record.outcome`, NOT the raw `verdicts`
    /// list — so a trajectory left `Pending` is invisible to
    /// `OccurrencePromotionGate`/`CrnPromotionGate` and can never
    /// corroborate a promotion. This counter is what makes the
    /// artifact-ingest half of the flywheel observable.
    pub trajectories_marked: usize,
    /// Trajectories deliberately LEFT `Pending`: the role's own
    /// `RewardFn` resolved to [`VerdictOutcome::PendingNone`](canon_learn::VerdictOutcome::Pending), which
    /// `mark_trajectory_verdict` rejects outright
    /// ([`canon_learn::LearnError::CannotMarkVerdictPending`]) because
    /// `Pending` is the unset default, never a covering-verdict write.
    /// The `dev` role reaches this legitimately: `compute_dev_reward`'s
    /// additive triad stays `Pending` below a full `1.0` (a partial
    /// `pr-merged` + `ci-pass` without `no-rollback`), waiting for the
    /// S7 webhook receiver's no-rollback timer to resolve it. Counted,
    /// never an error.
    pub trajectories_left_pending: usize,
}

impl Report for ArtifactIngestOutcome {
    /// 3.0 (0.64): no `progressStore`, for nothing here reads or writes the progress database.
    const SCHEMA_VERSION: &'static str = "3.0";
}

/// Human-readable run summary — one line per adapter (its `status`
/// spelled out, never silently folded into a bare count), then the
/// verdict/persistence tallies.
pub fn format_human(outcome: &ArtifactIngestOutcome) -> String {
    let mut out = String::new();
    for adapter in &outcome.adapters {
        match adapter.status {
            "read" => out.push_str(&format!(
                "{} ({}): {} event(s) parsed, {} malformed\n",
                adapter.adapter_id, adapter.source_kind, adapter.events_parsed, adapter.malformed
            )),
            "disabled" => out.push_str(&format!(
                "{} ({}): disabled — artifacts.native_records is off\n",
                adapter.adapter_id, adapter.source_kind
            )),
            _ => out.push_str(&format!(
                "{} ({}): records source unavailable — {}\n",
                adapter.adapter_id,
                adapter.source_kind,
                adapter
                    .unavailable_reason
                    .as_deref()
                    .unwrap_or("unknown reason")
            )),
        }
    }
    out.push_str(&format!("verdicts derived: {}\n", outcome.verdicts_derived));
    let verb = if outcome.dry_run {
        "would be persisted"
    } else {
        "persisted"
    };
    out.push_str(&format!(
        "trajectories {verb}: {}\n",
        outcome.trajectories_persisted.len()
    ));
    for trajectory in &outcome.trajectories_persisted {
        let how = if trajectory.superseded {
            ", superseded in place"
        } else {
            ""
        };
        out.push_str(&format!(
            "  - {} ({} verdict(s){how})\n",
            trajectory.regime_key, trajectory.verdict_count
        ));
    }
    // Derived from the rows above rather than carried as its own
    // counter, so the tally and the list it summarizes cannot disagree.
    let superseded = outcome
        .trajectories_persisted
        .iter()
        .filter(|t| t.superseded)
        .count();
    out.push_str(&format!(
        "trajectories superseded (re-derived onto the existing row): {superseded}\n"
    ));
    out.push_str(&format!(
        "trajectories skipped (unregistered role): {}\n",
        outcome.trajectories_skipped_unregistered_role
    ));
    out.push_str(&format!(
        "trajectories skipped (duplicate, already persisted): {}\n",
        outcome.trajectories_skipped_duplicate
    ));
    out.push_str(&format!(
        "trajectories deleted (superseded copies converged): {}\n",
        outcome.trajectories_converged_deleted
    ));
    out.push_str(&format!(
        "trajectories retained (superseded copy carrying provenance the canonical row does not): {}\n",
        outcome.convergence_conflicts.len()
    ));
    // Every kept conflict is named in full, never summarized to a count:
    // the operator has to know WHICH rows disagree and about WHAT before
    // they can decide which one is wrong, and this driver deliberately
    // will not decide for them (module doc). One line per disagreeing
    // field, so a row conflicting on both prints both.
    for conflict in &outcome.convergence_conflicts {
        for claim in &conflict.claims {
            out.push_str(&format!(
                "  - {} row {} records {}\n",
                conflict.regime_key, conflict.retained_id, claim
            ));
        }
        out.push_str(&format!(
            "    kept beside canonical row {} and withheld from the distiller; remove the row you judge wrong to converge it\n",
            conflict.canonical_id
        ));
    }
    out.push_str(&format!(
        "strategy items rebuilt (distilled): {}\n",
        outcome.strategy_items_rebuilt
    ));
    out.push_str(&format!(
        "trajectories marked (covering verdict resolved): {}\n",
        outcome.trajectories_marked
    ));
    out.push_str(&format!(
        "trajectories left pending (awaiting a covering signal): {}\n",
        outcome.trajectories_left_pending
    ));
    out
}

/// `--json`: the full outcome, machine-readable.
pub fn format_json(outcome: &ArtifactIngestOutcome) -> String {
    serde_json::to_string_pretty(outcome).expect("ArtifactIngestOutcome always serializes")
}
