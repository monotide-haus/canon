//! Draining the staged evidence, each record taking the next `run_seq` of its (role, surface) partition.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use canon_model::{EvidenceRecord, RawRecord, RecordKind, RoleId, ScenarioId};
use canon_store::evidence_files::{FieldText, file_of};
use canon_store::git_tier::GitTier;
use canon_store::partition::content_digest;
use canon_store::tier::{RawWrite, StoreError, StoredRecord, Tier};

#[cfg(doc)]
use super::StagedAssignment;
#[cfg(doc)]
use super::verbatim::promote_verbatim;
use super::{
    PromoteReport, Promoted, RecoveredCommit, Refused, RunSeqAssignment, STAGING_ID_KEY, Scope,
    committed_body, numbered_partition, partition_key, refuse, staged_in_scope,
    staging_candidate_id, subject_of,
};

/// Promote the staged `EvidenceRecord`s in `scope`, assigning each the
/// monotonic per-`(role, surface)` `run_seq` it has none of until now
/// ([`StagedAssignment::RunSeqPerRoleSurface`]).
///
/// Hardcoded to `EvidenceRecord`, and honestly so: the partition key it
/// assigns within is read off that concrete type's own
/// `scenario_id`/`task_id`/`actor.role` fields, so this is not a
/// generic function with one caller — it is the one kind whose identity
/// promotion mints.
///
/// This path does NOT share [`promote_verbatim`]'s s43 recovery defect,
/// and the difference is structural rather than lucky. It recognizes
/// its own interrupted work by looking up a candidate's
/// [`STAGING_ID_KEY`] in an index built from `committed.read()` — a
/// full layout + `validate_body` pass — so an entry in that index is by
/// construction a record a consumer can read back. A truncated,
/// misfiled, or directory-shaped target never enters it, and the retry
/// therefore promotes afresh instead of draining staging against
/// something unreadable. No `Path::exists` appears on this path at all;
/// staging is removed only after this call's own successful
/// `committed.write`, or after a VALIDATED prior commit was found.
pub(crate) fn promote_with_run_seq(
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    let paths = match scope {
        Scope::All => staging.evidence_paths()?,
        Scope::One(relative) => vec![relative.to_path_buf()],
    };
    // Malformed/misfiled staging candidates never reach run_seq
    // assignment at all (module doc's re-validation guarantee), nor does
    // any other record of their file.
    let mut files: Vec<StagedFile> = Vec::with_capacity(paths.len());
    for relative in paths {
        let (staged, mut refused) =
            staged_in_scope(staging, RecordKind::Evidence, Scope::One(&relative))?;
        let mut candidates = Vec::with_capacity(staged.len());
        for raw in staged {
            match candidate_of(raw) {
                Ok(candidate) => candidates.push(candidate),
                Err(refusal) => refused.push(refusal),
            }
        }
        if refused.is_empty() {
            files.push(StagedFile {
                relative,
                candidates,
            });
        }
        report.refused.extend(refused);
    }
    if files.is_empty() {
        return Ok(());
    }

    let mut index = EvidenceIndex::read(committed)?;
    index.cover(
        files
            .iter()
            .flat_map(|file| &file.candidates)
            .map(|candidate| (&candidate.partition, &candidate.record)),
    )?;
    for (file, plan) in files.iter().zip(plan_evidence(&files, &mut index)?) {
        if !dry_run {
            if !plan.bodies.is_empty() {
                let writes: Vec<RawWrite> = plan
                    .bodies
                    .into_iter()
                    .map(|body| RawWrite(RawRecord(body)))
                    .collect();
                let writes: Vec<&dyn StoredRecord> = writes
                    .iter()
                    .map(|write| write as &dyn StoredRecord)
                    .collect();
                committed.write_batch(&writes)?;
            }
            // The window (module doc): if this removal does not land, the
            // records above are committed and the staging file survives. A
            // retry then finds each `staging_id` in `already_committed` and
            // takes the recovery branch instead of promoting again.
            std::fs::remove_file(staging.root().join(&file.relative))?;
        }
        report.promoted.extend(plan.promoted);
        report.recovered.extend(plan.recovered);
    }
    Ok(())
}

/// One staged evidence record that promotion takes.
struct Candidate {
    record: EvidenceRecord,
    raw: RawRecord,
    partition: (RoleId, String),
}

/// One staged evidence file, all of whose records promotion takes.
struct StagedFile {
    relative: PathBuf,
    candidates: Vec<Candidate>,
}

/// What becomes of one [`StagedFile`]: the bodies of its ledger file, and the report of each record.
#[derive(Default)]
struct FilePlan {
    bodies: Vec<serde_json::Value>,
    promoted: Vec<Promoted>,
    recovered: Vec<Promoted>,
}

