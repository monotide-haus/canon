//! The evidence of a tier: its files of many records, listed, read and purged.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};
use canon_model::evidence_file::is_summary;
use canon_model::FailureClass;

use super::cache::{load_each, read_counted};
use super::names::{Candidate, Listed};
use super::{GitTier, SharedScanResult};
use crate::evidence_files;
use crate::evidence_files::{EvidenceFile, LedgerEvidence, Located};
use crate::partition::is_old_layout_path;
use crate::tier::StoreError;

/// What [`GitTier::read_whole_evidence`] found.
#[derive(Debug)]
pub struct WholeEvidence {
    pub records: Vec<RawRecord>,
    /// The records whose originals are elsewhere.
    pub moved: std::collections::HashSet<String>,
    pub violations: Vec<EvidenceViolation>,
}

impl GitTier {
    /// The evidence files of this tier in path order with their file system state, and the refusal of every other file below
    /// `kind=evidence/`; none is opened.
    pub fn evidence_listed(&self) -> Result<(Vec<Listed>, Vec<EvidenceViolation>), StoreError> {
        let (files, violations) = self.evidence_listing()?;
        let files = files
            .into_iter()
            .map(|file| Listed::of(&file.absolute, file.relative))
            .collect::<Result<_, _>>()?;
        Ok((files, violations))
    }

    /// What `of` makes of the [`evidence_files::FileFacts`] of each evidence file at `relative` below this tier, in the order
    /// given; of a file no more than that is held once it is read.
    pub fn evidence_facts<T: Send>(
        &self,
        relative: &[&Path],
        of: impl Fn(evidence_files::FileFacts) -> T + Sync,
    ) -> Result<Vec<T>, StoreError> {
        load_each(relative, |relative| {
            let bytes = read_counted(&self.absolute(relative))?;
            Ok(of(evidence_files::file_facts(relative, &bytes)))
        })
        .into_iter()
        .collect()
    }

    /// The records of `wanted`, lines `facts` told of the evidence file at `relative` below this tier, and what of the file
    /// changed since.
    pub fn evidence_lines(
        &self,
        relative: &Path,
        facts: &evidence_files::FileFacts,
        wanted: &[&evidence_files::LineFacts],
    ) -> Result<Vec<Result<RawRecord, EvidenceViolation>>, StoreError> {
        let bytes = read_counted(&self.absolute(relative))?;
        Ok(evidence_files::lines_of(relative, &bytes, facts, wanted))
    }

