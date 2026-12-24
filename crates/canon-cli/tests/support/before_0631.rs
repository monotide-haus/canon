//! Records as canon 0.30 to 0.63.0 laid them out: one file of indented JSON for each record, directly in its kind's folder.
//! For the tests of `canon migrate` and of the refusal before it, in this crate and in `canon-server`.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::fs;
use std::path::{Path, PathBuf};

use canon_model::{layout, RecordKind};
use serde_json::Value;

const MOVED: [RecordKind; 3] = [
    RecordKind::Evidence,
    RecordKind::Review,
    RecordKind::Finding,
];

/// The first eight hex digits of a hash of the canonical text of a record: what ends its file name.
pub type Digest8 = fn(&[u8]) -> String;

/// Every file below `dir`, in path order.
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

/// The records in one file of either layout.
pub fn records_in(file: &Path) -> Vec<Value> {
    let bytes = fs::read(file).unwrap();
    serde_json::Deserializer::from_slice(&bytes)
        .into_iter()
        .map(|record| record.unwrap_or_else(|e| panic!("{}: {e}", file.display())))
        .collect()
}

/// Every evidence, review and finding record below `canon` (a `.canon` folder), in either layout, the staged ones left out.
pub fn records_of(canon: &Path) -> Vec<Value> {
    ["ledger", "archive"]
        .iter()
        .flat_map(|root| MOVED.map(|kind| canon.join(root).join(format!("kind={}", kind.as_str()))))
        .flat_map(|dir| files_below(&dir))
        .flat_map(|file| records_in(&file))
        .collect()
}

/// The digests of [`records_of`], sorted; a record that stands twice is there twice.
pub fn digests(canon: &Path) -> Vec<String> {
    let mut digests: Vec<String> = records_of(canon)
        .iter()
        .map(|record| record["digest"].as_str().unwrap().to_string())
        .collect();
    digests.sort();
    digests
}

/// Write `record` below `root` (a ledger, an archive or the staging folder) as canon before 0.63.1 did.
pub fn put(root: &Path, record: &Value, digest8: Digest8) -> PathBuf {
    let kind = RecordKind::ALL
        .into_iter()
        .find(|kind| record["kind"] == kind.as_str())
        .expect("a known kind");
    let components = layout::components(kind, record).expect("the parts of its name");
    let name = layout::name(&components, &digest8(record.to_string().as_bytes()));
    let path = root.join(name.relative_path(kind.as_str(), "json"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec_pretty(record).unwrap()).unwrap();
    path
}

/// Take the records below `canon` apart into the files canon 0.63.0 would have.
pub fn take_apart(canon: &Path, digest8: Digest8) {
    for root in ["ledger", "archive", "ledger/_staging"] {
        let root = canon.join(root);
        for kind in MOVED {
            let dir = root.join(format!("kind={}", kind.as_str()));
            let records: Vec<Value> = files_below(&dir)
                .iter()
                .flat_map(|file| records_in(file))
                .collect();
            if dir.exists() {
                fs::remove_dir_all(&dir).unwrap();
            }
            for record in records {
                put(&root, &record, digest8);
            }
        }
    }
    fs::write(canon.join("format"), "0.58\n").unwrap();
}
