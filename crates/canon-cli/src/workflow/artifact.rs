//! Artifact-verified workflow evidence (`evidence.kind: artifact`, 0.59 F3).
//!
//! Used by both write time (`canon workflows done|verify --evidence`) and gate time (`canon gate check`)
//! so path validation, symlink boundary confinement, SHA-256 digesting, and JSON/YAML `requiredKeys`
//! validation share a single implementation.

use std::path::Path;

use canon_model::WorkflowEvent;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::cli_error::CliError;

/// Validated artifact at write time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedArtifact {
    /// `sha256:<64 lowercase hex>`.
    pub digest: String,
}

/// Gate-time artifact audit failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactGateError {
    /// File is missing, not a regular file, escapes the canonical repo root, or its SHA-256 changed.
    Stale(String),
    /// Event is missing required digest/path, digest is malformed, or the file fails JSON/YAML / `requiredKeys` parsing.
    Malformed(String),
}

/// Whether `value` reads as a clean repository-relative path: non-empty, not absolute (no leading `/`, `\` or drive
/// letter), no `..` component, and no NUL/newline.
pub fn fits_path(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed != value {
        return false;
    }
    let absolute = value.starts_with(['/', '\\']) || value.as_bytes().get(1) == Some(&b':');
    let escapes = value.split(['/', '\\']).any(|part| part == "..");
    let control = value.contains(['\0', '\n', '\r']);
    !absolute && !escapes && !control
}