    /// The evidence files of this tier in path order, and the refusal of every other file below `kind=evidence/`.
    fn evidence_listing(&self) -> Result<(Vec<EvidenceFile>, Vec<EvidenceViolation>), StoreError> {
        let mut files = Vec::new();
        let mut violations = Vec::new();
        let is_archive = self.ledger_beside().is_some();
        for found in self.evidence_candidates()? {
            if !is_archive && is_summary(&found.relative) {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    found.relative.display().to_string(),
                    "a summary of evidence that was moved away lies in the archive alone",
                ));
            } else if found
                .relative
                .extension()
                .is_some_and(|extension| extension == evidence_files::EXTENSION)
            {
                files.push(EvidenceFile {
                    absolute: found.absolute,
                    relative: found.relative,
                    stamp: found.stamp,
                });
            } else if is_old_layout_path(&found.relative) {
                violations.push(crate::partition::old_layout(&found.relative));
            } else {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    found.relative.display().to_string(),
                    format!(
                        "layout: expected `{}`",
                        RecordKind::Evidence.partition_template()
                    ),
                ));
            }
        }
        Ok((files, violations))
    }

    /// Every file below `kind=evidence/`, less what a killed command left of a file it had not finished: that write never
    /// happened, and the command run again makes the file whole.
    fn evidence_candidates(&self) -> Result<Vec<Candidate>, StoreError> {
        let mut found = self.candidates(RecordKind::Evidence)?;
        found.retain(|file| {
            !file
                .relative
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(crate::atomic::is_unfinished)
        });
        Ok(found)
    }

    /// The path of every file below `kind=evidence/` in this tier, those no read accepts included.
    pub fn evidence_paths(&self) -> Result<Vec<PathBuf>, StoreError> {
        Ok(self
            .evidence_candidates()?
            .into_iter()
            .map(|found| found.relative)
            .collect())
    }

    /// This ledger's evidence in force ([`evidence_files`]).
    pub(crate) fn ledger_evidence(&self) -> Result<Arc<LedgerEvidence>, StoreError> {
        Ok(self.ledger_evidence_checked()?.0)
    }

    /// [`Self::ledger_evidence`], and everything below `kind=evidence/` that does not read.
    pub(crate) fn ledger_evidence_checked(
        &self,
    ) -> Result<(Arc<LedgerEvidence>, Vec<EvidenceViolation>), StoreError> {
        let (files, mut violations) = self.evidence_listing()?;
        let read = evidence_files::read_ledger(&self.root, files)?;
        violations.extend(read.violations.iter().cloned());
        Ok((read, violations))
    }

    /// The evidence files of this tier.
    pub(crate) fn evidence_files(&self) -> Result<Vec<EvidenceFile>, StoreError> {
        Ok(self.evidence_listing()?.0)
    }

    /// What this tier holds of evidence, each record once: a ledger's records in force, an archive's superseded ones, and of any
    /// other root every record.
    pub(crate) fn scan_evidence(&self) -> Result<SharedScanResult, StoreError> {
        if self.archive_root().is_some() {
            let (read, violations) = self.ledger_evidence_checked()?;
            return Ok((read.located().collect(), violations));
        }
        let mut found: Vec<Located> = Vec::new();
        let violations = if self.ledger_beside().is_some() {
            self.archived_evidence(None, &mut |relative, raw| {
                found.push((relative.to_path_buf(), Arc::new(raw)));
            })?
        } else {
            let (files, mut refusals) = self.evidence_listing()?;
            let mut seen = std::collections::HashSet::new();
            for file in &files {
                let (records, refused) = evidence_files::read_whole(file)?;
                refusals.extend(refused);
                found.extend(
                    records
                        .into_iter()
                        .filter(|raw| seen.insert(evidence_files::identity(&raw.0)))
                        .map(|raw| (file.relative.clone(), Arc::new(raw))),
                );
            }
            refusals
        };
        Ok((found, violations))
    }

    /// The archive's evidence, streamed: [`evidence_files::each_archived`] of this archive and the ledger beside it.
    pub(crate) fn archived_evidence(
        &self,
        wanted: Option<&evidence_files::Wanted<'_>>,
        each: &mut dyn FnMut(&Path, RawRecord),
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        let ledger = self
            .ledger_beside()
            .map(|ledger| ledger.ledger_evidence())
            .transpose()?;
        self.archived_evidence_beside(ledger.as_deref(), wanted, each)
    }

    /// [`Self::archived_evidence`] beside a reading of the ledger the caller holds.
    pub(crate) fn archived_evidence_beside(
        &self,
        ledger: Option<&LedgerEvidence>,
        wanted: Option<&evidence_files::Wanted<'_>>,
        each: &mut dyn FnMut(&Path, RawRecord),
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        let (files, mut violations) = self.evidence_listing()?;
        let whole = wanted.is_none();
        violations.extend(evidence_files::each_archived(
            ledger, &files, wanted, whole, each,
        )?);
        Ok(violations)
    }

    /// The archived evidence whose line `wanted` accepts, each with the file it stands in, for a reader that asks about a few
    /// records of a long history: a line it does not want is not parsed. Every record of a tier without an archive is in the
    /// ledger's own read, so there it is empty.
    pub fn evidence_with(
        &self,
        wanted: &evidence_files::Wanted<'_>,
    ) -> Result<SharedScanResult, StoreError> {
        let mut found = Vec::new();
        let Some(archive) = self.archive_tier() else {
            return Ok((found, Vec::new()));
        };
        let violations = archive.archived_evidence(Some(wanted), &mut |relative, raw| {
            found.push((relative.to_path_buf(), Arc::new(raw)));
        })?;
        Ok((found, violations))
    }

    /// The archive's evidence at or after `since` for a reader that shows whole records: of a record whose original a server moved
    /// away only the [`evidence_files::identity`] is here.
    pub fn read_whole_evidence(
        &self,
        since: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<WholeEvidence, StoreError> {
        let (mut records, mut moved) = (Vec::new(), std::collections::HashSet::new());
        let violations = self.archived_evidence(None, &mut |relative, raw| {
            if since.is_some_and(|since| crate::tier::raw_record_at(&raw) < since) {
                return;
            }
            if is_summary(relative) {
                moved.insert(evidence_files::identity(&raw.0));
            } else {
                records.push(raw);
            }
        })?;
        Ok(WholeEvidence {
            records,
            moved,
            violations,
        })
    }

    /// [`Self::read_shared`] with the file each record stands in.
    pub fn read_located(&self, kind: RecordKind) -> Result<SharedScanResult, StoreError> {
        self.scan_kind_shared(kind, |_| true)
    }

    /// The evidence files whose every record is before `before`, each with its records. A file is removed whole or not at all.
    fn evidence_before(
        &self,
        before: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<(PathBuf, Vec<RawRecord>)>, StoreError> {
        let mut found = Vec::new();
        for file in self.evidence_files()? {
            let (records, violations) = evidence_files::read_whole(&file)?;
            if violations.is_empty()
                && records
                    .iter()
                    .all(|raw| crate::tier::raw_record_at(raw) < before)
            {
                found.push((file.relative, records));
            }
        }
        Ok(found)
    }

    /// The files a purge up to `before` removes, each with its records.
    pub(crate) fn purgeable(
        &self,
        kind: RecordKind,
        before: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<(PathBuf, Vec<RawRecord>)>, StoreError> {
        if self.keeps_lines(kind) {
            return self.evidence_before(before);
        }
        let (candidates, _) = self.scan_kind_where(kind, |at| at < before)?;
        Ok(candidates
            .into_iter()
            .map(|(relative, raw)| (relative, vec![raw]))
            .collect())
    }
}
