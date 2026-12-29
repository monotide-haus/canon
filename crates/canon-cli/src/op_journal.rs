//! Unified crash-safe operation journal for non-migrate `preservation_event` emitters
//! and multi-output approval writes (0.58b F4 & F6).
//!
//! Every emitter (`canon policy approve`, `canon briefs approve` with policy co-approval,
//! `canon evidence add` with risk approval, `canon strategies promote`, `canon strategies rollback`)
//! and `canon gate promote` runs under `PLAN_LOCK` (`Holds::Always`) and follows the
//! 4-step protocol:
//! - Step 0 (`reconcile_ops`): scan `.canon/migrate/ops/`, `.canon/ledger/_staging/kind=preservation_event/`,
//!   and `.canon/ledger/kind=preservation_event/` before any no-op check or new write; replay
//!   partial multi-output crashes from self-contained target payloads, promote pending events,
//!   discard orphaned staged events, or fail closed with `PLAN_STALE` (`JOURNAL_MISMATCH`).
//! - Step 1 (`stage`): check `--idempotency-key` against promoted events; otherwise stage the
//!   `preservation_event` and `write_atomic` the complete self-contained op-journal manifest.
//! - Step 2 (`apply`): write every durable target via `write_atomic` (with ancestor `sync_dir`)
//!   or parquet strategy lifecycle update.
//! - Step 3 (`commit`): promote the staged `preservation_event` and durably remove the staged
//!   copy and `.canon/migrate/ops/<operation_id>.json`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_learn::{ParquetStrategyStore, StrategyId, StrategyLifecycle, StrategyStore as _};
use canon_model::layout::{name, Component};
use canon_model::{PreservationEvent, RawRecord, RecordKind};
use canon_store::git_tier::GitTier;
use canon_store::storage::LEDGER_ROOT;
use canon_store::tier::{RawWrite, Tier as _, TierQuery};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cli_error::CliError;

pub const OPS_DIR_REL: &str = ".canon/migrate/ops";
pub const STAGING_PRESERVATION_DIR_REL: &str = ".canon/ledger/_staging/kind=preservation_event";
pub const ABSENT_FINGERPRINT: &str = "absent";

/// Generate a fresh operation ULID for a journaled write.
pub fn new_operation_id() -> String {
    ulid::Ulid::new().to_string()
}

/// Compute `sha256:<hex>` over `bytes`.
pub fn sha256_prefixed(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// Fingerprint a file on disk: `"absent"` if `NotFound`, otherwise `"sha256:<hex>"`.
pub fn file_fingerprint(path: &Path) -> std::io::Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(sha256_prefixed(&bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Ok(ABSENT_FINGERPRINT.to_string())
        }
        Err(err) => Err(err),
    }
}

/// Self-contained replay target recorded inside `.canon/migrate/ops/<operation_id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpTarget {
    File {
        rel_path: String,
        before_sha256: String,
        after_sha256: String,
        payload_base64: String,
    },
    StrategyLifecycle {
        strategies_root_rel: String,
        strategy_id: String,
        before_lifecycle: String,
        after_lifecycle: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        demotion: Option<Box<canon_learn::DemotionEvidence>>,
    },
}

impl OpTarget {
    /// Construct a `File` target by reading its current before-state from disk.
    pub fn file(repo: &Path, rel_path: impl Into<String>, bytes: &[u8]) -> std::io::Result<Self> {
        let rel_path = rel_path.into();
        let before_sha256 = file_fingerprint(&repo.join(&rel_path))?;
        let after_sha256 = sha256_prefixed(bytes);
        Ok(Self::File {
            rel_path,
            before_sha256,
            after_sha256,
            payload_base64: BASE64_STANDARD.encode(bytes),
        })
    }

    /// Construct a `StrategyLifecycle` target.
    pub fn strategy_lifecycle(
        strategies_root_rel: impl Into<String>,
        strategy_id: &StrategyId,
        before: StrategyLifecycle,
        after: StrategyLifecycle,
    ) -> Self {
        Self::strategy_lifecycle_with_demotion(
            strategies_root_rel,
            strategy_id,
            before,
            after,
            None,
        )
    }

