//! The derived index of the record files on disk, and what a command has asked about once.
//!
//! # Once a command
//! A command that records asks more than once: before the write, for the promotion and for the steps after it. While it
//! holds [`hold`] the index is parsed once and each kind of a tier is listed once; what it wrote is listed again
//! ([`wrote`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::{paths, EvidenceViolation, RecordKind};
use canon_store::git_tier::{GitTier, Listed, RecordNames};
use serde::{Deserialize, Serialize};

use crate::record_scope::Facts;

/// What an index has to say of itself to be read: this canon, and this shape of its facts.
const MADE_BY: &str = concat!("canon ", env!("CARGO_PKG_VERSION"), " records 11");

/// A file younger than this is read and not kept: a rewrite within one tick of its time would leave its state as it was.
const SETTLE: std::time::Duration = canon_store::git_tier::FileStamp::SETTLE;

/// The side the archive's files are named by.
pub(crate) const ARCHIVE: &str = "archive";
/// The side of the ledger's files that a check of a pull request alone sweeps ([`crate::record_scope::Judged`]).
pub(crate) const BESIDE: &str = "beside";

/// The state of a file that must be unchanged for what was read from it to hold: length, time of change to its bytes and
/// to its entry, and which file it is. Off Unix there is no time of change to the entry and no file identity, so a
/// rewrite in place that keeps the length and the modification time is not seen there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp(u64, i64, i64, u64);

impl Stamp {
    /// The stamp, and whether the file has been left alone long enough for it to be kept.
    fn of(metadata: &std::fs::Metadata) -> (Stamp, bool) {
        let nanos = |time: std::io::Result<std::time::SystemTime>| {
            time.ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|since| i64::try_from(since.as_nanos()).ok())
                .unwrap_or_default()
        };
        let settled = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= SETTLE);
        #[cfg(unix)]
        let (changed, file) = {
            use std::os::unix::fs::MetadataExt as _;
            (
                metadata
                    .ctime()
                    .saturating_mul(1_000_000_000)
                    .saturating_add(metadata.ctime_nsec()),
                metadata.ino(),
            )
        };
        #[cfg(not(unix))]
        let (changed, file) = (nanos(metadata.created()), 0);
        (
            Stamp(metadata.len(), nanos(metadata.modified()), changed, file),
            settled,
        )
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Entry {
    stamp: Stamp,
    pub(crate) facts: Facts,
}

#[derive(Debug, Default, Deserialize)]
struct Held {
    made_by: String,
    files: HashMap<String, Arc<Entry>>,
}

/// One file of a sweep: its name in the index, its path as the tier names it, and what it says.
pub(crate) struct Swept {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) entry: Arc<Entry>,
    pub(crate) settled: bool,
}

/// A record file as a listing found it.
pub(crate) struct File {
    /// The path below the tier root, or for a `.feature` file below the repository.
    pub(crate) relative: PathBuf,
    stamp: Stamp,
    settled: bool,
}

impl File {
    pub(crate) fn of(listed: Listed) -> File {
        let (stamp, settled) = Stamp::of(&listed.metadata);
        File {
            relative: listed.relative,
            stamp,
            settled,
        }
    }
}

/// The record files of one kind of a tier, and for evidence the refusal of every other file there.
pub(crate) struct Listing {
    pub(crate) files: Vec<File>,
    pub(crate) refused: Vec<EvidenceViolation>,
}

/// What a command has asked about once and does not ask again.
#[derive(Default)]
struct Kept {
    /// The entries of the index file of a repository, as parsed or written last.
    index: Option<(PathBuf, HashMap<String, Arc<Entry>>)>,
    /// By the root of the tier and the kind.
    listings: HashMap<(PathBuf, RecordKind), Arc<Listing>>,
    names: HashMap<(PathBuf, RecordKind), RecordNames>,
}

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// While it lives, this thread's command parses the index once and lists each kind once ([`hold`]).
#[must_use]
pub(crate) struct OneCommand(Option<Kept>);

impl Drop for OneCommand {
    fn drop(&mut self) {
        KEPT.set(self.0.take());
    }
}

/// Starts a command. It belongs to the command, never to the process: `canon dashboard` and a batch run many, and each
/// sees the files as they are when it asks. One that holds it calls [`wrote`] after each write of a record.
pub(crate) fn hold() -> OneCommand {
    OneCommand(KEPT.replace(Some(Kept::default())))
}

