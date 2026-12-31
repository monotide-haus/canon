//! `GitTier`: Hive-partitioned, append-only files under the repository's
//! `.canon/ledger`, the store of the ten committed record kinds. It needs no
//! network and no database.

mod cache;
mod evidence;
mod names;
mod namespaced;
mod plan;
mod scan;

pub(crate) use cache::read_counted_into;
pub use cache::{FileStamp, Reads, count_read, read_counted, reads_under, scans_on_this_thread};
pub use evidence::WholeEvidence;
pub(crate) use names::name_key;
pub use names::{Listed, RecordNames};
pub use namespaced::{ForeignNamespace, NamespacedWriteReceipt};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::FailureClass;
use canon_model::envelope::RecordKind;
use canon_model::envelope_check::validate_kind_matches_content;
use canon_model::evidence::{EvidenceViolation, RawRecord};

use crate::evidence_files;
use crate::partition::{content_digest, expected_relative_path, validate_layout};
use crate::storage::Placement;
use crate::tier::{StoreError, StoredRecord, Tier, TierQuery, TierReadResult, WriteReceipt};
use cache::remembered;
use names::Candidate;

/// [`GitTier::scan_kind_where`]/[`GitTier::scan_namespaced_kind`]'s
/// return shape: kept `(path, record)` pairs plus every violation
/// encountered along the scan.
pub type ScanResult = (Vec<(PathBuf, RawRecord)>, Vec<EvidenceViolation>);

/// [`ScanResult`] with each record shared with the per-process file cache:
/// no body is copied until a caller asks for an owned one.
pub type SharedScanResult = (Vec<(PathBuf, Arc<RawRecord>)>, Vec<EvidenceViolation>);

/// [`GitTier::read_shared`]'s result: [`TierReadResult`] with each record
/// shared with the per-process file cache. A reader that only inspects or
/// deserializes the body borrows it (`T::deserialize(&record.0)`), and one
/// that needs an owned [`RawRecord`] clones at its own edge.
#[derive(Debug, Clone, Default)]
pub struct SharedRead {
    pub records: Vec<Arc<RawRecord>>,
    pub violations: Vec<EvidenceViolation>,
}

impl SharedRead {
    /// The owned [`TierReadResult`]: a body is moved out when nothing else
    /// holds it, cloned otherwise.
    pub fn into_owned(self) -> TierReadResult {
        TierReadResult {
            records: self.records.into_iter().map(Arc::unwrap_or_clone).collect(),
            violations: self.violations,
        }
    }
}

/// [`GitTier::scan_corpus`]'s return shape: every recognized kind's
/// records (each tagged with its own [`RecordKind`], since this scan
/// spans all twelve kinds at once, unlike [`Tier::read`]'s per-kind
/// query) and violations — exactly what per-kind `scan_kind_where`
/// would have produced, aggregated — plus every unrecognized
/// `kind=<x>/` directory encountered along the way.
#[derive(Debug, Clone, Default)]
pub struct CorpusScanResult {
    pub records: Vec<(RecordKind, PathBuf, RawRecord)>,
    pub violations: Vec<EvidenceViolation>,
    pub foreign_namespaces: Vec<ForeignNamespace>,
}

/// One file checked and ready: where it lands and the bytes that go there. A file of evidence holds many records.
pub(crate) struct PlannedWrite {
    kind: RecordKind,
    /// One of the file's records, for the archive pass that follows.
    raw: RawRecord,
    relative: PathBuf,
    absolute: PathBuf,
    bytes: Vec<u8>,
}

