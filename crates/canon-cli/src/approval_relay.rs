//! `approval-relay.json` (0.50, #167): where a relayed approval says what the human answered to.
//!
//! `canon briefs approve --relayed-via ask --relay-ref ticket#169` records the reference here, in the change's directory
//! beside `brief.md`, as an entry `{digest, ref}` of the approved brief's digest. The `Approved:` line keeps the shape it has
//! always had, so a 0.49 reader still reads every approval; it only does not see the reference. The file is outside the brief's
//! digest. `canon status` reads the entry whose `digest` is the one on the approval line, so an entry of an older text of the brief
//! is ignored; a re-approval at a digest replaces or deletes that digest's entry, so no earlier approval's reference stays.
//!
//! The file's format is `crates/canon-model/schemas/approval-relay.schema.json` (0.57, #237), generated from
//! [`ApprovalRelayEntry`]. A file that is not JSON or breaks the schema is [`Unreadable`], never read as empty: `canon briefs
//! approve` refuses it (`RECORD_CORRUPT`) rather than overwrite the entries it holds, and `canon status` warns
//! (`APPROVAL_RELAY_UNREADABLE`).

use std::path::{Path, PathBuf};
use canon_model::files::approval::{
    ApprovalRelayEntry, ApprovalRelayEntryV1, ApprovalRelayEntryV2,
};
use canon_model::QuotedFrom;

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
    let entries: Vec<ApprovalRelayEntry> =
        serde_json::from_value(value).map_err(|e| unreadable(e.to_string()))?;
    // 0.58a F2: validate format-2 entries carry format==2 and well-formed quoted_from.
    for entry in &entries {
        if let ApprovalRelayEntry::V2(v2) = entry {
            if v2.format != 2 {
                return Err(unreadable(format!(
                    "unsupported approval-relay entry format `{}` (expected 2)",
                    v2.format
                )));
            }
            if v2.on_behalf_of.trim().is_empty() || !v2.quoted_from.is_well_formed() {
                return Err(unreadable(
                    "QUOTE_MISSING: format-2 entry carries invalid `on_behalf_of` or `quoted_from`"
                        .to_string(),
                ));
            }
        }
    }
    Ok(entries)
}

/// Find a format-2 entry matching `(digest, approved_at)`, else fall back to a legacy
/// format-1 entry matching `digest`.
pub fn entry_of(
    brief: &Path,
    digest: &str,
    approved_at: Option<&str>,
) -> Result<Option<ApprovalRelayEntry>, Unreadable> {
    let entries = read(brief)?;
    if let Some(at) = approved_at {
        if let Some(found) = entries.iter().find(|e| match e {
            ApprovalRelayEntry::V2(v2) => v2.digest == digest && v2.approved_at == at,
            ApprovalRelayEntry::V1(_) => false,
        }) {
            return Ok(Some(found.clone()));
        }
    }
    Ok(entries
        .into_iter()
        .find(|e| matches!(e, ApprovalRelayEntry::V1(v1) if v1.digest == digest)))
}

/// The reference recorded for the approval at `digest` (and optional `approved_at`).
pub fn reference_of(brief: &Path, digest: &str) -> Result<Option<String>, Unreadable> {
    Ok(read(brief)?
        .into_iter()
        .rev()
        .find(|entry| entry.digest() == digest)
        .map(|entry| entry.reference().to_string()))
}

/// Find a format-2 entry matching `(digest, approved_at)`.
pub fn find_v2<'a>(
    entries: &'a [ApprovalRelayEntry],
    digest: &str,
    approved_at: &str,
) -> Option<&'a ApprovalRelayEntryV2> {
    entries.iter().find_map(|e| match e {
        ApprovalRelayEntry::V2(v2) if v2.digest == digest && v2.approved_at == approved_at => {
            Some(v2)
        }
        _ => None,
    })
}

/// Append a 0.58a format-2 entry keyed by `(digest, approved_at)` without clobbering
/// earlier approvals of the same digest (two approvals of one brief text keep two entries).
pub fn appended_v2(
    mut entries: Vec<ApprovalRelayEntry>,
    digest: &str,
    approved_at: &str,
    on_behalf_of: &str,
    quoted_from: QuotedFrom,
) -> Vec<ApprovalRelayEntry> {
    let exists = entries.iter().any(|e| {
        matches!(
            e,
            ApprovalRelayEntry::V2(v2)
                if v2.digest == digest && v2.approved_at == approved_at
        )
    });
    if !exists {
        entries.push(ApprovalRelayEntry::V2(ApprovalRelayEntryV2 {
            format: 2,
            digest: digest.to_string(),
            approved_at: approved_at.to_string(),
            on_behalf_of: on_behalf_of.to_string(),
            quoted_from,
        }));
    }
    entries
}

/// Legacy replacement helper (retained for tests / V1 compatibility).
pub fn replaced(
    mut entries: Vec<ApprovalRelayEntry>,
    digest: &str,
    reference: Option<&str>,
) -> Vec<ApprovalRelayEntry> {
    entries.retain(|entry| entry.digest() != digest);
    if let Some(reference) = reference {
        entries.push(ApprovalRelayEntry::V1(ApprovalRelayEntryV1 {
            digest: digest.to_string(),
            reference: reference.to_string(),
        }));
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
    fn v2_entries_keep_two_approvals_of_one_digest() {
        let qf = QuotedFrom {
            source: "issue:123".into(),
            via: "ask".into(),
            exact: "approved".into(),
            prefix: None,
            suffix: None,
        };
        let entries = appended_v2(
            Vec::new(),
            "sha256:a",
            "2026-12-17T01:00:00Z",
            "alice",
            qf.clone(),
        );
        let entries = appended_v2(entries, "sha256:a", "2026-12-17T02:00:00Z", "alice", qf);
        assert_eq!(entries.len(), 2);
    }
}
