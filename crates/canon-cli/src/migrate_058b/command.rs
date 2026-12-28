//! One run of the migration: preview or commit, the relay arguments and the checks before a commit.

use canon_model::QuotedFrom;
use canon_store::git::GitCall;
use std::path::Path;

use super::build::build_plan;
use super::execute::execute_plan;
use super::files::collect_all_files;
use super::files::rel_slash;
use super::git_state::in_git_work_tree;
use super::journal::is_excluded_control_path;
use super::journal::reconcile_three_sets;
use super::journal::remove_unfinished_writes;
use super::journal::MigrateJournal;
use super::plan::load_persisted_plan;
use super::plan::Plan058b;
use super::Migrate058bReport;
use crate::cli_error::refused;
use crate::cli_error::CliError;
use crate::cli_error::CliErrorExt as _;
use crate::migrate::RelayArgs;
use crate::migrate_layout;
use crate::safety;
use crate::safety::Mode;

pub(crate) fn run_with_058b(
    repo: &Path,
    mode: &Mode,
    relay_args: &RelayArgs,
    existing_journal: Option<MigrateJournal>,
    json: bool,
) -> u8 {
    // 1. Validate relayed-commit args upfront if supplied
    if let Err(e) = validate_relay_args(relay_args) {
        return e.emit("canon migrate", json);
    }

    // a commit that names no digest is of the plan this session was shown (ATIP-0041 1.6)
    let mut mode = mode.clone();

    // 2. If resuming an existing journal, reconcile 3 sets and load the exact persisted plan
    //    (NEVER re-run `build_plan` against a partially mutated tree!).
    let plan = if let Some(journal) = &existing_journal {
        if let Err(e) = reconcile_three_sets(repo, journal) {
            return e.emit("canon migrate", json);
        }
        mode = match safety::recall_for("migrate", &mode, &journal.plan_digest) {
            Ok(mode) => mode,
            Err(e) => return e.emit("canon migrate", json),
        };
        if let Mode::Commit(plan_digest) = &mode {
            if plan_digest != &journal.plan_digest {
                return refused(
                    "PLAN_STALE",
                    format!(
                        "active migration journal has plan digest `{}`; `--commit` named plan digest `{plan_digest}`",
                        journal.plan_digest
                    ),
                )
                .reason("JOURNAL_MISMATCH")
                .emit("canon migrate", json);
            }
            if let Err(e) = remove_unfinished_writes(repo, journal) {
                return e.emit("canon migrate", json);
            }
        }
        match load_persisted_plan(repo, &journal.plan_digest) {
            Ok(p) => p,
            Err(e) => return e.emit("canon migrate", json),
        }
    } else {
        // 3. Build deterministic plan (runs fixity pre-check, approval-relay schema check, etc.)
        match build_plan(repo, relay_args) {
            Ok(p) => p,
            Err(e) => return e.emit("canon migrate", json),
        }
    };

    if plan.is_empty() && existing_journal.is_none() {
        crate::json_out::mark_unchanged();
        if json {
            crate::json_out::data(
                "migrate",
                &Migrate058bReport {
                    format: Some(migrate_layout::RECORDS_058.to_string()),
                    changed: Some(false),
                    plan_digest: Some(plan.plan_digest),
                    ..Migrate058bReport::default()
                },
            );
        } else {
            println!(
                "canon migrate: repository is already at format {}",
                migrate_layout::RECORDS_058
            );
        }
        return 0;
    }
    run_plan(repo, &mode, plan, existing_journal, false, json)
}

/// Preview `plan`, or commit it: a new one, or the one `existing_journal` was cut off in.
pub(crate) fn run_plan(
    repo: &Path,
    mode: &Mode,
    plan: Plan058b,
    existing_journal: Option<MigrateJournal>,
    more_left: bool,
    json: bool,
) -> u8 {
    let format = plan.format();
    let mode = match safety::recall_for("migrate", mode, &plan.plan_digest) {
        Ok(mode) => mode,
        Err(e) => return e.emit("canon migrate", json),
    };
    match &mode {
        Mode::Preview => {
            let held = safety::remember(&plan.plan_digest);
            if json {
                crate::json_out::data(
                    "migrate",
                    &Migrate058bReport {
                        format: Some(format.to_string()),
                        plan_digest: Some(plan.plan_digest.clone()),
                        effects: plan
                            .summary_effects
                            .iter()
                            .map(safety::effect_line)
                            .collect(),
                        record_upgrades: Some(plan.record_upgrades),
                        brief_approvals_folded: Some(plan.brief_approvals_folded),
                        ssh_retirements: Some(plan.ssh_retirements),
                        sqlite_upgrades: Some(plan.sqlite_upgrades),
                        references_rewritten: Some(plan.references_rewritten),
                        relay_files_removed: Some(plan.relay_files_removed),
                        ..Migrate058bReport::default()
                    },
                );
            } else {
                println!(
                    "canon migrate ({format} preview, planDigest={}):",
                    plan.plan_digest
                );
                for effect in &plan.summary_effects {
                    println!("  {}", safety::effect_line(effect));
                }
                let digest = if held {
                    String::new()
                } else {
                    format!(" --plan-digest {}", plan.plan_digest)
                };
                println!("Run `canon migrate --commit{digest}` to apply.");
            }
            0
        }
        Mode::Commit(plan_digest) => {
            if plan_digest != &plan.plan_digest && existing_journal.is_none() {
                return refused(
                    "PLAN_STALE",
                    format!(
                        "plan digest mismatch: this repository has plan digest `{}`, not the plan digest `{plan_digest}`; re-run `canon migrate` to refresh",
                        plan.plan_digest
                    ),
                )
                .emit("canon migrate", json);
            }
            // the note of this plan is used up as its work begins
            if let Some(note) = crate::plan_memory::Note::of_call() {
                note.take();
            }
            if let Err(e) =
                commit_prechecks(repo, existing_journal.is_some(), plan.layout.is_some())
            {
                return e.emit("canon migrate", json);
            }
            match execute_plan(repo, &plan, existing_journal) {
                Ok(report) => {
                    let left = if plan.layout.is_some() {
                        more_left.then_some("it does the other steps that are left")
                    } else {
                        (!matches!(migrate_layout::found(repo), Ok(None))).then_some(
                            "it moves the evidence, reviews and findings to the layout of format 0.63.1",
                        )
                    };
                    if json {
                        match left {
                            Some(why) => crate::json_out::data_with_next(
                                "migrate",
                                &report,
                                &crate::migrate::run_again(why),
                            ),
                            None => crate::json_out::data("migrate", &report),
                        }
                    } else if plan.layout.is_some() {
                        println!("canon migrate: migrated repository to format {format}");
                        for effect in &report.effects {
                            println!("  {effect}");
                        }
                    } else {
                        println!(
                            "canon migrate: migrated repository to format {} (records={}, approvals={}, sqlite={}, refs={})",
                            format,
                            plan.record_upgrades,
                            plan.brief_approvals_folded,
                            plan.sqlite_upgrades,
                            plan.references_rewritten
                        );
                    }
                    if let Some(why) = left.filter(|_| !json) {
                        println!("canon migrate: run `canon migrate` again; {why}");
                    }
                    0
                }
                Err(e) => e.emit("canon migrate", json),
            }
        }
    }
}

