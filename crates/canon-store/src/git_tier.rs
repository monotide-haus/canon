//! `GitTier`: Hive-partitioned, append-only files under the repository's
//! `.canon/ledger`, the store of the ten committed record kinds. It needs no
//! network and no database.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::envelope::RecordKind;
use canon_model::envelope_check::validate_kind_matches_content;
use canon_model::evidence::{EvidenceViolation, RawRecord};
use canon_model::evidence_file::is_summary;
use canon_model::FailureClass;

use crate::evidence_files::{self, EvidenceFile, LedgerEvidence, Located};
use crate::partition::{
    content_digest, expected_relative_path, is_old_layout_path, validate_layout,
};
use crate::storage::Placement;
use crate::tier::{StoreError, StoredRecord, Tier, TierQuery, TierReadResult, WriteReceipt};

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

/// A `kind=<x>/` directory [`GitTier::scan_corpus`] found whose `<x>`
/// does not match any of `RecordKind`'s twelve closed core kinds
/// (scenario-spine-layout spec) — skipped wholesale, reported here
/// rather than descended into or folded into `violations`. The
/// forward-compat seam that lets a future s16 plugin kind coexist
/// without breaking an s15 consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignNamespace {
    /// The `kind=<x>/` directory's `<x>` portion.
    pub kind: String,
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

/// [`GitTier::write_namespaced`]'s outcome -- [`WriteReceipt`]'s
/// namespaced-kind analog: same `location`/`digest`/`deduped` shape, but
/// `namespaced_kind: String` in place of `kind: RecordKind` (s16
/// design.md D1: an overlay's on-disk kind is "a plain string, never a
/// `RecordKind` variant", which `WriteReceipt.kind`'s closed
/// `RecordKind` type structurally cannot represent). A distinct type
/// rather than widening `WriteReceipt.kind`'s type: `WriteReceipt` is
/// shared by every `Tier::write` implementation across all three tiers
/// (git/pg/r2) for the twelve CLOSED core kinds -- widening it would
/// touch the frozen typed `Tier::write`/`read` core path this change's
/// own non-goals protect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespacedWriteReceipt {
    pub namespaced_kind: String,
    /// The git-tier-relative location the record was (or already was)
    /// stored at -- `kind={namespaced_kind}/{natural_key}__{digest12}.json`.
    pub location: String,
    pub digest: String,
    /// `true` when this write found the identical digest already
    /// present at the resolved location and performed no new write --
    /// UNLIKE `WriteReceipt`'s own doc comment ("`GitTier::write` never
    /// sets this: a git-tier duplicate-path write is a hard error
    /// instead"), `write_namespaced` DOES dedup on an exact path match:
    /// since the path's own suffix IS the content digest
    /// (`partition.rs` module doc), a path that already exists is, by
    /// construction, byte-identical content (the same reasoning
    /// `R2Tier::write` documents) -- so a repeatable overlay-sync run
    /// (`canon plugins sync`, out of this change's scope) writes zero
    /// new records over an already-synced corpus, never erroring.
    pub deduped: bool,
}

/// F1's store-layer defense-in-depth: the namespaced-kind generalization
/// of [`validate_kind_matches_content`]'s
/// directory/content-kind invariant for the twelve closed core kinds --
/// an overlay body's OWN top-level `kind` field must equal
/// `namespaced_kind`, the `kind=<namespaced_kind>/` directory a caller
/// (`write_namespaced` on write, `scan_namespaced_kind` on scan) already
/// knows this record either belongs to or is about to be written under.
/// A misdeclared/mismatched `kind` is a `layout` violation, exactly the
/// same subject/class core's own check reports for the twelve closed
/// kinds -- an overlay can never live under `kind=<ns>.<kind>/` while
/// its own body claims a different kind, at either half of this
/// primitive.
fn validate_namespaced_kind_matches_content(
    namespaced_kind: &str,
    json: &serde_json::Value,
) -> Result<(), EvidenceViolation> {
    match json.get("kind").and_then(serde_json::Value::as_str) {
        Some(found) if found == namespaced_kind => Ok(()),
        Some(found) => Err(EvidenceViolation::new(
            FailureClass::Malformed,
            "layout",
            format!(
                "directory `kind={namespaced_kind}/` but overlay body's own `kind` is `{found}`"
            ),
        )),
        None => Err(EvidenceViolation::new(
            FailureClass::Malformed,
            "kind",
            "missing or non-string `kind` field",
        )),
    }
}

/// One file checked and ready: where it lands and the bytes that go there. A file of evidence holds many records.
struct PlannedWrite {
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

/// A record file found by a walk and not opened.
#[derive(Debug)]
pub struct Listed {
    /// The path below the tier root.
    pub relative: PathBuf,
    pub metadata: std::fs::Metadata,
}

impl Listed {
    fn of(absolute: &Path, relative: PathBuf) -> Result<Self, StoreError> {
        Ok(Self {
            metadata: std::fs::symlink_metadata(absolute)?,
            relative,
        })
    }
}

/// A record file found by a scan, before it is read.
pub(crate) struct Candidate {
    pub(crate) absolute: PathBuf,
    pub(crate) relative: PathBuf,
    stamp: Option<FileStamp>,
    one_file_a_record: bool,
}

/// The record files of one kind on one tier: their names, listed once, none of them opened. A write reads the versions of its own
/// record through [`RecordNames::read`] and leaves every other file closed (#374). A record's file name starts with its name key
/// ([`canon_model::layout`]), and a scan accepts a record at no other path (`validate_file`), so the names alone say which files
/// can hold a given record.
#[derive(Debug, Clone)]
pub struct RecordNames {
    kind: RecordKind,
    root: PathBuf,
    one_file_a_record: bool,
    /// `(path below the kind directory, is a symlink)` of every entry named `<key>_<digest8>.json`.
    files: Vec<(PathBuf, bool)>,
}

impl RecordNames {
    /// The listing of a tier that does not exist: a ledger with no archive beside it.
    pub(crate) fn none(kind: RecordKind) -> Self {
        Self {
            kind,
            root: PathBuf::new(),
            one_file_a_record: false,
            files: Vec::new(),
        }
    }

    /// Keeps the names whose key `wanted` accepts.
    pub fn retain(&mut self, wanted: impl Fn(&str) -> bool) {
        self.files.retain(|(path, _)| {
            path.file_name()
                .and_then(|name| name_key(name.to_str()?))
                .is_some_and(&wanted)
        });
    }

    /// The records of the files whose name key `wanted` accepts, validated and cached as [`Tier::read`]'s scan does it, in path
    /// order. A symlink among them is refused, as the scan refuses one. No other file is opened or `stat`ed.
    pub fn read(&self, wanted: impl Fn(&str) -> bool) -> Result<SharedRead, StoreError> {
        let mut names: Vec<&(PathBuf, bool)> = self
            .files
            .iter()
            .filter(|(path, _)| {
                path.file_name()
                    .and_then(|name| name_key(name.to_str()?))
                    .is_some_and(&wanted)
            })
            .collect();
        names.sort_unstable();
        let kind_dir = PathBuf::from(format!("kind={}", self.kind.as_str()));
        let mut candidates = Vec::with_capacity(names.len());
        for (name, symlink) in names {
            let relative = kind_dir.join(name);
            if *symlink {
                return Err(refused_symlink(&relative));
            }
            let absolute = self.root.join(&relative);
            let stamp = std::fs::symlink_metadata(&absolute)
                .ok()
                .and_then(|metadata| FileStamp::of(&metadata));
            candidates.push(Candidate {
                absolute,
                relative,
                stamp,
                one_file_a_record: self.one_file_a_record,
            });
        }
        let mut read = SharedRead::default();
        for (_, loaded) in load_candidates(self.kind, candidates)? {
            match loaded {
                Ok(raw) => read.records.push(raw),
                Err(violation) => read.violations.push(violation),
            }
        }
        Ok(read)
    }
}

/// The name key of a record file `<key>_<digest8>.json`: the components of its typed name, never the digest (R10: a record's own
/// digest comes from its body). `None` for any other name.
pub(crate) fn name_key(name: &str) -> Option<&str> {
    canon_model::layout::split_stem(name.strip_suffix(".json")?).map(|(key, _)| key)
}

fn refused_symlink(relative: &Path) -> StoreError {
    StoreError::Policy(format!(
        "refusing to traverse symlink `{}`",
        relative.display()
    ))
}

/// Size and modification time of a file: what must be unchanged for a
/// file read earlier in this process to still be the file on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    len: u64,
    modified: std::time::SystemTime,
}

