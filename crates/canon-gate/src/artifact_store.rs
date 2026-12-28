//! The evidence artifact store (0.14 D4): bound evidence stays provable.
//!
//! # Why
//! `canon evidence add --artifact/--report` records a file's sha256. Until
//! 0.14 nothing kept the bytes behind that digest, and nothing re-checked
//! it: a smoke script that rewrites `reports/smoke.json` on every run
//! silently orphaned every record bound to it, and `canon gate check`
//! stayed clean (dogfood eval 1, F9). The digest named bytes nobody could
//! produce any more.
//!
//! # The store
//! `canon evidence add` copies each bound file into
//! `<repo>/.canon/artifacts/sha256/<hex>` ([`canon_model::paths::
//! ARTIFACTS_SHA256_DIR`]), named by its own digest. The directory is
//! git-tracked: the bytes are authored evidence, and no source
//! regenerates a report's earlier contents. Writes go through a temp file
//! in the same directory and a rename, so a reader never sees a partial
//! blob, and a blob whose digest is already stored intact is not written
//! again. A record binding several files stores them all or none: each
//! is staged ([`StoreLock::stage`]: copied to a temp file and re-hashed)
//! first, and only when every one has staged are they published
//! ([`StoreLock::publish`]); a rename that fails rolls back the ones
//! before it. A file larger than the size limit
//! ([`DEFAULT_MAX_ARTIFACT_MIB`], raised with [`MAX_ARTIFACT_FLAG`]) is
//! refused rather than stored.
//!
//! Writes are serialized by a repo-level lock ([`StoreLock`],
//! [`canon_model::paths::ARTIFACT_STORE_LOCK_FILE`]) held from the
//! "already stored?" check through the last rename or rollback. Without
//! it, a rollback could remove a blob another writer had just published,
//! or had found intact and counted as stored — and that writer's record
//! would then name bytes the store lacks. For the same reason a blob
//! whose target already holds an intact copy when it is published (the
//! same digest twice in one record, or a canon without the lock writing
//! it meanwhile) counts as stored: it is not renamed over, and a
//! rollback only ever removes what its own transaction renamed into
//! place.
//!
//! # What the gate checks ([`ArtifactStoreCheck`])
//! Every attachment on every LATEST evidence record: the latest record
//! per task, and the latest per `(project_id, scenario_id)`, the same
//! last-wins rule every other evidence fold uses — and, beside it, the
//! latest AUDIT record per `(project_id, scenario_id)` (0.15 D3), whose
//! counterexample reports are bound like any other. A superseded record
//! is not checked; re-attesting is how stale evidence is fixed.
//!
//! - The stored blob exists and hashes to the recorded digest: clean.
//! - The blob is missing, and the working-tree path still hashes to the
//!   recorded digest: clean, with an advisory ([`unstored_attachments`])
//!   naming `canon artifacts store`. This is the back-compat path for
//!   records written before the store existed (0.11–0.13).
//! - Anything else (a corrupt blob, or a missing blob and a working-tree
//!   file that is gone or changed): a `stale-evidence` violation naming
//!   the path, the recorded digest, and what the blob and working tree
//!   hold now. It says which: a blob that exists but no longer hashes
//!   to its name "does not match its name, so its bytes were altered";
//!   a missing one means "the bound bytes are gone".
//!
//! # Review artifacts (0.16 D5, 0.18 D5)
//! `canon reviews scenario --artifact` stores what the reviewer looked at
//! through the same [`StoreLock`] and records `{path, sha256}` on the
//! review. The check covers every CURRENT in-effect review
//! ([`crate::review_gate::current_reviews`]): the latest per
//! `(project_id, scenario_id, reviewer)`, less any that went stale
//! against its scenario. A stale review is superseded (the gate reads
//! the newer review, or reports the missing one), so what it bound is not
//! re-checked, the way a superseded evidence record's is not. The rule is
//! the evidence rule above: an intact blob is clean; a missing blob whose
//! working-tree file still matches is an advisory
//! ([`unstored_attachments`], naming `canon artifacts store`, which stores
//! review artifacts too); anything else is `stale-evidence` on the
//! review's scenario, and the detail names the reviewer, the review's
//! actor and its time.
//!
//! The check is NOT narrowed to `spec_coverage.scope`. A binding is a
//! claim the record makes about bytes, whatever its subject's lifecycle
//! status; scope belongs to the coverage policy, and a repo with no
//! `spec_coverage` section would otherwise never have its bindings
//! checked at all — exactly the repo F9 came from. Records with no
//! attachment cost nothing here.
//!
//! # `attachments: lfs` (0.46)
//! With `storage.attachments: lfs` the bytes stay where they are, under their own name, and git's LFS filter
//! turns them into pointers on `git add`; canon speaks no LFS protocol. It does three things: before it
//! writes a byte, it refuses unless `git lfs version` succeeds and the `lfs` filter is configured
//! ([`require_lfs`]: bytes added without the filter stay plain text in git for good) and makes sure
//! `.canon/artifacts/.gitattributes` holds [`LFS_ATTRIBUTES_LINE`] ([`ensure_lfs_attributes`]); and a blob that
//! is a pointer to its own digest ([`is_lfs_pointer`]) reads as [`Observed::LfsPointer`], a clone that never
//! ran `git lfs pull`. The gate counts such an attachment as `stale-evidence` and says `git lfs pull`;
//! `canon artifacts verify` reports it as `lfs_pointer`. A pointer is never read as "bytes changed". Reads
//! need no git-lfs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Write};
use std::marker::PhantomData;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use canon_model::{paths, EvidenceAttachment, EvidenceRecord, Review, ReviewArtifact};
use canon_store::code_commit;
use canon_store::file_lock::{FileLock, FileLockError};
use canon_store::git::GitCall;
use sha2::{Digest, Sha256};

use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};
use crate::review_gate::current_reviews;
use crate::spec_coverage::latest_by_key;

/// The documented default size limit for one stored file, in MiB.
pub const DEFAULT_MAX_ARTIFACT_MIB: u64 = 25;

/// The flag that raises [`DEFAULT_MAX_ARTIFACT_MIB`], named in every
/// refusal so the operator never has to look it up.
pub const MAX_ARTIFACT_FLAG: &str = "--max-artifact-mib";

/// Bytes in one MiB, for converting the limit flag.
pub const MIB: u64 = 1024 * 1024;

