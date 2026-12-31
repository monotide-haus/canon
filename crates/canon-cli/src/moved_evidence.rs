//! The originals of evidence a canon server moved to its store of old evidence (0.63.1 F5). The archive holds a summary of each
//! ([`canon_model::evidence_file`]), and `canon query --history` shows whole records: the server fetches the originals and names
//! the file in [`ORIGINALS`], one record a line. canon knows neither the store nor how to reach it.

use std::collections::HashSet;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;

use canon_model::evidence_file::identity;
use canon_model::{RawRecord, RecordKind};
use canon_store::git_tier::GitTier;
use serde_json::Value;

/// The file with the originals, for one run of a server.
const ORIGINALS: &str = "CANON_MOVED_EVIDENCE";

/// Put the original of each record of `moved` into `records`.
///
/// # Errors
/// What is missing, when an original is not there or is not the record its summary names: the answer is all or nothing.
pub(crate) fn add(mut moved: HashSet<String>, records: &mut Vec<RawRecord>) -> Result<(), String> {
    if moved.is_empty() {
        return Ok(());
    }
    let missing = |count: usize| {
        format!(
            "{count} older evidence record(s) were moved to the server's store of old evidence, and their originals did not come from it"
        )
    };
    let Some(path) = std::env::var_os(ORIGINALS).map(PathBuf::from) else {
        return Err(missing(moved.len()));
    };
    let unread = |e: std::io::Error| format!("the originals of older evidence cannot be read: {e}");
    let file = std::fs::File::open(path).map_err(unread)?;
    for line in BufReader::new(file).lines() {
        let Ok(json) = serde_json::from_str::<Value>(&line.map_err(unread)?) else {
            continue;
        };
        // one the archive has no summary of stands in git itself, or was never there; a changed one stays missing
        let identity = identity(&json);
        if moved.contains(&identity)
            && GitTier::staged_body_violation(RecordKind::Evidence, &json).is_none()
        {
            moved.remove(&identity);
            records.push(RawRecord(json));
        }
    }
    if moved.is_empty() {
        Ok(())
    } else {
        Err(missing(moved.len()))
    }
}
