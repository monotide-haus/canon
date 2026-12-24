//! Atomic file replacement — the donor's atomic-write pattern (C6) — write to a unique sibling
//! temp file, `fsync` it, then `rename` it over the target, so a
//! process kill mid-write can never leave `path` holding a torn/
//! partial JSON file. `rename` within the same directory (hence same
//! filesystem) is a POSIX-atomic replace: any concurrent reader of
//! `path` observes either the fully-old or the fully-new bytes, never
//! a mix.
//!
//! Ported from the vendored upstream session-parser project's atomic
//! replace (`replace_file`) combined with the donor's
//! write/fsync/rename/cleanup-on-failure shape (`atomic_write_bytes`),
//! including that same donor's temp-name convention
//! (`<filename>.<pid>.<nanos-hex>.tmp`) adapted here to
//! `<filename>.tmp.<pid>.<nanos-hex>` per this crate's own naming
//! preference.
//!
//! Durability: on Unix [`write_atomic`] returns only after the file's bytes
//! (`sync_all` on the temp file) and the directory entry the `rename`
//! created ([`sync_dir`] on the parent) are on disk. canon is also built for
//! Windows (`x86_64-pc-windows-msvc`); there a directory cannot be opened with
//! `File::open`, so the write is the file sync and the `rename` and nothing
//! more, exactly as before. This module does not claim anything stronger for
//! Windows.

use std::io::{self, Write};
use std::path::Path;

/// Write `bytes` to `path` atomically and durably (Unix). Creates `path`'s
/// parent directories first, then writes+syncs a unique sibling temp file,
/// `rename`s it over `path`, and syncs the parent directory so the new entry
/// survives a power loss. On any failure before the `rename` the temp file is
/// best-effort removed rather than left as litter and `path` is untouched.
///
/// A failure of the final directory sync is an error, not a warning: by then
/// `path` already holds the new bytes, but they are not known to be on disk.
/// A caller treats it like any other failed write.
///
/// Limit: directories this call creates (`create_dir_all`) are not themselves
/// synced, so the first record in a brand-new directory can vanish with that
/// directory after a crash; every later write into it is covered.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, bytes, true)
}

/// [`write_atomic`] without the syncs, for a file that can be made again (the scenario index): the same temp file and
/// `rename`, so a reader never sees half of a write. After a crash the file may be empty or cut short; its reader finds that
/// when it does not parse, and writes it again. A write that has to make the directory is synced like any other, so that a
/// record written there later does not stand in a directory the disk never got.
pub fn write_rebuildable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let new_directory = !path.parent().is_some_and(Path::is_dir);
    replace(path, bytes, new_directory)
}

/// Whether `name` is one [`write_atomic`] gives a file it has not finished: what a killed process leaves of its write.
pub fn is_unfinished(name: &str) -> bool {
    finished_name(name).is_some()
}

/// The name [`write_atomic`] would have given the file it calls `name` until it is finished; `None` for any other name.
pub fn finished_name(name: &str) -> Option<&str> {
    let mut parts = name.rsplitn(4, '.');
    let (nanos, pid, tmp, of) = (parts.next(), parts.next(), parts.next(), parts.next()?);
    let digits = |part: Option<&str>, radix| {
        part.is_some_and(|part| !part.is_empty() && part.chars().all(|c| c.is_digit(radix)))
    };
    (tmp == Some("tmp") && digits(pid, 10) && digits(nanos, 16)).then_some(of)
}

fn replace(path: &Path, bytes: &[u8], synced: bool) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "write_atomic: path has no parent directory: {}",
                path.display()
            ),
        )
    })?;
    // A bare file name has the parent `""`, which means the working directory.
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };

    // 0.58b F3: record every directory we are about to create up to and including
    // the deepest pre-existing ancestor so every newly created directory entry is synced.
    let mut dirs_to_sync: Vec<std::path::PathBuf> = Vec::new();
    {
        let mut cursor = dir;
        loop {
            dirs_to_sync.push(cursor.to_path_buf());
            if cursor.exists() {
                break;
            }
            match cursor.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => cursor = parent,
                _ => break,
            }
        }
    }
    std::fs::create_dir_all(dir)?;

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp_name = format!(
        "{}.tmp.{}.{:x}",
        path.file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("canon-store-record"),
        std::process::id(),
        nanos
    );
    let tmp_path = dir.join(tmp_name);

    let result = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        if synced {
            file.sync_all()?;
            #[cfg(debug_assertions)]
            trace::record(trace::Event::FileSync(tmp_path.clone()));
        }
        std::fs::rename(&tmp_path, path)?;
        #[cfg(debug_assertions)]
        trace::record(trace::Event::Rename {
            from: tmp_path.clone(),
            to: path.to_path_buf(),
        });
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return result;
    }
    if !synced {
        return Ok(());
    }
    // After the rename, sync the leaf directory and every newly created ancestor
    // up to and including the deepest pre-existing ancestor (0.58b F3).
    for sync_target in &dirs_to_sync {
        sync_dir(sync_target)?;
    }
    Ok(())
}

/// Unlink `path` and sync its parent directory so the removal is durable (0.58b F3).
pub fn remove_file_durable(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)?;
    if let Some(parent) = path.parent() {
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        sync_dir(parent)?;
    }
    Ok(())
}

/// Flush `dir`'s entries (a `rename` or create made inside it) to disk.
///
/// Unix only: Windows cannot open a directory with `File::open`, so there this does nothing and the
/// callers behave as they did before it existed. The error keeps the underlying kind and names the directory.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        std::fs::File::open(dir)
            .and_then(|handle| handle.sync_all())
            .map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("could not sync directory {}: {e}", dir.display()),
                )
            })?;
        #[cfg(debug_assertions)]
        trace::record(trace::Event::DirSync(dir.to_path_buf()));
    }
    Ok(())
}

