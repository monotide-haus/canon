//! `canon artifacts verify` (0.23 D3; 0.28 D1, D6): the bytes behind evidence digests, in
//! `.canon/artifacts/sha256`.
//!
//! # `verify`
//! Reads the gate's own set of bound files (the latest evidence's and the current
//! reviews', [`canon_gate::artifact_store::bound_files`]) and checks each against
//! the blob named by its digest. Exit `0` when every file is stored (or still proven
//! by the working tree, as the gate does), `1` when a file is missing, altered or only
//! an LFS pointer (`lfs_pointer`: `git lfs pull` fetches the bytes), `2` when the
//! store cannot be used.
//!
//! It also counts the stale staging temp files of the store (0.39, [`crate::stale_temps`]) and says to run `canon artifacts prune` for
//! them; it never deletes one, and they never change the exit: they are no bound file's problem. A store directory it cannot read leaves
//! the count unknown, which it says (never as zero).

use std::path::{Path, PathBuf};

use canon_gate::artifact_store::{
    ArtifactStoreError, FileStatus, Observed, bound_files, check_bound_files, is_sha256_hex,
    store_dir,
};
use canon_gate::{GateContext, GateCtx};
use canon_policy::SchemaRegistry;
use canon_store::storage::StorageConfig;
use chrono::Utc;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::stores::StoreCliError;

