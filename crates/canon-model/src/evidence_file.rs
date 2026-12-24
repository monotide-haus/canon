//! An evidence file by its name, and the summary that stays in git when one is moved to the server's store of old evidence.
//!
//! `kind=evidence/month=<yyyy-mm>/<time of the oldest record>_<digest8 of the file>.jsonl`, one record a line
//! (`canon_store::evidence_files`). A canon server with an `archive:` setting moves the files whose records are all superseded
//! to a DuckLake. Beside the others the archive then holds `<time>_<digest8>.summary.jsonl`, whose digest is of its own bytes.
//!
//! # A summary line
//! The record less two texts no check reads ([`summary`]), so every reader of the archive takes it as it takes a record. Its
//! `digest` is the original's and no longer that of the line: the checksum in the file's name vouches for a summary.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::envelope::RecordKind;
use crate::envelope_check::{validate_kind_matches_content, validate_line};
use crate::evidence::{EvidenceViolation, FailureClass, RawRecord};
use crate::layout::{components, split_stem, DIGEST_LEN};

/// The extension of an evidence file.
pub const EXTENSION: &str = "jsonl";
/// What the name of a summary has before the extension.
const SUMMARY: &str = ".summary";
/// Where a summary has the hash of an original that carries no digest (schema 1).
const ORIGINAL: &str = "original";

/// The companions of a record that only the row of a task reads. [`crate::EvidenceRecord`] has neither, so a summary reads as the
/// very record its original reads as: whatever a check folds, compares or hashes is the same.
const TASK_COMPANIONS: [&str; 2] = ["evidence", "evidence_note"];

/// Whether the evidence file at `path` is a summary.
pub fn is_summary(path: &Path) -> bool {
    path.extension().is_some_and(|end| end == EXTENSION)
        && path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.ends_with(SUMMARY))
}

/// What one record is told from every other by: its digest, or the hash of its canonical text when it carries none.
pub fn identity(json: &Value) -> String {
    let held = |field: &str| json.get(field).and_then(Value::as_str);
    held("digest").or_else(|| held(ORIGINAL)).map_or_else(
        || {
            let text = serde_json::to_vec(json).expect("a JSON value always serializes");
            format!("{:x}", Sha256::digest(text))
        },
        str::to_string,
    )
}

/// The line that stays in git for `record`: all of it but `evidence` and `evidence_note`. A record of a task keeps them, since its
/// row reads them; so does one with a `class`, which a release rule reads as it was written.
pub fn summary(record: &Value) -> Value {
    let mut line = record.clone();
    let hash = record.get("digest").is_none().then(|| identity(record));
    if let Some(members) = line.as_object_mut() {
        if !["task_id", "class"]
            .iter()
            .any(|name| members.contains_key(*name))
        {
            members.retain(|name, _| !TASK_COMPANIONS.contains(&name.as_str()));
        }
        if let Some(hash) = hash {
            members.insert(ORIGINAL.to_string(), Value::String(hash));
        }
    }
    line
}

fn parsed(line: &[u8]) -> Result<RawRecord, EvidenceViolation> {
    let json = serde_json::from_slice(line).map_err(|e| {
        EvidenceViolation::new(FailureClass::Malformed, "<candidate>", e.to_string())
    })?;
    validate_kind_matches_content(RecordKind::Evidence, &json)?;
    Ok(RawRecord(json))
}

/// The record in one line of an evidence file, once everything a read asks of it holds. Whoever moves a line away asks the same:
/// what the gate refuses stays where the gate sees it.
pub fn check(line: &[u8]) -> Result<RawRecord, EvidenceViolation> {
    let raw = parsed(line)?;
    validate_line(RecordKind::Evidence, &raw, line)?;
    crate::validate_evidence(&raw)?;
    // the name of the record, which reports and cursors use
    components(RecordKind::Evidence, &raw.0)?;
    Ok(raw)
}

/// The same for a line of a summary: canon wrote it of a record that had passed [`check`], and the file's checksum holds it.
pub fn check_summary(line: &[u8]) -> Result<RawRecord, EvidenceViolation> {
    let raw = parsed(line)?;
    components(RecordKind::Evidence, &raw.0)?;
    Ok(raw)
}

