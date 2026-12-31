//! Draining the staged divergences, each taking the next `run_seq` of its (project, role, surface) partition.

use std::collections::HashMap;

use canon_model::{Divergence, ProjectId, RawRecord, RecordKind, RoleId};
use canon_store::git_tier::GitTier;
use canon_store::partition::{content_digest, expected_relative_path};
use canon_store::tier::{RawWrite, StoreError, Tier};

#[cfg(doc)]
use super::run_seq::promote_with_run_seq;
use super::{
    PromoteReport, Promoted, RecoveredCommit, RunSeqAssignment, STAGING_ID_KEY, Scope,
    committed_body, refuse, staged_in_scope, staging_candidate_id,
};

/// This divergence's `(project_id, role, surface)` run_seq-partition key
/// (module doc). `None` when it carries no `actor.role` at all: such a
/// record cannot be promoted under this scheme.
fn divergence_partition_key(record: &Divergence) -> Option<(ProjectId, RoleId, String)> {
    Some((
        record.project_id.clone(),
        record.envelope.actor.role.clone()?,
        record.scenario_id.surface_key(),
    ))
}

/// Promote the staged `Divergence` candidates in `scope`: `1 +
/// max(run_seq)` per `(project_id, role, surface)` over the committed
/// tier, the `staging_id` recovery [`promote_with_run_seq`] has, and a
/// refusal (never consuming a `run_seq`) for a candidate with no
/// derivable partition key.
pub(crate) fn promote_divergences(
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    let (staged, malformed) = staged_in_scope(staging, RecordKind::Divergence, scope)?;
    report.refused.extend(malformed);

    // History, not just the ledger: an archived divergence still owns its
    // `run_seq`, and a retried promotion whose commit was archived since
    // is still recovered rather than appended again (0.23 D2). The whole
    // history: the `(project_id, role, surface)` partition spans scenarios,
    // and divergences are few (module doc).
    let committed_read = committed.read_history(RecordKind::Divergence)?;
    let mut next_seq: HashMap<(ProjectId, RoleId, String), u64> = HashMap::new();
    let mut already_committed: HashMap<String, RecoveredCommit> = HashMap::new();
    for raw in &committed_read.records {
        let Ok(record) = serde_json::from_value::<Divergence>(raw.0.clone()) else {
            continue;
        };
        let Some(key) = divergence_partition_key(&record) else {
            continue;
        };
        let seq = record.run_seq.get();
        let slot = next_seq.entry(key).or_insert(0);
        *slot = (*slot).max(seq);

        let Some(staging_id) = raw
            .0
            .get(STAGING_ID_KEY)
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if already_committed
            .get(staging_id)
            .is_some_and(|existing| existing.run_seq <= seq)
        {
            continue;
        }
        let target =
            expected_relative_path(RecordKind::Divergence, &raw.0).map_err(StoreError::Layout)?;
        already_committed.insert(
            staging_id.to_string(),
            RecoveredCommit {
                run_seq: seq,
                target,
            },
        );
    }

    let mut candidates: Vec<(Divergence, RawRecord)> = Vec::new();
    for raw in staged {
        match serde_json::from_value::<Divergence>(raw.0.clone()) {
            Ok(record) => candidates.push((record, raw)),
            Err(e) => report.refused.push(refuse(
                "<staging>",
                format!(
                    "candidate re-parse failed after passing the staging read's own validation: {e}"
                ),
            )),
        }
    }
    candidates.sort_by_cached_key(|(record, raw)| {
        (
            record.project_id.clone(),
            record.scenario_id.clone(),
            record.round,
            content_digest(&raw.0),
        )
    });

    for (record, raw) in candidates {
        let subject = record.scenario_id.to_string();
        let Some(key) = divergence_partition_key(&record) else {
            report.refused.push(refuse(subject, "no derivable (project_id, role, surface) run_seq partition key: candidate carries no `actor.role`"));
            continue;
        };
        let staging_id = staging_candidate_id(&raw.0);
        let staging_relative =
            expected_relative_path(RecordKind::Divergence, &raw.0).map_err(StoreError::Layout)?;

        if let Some(existing) = already_committed.get(&staging_id) {
            if !dry_run {
                std::fs::remove_file(staging.root().join(&staging_relative))?;
            }
            report.recovered.push(Promoted {
                kind: RecordKind::Divergence,
                assigned: Some(RunSeqAssignment {
                    role: key.1,
                    surface: key.2,
                    run_seq: existing.run_seq,
                }),
                target: existing.target.clone(),
            });
            continue;
        }

        let seq = {
            let slot = next_seq.entry(key.clone()).or_insert(0);
            *slot += 1;
            *slot
        };
        let body = committed_body(RecordKind::Divergence, &raw.0, seq, &staging_id)?;
        let target =
            expected_relative_path(RecordKind::Divergence, &body).map_err(StoreError::Layout)?;
        if !dry_run {
            committed.write(&RawWrite(RawRecord(body)))?;
            std::fs::remove_file(staging.root().join(&staging_relative))?;
        }
        report.promoted.push(Promoted {
            kind: RecordKind::Divergence,
            assigned: Some(RunSeqAssignment {
                role: key.1,
                surface: key.2,
                run_seq: seq,
            }),
            target,
        });
    }
    Ok(())
}