/// The `storage:` setting of the repo's `canon.yaml`, which also refuses a file `canon migrate` has not rewritten. A repo with
/// no `canon.yaml` has the defaults.
pub(crate) fn storage_of(repo: &Path) -> Result<StorageConfig, CliError> {
    match crate::stores::read_storage(&repo.join("canon.yaml")) {
        Ok(storage) => Ok(storage),
        Err(StoreCliError::ReadCanonYaml { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(StorageConfig::default())
        }
        Err(e) => Err(crate::read_cause::store_cli_error(&e)),
    }
}

/// A refusal for a store that cannot be used; the caller emits it under its own command.
pub(crate) fn store_error(e: &ArtifactStoreError) -> CliError {
    store_refusal(e, e.to_string())
}

/// The refusal for `e` with `message`: the code and reason [`store_code`] gives it and its own hint.
pub(crate) fn store_refusal(e: &ArtifactStoreError, message: impl Into<String>) -> CliError {
    let (code, reason) = store_code(e);
    let error = crate::cli_error::refused(code, message).hint(atip::Hint::text(e.hint()));
    match reason {
        Some(reason) => error.reason(reason),
        None => error,
    }
}

/// The code (and reason) of an artifact store that cannot be used before anything is written, by what is wrong:
/// - `storage.attachments: lfs` while git cannot turn the bytes into LFS objects (git-lfs missing, its filter not set up) is
///   `ARTIFACTS_STORE_REQUIRED`: waiting does not install it;
/// - a store directory that this user may not read or enter is `ARTIFACTS_STORE_DENIED`; one that is no real directory (a symlink, a
///   regular file, a path that is no directory) is `ARTIFACTS_STORE_INVALID`; nothing else an operating system says becomes
///   `UNAVAILABLE`;
/// - a digest that is not 64 lowercase hex characters is `ARTIFACTS_DIGEST_INVALID`;
/// - a store lock another process holds, an operating-system error a repeat can pass (`EIO`, an interrupted or timed-out call) is
///   `ARTIFACTS_STORE_UNAVAILABLE`, the one retryable code of these.
///
/// A file that changed since it was bound is the caller's own code (`EVIDENCE_BINDING_STALE`, `REVIEW_ARTIFACT_STALE`).
pub(crate) fn store_code(e: &ArtifactStoreError) -> (&'static str, Option<&'static str>) {
    use crate::read_cause::{Cause, of_io};
    match e {
        ArtifactStoreError::Changed { .. } => ("EVIDENCE_BINDING_STALE", None),
        ArtifactStoreError::LfsUnavailable(_) => ("ARTIFACTS_STORE_REQUIRED", None),
        ArtifactStoreError::UnsafeStoreDir => ("ARTIFACTS_STORE_INVALID", None),
        ArtifactStoreError::InvalidDigest(_) => ("ARTIFACTS_DIGEST_INVALID", None),
        ArtifactStoreError::Locked(_) => ("ARTIFACTS_STORE_UNAVAILABLE", None),
        ArtifactStoreError::Io(io) => match of_io(io) {
            Cause::Denied => ("ARTIFACTS_STORE_DENIED", None),
            Cause::Unavailable => ("ARTIFACTS_STORE_UNAVAILABLE", None),
            Cause::NotFound | Cause::WrongPath | Cause::Other => ("ARTIFACTS_STORE_INVALID", None),
        },
    }
}

/// Whether `e` is what the artifact store reports before it has written
/// anything: git-lfs that is missing for `attachments: lfs`, a store directory
/// that is not a real directory, a lock another process holds, a digest that is
/// not one. That is a precondition (exit 2); a file-system failure while blobs
/// are being written is a failure during the work (exit 1).
pub(crate) fn before_first_write(e: &ArtifactStoreError) -> bool {
    matches!(
        e,
        ArtifactStoreError::LfsUnavailable(_)
            | ArtifactStoreError::UnsafeStoreDir
            | ArtifactStoreError::Locked(_)
            | ArtifactStoreError::InvalidDigest(_)
            | ArtifactStoreError::Changed { .. }
    )
}

/// The code `evidence add` reports when binding or storing a bound file fails:
/// `EVIDENCE_BINDING_STALE` for a file that changed since it was bound, the code of [`store_code`] (exit 2) when the store could
/// not be used before anything was written, `ARTIFACTS_STORE_FAILED` (exit 1) when a write to it failed and nothing was kept; the reason is the one
/// [`store_code`] gives.
pub(crate) fn evidence_store_code(e: &ArtifactStoreError) -> (&'static str, Option<&'static str>) {
    match e {
        ArtifactStoreError::Changed { .. } => ("EVIDENCE_BINDING_STALE", None),
        _ if before_first_write(e) => store_code(e),
        _ => ("ARTIFACTS_STORE_FAILED", None),
    }
}

/// What a store of bound files writes first: the repo's artifact-store lock and the blob directory.
pub(crate) fn store_targets(repo: &Path) -> Vec<PathBuf> {
    vec![
        repo.join(canon_model::paths::ARTIFACT_STORE_LOCK_FILE),
        store_dir(repo),
    ]
}

/// `canon artifacts verify`.
pub fn run_verify(repo: &Path, json: bool) -> u8 {
    const CMD: &str = "canon artifacts verify";
    let repo = resolve_repo_root(repo);
    if let Err(e) = storage_of(&repo) {
        return e.emit(CMD, json);
    }
    let gate_context = match GateContext::load(
        GateCtx::from_repo(&repo),
        &SchemaRegistry::load(),
        Utc::now(),
    ) {
        Ok(context) => context,
        Err(e) => return crate::read_cause::repo_error(e.to_string()).emit(CMD, json),
    };
    if bound_files(&gate_context).is_empty() {
        crate::say!(json, "{CMD}: no bound files to check");
    }
    let checks = check_bound_files(&gate_context);
    let stored = checks
        .iter()
        .filter(|c| c.status == FileStatus::Stored)
        .count();
    let tree_only = checks
        .iter()
        .filter(|c| c.status == FileStatus::WorkingTreeOnly)
        .count();
    let problems: Vec<&canon_gate::artifact_store::FileCheck> = checks
        .iter()
        .filter(|c| c.status == FileStatus::Failed)
        .collect();
    crate::say!(
        json,
        "{CMD}: {} bound file(s) checked against {}/ — stored {stored}, verified by the working tree only {tree_only}, problems {}",
        checks.len(),
        canon_model::paths::ARTIFACTS_SHA256_DIR,
        problems.len()
    );
    let problem_lines: Vec<String> = problems
        .iter()
        .map(|c| {
            let kind = match &c.blob {
                Observed::Missing => "missing from the store".to_string(),
                Observed::LfsPointer => "is a Git LFS pointer, not the bytes".to_string(),
                Observed::Sha256(sha) => format!("does not match its name: {sha}"),
            };
            format!(
                "{} `{}` (sha256 {}): {kind}",
                c.file.subject, c.file.path, c.file.sha256
            )
        })
        .collect();
    for line in &problem_lines {
        crate::say!(json, "  problem {line}");
    }
    let temps = StaleTempsFound::read(&repo);
    if let Some(line) = temps.line() {
        crate::say!(json, "  {line}");
    }
    let data = ArtifactsVerifyReport {
        stale_temps: temps,
        bound: checks.len(),
        stored,
        working_tree_only: tree_only,
        problems: problems
            .iter()
            .zip(&problem_lines)
            .map(|(c, line)| VerifyProblem {
                subject: &c.file.subject,
                path: &c.file.path,
                sha256: &c.file.sha256,
                blob: c.blob.as_str(),
                detail: line,
            })
            .collect(),
    };
    let mut coverage = crate::coverage::Coverage::new();
    coverage
        .count("boundFiles", checks.len())
        .count("stored", stored)
        .count("workingTreeOnly", tree_only);
    if problems.is_empty() {
        if json {
            crate::json_out::data_with_meta("artifacts verify", &data, coverage.meta());
        }
        return 0;
    }
    let pointers = problems
        .iter()
        .filter(|c| c.blob == Observed::LfsPointer)
        .count();
    let mut hint = Vec::new();
    if pointers > 0 {
        hint.push("`git lfs pull` fetches the bytes behind a file whose blob is an lfs_pointer");
    }
    if pointers < problems.len() {
        hint.push("store a file the working tree still holds with `canon artifacts store`, or re-run and re-attest it with `canon evidence add`");
    }
    crate::cli_error::failed(
        "ARTIFACTS_VERIFY_FAILED",
        format!(
            "{} bound file(s) are missing from the artifact store, altered or not downloaded",
            problems.len()
        ),
    )
    .hint(atip::Hint::text(format!(
        "{}; see data.problems",
        hint.join("; ")
    )))
    .emit_with_data_and_meta(CMD, json, &data, coverage.meta())
}

/// `canon artifacts verify`: what the check looked at and the files that failed it.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactsVerifyReport<'a> {
    /// Files the ledger's evidence binds.
    pub bound: usize,
    /// Files whose blob is in the store.
    pub stored: usize,
    /// Files proven by the working tree alone.
    pub working_tree_only: usize,
    /// The stale staging temp files a dead write left in the store: they change neither `problems` nor the exit.
    pub stale_temps: StaleTempsFound,
    pub problems: Vec<VerifyProblem<'a>>,
}

