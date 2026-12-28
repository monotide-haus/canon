//! The migration records ([`RecordKind::PreservationEvent`]) read without building their bodies: one lists every file a
//! migration touched, so it can be the largest record a repository holds, and a check asks only its operation id (#374).
//!
//! A sound file is told from its bytes: the record type reads them, which is the shape of the body; its members but the
//! lists answer what the envelope and the name ask; and the bytes without the space between them are what the digest is
//! over, as long as the keys and escapes in them are the canonical ones.
//! A file that this does not prove sound is read as every record is, so what is wrong with it is said in the same words.

use std::collections::BTreeMap;
use std::path::Path;

use canon_model::envelope_check::{line_digest, validate_kind_matches_content, validate_line};
use canon_model::{layout, EvidenceViolation, PreservationEvent, RawRecord, RecordKind};
use serde::Deserialize as _;
use serde_json::value::RawValue;
use serde_json::Value;

use crate::git_tier::{read_counted, GitTier};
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
            match self.preservation_event(&candidate.relative)? {
                Ok(event) => each(event),
                Err(violation) => violations.push(violation),
            }
        }
        Ok(violations)
    }

    /// The event of the file at `relative` below this tier, or why its body does not read as one; `Err` within when the file does
    /// not read. The body is built only when the bytes do not prove it sound.
    ///
    /// # Errors
    /// The file cannot be read.
    pub fn preservation_event(
        &self,
        relative: &Path,
    ) -> Result<Result<Result<PreservationEvent, serde_json::Error>, EvidenceViolation>, StoreError>
    {
        if let Some(event) = sound(read_counted(&self.root().join(relative))?, relative) {
            return Ok(Ok(Ok(event)));
        }
        Ok(self
            .each_of_files(KIND, &[relative], |read| {
                read.map(|raw| PreservationEvent::deserialize(&raw.0))
            })?
            .pop()
            .expect("the one file asked about"))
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
    // the digests are over the canonical form, and these bytes may be another writing of the same record
    if !canonical(&bytes) {
        return None;
    }
    let found = head.0.get("digest")?.as_str()?;
    // the digest in the record is over these bytes without it, the one in the name over all of them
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

/// The digits every whole number of that length keeps in the canonical form, which writes a number as a double.
const MAX_DIGITS: usize = 15;

/// Whether `json`, a compact document that reads, writes its keys and escapes as the canonical form does: the keys of
/// every object ascend, a string escapes only what has to be, and a number is a short row of digits, the only kind an event
/// holds. A key with an escape, or with a character above U+DFFF,
/// whose order in bytes is not its order in UTF-16, is not told here and counts against.
fn canonical(json: &[u8]) -> bool {
    // for each open object its last key, for each open array nothing
    let mut open: Vec<Option<Option<&[u8]>>> = Vec::new();
    let mut key_next = false;
    let mut at = 0;
    while let Some(&byte) = json.get(at) {
        match byte {
            b'{' => {
                open.push(Some(None));
                key_next = true;
            }
            b'[' => {
                open.push(None);
                key_next = false;
            }
            b'}' | b']' => {
                open.pop();
                key_next = false;
            }
            b',' => key_next = matches!(open.last(), Some(Some(_))),
            b'"' => {
                let start = at + 1;
                let mut escaped = false;
                at = start;
                while json.get(at).is_some_and(|&byte| byte != b'"') {
                    if json[at] == b'\\' {
                        if !canonical_escape(&json[at + 1..]) {
                            return false;
                        }
                        escaped = true;
                        at += 1;
                    }
                    at += 1;
                }
                if key_next {
                    let key = &json[start..at];
                    if escaped || key.iter().any(|&byte| byte >= 0xEE) {
                        return false;
                    }
                    if let Some(Some(last)) = open.last_mut() {
                        if last.is_some_and(|last| last >= key) {
                            return false;
                        }
                        *last = Some(key);
                    }
                    key_next = false;
                }
            }
            b'-' => return false,
            b'0'..=b'9' => {
                let rest = &json[at..];
                let end = rest
                    .iter()
                    .position(|&byte| matches!(byte, b',' | b'}' | b']'))
                    .unwrap_or(rest.len());
                if end > MAX_DIGITS || !rest[..end].iter().all(u8::is_ascii_digit) {
                    return false;
                }
                at += end;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    true
}

/// Whether `rest`, what follows a backslash, is an escape the canonical form writes: the short ones, and `\u00..` in small
/// letters for a control character that has no short one.
fn canonical_escape(rest: &[u8]) -> bool {
    match rest {
        [b'"' | b'\\' | b'b' | b'f' | b'n' | b'r' | b't', ..] => true,
        [b'u', b'0', b'0', b'0', low, ..] => matches!(low, b'0'..=b'7' | b'b' | b'e' | b'f'),
        [b'u', b'0', b'0', b'1', low, ..] => matches!(low, b'0'..=b'9' | b'a'..=b'f'),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Envelope, PreservationEventType, PreservationOutcome, RoleId};

    use super::*;
    use crate::tier::Tier as _;

    /// A record written with a key out of order or with a number in another form, its digest and its name taken over those
    /// bytes, is not vouched for.
    #[test]
    fn a_record_in_another_writing_is_left_to_the_full_reader() {
        let dir = tempfile::tempdir().unwrap();
        let actor = Actor::new("dev-1", RoleId::parse("implementer").unwrap());
        let envelope = Envelope::current(KIND, "2026-01-01T00:00:00Z".parse().unwrap(), actor);
        let tier = GitTier::new(dir.path());
        tier.write(&PreservationEvent::new(
            envelope,
            PreservationEventType::Migration,
            PreservationOutcome::Success,
            "moved",
            Vec::new(),
            "op-1",
        ))
        .unwrap();
        let candidates = tier.candidates(KIND).unwrap();
        let candidate = candidates.first().expect("one record was written");
        let written = std::fs::read_to_string(&candidate.absolute).unwrap();
        assert!(sound(written.clone().into_bytes(), &candidate.relative).is_some());
        let mut written = written.into_bytes();
        compact(&mut written);
        let written = String::from_utf8(written).unwrap();

        let found = serde_json::from_str::<Value>(&written).unwrap()["digest"]
            .as_str()
            .unwrap()
            .to_string();
        // what a full reader is asked about, with the digest and the name of `text`'s own bytes
        let vouched = |text: &str| {
            let bytes = text.replace(&found, &line_digest(text.as_bytes(), &found).unwrap());
            let head = serde_json::from_str::<Value>(&bytes).unwrap();
            let components = layout::components(KIND, &head).unwrap();
            let name = layout::name(
                &components,
                &crate::partition::digest_of_bytes(bytes.as_bytes()),
            );
            sound(
                bytes.into_bytes(),
                &name.relative_path(KIND.as_str(), "json"),
            )
            .is_some()
        };
        let with = |number: &str| {
            written.replacen(",\"kind\":", &format!(",\"extra\":{number},\"kind\":"), 1)
        };
        assert!(vouched(&with("4")), "{}", with("4"));
        for number in ["4.50", "4.0", "4e0", "-0", "12345678901234567890"] {
            assert!(!vouched(&with(number)), "{number}");
        }

        let id = "\"operation_id\":\"op-1\"";
        let rest = written[1..].replacen(&format!(",{id}"), "", 1);
        assert_eq!(rest.len(), written.len() - id.len() - 2, "{written}");
        let reordered = format!("{{{id},{rest}");
        assert!(!vouched(&reordered));
    }
}