/// Records of `kind` were written to the ledger `ledger`, or moved from it to the archive: both sides of the kind are
/// listed again when next asked about.
pub(crate) fn wrote(ledger: &Path, kind: RecordKind) {
    let tier = GitTier::new(ledger);
    let archive = tier.archive_tier();
    KEPT.with_borrow_mut(|kept| {
        let Some(kept) = kept else { return };
        for side in [Some(&tier), archive.as_ref()].into_iter().flatten() {
            let key = (side.root().to_path_buf(), kind);
            kept.listings.remove(&key);
            kept.names.remove(&key);
        }
    });
}

/// Counts a listing of `kind` in `tier` ([`crate::work_count`]).
fn count_listing(tier: &GitTier, kind: RecordKind, what: &str) {
    let side = tier
        .root()
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let key = format!("{side}/{}{what}", kind.as_str());
    crate::work_count::add(|work| *work.listings.entry(key).or_default() += 1);
}

/// The record files of `kind` in `tier`, listed once a command; `None` when they cannot be listed.
pub(crate) fn listing(tier: &GitTier, kind: RecordKind) -> Option<Arc<Listing>> {
    let key = (tier.root().to_path_buf(), kind);
    if let Some(held) = KEPT.with_borrow(|kept| kept.as_ref()?.listings.get(&key).cloned()) {
        return Some(held);
    }
    let (listed, refused) = if kind == RecordKind::Evidence {
        tier.evidence_listed().ok()?
    } else {
        (tier.listed(kind).ok()?, Vec::new())
    };
    count_listing(tier, kind, "");
    let listing = Arc::new(Listing {
        files: listed.into_iter().map(File::of).collect(),
        refused,
    });
    KEPT.with_borrow_mut(|kept| {
        if let Some(kept) = kept {
            kept.listings.insert(key, Arc::clone(&listing));
        }
    });
    Some(listing)
}

/// The names of the archived records of `kind` beside `tier`, listed once a command; none without an archive.
pub(crate) fn archive_names(tier: &GitTier, kind: RecordKind) -> Option<RecordNames> {
    let Some(archive) = tier.archive_tier() else {
        return tier.archive_names(kind).ok();
    };
    let key = (archive.root().to_path_buf(), kind);
    if let Some(held) = KEPT.with_borrow(|kept| kept.as_ref()?.names.get(&key).cloned()) {
        return Some(held);
    }
    let names = archive.record_names(kind).ok()?;
    count_listing(&archive, kind, " names");
    KEPT.with_borrow_mut(|kept| {
        if let Some(kept) = kept {
            kept.names.insert(key, names.clone());
        }
    });
    Some(names)
}

/// The index of one call: what was held, what this call has confirmed or read, and whether to write it back.
#[derive(Default)]
pub(crate) struct Index {
    held: HashMap<String, Arc<Entry>>,
    dirty: bool,
}

impl Index {
    pub(crate) fn open(repo: &Path) -> Index {
        let parsed = KEPT.with_borrow(|kept| {
            let (of, files) = kept.as_ref()?.index.as_ref()?;
            (of == repo).then(|| files.clone())
        });
        if let Some(held) = parsed {
            return Index { held, dirty: false };
        }
        let held = canon_store::eio::read(repo.join(paths::RECORD_INDEX_FILE))
            .ok()
            .and_then(|bytes| {
                crate::work_count::add(|work| work.index_parses += 1);
                serde_json::from_slice::<Held>(&bytes).ok()
            })
            .filter(|held| held.made_by == MADE_BY);
        let Some(Held { files, .. }) = held else {
            return Index {
                held: HashMap::new(),
                dirty: true,
            };
        };
        Index::keep(repo, || files.clone());
        Index {
            held: files,
            dirty: false,
        }
    }

    /// Keeps `files` as what the index file of `repo` holds, for the rest of a command that holds [`hold`].
    fn keep(repo: &Path, files: impl FnOnce() -> HashMap<String, Arc<Entry>>) {
        KEPT.with_borrow_mut(|kept| {
            if let Some(kept) = kept {
                kept.index = Some((repo.to_path_buf(), files()));
            }
        });
    }