/// Whether `sha256` is exactly 64 lowercase hex characters — the only
/// shape a blob may be named by. Checked before any path is built from
/// it, so a digest can never name `..`, a separator, or anything else.
pub fn is_sha256_hex(sha256: &str) -> bool {
    sha256.len() == 64
        && sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `<repo>/.canon/artifacts/sha256`.
pub fn store_dir(repo: &Path) -> PathBuf {
    repo.join(paths::ARTIFACTS_SHA256_DIR)
}

/// The blob path for `sha256` (64 lowercase hex characters — the model
/// refuses any other digest at deserialize time, so it is a safe file
/// name).
pub fn blob_path(repo: &Path, sha256: &str) -> PathBuf {
    store_dir(repo).join(sha256)
}

/// The repository-relative blob path, as printed to operators.
pub fn blob_display(sha256: &str) -> String {
    format!("{}/{sha256}", paths::ARTIFACTS_SHA256_DIR)
}

/// Stream `reader` through sha256.
pub fn sha256_reader(mut reader: impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut reader, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// What the store holds for `sha256`, WITHOUT following links: only a
/// regular file at `<store>/<sha256>`, inside a store directory that is
/// itself a real directory, counts. A symlink there (pointing anywhere)
/// or a store directory that is a symlink reads as [`Observed::Missing`]
/// — a link can make an outside file look stored, and the gate must
/// never vouch for bytes that live outside the store. A file that is an
/// LFS pointer to `sha256` is [`Observed::LfsPointer`], not "altered".
pub fn stored_blob(repo: &Path, sha256: &str) -> Observed {
    if !is_sha256_hex(sha256) || !store_dir_is_real(repo) {
        return Observed::Missing;
    }
    let path = blob_path(repo, sha256);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_file() => {
            let seen = Observed::of(&path);
            if !seen.matches(sha256)
                && meta.len() <= LFS_POINTER_MAX_BYTES
                && std::fs::read(&path).is_ok_and(|bytes| is_lfs_pointer(&bytes, sha256))
            {
                return Observed::LfsPointer;
            }
            seen
        }
        _ => Observed::Missing,
    }
}

/// The store directory exists as a real directory (not a symlink), and
/// so does each `.canon`/`artifacts` component above it.
fn store_dir_is_real(repo: &Path) -> bool {
    let mut path = repo.to_path_buf();
    for component in Path::new(paths::ARTIFACTS_SHA256_DIR).components() {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_dir() => {}
            _ => return false,
        }
    }
    true
}

/// Create `.canon`, `artifacts`, `sha256` one component at a time from
/// the repo root, never following a link: an existing component must be
/// a real directory (checked with `symlink_metadata`), a missing one is
/// made with `create_dir` and checked again. `create_dir_all` would
/// follow a symlinked `.canon/artifacts` and create `sha256` outside the
/// store before any check could refuse it.
fn create_store_dir(repo: &Path) -> Result<PathBuf, ArtifactStoreError> {
    create_dirs(repo, Path::new(paths::ARTIFACTS_SHA256_DIR))
}

/// [`create_store_dir`] for any directory `relative` to the repo root.
fn create_dirs(repo: &Path, relative: &Path) -> Result<PathBuf, ArtifactStoreError> {
    let mut path = repo.to_path_buf();
    for component in relative.components() {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_dir() => continue,
            Ok(_) => return Err(ArtifactStoreError::UnsafeStoreDir),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        match std::fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_dir()) {
            return Err(ArtifactStoreError::UnsafeStoreDir);
        }
    }
    Ok(path)
}

/// The line `.canon/artifacts/.gitattributes` holds when `storage.attachments` is `lfs`:
/// git's LFS filter turns every blob into a pointer on `git add`.
pub const LFS_ATTRIBUTES_LINE: &str = "sha256/* filter=lfs diff=lfs merge=lfs -text";

/// The largest file that can be an LFS pointer.
pub const LFS_POINTER_MAX_BYTES: u64 = 1024;

const LFS_POINTER_VERSION: &str = "version https://git-lfs.github.com/spec/v1";

/// `<repo>/.canon/artifacts/.gitattributes`.
pub fn lfs_attributes_path(repo: &Path) -> PathBuf {
    store_dir(repo).with_file_name(".gitattributes")
}

fn has_lfs_attributes_line(text: &str) -> bool {
    text.lines().any(|line| {
        line.split_whitespace()
            .eq(LFS_ATTRIBUTES_LINE.split_whitespace())
    })
}

/// Whether `.canon/artifacts/.gitattributes` holds [`LFS_ATTRIBUTES_LINE`].
pub fn has_lfs_attributes(repo: &Path) -> std::io::Result<bool> {
    match canon_store::eio::read_to_string(lfs_attributes_path(repo)) {
        Ok(text) => Ok(has_lfs_attributes_line(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Make sure `.canon/artifacts/.gitattributes` holds [`LFS_ATTRIBUTES_LINE`], appending it to what the file
/// already says (or creating the file). `true` when it wrote, `false` when the line was already there.
/// The directories are made without following a link ([`create_store_dir`]).
pub fn ensure_lfs_attributes(repo: &Path) -> Result<bool, ArtifactStoreError> {
    let path = lfs_attributes_path(repo);
    let mut text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    if has_lfs_attributes_line(&text) {
        return Ok(false);
    }
    let dir = Path::new(paths::ARTIFACTS_SHA256_DIR)
        .parent()
        .expect("the artifact store directory has a parent");
    create_dirs(repo, dir)?;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(LFS_ATTRIBUTES_LINE);
    text.push('\n');
    canon_store::atomic::write_atomic(&path, text.as_bytes())?;
    Ok(true)
}

/// Refuse unless git can turn bytes under `.canon/artifacts` into LFS objects: `git lfs version` succeeds and
/// `git config filter.lfs.clean` has a value. Without the filter the bytes would be added to git as plain text.
pub fn require_lfs(repo: &Path) -> Result<(), ArtifactStoreError> {
    if let Err(e) = GitCall::new(repo).args(["lfs", "version"]).run() {
        return Err(ArtifactStoreError::LfsUnavailable(format!(
            "git-lfs is not available ({e})"
        )));
    }
    match GitCall::new(repo)
        .args(["config", "filter.lfs.clean"])
        .run()
    {
        Ok(out) if !out.stdout_trimmed().is_empty() => Ok(()),
        _ => Err(ArtifactStoreError::LfsUnavailable(
            "git's lfs filter is not set up (`git config filter.lfs.clean` has no value)"
                .to_string(),
        )),
    }
}

/// Whether `bytes` is a Git LFS pointer to the content with this `sha256`: at most [`LFS_POINTER_MAX_BYTES`], the
/// `version https://git-lfs.github.com/spec/v1` line first, and an `oid sha256:<digest>` line naming the digest.
pub fn is_lfs_pointer(bytes: &[u8], sha256: &str) -> bool {
    if bytes.len() as u64 > LFS_POINTER_MAX_BYTES {
        return false;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text.lines();
    lines.next() == Some(LFS_POINTER_VERSION)
        && lines.any(|line| line.strip_prefix("oid sha256:") == Some(sha256))
}

/// What a file at a path, or a blob in the store, holds now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    /// No readable file there.
    Missing,
    /// A file whose bytes hash to this digest.
    Sha256(String),
    /// A Git LFS pointer file that names the digest asked for: the bytes
    /// are in LFS and were never downloaded here (`git lfs pull`).
    LfsPointer,
}

/// What each file hashed so far in this process held, while its size and
/// modification time are unchanged ([`canon_store::git_tier::FileStamp`]).
/// `canon gate check` asks about the same blob once per record and review
/// that binds it; the bytes are read and hashed once.
static OBSERVED: std::sync::LazyLock<
    std::sync::Mutex<
        std::collections::HashMap<PathBuf, (canon_store::git_tier::FileStamp, String)>,
    >,
> = std::sync::LazyLock::new(Default::default);

impl Observed {
    fn of(path: &Path) -> Self {
        let stamp = std::fs::metadata(path)
            .ok()
            .and_then(|meta| canon_store::git_tier::FileStamp::of(&meta));
        if let Some(stamp) = stamp {
            let seen = OBSERVED
                .lock()
                .expect("artifact observed-stamp memo lock poisoned");
            if let Some((_, sha)) = seen.get(path).filter(|(was, _)| *was == stamp) {
                return Observed::Sha256(sha.clone());
            }
        }
        match File::open(path).and_then(sha256_reader) {
            Ok(sha) => {
                if let Some(stamp) = stamp {
                    OBSERVED
                        .lock()
                        .expect("artifact observed-stamp memo lock poisoned")
                        .insert(path.to_path_buf(), (stamp, sha.clone()));
                }
                Observed::Sha256(sha)
            }
            Err(_) => Observed::Missing,
        }
    }

    fn matches(&self, sha256: &str) -> bool {
        matches!(self, Observed::Sha256(actual) if actual == sha256)
    }

    /// `missing`, the digest, or `lfs_pointer`.
    pub fn as_str(&self) -> &str {
        match self {
            Observed::Missing => "missing",
            Observed::Sha256(sha) => sha,
            Observed::LfsPointer => "lfs_pointer",
        }
    }
}

/// Whether [`StoreLock::store`] wrote a blob or found it already stored
/// intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOutcome {
    Stored,
    AlreadyStored,
}

/// Why a store write wrote nothing.
#[derive(Debug, thiserror::Error)]
pub enum ArtifactStoreError {
    /// The bytes read now hash differently from the digest being stored:
    /// the file changed after it was bound. Nothing is stored.
    #[error("its bytes now hash to {actual}, not the bound {expected}")]
    Changed { expected: String, actual: String },
    /// The digest is not 64 lowercase hex characters; no path is built.
    #[error("`{0}` is not a sha256 digest (64 lowercase hex characters)")]
    InvalidDigest(String),
    /// A component of `.canon/artifacts/sha256` exists but is not a real
    /// directory (e.g. a symlink); writing through it could land outside
    /// the store.
    #[error(
        "{} is not a real directory; refusing to write the artifact store through it",
        paths::ARTIFACTS_SHA256_DIR
    )]
    UnsafeStoreDir,
    /// Another canon process held [`StoreLock`] for the whole wait.
    #[error(
        "another canon process has been writing the artifact store for {}s (it holds `{}`); retry once it finishes",
        .0.as_secs(),
        paths::ARTIFACT_STORE_LOCK_FILE
    )]
    Locked(Duration),
    /// `storage.attachments` is `lfs`, but git cannot turn the bytes into
    /// LFS objects: they would reach git as plain text. The text says why.
    #[error("`storage.attachments` is `lfs`, but {0}")]
    LfsUnavailable(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl ArtifactStoreError {
    /// The next step for the operator.
    pub fn hint(&self) -> &'static str {
        match self {
            ArtifactStoreError::Changed { .. } => "re-run what produced the file and bind it again, so the digest matches its bytes",
            ArtifactStoreError::InvalidDigest(_) => "a recorded digest must be 64 lowercase hex characters; fix or re-create the record",
            ArtifactStoreError::UnsafeStoreDir | ArtifactStoreError::Io(_) => "check that the artifact store is writable (permissions, disk space), then run the command again",
            ArtifactStoreError::Locked(_) => "wait for the other canon process to finish, then run the command again",
            ArtifactStoreError::LfsUnavailable(_) => "install git-lfs and run `git lfs install` in this repository, or set `storage.attachments: git` in canon.yaml, then run the command again",
        }
    }
}