fn candidate_of(raw: RawRecord) -> Result<Candidate, Refused> {
    let record: EvidenceRecord = <EvidenceRecord as serde::Deserialize>::deserialize(&raw.0)
        .map_err(|e| {
            // Unreachable in practice — the staging read already
            // validated this exact JSON as an EvidenceRecord — but §7
            // forbids assuming that instead of handling it.
            refuse(
                "<staging>",
                format!(
                    "candidate re-parse failed after passing the staging read's own validation: {e}"
                ),
            )
        })?;
    let Some(partition) = partition_key(&record) else {
        return Err(refuse(subject_of(&record), NO_PARTITION));
    };
    Ok(Candidate {
        record,
        raw,
        partition,
    })
}

/// The refusal of an evidence record promotion cannot number.
pub(crate) const NO_PARTITION: &str = "no derivable (role, surface) run_seq partition key: record carries no `actor.role`, or neither a `scenario_id` nor a `task_id`";

/// Number the candidates of `files` and find those an earlier call committed. The order is the records', not the files': the same
/// staging set gets the same `run_seq`s every run.
fn plan_evidence(
    files: &[StagedFile],
    index: &mut EvidenceIndex<'_>,
) -> Result<Vec<FilePlan>, StoreError> {
    let mut order: Vec<(usize, &Candidate)> = files
        .iter()
        .enumerate()
        .flat_map(|(file, staged)| {
            staged
                .candidates
                .iter()
                .map(move |candidate| (file, candidate))
        })
        .collect();
    order.sort_by_cached_key(|(_, candidate)| {
        (
            subject_of(&candidate.record),
            canon_model::layout::components(RecordKind::Evidence, &candidate.raw.0)
                .unwrap_or_default(),
            content_digest(&candidate.raw.0),
        )
    });

    let mut plans: Vec<FilePlan> = Vec::new();
    plans.resize_with(files.len(), FilePlan::default);
    let mut numbered: HashSet<String> = HashSet::with_capacity(order.len());
    for (file, candidate) in order {
        let plan = &mut plans[file];
        let (role, surface) = candidate.partition.clone();
        // The identity this candidate would be (or already was) committed
        // under — computed from the STAGED body, the only artifact a retry
        // after an interrupted call still has (module doc).
        let staging_id = staging_candidate_id(&candidate.raw.0);
        if let Some(existing) = index.already_committed.get(&staging_id) {
            // This exact attestation is already in the append-only
            // committed ledger: an earlier call wrote it and did not get
            // to remove the staging source. Completing that call means
            // draining staging — NOT writing a second copy, and NOT
            // consuming a `run_seq`, which would also shift every later
            // candidate in this batch.
            plan.recovered.push(Promoted {
                kind: RecordKind::Evidence,
                assigned: Some(RunSeqAssignment {
                    role,
                    surface,
                    run_seq: existing.run_seq,
                }),
                target: existing.target.clone(),
            });
            continue;
        }
        if !numbered.insert(staging_id.clone()) {
            // the same record staged in two files counts once
            continue;
        }
        let slot = index
            .next_seq
            .entry(candidate.partition.clone())
            .or_insert(0);
        *slot += 1;
        plan.bodies.push(committed_body(
            RecordKind::Evidence,
            &candidate.raw.0,
            *slot,
            &staging_id,
        )?);
        plan.promoted.push(Promoted {
            kind: RecordKind::Evidence,
            assigned: Some(RunSeqAssignment {
                role,
                surface,
                run_seq: *slot,
            }),
            target: PathBuf::new(),
        });
    }
    for plan in plans.iter_mut().filter(|plan| !plan.bodies.is_empty()) {
        let (target, _) = file_of(&plan.bodies).map_err(StoreError::Layout)?;
        for promoted in &mut plan.promoted {
            promoted.target.clone_from(&target);
        }
    }
    Ok(plans)
}

/// What promotion reads off the committed evidence history: the highest
/// `run_seq` per partition, and every committed attestation by the
/// `staging_id` it was promoted under.
///
/// `1 + max(run_seq)` per (role, surface), over the committed records
/// (parity.py `_next_run_seq`) — `next_seq` holds the HIGHEST run_seq
/// assigned so far per key; each successful promotion bumps it by exactly
/// one, so N candidates for the same key get N distinct sequential values
/// without re-scanning disk per candidate. The recovery index reads the
/// archive too: a committed attestation that a newer version archived is
/// still "already committed" (0.23 D2).
///
/// The ledger is read whole; of the archive, [`Self::cover`] reads what the
/// candidates stand on (module doc, #374).
#[derive(Debug)]
pub(crate) struct EvidenceIndex<'a> {
    committed: &'a GitTier,
    pub(crate) next_seq: HashMap<(RoleId, String), u64>,
    already_committed: HashMap<String, RecoveredCommit>,
    /// The partitions whose highest `run_seq` `next_seq` is known to hold.
    numbered: HashSet<(RoleId, String)>,
}

