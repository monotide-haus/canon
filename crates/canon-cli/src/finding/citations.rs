//! What a finding cites: the quoted lines of `--file-ref` and the record value `--pointer` names.

use crate::cli_error::CliError;
use crate::gate::evidence_staging_dir;
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;

/// A finding's [`canon_model::RecordPointer`] resolved by `digest` across the ledger and archive (0.58a F5).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRecordPointer {
    /// Current repo-relative path where the target record lives (ledger or archive).
    pub path: String,
    /// `true` when the target record was resolved from `.canon/archive/`.
    pub archived: bool,
    /// Stringified JSON value at `pointer` inside the resolved target record.
    pub value: String,
}

/// Parse a ranged `--file-ref` suffix (`path:L` or `path:start-end`) vs a plain path (0.58a F3).
fn split_ranged_file_ref(raw: &str) -> Option<(&str, usize, usize)> {
    let (path, tail) = raw.rsplit_once(':')?;
    if path.is_empty() || tail.is_empty() {
        return None;
    }
    if let Some((start_s, end_s)) = tail.split_once('-') {
        if !start_s.bytes().all(|b| b.is_ascii_digit())
            || !end_s.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let start: usize = start_s.parse().ok()?;
        let end: usize = end_s.parse().ok()?;
        Some((path, start, end))
    } else {
        if !tail.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let line: usize = tail.parse().ok()?;
        Some((path, line, line))
    }
}