/// How long a writer of the artifact store waits for another one to
/// finish before giving up.
const STORE_LOCK_WAIT: Duration = Duration::from_secs(30);

/// The repo's artifact-store lock ([`paths::ARTIFACT_STORE_LOCK_FILE`]),
/// held until this value is dropped. Every write goes through it:
/// [`StoreLock::stage`], [`StoreLock::publish`] and [`StoreLock::store`]
/// are its methods, and a [`StagedBlob`] cannot outlive it, so the
/// "already stored?" check, the renames and any rollback all happen
/// under one hold (module doc).
///
/// An OS advisory lock on the file ([`canon_store::file_lock`]: `flock`
/// on Unix, `LockFileEx` on Windows), not the file's existence: closing
/// the file releases it, and so does the holder's death, however it
/// died, so a killed writer never leaves a stale lock behind and the
/// file itself is never deleted. Waiting is bounded ([`STORE_LOCK_WAIT`],
/// polled), and running out is [`ArtifactStoreError::Locked`], naming the file.
#[derive(Debug)]
pub struct StoreLock {
    repo: PathBuf,
    _lock: FileLock,
}

impl StoreLock {
    /// Take the artifact-store lock of the repo rooted at `repo`.
    pub fn acquire(repo: &Path) -> Result<StoreLock, ArtifactStoreError> {
        Self::acquire_within(repo, STORE_LOCK_WAIT)
    }

    fn acquire_within(repo: &Path, wait: Duration) -> Result<StoreLock, ArtifactStoreError> {
        match FileLock::acquire(&repo.join(paths::ARTIFACT_STORE_LOCK_FILE), wait) {
            Ok(lock) => Ok(StoreLock {
                repo: repo.to_path_buf(),
                _lock: lock,
            }),
            Err(FileLockError::Busy(waited)) => Err(ArtifactStoreError::Locked(waited)),
            Err(FileLockError::Io(e)) => Err(e.into()),
        }
    }

    /// Store the bytes `reader` yields as the blob for `expected`:
    /// [`StoreLock::stage`] then [`StoreLock::publish`]. Skips the write
    /// when an intact blob is already there. Refuses
    /// ([`ArtifactStoreError::Changed`]), writing nothing, when the bytes do not
    /// hash to `expected` — the caller recorded that digest, and the
    /// store must hold exactly those bytes or nothing.
    pub fn store(
        &self,
        expected: &str,
        reader: impl Read,
    ) -> Result<StoreOutcome, ArtifactStoreError> {
        let Some(blob) = self.stage(expected, reader)? else {
            return Ok(StoreOutcome::AlreadyStored);
        };
        match self.publish(vec![blob]).map_err(|(_, e)| e)? {
            0 => Ok(StoreOutcome::AlreadyStored),
            _ => Ok(StoreOutcome::Stored),
        }
    }

