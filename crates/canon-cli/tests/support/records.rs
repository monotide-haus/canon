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

/// Whether `path` is of the derived record index, which a refused call may leave: git ignores it, it holds no record and
/// the next call that needs it builds it again.
pub fn is_derived_index(path: &Path) -> bool {
    // the directory itself counts, for a walk that lists directories: the first call to keep the index makes it
    [
        ".canon/index",
        ".canon/index/records.json",
        ".canon/index/.gitignore",
    ]
    .iter()
    .any(|index| path.ends_with(index))
}
