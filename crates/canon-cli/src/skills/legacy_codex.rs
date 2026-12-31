//! Removing the `.codex/skills` projection of canon 0.13.0 and earlier.

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::disk::content_hash;
use super::error::SkillsError;
use super::manifest::CanonicalManifest;

/// The skill root canon 0.13.0 and earlier projected Codex into. Codex never
/// reads it.
pub(crate) const LEGACY_CODEX_SKILLS: &str = ".codex/skills";
/// The legacy flattened Codex entrypoint.
const LEGACY_CODEX_ENTRYPOINT: &str = ".codex/skills/canon.md";
/// The legacy Codex sidecar directory (`reference/**`, `scripts/**`).
const LEGACY_CODEX_BUNDLE: &str = ".codex/skills/canon";

/// Whether a manifest key names a file of the legacy Codex projection.
/// Keys come from a file in the target repository, so anything but plain
/// path components is refused.
fn is_legacy_codex_key(key: &str) -> bool {
    let in_projection = key == LEGACY_CODEX_ENTRYPOINT
        || key
            .strip_prefix(LEGACY_CODEX_BUNDLE)
            .is_some_and(|rest| rest.starts_with('/'));
    in_projection
        && Path::new(key)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

/// The legacy Codex files canon's previous install lock proves canon wrote,
/// as `(key, recorded hash)`: recorded under the legacy projection, and still
/// holding exactly the bytes whose hash the lock recorded. An edited,
/// replaced, symlinked, or unrecorded file is never selected.
pub(crate) fn legacy_codex_removals<'m>(
    target_dir: &Path,
    previous: Option<&'m CanonicalManifest>,
) -> Vec<(&'m str, &'m str)> {
    let Some(previous) = previous else {
        return Vec::new();
    };
    previous
        .files
        .iter()
        .filter(|(key, _)| is_legacy_codex_key(key))
        .filter(|(key, hash)| {
            legacy_fs::read(target_dir, key).is_some_and(|bytes| content_hash(&bytes) == **hash)
        })
        .map(|(key, hash)| (key.as_str(), hash.as_str()))
        .collect()
}

/// Removes the lock-proven files `removals` (`(key, recorded hash)`), then
/// each directory they left empty below `stop_below`, which is never removed
/// (the legacy migration stops at `.codex`, so `.codex/skills` goes when
/// empty; a pruned projection stops at `<root>/skills/canon`). Any non-empty
/// directory and every file canon cannot prove it wrote stay. Each file's
/// hash is checked again at removal time; one that changed since it was
/// selected is kept. Returns the keys actually removed.
pub(crate) fn remove_proven<'k>(
    target_dir: &Path,
    removals: &[(&'k str, &str)],
    stop_below: &str,
) -> Result<Vec<&'k str>, SkillsError> {
    let mut dirs: Vec<&str> = Vec::new();
    let mut removed = Vec::new();
    for (key, hash) in removals {
        if legacy_fs::remove_file_if_hash(target_dir, key, hash)? {
            removed.push(*key);
        }
        let mut current = *key;
        while let Some((parent, _)) = current.rsplit_once('/') {
            if parent == stop_below || !parent.starts_with(stop_below) {
                break;
            }
            dirs.push(parent);
            current = parent;
        }
    }
    // Deepest first, so a parent is only removed after its children; the
    // key tie-break makes duplicates adjacent for `dedup`.
    dirs.sort_by(|a, b| {
        b.matches('/')
            .count()
            .cmp(&a.matches('/').count())
            .then_with(|| a.cmp(b))
    });
    dirs.dedup();
    for dir in dirs {
        legacy_fs::remove_dir_if_empty(target_dir, dir)?;
    }
    Ok(removed)
}

/// Filesystem access for the legacy Codex migration. Keys are
/// [`is_legacy_codex_key`]-validated `/`-separated relative paths.
///
/// On unix every component below `target_dir` is opened with `O_NOFOLLOW`,
/// and the file is hashed and unlinked relative to its parent's directory
/// handle, so replacing `.codex`, `skills`, or `canon` with a symlink, before
/// or during the migration, can never make it read or delete a file outside
/// the target.
#[cfg(unix)]
pub(crate) mod legacy_fs {
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use rustix::fs::{AtFlags, CWD, Mode, OFlags, openat, unlinkat};
    use rustix::io::Errno;