/// The digest an evidence file's name ends in, over its bytes.
pub fn digest(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter()
        .take(DIGEST_LEN / 2)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The folder and the start of the name of a file whose oldest record is of `oldest`.
fn placed_by(oldest: DateTime<Utc>) -> (String, String) {
    (
        format!("month={}", oldest.format("%Y-%m")),
        oldest.format("%Y%m%dt%H%M%S%3fz").to_string(),
    )
}

/// Where the file `bytes`, whose oldest record is of `oldest`, lies below `kind=evidence/`.
pub fn place(oldest: DateTime<Utc>, bytes: &[u8]) -> PathBuf {
    let (month, time) = placed_by(oldest);
    Path::new(&month).join(format!("{time}_{}.{EXTENSION}", digest(bytes)))
}

/// The time of the first line of `bytes`, which is the oldest.
fn oldest(bytes: &[u8]) -> Option<DateTime<Utc>> {
    #[derive(Deserialize)]
    struct Oldest {
        at: DateTime<Utc>,
    }
    let line = bytes.split(|byte| *byte == b'\n').next()?;
    let first: Oldest = serde_json::from_slice(line).ok()?;
    Some(first.at)
}

/// Where the summary `bytes` lies below `kind=evidence/`; `None` when its first line has no time.
pub fn summary_place(bytes: &[u8]) -> Option<PathBuf> {
    let place = place(oldest(bytes)?, bytes);
    Some(place.with_extension(format!("{}.{EXTENSION}", &SUMMARY[1..])))
}

/// Whether the bytes are the ones the folder and the name of `path` were made of.
pub fn is_as_named(path: &Path, bytes: &[u8]) -> bool {
    let folder = path.parent().and_then(Path::file_name);
    let (Some(stem), Some(folder)) = (
        path.file_stem().and_then(|stem| stem.to_str()),
        folder.and_then(|folder| folder.to_str()),
    ) else {
        return false;
    };
    let Some((time, found)) = split_stem(stem.strip_suffix(SUMMARY).unwrap_or(stem)) else {
        return false;
    };
    found == digest(bytes)
        && oldest(bytes)
            .map(placed_by)
            .is_some_and(|(month, at)| month == folder && at == time)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::EvidenceRecord;

    #[test]
    fn a_summary_reads_as_the_record_its_original_reads_as() {
        let hash = "cd".repeat(32);
        let record = json!({
            "schema": 3, "kind": "evidence", "at": "2026-11-17T13:56:48.241738190Z", "activity": "verification",
            "authority": "unrecorded", "actor": {"agent_id": "impl", "role": "implementer", "session_id": "s-1"},
            "scenario_id": "shop.cart.01", "verification": "faithful", "digest": format!("sha256:{hash}"),
            "evidence": {"kind": "test-run", "ref": "ci:1"}, "evidence_note": {"summary": "ran"}, "staging_id": "ab",
            "attachments": [{"path": "junit.xml", "sha256": hash, "format": "junit", "case": "adds", "test_file": "a.rs", "test_symbol": "adds", "outcome": "passed"}],
        });
        let typed = |json: &Value| {
            serde_json::to_value(EvidenceRecord::deserialize(json).unwrap()).unwrap()
        };
        let line = summary(&record);
        assert_eq!(typed(&line), typed(&record));
        assert_eq!(
            (&line["digest"], &line["staging_id"]),
            (&record["digest"], &record["staging_id"])
        );
        assert!(line.get("evidence").is_none() && line.get("evidence_note").is_none());

        for (kept_by, value) in [("task_id", "add-cart#1.1"), ("class", "p1")] {
            let mut record = record.clone();
            record[kept_by] = json!(value);
            assert_eq!(summary(&record), record);
        }

        let mut first = json!({
            "schema": 1, "kind": "evidence", "at": "2026-01-01T00:00:00Z", "actor": {"agent_id": "impl"},
            "scenario_id": "shop.cart.01", "verdict": "faithful",
        });
        let without_a_digest = summary(&first);
        assert_eq!(identity(&without_a_digest), identity(&first));
        assert_eq!(
            typed(&without_a_digest),
            typed(&first),
            "it still has no digest"
        );
        first["evidence_note"] = json!("ran");
        assert_eq!(identity(&summary(&first)), identity(&first));
    }

    #[test]
    fn a_summary_is_held_to_its_own_name() {
        let bytes = b"{\"at\":\"2026-11-17T13:56:48.241738190Z\"}\n";
        let path = summary_place(bytes).unwrap();
        assert_eq!(
            path,
            Path::new("month=2026-11").join(format!(
                "20261117t135648241z_{}.summary.jsonl",
                digest(bytes)
            ))
        );
        assert!(is_summary(&path) && is_as_named(&path, bytes));
        assert!(!is_as_named(
            &path,
            b"{\"at\":\"2026-11-17T13:56:48.241738191Z\"}\n"
        ));
        assert!(!is_summary(Path::new(
            "month=2026-11/20261117t135648241z_0a1b2c3d.jsonl"
        )));
    }
}