impl FileStamp {
    /// How long a file must have been left alone before its stamp is
    /// trusted: a rewrite inside one timestamp tick of the read would keep
    /// the same size and time, so a younger file is always read again.
    pub const SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

    pub fn of(metadata: &std::fs::Metadata) -> Option<Self> {
        let modified = metadata.modified().ok()?;
        (modified.elapsed().ok()? >= Self::SETTLE).then_some(Self {
            len: metadata.len(),
            modified,
        })
    }
}

type Loaded = Result<Arc<RawRecord>, EvidenceViolation>;

/// Validated record files already read by this process, by absolute path
/// and kind. One command scans the same kind several times (the index
/// refresh, the gate context, the status that follows a write); a file
/// whose [`FileStamp`] is unchanged is not read and parsed again, and a
/// new or changed file is, so the result is always what a fresh scan
/// returns.
type FileMemo =
    std::sync::Mutex<std::collections::HashMap<(PathBuf, RecordKind, bool), (FileStamp, Loaded)>>;
static FILE_MEMO: std::sync::LazyLock<FileMemo> = std::sync::LazyLock::new(Default::default);

/// How many record files this process has read, and their bytes, by the directory that holds them ([`reads_under`]).
static READS: std::sync::LazyLock<std::sync::Mutex<std::collections::BTreeMap<PathBuf, Reads>>> =
    std::sync::LazyLock::new(Default::default);

/// Record files read from disk: each read counts, a file served from the per-process cache does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reads {
    pub files: usize,
    pub bytes: u64,
    /// Files whose whole body was built to judge them.
    pub bodies: usize,
}

/// What this process has read of the record files under `root`. The cost of a command on a large repository is the files it
/// opens, so the tests that hold a command to the records it needs read it here instead of a clock.
pub fn reads_under(root: &Path) -> Reads {
    READS
        .lock()
        .expect("read count lock poisoned")
        .iter()
        .filter(|(dir, _)| dir.starts_with(root))
        .fold(Reads::default(), |sum, (_, reads)| Reads {
            files: sum.files + reads.files,
            bytes: sum.bytes + reads.bytes,
            bodies: sum.bodies + reads.bodies,
        })
}

/// The bytes of one record file, or of a file that says how records are judged, counted.
///
/// # Errors
/// What reading the file fails with.
pub fn read_counted(absolute: &Path) -> std::io::Result<Vec<u8>> {
    let bytes = crate::eio::read(absolute)?;
    count_read(absolute, &bytes);
    Ok(bytes)
}

/// [`read_counted`] into `bytes`, whose memory one read lends the next.
pub(crate) fn read_counted_into(absolute: &Path, bytes: &mut Vec<u8>) -> std::io::Result<()> {
    crate::eio::read_into(absolute, bytes)?;
    count_read(absolute, bytes);
    Ok(())
}

/// Counts the read of a file whose bytes the caller read itself, as one that is none of the inputs a run reports
/// ([`crate::eio::tap`]).
pub fn count_read(absolute: &Path, bytes: &[u8]) {
    if let Some(dir) = absolute.parent() {
        let read = bytes.len() as u64;
        let mut reads = READS.lock().expect("read count lock poisoned");
        if let Some(count) = reads.get_mut(dir) {
            count.files += 1;
            count.bytes += read;
        } else {
            reads.insert(
                dir.to_path_buf(),
                Reads {
                    files: 1,
                    bytes: read,
                    bodies: 0,
                },
            );
        }
    }
}

/// One file read and validated, uncached.
pub(crate) fn read_validated(
    kind: RecordKind,
    candidate: &Candidate,
) -> Result<Result<RawRecord, EvidenceViolation>, StoreError> {
    let bytes = read_counted(&candidate.absolute)?;
    if let Some(dir) = candidate.absolute.parent() {
        if let Some(count) = READS.lock().expect("read count lock poisoned").get_mut(dir) {
            count.bodies += 1;
        }
    }
    Ok(validate_file(
        kind,
        &candidate.relative,
        &bytes,
        candidate.one_file_a_record,
    ))
}

/// The file as this process read it before, when it has not changed since.
fn remembered(kind: RecordKind, candidate: &Candidate) -> Option<Loaded> {
    let stamp = candidate.stamp?;
    let memo = FILE_MEMO.lock().expect("file memo lock poisoned");
    let (seen, loaded) = memo.get(&(
        candidate.absolute.clone(),
        kind,
        candidate.one_file_a_record,
    ))?;
    (*seen == stamp).then(|| loaded.clone())
}

fn load_candidate(kind: RecordKind, candidate: &Candidate) -> Result<Loaded, StoreError> {
    if let Some(loaded) = remembered(kind, candidate) {
        return Ok(loaded);
    }
    let loaded = read_validated(kind, candidate)?.map(Arc::new);
    if let Some(stamp) = candidate.stamp {
        FILE_MEMO.lock().expect("file memo lock poisoned").insert(
            (
                candidate.absolute.clone(),
                kind,
                candidate.one_file_a_record,
            ),
            (stamp, loaded.clone()),
        );
    }
    Ok(loaded)
}

/// `load` of every candidate, in order. The files are independent, so a large batch is read by several
/// threads.
fn load_each<C: Sync, T: Send>(
    candidates: &[C],
    load: impl Fn(&C) -> Result<T, StoreError> + Sync,
) -> Vec<Result<T, StoreError>> {
    const PARALLEL_FROM: usize = 32;
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(8);
    if candidates.len() < PARALLEL_FROM || threads < 2 {
        return candidates.iter().map(&load).collect();
    }
    let chunk = candidates.len().div_ceil(threads);
    let load = &load;
    std::thread::scope(|scope| {
        let handles: Vec<_> = candidates
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(load).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| {
                handle
                    .join()
                    .expect("a record reader thread does not panic")
            })
            .collect()
    })
}

