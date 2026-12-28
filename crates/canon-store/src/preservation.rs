//! The migration records ([`RecordKind::PreservationEvent`]) read without building their bodies: one lists every file a
//! migration touched, so it can be the largest record a repository holds, and a check asks only its operation id (#374).
//!
//! A sound file is told from its bytes: the record type reads them, which is the shape of the body; its members but the
//! lists answer what the envelope and the name ask; and the bytes without the space between them are what the digest is over.
//! A file that this does not prove sound is read as every record is, so what is wrong with it is said in the same words.

use std::collections::BTreeMap;
use std::path::Path;

use canon_model::envelope_check::{line_digest, validate_kind_matches_content, validate_line};
use canon_model::{layout, EvidenceViolation, PreservationEvent, RawRecord, RecordKind};
use serde::Deserialize as _;
use serde_json::value::RawValue;
use serde_json::Value;

use crate::git_tier::{read_counted, read_validated, GitTier};
use crate::tier::StoreError;

const KIND: RecordKind = RecordKind::PreservationEvent;

impl GitTier {
    /// Hands `each` every preservation event of this tier that reads, in path order, or why its body does not read as one,
    /// and returns the files that do not read, as [`crate::tier::Tier::read`] returns them. No record is kept.
    ///
    /// # Errors
    /// The directory cannot be listed or a file cannot be read, as a scan of the kind fails.
    pub fn preservation_events(
        &self,
        mut each: impl FnMut(Result<PreservationEvent, serde_json::Error>),
    ) -> Result<Vec<EvidenceViolation>, StoreError> {
        let mut violations = Vec::new();
        for candidate in self.candidates(KIND)? {
            match sound(read_counted(&candidate.absolute)?, &candidate.relative) {
                Some(event) => each(Ok(event)),
                None => match read_validated(KIND, &candidate)? {
                    Ok(raw) => each(PreservationEvent::deserialize(&raw.0)),
                    Err(violation) => violations.push(violation),
                },
            }
        }
        Ok(violations)
    }
}

/// The event of the file at `relative`, when its `bytes` prove it sound: one a full read accepts.
fn sound(mut bytes: Vec<u8>, relative: &Path) -> Option<PreservationEvent> {
    let event: PreservationEvent = serde_json::from_slice(&bytes).ok()?;
    let members: BTreeMap<String, &RawValue> = serde_json::from_slice(&bytes).ok()?;
    let mut head = serde_json::Map::new();
    for (name, value) in members {
        // the two lists, which no rule of the envelope or of the name asks about
        let value = match name.as_str() {
            "objects" => Value::Array(Vec::new()),
            "migration_summary" => continue,
            _ => serde_json::from_str(value.get()).ok()?,
        };
        head.insert(name, value);
    }
    let head = RawRecord(Value::Object(head));
    compact(&mut bytes);
    let found = head.0.get("digest")?.as_str()?;
    // equal digests also say that the bytes are in canonical form, which the digest in the name is taken over
    if line_digest(&bytes, found).as_deref() != Some(found) {
        return None;
    }
    validate_kind_matches_content(KIND, &head.0).ok()?;
    validate_line(KIND, &head, &bytes).ok()?;
    let components = layout::components(KIND, &head.0).ok()?;
    let name = layout::name(&components, &crate::partition::digest_of_bytes(&bytes));
    (name.relative_path(KIND.as_str(), "json") == relative).then_some(event)
}

/// Removes the space JSON allows between tokens from `json`, a document that reads.
fn compact(json: &mut Vec<u8>) {
    let (mut quoted, mut escaped) = (false, false);
    json.retain(|&byte| {
        if quoted {
            quoted = escaped || byte != b'"';
            escaped = !escaped && byte == b'\\';
            true
        } else {
            quoted = byte == b'"';
            !matches!(byte, b' ' | b'\n' | b'\r' | b'\t')
        }
    });
}