/// Whether `digest` is `sha256:<64 lowercase hex>`.
pub fn is_valid_sha256_digest(digest: &str) -> bool {
    digest.len() == 71
        && digest.starts_with("sha256:")
        && digest[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A step's schema: the path naming it and the compiled validator (`Definitions::evidence_schema`).
pub type StepSchema<'a> = (&'a str, &'a jsonschema::Validator);

/// Validate a repo-relative artifact file at write time (`done --evidence` or `verify --evidence`).
pub fn verify_at_write(
    repo: &Path,
    step_id: &str,
    value: &str,
    required_keys: &[String],
    schema: Option<StepSchema<'_>>,
) -> Result<VerifiedArtifact, CliError> {
    if !fits_path(value) {
        return Err(super::define::refusal(
            "WORKFLOW_EVIDENCE_INVALID",
            "WORKFLOW_EVIDENCE_PATTERN",
            format!(
                "--evidence `{value}` does not fit evidence kind `artifact` of step `{step_id}`: it must be a relative path without `..`"
            ),
        )
        .field("/evidence")
        .hint(atip::Hint::text(
            "pass --evidence as a repository-relative path without `..`",
        )));
    }
    let bytes = read_kept_file(repo, value, crate::served::may_cite).map_err(|msg| {
        super::define::refusal(
            "WORKFLOW_EVIDENCE_INVALID",
            "WORKFLOW_EVIDENCE_MISSING",
            format!(
                "--evidence `{value}` for step `{step_id}` could not be read inside the repository: {msg}"
            ),
        )
        .field("/evidence")
        .hint(atip::Hint::text(crate::served::or(
            "commit or create the artifact file inside the repository and pass its repository-relative path",
            "name a file of the commit, or keep the artifact beside the change with `canon files put` and pass its path, `.canon/changes/<change>/<name>`",
        )))
    })?;
    check_content(value, &bytes, required_keys, schema).map_err(|msg| {
        let mut wanted = Vec::new();
        if !required_keys.is_empty() {
            wanted.push(format!(
                "non-empty values for: {}",
                required_keys.join(", ")
            ));
        }
        if let Some((name, _)) = schema {
            wanted.push(format!("a document the schema `{name}` accepts"));
        }
        super::define::refusal(
            "WORKFLOW_EVIDENCE_INVALID",
            "WORKFLOW_EVIDENCE_SCHEMA",
            format!("--evidence `{value}` for step `{step_id}` failed artifact validation: {msg}"),
        )
        .field("/evidence")
        .hint(atip::Hint::text(format!(
            "ensure `{value}` is valid JSON/YAML with {}",
            wanted.join(" and ")
        )))
    })?;
    let digest = format!("sha256:{:x}", Sha256::digest(&bytes));
    Ok(VerifiedArtifact { digest })
}

/// Re-verify a committed `artifact` workflow event at gate time.
pub fn verify_at_gate(
    repo: &Path,
    path: Option<&str>,
    expected_digest: Option<&str>,
    required_keys: &[String],
    schema: Option<StepSchema<'_>>,
) -> Result<(), ArtifactGateError> {
    let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) else {
        return Err(ArtifactGateError::Malformed(
            "missing `evidence` path on artifact workflow_event".to_string(),
        ));
    };
    if !fits_path(path) {
        return Err(ArtifactGateError::Malformed(format!(
            "artifact path `{path}` is not a clean repository-relative path"
        )));
    }
    let Some(expected) = expected_digest.map(str::trim).filter(|d| !d.is_empty()) else {
        return Err(ArtifactGateError::Malformed(format!(
            "artifact `{path}` has no `evidence_digest` recorded on its workflow_event"
        )));
    };
    if !is_valid_sha256_digest(expected) {
        return Err(ArtifactGateError::Malformed(format!(
            "artifact `{path}` has malformed `evidence_digest` `{expected}` (expected `sha256:<64 lowercase hex>`)"
        )));
    }
    let bytes = read_confined_file(repo, path).map_err(|msg| {
        ArtifactGateError::Stale(format!(
            "artifact `{path}` is missing or escapes the repository: {msg}"
        ))
    })?;
    let actual = format!("sha256:{:x}", Sha256::digest(&bytes));
    // A mismatch is malformed evidence whether or not the bytes changed; a changed file that still matches is stale.
    if let Err(msg) = check_content(path, &bytes, required_keys, schema) {
        let check = if schema.is_some() {
            "schema"
        } else {
            "requiredKeys"
        };
        return Err(ArtifactGateError::Malformed(format!(
            "artifact `{path}` failed {check} check: {msg}"
        )));
    }
    if actual != expected {
        return Err(ArtifactGateError::Stale(format!(
            "artifact `{path}` changed after recording: recorded {expected}, current {actual}"
        )));
    }
    Ok(())
}

/// Whether the artifact `event` recorded is still the file it digested and holds `equals` under `key`.
pub fn holds(repo: &Path, event: &WorkflowEvent, key: &str, equals: &str) -> bool {
    let (Some(path), Some(digest)) = (&event.evidence, &event.evidence_digest) else {
        return false;
    };
    let Ok(bytes) = read_confined_file(repo, path) else {
        return false;
    };
    if format!("sha256:{:x}", Sha256::digest(&bytes)) != *digest {
        return false;
    }
    let Ok(doc) = parse_structured(path, &bytes) else {
        return false;
    };
    match lookup_key(&doc, key) {
        Some(Value::String(value)) => value == equals,
        Some(Value::Bool(value)) => equals == if *value { "true" } else { "false" },
        Some(Value::Number(value)) => value.to_string() == equals,
        _ => false,
    }
}

/// Resolve `rel` under `repo`, canonicalize both, verify containment inside the canonical repository root,
/// verify the target is a regular file, and read its bytes. On a server the product's file is the named commit's
/// ([`crate::git_rev::committed_file`]).
pub fn read_confined_file(repo: &Path, rel: &str) -> Result<Vec<u8>, String> {
    read_kept_file(repo, rel, crate::served::may_read)
}

/// [`read_confined_file`] of a file that is the product's, or that `may` takes: both paths it is given are canonical.
fn read_kept_file(
    repo: &Path,
    rel: &str,
    may: fn(&Path, &Path) -> bool,
) -> Result<Vec<u8>, String> {
    if let Some(bytes) = crate::git_rev::committed_file(repo, rel)
        .map_err(|e| format!("cannot read `{rel}`: {e}"))?
    {
        return Ok(bytes);
    }
    let canonical_repo = std::fs::canonicalize(repo)
        .map_err(|e| format!("cannot canonicalize repository root: {e}"))?;
    let candidate = repo.join(rel);
    let canonical_target = std::fs::canonicalize(&candidate)
        .map_err(|e| format!("file does not exist or cannot be resolved: {e}"))?;
    if !canonical_target.starts_with(&canonical_repo) {
        return Err("resolved path escapes the repository root".to_string());
    }
    if !may(&canonical_repo, &canonical_target) {
        return Err("it is no file of the code and none kept beside a change".to_string());
    }
    let meta =
        std::fs::metadata(&canonical_target).map_err(|e| format!("cannot stat `{rel}`: {e}"))?;
    if !meta.is_file() {
        return Err("path is not a regular file".to_string());
    }
    std::fs::read(&canonical_target).map_err(|e| format!("cannot read `{rel}`: {e}"))
}

/// Parse `bytes` as JSON or YAML and hold the document to `required_keys` and `schema`; nothing is parsed when the step
/// asks for neither.
fn check_content(
    path: &str,
    bytes: &[u8],
    required_keys: &[String],
    schema: Option<StepSchema<'_>>,
) -> Result<(), String> {
    if required_keys.is_empty() && schema.is_none() {
        return Ok(());
    }
    let doc = parse_structured(path, bytes)?;
    check_required_keys(&doc, required_keys)?;
    if let Some((name, validator)) = schema {
        if let Some(found) = super::evidence_schema::mismatch(validator, &doc) {
            return Err(format!("it does not match the schema `{name}`: {found}"));
        }
    }
    Ok(())
}

/// Every key path in `required_keys` resolves to a non-empty value.
fn check_required_keys(doc: &Value, required_keys: &[String]) -> Result<(), String> {
    for key in required_keys {
        let resolved = lookup_key(doc, key);
        match resolved {
            None => {
                return Err(format!("missing required key `{key}`"));
            }
            Some(val) if is_empty_value(val) => {
                return Err(format!("required key `{key}` is empty or null"));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn parse_structured(path: &str, bytes: &[u8]) -> Result<Value, String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".json") {
        serde_json::from_slice::<Value>(bytes).map_err(|e| format!("invalid JSON: {e}"))
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        serde_yaml::from_slice::<Value>(bytes).map_err(|e| format!("invalid YAML: {e}"))
    } else {
        serde_json::from_slice::<Value>(bytes)
            .or_else(|_| serde_yaml::from_slice::<Value>(bytes))
            .map_err(|e| format!("could not be parsed as JSON or YAML: {e}"))
    }
}

fn lookup_key<'a>(doc: &'a Value, key: &str) -> Option<&'a Value> {
    if key.starts_with('/') {
        return doc.pointer(key);
    }
    let mut current = doc;
    for segment in key.split('.') {
        current = current.as_object()?.get(segment)?;
    }
    Some(current)
}

fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}