thread_local! {
    /// The kind directories this thread has walked, each with how many times ([`scans_on_this_thread`]).
    static SCANS: std::cell::RefCell<std::collections::BTreeMap<PathBuf, usize>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// How many times this thread has walked each `<root>/kind=<kind>` directory, one that does not exist included. A scan costs
/// a stat per file whatever the file cache holds, so a command is held to one per kind and state of the disk; this is what the
/// tests that hold it there read.
pub fn scans_on_this_thread() -> std::collections::BTreeMap<PathBuf, usize> {
    SCANS.with(|scans| scans.borrow().clone())
}

/// Read and validate every candidate, in order. The first read error in path order is the one returned.
fn load_candidates(
    kind: RecordKind,
    candidates: Vec<Candidate>,
) -> Result<Vec<(PathBuf, Loaded)>, StoreError> {
    let results = load_each(&candidates, |candidate| load_candidate(kind, candidate));
    candidates
        .into_iter()
        .zip(results)
        .map(|(candidate, loaded)| Ok((candidate.relative, loaded?)))
        .collect()
}

/// What [`GitTier::read_whole_evidence`] found.
#[derive(Debug)]
pub struct WholeEvidence {
    pub records: Vec<RawRecord>,
    /// The records whose originals are elsewhere.
    pub moved: std::collections::HashSet<String>,
    pub violations: Vec<EvidenceViolation>,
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

    /// Scan every file under `kind={kind}/`, validating layout+body
    /// exactly as [`Tier::read`]/[`Tier::age`] need, keeping only
    /// records whose `at` satisfies `keep`. Returns each kept record
    /// alongside its git-tier-relative path (so [`Tier::age`] can
    /// delete the exact file it just moved) plus every violation
    /// encountered — the one scan loop both callers share.
    fn scan_kind_where(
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
                })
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

    /// The [`evidence_files::FileFacts`] of the evidence files at `relative` below this tier, in the order given.
    pub fn evidence_facts(
        &self,
        relative: &[&Path],
    ) -> Result<Vec<evidence_files::FileFacts>, StoreError> {
        load_each(relative, |relative| {
            let bytes = read_counted(&self.absolute(relative))?;
            Ok(evidence_files::file_facts(relative, &bytes))
        })
        .into_iter()
        .collect()
    }

    /// The records of `wanted`, lines of the evidence file at `relative` below this tier.
    pub fn evidence_lines(
        &self,
        relative: &Path,
        wanted: &[&evidence_files::LineFacts],
    ) -> Result<Vec<Result<RawRecord, EvidenceViolation>>, StoreError> {
        let bytes = read_counted(&self.absolute(relative))?;
        Ok(evidence_files::lines_of(relative, &bytes, wanted).collect())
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
    fn scan_kind_shared(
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
                })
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

    /// Generalizes [`Tier::write`]'s digest-suffix + append-only
    /// algorithm off an arbitrary namespaced-kind STRING instead of the
    /// closed [`RecordKind`] enum (s16 design.md D4, tasks.md 2.1) --
    /// the storage primitive a plugin-aware writer (`canon-plugin`, out
    /// of this crate) targets for an overlay record whose on-disk kind
    /// (`<namespace>.<kind>`) is a plugin-declared string, never one of
    /// the twelve core kinds. Path:
    /// `kind={namespaced_kind}/{natural_key}__{digest12}.json`.
    ///
    /// `natural_key` is NOT re-derived here (unlike `write`'s
    /// `resolve_partition`, which extracts a record's natural key from
    /// its OWN content via a per-`RecordKind` match arm) -- this
    /// function has no schema for an arbitrary namespaced kind, so the
    /// caller derives it from the validated body's own join-key field
    /// values FIRST (design.md D4: "mirroring canon-store core's
    /// `resolve_partition`, which derives a record's on-disk path FROM
    /// the record's own fields, never from an out-of-band argument").
    /// [`crate::partition::natural_key_matches_body`] is this
    /// function's OWN defense-in-depth check that the supplied
    /// `natural_key` genuinely traces back to `body`'s own content --
    /// generalized WITHOUT requiring the join-key field NAMES this
    /// function (unlike its canon-plugin caller) never receives.
    ///
    /// REJECTS, loud, BEFORE constructing any filesystem path: a
    /// `namespaced_kind` colliding with a core `RecordKind`, a
    /// `namespaced_kind`/`natural_key` failing the path-safety grammar,
    /// a `natural_key` disagreeing with `body`'s own content (tasks.md
    /// 2.3), or `body`'s own top-level `kind` field disagreeing with
    /// `namespaced_kind` itself (F1's store-layer defense in depth,
    /// [`validate_namespaced_kind_matches_content`]).
    ///
    /// An EXISTING resolved path is NOT automatically an error here
    /// (unlike `write`'s "a git-tier duplicate-path write is a hard
    /// error" -- git-tier-layout-enforcement spec): since the path's own
    /// suffix IS the content digest (`partition.rs` module doc), a path
    /// that already exists is EXPECTED to be byte-identical content
    /// (the same reasoning `R2Tier::write` documents), so a genuinely
    /// matching resubmission reports `deduped: true` and performs no new
    /// write -- the idempotence a repeatable overlay-sync run needs
    /// (design.md testing section: "run twice over an unchanged
    /// inventory writes zero new overlay records"). That expectation is
    /// VERIFIED, never assumed: the existing file's own bytes are read
    /// and compared against the incoming `body` before this function
    /// ever reports success over them -- a 12-hex-digest collision or a
    /// hand-tampered file at the SAME path holding DIFFERENT content is
    /// a loud `StoreError::Layout`, never a silent `deduped: true`.
    pub fn write_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: RawRecord,
    ) -> Result<NamespacedWriteReceipt, StoreError> {
        self.write_namespaced_batch(namespaced_kind, &[(key, &body)])
            .pop()
            .expect("one answer for one record")
    }

    /// [`GitTier::write_namespaced`] for many records of one kind, `(natural_key, body)`: one answer for each, in order, a
    /// record that is refused or cannot be written leaving the others as they are. The files are synced together
    /// ([`crate::atomic::write_atomic_all`]), so none is known to be on disk before the call returns.
    pub fn write_namespaced_batch(
        &self,
        namespaced_kind: &str,
        records: &[(&[String], &RawRecord)],
    ) -> Vec<Result<NamespacedWriteReceipt, StoreError>> {
        // what this call is about to write: a second record of one path is a resubmission of the first, or a conflict
        let mut planned: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
        let mut answers: Vec<_> = records
            .iter()
            .map(|(key, body)| {
                let (mut receipt, absolute, canonical) =
                    self.plan_namespaced(namespaced_kind, key, body)?;
                if !receipt.deduped {
                    match planned.entry(absolute) {
                        Entry::Vacant(free) => {
                            free.insert(canonical);
                        }
                        Entry::Occupied(taken) if *taken.get() == canonical => {
                            receipt.deduped = true;
                        }
                        Entry::Occupied(_) => {
                            return Err(StoreError::KeyConflict {
                                location: receipt.location,
                            })
                        }
                    }
                }
                Ok(receipt)
            })
            .collect();
        let files: Vec<(&Path, &[u8])> = planned
            .iter()
            .map(|(path, bytes)| (path.as_path(), bytes.as_slice()))
            .collect();
        let failed: HashMap<&Path, std::io::Error> = files
            .iter()
            .zip(crate::atomic::write_atomic_all(&files))
            .filter_map(|((path, _), written)| written.err().map(|e| (*path, e)))
            .collect();
        if !failed.is_empty() {
            for answer in &mut answers {
                let Ok(receipt) = answer else { continue };
                if let Some(e) = failed.get(self.absolute(Path::new(&receipt.location)).as_path()) {
                    *answer = Err(std::io::Error::new(e.kind(), e.to_string()).into());
                }
            }
        }
        // A record found written may be one whose call ended before its directories were synced.
        let found: BTreeSet<PathBuf> = answers
            .iter()
            .flatten()
            .filter(|receipt| receipt.deduped)
            .flat_map(|receipt| Path::new(&receipt.location).ancestors().skip(1))
            .map(|dir| self.root.join(dir))
            .collect();
        for dir in &found {
            let Err(e) = crate::atomic::sync_dir(dir) else {
                continue;
            };
            for answer in &mut answers {
                if answer.as_ref().is_ok_and(|receipt| {
                    receipt.deduped && self.absolute(Path::new(&receipt.location)).starts_with(dir)
                }) {
                    *answer = Err(std::io::Error::new(e.kind(), e.to_string()).into());
                }
            }
        }
        answers
    }

    /// What [`GitTier::write_namespaced`] would do, without writing: the
    /// same validation and the same refusal, and the receipt it would
    /// return (`deduped` when the identical record is already stored).
    pub fn check_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: &RawRecord,
    ) -> Result<NamespacedWriteReceipt, StoreError> {
        self.plan_namespaced(namespaced_kind, key, body)
            .map(|(receipt, _, _)| receipt)
    }

    fn plan_namespaced(
        &self,
        namespaced_kind: &str,
        key: &[String],
        body: &RawRecord,
    ) -> Result<(NamespacedWriteReceipt, PathBuf, Vec<u8>), StoreError> {
        crate::partition::validate_namespaced_kind(namespaced_kind)?;
        let components = crate::partition::overlay_components(key)?;
        crate::partition::overlay_key_matches_body(key, &body.0)?;
        validate_namespaced_kind_matches_content(namespaced_kind, &body.0)?;

        let digest = content_digest(&body.0);
        let relative =
            canon_model::layout::name(&components, &digest).relative_path(namespaced_kind, "json");
        let absolute = self.absolute(&relative);

        // The canonical bytes this write would produce. `serde_json::Value`
        // is a `BTreeMap` workspace-wide (no `preserve_order` feature), so
        // `to_vec_pretty` is DETERMINISTIC for a given Value -- the same
        // sorted-key form `content_digest` hashes over. Dedup compares and
        // the write emits exactly these bytes, so a genuine idempotent
        // resubmission is always byte-identical while any file at the path
        // that is NOT the canonical serialization (an 8-hex digest collision,
        // or a tampered / hand-edited / non-canonical file) is caught.
        let canonical = serde_json::to_vec_pretty(&body.0)?;

        let deduped = absolute.exists();
        if deduped && std::fs::read(&absolute)? != canonical {
            return Err(StoreError::KeyConflict {
                location: relative.display().to_string(),
            });
        }
        let receipt = NamespacedWriteReceipt {
            namespaced_kind: namespaced_kind.to_string(),
            location: relative.display().to_string(),
            digest,
            deduped,
        };
        Ok((receipt, absolute, canonical))
    }

    /// [`GitTier::write_namespaced`]'s read-side twin (s16 tasks.md
    /// 2.2), mirroring [`GitTier::scan_kind_where`]'s walk over an
    /// arbitrary namespaced-kind STRING instead of a closed
    /// [`RecordKind`]. Rejects the SAME `namespaced_kind` collision/
    /// grammar violations `write_namespaced` does (tasks.md 2.3, defense
    /// in depth) before touching disk.
    ///
    /// Unlike `scan_kind_where`, this cannot validate a found record's
    /// full expected relative path (that needs `resolve_partition`'s
    /// per-`RecordKind` natural-key extraction, unavailable for an
    /// arbitrary namespaced kind) -- instead it validates the THREE
    /// things that generalize without a schema, every one of them the
    /// CANONICAL path shape `write_namespaced` itself constructs
    /// (`kind={namespaced_kind}/{natural_key}__{digest12}.json`, no
    /// nested subdirectory): (1) the path is FLAT, exactly one
    /// component below `kind={namespaced_kind}/` -- a nested path (e.g.
    /// an `attic/` subdirectory) is never a record `write_namespaced`
    /// could have produced; (2) the file extension is `.json`; (3) the
    /// filename's own `__{digest12}` suffix is present, exactly 12
    /// lowercase-hex characters, AND agrees with `content_digest` of
    /// the file's OWN parsed content -- the same self-consistency
    /// `write_namespaced` itself just wrote. F1's store-layer defense
    /// in depth ([`validate_namespaced_kind_matches_content`]) also
    /// runs here: a found record whose own body `kind` disagrees with
    /// `namespaced_kind` is excluded too. Any of these failing is
    /// reported as a violation and skipped -- never aborting the rest
    /// of the scan (mirrors `scan_kind_where`'s own skip-not-crash
    /// discipline).
    pub fn scan_namespaced_kind(&self, namespaced_kind: &str) -> Result<ScanResult, StoreError> {
        crate::partition::validate_namespaced_kind(namespaced_kind)?;

        let mut records = Vec::new();
        let mut violations = Vec::new();
        let kind_dir = self.root.join(format!("kind={namespaced_kind}"));
        if !kind_dir.exists() {
            return Ok((records, violations));
        }
        for entry in walkdir::WalkDir::new(&kind_dir)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let absolute = entry.path();
            let relative = absolute
                .strip_prefix(&self.root)
                .expect("walked entries are under root")
                .to_path_buf();

            // F3: the canonical overlay path shape `write_namespaced`
            // writes is FLAT (`kind={namespaced_kind}/{file}.json`, no
            // nested subdirectory below the kind dir) -- a path this
            // shape check rejects can never have come from
            // `write_namespaced` itself, so it is a layout violation,
            // never a candidate record, before its content is even
            // read.
            if relative.components().count() != 2 {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "overlay path is nested under its kind directory -- write_namespaced only ever writes one flat level deep".to_string(),
                ));
                continue;
            }
            if absolute.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "overlay path does not end in `.json`".to_string(),
                ));
                continue;
            }

            let bytes = std::fs::read(absolute)?;
            let json: serde_json::Value = match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(e) => {
                    violations.push(EvidenceViolation::new(
                        FailureClass::Malformed,
                        relative.display().to_string(),
                        e.to_string(),
                    ));
                    continue;
                }
            };

            if let Err(violation) = validate_namespaced_kind_matches_content(namespaced_kind, &json)
            {
                violations.push(violation);
                continue;
            }

            let digest = content_digest(&json);
            let stem = absolute
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default();
            if crate::partition::is_old_stem(stem) {
                violations.push(crate::partition::old_layout(&relative));
                continue;
            }
            let Some((key, suffix)) = canon_model::layout::split_stem(stem) else {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "filename is not `<key>_<digest8>` (the digest is 8 lowercase-hex characters)"
                        .to_string(),
                ));
                continue;
            };
            if let Err(violation) =
                canon_model::envelope_check::validate_optional_overlay_digest(&json)
            {
                violations.push(at_file(violation, &relative));
                continue;
            }
            if suffix != digest {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    format!("filename digest suffix disagrees with content digest `{digest}`"),
                ));
                continue;
            }
            if !crate::partition::overlay_name_matches_body(key, &json) {
                violations.push(EvidenceViolation::new(
                    FailureClass::Malformed,
                    relative.display().to_string(),
                    "filename key does not match the join-key field values in the record body"
                        .to_string(),
                ));
                continue;
            }
            records.push((relative, RawRecord(json)));
        }
        Ok((records, violations))
    }

    /// Verify optional JCS `digest` fields across every namespaced overlay kind
    /// directory (`kind=<ns>.<kind>`) without exposing overlay record payloads.
    pub fn verify_overlay_digests(&self) -> Result<Vec<EvidenceViolation>, StoreError> {
        let mut violations = Vec::new();
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(violations),
            Err(source) => {
                return Err(StoreError::Scan {
                    path: self.root.clone(),
                    source,
                })
            }
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(kind_str) = name.strip_prefix("kind=") else {
                continue;
            };
            if RecordKind::ALL.iter().any(|k| k.as_str() == kind_str) {
                continue;
            }
            if let Ok((_, ns_violations)) = self.scan_namespaced_kind(kind_str) {
                for v in ns_violations {
                    if v.class == FailureClass::RecordDigestMismatch {
                        violations.push(v);
                    }
                }
            }
        }
        Ok(violations)
    }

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
    fn plan_write(&self, record: &dyn StoredRecord) -> Result<(PlannedWrite, String), StoreError> {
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
    fn plan_evidence(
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
    fn scan_evidence(&self) -> Result<SharedScanResult, StoreError> {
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
    fn archived_evidence(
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
        violations.extend(evidence_files::each_archived(ledger, &files, wanted, each)?);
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
    fn purgeable(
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
                return Ok((records, violations))
            }
            Err(source) => {
                return Err(StoreError::Scan {
                    path: self.absolute(dir),
                    source,
                })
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
            eprintln!("canon: wrote {} but could not archive the versions it supersedes ({e}); `canon ledger compact` moves them", receipt.location);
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
                eprintln!("canon: wrote {} but could not archive the versions it supersedes ({e}); `canon ledger compact` moves them", write.relative.display());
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
mod tests {
    use canon_model::envelope::{Actor, Envelope};
    use canon_model::ids::{ChangeId, ProjectId, RoleId, ScenarioId, SpecDigest};
    use canon_model::records::{Change, ChangeStatus, Scenario};
    use chrono::Utc;

    use super::*;

    fn actor() -> Actor {
        Actor::new("test-agent", RoleId::parse("implementer").unwrap())
    }

    #[test]
    fn write_then_read_round_trips_a_flat_kind() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let change = Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse("s2-tiered-storage").unwrap(),
            "S2",
            "tiered storage",
            ChangeStatus::InProgress,
        );
        let receipt = tier.write(&change).unwrap();
        assert!(!receipt.deduped);
        assert!(receipt.location.starts_with("kind=change/"));

        let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        assert!(
            result.violations.is_empty(),
            "unexpected violations: {:?}",
            result.violations
        );
        assert_eq!(result.records.len(), 1);
        assert_eq!(result.records[0].0["change_id"], "s2-tiered-storage");
    }

    fn change_named(id: &str) -> Change {
        Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse(id).unwrap(),
            "S2",
            "tiered storage",
            ChangeStatus::InProgress,
        )
    }

    fn set_age(path: &Path, age: std::time::Duration) {
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
    }

    /// A scan repeated in one process reads what the disk holds now: an
    /// edited file (same size, newer time), a deleted one and a new one are
    /// all seen, memoized files included.
    #[test]
    fn a_repeated_scan_sees_an_edited_deleted_and_added_file() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let hour = std::time::Duration::from_secs(3600);
        let kept = tier.write(&change_named("kept-change")).unwrap().location;
        let edited = tier.write(&change_named("edited-change")).unwrap().location;
        let gone = tier.write(&change_named("gone-change")).unwrap().location;
        for location in [&kept, &edited, &gone] {
            set_age(&dir.path().join(location), hour);
        }
        let first = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        assert_eq!((first.records.len(), first.violations.len()), (3, 0));

        let edited_path = dir.path().join(&edited);
        let same_size_garbage =
            vec![b'x'; usize::try_from(std::fs::metadata(&edited_path).unwrap().len()).unwrap()];
        std::fs::write(&edited_path, same_size_garbage).unwrap();
        set_age(
            &edited_path,
            hour.checked_sub(std::time::Duration::from_secs(5)).unwrap(),
        );
        std::fs::remove_file(dir.path().join(&gone)).unwrap();
        tier.write(&change_named("added-change")).unwrap();

        let second = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        let ids: Vec<&str> = second
            .records
            .iter()
            .map(|r| r.0["change_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["added-change", "kept-change"]);
        assert_eq!(
            second.violations.len(),
            1,
            "the edited file is read again and refused: {:?}",
            second.violations
        );
    }

    /// `read_shared` returns what `read` does, and a repeat scan of
    /// unchanged, settled files hands out the rows the cache holds instead
    /// of copies of them.
    #[test]
    fn a_shared_read_matches_read_and_reuses_the_cached_rows() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let hour = std::time::Duration::from_secs(3600);
        for id in ["first-change", "second-change"] {
            let location = tier.write(&change_named(id)).unwrap().location;
            set_age(&dir.path().join(location), hour);
        }
        let query = TierQuery::kind(RecordKind::Change);
        let owned = tier.read(&query).unwrap();
        let first = tier.read_shared(&query).unwrap();
        let second = tier.read_shared(&query).unwrap();

        assert_eq!(
            first
                .records
                .iter()
                .map(std::convert::AsRef::as_ref)
                .collect::<Vec<_>>(),
            owned.records.iter().collect::<Vec<_>>()
        );
        assert!(
            first
                .records
                .iter()
                .zip(&second.records)
                .all(|(a, b)| Arc::ptr_eq(a, b)),
            "a repeat scan shares the cached rows"
        );
        assert_eq!(second.into_owned().records, owned.records);
    }

    /// The versions a reader sees, as a sorted list that keeps duplicates: digest and `at` of each record.
    fn versions_of(
        records: impl IntoIterator<Item = RawRecord>,
    ) -> Vec<(String, chrono::DateTime<chrono::Utc>)> {
        let mut versions: Vec<_> = records
            .into_iter()
            .map(|raw| {
                (
                    crate::partition::content_digest(&raw.0),
                    crate::tier::raw_record_at(&raw),
                )
            })
            .collect();
        versions.sort();
        versions
    }

    fn visited(
        tier: &GitTier,
        kind: RecordKind,
    ) -> Result<(Vec<RawRecord>, Vec<EvidenceViolation>), StoreError> {
        let mut records = Vec::new();
        let violations = tier.visit(&TierQuery::kind(kind), |raw| records.push(raw))?;
        Ok((records, violations))
    }

    /// A visit hands out the versions `read` returns, across the batches a large kind is read in.
    #[test]
    fn a_visit_yields_the_versions_a_read_returns() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        for n in 0..300 {
            tier.write(&change_named(&format!("change-{n:03}")))
                .unwrap();
        }
        let read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        let (records, violations) = visited(&tier, RecordKind::Change).unwrap();
        assert_eq!(records.len(), 300);
        assert!(violations.is_empty() && read.violations.is_empty());
        assert_eq!(versions_of(records), versions_of(read.records));
    }

    /// A file a scan reports instead of returning is reported by a visit too, and the visit succeeds.
    #[test]
    fn a_visit_reports_a_file_a_read_refuses_and_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        for id in ["first-change", "second-change"] {
            tier.write(&change_named(id)).unwrap();
        }
        std::fs::write(
            dir.path().join("kind=change/not-a-record.json"),
            b"{ not json",
        )
        .unwrap();
        let read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        let (records, violations) = visited(&tier, RecordKind::Change).unwrap();
        assert_eq!((read.violations.len(), violations.len()), (1, 1));
        assert_eq!(versions_of(records), versions_of(read.records));
    }

    /// A link is refused by a visit as by a scan: an error, never a skipped file.
    #[cfg(unix)]
    #[test]
    fn a_visit_refuses_a_symlink_as_a_scan_does() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let location = tier.write(&change_named("linked-change")).unwrap().location;
        std::os::unix::fs::symlink(
            dir.path().join(&location),
            dir.path().join("kind=change/link.json"),
        )
        .unwrap();
        assert!(matches!(
            tier.read(&TierQuery::kind(RecordKind::Change)),
            Err(StoreError::Policy(_))
        ));
        assert!(matches!(
            visited(&tier, RecordKind::Change),
            Err(StoreError::Policy(_))
        ));
    }

    /// A kind big enough to be read by several threads comes back in
    /// path order, as the sequential scan returns it.
    #[test]
    fn a_large_kind_is_read_in_path_order() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let mut expected: Vec<String> = (0..80).map(|n| format!("change-{n:02}")).collect();
        for id in &expected {
            tier.write(&change_named(id)).unwrap();
        }
        expected.sort();
        let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        let ids: Vec<String> = result
            .records
            .iter()
            .map(|r| r.0["change_id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, expected);
    }

    #[test]
    fn write_then_read_round_trips_a_scenario_named_by_project_and_scenario_id() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let scenario = Scenario::new(
            Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        let receipt = tier.write(&scenario).unwrap();
        assert!(
            receipt
                .location
                .starts_with("kind=scenario/root_world.firstbuy-hotdeal.26_"),
            "no area= level (R1), got {}",
            receipt.location
        );

        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert_eq!(result.records.len(), 1);
    }

    /// Thousands of scenario files are written at once by the first write in a fresh clone, so none of them is synced; a
    /// record of the ledger is.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn a_scenario_index_file_is_written_without_a_sync_and_a_record_is_synced() {
        use crate::atomic::trace::{self, Event};
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let scenario = |id: &str| {
            Scenario::new(
                Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
                ProjectId::parse("root").unwrap(),
                ScenarioId::parse(id).unwrap(),
                "title",
                "",
                SpecDigest::of(b"fixture .feature bytes"),
            )
        };
        let change = |id: &str| {
            Change::new(
                Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
                ChangeId::parse(id).unwrap(),
                "title",
                "summary",
                ChangeStatus::InProgress,
            )
        };
        let syncs = || {
            trace::take()
                .into_iter()
                .filter(|event| !matches!(event, Event::Rename { .. }))
                .count()
        };
        // The first write of each kind makes its directory and is synced either way.
        tier.write(&scenario("world.hotdeal.01")).unwrap();
        tier.write(&change("first")).unwrap();
        trace::take();

        tier.write(&scenario("world.hotdeal.02")).unwrap();
        assert_eq!(syncs(), 0, "the index is not synced");
        tier.write(&change("second")).unwrap();
        assert_eq!(syncs(), 2, "a record's file and its directory are synced");
        assert_eq!(
            tier.read(&TierQuery::kind(RecordKind::Scenario))
                .unwrap()
                .records
                .len(),
            2
        );
    }

    #[test]
    fn duplicate_write_is_rejected_not_silently_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let envelope = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
        let change = Change::new(
            envelope,
            ChangeId::parse("s2-tiered-storage").unwrap(),
            "S2",
            "x",
            ChangeStatus::Proposed,
        );
        tier.write(&change).unwrap();
        let err = tier.write(&change).unwrap_err();
        assert!(
            matches!(err, StoreError::DuplicatePath { .. }),
            "expected DuplicatePath, got {err:?}"
        );
    }

    #[test]
    fn a_correction_with_different_content_is_a_new_append_not_a_collision() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let id = ChangeId::parse("s2-tiered-storage").unwrap();
        let e1 = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
        let e2 = Envelope::new(1, RecordKind::Change, Utc::now(), actor());
        let first = Change::new(e1, id.clone(), "S2", "draft", ChangeStatus::Proposed);
        let second = Change::new(e2, id, "S2", "draft", ChangeStatus::InProgress);
        tier.write(&first).unwrap();
        tier.write(&second).unwrap(); // different `status` => different digest => different path, not rejected
        let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        assert_eq!(result.records.len(), 2);
    }

    #[test]
    fn since_filter_excludes_older_records() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let old_at = Utc::now() - chrono::Duration::days(10);
        let new_at = Utc::now();
        let old = Change::new(
            Envelope::new(1, RecordKind::Change, old_at, actor()),
            ChangeId::parse("old-change").unwrap(),
            "old",
            "x",
            ChangeStatus::Completed,
        );
        let new = Change::new(
            Envelope::new(1, RecordKind::Change, new_at, actor()),
            ChangeId::parse("new-change").unwrap(),
            "new",
            "x",
            ChangeStatus::Proposed,
        );
        tier.write(&old).unwrap();
        tier.write(&new).unwrap();
        let cutoff = Utc::now() - chrono::Duration::days(1);
        let result = tier
            .read(&TierQuery::kind(RecordKind::Change).since(cutoff))
            .unwrap();
        assert_eq!(result.records.len(), 1);
        assert_eq!(result.records[0].0["change_id"], "new-change");
    }

    #[test]
    fn scan_order_is_sorted_lexicographically_not_creation_order() {
        // s21 D4/spec `cross-tier-supersession`: writing `zzz-change`
        // BEFORE `aaa-change` (reverse-lexicographic creation order) —
        // if the scan trusted raw filesystem directory-entry order it
        // would very likely return them in that same, non-sorted,
        // creation order. The sorted scan must return `aaa-change`
        // first regardless of which one was written first.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let zzz = Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse("zzz-change").unwrap(),
            "zzz",
            "x",
            ChangeStatus::Proposed,
        );
        let aaa = Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse("aaa-change").unwrap(),
            "aaa",
            "x",
            ChangeStatus::Proposed,
        );
        tier.write(&zzz).unwrap();
        tier.write(&aaa).unwrap();

        let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        assert_eq!(result.records.len(), 2);
        let ids: Vec<&str> = result
            .records
            .iter()
            .map(|r| r.0["change_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids,
            vec!["aaa-change", "zzz-change"],
            "sorted (lexicographic-by-path) order, never creation order"
        );

        // Two scans of an unchanged directory must agree byte-for-byte.
        let second_read = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        let second_ids: Vec<&str> = second_read
            .records
            .iter()
            .map(|r| r.0["change_id"].as_str().unwrap())
            .collect();
        assert_eq!(
            ids, second_ids,
            "two scans of an unchanged directory must return the identical order both times"
        );
    }

    #[test]
    fn a_preexisting_misfiled_file_is_flagged_on_read_and_excluded() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        // Area-scoped `scenario` record planted FLAT (no `area=`
        // segment) — a Hive-nested layout is required.
        let bad_dir = dir.path().join("kind=scenario");
        std::fs::create_dir_all(&bad_dir).unwrap();
        std::fs::write(
            bad_dir.join("world.firstbuy-hotdeal.26.json"),
            serde_json::json!({
                "schema": 1, "kind": "scenario", "at": Utc::now().to_rfc3339(),
                "actor": {"agent_id": "a", "role": "implementer"},
                "project_id": "root", "scenario_id": "world.firstbuy-hotdeal.26", "title": "t"
            })
            .to_string(),
        )
        .unwrap();

        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert!(
            result.records.is_empty(),
            "misfiled record must be excluded from records"
        );
        assert_eq!(result.violations.len(), 1);
        assert_eq!(result.violations[0].class, FailureClass::Malformed);
    }

    #[test]
    fn a_name_disagreeing_with_the_content_key_is_a_layout_violation() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        // The name says `world.firstbuy-hotdeal.26`, but the content's
        // scenario_id is `promise-date.play.03` — the parity-harness
        // six-mismatch gotcha, planted directly.
        let kind_dir = dir.path().join("kind=scenario");
        std::fs::create_dir_all(&kind_dir).unwrap();
        std::fs::write(
            kind_dir.join("root_world.firstbuy-hotdeal.26_aaaaaaaa.json"),
            serde_json::json!({
                "schema": 1, "kind": "scenario", "at": Utc::now().to_rfc3339(),
                "actor": {"agent_id": "a", "role": "implementer"},
                "project_id": "root", "scenario_id": "promise-date.play.03", "title": "t"
            })
            .to_string(),
        )
        .unwrap();

        let result = tier.read(&TierQuery::kind(RecordKind::Scenario)).unwrap();
        assert!(result.records.is_empty());
        assert_eq!(result.violations.len(), 1);
        assert!(
            result.violations[0]
                .detail
                .contains("root_promise-date.play.03_"),
            "detail: {}",
            result.violations[0].detail
        );
    }

    #[test]
    fn malformed_json_is_skipped_not_crashed_on() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let kind_dir = dir.path().join("kind=change");
        std::fs::create_dir_all(&kind_dir).unwrap();
        std::fs::write(
            kind_dir.join("not-json__abcdef123456.json"),
            "{not valid json",
        )
        .unwrap();

        let result = tier.read(&TierQuery::kind(RecordKind::Change)).unwrap();
        assert!(result.records.is_empty());
        assert_eq!(result.violations.len(), 1);
    }

    /// A record that parses as JSON and sits at its own layout path but
    /// fails the body schema is reported against that file — the
    /// operator has to be able to open what the gate is refusing.
    #[test]
    fn a_schema_invalid_record_is_reported_against_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let record = canon_model::EvidenceRecord::new(
            Envelope::new(1, RecordKind::Evidence, Utc::now(), actor()),
            Some(canon_model::TaskId::parse("s5#1.7").unwrap()),
            None,
            None,
            canon_model::EvidenceVerdict::Faithful,
        );
        let valid = serde_json::to_value(&record).unwrap();

        let mut bad_verdict = valid.clone();
        bad_verdict["verdict"] = serde_json::json!("not-a-verdict");
        let mut no_agent = valid;
        no_agent["actor"]
            .as_object_mut()
            .unwrap()
            .remove("agent_id");

        let mut planted = Vec::new();
        for body in [bad_verdict, no_agent] {
            let relative = expected_relative_path(RecordKind::Evidence, &body).unwrap();
            std::fs::create_dir_all(dir.path().join(&relative).parent().unwrap()).unwrap();
            std::fs::write(
                dir.path().join(&relative),
                serde_json::to_string(&body).unwrap() + "\n",
            )
            .unwrap();
            planted.push(format!("{}:1", relative.display()));
        }

        let result = tier.read(&TierQuery::kind(RecordKind::Evidence)).unwrap();
        assert!(result.records.is_empty(), "{:?}", result.records);
        let mut subjects: Vec<_> = result
            .violations
            .iter()
            .map(|v| v.subject.clone())
            .collect();
        subjects.sort();
        planted.sort();
        assert_eq!(
            subjects, planted,
            "every refusal names its file: {:?}",
            result.violations
        );
        assert!(
            result
                .violations
                .iter()
                .any(|v| v.detail.starts_with("actor.agent_id: ")),
            "the field a validator named moves into the detail: {:?}",
            result.violations
        );
    }

    #[test]
    fn scan_corpus_skips_and_reports_an_unrecognized_kind_directory_never_as_malformed() {
        // scenario-spine-layout spec: "An unrecognized kind=<x>/
        // directory is skipped and reported as foreign-namespace" —
        // the forward-compat seam for a future s16 plugin kind.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let foreign_dir = dir.path().join("kind=plugin-widget");
        std::fs::create_dir_all(&foreign_dir).unwrap();
        std::fs::write(foreign_dir.join("some-record.json"), "{not even valid json").unwrap();

        let change = Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse("s2-tiered-storage").unwrap(),
            "S2",
            "x",
            ChangeStatus::Proposed,
        );
        tier.write(&change).unwrap();

        let result = tier.scan_corpus().unwrap();
        assert_eq!(
            result.foreign_namespaces,
            vec![ForeignNamespace {
                kind: "plugin-widget".to_string()
            }]
        );
        assert!(
            result.violations.is_empty(),
            "an unrecognized kind dir must never contribute a malformed violation: {:?}",
            result.violations
        );
        assert_eq!(
            result.records.len(),
            1,
            "the one recognized `change` record must still be scanned normally"
        );
        assert_eq!(result.records[0].0, RecordKind::Change);
    }

    #[test]
    fn scan_corpus_still_fails_a_malformed_record_under_a_known_kind() {
        // Only an UNRECOGNIZED kind directory is skipped+reported — a
        // malformed record under a recognized `kind=<x>/` directory
        // still fails exactly as before (spec: "the new rule changes
        // behavior ONLY for unrecognized kind directories").
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let kind_dir = dir.path().join("kind=change");
        std::fs::create_dir_all(&kind_dir).unwrap();
        std::fs::write(
            kind_dir.join("not-json__abcdef123456.json"),
            "{not valid json",
        )
        .unwrap();

        let result = tier.scan_corpus().unwrap();
        assert!(
            result.foreign_namespaces.is_empty(),
            "a known kind must never be reported as foreign-namespace"
        );
        assert!(result.records.is_empty());
        assert_eq!(
            result.violations.len(),
            1,
            "a malformed record under a known kind must still fail loud"
        );
        assert_eq!(result.violations[0].class, FailureClass::Malformed);
    }

    #[test]
    fn scan_corpus_scans_every_recognized_kind_exactly_as_a_per_kind_read_would() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let change = Change::new(
            Envelope::new(1, RecordKind::Change, Utc::now(), actor()),
            ChangeId::parse("s2-tiered-storage").unwrap(),
            "S2",
            "x",
            ChangeStatus::Proposed,
        );
        let scenario = Scenario::new(
            Envelope::new(1, RecordKind::Scenario, Utc::now(), actor()),
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        tier.write(&change).unwrap();
        tier.write(&scenario).unwrap();

        let result = tier.scan_corpus().unwrap();
        assert!(result.violations.is_empty());
        assert!(result.foreign_namespaces.is_empty());
        assert_eq!(result.records.len(), 2);
        assert!(result
            .records
            .iter()
            .any(|(kind, _, _)| *kind == RecordKind::Change));
        assert!(result
            .records
            .iter()
            .any(|(kind, _, _)| *kind == RecordKind::Scenario));
    }

    /// A well-formed `porting.coverage`-shaped overlay body -- canon-store's
    /// own tests never depend on `canon-plugin`, so this is a plain
    /// hand-built JSON body, not an `OverlayEnvelope`/`OverlayDecl`.
    fn overlay_body(project_id: &str, scenario_id: &str, covered: bool) -> RawRecord {
        RawRecord(serde_json::json!({
            "schema": 1,
            "kind": "porting.coverage",
            "at": Utc::now().to_rfc3339(),
            "actor": {"agent_id": "porting-sync", "role": "implementer"},
            "project_id": project_id,
            "scenario_id": scenario_id,
            "covered": covered,
        }))
    }

    /// A call that ended between its renames and its directory syncs left names a power cut can still take: the next one
    /// syncs the directories of what it finds written.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn a_resubmitted_record_has_its_directories_synced_again() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let body = overlay_body("root", "world.hotdeal.01", true);
        let key = ["root".to_string(), "world.hotdeal.01".to_string()];
        tier.write_namespaced("porting.coverage", &key, body.clone())
            .unwrap();
        crate::atomic::trace::take();
        let again = tier
            .write_namespaced("porting.coverage", &key, body)
            .unwrap();
        assert!(again.deduped);
        let synced = crate::atomic::trace::take();
        for folder in [
            dir.path().join("kind=porting.coverage"),
            dir.path().to_path_buf(),
        ] {
            assert!(
                synced.contains(&crate::atomic::trace::Event::DirSync(folder.clone())),
                "{folder:?}: {synced:?}"
            );
        }
    }

    #[test]
    fn write_namespaced_then_scan_namespaced_kind_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let body = overlay_body("root", "world.hotdeal.01", true);
        let receipt = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body,
            )
            .unwrap();
        assert!(!receipt.deduped);
        assert_eq!(receipt.namespaced_kind, "porting.coverage");
        assert!(
            receipt
                .location
                .starts_with("kind=porting.coverage/root_world.hotdeal.01_"),
            "got {}",
            receipt.location
        );

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(
            violations.is_empty(),
            "unexpected violations: {violations:?}"
        );
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].1 .0["scenario_id"], "world.hotdeal.01");
    }

    #[test]
    fn write_namespaced_byte_identical_resubmission_dedupes_to_same_path_never_erroring() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let envelope_at = Utc::now().to_rfc3339();
        let body = || {
            RawRecord(serde_json::json!({
                "schema": 1, "kind": "porting.coverage", "at": envelope_at,
                "actor": {"agent_id": "porting-sync", "role": "implementer"},
                "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
            }))
        };
        let first = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap();
        assert!(!first.deduped);
        let second = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap();
        assert!(
            second.deduped,
            "byte-identical resubmission must dedupe, never a rejected-duplicate error"
        );
        assert_eq!(first.location, second.location);
        assert_eq!(first.digest, second.digest);

        let (records, _) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert_eq!(
            records.len(),
            1,
            "a dedup no-op must never create a second distinct file"
        );
    }

    #[test]
    fn write_namespaced_a_tampered_existing_path_with_different_content_is_rejected_not_deduped() {
        // F2: the resolved path already exists, but its on-disk bytes
        // are DIFFERENT from the incoming body -- a 12-hex digest
        // collision or a hand-tampered file. This must never be
        // silently reported as `deduped: true` over different content.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let envelope_at = Utc::now().to_rfc3339();
        let body = || {
            RawRecord(serde_json::json!({
                "schema": 1, "kind": "porting.coverage", "at": envelope_at,
                "actor": {"agent_id": "porting-sync", "role": "implementer"},
                "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
            }))
        };
        let receipt = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap();
        assert!(!receipt.deduped);

        // Hand-tamper the file at the exact resolved path: same
        // location, deliberately different content.
        std::fs::write(
            dir.path().join(&receipt.location),
            serde_json::json!({"tampered": true}).to_string(),
        )
        .unwrap();

        // Resubmitting the SAME logical body resolves to the SAME
        // digest-suffixed path (`body()` is deterministic) -- an
        // identical resubmission would normally dedupe, but the file
        // now sitting there is NOT what it claims to be.
        let err = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::KeyConflict { .. }),
            "expected a loud KeyConflict rejection (R7), got {err:?}"
        );
    }

    #[test]
    fn write_namespaced_a_same_value_but_non_canonical_bytes_file_is_rejected_not_deduped() {
        // F2 (byte-level, not merely semantic): a file at the resolved
        // path holding the SAME logical JSON Value but NON-canonical bytes
        // (compact rather than the sorted-key pretty form the write emits)
        // is not what `write_namespaced` would have written, so dedup must
        // reject it loudly rather than report `deduped: true` over bytes it
        // did not author. Guards the corpus invariant that every namespaced
        // file is exactly canon's canonical serialization.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let envelope_at = Utc::now().to_rfc3339();
        let body = || {
            RawRecord(serde_json::json!({
                "schema": 1, "kind": "porting.coverage", "at": envelope_at,
                "actor": {"agent_id": "porting-sync", "role": "implementer"},
                "project_id": "root", "scenario_id": "world.hotdeal.01", "covered": true,
            }))
        };
        let receipt = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap();
        assert!(!receipt.deduped);

        // Overwrite with the SAME Value serialized COMPACT (to_string) --
        // parses back to an equal Value, but differs byte-for-byte from the
        // sorted-key pretty form on disk.
        let compact = serde_json::to_string(&body().0).unwrap();
        let pretty = serde_json::to_vec_pretty(&body().0).unwrap();
        assert_ne!(
            compact.as_bytes(),
            pretty.as_slice(),
            "the two serializations must actually differ"
        );
        std::fs::write(dir.path().join(&receipt.location), &compact).unwrap();

        let err = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body(),
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::KeyConflict { .. }), "a same-Value but non-canonical-bytes file must be a loud KeyConflict rejection, got {err:?}");
    }

    #[test]
    fn write_namespaced_logically_different_body_same_join_key_appends_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let first_body = overlay_body("root", "world.hotdeal.01", false);
        let second_body = overlay_body("root", "world.hotdeal.01", true); // covered flips false -> true
        let first = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                first_body,
            )
            .unwrap();
        let second = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                second_body,
            )
            .unwrap();
        assert!(
            !second.deduped,
            "a logically different body must be a genuine append, not a dedup"
        );
        assert_ne!(
            first.location, second.location,
            "different content must resolve to a different digest-suffixed path"
        );

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(violations.is_empty());
        assert_eq!(
            records.len(),
            2,
            "the first record must never be deleted or overwritten by the second"
        );
        assert!(
            dir.path().join(&first.location).exists(),
            "first record's file must still exist unchanged"
        );
    }

    #[test]
    fn write_namespaced_rejects_namespaced_kind_colliding_with_a_core_recordkind() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let err = tier
            .write_namespaced(
                "scenario",
                &["x".to_string()],
                RawRecord(serde_json::json!({})),
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected a Layout rejection, got {err:?}"
        );
        assert!(
            !dir.path().join("kind=scenario").exists(),
            "a core kind directory must never be touched by a namespaced write"
        );
    }

    #[test]
    fn write_namespaced_rejects_a_namespaced_kind_failing_the_two_token_kebab_grammar() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        for bad in [
            "porting/coverage",
            "porting",
            "porting.coverage.extra",
            "Porting.Coverage",
            "porting.cov erage",
            "porting..coverage",
        ] {
            let err = tier
                .write_namespaced(
                    bad,
                    &["x".to_string()],
                    RawRecord(serde_json::json!({"x": "x"})),
                )
                .unwrap_err();
            assert!(
                matches!(err, StoreError::Layout(_)),
                "expected `{bad}` rejected as Layout, got {err:?}"
            );
        }
        assert!(
            std::fs::read_dir(dir.path()).unwrap().next().is_none(),
            "no directory must be created for any rejected namespaced_kind"
        );
    }

    #[test]
    fn write_namespaced_rejects_a_natural_key_containing_a_path_traversal_before_touching_disk() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        for bad_key in ["../../etc/passwd", "a/b", "a\\b", "..", ".hidden", "/abs"] {
            let err = tier
                .write_namespaced(
                    "porting.coverage",
                    &[bad_key.to_string()],
                    overlay_body("root", "world.hotdeal.01", true),
                )
                .unwrap_err();
            assert!(
                matches!(err, StoreError::Layout(_)),
                "expected `{bad_key}` rejected as Layout, got {err:?}"
            );
        }
        assert!(
            !dir.path().join("kind=porting.coverage").exists(),
            "no path may be constructed for a rejected natural_key"
        );
    }

    #[test]
    fn write_namespaced_rejects_a_natural_key_disagreeing_with_the_bodys_join_key_values() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        // body carries scenario_id "world.hotdeal.99"; natural_key names ".01" instead.
        let body = overlay_body("root", "world.hotdeal.99", true);
        let err = tier
            .write_namespaced(
                "porting.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body,
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected a Layout rejection, got {err:?}"
        );
        assert!(!dir.path().join("kind=porting.coverage").exists());
    }

    #[test]
    fn write_namespaced_rejects_a_body_kind_disagreeing_with_the_namespaced_kind_argument() {
        // F1 store-layer defense in depth: body's own top-level `kind`
        // must equal the `namespaced_kind` argument -- an overlay can
        // never be written under `kind=<x>/` while its body claims a
        // different kind.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let body = overlay_body("root", "world.hotdeal.01", true); // body kind is "porting.coverage"
        let err = tier
            .write_namespaced(
                "other.coverage",
                &["root".to_string(), "world.hotdeal.01".to_string()],
                body,
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected a Layout rejection, got {err:?}"
        );
        assert!(
            !dir.path().join("kind=other.coverage").exists(),
            "no path may be constructed for a body/namespaced_kind mismatch"
        );
    }

    #[test]
    fn scan_namespaced_kind_of_an_absent_directory_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(records.is_empty());
        assert!(violations.is_empty());
    }

    #[test]
    fn scan_namespaced_kind_rejects_namespaced_kind_colliding_with_a_core_recordkind() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let err = tier.scan_namespaced_kind("scenario").unwrap_err();
        assert!(
            matches!(err, StoreError::Layout(_)),
            "expected a Layout rejection, got {err:?}"
        );
    }

    #[test]
    fn scan_namespaced_kind_skips_malformed_json_and_digest_mismatched_files() {
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let kind_dir = dir.path().join("kind=porting.coverage");
        std::fs::create_dir_all(&kind_dir).unwrap();
        std::fs::write(
            kind_dir.join("not-json__abcdef123456.json"),
            "{not valid json",
        )
        .unwrap();
        // Well-formed JSON, but the filename's digest suffix disagrees
        // with the file's own content -- a planted layout violation, not
        // just a malformed-JSON one.
        std::fs::write(
            kind_dir.join("root__world.hotdeal.02__000000000000.json"),
            serde_json::json!({
                "schema": 1, "kind": "porting.coverage", "at": Utc::now().to_rfc3339(),
                "actor": {"agent_id": "a", "role": "implementer"},
                "project_id": "root", "scenario_id": "world.hotdeal.02", "covered": true,
            })
            .to_string(),
        )
        .unwrap();

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(records.is_empty());
        assert_eq!(violations.len(), 2);
    }

    #[test]
    fn scan_namespaced_kind_excludes_a_planted_file_whose_body_kind_disagrees_with_its_directory() {
        // F1 store-layer defense in depth, scan half: a file living
        // under `kind=porting.coverage/` whose own body `kind` claims
        // a DIFFERENT overlay identity must be excluded/violation-
        // flagged, never returned as an active overlay record.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let kind_dir = dir.path().join("kind=porting.coverage");
        std::fs::create_dir_all(&kind_dir).unwrap();
        let planted = serde_json::json!({
            "schema": 1, "kind": "other.coverage", "at": Utc::now().to_rfc3339(),
            "actor": {"agent_id": "a", "role": "implementer"},
            "project_id": "root", "scenario_id": "world.hotdeal.03", "covered": true,
        });
        let digest = content_digest(&planted);
        std::fs::write(
            kind_dir.join(format!("root__world.hotdeal.03__{digest}.json")),
            planted.to_string(),
        )
        .unwrap();

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(
            records.is_empty(),
            "a body/directory kind mismatch must never be returned as an active record"
        );
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::Malformed);
    }

    #[test]
    fn scan_namespaced_kind_excludes_a_nested_path_and_a_non_json_extension_file() {
        // F3: the canonical overlay path shape is FLAT
        // (`kind=<x>/<file>.json`) -- a nested subdirectory or a
        // non-`.json` extension is a layout violation, never returned,
        // even when the file's own content is otherwise well-formed
        // and its digest suffix is self-consistent.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        let kind_dir = dir.path().join("kind=porting.coverage");
        let nested_dir = kind_dir.join("attic");
        std::fs::create_dir_all(&nested_dir).unwrap();

        let body_a = overlay_body("root", "world.hotdeal.04", true).0;
        let digest_a = content_digest(&body_a);
        std::fs::write(
            nested_dir.join(format!("root__world.hotdeal.04__{digest_a}.json")),
            body_a.to_string(),
        )
        .unwrap();

        let body_b = overlay_body("root", "world.hotdeal.05", true).0;
        let digest_b = content_digest(&body_b);
        std::fs::write(
            kind_dir.join(format!("root__world.hotdeal.05__{digest_b}.txt")),
            body_b.to_string(),
        )
        .unwrap();

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(
            records.is_empty(),
            "neither a nested path nor a non-.json file may be returned as an active record"
        );
        assert_eq!(violations.len(), 2);
    }

    #[test]
    fn scan_namespaced_kind_a_canonical_flat_json_file_still_round_trips() {
        // F3's positive twin: a genuinely canonical flat `.json` file
        // must still round-trip, unaffected by the new layout checks.
        let dir = tempfile::tempdir().unwrap();
        let tier = GitTier::new(dir.path());
        tier.write_namespaced(
            "porting.coverage",
            &["root".to_string(), "world.hotdeal.06".to_string()],
            overlay_body("root", "world.hotdeal.06", true),
        )
        .unwrap();

        let (records, violations) = tier.scan_namespaced_kind("porting.coverage").unwrap();
        assert!(violations.is_empty(), "{violations:?}");
        assert_eq!(records.len(), 1);
    }
    #[cfg(unix)]
    #[test]
    fn purge_rejects_a_symlink_record_instead_of_omitting_it_from_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let source_root = dir.path().join("source");
        let managed_root = dir.path().join("managed");
        let source = GitTier::new(&source_root);
        let managed = GitTier::new(&managed_root);
        let old_at = Utc::now() - chrono::Duration::days(10);
        let change = Change::new(
            Envelope::new(1, RecordKind::Change, old_at, actor()),
            ChangeId::parse("symlinked-old-change").unwrap(),
            "old",
            "x",
            ChangeStatus::Completed,
        );
        let receipt = source.write(&change).unwrap();
        let managed_path = managed_root.join(&receipt.location);
        std::fs::create_dir_all(managed_path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(source_root.join(&receipt.location), &managed_path).unwrap();

        let err = managed
            .purge_before(RecordKind::Change, Utc::now(), false)
            .unwrap_err();
        assert!(
            matches!(&err, StoreError::Policy(detail) if detail.contains("symlink")),
            "expected an explicit symlink policy error, got {err:?}"
        );
    }
}