    /// The facts of `listed`, paths below `root`, in its order: the held ones of each file that has not changed, and `read`
    /// for the others, all asked at once. `None` when `read` has no answer.
    pub(crate) fn sweep(
        &mut self,
        side: &str,
        root: &Path,
        listed: &[File],
        read: impl FnOnce(&[&Path]) -> Option<Vec<Facts>>,
    ) -> Option<Vec<Swept>> {
        let mut swept = Vec::with_capacity(listed.len());
        let mut changed = Vec::new();
        for file in listed {
            let name = format!("{side}/{}", file.relative.display());
            match self.held.remove(&name) {
                Some(entry) if entry.stamp == file.stamp => swept.push(Some(Swept {
                    name,
                    path: file.relative.clone(),
                    entry,
                    settled: file.settled,
                })),
                _ => {
                    changed.push((swept.len(), name, file));
                    swept.push(None);
                }
            }
        }
        if !changed.is_empty() {
            let paths: Vec<&Path> = changed
                .iter()
                .map(|change| change.2.relative.as_path())
                .collect();
            let facts = read(&paths)?;
            for ((at, name, file), facts) in changed.into_iter().zip(facts) {
                // one changed while it was read may have given its old content: the next call reads it again
                let settled = file.settled
                    && facts.sound()
                    && std::fs::metadata(root.join(&file.relative))
                        .is_ok_and(|after| Stamp::of(&after).0 == file.stamp);
                self.dirty |= settled;
                swept[at] = Some(Swept {
                    name,
                    path: file.relative.clone(),
                    entry: Arc::new(Entry {
                        stamp: file.stamp,
                        facts,
                    }),
                    settled,
                });
            }
        }
        Some(swept.into_iter().flatten().collect())
    }

    /// Drops what is still held under `prefix` once its files were swept: each stands for a file that is gone.
    pub(crate) fn forget(&mut self, prefix: &str) {
        let held = self.held.len();
        self.held.retain(|name, _| !name.starts_with(prefix));
        self.dirty |= self.held.len() != held;
    }

    /// Writes the index back when a file was read, added or removed: `swept` in place of all it held but what not every command
    /// sweeps, the archive's files and those named [`BESIDE`].
    pub(crate) fn save(mut self, repo: &Path, swept: &[&[Swept]]) {
        let apart: Vec<(String, Arc<Entry>)> = self
            .held
            .extract_if(|name, _| {
                [ARCHIVE, BESIDE]
                    .iter()
                    .any(|side| name.split('/').next() == Some(side))
            })
            .collect();
        // what is still held stands for a file that is gone
        if !self.dirty && self.held.is_empty() {
            return;
        }
        let swept = swept.iter().copied().flatten();
        Index::write(repo, swept, &apart);
    }

    /// [`Self::save`] after a sweep of the files under `prefix` alone: what is held of any other file stays.
    pub(crate) fn save_part(mut self, repo: &Path, prefix: &str, swept: &[Swept]) {
        let gone = self
            .held
            .extract_if(|name, _| name.starts_with(prefix))
            .count();
        if !self.dirty && gone == 0 {
            return;
        }
        let kept: Vec<(String, Arc<Entry>)> = self.held.into_iter().collect();
        Index::write(repo, swept.iter(), &kept);
    }

    /// An index that cannot be written is built again next time.
    fn write<'a>(
        repo: &Path,
        swept: impl Iterator<Item = &'a Swept>,
        kept: &'a [(String, Arc<Entry>)],
    ) {
        #[derive(Serialize)]
        struct Written<'a> {
            made_by: &'a str,
            files: HashMap<&'a str, &'a Entry>,
        }
        let written: Vec<(&str, &Arc<Entry>)> = swept
            .filter(|file| file.settled)
            .map(|file| (file.name.as_str(), &file.entry))
            .chain(kept.iter().map(|(name, entry)| (name.as_str(), entry)))
            .collect();
        Index::keep(repo, || {
            written
                .iter()
                .map(|&(name, entry)| (name.to_string(), Arc::clone(entry)))
                .collect()
        });
        let written = Written {
            made_by: MADE_BY,
            files: written
                .into_iter()
                .map(|(name, entry)| (name, &**entry))
                .collect(),
        };
        let file = repo.join(paths::RECORD_INDEX_FILE);
        let (Some(dir), Ok(bytes)) = (file.parent(), serde_json::to_vec(&written)) else {
            return;
        };
        if crate::search::index::prepare_dir(dir).is_ok() {
            let _unwritten = canon_store::atomic::write_rebuildable(&file, &bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record_scope::Keys;

    #[test]
    fn a_file_changed_while_it_was_read_is_not_noted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.json");
        std::fs::write(&file, "{}").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - 30 * SETTLE)
            .unwrap();
        let listed = || {
            vec![File::of(Listed {
                relative: PathBuf::from("a.json"),
                metadata: std::fs::metadata(&file).unwrap(),
            })]
        };
        let facts = |paths: &[&Path]| {
            Some(
                paths
                    .iter()
                    .map(|_| Facts::Record(Keys::default()))
                    .collect(),
            )
        };

        let quiet = Index::default()
            .sweep("ledger", dir.path(), &listed(), facts)
            .unwrap();
        assert!(quiet[0].settled);

        let rewritten = Index::default()
            .sweep("ledger", dir.path(), &listed(), |paths| {
                std::fs::write(&file, "{ }").unwrap();
                facts(paths)
            })
            .unwrap();
        assert!(!rewritten[0].settled);
    }
}
