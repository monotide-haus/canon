//! The record files below a folder, and the records in them: a file of evidence holds one record on each line, every other record
//! file holds one record. By directory listing, not by canon's own reading of it.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Every file below `dir`, in path order; none when there is no such folder.
pub fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_below(&path));
        } else {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The record files below `dir`, in path order.
pub fn record_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = files_below(dir);
    found.retain(|path| {
        path.extension()
            .is_some_and(|end| end == "json" || end == "jsonl")
    });
    found
}

/// The records in one file.
pub fn records_in(file: &Path) -> Vec<Value> {
    let bytes = fs::read(file).unwrap();
    serde_json::Deserializer::from_slice(&bytes)
        .into_iter()
        .map(|record| record.unwrap_or_else(|e| panic!("{}: {e}", file.display())))
        .collect()
}

/// The records in the files below `dir`, in path order.
pub fn records_below(dir: &Path) -> Vec<Value> {
    record_files(dir)
        .iter()
        .flat_map(|file| records_in(file))
        .collect()
}

/// Whether `path` is of the derived indexes of the records and of the code tree, which a refused call may leave: git
/// ignores them, they hold no record and the next call that needs one builds it again. Each is told by its name, so that
/// anything else in their directory, a file half written among it, still counts as something the call left.
pub fn is_derived_index(path: &Path) -> bool {
    use canon_model::paths::{
        CODE_INDEX_FILE, CODE_TREE_FILE, INDEX_DIR, INDEX_FILE, RECORD_INDEX_FILE,
    };
    // the directory itself counts, for a walk that lists directories: the first call to keep an index makes it
    if path.ends_with(INDEX_DIR) {
        return true;
    }
    let is = |file: &str| path.ends_with(file);
    [
        RECORD_INDEX_FILE,
        CODE_TREE_FILE,
        CODE_INDEX_FILE,
        INDEX_FILE,
    ]
    .into_iter()
    .any(is)
        || ["-wal", "-shm"]
            .iter()
            .any(|beside| is(&format!("{INDEX_FILE}{beside}")))
        || is(&format!("{INDEX_DIR}/.gitignore"))
}