/// Resolve a ranged `--file-ref` (`path:L` or `path:start-end`) against the reviewed revision (0.58a F3).
/// Plain paths without a numeric range return `Ok(None)`.
pub(crate) fn resolve_file_quote(
    repo: &Path,
    raw: &str,
    rev_arg: &str,
    reviewed_sha: &canon_model::Sha,
) -> Result<Option<canon_model::TextQuote>, CliError> {
    let Some((rel_path, start, end)) = split_ranged_file_ref(raw) else {
        return Ok(None);
    };
    let unreadable = |detail: String| {
        crate::cli_error::refused("INPUT_INVALID", detail)
            .reason("FILE_REF_UNREADABLE")
            .field("/fileRef")
            .hint(atip::Hint::text(
                "pass a valid 1-based line range for a file present at --rev, pass `--rev <old-rev>` for a deleted file, or cite the plain path without line numbers",
            ))
    };
    if start == 0 || end < start {
        return Err(unreadable(format!(
            "--file-ref `{raw}` has invalid line range {start}-{end}"
        )));
    }
    let committed = if rev_arg == crate::git_rev::DEFAULT_REV {
        crate::git_rev::committed_file(repo, rel_path)
            .map_err(|e| unreadable(format!("--file-ref `{raw}` cannot be read: {e}")))?
    } else {
        None
    };
    let content = if let Some(bytes) = committed {
        String::from_utf8(bytes).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` is not valid UTF-8 at revision `{}`: {e}",
                reviewed_sha.as_str()
            ))
        })?
    } else if rev_arg == crate::git_rev::DEFAULT_REV {
        // the commit has no such file: what is left on a server is a record
        if crate::served::served() && canon_model::paths::leads_out(repo, rel_path) {
            return Err(unreadable(format!(
                "--file-ref `{raw}` is not a place inside the repository"
            )));
        }
        let path = repo.join(rel_path);
        std::fs::read_to_string(&path).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` cannot be read at HEAD/working tree (`{}`): {e}",
                path.display()
            ))
        })?
    } else {
        let spec = format!("{}:{rel_path}", reviewed_sha.as_str());
        let out = canon_store::git::GitCall::new(repo)
            .args(["show", &spec])
            .run()
            .map_err(|e| {
                unreadable(format!(
                    "--file-ref `{raw}` could not be read from git at `{}`: {e}",
                    reviewed_sha.as_str()
                ))
            })?;
        String::from_utf8(out.stdout).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` is not valid UTF-8 at revision `{}`: {e}",
                reviewed_sha.as_str()
            ))
        })?
    };
    // Collect byte spans of each line (1-based).
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut offset = 0usize;
    for piece in content.split_inclusive('\n') {
        let trimmed_len = piece
            .strip_suffix("\r\n")
            .or_else(|| piece.strip_suffix('\n'))
            .map_or(piece.len(), str::len);
        spans.push((offset, offset + trimmed_len));
        offset += piece.len();
    }
    if content.is_empty() || end > spans.len() {
        return Err(unreadable(format!(
            "--file-ref `{raw}` line range {start}-{end} is out of bounds (file has {} line(s))",
            spans.len()
        )));
    }
    let byte_start = spans[start - 1].0;
    let byte_end = spans[end - 1].1;
    let exact = content[byte_start..byte_end].to_string();
    let prefix_text: String = content[..byte_start]
        .chars()
        .rev()
        .take(32)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let suffix_text: String = content[byte_end..].chars().take(32).collect();
    Ok(Some(canon_model::TextQuote {
        exact,
        prefix: (!prefix_text.is_empty()).then_some(prefix_text),
        suffix: (!suffix_text.is_empty()).then_some(suffix_text),
    }))
}

/// Resolve `--pointer <record-path>#<json-pointer>` against committed ledger/archive records (0.58a F5).
pub(crate) fn resolve_record_pointer(
    repo: &Path,
    ledger_root: &Path,
    raw: &str,
) -> Result<canon_model::RecordPointer, CliError> {
    let unresolved = |detail: String| {
        crate::cli_error::refused("INPUT_INVALID", detail)
            .reason("POINTER_UNRESOLVED")
            .field("/pointer")
            .hint(atip::Hint::text(
                "pass `--pointer <committed-record-path>#<rfc-6901-json-pointer>` targeting an existing member of a newest-generation committed record",
            ))
    };
    let Some((record_path, json_pointer)) = raw.split_once('#') else {
        return Err(unresolved(format!(
            "--pointer `{raw}` must be `<record-path>#<json-pointer>`"
        )));
    };
    if record_path.is_empty() || (!json_pointer.is_empty() && !json_pointer.starts_with('/')) {
        return Err(unresolved(format!(
            "--pointer `{raw}` carries an invalid path or RFC 6901 JSON Pointer"
        )));
    }
    // Locate the committed record file (never absolute, never `..`, never `_staging`,
    // and strictly inside a committed `kind=*` directory under ledger or archive).
    let raw_rel = Path::new(record_path);
    if raw_rel.is_absolute()
        || raw_rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` must be a relative path inside the committed ledger or archive"
        )));
    }
    // one record of an evidence file is named by its line, as the messages about it do: `<file>:<line>`
    let (file_path, line) = match record_path.rsplit_once(':') {
        Some((file, number)) if file.ends_with(EVIDENCE_FILE) => {
            (file, number.parse::<usize>().ok())
        }
        _ => (record_path, None),
    };
    let raw_rel = Path::new(file_path);
    let candidate_paths = [repo.join(raw_rel), ledger_root.join(raw_rel)];
    let resolved_path = candidate_paths
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| unresolved(format!("--pointer target `{record_path}` does not exist")))?;
    let canonical_target = std::fs::canonicalize(&resolved_path).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` cannot be resolved: {e}"
        ))
    })?;
    let staging_dir = evidence_staging_dir(ledger_root);
    if std::fs::canonicalize(&staging_dir)
        .is_ok_and(|canon_staging| canonical_target.starts_with(&canon_staging))
        || resolved_path.starts_with(&staging_dir)
    {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` is staged, not committed"
        )));
    }
    let is_committed_kind_file = |root: &Path| -> bool {
        let Ok(canon_root) = std::fs::canonicalize(root) else {
            return false;
        };
        let Ok(rel) = canonical_target.strip_prefix(&canon_root) else {
            return false;
        };
        rel.components()
            .next()
            .is_some_and(|dir| dir.as_os_str().to_string_lossy().starts_with("kind="))
            && rel.components().count() > 1
            && (rel.extension().is_some_and(|e| e == "json") || is_evidence_file(rel))
    };
    let in_ledger = is_committed_kind_file(ledger_root);
    let in_archive = canon_store::archive::archive_root_of(ledger_root)
        .as_deref()
        .is_some_and(is_committed_kind_file);
    if !in_ledger && !in_archive {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` is not a committed ledger or archive record"
        )));
    }
    let bytes = std::fs::read(&canonical_target).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` cannot be read: {e}"
        ))
    })?;
    let text = if is_evidence_file(&canonical_target) {
        let mut lines = bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty());
        let found = match line {
            Some(number) => number.checked_sub(1).and_then(|before| lines.nth(before)),
            None => lines.next().filter(|_| lines.next().is_none()),
        };
        found.ok_or_else(|| {
            unresolved(format!(
                "--pointer target `{record_path}` is a file of several evidence records; name one as `{file_path}:<line>`"
            ))
        })?
    } else {
        &*bytes
    };
    let doc: serde_json::Value = serde_json::from_slice(text).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` is not valid JSON: {e}"
        ))
    })?;
    let Some(digest) = doc
        .get("digest")
        .and_then(serde_json::Value::as_str)
        .filter(|d| canon_model::jcs::is_valid_jcs_digest(d))
    else {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!(
                "--pointer target `{record_path}` is an older-generation record with no JCS `digest`"
            ),
        )
        .reason("POINTER_TARGET_LEGACY")
        .field("/pointer")
        .hint(atip::Hint::text(
            "point `--pointer` at a newest-generation committed record that carries a `digest`",
        )));
    };
    if doc.pointer(json_pointer).is_none() {
        return Err(unresolved(format!(
            "--pointer `{json_pointer}` does not resolve in `{record_path}`"
        )));
    }
    Ok(canon_model::RecordPointer {
        digest: digest.to_string(),
        pointer: json_pointer.to_string(),
        path: record_path.to_string(),
    })
}