    use crate::skills::disk::content_hash;
    use crate::skills::error::SkillsError;

    fn io_error(target_dir: &Path, key: &str, errno: Errno) -> SkillsError {
        SkillsError::Io {
            path: target_dir.join(key),
            source: errno.into(),
        }
    }

    /// The directory holding `key`'s last component, reached without
    /// following a symlink below `target_dir`, and that component's name.
    /// `None` when any component is missing, a symlink, or not a directory.
    fn open_parent<'k>(target_dir: &Path, key: &'k str) -> Option<(OwnedFd, &'k str)> {
        let (dirs, name) = key.rsplit_once('/')?;
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let mut dir = openat(CWD, target_dir, flags, Mode::empty()).ok()?;
        for component in dirs.split('/') {
            dir = openat(&dir, component, flags | OFlags::NOFOLLOW, Mode::empty()).ok()?;
        }
        Some((dir, name))
    }

    /// The bytes of the regular file `name` in `dir`; `None` for a symlink,
    /// a non-regular file, or any read failure.
    fn read_in(dir: &OwnedFd, name: &str) -> Option<Vec<u8>> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let mut file = std::fs::File::from(openat(dir, name, flags, Mode::empty()).ok()?);
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    pub(crate) fn read(target_dir: &Path, key: &str) -> Option<Vec<u8>> {
        let (dir, name) = open_parent(target_dir, key)?;
        read_in(&dir, name)
    }

    /// Whether it unlinked the file: `false` when the file is gone, is not a
    /// regular file, or no longer holds the bytes `hash` names.
    pub(crate) fn remove_file_if_hash(
        target_dir: &Path,
        key: &str,
        hash: &str,
    ) -> Result<bool, SkillsError> {
        let Some((dir, name)) = open_parent(target_dir, key) else {
            return Ok(false);
        };
        if read_in(&dir, name).is_none_or(|bytes| content_hash(&bytes) != hash) {
            return Ok(false);
        }
        match unlinkat(&dir, name, AtFlags::empty()) {
            Ok(()) => Ok(true),
            Err(errno) if errno == Errno::NOENT => Ok(false),
            Err(errno) => Err(io_error(target_dir, key, errno)),
        }
    }

    /// `rmdir` relative to the parent's handle: it never follows a symlink
    /// and refuses a non-empty directory atomically.
    pub(crate) fn remove_dir_if_empty(target_dir: &Path, key: &str) -> Result<(), SkillsError> {
        let Some((dir, name)) = open_parent(target_dir, key) else {
            return Ok(());
        };
        match unlinkat(&dir, name, AtFlags::REMOVEDIR) {
            Ok(()) => Ok(()),
            Err(errno)
                if [Errno::NOENT, Errno::NOTEMPTY, Errno::EXIST, Errno::NOTDIR]
                    .contains(&errno) =>
            {
                Ok(())
            }
            Err(errno) => Err(io_error(target_dir, key, errno)),
        }
    }
}

/// Non-unix fallback. LIMITATION: without no-follow directory handles, each
/// operation checks the path for symlinks and then acts on it by path, so a
/// component replaced by a symlink or junction between the check and the
/// read, unlink, or rmdir is followed. The check narrows that window; it does
/// not close it.
#[cfg(not(unix))]
pub(crate) mod legacy_fs {
    use std::fs;
    use std::path::Path;

    use crate::skills::disk::{content_hash, reject_symlink_path_under};
    use crate::skills::error::SkillsError;

    pub(crate) fn read(target_dir: &Path, key: &str) -> Option<Vec<u8>> {
        let path = target_dir.join(key);
        reject_symlink_path_under(target_dir, &path).ok()?;
        fs::symlink_metadata(&path).ok()?.is_file().then_some(())?;
        fs::read(&path).ok()
    }