impl PlannedWrite {
    fn receipt(&self, digest: String) -> WriteReceipt {
        WriteReceipt {
            kind: self.kind,
            location: self.relative.display().to_string(),
            digest,
            deduped: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GitTier {
    root: PathBuf,
    /// [`GitTier::before_0631`].
    one_file_a_record: bool,
    /// What is known of the evidence files here and in the archive beside ([`crate::outline`]).
    outline: Option<Arc<crate::outline::EvidenceOutline>>,
}

/// Re-anchor a per-record violation on the file that holds the record.
/// The body validators see a bare [`RawRecord`] and can only name a
/// field (or `<candidate>`); a reader that cannot find the file it is
/// told about cannot fix it. The field, when there is one, moves into
/// the detail.
fn at_file(violation: EvidenceViolation, relative: &Path) -> EvidenceViolation {
    let detail = if violation.subject == "<candidate>" {
        violation.detail
    } else {
        format!("{}: {}", violation.subject, violation.detail)
    };
    EvidenceViolation::new(violation.class, relative.display().to_string(), detail)
}

/// One record file's layout + body validation, exactly as a scan applies
/// it: parseable JSON, a body `kind` matching the directory, a
/// content-derived path equal to the one it sits at, and the kind's own
/// [`validate_body`]. Shared by [`GitTier::scan_kind_where`] and
/// [`GitTier::read_at`], so reading one file can never accept what a
/// scan would reject.
fn validate_file(
    kind: RecordKind,
    relative: &Path,
    bytes: &[u8],
    one_file_a_record: bool,
) -> Result<RawRecord, EvidenceViolation> {
    let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| {
        EvidenceViolation::new(
            FailureClass::Malformed,
            relative.display().to_string(),
            e.to_string(),
        )
    })?;
    validate_kind_matches_content(kind, &json).map_err(|violation| at_file(violation, relative))?;
    let raw = RawRecord(json);
    canon_model::envelope_check::validate_record(kind, &raw)
        .map_err(|violation| at_file(violation, relative))?;
    let placed = if one_file_a_record {
        crate::partition::validate_flat_layout(kind, relative, &raw.0)
    } else {
        validate_layout(kind, relative, &raw.0)
    };
    placed.map_err(|violation| {
        if violation.class == FailureClass::OldLayout {
            violation
        } else {
            at_file(violation, relative)
        }
    })?;
    crate::partition::validate_body_after_envelope(kind, &raw)
        .map_err(|violation| at_file(violation, relative))?;
    Ok(raw)
}

/// Whether two record files hold the same record: `canon migrate` writes a review or a finding it moves as one line, every
/// other write as indented JSON.
pub(crate) fn same_record(a: &[u8], b: &[u8]) -> bool {
    let read = |bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok();
    a == b || read(a).is_some_and(|a| Some(a) == read(b))
}

/// A walk of `dir` that failed: the entry it failed on (`dir` itself when the walk names none) and the system's error.
fn unscannable(dir: &Path, err: walkdir::Error) -> StoreError {
    let path = err.path().unwrap_or(dir).to_path_buf();
    let text = err.to_string();
    StoreError::Scan {
        path,
        // `None` only for a symlink loop, which a walk that follows no link cannot meet.
        source: err
            .into_io_error()
            .unwrap_or_else(|| std::io::Error::other(text)),
    }
}

impl GitTier {
    /// `root` is `canon.yaml`'s `tiers.git.root` (design D3), an
    /// ordinary directory on local disk — no network, no credentials,
    /// works identically in a fixture tmpdir or a real consumer repo
    /// checkout.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            one_file_a_record: false,
            outline: None,
        }
    }

