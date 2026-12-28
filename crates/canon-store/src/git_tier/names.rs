//! The files of a tier before any is read: their names, their paths and their stamps.

use std::path::{Path, PathBuf};

use canon_model::envelope::RecordKind;

use super::cache::{load_candidates, FileStamp};
use super::SharedRead;
use crate::tier::StoreError;
#[cfg(doc)]
use crate::tier::Tier;

/// A record file found by a walk and not opened.
#[derive(Debug)]
pub struct Listed {
    /// The path below the tier root.
    pub relative: PathBuf,
    pub metadata: std::fs::Metadata,
}

impl Listed {
    pub(crate) fn of(absolute: &Path, relative: PathBuf) -> Result<Self, StoreError> {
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
    pub(crate) stamp: Option<FileStamp>,
    pub(crate) one_file_a_record: bool,
}

/// The record files of one kind on one tier: their names, listed once, none of them opened. A write reads the versions of its own
/// record through [`RecordNames::read`] and leaves every other file closed (#374). A record's file name starts with its name key
/// ([`canon_model::layout`]), and a scan accepts a record at no other path (`validate_file`), so the names alone say which files
/// can hold a given record.
#[derive(Debug, Clone)]
pub struct RecordNames {
    pub(crate) kind: RecordKind,
    pub(crate) root: PathBuf,
    pub(crate) one_file_a_record: bool,
    /// `(path below the kind directory, is a symlink)` of every entry named `<key>_<digest8>.json`.
    pub(crate) files: Vec<(PathBuf, bool)>,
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

pub(crate) fn refused_symlink(relative: &Path) -> StoreError {
    StoreError::Policy(format!(
        "refusing to traverse symlink `{}`",
        relative.display()
    ))
}
