//! `approval-relay.json` (0.50, #167): where a relayed approval says what the human answered to.
//!
//! `canon briefs approve --relayed-via ask --relay-ref guillotine#169` records the reference here, in the change's directory
//! beside `brief.md`, as an entry `{digest, ref}` of the approved brief's digest. The `Approved:` line keeps the shape it has
//! always had, so a 0.49 reader still reads every approval; it only does not see the reference. The file is outside the brief's
//! digest. `canon status` reads the entry whose `digest` is the one on the approval line, so an entry of an older text of the brief
//! is ignored; a re-approval at a digest replaces or deletes that digest's entry, so no earlier approval's reference stays.
//!
//! The file's format is `crates/canon-model/schemas/approval-relay.schema.json` (0.57, #237), generated from
//! [`ApprovalRelayEntry`]. A file that is not JSON or breaks the schema is [`Unreadable`], never read as empty: `canon briefs
//! approve` refuses it (`APPROVAL_RELAY_CORRUPT`) rather than overwrite the entries it holds, and `canon status` warns
//! (`APPROVAL_RELAY_UNREADABLE`).

use std::path::{Path, PathBuf};

use canon_model::files::approval::ApprovalRelayEntry;

use crate::file_schema::{self, File};

/// The file's name, in the directory of the brief.
pub const FILE: &str = "approval-relay.json";

/// The file beside `brief`.
pub fn path(brief: &Path) -> PathBuf {
    brief.with_file_name(FILE)
}

/// The name the new content is written under before it replaces [`path`].
pub fn temp_path(brief: &Path) -> PathBuf {
    brief.with_file_name(format!("{FILE}.tmp"))
}

/// A present `approval-relay.json` that cannot be read as entries: what is wrong, naming the file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{} cannot be read as approval references: {detail}", path.display())]
pub struct Unreadable {
    pub path: PathBuf,
    pub detail: String,
}

/// The entries beside `brief`: none when the file is absent, [`Unreadable`] when it is present and cannot be read, is
/// not JSON or breaks `approval-relay.schema.json`.
pub fn read(brief: &Path) -> Result<Vec<ApprovalRelayEntry>, Unreadable> {
    let path = path(brief);
    let unreadable = |detail: String| Unreadable {
        path: path.clone(),
        detail,
    };
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(e.to_string())),
    };
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| unreadable(format!("not JSON: {e}")))?;
    let violations = file_schema::violations(File::ApprovalRelay, &value);
    if !violations.is_empty() {
        return Err(unreadable(format!(
            "it breaks {}: {}",
            File::ApprovalRelay.schema(),
            file_schema::describe(&violations)
        )));
    }
    serde_json::from_value(value).map_err(|e| unreadable(e.to_string()))
}

/// The reference recorded for the approval at `digest`.
pub fn reference_of(brief: &Path, digest: &str) -> Result<Option<String>, Unreadable> {
    Ok(read(brief)?
        .into_iter()
        .find(|entry| entry.digest == digest)
        .map(|entry| entry.reference))
}

/// `entries` with the entry of `digest` replaced by `reference`, or deleted when there is none.
pub fn replaced(
    mut entries: Vec<ApprovalRelayEntry>,
    digest: &str,
    reference: Option<&str>,
) -> Vec<ApprovalRelayEntry> {
    entries.retain(|entry| entry.digest != digest);
    if let Some(reference) = reference {
        entries.push(ApprovalRelayEntry {
            digest: digest.to_string(),
            reference: reference.to_string(),
        });
    }
    entries
}

/// The file's bytes for `entries`.
pub fn render(entries: &[ApprovalRelayEntry]) -> String {
    let mut text = serde_json::to_string_pretty(entries).expect("entries serialize");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_has_one_entry_and_a_missing_reference_deletes_it() {
        let entries = replaced(Vec::new(), "sha256:a", Some("one"));
        let entries = replaced(entries, "sha256:b", Some("two"));
        let entries = replaced(entries, "sha256:a", Some("three"));
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.digest == "sha256:a")
                .map(|entry| entry.reference.as_str())
                .collect::<Vec<_>>(),
            ["three"]
        );
        let entries = replaced(entries, "sha256:a", None);
        assert_eq!(
            entries,
            vec![ApprovalRelayEntry {
                digest: "sha256:b".into(),
                reference: "two".into()
            }]
        );
    }
}