    /// Copy the bytes `reader` yields into a temp file in the store
    /// directory, hashing them on the way. `None` when an intact blob
    /// for `expected` is already stored; [`ArtifactStoreError::Changed`], with
    /// the temp file removed, when the bytes do not hash to `expected` —
    /// identical bytes are also the size that was checked when they were
    /// bound.
    ///
    /// "Already stored" is decided by [`stored_blob`], which never
    /// follows a link: a pre-existing symlink (or any non-file) at the
    /// blob path is replaced by [`StoreLock::publish`]'s rename, which
    /// swaps the link itself, never its target.
    pub fn stage(
        &self,
        expected: &str,
        mut reader: impl Read,
    ) -> Result<Option<StagedBlob<'_>>, ArtifactStoreError> {
        if !is_sha256_hex(expected) {
            return Err(ArtifactStoreError::InvalidDigest(expected.to_string()));
        }
        if stored_blob(&self.repo, expected).matches(expected) {
            return Ok(None);
        }
        let dir = create_store_dir(&self.repo)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let temp = dir.join(format!(".tmp-{expected}-{}-{nanos}", std::process::id()));
        let mut file = File::options().write(true).create_new(true).open(&temp)?;
        // From here on, dropping `staged` removes the temp file.
        let staged = StagedBlob {
            temp: Some(temp),
            sha256: expected.to_string(),
            _lock: PhantomData,
        };
        let written =
            copy_hashed(&mut reader, &mut file).and_then(|actual| file.sync_all().map(|()| actual));
        drop(file);
        let actual = written?;
        if actual != expected {
            return Err(ArtifactStoreError::Changed {
                expected: expected.to_string(),
                actual,
            });
        }
        Ok(Some(staged))
    }

    /// Rename every staged blob into place, in order, returning how many
    /// this call wrote. Callers stage ALL their files first, so a file
    /// that fails to read or hash never leaves a sibling published.
    ///
    /// A blob whose target already holds an intact copy (the same digest
    /// staged twice in one call, or a canon without this lock writing
    /// it meanwhile) counts as stored: its temp file is dropped and the
    /// target is left alone. If a rename fails, only the targets this
    /// call itself renamed into place are removed (best effort), the
    /// rest are dropped unpublished, and the error carries the failing
    /// blob's index.
    ///
    /// After the renames, when this call placed at least one blob, the store
    /// directory is synced once ([`canon_store::atomic::sync_dir`], Unix only:
    /// Windows is as before), so a blob's name is on disk before a record can
    /// point at it. If that sync fails the blobs this call placed are removed
    /// as for a failed rename, and the error carries the last placed blob's
    /// index. A call that placed nothing syncs nothing.
    pub fn publish(
        &self,
        staged: Vec<StagedBlob<'_>>,
    ) -> Result<usize, (usize, ArtifactStoreError)> {
        self.publish_paths(staged).map(|renamed| renamed.len())
    }

    /// [`StoreLock::publish`], returning the targets this call renamed
    /// into place. A caller that writes more after publishing (a batch of
    /// records naming these blobs, 0.18) keeps the lock and, if a later
    /// write fails, removes exactly these with [`StoreLock::unpublish`]:
    /// a blob already stored, or published by another writer, is never
    /// among them.
    pub fn publish_paths(
        &self,
        staged: Vec<StagedBlob<'_>>,
    ) -> Result<Vec<PathBuf>, (usize, ArtifactStoreError)> {
        let mut renamed: Vec<PathBuf> = Vec::new();
        let mut last_placed = 0;
        for (index, mut blob) in staged.into_iter().enumerate() {
            if stored_blob(&self.repo, &blob.sha256).matches(&blob.sha256) {
                continue;
            }
            let target = blob_path(&self.repo, &blob.sha256);
            let temp = blob
                .temp
                .take()
                .expect("an unpublished StagedBlob always holds its temp file");
            if let Err(e) = std::fs::rename(&temp, &target) {
                blob.temp = Some(temp);
                self.unpublish(&renamed);
                return Err((index, e.into()));
            }
            #[cfg(debug_assertions)]
            canon_store::atomic::trace::record(canon_store::atomic::trace::Event::Rename {
                from: temp,
                to: target.clone(),
            });
            renamed.push(target);
            last_placed = index;
        }
        if !renamed.is_empty() {
            if let Err(e) = canon_store::atomic::sync_dir(&store_dir(&self.repo)) {
                self.unpublish(&renamed);
                return Err((last_placed, e.into()));
            }
        }
        Ok(renamed)
    }

    /// Remove `published` (what [`StoreLock::publish_paths`] returned
    /// under this same lock), best effort.
    pub fn unpublish(&self, published: &[PathBuf]) {
        for target in published {
            let _ = std::fs::remove_file(target);
        }
    }
}

/// A blob written, hashed and synced to a temp file in the store
/// directory, not yet visible under its name; it borrows the
/// [`StoreLock`] it was staged under. [`StoreLock::publish`] renames it
/// into place; dropped unpublished, its temp file is removed, so the
/// store is left as it was.
#[derive(Debug)]
pub struct StagedBlob<'l> {
    temp: Option<PathBuf>,
    sha256: String,
    _lock: PhantomData<&'l StoreLock>,
}

impl Drop for StagedBlob<'_> {
    fn drop(&mut self) {
        if let Some(temp) = self.temp.take() {
            let _ = std::fs::remove_file(temp);
        }
    }
}

/// Copy `reader` into `file`, returning the sha256 of the bytes copied.
fn copy_hashed(reader: &mut impl Read, file: &mut File) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    #[expect(
        clippy::large_stack_arrays,
        reason = "one 64 KiB read buffer, used by this call only"
    )]
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// The working-tree file a repository-relative attachment path names,
/// or `None` when the recorded path would leave the repository (a
/// hand-written record; the CLI only ever records in-repo paths).
pub fn working_tree_path(repo: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        .then(|| repo.join(path))
}

/// What the working tree holds at `relative`, which on a server is what the commit it judges holds.
fn working_tree(repo: &Path, relative: &str) -> Observed {
    if let Ok(Some(bytes)) = code_commit::committed(repo, relative) {
        return Observed::Sha256(format!("{:x}", Sha256::digest(bytes)));
    }
    working_tree_path(repo, relative).map_or(Observed::Missing, |path| Observed::of(&path))
}

/// The latest declared record per task and per `(project_id,
/// scenario_id)`, then the latest audit per `(project_id, scenario_id)`
/// (module doc), each once, every one carrying an attachment.
fn latest_records(ctx: &GateContext) -> Vec<&EvidenceRecord> {
    let is_closed_scenario = |r: &EvidenceRecord| match (&r.project_id, &r.scenario_id) {
        (Some(project), Some(scenario)) => ctx.is_scenario_closed(project, scenario),
        _ => false,
    };
    let by_task: Vec<&EvidenceRecord> = ctx
        .evidence
        .iter()
        .filter(|r| r.task_id.is_some())
        .collect();
    let by_scenario: Vec<&EvidenceRecord> = ctx
        .evidence
        .iter()
        .filter(|r| r.scenario_id.is_some() && !is_closed_scenario(r))
        .collect();
    let mut latest: BTreeSet<*const EvidenceRecord> = BTreeSet::new();
    for record in latest_by_key(&by_task, |r| r.task_id.clone()) {
        latest.insert(std::ptr::from_ref::<canon_model::EvidenceRecord>(*record));
    }
    for record in latest_by_key(&by_scenario, |r| {
        (r.project_id.clone(), r.scenario_id.clone())
    }) {
        latest.insert(std::ptr::from_ref::<canon_model::EvidenceRecord>(*record));
    }
    let declared = ctx
        .evidence
        .iter()
        .filter(|r| latest.contains(&std::ptr::from_ref::<canon_model::EvidenceRecord>(*r)));
    let audits = crate::audit::latest_audits(ctx)
        .into_values()
        .filter(|r| !is_closed_scenario(r));
    declared
        .chain(audits)
        .filter(|r| !r.attachments.is_empty())
        .collect()
}

/// Each distinct `(path, sha256)` a record binds (one report can carry
/// several case attachments with the same bytes).
fn distinct_files(record: &EvidenceRecord) -> Vec<&EvidenceAttachment> {
    let mut seen = BTreeSet::new();
    record
        .attachments
        .iter()
        .filter(|a| seen.insert((a.path.as_str(), a.sha256.as_str())))
        .collect()
}

fn subject_of(record: &EvidenceRecord) -> String {
    CellSubject::of(record).map_or_default(|s| s.as_str().to_string())
}

/// Who binds a file: a latest evidence record, or a current review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binder {
    Evidence,
    Review {
        reviewer: String,
        actor: String,
        at: String,
    },
}