    /// Construct a `StrategyLifecycle` target that optionally marks demotion evidence atomically inside Step 2.
    pub fn strategy_lifecycle_with_demotion(
        strategies_root_rel: impl Into<String>,
        strategy_id: &StrategyId,
        before: StrategyLifecycle,
        after: StrategyLifecycle,
        demotion: Option<canon_learn::DemotionEvidence>,
    ) -> Self {
        Self::StrategyLifecycle {
            strategies_root_rel: strategies_root_rel.into(),
            strategy_id: strategy_id.to_string(),
            before_lifecycle: lifecycle_to_str(before).to_string(),
            after_lifecycle: lifecycle_to_str(after).to_string(),
            demotion: demotion.map(Box::new),
        }
    }
}

/// Self-contained crash-recovery journal for one operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpJournal {
    pub schema: u32,
    pub operation_id: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    pub targets: Vec<OpTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged_event_rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_body: Option<serde_json::Value>,
}

impl OpJournal {
    /// Create a new journal for `command`, sealing `event` (when present) into `event_body`.
    pub fn new(
        operation_id: impl Into<String>,
        command: impl Into<String>,
        idempotency_key: Option<String>,
        targets: Vec<OpTarget>,
        event: Option<&PreservationEvent>,
    ) -> Result<Self, OpJournalError> {
        let operation_id = operation_id.into();
        let (staged_event_rel_path, event_body) = match event {
            Some(ev) => {
                let mut body = serde_json::to_value(ev)
                    .map_err(|e| OpJournalError::Serialize(e.to_string()))?;
                canon_store::seal_record(RecordKind::PreservationEvent, &mut body)
                    .map_err(|e| OpJournalError::Store(e.to_string()))?;
                (
                    Some(format!(
                        "{STAGING_PRESERVATION_DIR_REL}/{operation_id}.json"
                    )),
                    Some(body),
                )
            }
            None => (None, None),
        };
        Ok(Self {
            schema: 1,
            operation_id,
            command: command.into(),
            idempotency_key,
            targets,
            staged_event_rel_path,
            event_body,
        })
    }

    pub fn journal_path(&self, repo: &Path) -> PathBuf {
        repo.join(OPS_DIR_REL)
            .join(format!("{}.json", self.operation_id))
    }
}

/// Summary of Step 0 crash reconciliation.
#[derive(Debug, Default)]
pub struct ReconcileSummary {
    pub replayed: usize,
    pub promoted: usize,
    pub cleaned: usize,
    pub warnings: Vec<String>,
}

/// Errors raised by the unified operation journal.
#[derive(Debug, thiserror::Error)]
pub enum OpJournalError {
    #[error("op-journal mismatch for operation `{operation_id}`: {detail}")]
    JournalMismatch {
        operation_id: String,
        detail: String,
    },
    #[error("op-journal I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("op-journal store error: {0}")]
    Store(String),
    #[error("op-journal serialization error: {0}")]
    Serialize(String),
    #[error("injected crash stop at `{0}`")]
    InjectedStop(String),
}