    /// The tier at `root` as canon 0.30 to 0.63.0 laid it out: one file for each record, directly in its kind's directory. Only
    /// for the stages of `canon migrate` that bring an older repository to format 0.58 before the layout stage; every other
    /// reader refuses such files.
    pub fn before_0631(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            one_file_a_record: true,
            outline: None,
        }
    }

    /// The tier at `root` in the layout of this one.
    pub(crate) fn beside(&self, root: PathBuf) -> Self {
        Self {
            root,
            one_file_a_record: self.one_file_a_record,
            outline: self.outline.clone(),
        }
    }

    pub(crate) fn set_outline(&mut self, outline: Arc<crate::outline::EvidenceOutline>) {
        self.outline = Some(outline);
    }

    /// What this tier was told of the record files.
    pub fn outline(&self) -> Option<&crate::outline::EvidenceOutline> {
        self.outline.as_deref()
    }

    /// Whether `kind` is kept as evidence files here.
    pub(crate) fn keeps_lines(&self, kind: RecordKind) -> bool {
        kind == RecordKind::Evidence && !self.one_file_a_record
    }

    /// The record of `kind` in the file at `absolute` as this process read and validated it, when the file has not changed
    /// since: for a reader of record bodies that need not open it again.
    pub fn remembered(&self, kind: RecordKind, absolute: &Path) -> Option<Arc<RawRecord>> {
        let stamp = FileStamp::of(&std::fs::symlink_metadata(absolute).ok()?);
        let candidate = Candidate {
            absolute: absolute.to_path_buf(),
            relative: PathBuf::new(),
            stamp,
            one_file_a_record: self.one_file_a_record,
        };
        remembered(kind, &candidate)?.ok()
    }

    /// Where this tier keeps a record of `kind` with this body.
    pub fn path_of(
        &self,
        kind: RecordKind,
        json: &serde_json::Value,
    ) -> Result<PathBuf, EvidenceViolation> {
        if self.one_file_a_record {
            crate::partition::hive_object_key(kind, json, "json")
        } else {
            expected_relative_path(kind, json)
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn absolute(&self, relative: &Path) -> PathBuf {
        self.root.join(relative)
    }
}

impl Tier for GitTier {
    fn placement(&self) -> Placement {
        Placement::Ledger
    }

    /// Write, then move the versions this record supersedes to the
    /// archive ([`crate::archive`]). The record is durable before the
    /// move starts; a failed move is reported on stderr and leaves the
    /// ledger readable (every fold still picks the latest), and the next
    /// append or `canon ledger compact` moves it. Batch writers that may
    /// roll back call [`GitTier::write_unarchived`] and archive once the
    /// whole batch has landed.
    fn write(&self, record: &dyn StoredRecord) -> Result<WriteReceipt, StoreError> {
        let receipt = self.write_unarchived(record)?;
        if let Err(e) = self.archive_after_write(receipt.kind, &record.to_raw()) {
            eprintln!(
                "canon: wrote {} but could not archive the versions it supersedes ({e}); `canon ledger compact` moves them",
                receipt.location
            );
        }
        Ok(receipt)
    }

    /// All of `records` or none (R7): every record is checked first (a path
    /// taken by other bytes, a repeated path inside the batch, the archive
    /// holding the path with other bytes), then written; a write that fails
    /// removes the files this batch already wrote, so a conflict leaves no
    /// record of the batch behind. The versions the records supersede move to
    /// the archive once the whole batch has landed.
    fn write_batch(&self, records: &[&dyn StoredRecord]) -> Result<Vec<WriteReceipt>, StoreError> {
        let mut planned: Vec<PlannedWrite> = Vec::with_capacity(records.len());
        // each record's digest and, but for evidence, the place of its file in `planned`
        let mut placed: Vec<(Option<usize>, String)> = Vec::with_capacity(records.len());
        let mut evidence: Vec<serde_json::Value> = Vec::new();
        let mut evidence_digests = std::collections::HashSet::new();
        for record in records {
            if self.keeps_lines(record.kind()) {
                let mut raw = record.to_raw();
                canon_model::envelope_check::seal_record(RecordKind::Evidence, &mut raw.0)?;
                let digest = content_digest(&raw.0);
                if !evidence_digests.insert(evidence_files::identity(&raw.0)) {
                    return Err(StoreError::DuplicatePath {
                        kind: RecordKind::Evidence,
                        location: expected_relative_path(RecordKind::Evidence, &raw.0)?
                            .display()
                            .to_string(),
                    });
                }
                evidence.push(raw.0);
                placed.push((None, digest));
                continue;
            }
            let (next, digest) = self.plan_write(*record)?;
            if let Some(earlier) = planned.iter().find(|p| p.relative == next.relative) {
                let location = next.relative.display().to_string();
                return Err(if earlier.bytes == next.bytes {
                    StoreError::DuplicatePath {
                        kind: next.kind,
                        location,
                    }
                } else {
                    StoreError::KeyConflict { location }
                });
            }
            placed.push((Some(planned.len()), digest));
            planned.push(next);
        }
        if !evidence.is_empty() {
            planned.push(self.plan_evidence(evidence)?);
        }
        for (done, write) in planned.iter().enumerate() {
            if let Err(e) = crate::atomic::write_atomic(&write.absolute, &write.bytes) {
                for written in &planned[..done] {
                    let _ = std::fs::remove_file(&written.absolute);
                }
                return Err(e.into());
            }
        }
        for write in &planned {
            if let Err(e) = self.archive_after_write(write.kind, &write.raw) {
                eprintln!(
                    "canon: wrote {} but could not archive the versions it supersedes ({e}); `canon ledger compact` moves them",
                    write.relative.display()
                );
            }
        }
        // the evidence file is the last one planned
        let last = planned.len().saturating_sub(1);
        Ok(placed
            .into_iter()
            .map(|(file, digest)| planned[file.unwrap_or(last)].receipt(digest))
            .collect())
    }

    fn read(&self, query: &TierQuery) -> Result<TierReadResult, StoreError> {
        self.read_shared(query).map(SharedRead::into_owned)
    }

    fn purge_keys(
        &self,
        kind: RecordKind,
        before: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<String>, StoreError> {
        let mut keys: Vec<String> = self
            .purgeable(kind, before)?
            .iter()
            .flat_map(|(relative, records)| {
                records.iter().map(|raw| {
                    crate::partition::purge_id(kind, raw, &relative.display().to_string())
                })
            })
            .collect();
        keys.sort();
        Ok(keys)
    }

    fn purge_before(
        &self,
        kind: RecordKind,
        before: chrono::DateTime<chrono::Utc>,
        dry_run: bool,
    ) -> Result<crate::tier::PurgeCount, StoreError> {
        let candidates = self.purgeable(kind, before)?;
        let matched = candidates.iter().map(|(_, records)| records.len()).sum();
        if dry_run {
            return Ok(crate::tier::PurgeCount {
                matched,
                deleted: 0,
            });
        }
        let mut deleted = 0;
        for (relative, records) in candidates {
            // `scan_kind_where` never follows links and this path was
            // derived from a path below the configured root.
            let path = self.absolute(&relative);
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(StoreError::Policy(format!(
                    "refusing to purge symlink {}",
                    relative.display()
                )));
            }
            std::fs::remove_file(path)?;
            deleted += records.len();
        }
        Ok(crate::tier::PurgeCount { matched, deleted })
    }
}

#[cfg(test)]
mod tests;