impl crate::json_out::Report for ArtifactsVerifyReport<'_> {
    /// 1.1: `staleTemps`. 2.0: no `full` (0.49 drops `--full`: every blob is always hashed).
    const SCHEMA_VERSION: &'static str = "2.0";
}

/// What `artifacts verify` found of the stale temp files (`.tmp-<sha256>-<pid>-<nanos>` older than five minutes) of the store.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StaleTempsFound {
    /// How many there are; absent when the store directory could not be read (the count is then unknown, not zero).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
    /// Their bytes together; absent with `files`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Why the store directory could not be read, when it could not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
}

impl StaleTempsFound {
    fn read(repo: &Path) -> Self {
        match crate::stale_temps::find(repo, std::time::SystemTime::now()) {
            Ok(found) => Self {
                files: Some(found.len()),
                bytes: Some(found.iter().map(|temp| temp.bytes).sum()),
                unreadable: None,
            },
            Err(e) => Self {
                files: None,
                bytes: None,
                unreadable: Some(e.to_string()),
            },
        }
    }

    /// The line the human output gets: none when there are none.
    fn line(&self) -> Option<String> {
        match (self.files, self.bytes, &self.unreadable) {
            (Some(files), Some(bytes), _) if files > 0 => Some(format!(
                "stale temp file(s) {files} ({bytes} bytes) left by writes that died; `canon artifacts prune` lists and deletes them"
            )),
            (_, _, Some(why)) => Some(format!(
                "stale temp files: could not be counted, the artifact store directory cannot be read: {why}"
            )),
            _ => None,
        }
    }
}

/// One bound file `artifacts verify` found missing, altered or only a pointer.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VerifyProblem<'a> {
    pub subject: &'a str,
    pub path: &'a str,
    pub sha256: &'a str,
    /// What the store holds: `missing`, `lfs_pointer` (a Git LFS pointer file, the bytes not downloaded), or the digest of what it holds instead.
    pub blob: &'a str,
    pub detail: &'a str,
}

/// One blob in the store.
pub(crate) struct LocalBlob {
    pub(crate) digest: String,
    pub(crate) path: PathBuf,
}

/// The regular files of the store named by a digest, sorted, and
/// the names of entries that are neither those nor a stale temp file.
pub(crate) fn local_blobs(repo: &Path) -> std::io::Result<(Vec<LocalBlob>, Vec<String>)> {
    let dir = store_dir(repo);
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => {
            return Err(std::io::Error::other(format!(
                "{} is not a real directory",
                dir.display()
            )));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), Vec::new())),
        Err(e) => return Err(e),
    }
    let (mut blobs, mut skipped) = (Vec::new(), Vec::new());
    for entry in canon_store::eio::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file() && is_sha256_hex(&name) {
            blobs.push(LocalBlob {
                digest: name,
                path: entry.path(),
            });
        } else if !name.starts_with(".tmp-") {
            skipped.push(name);
        }
    }
    blobs.sort_by(|a, b| a.digest.cmp(&b.digest));
    skipped.sort();
    Ok((blobs, skipped))
}

#[cfg(test)]
mod tests {
    use canon_gate::artifact_store::ArtifactStoreError;

    use super::evidence_store_code;

    /// atip.codesplit.02: a bound file that changed while it was read is `EVIDENCE_BINDING_STALE` (exit 2, not retryable: it binds once what produced
    /// the file is run again); a store that could not be used before anything was written keeps the store's own code, and a write that failed is
    /// `ARTIFACTS_STORE_FAILED` (exit 1).
    #[test]
    fn atip_codesplit_02_a_bound_file_that_changed_is_evidence_binding_stale() {
        let changed = ArtifactStoreError::Changed {
            expected: "sha256:a".to_string(),
            actual: "sha256:b".to_string(),
        };
        assert_eq!(
            evidence_store_code(&changed),
            ("EVIDENCE_BINDING_STALE", None)
        );
        assert_eq!(
            super::store_code(&changed),
            ("EVIDENCE_BINDING_STALE", None)
        );
        use crate::cli_error::CliErrorExt as _;
        let stale = crate::cli_error::refused("EVIDENCE_BINDING_STALE", "m");
        assert_eq!((stale.exit(), stale.retryable()), (2, false));
        assert_eq!(
            evidence_store_code(&ArtifactStoreError::UnsafeStoreDir),
            ("ARTIFACTS_STORE_INVALID", None)
        );
        assert_eq!(
            evidence_store_code(&ArtifactStoreError::Io(std::io::Error::from_raw_os_error(
                28
            ))),
            ("ARTIFACTS_STORE_FAILED", None)
        );
    }
}