    pub(crate) fn remove_file_if_hash(
        target_dir: &Path,
        key: &str,
        hash: &str,
    ) -> Result<bool, SkillsError> {
        if read(target_dir, key).is_none_or(|bytes| content_hash(&bytes) != hash) {
            return Ok(false);
        }
        let path = target_dir.join(key);
        fs::remove_file(&path)
            .map(|()| true)
            .map_err(|source| SkillsError::Io { path, source })
    }

    pub(crate) fn remove_dir_if_empty(target_dir: &Path, key: &str) -> Result<(), SkillsError> {
        let path = target_dir.join(key);
        if reject_symlink_path_under(target_dir, &path).is_err()
            || !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir())
        {
            return Ok(());
        }
        let empty = fs::read_dir(&path)
            .map_err(|source| SkillsError::Io {
                path: path.clone(),
                source,
            })?
            .next()
            .is_none();
        if empty {
            fs::remove_dir(&path).map_err(|source| SkillsError::Io { path, source })?;
        }
        Ok(())
    }
}

/// Legacy Codex projection paths still present in `target_dir`.
pub(crate) fn legacy_codex_remnants(target_dir: &Path) -> Vec<PathBuf> {
    [LEGACY_CODEX_ENTRYPOINT, LEGACY_CODEX_BUNDLE]
        .into_iter()
        .map(|relative| target_dir.join(relative))
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn legacy_codex_keys_are_confined_to_the_legacy_projection() {
        assert!(is_legacy_codex_key(".codex/skills/canon.md"));
        assert!(is_legacy_codex_key(
            ".codex/skills/canon/reference/topic.md"
        ));
        assert!(!is_legacy_codex_key(".codex/skills/canonical.md"));
        assert!(!is_legacy_codex_key(".codex/skills/canon-old.md"));
        assert!(!is_legacy_codex_key(".codex/skills/user.md"));
        assert!(!is_legacy_codex_key(
            ".codex/skills/canon/../../../etc/passwd"
        ));
        assert!(!is_legacy_codex_key(".claude/skills/canon/SKILL.md"));
    }

    /// The race the no-follow walk closes: the removal set is proven, then a
    /// legacy directory is swapped for a symlink to an outside copy before
    /// the unlink. Removing by path would follow it and delete the copy.
    #[cfg(unix)]
    #[test]
    fn legacy_codex_removal_never_follows_a_dir_swapped_after_the_proof() {
        let key = ".codex/skills/canon/reference/topic.md";
        for swapped in [".codex/skills/canon", ".codex/skills", ".codex"] {
            let tmp = tempfile::tempdir().unwrap();
            let target = tmp.path().join("target");
            let outside = tmp.path().join("outside");
            fs::create_dir_all(target.join(".codex/skills/canon/reference")).unwrap();
            fs::write(target.join(key), "# topic\n").unwrap();
            let manifest = CanonicalManifest {
                version: 1,
                canon_version: None,
                source_commit: None,
                source_hash: "sha256:legacy".into(),
                providers: vec!["codex".into()],
                links: Vec::new(),
                files: BTreeMap::from([(key.to_string(), content_hash(b"# topic\n"))]),
                retained_files: BTreeMap::new(),
            };
            let removals = legacy_codex_removals(&target, Some(&manifest));
            assert_eq!(
                removals,
                vec![(key, manifest.files[key].as_str())],
                "{swapped}"
            );

            fs::create_dir_all(&outside).unwrap();
            let moved = outside.join("moved");
            fs::rename(target.join(swapped), &moved).unwrap();
            std::os::unix::fs::symlink(&moved, target.join(swapped)).unwrap();
            remove_proven(&target, &removals, ".codex").unwrap();

            let outside_file =
                moved.join(key.strip_prefix(swapped).unwrap().trim_start_matches('/'));
            assert!(
                outside_file.is_file(),
                "swapping {swapped} let the unlink follow it"
            );
            assert!(
                fs::symlink_metadata(target.join(swapped))
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
        }
    }
}
