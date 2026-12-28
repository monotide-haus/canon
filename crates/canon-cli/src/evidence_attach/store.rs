//! Copying the bound files into the artifact store, after every refusal has passed (0.14 D4).

use super::BoundFile;
use canon_store::storage::Attachments;
use std::path::{Path, PathBuf};

/// Copy every bound file into the artifact store, all or nothing,
/// returning how many blobs this call wrote (a blob already stored
/// intact, or the same bytes bound twice, is not newly stored). Called
/// once every refusal has passed, just before the record is written, so
/// a record never names a blob the store lacks. The whole transaction
/// holds the repo's artifact-store lock
/// ([`canon_gate::artifact_store::StoreLock`]); a lock that stays busy
/// is reported against the first file. Every file is first re-read,
/// re-hashed and staged to a temp file in the store; only when all of
/// them have staged are they published. A file that changed since it
/// was hashed is refused rather than stored under a digest its bytes no
/// longer have, and then nothing is published. The error names that
/// file.
///
/// With `attachments: lfs` nothing is written until git-lfs is known to be
/// there ([`canon_gate::artifact_store::require_lfs`]), and the filter file
/// is in place before the first blob ([`canon_gate::artifact_store::ensure_lfs_attributes`]).
pub fn store_files<'f>(
    repo: &Path,
    attached: Attached<'f>,
) -> Result<
    usize,
    (
        &'f BoundFile,
        canon_gate::artifact_store::ArtifactStoreError,
    ),
> {
    store_files_held(repo, attached).map(|held| held.stored())
}

/// The bound files a write stores, and how `storage.attachments` sends them into git.
#[derive(Debug, Clone, Copy)]
pub struct Attached<'f> {
    pub files: &'f [BoundFile],
    pub attachments: Attachments,
}

/// The refusal [`store_files_held`] gives for a missing git-lfs, made before the caller prepares any directory: a refused write leaves the tree as it was.
pub fn require_store<'f>(
    repo: &Path,
    attached: Attached<'f>,
) -> Result<
    (),
    (
        &'f BoundFile,
        canon_gate::artifact_store::ArtifactStoreError,
    ),
> {
    match attached.files.first() {
        Some(first) if attached.attachments == Attachments::Lfs => {
            canon_gate::artifact_store::require_lfs(repo).map_err(|e| (first, e))
        }
        _ => Ok(()),
    }
}

/// [`store_files`], keeping the store lock for a caller that writes
/// several records naming these blobs (0.18): if one of those writes
/// fails, [`HeldStore::rollback`] removes exactly the blobs this call
/// published, while no other writer could have published them meanwhile.
pub fn store_files_held<'f>(
    repo: &Path,
    attached: Attached<'f>,
) -> Result<
    HeldStore,
    (
        &'f BoundFile,
        canon_gate::artifact_store::ArtifactStoreError,
    ),
> {
    use canon_gate::artifact_store::{
        ensure_lfs_attributes, require_lfs, ArtifactStoreError, StoreLock,
    };

    let Attached { files, attachments } = attached;
    let Some(first) = files.first() else {
        return Ok(HeldStore {
            lock: None,
            published: Vec::new(),
        });
    };
    // Before the lock file, a blob or the filter file: git-lfs missing refuses a write that would put plain bytes into git.
    if attachments == Attachments::Lfs {
        require_lfs(repo).map_err(|e| (first, e))?;
    }
    let lock = StoreLock::acquire(repo).map_err(|e| (first, e))?;
    if attachments == Attachments::Lfs {
        ensure_lfs_attributes(repo).map_err(|e| (first, e))?;
    }
    let mut staged = Vec::new();
    let mut sources = Vec::new();
    for file in files {
        let blob = file
            .reader()
            .map_err(ArtifactStoreError::from)
            .and_then(|reader| lock.stage(&file.sha256, reader))
            .map_err(|e| (file, e))?;
        if let Some(blob) = blob {
            staged.push(blob);
            sources.push(file);
        }
    }
    let published = lock
        .publish_paths(staged)
        .map_err(|(index, e)| (sources[index], e))?;
    Ok(HeldStore {
        lock: Some(lock),
        published,
    })
}

/// The blobs one [`store_files_held`] call stored, with the store
/// lock still held (none when there was nothing to store). Dropping it
/// keeps them and releases the lock.
#[derive(Debug)]
pub struct HeldStore {
    lock: Option<canon_gate::artifact_store::StoreLock>,
    published: Vec<PathBuf>,
}

