//! Git diff path reader for `canon gate check --diff <RANGE>` (0.59 F4).
//!
//! Kept in its own module so `GATE_DIFF_INVALID` is attributed strictly to `gate check`.

use std::path::Path;

use crate::cli_error::CliError;

/// Read repository-relative changed paths from `git diff <range>` via `GitCall`.
/// Rejects flag-like ranges (starting with `-`), empty ranges, NUL, and whitespace fail-closed.
pub fn changed_paths(repo: &Path, range: &str) -> Result<Vec<String>, CliError> {
    let trimmed = range.trim();
    if trimmed.is_empty()
        || trimmed != range
        || trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(crate::cli_error::refused(
            "GATE_DIFF_INVALID",
            format!("invalid git revision range `{range}` for --diff"),
        )
        .field("/diff")
        .hint(atip::Hint::text(
            "pass a git revision range such as `origin/main..HEAD` or `<base>..<head>`",
        )));
    }
    let output = canon_store::git::GitCall::new(repo)
        .args([
            "-c",
            "core.quotePath=false",
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            trimmed,
            "--",
        ])
        .run()
        .map_err(|e| {
            crate::cli_error::refused(
                "GATE_DIFF_INVALID",
                format!("git diff `{trimmed}` failed: {e}"),
            )
            .field("/diff")
            .hint(atip::Hint::text(
                "verify that both revisions exist in git and pass a valid range such as `origin/main..HEAD` or `<base>..<head>`",
            ))
        })?;
    let mut paths: Vec<String> = output
        .stdout
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).replace('\\', "/"))
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}
