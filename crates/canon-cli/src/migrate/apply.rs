//! Applying a plan: the moves and the rebuild of the scenario index.

use canon_model::paths;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::command::SecondRun;
use super::preview::rel;
use super::refusal::stopped;
use super::work_tree::git_output;
use super::work_tree::git_run;
use super::work_tree::is_tracked;
use super::MigrateReport;
use super::Plan;
use crate::cli_error::CliErrorExt as _;
use crate::migrate_names;
use crate::migrate_progress;
use crate::safety;

/// What [`apply`] got through.
pub(crate) struct Applied {
    pub(crate) roots: usize,
    pub(crate) error: Option<String>,
}

/// Perform the plan's file moves and writes, stopping at the first
/// failure ([`Applied`]).
pub(crate) fn apply(
    repo: &Path,
    plan: &Plan,
    git: bool,
    log: &mut crate::json_out::Log,
) -> Applied {
    let mut applied = Applied {
        roots: 0,
        error: None,
    };
    for root in &plan.roots {
        if let Some(from) = &root.from {
            if let Err(e) = move_dir(repo, from, &root.to, git) {
                applied.error = Some(e);
                return applied;
            }
            log.line(format!(
                "canon migrate: moved {} -> {}",
                rel(repo, from),
                rel(repo, &root.to)
            ));
        }
        applied.roots += 1;
        for dir in &root.emptied {
            if fs::remove_dir(dir).is_err() && dir.is_dir() {
                log.line(format!(
                    "canon migrate: left {} in place; it still holds files canon does not move",
                    rel(repo, dir)
                ));
            }
        }
    }
    applied
}

fn move_dir(repo: &Path, from: &Path, to: &Path, git: bool) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", rel(repo, parent)))?;
    }
    if git && is_tracked(repo, from) {
        git_run(repo, &["mv", "--", &rel(repo, from), &rel(repo, to)])
    } else {
        fs::rename(from, to).map_err(|e| {
            format!(
                "failed to move {} -> {}: {e}",
                rel(repo, from),
                rel(repo, to)
            )
        })
    }
}

pub(crate) fn tracked_index_files(repo: &Path) -> usize {
    git_output(repo, &["ls-files", "--", paths::SCENARIO_INDEX_GITIGNORE])
        .map_or(0, |out| out.lines().count())
}

/// The full index rebuild (module doc). Exit `1` when a root does not
/// sync clean: the migration stands, and `canon inventory sync` lists
/// what to fix. With `seal`, the backup records what the migrate left.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one part of the committed run that the rebuild finishes and reports"
)]
pub(crate) fn rebuild_index(
    repo: &Path,
    mut log: crate::json_out::Log,
    plan: safety::Preview,
    backup_dir: Option<String>,
    seal: bool,
    old_world: &migrate_names::OldWorld,
    second_run: Option<SecondRun>,
    json: bool,
) -> u8 {
    match crate::inventory::rebuild(repo, None) {
        Ok(outcome) if outcome.is_clean() => {
            // Nothing planned but the index rebuild, and the rebuild wrote nothing: a repeat that found the repo migrated.
            if plan.effects.iter().all(|effect| effect.action == "rebuild") && outcome.total_written() == 0 {
                crate::json_out::mark_unchanged();
            }
            log.line(format!("canon migrate: rebuilt the scenario index: {} record(s) written", outcome.total_written()));
            // After the index: a pre-0.15 review is judged against the
            // scenario digests the rebuilt index holds.
            let pinned = match crate::incomplete::injected_stop("migrate-pins") {
                Some(stop) => Err(stop.to_string()),
                None => crate::migrate_pins::run_in(repo, None, old_world, true).map_err(|e| e.to_string()),
            };
            let left_reviews = match pinned {
                Ok(report) => {
                    for line in report.lines(false) {
                        log.line(line);
                    }
                    report.left
                }
                Err(e) => {
                    return stopped("PINS", format!("the files moved and the index was rebuilt, but the reviews were not pinned to what their evidence says: {e}"), "fix what the message names, then run `canon migrate` again; it finishes the reviews").emit("canon migrate", json);
                }
            };
            // What the migrate left, for `canon migrate-revert` to tell a later change from the migrate's own.
            if let Some(dir) = backup_dir.as_deref().filter(|_| seal) {
                if let Err(e) = migrate_names::seal(repo, &repo.join(dir)).and_then(|()| migrate_progress::seal(repo, &repo.join(dir))) {
                    log.line(format!("canon migrate: note — {e}; `canon migrate-revert` cannot tell later changes from the migrate's own"));
                }
            }
            if let Some(second_run) = second_run {
                log.line(second_run.line());
            }
            if json {
                let report = MigrateReport { steps: log.into_lines(), policy: None, backup_dir, index_records_written: Some(outcome.total_written()), index: None, left_reviews, plan };
                if let Some(second_run) = second_run {
                    crate::json_out::data_with_next("migrate", &report, &second_run.next());
                } else {
                    crate::json_out::data("migrate", &report);
                }
            }
            0
        }
        Ok(outcome) => {
            crate::say_raw!(json, "{}", crate::inventory::format_human(&outcome));
            crate::incomplete::read_status("read what `canon migrate` changed before it stopped (what changed stays changed; the originals are in .canon/migrate-backup/)");
            crate::cli_error::failed("MIGRATION_INCOMPLETE", "the files moved, but the scenario index rebuild found the problems; fix them, then run `canon inventory sync`").reason("INDEX").hint(atip::Hint::text("run `canon inventory sync` and fix what it reports"))
                .emit_with_data("canon migrate", json, &MigrateReport { steps: log.into_lines(), policy: None, backup_dir, index_records_written: None, index: Some(serde_json::to_value(crate::inventory::format_json(&outcome)).expect("a report serializes")), left_reviews: Vec::new(), plan })
        }
        Err(e) => {
            stopped("INDEX", format!("the files moved, but the scenario index was not rebuilt: {e}; run `canon inventory sync`"), "run `canon inventory sync` and fix what it reports").emit("canon migrate", json)
        }
    }
}

/// The paths outside the default scope (`canon.yaml`, `.gitignore`, `AGENTS.md`, `.canon/`) the run's steps read and
/// write, which the snapshot for `canon migrate-revert` covers too.
pub(crate) fn snapshot_paths(plan: &Plan, names: &migrate_names::Plan) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = plan.moved_paths.clone();
    for root in &plan.roots {
        out.extend(root.from.iter().cloned());
        out.push(root.to.clone());
        out.extend(root.emptied.iter().cloned());
    }
    out.extend(
        plan.legacy
            .effects()
            .into_iter()
            .filter_map(|effect| effect.path)
            .map(PathBuf::from),
    );
    out.extend(plan.legacy.backed_up().into_iter().map(PathBuf::from));
    out.extend(
        names
            .moves
            .iter()
            .flat_map(|m| [PathBuf::from(&m.from), PathBuf::from(&m.to)]),
    );
    out
}
