//! Where a record of a write goes, and what is there already.

use std::path::{Path, PathBuf};

use canon_model::envelope::RecordKind;
use canon_model::envelope_check::validate_kind_matches_content;
use canon_model::evidence::RawRecord;

use super::{same_record, GitTier, PlannedWrite};
use crate::evidence_files;
use crate::partition::content_digest;
#[cfg(doc)]
use crate::tier::Tier;
use crate::tier::{StoreError, StoredRecord, WriteReceipt};

impl GitTier {
    /// The refusal of a write whose path is taken: the same bytes is a
    /// duplicate write, other bytes is a key conflict (an 8-hex digest
    /// collision or a tampered file), never a silent no-op.
    fn occupied(
        kind: RecordKind,
        relative: &Path,
        absolute: &Path,
        bytes: &[u8],
    ) -> Result<StoreError, StoreError> {
        let same = same_record(&std::fs::read(absolute)?, bytes);
        Ok(if same {
            StoreError::DuplicatePath {
                kind,
                location: relative.display().to_string(),
            }
        } else {
            StoreError::KeyConflict {
                location: relative.display().to_string(),
            }
        })
    }

    /// [`Tier::write`] without the archive step: the record lands and
    /// nothing else moves. For a writer that removes what it wrote when a
    /// later write of its batch fails: it must not have archived the
    /// versions a record it is about to remove superseded.
    pub fn write_unarchived(&self, record: &dyn StoredRecord) -> Result<WriteReceipt, StoreError> {
        let (planned, digest) = self.plan_write(record)?;
        // The scenario index is made from the `.feature` files and is not tracked: a file a crash cut short does not parse,
        // so its scenario counts as not indexed and is written again. Every other record is synced.
        let write = if planned.kind == RecordKind::Scenario {
            crate::atomic::write_rebuildable
        } else {
            crate::atomic::write_atomic
        };
        write(&planned.absolute, &planned.bytes)?;
        Ok(planned.receipt(digest))
    }

    /// Everything [`Self::write_unarchived`] checks before it writes: the
    /// name the record's own content resolves to, that the path is free (a
    /// taken path is a duplicate write for the same bytes and a
    /// [`StoreError::KeyConflict`] for other bytes), and that the archive does
    /// not hold that path with other bytes (R7).
    pub(crate) fn plan_write(
        &self,
        record: &dyn StoredRecord,
    ) -> Result<(PlannedWrite, String), StoreError> {
        let kind = record.kind();
        let mut raw = record.to_raw();
        canon_model::envelope_check::seal_record(kind, &mut raw.0)?;
        let digest = content_digest(&raw.0);
        if self.keeps_lines(kind) {
            return Ok((self.plan_evidence(vec![raw.0])?, digest));
        }
        let relative = self.path_of(kind, &raw.0)?;
        let bytes = serde_json::to_vec_pretty(&raw.0)?;
        Ok((self.plan_file(kind, raw, relative, bytes)?, digest))
    }

    /// The one file the sealed evidence records of a command make.
    pub(crate) fn plan_evidence(
        &self,
        mut records: Vec<serde_json::Value>,
    ) -> Result<PlannedWrite, StoreError> {
        let kind = RecordKind::Evidence;
        for json in &records {
            validate_kind_matches_content(kind, json)?;
            canon_model::layout::components(kind, json)?;
        }
        let (relative, bytes) = evidence_files::file_of(&records)?;
        let last = records.pop().expect("an evidence file holds a record");
        self.plan_file(kind, RawRecord(last), relative, bytes)
    }

    fn plan_file(
        &self,
        kind: RecordKind,
        raw: RawRecord,
        relative: PathBuf,
        bytes: Vec<u8>,
    ) -> Result<PlannedWrite, StoreError> {
        let absolute = self.absolute(&relative);
        if absolute.exists() {
            return Err(Self::occupied(kind, &relative, &absolute, &bytes)?);
        }
        // A path the archive already holds with other bytes would make the
        // later move refuse; refuse before anything is written.
        if let Some(archive) = self.archive_tier() {
            let archived = archive.absolute(&relative);
            if archived.exists() && !same_record(&std::fs::read(&archived)?, &bytes) {
                return Err(StoreError::KeyConflict {
                    location: relative.display().to_string(),
                });
            }
        }
        Ok(PlannedWrite {
            kind,
            raw,
            relative,
            absolute,
            bytes,
        })
    }
}
