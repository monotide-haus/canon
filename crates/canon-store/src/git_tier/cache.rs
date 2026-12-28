//! Reading the files of a tier once: what a path held when it was last read, and how often it was.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::envelope::RecordKind;
use canon_model::evidence::{EvidenceViolation, RawRecord};

use super::names::Candidate;
use super::validate_file;
use crate::tier::StoreError;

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
pub(crate) fn remembered(kind: RecordKind, candidate: &Candidate) -> Option<Loaded> {
    let stamp = candidate.stamp?;
    let memo = FILE_MEMO.lock().expect("file memo lock poisoned");
    let (seen, loaded) = memo.get(&(
        candidate.absolute.clone(),
        kind,
        candidate.one_file_a_record,
    ))?;
    (*seen == stamp).then(|| loaded.clone())
}

pub(crate) fn load_candidate(
    kind: RecordKind,
    candidate: &Candidate,
) -> Result<Loaded, StoreError> {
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
pub(crate) fn load_each<C: Sync, T: Send>(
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
    pub(crate) static SCANS: std::cell::RefCell<std::collections::BTreeMap<PathBuf, usize>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// How many times this thread has walked each `<root>/kind=<kind>` directory, one that does not exist included. A scan costs
/// a stat per file whatever the file cache holds, so a command is held to one per kind and state of the disk; this is what the
/// tests that hold it there read.
pub fn scans_on_this_thread() -> std::collections::BTreeMap<PathBuf, usize> {
    SCANS.with(|scans| scans.borrow().clone())
}

/// Read and validate every candidate, in order. The first read error in path order is the one returned.
pub(crate) fn load_candidates(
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
