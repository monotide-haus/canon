//! `.canon/format`: reading it, refusing a newer one, and writing it.

use canon_model::paths;
use canon_store::atomic::write_atomic;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use super::admission::command_path_from_matches;
use super::admission::repo_root_from_matches;
use super::admission::NO_RECORD_COMMANDS;
use super::git_state::git_head_sha;
use super::journal::read_journal;
use super::journal::JournalState;
use super::unmigrated::find_unmigrated_item;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::cli_error::CliErrorExt as _;
use crate::migrate_layout;

// ============================================================================
// Part A: Format Marker & 3-Surface Admission Gate (F1)
// ============================================================================

/// Read `.canon/format` trimmed, returning `None` if absent, empty or unreadable.
pub fn read_format_marker(repo: &Path) -> Option<String> {
    let text = canon_store::eio::read_to_string(repo.join(paths::FORMAT_FILE)).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Refuse a `.canon/format` this canon does not know: anything but a version up to [`paths::FORMAT_VERSION`]. A missing
/// file passes; one that is empty or cannot be read is not a missing one, for the next write would put this canon's format
/// in its place.
fn check_known_format(repo: &Path) -> Result<(), CliError> {
    fn version(text: &str) -> Option<Vec<u64>> {
        text.split('.').map(|part| part.parse().ok()).collect()
    }
    const FILE: &str = paths::FORMAT_FILE;
    const UPGRADE: &str =
        "upgrade canon to a version that reads this format, then run the command again";
    const RESTORE: &str = "restore the file from git, or upgrade canon if a newer one wrote it, then run the command again";
    let (message, hint) = match canon_store::eio::read_to_string(repo.join(FILE)) {
        Ok(text) => {
            let marker = text.trim();
            if version(marker).is_some_and(|found| Some(found) <= version(paths::FORMAT_VERSION)) {
                return Ok(());
            }
            if marker.is_empty() {
                (
                    format!("`{FILE}` is empty: it does not say which format these records have"),
                    RESTORE,
                )
            } else {
                (
                    format!(
                        "`{FILE}` reads `{marker}`, a format this canon does not know (it reads `{}` and older): a newer canon wrote these records",
                        paths::FORMAT_VERSION
                    ),
                    UPGRADE,
                )
            }
        }
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(())
        }
        Err(err) => (
            format!(
                "`{FILE}` cannot be read ({err}): it does not say which format these records have"
            ),
            RESTORE,
        ),
    };
    Err(refused("MIGRATION_REQUIRED", message)
        .hint(atip::Hint::text(crate::served::operators(hint))))
}

/// Entry-point gate called in `main.rs` before anything reads the repository: a command that reads or writes records stops
/// at a format this canon does not know.
pub fn refuse_if_newer_format(matches: &clap::ArgMatches) -> Option<ExitCode> {
    let cmd = command_path_from_matches(matches);
    if NO_RECORD_COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    let repo = repo_root_from_matches(matches);
    if crate::remote::address::points(&repo) {
        return None;
    }
    let err = check_known_format(&repo).err()?;
    let json = atip::argv_wants_json();
    Some(ExitCode::from(err.emit(&format!("canon {cmd}"), json)))
}

/// Atomically write `.canon/format` with [`paths::FORMAT_VERSION`], and before it the line of `.canon/.gitattributes` that
/// evidence files need: no repository has this format without it.
pub fn write_format_marker(repo: &Path) -> Result<(), CliError> {
    // Also for `init`, which may write into another folder than the one the entry gate looked at.
    check_known_format(repo)?;
    crate::init::ensure_record_attributes(repo).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("failed to update `{}`: {e}", paths::RECORD_ATTRIBUTES_FILE),
        )
        .hint(atip::Hint::text(
            "check that the path is writable and the disk has room, then run the command again",
        ))
    })?;
    let target = repo.join(paths::FORMAT_FILE);
    let body = format!("{}\n", paths::FORMAT_VERSION);
    write_atomic(&target, body.as_bytes()).map_err(|e| {
        refused(
            "WRITE_FAILED",
            format!("failed to write `{}`: {e}", target.display()),
        )
    })
}

/// If a repo has no `.canon/format` yet and holds zero unmigrated items, write `.canon/format`
/// quietly on the next writing command (F1 self-healing clean repo rule). Also cleans up a
/// completed migration journal once HEAD has moved past `baseline_commit`.
pub fn ensure_format_marker_if_clean(repo: &Path) {
    // A command that reads no record runs at a format this canon does not know, and leaves that format as it is.
    if !repo.join("canon.yaml").is_file() || check_known_format(repo).is_err() {
        return;
    }
    // Auto-clear a `complete` migration journal only on writing commands once HEAD moved past baseline_commit.
    if let Ok(Some(journal)) = read_journal(repo) {
        if journal.state == JournalState::Complete
            && migrate_layout::records_are_current(read_format_marker(repo).as_deref())
        {
            let head = git_head_sha(repo);
            if head.is_some() && head != journal.baseline_commit {
                let _ = fs::remove_file(repo.join(paths::MIGRATE_JOURNAL_FILE));
                let _ = fs::remove_file(repo.join(paths::MIGRATE_DIR).join("plan.json"));
            }
        }
    }
    if read_format_marker(repo).as_deref() == Some(paths::FORMAT_VERSION) {
        return;
    }
    if repo.join(paths::MIGRATE_JOURNAL_FILE).is_file() {
        return;
    }
    let records_current = migrate_layout::records_are_current(read_format_marker(repo).as_deref())
        || matches!(find_unmigrated_item(repo), Ok(None));
    if records_current && matches!(migrate_layout::found(repo), Ok(None)) {
        let _ = write_format_marker(repo);
    }
}

/// Self-healing `.canon/format` write for a clean repository on any successful write command (F1).
pub fn ensure_format_marker_if_clean_for_call(matches: &clap::ArgMatches) {
    let cmd = command_path_from_matches(matches);
    if matches!(
        cmd.as_str(),
        "migrate" | "migrate-revert" | "init" | "demo-init"
    ) {
        return;
    }
    let repo = repo_root_from_matches(matches);
    ensure_format_marker_if_clean(&repo);
}