impl HeldStore {
    /// How many blobs this call newly stored.
    pub fn stored(&self) -> usize {
        self.published.len()
    }

    /// Remove the blobs this call published, then release the lock.
    pub fn rollback(self) {
        if let Some(lock) = &self.lock {
            lock.unpublish(&self.published);
        }
    }
}

/// The line a write command prints after [`store_files`].
pub fn stored_line(command: &str, bound: usize, stored: usize) -> String {
    let under = if crate::served::served() {
        String::new()
    } else {
        format!(" under {}/", canon_model::paths::ARTIFACTS_SHA256_DIR)
    };
    format!(
        "{command}: artifact store holds {bound} bound file(s){under} ({stored} newly stored){}",
        crate::served::or(" — commit them with the ledger", "")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence_attach::bind_artifacts;
    use crate::evidence_attach::report_files::read_report;
    use canon_model::ReportFormat;
    use sha2::Digest;
    use sha2::Sha256;
    use tempfile::TempDir;

    /// A file that changed after it was bound refuses the whole store:
    /// the files before it are staged but never published, and no temp
    /// file is left behind.
    #[test]
    fn store_files_publishes_nothing_when_any_file_fails_to_stage() {
        let repo = TempDir::new().unwrap();
        std::fs::write(repo.path().join("a.png"), b"first").unwrap();
        std::fs::write(repo.path().join("b.png"), b"second").unwrap();
        let paths = vec![repo.path().join("a.png"), repo.path().join("b.png")];
        let files: Vec<BoundFile> = bind_artifacts(repo.path(), &paths, 1024)
            .unwrap()
            .into_iter()
            .map(|(_, f)| f)
            .collect();
        std::fs::write(repo.path().join("b.png"), b"rewritten").unwrap();

        let (failed, error) = store_files(
            repo.path(),
            Attached {
                files: &files,
                attachments: Attachments::Git,
            },
        )
        .unwrap_err();
        assert_eq!(
            failed.sha256, files[1].sha256,
            "the error names the file that changed"
        );
        assert!(
            matches!(
                error,
                canon_gate::artifact_store::ArtifactStoreError::Changed { .. }
            ),
            "{error}"
        );
        let store = canon_gate::artifact_store::store_dir(repo.path());
        assert_eq!(
            std::fs::read_dir(&store).unwrap().count(),
            0,
            "nothing published and no temp file left"
        );

        std::fs::write(repo.path().join("b.png"), b"second").unwrap();
        assert_eq!(
            store_files(
                repo.path(),
                Attached {
                    files: &files,
                    attachments: Attachments::Git
                }
            )
            .unwrap(),
            2
        );
        assert_eq!(
            store_files(
                repo.path(),
                Attached {
                    files: &files,
                    attachments: Attachments::Git
                }
            )
            .unwrap(),
            0,
            "already stored intact"
        );
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 2);
    }

    /// evidence.add.143 (#411): what is stored is the copy, the digest is of it, and a report changed after it was bound is
    /// refused with nothing stored.
    #[test]
    fn evidence_add_143_a_report_changed_after_it_was_read_is_refused_and_stores_nothing() {
        let repo = TempDir::new().unwrap();
        let report = |host: &str, case: &str| {
            format!("<testsuite hostname=\"{host}\"><testcase name=\"{case}\"/></testsuite>")
        };
        let path = repo.path().join("junit.xml");
        std::fs::write(&path, report("box", "a_b_01")).unwrap();
        let parsed = read_report(repo.path(), ReportFormat::Junit, &path, 4096).unwrap();
        let stored = "<testsuite><testcase name=\"a_b_01\"/></testsuite>";
        assert_eq!(parsed.sha256, format!("{:x}", Sha256::digest(stored)));
        let files = [parsed.file()];
        let attached = Attached {
            files: &files,
            attachments: Attachments::Git,
        };

        std::fs::write(&path, report("box", "a_b_02")).unwrap();
        let (_, error) = store_files(repo.path(), attached).unwrap_err();
        assert!(
            matches!(
                error,
                canon_gate::artifact_store::ArtifactStoreError::Changed { .. }
            ),
            "{error}"
        );
        assert!(!canon_gate::artifact_store::blob_path(repo.path(), &parsed.sha256).exists());

        std::fs::write(&path, report("box", "a_b_01")).unwrap();
        assert_eq!(store_files(repo.path(), attached).unwrap(), 1);
        let blob = canon_gate::artifact_store::blob_path(repo.path(), &parsed.sha256);
        assert_eq!(std::fs::read_to_string(blob).unwrap(), stored);
    }
}