/// One `(path, sha256)` binding the gate re-checks: a distinct attachment
/// of a latest evidence record, or of a current in-effect review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundFileRef {
    pub subject: String,
    pub path: String,
    pub sha256: String,
    pub binder: Binder,
}

/// Every binding the gate re-checks (module doc): the latest evidence's,
/// then the current reviews'.
pub fn bound_files(ctx: &GateContext) -> Vec<BoundFileRef> {
    let mut out = Vec::new();
    for record in latest_records(ctx) {
        for attachment in distinct_files(record) {
            out.push(BoundFileRef {
                subject: subject_of(record),
                path: attachment.path.clone(),
                sha256: attachment.sha256.clone(),
                binder: Binder::Evidence,
            });
        }
    }
    for review in current_reviews(ctx) {
        if review
            .scenario_id
            .as_ref()
            .is_some_and(|s| ctx.is_scenario_closed(&review.project_id, s))
        {
            continue;
        }
        for artifact in distinct_review_files(review) {
            out.push(BoundFileRef {
                subject: review.target().to_string(),
                path: artifact.path.clone(),
                sha256: artifact.sha256.clone(),
                binder: Binder::Review {
                    reviewer: review.reviewer.clone(),
                    actor: review.envelope.actor.agent_id.clone(),
                    at: review
                        .envelope
                        .at
                        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                },
            });
        }
    }
    out
}

/// How a bound file fared against the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    /// The store holds the blob, intact.
    Stored,
    /// No blob, but the working-tree file still hashes to the digest
    /// (module doc's back-compat path).
    WorkingTreeOnly,
    /// Missing, altered, or an LFS pointer instead of the bytes.
    Failed,
}

/// One bound file with what the store and the working tree hold for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCheck {
    pub file: BoundFileRef,
    pub blob: Observed,
    pub tree: Observed,
    pub status: FileStatus,
}

/// Judge every [`bound_files`] entry against the store ([`check_files`]).
pub fn check_bound_files(ctx: &GateContext) -> Vec<FileCheck> {
    check_files(&ctx.ctx.repo, bound_files(ctx))
}

/// Judge `files` against the store. Each distinct digest is read once.
fn check_files(repo: &Path, files: Vec<BoundFileRef>) -> Vec<FileCheck> {
    let mut seen: BTreeMap<String, Observed> = BTreeMap::new();
    let mut checks = Vec::new();
    for file in files {
        let blob = seen
            .entry(file.sha256.clone())
            .or_insert_with(|| stored_blob(repo, &file.sha256))
            .clone();
        let (tree, status) = if blob.matches(&file.sha256) {
            (Observed::Missing, FileStatus::Stored)
        } else {
            let tree = working_tree(repo, &file.path);
            let status = if blob == Observed::Missing && tree.matches(&file.sha256) {
                FileStatus::WorkingTreeOnly
            } else {
                FileStatus::Failed
            };
            (tree, status)
        };
        checks.push(FileCheck {
            file,
            blob,
            tree,
            status,
        });
    }
    checks
}

/// One attachment on a latest record, or a current review, whose bytes
/// exist only in the working tree (module doc's back-compat path): not a
/// violation, an advisory pointing at `canon artifacts store`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnstoredAttachment {
    pub subject: String,
    pub path: String,
    pub sha256: String,
    /// The reviewer, when a review (not an evidence record) binds it.
    pub reviewer: Option<String>,
}

impl UnstoredAttachment {
    pub fn line(&self) -> String {
        match &self.reviewer {
            None => format!("{} {} (sha256 {}) is verified against the working tree only", self.subject, self.path, self.sha256),
            Some(reviewer) => format!("{} {} (sha256 {}, review by `{reviewer}`) is verified against the working tree only", self.subject, self.path, self.sha256),
        }
    }
}

/// The advisories `canon gate check` prints below its violations: every
/// attachment on a latest record, and every artifact on a current
/// review, with no stored blob whose working-tree file still matches.
/// Sorted by subject, then path, evidence before reviews.
pub fn unstored_attachments(ctx: &GateContext) -> Vec<UnstoredAttachment> {
    let mut out: Vec<UnstoredAttachment> = check_bound_files(ctx)
        .into_iter()
        .filter(|check| check.status == FileStatus::WorkingTreeOnly)
        .map(|check| UnstoredAttachment {
            subject: check.file.subject,
            path: check.file.path,
            sha256: check.file.sha256,
            reviewer: match check.file.binder {
                Binder::Evidence => None,
                Binder::Review { reviewer, .. } => Some(reviewer),
            },
        })
        .collect();
    out.sort_by(|a, b| (&a.subject, &a.path, &a.reviewer).cmp(&(&b.subject, &b.path, &b.reviewer)));
    out
}

/// Each distinct `(path, sha256)` a review binds.
fn distinct_review_files(review: &Review) -> Vec<&ReviewArtifact> {
    let mut seen = BTreeSet::new();
    review
        .artifacts
        .iter()
        .filter(|a| seen.insert((a.path.as_str(), a.sha256.as_str())))
        .collect()
}

/// The `canon gate check` arm (module doc).
#[derive(Debug)]
pub struct ArtifactStoreCheck;

impl GateCheck for ArtifactStoreCheck {
    fn name(&self) -> &'static str {
        "evidence-artifacts"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        let files = bound_files(ctx);
        if files.is_empty() {
            return Vec::new();
        }
        let mut violations: Vec<Violation> = check_files(&ctx.ctx.repo, files)
            .into_iter()
            .filter(|check| check.status == FileStatus::Failed)
            .map(|check| {
                let FileCheck { file, blob, tree, .. } = check;
                let stored = blob_display(&file.sha256);
                let detail = match &file.binder {
                    Binder::Evidence => format!(
                        "bound file `{}` recorded sha256 {}; stored blob {stored}: {}; working tree: {} — {}",
                        file.path,
                        file.sha256,
                        blob.as_str(),
                        tree.as_str(),
                        remedy(&blob, "re-run and re-attest with `canon evidence add`")
                    ),
                    Binder::Review { reviewer, actor, at } => format!(
                        "review by `{reviewer}` (actor `{actor}`, {at}) bound file `{}` recorded sha256 {}; stored blob {stored}: {}; working tree: {} — {}",
                        file.path,
                        file.sha256,
                        blob.as_str(),
                        tree.as_str(),
                        remedy(&blob, "look again and re-record the review with `canon reviews scenario <SCENARIO_ID> --artifact <path>` (or `canon reviews change <CHANGE_ID> --artifact <path>`)")
                    ),
                };
                Violation::new(FailureClass::StaleEvidence, file.subject, detail)
            })
            .collect();
        violations.sort_by(|a, b| (&a.subject, &a.detail).cmp(&(&b.subject, &b.detail)));
        violations
    }
}

/// Why a bound file failed and what to do: a blob that exists but no
/// longer hashes to its own name was altered in place; a pointer to the
/// bound digest is a clone that never fetched its LFS bytes; one that is
/// absent took the only proof with it (0.14 acceptance rerun G11).
fn remedy(blob: &Observed, reattest: &str) -> String {
    match blob {
        Observed::LfsPointer => "the blob is a Git LFS pointer, so the bound bytes were never downloaded here; run `git lfs pull`, then run the gate again".to_string(),
        Observed::Missing => format!("the bound bytes are gone, {reattest}"),
        Observed::Sha256(_) => format!("the stored blob does not match its name, so its bytes were altered, {reattest}"),
    }
}

