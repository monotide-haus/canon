//! The admission gate of the 0.58b cutover: which commands an unmigrated repository, or one whose migration was
//! cut off, refuses.

use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

use super::format_marker::read_format_marker;
use super::journal::read_journal;
use super::journal::JournalState;
use super::unmigrated::find_unmigrated_item;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::cli_error::CliErrorExt as _;
use crate::migrate_layout;

/// Commands permitted while a repo is unmigrated or has an unfinished migration journal.
const ALWAYS_ALLOWED_COMMANDS: &[&str] = &[
    "migrate",
    "init-check",
    "context",
    "selftest",
    "schema",
    "skills",
    "skills list",
    "skills get",
    "completion",
    "login",
    "logout",
];

/// Commands that read and write no record: they run whatever format the records are in.
pub(crate) const NO_RECORD_COMMANDS: &[&str] = &[
    "selftest",
    "schema",
    "skills",
    "skills list",
    "skills get",
    "skills-check",
    "skills-doctor",
    "skills-install",
    "completion",
    "context",
    "regime-show",
    "login",
    "logout",
];

/// Whether `path` (e.g. `"status"`, `"gate check"`) can be refused by the 0.58b admission gate.
pub fn refuses_in_unmigrated_repo(path: &str) -> bool {
    !ALWAYS_ALLOWED_COMMANDS.contains(&path)
}

/// Extract leaf command path (e.g. `"gate check"`) from clap matches.
pub(crate) fn command_path_from_matches(matches: &clap::ArgMatches) -> String {
    let mut parts = Vec::new();
    let mut cur = matches;
    while let Some((name, sub)) = cur.subcommand() {
        parts.push(name);
        cur = sub;
    }
    parts.join(" ")
}

/// Extract `--repo` path from clap matches, falling back to `resolve_repo_root` default.
pub(crate) fn repo_root_from_matches(matches: &clap::ArgMatches) -> PathBuf {
    let mut cur = matches;
    let mut repo_arg: Option<PathBuf> = None;
    loop {
        if let Ok(Some(p)) = cur.try_get_one::<PathBuf>("repo") {
            repo_arg = Some(p.clone());
        }
        match cur.subcommand() {
            Some((_, sub)) => cur = sub,
            None => break,
        }
    }
    match repo_arg {
        Some(p) => crate::context::resolve_repo_root(&p),
        None => crate::context::discover_repo_root(),
    }
}

/// Entry-point admission gate called in `main.rs` right after `refuse_without_config`.
/// Returns `Some(ExitCode)` when the call must be refused before running the command.
pub fn refuse_if_unmigrated(
    _command: &clap::Command,
    matches: &clap::ArgMatches,
) -> Option<ExitCode> {
    let cmd = command_path_from_matches(matches);
    if ALWAYS_ALLOWED_COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    let repo = repo_root_from_matches(matches);
    // The records of a pointer are on its server: what an old checkout left under `.canon/` is not them.
    if !repo.join("canon.yaml").is_file() || crate::remote::address::points(&repo) {
        return None;
    }
    let json = atip::argv_wants_json();
    match check_admission(&repo, &cmd) {
        Ok(()) => None,
        Err(err) => Some(ExitCode::from(err.emit(&format!("canon {cmd}"), json))),
    }
}

/// Check the 0.58b cutover gate for `repo` and `command` across all three surfaces.
pub fn check_admission(repo: &Path, command: &str) -> Result<(), CliError> {
    if ALWAYS_ALLOWED_COMMANDS.contains(&command) {
        return Ok(());
    }

    // Surface 0: unfinished migration journal takes precedence even if `.canon/format` already exists.
    if let Some(journal) = read_journal(repo)? {
        match journal.state {
            JournalState::Complete => {}
            JournalState::Planned
            | JournalState::Writing
            | JournalState::SqliteMigrating
            | JournalState::SqliteWritten => {
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    "an unfinished migration journal exists at `.canon/migrate/journal.json`; resume with `canon migrate --commit --plan-digest <digest>` or roll back with `canon migrate --abort`",
                )
                .reason("MIGRATION_IN_PROGRESS")
                .hint(atip::Hint::text(
                    "run `canon migrate --commit --plan-digest <digest>` to resume, or `canon migrate --abort` to restore pre-migration state",
                )));
            }
        }
    }

    // Records of format 0.58 or later: only their layout can be old, also when the marker says the current format, since a merge
    // can bring files of the old layout into a migrated tree.
    if migrate_layout::records_are_current(read_format_marker(repo).as_deref()) {
        return refuse_old_layout(repo, command);
    }

    // `migrate-revert` reverts a pre-0.58b structural migration (0.29 -> 0.30) from
    // `.canon/migrate-backup/` when no 0.58b migration journal is active.
    if command == "migrate-revert" {
        return Ok(());
    }

    // Marker absent or outdated: scan all three surfaces (fail closed on I/O or SQLite read error).
    if let Some(offender) = find_unmigrated_item(repo)? {
        return Err(refused(
            "MIGRATION_REQUIRED",
            format!(
                "this repository holds pre-0.58b state ({offender}) and `.canon/format` is not `{}`; run `canon migrate` to preview and `canon migrate --commit --plan-digest <digest>` to migrate",
                migrate_layout::RECORDS_058
            ),
        )
        .hint(atip::Hint::text(
            "run `canon migrate` to inspect the 0.58b migration plan, then commit it with `--commit --plan-digest <digest>`",
        )));
    }

    // Clean repository with no unmigrated items and missing `.canon/format`: allowed!
    refuse_old_layout(repo, command)
}

/// Refuse `command` over records in the old layout, unless it touches no record. A ledger that cannot be listed is no old layout: the
/// command's own read of it answers, with its own code.
fn refuse_old_layout(repo: &Path, command: &str) -> Result<(), CliError> {
    if NO_RECORD_COMMANDS.contains(&command) {
        return Ok(());
    }
    match migrate_layout::found(repo) {
        Ok(Some((count, first))) => Err(migrate_layout::refusal(count, &first)),
        Ok(None) | Err(_) => Ok(()),
    }
}
