//! Reading the records of a tier: one kind, one file or the whole corpus.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};

#[cfg(doc)]
use super::cache::scans_on_this_thread;
use super::cache::{
    FileStamp, SCANS, load_candidate, load_candidates, load_each, read_counted, read_validated,
    remembered,
};
use super::names::{Candidate, Listed, RecordNames, name_key, refused_symlink};
use super::namespaced::ForeignNamespace;
use super::{
    CorpusScanResult, GitTier, ScanResult, SharedRead, SharedScanResult, unscannable, validate_file,
};
use crate::evidence_files;
use crate::evidence_files::EvidenceFile;
use crate::partition::{expected_relative_path, is_old_layout_path};
#[cfg(doc)]
use crate::tier::Tier;
use crate::tier::{StoreError, TierQuery, TierReadResult};
#[cfg(doc)]
use canon_model::FailureClass;

impl GitTier {
    /// Scan every file under `kind={kind}/`, validating layout+body
    /// exactly as [`Tier::read`]/[`Tier::age`] need, keeping only
    /// records whose `at` satisfies `keep`. Returns each kept record
    /// alongside its git-tier-relative path (so [`Tier::age`] can
    /// delete the exact file it just moved) plus every violation
    /// encountered — the one scan loop both callers share.
    pub(crate) fn scan_kind_where(
        &self,
        kind: RecordKind,
        keep: impl Fn(chrono::DateTime<chrono::Utc>) -> bool,
    ) -> Result<ScanResult, StoreError> {
        let (found, violations) = self.scan_kind_shared(kind, keep)?;
        Ok((
            found
                .into_iter()
                .map(|(relative, raw)| (relative, Arc::unwrap_or_clone(raw)))
                .collect(),
            violations,
        ))
    }