impl OpJournalError {
    pub fn into_cli_error(self) -> CliError {
        match self {
            OpJournalError::JournalMismatch {
                operation_id,
                detail,
            } => crate::cli_error::refused(
                "PLAN_STALE",
                format!(
                    "unfinished operation journal `{operation_id}` does not match disk state: {detail}"
                ),
            )
            .reason("JOURNAL_MISMATCH")
            .hint(atip::Hint::text(
                crate::served::operators("inspect the unexpected changes under `.canon/` or `.canon/migrate/ops/` before retrying"),
            )),
            other => crate::cli_error::failed("WRITE_FAILED", other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetState {
    MatchesBefore,
    MatchesAfter,
    MatchesBoth,
    Mismatch,
}

impl TargetState {
    fn matches_after(self) -> bool {
        matches!(self, Self::MatchesAfter | Self::MatchesBoth)
    }
}

fn lifecycle_to_str(lc: StrategyLifecycle) -> &'static str {
    match lc {
        StrategyLifecycle::Quarantined => "quarantined",
        StrategyLifecycle::Active => "active",
        StrategyLifecycle::RolledBack => "rolled_back",
        StrategyLifecycle::Rejected => "rejected",
    }
}

fn parse_lifecycle(s: &str) -> Result<StrategyLifecycle, OpJournalError> {
    match s {
        "quarantined" => Ok(StrategyLifecycle::Quarantined),
        "active" => Ok(StrategyLifecycle::Active),
        "rolled_back" => Ok(StrategyLifecycle::RolledBack),
        "rejected" => Ok(StrategyLifecycle::Rejected),
        other => Err(OpJournalError::Serialize(format!(
            "unknown strategy lifecycle `{other}`"
        ))),
    }
}

fn inspect_target(repo: &Path, target: &OpTarget) -> Result<(TargetState, String), OpJournalError> {
    match target {
        OpTarget::File {
            rel_path,
            before_sha256,
            after_sha256,
            ..
        } => {
            let current = file_fingerprint(&repo.join(rel_path))?;
            if current == *before_sha256 && current == *after_sha256 {
                Ok((
                    TargetState::MatchesBoth,
                    format!("{rel_path} == before/after"),
                ))
            } else if current == *before_sha256 {
                Ok((TargetState::MatchesBefore, format!("{rel_path} == before")))
            } else if current == *after_sha256 {
                Ok((TargetState::MatchesAfter, format!("{rel_path} == after")))
            } else {
                Ok((
                    TargetState::Mismatch,
                    format!(
                        "`{rel_path}` has fingerprint `{current}`, matching neither before (`{before_sha256}`) nor after (`{after_sha256}`)"
                    ),
                ))
            }
        }
        OpTarget::StrategyLifecycle {
            strategies_root_rel,
            strategy_id,
            before_lifecycle,
            after_lifecycle,
            demotion,
        } => {
            let id =
                StrategyId::parse(strategy_id).map_err(|e| OpJournalError::Store(e.to_string()))?;
            let store = ParquetStrategyStore::open(repo.join(strategies_root_rel));
            let found = store
                .find_by_id(&id)
                .map_err(|e| OpJournalError::Store(e.to_string()))?;
            let current = found.as_ref().map_or("none", |item| {
                item.lifecycle.map_or("active", lifecycle_to_str)
            });
            let demotion_applied =
                demotion.is_none() || found.as_ref().is_some_and(|item| item.demotion.is_some());
            if current == before_lifecycle && current == after_lifecycle && demotion_applied {
                Ok((
                    TargetState::MatchesBoth,
                    format!("{strategy_id} == before/after"),
                ))
            } else if current == before_lifecycle {
                Ok((
                    TargetState::MatchesBefore,
                    format!("{strategy_id} == before"),
                ))
            } else if current == after_lifecycle && demotion_applied {
                Ok((TargetState::MatchesAfter, format!("{strategy_id} == after")))
            } else {
                Ok((
                    TargetState::Mismatch,
                    format!(
                        "strategy `{strategy_id}` lifecycle is `{current}`, matching neither `{before_lifecycle}` nor `{after_lifecycle}`"
                    ),
                ))
            }
        }
    }
}

fn apply_target(repo: &Path, target: &OpTarget) -> Result<(), OpJournalError> {
    match target {
        OpTarget::File {
            rel_path,
            payload_base64,
            ..
        } => {
            let bytes = BASE64_STANDARD
                .decode(payload_base64)
                .map_err(|e| OpJournalError::Serialize(e.to_string()))?;
            canon_store::write_atomic(&repo.join(rel_path), &bytes)?;
            Ok(())
        }
        OpTarget::StrategyLifecycle {
            strategies_root_rel,
            strategy_id,
            after_lifecycle,
            demotion,
            ..
        } => {
            let id =
                StrategyId::parse(strategy_id).map_err(|e| OpJournalError::Store(e.to_string()))?;
            let lc = parse_lifecycle(after_lifecycle)?;
            let store = ParquetStrategyStore::open(repo.join(strategies_root_rel));
            if let Some(evidence) = demotion {
                store
                    .mark_demoted(&id, (**evidence).clone())
                    .map_err(|e| OpJournalError::Store(e.to_string()))?;
            }
            store
                .set_lifecycle(&id, lc)
                .map_err(|e| OpJournalError::Store(e.to_string()))?;
            Ok(())
        }
    }
}

fn promoted_preservation_events(repo: &Path) -> Vec<PreservationEvent> {
    let ledger = repo.join(LEDGER_ROOT);
    let Ok(read) = GitTier::new(&ledger).read(&TierQuery::kind(RecordKind::PreservationEvent))
    else {
        return Vec::new();
    };
    read.records
        .into_iter()
        .filter_map(|raw| serde_json::from_value::<PreservationEvent>(raw.0).ok())
        .collect()
}

/// Whether the ledger holds the preservation event of `operation_id`. A record's file is named by its operation, so only
/// the files of that name are opened: a call with nothing to recover opens no migration record (#374).
fn is_promoted(repo: &Path, operation_id: &str) -> bool {
    let own = name(&[Component::Id(operation_id.to_ascii_lowercase())], "").key;
    GitTier::new(repo.join(LEDGER_ROOT))
        .record_names(RecordKind::PreservationEvent)
        .and_then(|names| names.read(|key| key == own))
        .is_ok_and(|read| {
            read.records
                .iter()
                .any(|raw| raw.0["operation_id"] == operation_id)
        })
}

/// Find an already-promoted `preservation_event` with `idempotency_key` (Step 1).
pub fn find_by_idempotency_key(repo: &Path, key: &str) -> Option<PreservationEvent> {
    promoted_preservation_events(repo)
        .into_iter()
        .find(|ev| ev.idempotency_key.as_deref() == Some(key))
}

fn promote_event_body(repo: &Path, body: &serde_json::Value) -> Result<(), OpJournalError> {
    let tier = GitTier::new(repo.join(LEDGER_ROOT));
    match tier.write(&RawWrite(RawRecord(body.clone()))) {
        Ok(_) => Ok(()),
        Err(canon_store::tier::StoreError::KeyConflict { .. }) => {
            // Identical record already present — idempotent on crash recovery.
            Ok(())
        }
        Err(err) => Err(OpJournalError::Store(err.to_string())),
    }
}

fn remove_if_exists_durable(path: &Path) -> Result<(), OpJournalError> {
    match canon_store::atomic::remove_file_durable(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(OpJournalError::Io(err)),
    }
}

/// Whether an operation of `command` stopped and [`reconcile_ops`] has not run over it since.
pub(crate) fn is_left(repo: &Path, command: &str) -> bool {
    std::fs::read_dir(repo.join(OPS_DIR_REL))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            std::fs::read(entry.path())
                .ok()
                .and_then(|bytes| serde_json::from_slice::<OpJournal>(&bytes).ok())
                .is_some_and(|journal| journal.command == command)
        })
}

/// Step 0: Reconcile any unfinished op-journals and staged preservation events before
/// checking idempotency or starting a new write.
pub fn reconcile_ops(repo: &Path) -> Result<ReconcileSummary, OpJournalError> {
    let mut summary = ReconcileSummary::default();
    let mut seen_op_ids = BTreeSet::new();

    let ops_dir = repo.join(OPS_DIR_REL);
    if ops_dir.is_dir() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&ops_dir)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        entries.sort();