/// Resolve a stored [`canon_model::RecordPointer`] by its target JCS `digest` across both the
/// committed ledger and `.canon/archive/`, so archiving the target record does not break the
/// pointer (0.58a F5).
pub(crate) fn resolve_pointer_by_digest(
    repo: &Path,
    ledger_root: &Path,
    ptr: &canon_model::RecordPointer,
) -> Option<ResolvedRecordPointer> {
    let archive_root = canon_store::archive::archive_root_of(ledger_root);
    let mut roots: Vec<(&Path, bool)> = vec![(ledger_root, false)];
    if let Some(arch) = archive_root.as_deref() {
        roots.push((arch, true));
    }
    let digest = canon_store::evidence_files::FieldText::new("digest");
    let holds = |text: &[u8]| {
        serde_json::from_slice::<serde_json::Value>(text)
            .ok()
            .filter(|doc| {
                doc.get("digest").and_then(serde_json::Value::as_str) == Some(ptr.digest.as_str())
            })
    };
    for (root, archived) in roots {
        let mut files = Vec::new();
        committed_files(root, &mut files);
        for path in files {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let (doc, line) = if is_evidence_file(&path) {
                let found = bytes
                    .split(|byte| *byte == b'\n')
                    .enumerate()
                    .filter(|(_, line)| digest.values(line).any(|found| found == ptr.digest))
                    .find_map(|(before, line)| Some((holds(line)?, before + 1)));
                match found {
                    Some((doc, number)) => (doc, Some(number)),
                    None => continue,
                }
            } else {
                match holds(&bytes) {
                    Some(doc) => (doc, None),
                    None => continue,
                }
            };
            let value = match doc.pointer(&ptr.pointer)? {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let mut rel = path
                .strip_prefix(repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(number) = line {
                rel.push_str(&format!(":{number}"));
            }
            return Some(ResolvedRecordPointer {
                path: rel,
                archived,
                value,
            });
        }
    }
    None
}

const EVIDENCE_FILE: &str = ".jsonl";

fn is_evidence_file(path: &Path) -> bool {
    path.to_string_lossy().ends_with(EVIDENCE_FILE)
}

/// The record files below the `kind=` directories of `root`.
fn committed_files(root: &Path, out: &mut Vec<std::path::PathBuf>) {
    let kinds = std::fs::read_dir(root).into_iter().flatten().flatten();
    let mut folders: Vec<_> = kinds
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("kind="))
        .map(|entry| entry.path())
        .collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(_)
                    if path.extension().is_some_and(|e| e == "json") || is_evidence_file(&path) =>
                {
                    out.push(path);
                }
                _ => {}
            }
        }
    }
}