    /// The `kind={kind}/` directory to walk, `None` when it is missing or is not a directory. A symlink there is refused. Counts
    /// the walk ([`scans_on_this_thread`]).
    fn kind_directory(&self, kind: RecordKind) -> Result<Option<PathBuf>, StoreError> {
        let kind_dir = self.absolute(Path::new(&format!("kind={}", kind.as_str())));
        SCANS.with(|scans| {
            *scans.borrow_mut().entry(kind_dir.clone()).or_default() += 1;
        });
        let kind_metadata = match std::fs::symlink_metadata(&kind_dir) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(StoreError::Scan {
                    path: kind_dir,
                    source,
                });
            }
        };
        if kind_metadata.file_type().is_symlink() {
            let relative = kind_dir
                .strip_prefix(&self.root)
                .expect("kind directory is under root");
            return Err(refused_symlink(relative));
        }
        Ok(kind_metadata.is_dir().then_some(kind_dir))
    }

    /// The record file names of `kind` in this tier, without opening any of them ([`RecordNames`]): those directly in the kind's
    /// directory and in the folders below it. Evidence has none, since its files hold many records ([`Self::evidence_with`]).
    pub fn record_names(&self, kind: RecordKind) -> Result<RecordNames, StoreError> {
        let mut listed = RecordNames {
            kind,
            root: self.root.clone(),
            one_file_a_record: self.one_file_a_record,
            files: Vec::new(),
        };
        let Some(kind_dir) = self.kind_directory(kind)? else {
            return Ok(listed);
        };
        let mut folders = vec![PathBuf::new()];
        while let Some(folder) = folders.pop() {
            // joined with nothing it would end in a slash
            let dir = if folder.as_os_str().is_empty() {
                kind_dir.clone()
            } else {
                kind_dir.join(&folder)
            };
            let unlisted = |source| StoreError::Scan {
                path: dir.clone(),
                source,
            };
            for entry in crate::eio::read_dir(&dir).map_err(unlisted)? {
                let entry = entry.map_err(unlisted)?;
                let file_type = entry.file_type().map_err(unlisted)?;
                let path = folder.join(entry.file_name());
                if file_type.is_dir() {
                    if folder.as_os_str().is_empty() {
                        folders.push(path);
                    }
                } else if entry.file_name().to_str().and_then(name_key).is_some() {
                    listed.files.push((path, file_type.is_symlink()));
                }
            }
        }
        Ok(listed)
    }

    /// Every file below `kind={kind}/` in path order with its file system state, none opened. A symlink is refused, as a scan
    /// refuses one. Evidence is listed by [`Self::evidence_listed`].
    pub fn listed(&self, kind: RecordKind) -> Result<Vec<Listed>, StoreError> {
        self.candidates(kind)?
            .into_iter()
            .map(|found| Listed::of(&found.absolute, found.relative))
            .collect()
    }

    /// The file at `relative` below this tier, to be read as a scan reads it.
    fn candidate(&self, relative: &Path) -> Candidate {
        let absolute = self.absolute(relative);
        let stamp = std::fs::symlink_metadata(&absolute)
            .ok()
            .and_then(|metadata| FileStamp::of(&metadata));
        Candidate {
            absolute,
            relative: relative.to_path_buf(),
            stamp,
            one_file_a_record: self.one_file_a_record,
        }
    }

    /// The files at `relative` below this tier, each read and validated as [`Tier::read`]'s scan does it, in the order given.
    pub fn read_files(
        &self,
        kind: RecordKind,
        relative: &[&Path],
    ) -> Result<Vec<Result<Arc<RawRecord>, EvidenceViolation>>, StoreError> {
        let candidates = relative
            .iter()
            .map(|relative| self.candidate(relative))
            .collect();
        Ok(load_candidates(kind, candidates)?
            .into_iter()
            .map(|(_, loaded)| loaded)
            .collect())
    }

    /// What `of` makes of each file [`Self::read_files`] would give; no body is kept.
    pub fn each_of_files<T: Send>(
        &self,
        kind: RecordKind,
        relative: &[&Path],
        of: impl Fn(Result<&RawRecord, EvidenceViolation>) -> T + Sync,
    ) -> Result<Vec<T>, StoreError> {
        load_each(relative, |relative| {
            let candidate = self.candidate(relative);
            Ok(match remembered(kind, &candidate) {
                Some(loaded) => of(loaded.as_deref().map_err(Clone::clone)),
                None => of(read_validated(kind, &candidate)?
                    .as_ref()
                    .map_err(Clone::clone)),
            })
        })
        .into_iter()
        .collect()
    }

    /// The record files under `kind={kind}/` in path order, none when the directory is missing or is not
    /// one. A symlink (the directory or any entry) is refused.
    pub(crate) fn candidates(&self, kind: RecordKind) -> Result<Vec<Candidate>, StoreError> {
        let Some(kind_dir) = self.kind_directory(kind)? else {
            return Ok(Vec::new());
        };
        let mut candidates: Vec<Candidate> = Vec::new();
        for entry in walkdir::WalkDir::new(&kind_dir).sort_by_file_name() {
            let entry = entry.map_err(|err| unscannable(&kind_dir, err))?;
            let file_type = entry.file_type();
            if file_type.is_symlink() {
                let relative = entry
                    .path()
                    .strip_prefix(&self.root)
                    .expect("walked entries are under root");
                return Err(refused_symlink(relative));
            }
            if !file_type.is_file() {
                continue;
            }
            let absolute = entry.path().to_path_buf();
            let relative = absolute
                .strip_prefix(&self.root)
                .expect("walked entries are under root")
                .to_path_buf();
            let stamp = entry
                .metadata()
                .ok()
                .and_then(|metadata| FileStamp::of(&metadata));
            candidates.push(Candidate {
                absolute,
                relative,
                stamp,
                one_file_a_record: self.one_file_a_record,
            });
        }
        Ok(candidates)
    }

    /// [`Self::scan_kind_where`] without copying: each record is the
    /// `Arc` the per-process file cache holds, so a repeat scan of an
    /// unchanged kind allocates the row list and nothing else.
    pub(crate) fn scan_kind_shared(
        &self,
        kind: RecordKind,
        keep: impl Fn(chrono::DateTime<chrono::Utc>) -> bool,
    ) -> Result<SharedScanResult, StoreError> {
        if self.keeps_lines(kind) {
            let (mut found, violations) = self.scan_evidence()?;
            found.retain(|(_, raw)| keep(crate::tier::raw_record_at(raw)));
            return Ok((found, violations));
        }
        let mut records = Vec::new();
        let mut violations = Vec::new();
        for (relative, loaded) in load_candidates(kind, self.candidates(kind)?)? {
            let raw = match loaded {
                Ok(raw) => raw,
                Err(violation) => {
                    violations.push(violation);
                    continue;
                }
            };

            let at = crate::tier::raw_record_at(&raw);
            if keep(at) {
                records.push((relative, raw));
            }
        }
        Ok((records, violations))
    }

    /// [`Tier::read`] with the records shared rather than copied: the same
    /// scan, validation and `since` filter, but each record is the `Arc`
    /// the per-process file cache holds. For a reader that only borrows
    /// the body (`T::deserialize(&raw.0)`) of every row.
    pub fn read_shared(&self, query: &TierQuery) -> Result<SharedRead, StoreError> {
        let since = query.since;
        let (found, violations) =
            self.scan_kind_shared(query.kind, move |at| since.is_none_or(|s| at >= s))?;
        Ok(SharedRead {
            records: found.into_iter().map(|(_, raw)| raw).collect(),
            violations,
        })
    }

    /// [`Tier::read`]'s scan, validation and `since` filter, but each record is handed to `each` as soon as
    /// it is read and validated, in path order, and kept by nothing here: no body outlives its call, and
    /// the per-process file cache neither holds the record nor is consulted. For a reader that wants a few
    /// fields of many records (the archive's old versions). The violations are returned, as [`Tier::read`]
    /// returns them; a symlink or an unreadable file or directory is the same `Err`.
    pub fn visit(
        &self,
        query: &TierQuery,
        mut each: impl FnMut(RawRecord),
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        /// Files read ahead of the visit: bounds the bodies alive at once.
        const BATCH: usize = 256;
        let kind = query.kind;
        if self.keeps_lines(kind) {
            let mut each = |raw: RawRecord| {
                if query
                    .since
                    .is_none_or(|since| crate::tier::raw_record_at(&raw) >= since)
                {
                    each(raw);
                }
            };
            if self.ledger_beside().is_some() {
                return self.archived_evidence(None, &mut |_, raw| each(raw));
            }
            let (found, violations) = self.scan_evidence()?;
            for (_, raw) in found {
                each(Arc::unwrap_or_clone(raw));
            }
            return Ok(violations);
        }
        let mut violations = Vec::new();
        for batch in self.candidates(kind)?.chunks(BATCH) {
            for loaded in load_each(batch, |candidate| read_validated(kind, candidate)) {
                match loaded? {
                    Ok(raw)
                        if query
                            .since
                            .is_none_or(|since| crate::tier::raw_record_at(&raw) >= since) =>
                    {
                        each(raw);
                    }
                    Ok(_) => {}
                    Err(violation) => violations.push(violation),
                }
            }
        }
        Ok(violations)
    }

    /// The files of `kind` that do not read as [`Tier::read`] reads them, in path order. No body is kept: a file this process
    /// already holds is not read again, and one it reads here is dropped once it is judged. A directory that cannot be listed,
    /// a symlink or an unreadable file is the `Err`.
    pub(crate) fn unreadable_of(
        &self,
        kind: RecordKind,
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        if self.keeps_lines(kind) {
            return if self.ledger_beside().is_some() {
                self.archived_evidence(None, &mut |_, _| {})
            } else {
                Ok(self.scan_evidence()?.1)
            };
        }
        let mut found = Vec::new();
        for problem in load_each(&self.candidates(kind)?, |candidate| {
            Ok(match remembered(kind, candidate) {
                Some(loaded) => loaded.err(),
                None => read_validated(kind, candidate)?.err(),
            })
        }) {
            found.extend(problem?);
        }
        Ok(found)
    }

    /// Whether a staging read would refuse `body` as a record of `kind`: the answer of [`GitTier::read_at`] for the file a write of
    /// `body` would make, without writing it. `None` is accepted. A caller that must know before its first write whether the
    /// promotion of a record it is about to stage will refuse it asks here.
    pub fn staged_body_violation(
        kind: RecordKind,
        body: &serde_json::Value,
    ) -> Option<EvidenceViolation> {
        let relative = match expected_relative_path(kind, body) {
            Ok(relative) => relative,
            Err(violation) => return Some(violation),
        };
        let bytes = serde_json::to_vec(body).ok()?;
        if kind == RecordKind::Evidence {
            return evidence_files::check_record(&relative, &bytes).err();
        }
        validate_file(kind, &relative, &bytes, false).err()
    }

    /// The records of the `kind` file at tier-relative `relative` (one, but for evidence), validated
    /// exactly as [`Tier::read`]'s scan validates each file it walks
    /// (`validate_file`). A violation is a file, or a line of an evidence file, the scan
    /// would have reported instead of returning; a missing file is
    /// `StoreError::Io` with `NotFound`. A path that leaves the root
    /// (`..`, absolute) or is a symlink is refused, as the scan refuses
    /// to traverse one.
    pub fn read_at(&self, kind: RecordKind, relative: &Path) -> Result<TierReadResult, StoreError> {
        if !relative
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
        {
            return Err(StoreError::Policy(format!(
                "refusing to read `{}`: not a path inside the tier root",
                relative.display()
            )));
        }
        let absolute = self.absolute(relative);
        if std::fs::symlink_metadata(&absolute)?
            .file_type()
            .is_symlink()
        {
            return Err(StoreError::Policy(format!(
                "refusing to traverse symlink `{}`",
                relative.display()
            )));
        }
        if self.keeps_lines(kind) {
            if is_old_layout_path(relative) {
                return Ok(TierReadResult {
                    records: Vec::new(),
                    violations: vec![crate::partition::old_layout(relative)],
                });
            }
            let (records, violations) = evidence_files::read_whole(&EvidenceFile {
                absolute,
                relative: relative.to_path_buf(),
                stamp: None,
            })?;
            return Ok(TierReadResult {
                records,
                violations,
            });
        }
        let bytes = read_counted(&absolute)?;
        let (records, violations) =
            match validate_file(kind, relative, &bytes, self.one_file_a_record) {
                Ok(raw) => (vec![raw], Vec::new()),
                Err(violation) => (Vec::new(), vec![violation]),
            };
        Ok(TierReadResult {
            records,
            violations,
        })
    }

    /// The body of the `kind` file at tier-relative `relative`, for a reader that asks every file of a kind and leaves the
    /// damaged ones to the gate check (a write looking for the record it would repeat). A file that reads as a record is
    /// judged and kept as a scan keeps it, so a process reads it once for both; one that does not is the JSON it holds, read
    /// each time. `None` when it cannot be read or is no JSON. Evidence, whose files hold many records, is asked with
    /// [`Self::read_located`].
    pub fn read_body(&self, kind: RecordKind, relative: &Path) -> Option<Arc<RawRecord>> {
        let candidate = self.candidate(relative);
        if let Ok(record) = load_candidate(kind, &candidate).ok()? {
            return Some(record);
        }
        let bytes = read_counted(&candidate.absolute).ok()?;
        serde_json::from_slice(&bytes)
            .ok()
            .map(|json| Arc::new(RawRecord(json)))
    }

    /// Every file under the 0.29 `kind=evidence_record/` directory, each an
    /// [`FailureClass::OldLayout`] violation: that directory is no kind
    /// canon 0.30 reads (evidence is `kind=evidence/`), so a normal scan
    /// never sees what is in it. `canon migrate` moves them.
    pub fn legacy_kind_dir_violations(&self) -> Result<Vec<EvidenceViolation>, StoreError> {
        let dir = self.absolute(Path::new(crate::partition::LEGACY_KIND_DIR));
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for entry in walkdir::WalkDir::new(&dir).sort_by_file_name() {
            let entry = entry.map_err(|err| unscannable(&dir, err))?;
            if entry.file_type().is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(&self.root)
                    .expect("walked entries are under root");
                found.push(crate::partition::old_layout(relative));
            }
        }
        Ok(found)
    }

    /// Corpus-wide scan across every `kind=<x>/` directory directly
    /// under `root` — unlike [`Tier::read`]/`scan_kind_where`, which
    /// are always told a specific, already-known `kind` up front,
    /// this walks whatever kind directories actually exist on disk
    /// (scenario-spine-layout spec: "An unrecognized kind=<x>/
    /// directory is skipped and reported as foreign-namespace"). A
    /// directory name that parses to one of the twelve closed
    /// `RecordKind`s is scanned exactly as `scan_kind_where` would —
    /// task 2.3's "twelve core kinds are scanned exactly as before"
    /// — one that does NOT is skipped wholesale (never descended
    /// into, never contributing a `malformed` violation) and
    /// reported as a [`ForeignNamespace`] instead. The forward-compat
    /// reader rule that keeps a future s16 plugin kind from breaking
    /// an s15-era consumer.
    pub fn scan_corpus(&self) -> Result<CorpusScanResult, StoreError> {
        let mut result = CorpusScanResult::default();
        let entries = match crate::eio::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(result),
            Err(source) => {
                return Err(StoreError::Scan {
                    path: self.root.clone(),
                    source,
                });
            }
        };
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Some(kind_str) = name.strip_prefix("kind=") else {
                continue;
            };
            match RecordKind::ALL.into_iter().find(|k| k.as_str() == kind_str) {
                Some(kind) => {
                    let (found, violations) = self.scan_kind_where(kind, |_| true)?;
                    result
                        .records
                        .extend(found.into_iter().map(|(path, raw)| (kind, path, raw)));
                    result.violations.extend(violations);
                }
                None => result.foreign_namespaces.push(ForeignNamespace {
                    kind: kind_str.to_string(),
                }),
            }
        }
        Ok(result)
    }

    /// Every record file of `kind` in this tier, validated as
    /// [`Tier::read`] does, with its tier-relative path.
    pub(crate) fn scan_all(&self, kind: RecordKind) -> Result<ScanResult, StoreError> {
        self.scan_kind_where(kind, |_| true)
    }

    /// The record files directly in `dir` (tier-relative) whose file name
    /// `belongs`, validated as a scan validates them. For the append
    /// path, which only needs the files that can share a key with the
    /// record it just wrote.
    pub(crate) fn scan_dir(
        &self,
        kind: RecordKind,
        dir: &Path,
        belongs: &dyn Fn(&str) -> bool,
    ) -> Result<ScanResult, StoreError> {
        let mut records = Vec::new();
        let mut violations = Vec::new();
        let entries = match crate::eio::read_dir(self.absolute(dir)) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok((records, violations));
            }
            Err(source) => {
                return Err(StoreError::Scan {
                    path: self.absolute(dir),
                    source,
                });
            }
        };
        let mut names: Vec<String> = Vec::new();
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            if let Some(name) = entry.file_name().to_str().filter(|name| belongs(name)) {
                names.push(name.to_string());
            }
        }
        names.sort();
        for name in names {
            let relative = dir.join(name);
            let bytes = crate::eio::read(self.absolute(&relative))?;
            match validate_file(kind, &relative, &bytes, self.one_file_a_record) {
                Ok(raw) => records.push((relative, raw)),
                Err(violation) => violations.push(violation),
            }
        }
        Ok((records, violations))
    }
}
