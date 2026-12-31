//! Deterministic digests, ids and JSON bytes of the migration.

use canon_model::jcs::canonicalize_value;
use canon_model::jcs::record_jcs_digest;
use canon_store::tier::StoredRow;
use serde_json::Value;
use sha2::Digest as _;
use sha2::Sha256;
use std::fs;
use std::path::Path;

use super::journal::SqliteRowFingerprint;
use crate::cli_error::CliError;
use crate::cli_error::refused;

// ============================================================================
// Low-Level Deterministic & FS/Git Utilities
// ============================================================================

pub(crate) fn verify_jcs_digest(val: &Value) -> Result<(), String> {
    let recorded = val
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing `digest` field".to_string())?;
    let expected = record_jcs_digest(val).map_err(|e| format!("cannot canonicalize JSON: {e}"))?;
    if recorded != expected {
        return Err(format!(
            "digest mismatch: recorded `{recorded}`, expected `{expected}`"
        ));
    }
    Ok(())
}

pub(crate) fn seal_value_digest(val: &mut Value) -> Result<String, CliError> {
    if let Some(obj) = val.as_object_mut() {
        obj.remove("digest");
    }
    let digest = record_jcs_digest(val).map_err(|e| {
        refused(
            "MIGRATION_INVALID",
            format!("cannot compute JCS digest: {e}"),
        )
    })?;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("digest".to_string(), Value::String(digest.clone()));
    }
    Ok(digest)
}

pub(crate) fn pretty_json_bytes(val: &Value) -> Result<Vec<u8>, CliError> {
    let mut s = serde_json::to_string_pretty(val).map_err(|e| {
        refused(
            "MIGRATION_INVALID",
            format!("cannot format JSON record: {e}"),
        )
    })?;
    s.push('\n');
    Ok(s.into_bytes())
}

pub(crate) fn sha256_prefixed(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("sha256:{}", canon_model::hex_lower(h.finalize()))
}

pub(crate) fn sha256_value(val: &Value) -> String {
    let bytes = canonicalize_value(val).unwrap_or_default();
    sha256_prefixed(bytes.as_bytes())
}

pub(crate) fn sha256_file(path: &Path) -> Result<Option<String>, CliError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(sha256_prefixed(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(refused(
            "PLAN_STALE",
            format!("cannot read `{}`: {e}", path.display()),
        )
        .reason("JOURNAL_MISMATCH")),
    }
}

pub(crate) fn fingerprint_sqlite_rows(rows: &[StoredRow]) -> Vec<SqliteRowFingerprint> {
    rows.iter()
        .map(|r| SqliteRowFingerprint {
            kind: r.kind.clone(),
            id: r.id.clone(),
            digest: r.digest.clone(),
            body_sha256: sha256_value(&r.body),
        })
        .collect()
}

pub(crate) fn extract_filename_digest8(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let suffix = stem.rsplit('_').next()?;
    (suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_hexdigit())).then(|| suffix.to_string())
}

/// Derive a deterministic 26-char Crockford Base32 ULID-shaped ID from a seed string.
pub(crate) fn deterministic_ulid_from_seed(seed: &str) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut h = Sha256::new();
    h.update(seed.as_bytes());
    let digest = h.finalize();
    let mut out = String::with_capacity(26);
    for i in 0..26 {
        let idx = usize::from(digest[i % 32] & 0x1F);
        out.push(char::from(ALPHABET[idx]));
    }
    out
}