impl<'a> EvidenceIndex<'a> {
    pub(crate) fn read(committed: &'a GitTier) -> Result<Self, StoreError> {
        let mut index = Self {
            committed,
            next_seq: HashMap::new(),
            already_committed: HashMap::new(),
            numbered: HashSet::new(),
        };
        // a tier with an outline of its files says each partition's highest number without a record being opened; the
        // records a candidate stands on are then read by [`Self::cover`], the ledger's too
        let told = committed.evidence_numbering(|line| {
            let Some(key) = numbered_partition(line.role, line.scenario_id, line.task_id) else {
                return;
            };
            let slot = index.next_seq.entry(key).or_insert(0);
            *slot = (*slot).max(line.run_seq);
        })?;
        let clean = if let Some(clean) = told {
            clean
        } else {
            let (records, violations) = committed.read_located(RecordKind::Evidence)?;
            index.add(&records);
            violations.is_empty()
        };
        // A ledger record that does not read may be the one that holds a
        // partition's highest number, so nothing is taken from the ledger's
        // maxima then.
        if clean {
            index.numbered = index.next_seq.keys().cloned().collect();
        }
        Ok(index)
    }

    /// Read what of the archive the candidates stand on, in one pass: the
    /// versions of each one's own scenario or task, and, for a partition the
    /// ledger does not answer for, every record that can be of it.
    pub(crate) fn cover<'c>(
        &mut self,
        candidates: impl IntoIterator<Item = (&'c (RoleId, String), &'c EvidenceRecord)>,
    ) -> Result<(), StoreError> {
        let mut scenarios: HashSet<&str> = HashSet::new();
        let mut tasks: HashSet<String> = HashSet::new();
        let mut surfaces: HashSet<&str> = HashSet::new();
        let mut partitions: Vec<&(RoleId, String)> = Vec::new();
        for (partition, record) in candidates {
            scenarios.extend(record.scenario_id.as_ref().map(ScenarioId::as_str));
            tasks.extend(record.task_id.as_ref().map(ToString::to_string));
            if !self.numbered.contains(partition) {
                surfaces.insert(partition.1.as_str());
                partitions.push(partition);
            }
        }
        let (scenario_id, task_id) = (FieldText::new("scenario_id"), FieldText::new("task_id"));
        let of_scenario = |id: &str| {
            scenarios.contains(id)
                || (!surfaces.is_empty()
                    && ScenarioId::parse(id)
                        .is_ok_and(|id| surfaces.contains(id.surface_key().as_str())))
        };
        // a task's change is its surface when it names no scenario
        let of_task = |id: &str| {
            tasks.contains(id)
                || surfaces.contains(id.split_once('#').map_or(id, |(change, _)| change))
        };
        let (found, _violations) = self.committed.evidence_named(
            &|task, scenario| scenario.is_some_and(of_scenario) || task.is_some_and(of_task),
            &|line| scenario_id.values(line).any(of_scenario) || task_id.values(line).any(of_task),
        )?;
        self.add(&found);
        self.numbered.extend(partitions.into_iter().cloned());
        Ok(())
    }

    /// The SAME pass indexes each committed record's partition maximum and
    /// the `staging_id` it was promoted under (module doc's recovery
    /// section), so the per-candidate loop can recognize an attestation an
    /// interrupted earlier call already committed instead of appending it a
    /// second time. Adding a record twice changes nothing.
    fn add(&mut self, records: &[(PathBuf, Arc<RawRecord>)]) {
        for (path, raw) in records {
            let Ok(record) = <EvidenceRecord as serde::Deserialize>::deserialize(&raw.0) else {
                continue;
            };
            let Some(key) = partition_key(&record) else {
                continue;
            };
            let Some(seq) = raw.0.get("run_seq").and_then(serde_json::Value::as_u64) else {
                continue;
            };
            let slot = self.next_seq.entry(key).or_insert(0);
            *slot = (*slot).max(seq);

            let Some(staging_id) = raw
                .0
                .get(STAGING_ID_KEY)
                .and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            // LOWEST `run_seq` wins when one identity somehow appears twice
            // (a corpus that already carries duplicates from before this
            // recovery existed): the earliest commit is the original, and
            // "earliest" is a total order over the data rather than an
            // artifact of directory-walk order.
            if self
                .already_committed
                .get(staging_id)
                .is_some_and(|existing| existing.run_seq <= seq)
            {
                continue;
            }
            self.already_committed.insert(
                staging_id.to_string(),
                RecoveredCommit {
                    run_seq: seq,
                    target: path.clone(),
                },
            );
        }
    }
}