/// The tests' durability trace: debug builds only (the module and [`trace::Event`] do not exist in a release build, and neither do the
/// calls that build the events), a per-thread log of the sync and rename steps [`write_atomic`] and the artifact store take, in order,
/// so a test can assert "file sync, then rename, then directory sync".
#[cfg(debug_assertions)]
pub mod trace {
    use std::path::PathBuf;

    /// One durability step.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Event {
        /// A file's bytes were synced (`sync_all`).
        FileSync(PathBuf),
        /// `from` was renamed to `to`.
        Rename { from: PathBuf, to: PathBuf },
        /// A directory's entries were synced.
        DirSync(PathBuf),
    }

    thread_local! {
        static LOG: std::cell::RefCell<Vec<Event>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Append `event` to this thread's log.
    pub fn record(event: Event) {
        LOG.with(|log| log.borrow_mut().push(event));
    }

    /// Take and clear this thread's log.
    pub fn take() -> Vec<Event> {
        LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_final_content_and_leaves_no_tmp_residue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        write_atomic(&path, br#"{"a":1}"#).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), br#"{"a":1}"#);

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp file(s) left behind after a successful write: {leftovers:?}"
        );
    }

    #[test]
    fn overwrites_an_existing_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        write_atomic(&path, b"first").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
    }

    #[test]
    fn creates_missing_parent_directories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .join("kind=change")
            .join("area=x")
            .join("record.json");
        write_atomic(&path, b"nested").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"nested");
    }

    /// tier.durability.02 (F1 failure path): a path with no parent is refused as invalid input.
    #[test]
    fn tier_durability_02_a_path_with_no_parent_is_invalid_input() {
        let err = write_atomic(Path::new("/"), b"x").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    /// tier.durability.01 (F1): file sync, rename, parent directory sync, in that order.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn tier_durability_01_one_write_syncs_the_file_then_renames_then_syncs_the_parent_directory() {
        assert_write_order();
    }

    /// tier.durability-release.01 (F4), the single-write half: a debug build, where the trace exists, still sees file sync, rename, directory sync in that order.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn tier_durability_release_01_a_debug_build_traces_file_sync_then_rename_then_directory_sync() {
        assert_write_order();
    }

    #[cfg(all(unix, debug_assertions))]
    fn assert_write_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.json");
        trace::take();
        write_atomic(&path, b"x").unwrap();
        let events = trace::take();
        let [trace::Event::FileSync(synced), trace::Event::Rename { from, to }, trace::Event::DirSync(parent)] =
            events.as_slice()
        else {
            panic!("expected file sync, rename, directory sync in that order, got {events:?}");
        };
        assert_eq!(
            synced, from,
            "the file synced is the temp file that is then renamed"
        );
        assert_eq!(to, &path);
        assert_eq!(parent, dir.path());
    }

    /// tier.durability.02 (F1 failure path): a refused path records no sync.
    #[cfg(all(unix, debug_assertions))]
    #[test]
    fn tier_durability_02_a_refused_path_records_no_sync() {
        trace::take();
        write_atomic(Path::new("/"), b"x").unwrap_err();
        assert!(trace::take().is_empty());
    }

    /// tier.durability.05 (F3 failure path). Unix, not root: a parent that can be written and searched but not read lets the temp file and `rename` succeed and fails only the
    /// directory sync. Skipped (and says so) as root, who can open any directory, and on Windows.
    #[cfg(unix)]
    #[test]
    fn tier_durability_05_an_unreadable_parent_fails_the_directory_sync_naming_the_directory_skipped_as_root(
    ) {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("closed");
        std::fs::create_dir(&parent).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o300)).unwrap();
        let restore = |mode| {
            std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        if std::fs::File::open(&parent).is_ok() {
            restore(0o700);
            eprintln!("skipped: running as root, who can open an unreadable directory");
            return;
        }
        let path = parent.join("record.json");
        let err = write_atomic(&path, b"new").unwrap_err();
        restore(0o700);
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(
            err.to_string().contains(&parent.display().to_string()),
            "the error names the directory: {err}"
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"new",
            "the rename had already placed the bytes: the error means not known to be on disk"
        );
    }

    /// tier.durability-release.02 (F4, failure path): in the source of the two writers, the trace module and every call that builds one of its events stand under
    /// `#[cfg(debug_assertions)]`, so a release build neither has them nor copies a path for them. The release build itself is held by `cargo build --release`
    /// and `cargo test --release --no-run` over this crate and `canon-gate`.
    #[test]
    fn tier_durability_release_02_every_trace_call_in_the_writers_stands_under_cfg_debug_assertions(
    ) {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in ["src/atomic.rs", "../canon-gate/src/artifact_store.rs"] {
            let text = std::fs::read_to_string(manifest.join(file)).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            let lines: Vec<&str> = code.lines().collect();
            let mut seen = 0;
            for (at, line) in lines.iter().enumerate() {
                let trimmed = line.trim_start();
                if trimmed.starts_with("//")
                    || !(trimmed.contains("trace::record(") || trimmed.starts_with("pub mod trace"))
                {
                    continue;
                }
                seen += 1;
                let attribute = lines[..at]
                    .iter()
                    .rev()
                    .find(|previous| {
                        !previous.trim().is_empty() && !previous.trim_start().starts_with("///")
                    })
                    .map(|previous| previous.trim());
                assert_eq!(
                    attribute,
                    Some("#[cfg(debug_assertions)]"),
                    "{file}:{}: `{trimmed}` is not under #[cfg(debug_assertions)]",
                    at + 1
                );
            }
            assert!(
                seen > 0,
                "{file} holds no trace call: the inspection looks at nothing"
            );
        }
    }
}