#[cfg(test)]
mod tests {

    use canon_model::{
        Actor, Envelope, EvidenceVerdict, ProjectId, RecordKind, RoleId, ScenarioId,
    };
    use chrono::{Duration, Utc};
    use tempfile::TempDir;

    use super::*;
    use crate::policy::{PolicyField, PolicyResolution, StalenessPolicy};

    /// One store transaction under the repo's lock.
    fn store(
        repo: &Path,
        expected: &str,
        reader: impl Read,
    ) -> Result<StoreOutcome, ArtifactStoreError> {
        StoreLock::acquire(repo)?.store(expected, reader)
    }

    fn sha(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn evidence(id: &str, path: &str, digest: &str, offset: i64) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now() + Duration::seconds(offset),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse(id).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("p").unwrap())
        .with_attachments(vec![EvidenceAttachment {
            path: path.into(),
            sha256: digest.into(),
            format: None,
            case: None,
            outcome: None,
            test_file: None,
            test_symbol: None,
        }])
    }

    fn ctx(repo: &Path, evidence: Vec<EvidenceRecord>) -> GateContext {
        GateContext {
            ctx: crate::context::GateCtx {
                repo: repo.to_path_buf(),
                ledger_root: repo.join(".canon/ledger"),
            },
            policy: PolicyResolution {
                trust_required: BTreeMap::new(),
                trust_sample: BTreeMap::new(),
                staleness: StalenessPolicy {
                    mode: crate::policy::StalenessMode::Require,
                    max_commits_behind: PolicyField::Flat(50),
                    surface_scoped: PolicyField::Flat(true),
                },
                risk_routing: BTreeMap::new(),
                risk_tiers: BTreeMap::new(),
                spec_coverage: None,
                evidence_binding: None,
                reviews: None,
                test_targets: crate::policy::TestTargetsMode::default(),
                lint: crate::lint::LintPolicy::default(),
                diagnostics: Vec::new(),
            },
            evidence,
            audits: Vec::new(),
            scenarios: Vec::new(),
            divergences: Vec::new(),
            subjects: Vec::new(),
            changes: Vec::new(),
            reviews: Vec::new(),
            findings: Vec::new(),
            violations: Vec::new(),
            corpus_violations: Vec::new(),
            review_record_violations: Vec::new(),
            tombstoned_scenarios: BTreeSet::default(),
            change_states: Vec::new(),
            scenario_states: Vec::new(),
            set_aside: crate::set_aside::SetAside::default(),
            judge_brief_review: None,
            scenario_written: None,
            softened: std::sync::Mutex::default(),
            strategy_items: Vec::new(),
            promoted_operations: std::collections::BTreeSet::new(),
            code_tree: None,
            derived: crate::derived::Derived::default(),
            now: Utc::now(),
        }
    }

    #[test]
    fn store_writes_once_dedupes_and_refuses_bytes_that_do_not_match_the_digest() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"report");
        assert_eq!(
            store(dir.path(), &digest, &b"report"[..]).unwrap(),
            StoreOutcome::Stored
        );
        assert_eq!(
            std::fs::read(blob_path(dir.path(), &digest)).unwrap(),
            b"report"
        );
        assert_eq!(
            store(dir.path(), &digest, &b"report"[..]).unwrap(),
            StoreOutcome::AlreadyStored
        );

        let other = sha(b"other");
        let refused = store(dir.path(), &other, &b"changed"[..]).unwrap_err();
        assert!(
            matches!(refused, ArtifactStoreError::Changed { .. }),
            "{refused}"
        );
        assert!(!blob_path(dir.path(), &other).exists());
        let leftovers: Vec<_> = std::fs::read_dir(store_dir(dir.path()))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            leftovers.len(),
            1,
            "a refused store leaves no temp file: {leftovers:?}"
        );

        // A corrupt blob is replaced, not trusted.
        std::fs::write(blob_path(dir.path(), &digest), b"tampered").unwrap();
        assert_eq!(
            store(dir.path(), &digest, &b"report"[..]).unwrap(),
            StoreOutcome::Stored
        );
        assert_eq!(
            std::fs::read(blob_path(dir.path(), &digest)).unwrap(),
            b"report"
        );
    }

    /// tier.durability.03 (F2): the store directory is synced once, after the last rename; a blob that already exists syncs nothing.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn tier_durability_03_publishing_two_blobs_syncs_the_store_directory_once_after_both_renames_and_an_existing_blob_syncs_nothing(
    ) {
        assert_publish_order();
    }

    /// tier.durability-release.01 (F4), the publish half: a debug build, where the trace exists, still sees two renames then one directory sync.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn tier_durability_release_01_a_debug_build_traces_two_renames_then_one_directory_sync() {
        assert_publish_order();
    }

    #[cfg(all(unix, debug_assertions))]
    fn assert_publish_order() {
        use canon_store::atomic::trace::{self, Event};
        let dir = TempDir::new().unwrap();
        let lock = StoreLock::acquire(dir.path()).unwrap();
        let (a, b) = (sha(b"first"), sha(b"second"));
        let staged = vec![
            lock.stage(&a, &b"first"[..]).unwrap().unwrap(),
            lock.stage(&b, &b"second"[..]).unwrap().unwrap(),
        ];
        trace::take();
        assert_eq!(lock.publish_paths(staged).unwrap().len(), 2);
        let events = trace::take();
        let [Event::Rename { to: first, .. }, Event::Rename { to: second, .. }, Event::DirSync(synced)] =
            events.as_slice()
        else {
            panic!("expected two renames then one directory sync, got {events:?}");
        };
        assert_eq!(
            (first, second, synced),
            (
                &blob_path(dir.path(), &a),
                &blob_path(dir.path(), &b),
                &store_dir(dir.path())
            )
        );

        // A blob another writer placed while this one was staged is counted as stored and syncs nothing.
        let c = sha(b"third");
        let staged = vec![lock.stage(&c, &b"third"[..]).unwrap().unwrap()];
        std::fs::write(blob_path(dir.path(), &c), b"third").unwrap();
        trace::take();
        assert_eq!(lock.publish_paths(staged).unwrap().len(), 0);
        assert!(trace::take().is_empty(), "nothing placed, nothing synced");
    }

    /// tier.durability.04 (F2 failure path). Unix, not root (skipped, and says so, as root and on Windows): a store directory that can be written and searched but not read lets
    /// every `rename` succeed and fails only the directory sync.
    #[cfg(unix)]
    #[test]
    fn tier_durability_04_a_store_directory_that_cannot_be_synced_removes_the_placed_blobs_and_fails_skipped_as_root(
    ) {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        let lock = StoreLock::acquire(dir.path()).unwrap();
        let (a, b) = (sha(b"first"), sha(b"second"));
        let staged = vec![
            lock.stage(&a, &b"first"[..]).unwrap().unwrap(),
            lock.stage(&b, &b"second"[..]).unwrap().unwrap(),
        ];
        let store = store_dir(dir.path());
        let restore =
            |mode| std::fs::set_permissions(&store, std::fs::Permissions::from_mode(mode)).unwrap();
        restore(0o300);
        if File::open(&store).is_ok() {
            restore(0o700);
            eprintln!("skipped: running as root, who can open an unreadable directory");
            return;
        }
        let failed = lock.publish_paths(staged);
        restore(0o700);
        let (index, error) = failed.unwrap_err();
        assert_eq!(index, 1, "the error points at the last blob placed");
        assert!(
            error.to_string().contains(&store.display().to_string()),
            "{error}"
        );
        assert!(
            !blob_path(dir.path(), &a).exists() && !blob_path(dir.path(), &b).exists(),
            "the blobs placed are taken back"
        );
    }

    #[test]
    fn a_stored_blob_keeps_the_record_clean_after_the_working_tree_file_changes() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"v1");
        std::fs::write(dir.path().join("smoke.json"), b"v1").unwrap();
        store(dir.path(), &digest, &b"v1"[..]).unwrap();
        std::fs::write(dir.path().join("smoke.json"), b"v2").unwrap();
        let ctx = ctx(
            dir.path(),
            vec![evidence("a.b.01", "smoke.json", &digest, 0)],
        );
        assert!(ArtifactStoreCheck.run(&ctx).is_empty());
        assert!(unstored_attachments(&ctx).is_empty());
    }

    #[test]
    fn a_missing_blob_falls_back_to_a_matching_working_tree_as_an_advisory() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"v1");
        std::fs::write(dir.path().join("smoke.json"), b"v1").unwrap();
        let ctx = ctx(
            dir.path(),
            vec![evidence("a.b.01", "smoke.json", &digest, 0)],
        );
        assert!(ArtifactStoreCheck.run(&ctx).is_empty());
        assert_eq!(
            unstored_attachments(&ctx),
            vec![UnstoredAttachment {
                subject: "a.b.01".into(),
                path: "smoke.json".into(),
                sha256: digest,
                reviewer: None
            }]
        );
    }

    #[test]
    fn a_missing_blob_and_a_changed_or_absent_file_is_stale_evidence_naming_both_digests() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"v1");
        std::fs::write(dir.path().join("smoke.json"), b"v2").unwrap();
        let ctx_changed = ctx(
            dir.path(),
            vec![
                evidence("a.b.01", "smoke.json", &digest, 0),
                evidence("a.b.02", "gone.json", &digest, 0),
            ],
        );
        let violations = ArtifactStoreCheck.run(&ctx_changed);
        assert_eq!(violations.len(), 2, "{violations:?}");
        assert!(violations
            .iter()
            .all(|v| v.class == FailureClass::StaleEvidence));
        assert_eq!(violations[0].subject, "a.b.01");
        assert!(
            violations[0].detail.contains("`smoke.json`")
                && violations[0].detail.contains(&digest)
                && violations[0].detail.contains(&sha(b"v2")),
            "{}",
            violations[0].detail
        );
        assert!(unstored_attachments(&ctx_changed).is_empty());
    }

    #[test]
    fn a_corrupt_blob_is_stale_even_when_the_working_tree_still_matches() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"v1");
        std::fs::write(dir.path().join("smoke.json"), b"v1").unwrap();
        std::fs::create_dir_all(store_dir(dir.path())).unwrap();
        std::fs::write(blob_path(dir.path(), &digest), b"tampered").unwrap();
        let violations = ArtifactStoreCheck.run(&ctx(
            dir.path(),
            vec![evidence("a.b.01", "smoke.json", &digest, 0)],
        ));
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].detail.contains(&sha(b"tampered")),
            "{}",
            violations[0].detail
        );
    }

    #[test]
    fn only_the_latest_record_per_subject_is_checked() {
        let dir = TempDir::new().unwrap();
        let stale = sha(b"old");
        let fresh = sha(b"new");
        store(dir.path(), &fresh, &b"new"[..]).unwrap();
        let ctx = ctx(
            dir.path(),
            vec![
                evidence("a.b.01", "r.json", &stale, 0),
                evidence("a.b.01", "r.json", &fresh, 10),
            ],
        );
        assert!(
            ArtifactStoreCheck.run(&ctx).is_empty(),
            "a superseded record's binding is not re-checked"
        );
    }

    #[test]
    fn a_recorded_path_that_leaves_the_repository_is_never_read() {
        assert!(working_tree_path(Path::new("/repo"), "../outside").is_none());
        assert!(working_tree_path(Path::new("/repo"), "/etc/passwd").is_none());
        assert_eq!(
            working_tree_path(Path::new("/repo"), "reports/a.json"),
            Some(PathBuf::from("/repo/reports/a.json"))
        );
    }

    #[test]
    fn a_digest_that_is_not_64_lowercase_hex_builds_no_path() {
        let dir = TempDir::new().unwrap();
        for bad in ["../../etc/passwd", &"A".repeat(64), &"a".repeat(63), ""] {
            assert!(
                matches!(
                    store(dir.path(), bad, &b"x"[..]),
                    Err(ArtifactStoreError::InvalidDigest(_))
                ),
                "{bad}"
            );
            assert_eq!(stored_blob(dir.path(), bad), Observed::Missing);
        }
        assert!(
            !store_dir(dir.path()).exists(),
            "no store directory is created for an invalid digest"
        );
    }

    /// A pre-existing `<digest>` symlink pointing outside the store (at
    /// a file whose bytes match) is never "already stored": the gate
    /// reads it as missing, and `store` replaces the link itself with a
    /// regular file, leaving the link's target untouched.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_blob_is_not_stored_and_is_replaced_by_a_regular_file() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let digest = sha(b"v1");
        let target = outside.path().join("elsewhere.json");
        std::fs::write(&target, b"v1").unwrap();
        std::fs::create_dir_all(store_dir(dir.path())).unwrap();
        std::os::unix::fs::symlink(&target, blob_path(dir.path(), &digest)).unwrap();

        assert_eq!(
            stored_blob(dir.path(), &digest),
            Observed::Missing,
            "a link never counts as stored"
        );
        let violations = ArtifactStoreCheck.run(&ctx(
            dir.path(),
            vec![evidence("a.b.01", "gone.json", &digest, 0)],
        ));
        assert_eq!(
            violations.len(),
            1,
            "a linked blob does not prove the record: {violations:?}"
        );

        assert_eq!(
            store(dir.path(), &digest, &b"v1"[..]).unwrap(),
            StoreOutcome::Stored
        );
        let meta = std::fs::symlink_metadata(blob_path(dir.path(), &digest)).unwrap();
        assert!(
            meta.file_type().is_file(),
            "the link was replaced by a regular file"
        );
        assert_eq!(
            std::fs::read(&target).unwrap(),
            b"v1",
            "the link's target is untouched"
        );
        assert!(stored_blob(dir.path(), &digest).matches(&digest));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_store_directory_is_refused() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon/artifacts")).unwrap();
        std::os::unix::fs::symlink(outside.path(), store_dir(dir.path())).unwrap();
        let digest = sha(b"v1");
        assert!(matches!(
            store(dir.path(), &digest, &b"v1"[..]),
            Err(ArtifactStoreError::UnsafeStoreDir)
        ));
        assert!(
            std::fs::read_dir(outside.path()).unwrap().next().is_none(),
            "nothing written through the link"
        );
    }

    /// Review fix: a symlinked `.canon/artifacts` must be refused BEFORE
    /// anything is created through it — `create_dir_all` used to make
    /// `sha256` inside the link's outside target first.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_ancestor_of_the_store_is_refused_before_anything_is_created() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".canon/artifacts")).unwrap();
        let digest = sha(b"v1");
        assert!(matches!(
            store(dir.path(), &digest, &b"v1"[..]),
            Err(ArtifactStoreError::UnsafeStoreDir)
        ));
        assert!(
            std::fs::read_dir(outside.path()).unwrap().next().is_none(),
            "the outside directory stays empty"
        );
    }

    /// evidence.add.66: a blob already intact at its target when the
    /// transaction publishes (written by another writer) is not claimed
    /// by this transaction, so its rollback leaves it in place.
    #[test]
    fn evidence_add_66_a_rollback_never_removes_a_blob_another_writer_published() {
        let dir = TempDir::new().unwrap();
        let (a, b) = (sha(b"first"), sha(b"second"));
        let lock = StoreLock::acquire(dir.path()).unwrap();
        let staged = vec![
            lock.stage(&a, &b"first"[..]).unwrap().unwrap(),
            lock.stage(&b, &b"second"[..]).unwrap().unwrap(),
        ];
        // Another writer stores A meanwhile; B's rename will fail.
        std::fs::write(blob_path(dir.path(), &a), b"first").unwrap();
        std::fs::create_dir_all(blob_path(dir.path(), &b).join("occupied")).unwrap();

        let (index, _) = lock.publish(staged).unwrap_err();
        assert_eq!(index, 1, "the error names B");
        assert!(
            stored_blob(dir.path(), &a).matches(&a),
            "the other writer's blob survives the rollback"
        );
        let mut left: Vec<String> = std::fs::read_dir(store_dir(dir.path()))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = vec![a, b];
        expected.sort();
        assert_eq!(
            left, expected,
            "A's blob and B's blocking directory only: no temp file is left"
        );
    }

    /// evidence.add.66: an already-intact target counts as stored, so a
    /// digest staged twice in one transaction is written once.
    #[test]
    fn evidence_add_66_publish_counts_only_the_blobs_it_wrote() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"same");
        let lock = StoreLock::acquire(dir.path()).unwrap();
        let staged = vec![
            lock.stage(&digest, &b"same"[..]).unwrap().unwrap(),
            lock.stage(&digest, &b"same"[..]).unwrap().unwrap(),
        ];
        assert_eq!(lock.publish(staged).unwrap(), 1);
        assert_eq!(
            std::fs::read_dir(store_dir(dir.path())).unwrap().count(),
            1,
            "one blob, no temp file"
        );
        assert_eq!(
            lock.store(&digest, &b"same"[..]).unwrap(),
            StoreOutcome::AlreadyStored
        );
    }

    /// evidence.add.66: a second writer of the same repo waits for the
    /// lock, is refused naming the lock file when the wait runs out, and
    /// gets it once the first writer is done.
    #[test]
    fn evidence_add_66_a_second_store_writer_waits_for_the_lock() {
        let dir = TempDir::new().unwrap();
        let first = StoreLock::acquire(dir.path()).unwrap();
        let busy = StoreLock::acquire_within(dir.path(), std::time::Duration::from_millis(120))
            .unwrap_err();
        assert!(matches!(busy, ArtifactStoreError::Locked(_)), "{busy}");
        assert!(
            busy.to_string().contains(paths::ARTIFACT_STORE_LOCK_FILE)
                && busy.to_string().contains("retry"),
            "{busy}"
        );
        drop(first);
        // A parallel test that forks a child briefly holds a copy of the fd
        // until the child execs, so the release is not instant: retry within
        // a bound, as `acquire` does.
        let second =
            StoreLock::acquire_within(dir.path(), std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(
            second.store(&sha(b"v1"), &b"v1"[..]).unwrap(),
            StoreOutcome::Stored
        );
        assert!(
            dir.path().join(paths::ARTIFACT_STORE_LOCK_FILE).is_file(),
            "the lock file is never deleted"
        );
    }

    fn pointer_to(digest: &str) -> String {
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{digest}\nsize 7\n")
    }

    #[test]
    fn only_a_small_lfs_pointer_naming_the_digest_is_a_pointer() {
        let digest = sha(b"v1");
        assert!(is_lfs_pointer(pointer_to(&digest).as_bytes(), &digest));
        assert!(
            !is_lfs_pointer(pointer_to(&sha(b"other")).as_bytes(), &digest),
            "another digest is not this blob's pointer"
        );
        assert!(
            !is_lfs_pointer(format!("oid sha256:{digest}\n").as_bytes(), &digest),
            "no version line first"
        );
        assert!(
            !is_lfs_pointer(
                format!("{}{}", pointer_to(&digest), "x".repeat(1024)).as_bytes(),
                &digest
            ),
            "over 1 KiB"
        );
        assert!(!is_lfs_pointer(&[0xff, 0xfe, 0x00], &digest));
    }

    /// A blob that is a pointer to its own digest is not the bytes, and not "altered" either: the gate says so even when the working-tree file
    /// still matches, and it is no advisory.
    #[test]
    fn a_pointer_blob_is_a_violation_even_when_the_working_tree_matches() {
        let dir = TempDir::new().unwrap();
        let digest = sha(b"v1");
        std::fs::write(dir.path().join("smoke.json"), b"v1").unwrap();
        std::fs::create_dir_all(store_dir(dir.path())).unwrap();
        std::fs::write(blob_path(dir.path(), &digest), pointer_to(&digest)).unwrap();
        assert_eq!(stored_blob(dir.path(), &digest), Observed::LfsPointer);
        let ctx = ctx(
            dir.path(),
            vec![evidence("a.b.01", "smoke.json", &digest, 0)],
        );
        let violations = ArtifactStoreCheck.run(&ctx);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert_eq!(violations[0].class, FailureClass::StaleEvidence);
        assert!(unstored_attachments(&ctx).is_empty());

        std::fs::write(blob_path(dir.path(), &digest), b"v1").unwrap();
        assert!(
            ArtifactStoreCheck.run(&ctx).is_empty(),
            "the real bytes make it clean again"
        );
    }

    #[test]
    fn the_lfs_filter_file_is_created_appended_to_and_left_alone_once_it_holds_the_line() {
        let dir = TempDir::new().unwrap();
        assert!(!has_lfs_attributes(dir.path()).unwrap());
        assert!(ensure_lfs_attributes(dir.path()).unwrap(), "created");
        assert!(has_lfs_attributes(dir.path()).unwrap());
        assert!(!ensure_lfs_attributes(dir.path()).unwrap(), "already there");
        assert_eq!(
            std::fs::read_to_string(lfs_attributes_path(dir.path())).unwrap(),
            format!("{LFS_ATTRIBUTES_LINE}\n")
        );

        let other = TempDir::new().unwrap();
        std::fs::create_dir_all(other.path().join(".canon/artifacts")).unwrap();
        std::fs::write(lfs_attributes_path(other.path()), "*.bin -text").unwrap();
        assert!(ensure_lfs_attributes(other.path()).unwrap());
        assert_eq!(
            std::fs::read_to_string(lfs_attributes_path(other.path())).unwrap(),
            format!("*.bin -text\n{LFS_ATTRIBUTES_LINE}\n"),
            "what the file said stays"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_lfs_filter_file_is_not_written_through_a_symlinked_artifacts_directory() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".canon")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".canon/artifacts")).unwrap();
        assert!(matches!(
            ensure_lfs_attributes(dir.path()),
            Err(ArtifactStoreError::UnsafeStoreDir)
        ));
        assert!(
            std::fs::read_dir(outside.path()).unwrap().next().is_none(),
            "nothing written through the link"
        );
    }
}
