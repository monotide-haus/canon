//! Where `canon migrate` hands a run to the 0.58b cutover or to the layout stage after it.

use canon_model::paths;
use canon_store::atomic::write_atomic;
use sha2::Digest as _;
use sha2::Sha256;
use std::path::Path;

use super::admission::check_admission;
use super::command::run_plan;
use super::command::run_with_058b;
use super::format_marker::read_format_marker;
use super::journal::read_journal;
use super::journal::JournalState;
use super::plan::layout_plan;
use super::unmigrated::find_unmigrated_item;
use super::Migrate058bReport;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::cli_error::CliErrorExt as _;
use crate::migrate::RelayArgs;
use crate::migrate_layout;
use crate::safety;
use crate::safety::Effect;
use crate::safety::Mode;

/// Entry point wired from `migrate::run` when running 0.58b cutover migration.
/// Returns `Some(exit_code)` when 0.58b migration handled the call (including preview/commit/resume),
/// or `None` when the repo is already on `0.58` with zero unmigrated items and no active journal.
/// If an unfinished 0.58b migration journal exists on disk, resume/preview it immediately
/// before any earlier pre-0.58b migration step runs.
pub fn maybe_resume_active_journal(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    json: bool,
) -> Option<u8> {
    if let Ok(Some(journal)) = read_journal(repo) {
        if journal.state != JournalState::Complete {
            return Some(run_with_058b(repo, mode, relay_args, Some(journal), json));
        }
    }
    None
}

/// Entry point from `canon migrate` (after pre-0.58b structural steps have no work): if
/// `.canon/format` is missing/stale or any unmigrated item exists, run the 0.58b migration
/// flow and return `Some(exit_code)`. Otherwise return `None`.
pub fn maybe_run(repo: &Path, mode: &Mode, relay_args: &RelayArgs, json: bool) -> Option<u8> {
    if let Some(code) = maybe_resume_active_journal(repo, mode, relay_args, json) {
        return Some(code);
    }

    // A clean repo lacking only `.canon/format` needs no migration (F1): the next
    // writing command creates `.canon/format`, and `canon migrate` stays a no-op.
    match find_unmigrated_item(repo) {
        Ok(Some(_)) => {}
        Ok(None) => return None,
        Err(err) => return Some(err.emit("canon migrate", json)),
    }

    Some(run_with_058b(repo, mode, relay_args, None, json))
}

/// The layout stage, when it is its turn: the records have the format of 0.58 and no earlier stage renames them. `None` when it
/// has nothing to do. `more_left` says that other steps of `canon migrate` wait for the next run.
pub fn maybe_run_layout(repo: &Path, mode: &Mode, more_left: bool, json: bool) -> Option<u8> {
    if crate::old_layout::detect(repo).is_some() {
        return None;
    }
    if !migrate_layout::records_are_current(read_format_marker(repo).as_deref()) {
        match find_unmigrated_item(repo) {
            Ok(None) => {}
            Ok(Some(_)) => return None,
            Err(err) => return Some(err.emit("canon migrate", json)),
        }
    }
    match layout_plan(repo) {
        Ok(None) => None,
        Ok(Some(plan)) => Some(run_plan(repo, mode, plan, None, more_left, json)),
        Err(err) => Some(err.emit("canon migrate", json)),
    }
}

/// `canon migrate` that a server runs: a key of `canon.yaml` that stops every other command, then the layout stage, then the
/// old keys of the policy, each in a run of its own. The other stages change files of the product's checkout, which a server does not have.
pub fn run_served(repo: &Path, mode: &Mode, relay_args: &RelayArgs, json: bool) -> u8 {
    match served_settings(repo, mode) {
        Ok(None) => {}
        Ok(Some(report)) => {
            if json {
                crate::json_out::data("migrate", &report);
            } else {
                for effect in &report.effects {
                    println!("{effect}");
                }
            }
            return 0;
        }
        Err(err) => return err.emit("canon migrate", json),
    }
    if let Some(code) = maybe_run_layout(repo, mode, false, json) {
        return code;
    }
    // the records are older than format 0.58
    if let Err(err) = check_admission(repo, "status") {
        return err.emit("canon migrate", json);
    }
    if let Some(code) = crate::migrate_lint::run_served(repo, mode, relay_args, json) {
        return code;
    }
    crate::json_out::mark_unchanged();
    if json {
        crate::json_out::data(
            "migrate",
            &Migrate058bReport {
                format: Some(paths::FORMAT_VERSION.to_string()),
                changed: Some(false),
                ..Migrate058bReport::default()
            },
        );
    } else {
        println!("canon migrate: nothing to move");
    }
    0
}

/// Takes the key [`crate::migrate_storage::handoff_templates_in`] finds out of `canon.yaml`; `None` when it is not there.
fn served_settings(repo: &Path, mode: &Mode) -> Result<Option<Migrate058bReport>, CliError> {
    let path = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(crate::read_cause::config_error(format!(
                "canon.yaml could not be read: {e}"
            )))
        }
    };
    if crate::migrate_storage::handoff_templates_in(&text).is_none() {
        return Ok(None);
    }
    let step =
        crate::migrate_storage::plan(&text).map_err(crate::migrate_storage::Refusal::into_error)?;
    let digest = format!(
        "sha256:{:x}",
        Sha256::digest([text.as_bytes(), step.text.as_bytes()].concat())
    );
    let mode = safety::recall_for("migrate", mode, &digest)?;
    if let Mode::Commit(named) = &mode {
        if *named != digest {
            return Err(refused(
                "PLAN_STALE",
                format!("this repository has plan digest `{digest}`, not the plan digest `{named}`; re-run `canon migrate` to refresh"),
            ));
        }
        write_atomic(&path, step.text.as_bytes()).map_err(|e| {
            crate::cli_error::failed("WRITE_FAILED", format!("canon.yaml was not written: {e}"))
        })?;
    }
    let rewrite = Effect::path("rewrite", "canon.yaml")
        .detail(crate::migrate::storage_detail(&step).unwrap_or_default());
    Ok(Some(Migrate058bReport {
        plan_digest: Some(digest),
        effects: vec![safety::effect_line(&rewrite)],
        ..Migrate058bReport::default()
    }))
}