fn validate_relay_args(relay: &RelayArgs) -> Result<(), CliError> {
    let Some(via) = relay.via.as_deref() else {
        return Ok(());
    };
    let note = relay.note.as_deref().map_or("", str::trim);
    if note.is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires non-empty `--note` quoting the human's approval",
        )
        .reason("QUOTE_REQUIRED")
        .field("/note"));
    }
    let Some(rref) = relay.relay_ref.as_deref().map(str::trim) else {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--relay-ref` pointing to where the human answered",
        )
        .reason("QUOTE_REQUIRED")
        .field("/relayRef"));
    };
    if rref.is_empty() {
        return Err(refused("INPUT_INVALID", "`--relay-ref` must not be empty")
            .reason("QUOTE_REQUIRED")
            .field("/relayRef"));
    }
    let quoted = QuotedFrom {
        source: rref.to_string(),
        via: via.to_string(),
        exact: note.to_string(),
        prefix: None,
        suffix: None,
    };
    if !quoted.is_well_formed() {
        return Err(refused(
            "INPUT_INVALID",
            format!("malformed `--relay-ref` `{rref}` for `--relayed-via {via}`: it is `GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>` or an `https://` URL"),
        )
        .reason("QUOTE_INVALID")
        .field("/relayRef"));
    }
    if relay.approver.as_deref().map_or("", str::trim).is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--approver` naming the human who approved",
        )
        .reason("MISSING_ARGUMENT")
        .field("/approver"));
    }
    if relay.actor.as_deref().map_or("", str::trim).is_empty() {
        return Err(refused(
            "INPUT_INVALID",
            "`--relayed-via` requires `--actor` naming the relaying actor",
        )
        .reason("MISSING_ARGUMENT")
        .field("/actor"));
    }
    Ok(())
}

/// Commit-time operational pre-checks (F2): clean `.canon/` working tree and empty `_staging/`.
fn commit_prechecks(repo: &Path, resuming: bool, layout: bool) -> Result<(), CliError> {
    // The layout stage moves the staged records too, and copies what is not committed before it touches it.
    if layout {
        return Ok(());
    }

    // 1. No records in `_staging` or `_staging_divergence`
    let ledger = canon_gate::GateCtx::from_repo(repo).ledger_root;
    for staging in [ledger.join("_staging"), ledger.join("_staging_divergence")] {
        let files = collect_all_files(&staging)?;
        if !files.is_empty() {
            return Err(refused(
                "MIGRATION_CONFLICT",
                format!(
                    "staged records exist under `{}`; run `canon gate promote` with the canon that staged them first",
                    rel_slash(repo, &staging)
                ),
            )
            .reason("STAGED_RECORDS")
            .hint(atip::Hint::text(
                "run `canon gate promote` with canon 0.63.0 or the older version that staged the records, then run `canon migrate` again",
            )));
        }
    }

    // 2. Clean git status under `.canon/` (excluding `.canon/migrate/` when resuming)
    if !resuming && in_git_work_tree(repo) {
        if let Ok(out) = GitCall::new(repo)
            .args(["status", "--porcelain=v1", "-uall", "--", ".canon"])
            .run()
        {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let dirty: Vec<&str> = stdout
                .lines()
                .filter(|line| {
                    let path = line.get(3..).unwrap_or("").trim().trim_matches('"');
                    !is_excluded_control_path(path)
                })
                .collect();
            if !dirty.is_empty() {
                return Err(refused(
                    "MIGRATION_CONFLICT",
                    format!(
                        "uncommitted or untracked files exist under `.canon/`; commit or stash them before running `canon migrate --commit`:\n{}",
                        dirty.join("\n")
                    ),
                )
                .hint(atip::Hint::text(
                    "commit or stash changes under `.canon/`, then run `canon migrate` again",
                )));
            }
        }
    }

    Ok(())
}