        for journal_path in entries {
            let bytes = std::fs::read(&journal_path)?;
            let journal: OpJournal =
                serde_json::from_slice(&bytes).map_err(|e| OpJournalError::JournalMismatch {
                    operation_id: journal_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("unknown")
                        .to_string(),
                    detail: format!("corrupt op-journal JSON: {e}"),
                })?;
            seen_op_ids.insert(journal.operation_id.clone());

            let mut states = Vec::with_capacity(journal.targets.len());
            for target in &journal.targets {
                let (state, detail) = inspect_target(repo, target)?;
                if state == TargetState::Mismatch {
                    return Err(OpJournalError::JournalMismatch {
                        operation_id: journal.operation_id,
                        detail,
                    });
                }
                states.push(state);
            }

            let strictly_after = states
                .iter()
                .filter(|s| **s == TargetState::MatchesAfter)
                .count();
            let strictly_before = states
                .iter()
                .filter(|s| **s == TargetState::MatchesBefore)
                .count();
            let already_promoted = is_promoted(repo, &journal.operation_id);

            let staged_path = journal
                .staged_event_rel_path
                .as_ref()
                .map(|rel| repo.join(rel));

            if strictly_after > 0 && strictly_before == 0 {
                if already_promoted {
                    // Crash after promotion and before op-journal deletion: clean up without duplicating.
                    if let Some(p) = staged_path.as_deref() {
                        remove_if_exists_durable(p)?;
                    }
                    remove_if_exists_durable(&journal_path)?;
                    summary.cleaned += 1;
                } else {
                    if let Some(body) = journal.event_body.as_ref() {
                        promote_event_body(repo, body)?;
                        summary.promoted += 1;
                    }
                    if let Some(p) = staged_path.as_deref() {
                        remove_if_exists_durable(p)?;
                    }
                    remove_if_exists_durable(&journal_path)?;
                    summary.cleaned += 1;
                }
            } else if strictly_after > 0 && strictly_before > 0 {
                // Partial multi-output crash: replay remaining targets from self-contained payloads.
                for (target, state) in journal.targets.iter().zip(states.iter()) {
                    if *state == TargetState::MatchesBefore {
                        apply_target(repo, target)?;
                    }
                }
                // Re-verify all targets match `after` before promoting the event.
                for target in &journal.targets {
                    let (state, detail) = inspect_target(repo, target)?;
                    if !state.matches_after() {
                        return Err(OpJournalError::JournalMismatch {
                            operation_id: journal.operation_id,
                            detail: format!(
                                "target did not match after-state post-replay: {detail}"
                            ),
                        });
                    }
                }
                if !already_promoted {
                    if let Some(body) = journal.event_body.as_ref() {
                        promote_event_body(repo, body)?;
                        summary.promoted += 1;
                    }
                }
                if let Some(p) = staged_path.as_deref() {
                    remove_if_exists_durable(p)?;
                }
                remove_if_exists_durable(&journal_path)?;
                summary.replayed += 1;
                summary.cleaned += 1;
            } else {
                // No durable target moved past before-state.
                if already_promoted {
                    return Err(OpJournalError::JournalMismatch {
                        operation_id: journal.operation_id,
                        detail: "preservation_event is promoted but durable targets are still at before-state".to_string(),
                    });
                }
                if let Some(p) = staged_path.as_deref() {
                    remove_if_exists_durable(p)?;
                }
                remove_if_exists_durable(&journal_path)?;
                summary.warnings.push(format!(
                    "discarded orphaned op-journal `{}` with no durable outputs",
                    journal.operation_id
                ));
                summary.cleaned += 1;
            }
        }
    }

    // Clean any orphaned staged preservation_event files without an op-journal.
    let staging_dir = repo.join(STAGING_PRESERVATION_DIR_REL);
    if staging_dir.is_dir() {
        let mut staged: Vec<PathBuf> = std::fs::read_dir(&staging_dir)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        staged.sort();
        for path in staged {
            let op_id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            if seen_op_ids.contains(&op_id) {
                continue;
            }
            remove_if_exists_durable(&path)?;
            if !is_promoted(repo, &op_id) {
                summary.warnings.push(format!(
                    "discarded orphaned staged preservation_event `{op_id}` with no op-journal"
                ));
            }
            summary.cleaned += 1;
        }
    }

    Ok(summary)
}

#[cfg(debug_assertions)]
fn maybe_inject_stop(point: &str) -> Result<(), OpJournalError> {
    if std::env::var("CANON_TEST_FAIL_OP_AT").ok().as_deref() == Some(point) {
        return Err(OpJournalError::InjectedStop(point.to_string()));
    }
    Ok(())
}

#[cfg(not(debug_assertions))]
fn maybe_inject_stop(_point: &str) -> Result<(), OpJournalError> {
    Ok(())
}

/// Steps 1–3: Stage event + op-journal, apply all targets durably, promote event and delete op-journal.
pub fn execute_op(repo: &Path, journal: &OpJournal) -> Result<(), OpJournalError> {
    // Step 1: stage preservation_event (if any) and durably write op-journal.
    if let (Some(rel), Some(body)) = (
        journal.staged_event_rel_path.as_deref(),
        journal.event_body.as_ref(),
    ) {
        let mut bytes = serde_json::to_vec_pretty(body)
            .map_err(|e| OpJournalError::Serialize(e.to_string()))?;
        bytes.push(b'\n');
        canon_store::write_atomic(&repo.join(rel), &bytes)?;
    }
    let mut journal_bytes =
        serde_json::to_vec_pretty(journal).map_err(|e| OpJournalError::Serialize(e.to_string()))?;
    journal_bytes.push(b'\n');
    canon_store::write_atomic(&journal.journal_path(repo), &journal_bytes)?;
    maybe_inject_stop("after-stage")?;

    // Step 2: write all durable targets in order.
    for (idx, target) in journal.targets.iter().enumerate() {
        apply_target(repo, target)?;
        maybe_inject_stop(&format!("after-target-{idx}"))?;
    }

    // Step 3: promote preservation_event and durably clean staged copy + op-journal.
    if let Some(body) = journal.event_body.as_ref() {
        promote_event_body(repo, body)?;
    }
    maybe_inject_stop("after-promote")?;
    if let Some(rel) = journal.staged_event_rel_path.as_deref() {
        remove_if_exists_durable(&repo.join(rel))?;
    }
    remove_if_exists_durable(&journal.journal_path(repo))?;
    Ok(())
}
