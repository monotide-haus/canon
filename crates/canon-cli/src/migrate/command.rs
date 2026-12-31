//! The run of `canon migrate`: its preview, its commit and what follows a commit.

use canon_model::paths;
use std::path::Path;
use std::path::PathBuf;

use super::MigrateReport;
use super::RelayArgs;
use super::apply::apply;
use super::apply::rebuild_index;
use super::apply::snapshot_paths;
use super::apply::tracked_index_files;
use super::config_edit::render_config;
use super::effects::effects;
use super::effects::index_changes;
use super::planning::plan;
use super::preview::print_plan;
use super::preview::rel;
use super::refusal::preview_refusal;
use super::refusal::stopped;
use super::work_tree::in_git_work_tree;
use super::work_tree::uncommitted;
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use crate::migrate_briefs;
use crate::migrate_names;
use crate::migrate_pins;
use crate::migrate_progress;
use crate::migrate_retired;
use crate::migrate_storage;
use crate::safety;
use crate::safety::Mode;

pub fn run(repo: &crate::cli::RepoArgs, mode: &Mode, relay_args: RelayArgs, json: bool) -> u8 {
    let mut log = crate::json_out::Log::new(json);
    let repo = resolve_repo_root(repo);
    let canon_yaml = repo.join("canon.yaml");
    let text = match canon_store::eio::read_to_string(&canon_yaml) {
        Ok(text) => text,
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return crate::read_cause::config_error(format!(
                "cannot read `{}`: {e}",
                canon_yaml.display()
            ))
            .emit("canon migrate", json);
        }
        Err(_) => {
            return crate::cli_error::refused("CONFIG_REQUIRED", format!("`{}` does not exist; run it in a repo canon manages (`canon init` sets one up)", canon_yaml.display())).hint(atip::Hint::text("run `canon init` in the repository root first")).emit("canon migrate", json);
        }
    };
    // 0.58b F3: an unfinished 0.58b migration journal always resumes first.
    if let Some(code) =
        crate::migrate_058b::maybe_resume_active_journal(&repo, mode, &relay_args, json)
    {
        return code;
    }
    if crate::served::served() {
        return crate::migrate_058b::run_served(&repo, mode, &relay_args, json);
    }
    let git = in_git_work_tree(&repo);
    // 0.51 F9: the progress database's move is planned first.
    let progress = match migrate_progress::plan(&repo) {
        Ok(progress) => progress,
        Err(e) => return e.emit("canon migrate", json),
    };
    // 0.46 `storage-local-mode`: the removed placement keys go and `storage:` is written; every later step reads that text.
    let step = match migrate_storage::plan(&text) {
        Ok(step) => step,
        Err(refusal) => return refusal.into_error().emit("canon migrate", json),
    };
    step.warn();
    // 0.30 `ledger-naming`: the old world is recorded and the renaming planned first; every other step reads the renamed ledger.
    let names = match migrate_names::plan(&repo) {
        Ok(names) => names,
        Err(e) => {
            return preview_refusal(
                e,
                "fix what the message names, then run `canon migrate` again",
            )
            .emit("canon migrate", json);
        }
    };
    let renamed_config = step.text.clone();
    let plan = match plan(&repo, &renamed_config) {
        // The progress step replaces the old `.gitignore` line; the scaffold step does not add the new one a second time.
        Ok(mut plan) => {
            if progress.replaces_gitignore_line() {
                plan.gitignore
                    .retain(|line| *line != canon_model::paths::PROGRESS_DB_GITIGNORE);
            }
            plan.comments = crate::scaffold_comments::rewrite(&text).1;
            plan
        }
        Err(refusal) => return refusal.emit("canon migrate", json),
    };
    let config = match render_config(&renamed_config, &plan, plan.roots.len()) {
        Ok(config) => config,
        Err(e) => {
            return crate::cli_error::refused("CONFIG_INVALID", e)
                .reason("CANON_YAML")
                .hint(atip::Hint::text(
                    "fix what the message names, then run `canon migrate` again",
                ))
                .emit("canon migrate", json);
        }
    };
    // The renamed ledger is judged in a scratch copy (the review pins, the chore reviews of the briefs).
    let world = match names
        .renames()
        .then(|| migrate_names::scratch(&repo, &renamed_config, &names))
        .transpose()
    {
        Ok(world) => world,
        Err(e) => {
            return preview_refusal(e, "check that the system temp directory is a directory and that the ledger's files are valid, then run `canon migrate` again; nothing was changed").emit("canon migrate", json);
        }
    };
    let view = world.as_ref().map_or(repo.as_path(), |w| w.path());
    // 0.31 `brief-format`: the briefs in the 0.30 format, and the approvals and review pins their rewrite re-binds.
    let real_ledger = canon_gate::GateCtx::from_repo(&repo).ledger_root;
    let ledger_prefix = real_ledger.strip_prefix(&repo).map_or_else(
        |_| PathBuf::from(canon_model::paths::LEDGER_DIR),
        Path::to_path_buf,
    );
    let view_ledger = world
        .as_ref()
        .map_or_else(|| real_ledger.clone(), |w| w.ledger_root().to_path_buf());
    let briefs = match migrate_briefs::plan(&repo, &view_ledger, &ledger_prefix) {
        Ok(briefs) => briefs,
        Err(e) => {
            return preview_refusal(
                e,
                "fix what the message names, then run `canon migrate` again",
            )
            .emit("canon migrate", json);
        }
    };
    if git {
        let mut moved_paths = plan.moved_paths.clone();
        moved_paths.extend(names.moved_paths().into_iter().map(PathBuf::from));
        moved_paths.extend(briefs.paths());
        if let Some(dirty) = uncommitted(&repo, &moved_paths) {
            return crate::cli_error::refused("MIGRATION_CONFLICT", format!("uncommitted changes under the paths it moves; commit or stash them, then run it again:\n{dirty}")).hint(atip::Hint::text("commit or stash the listed paths (`git status` shows them), then run `canon migrate` again")).emit("canon migrate", json);
        }
    }

    // 0.49 (단두대 #159): the records of the retired `session` and `event` kinds are deleted by a step of this run.
    let retired = match migrate_retired::plan(&repo, &real_ledger) {
        Ok(retired) => retired,
        Err(e) => {
            return preview_refusal(
                e,
                "fix what the message names, then run `canon migrate` again",
            )
            .emit("canon migrate", json);
        }
    };
    // 0.58b F1/F2/F3: once earlier structural migrations (progress, storage, ledger naming,
    // roots, brief format, retired kinds, legacy hooks) have no work, run 0.58b format cutover.
    let has_pre_058b_work = !progress.is_empty()
        || names.renames()
        || !names.gitignore_lines.is_empty()
        || !step.is_empty()
        || !retired.is_empty()
        // A brief that is only named is no work: it holds no cutover of older records back. Where the records are current
        // the run goes on to the policy, and folds no `Approved:` line beside it.
        || briefs.writes()
        || !briefs.is_empty()
            && crate::migrate_layout::records_are_current(
                crate::migrate_058b::read_format_marker(&repo).as_deref(),
            )
        || migrate_briefs::resume_backup(&repo).is_some()
        || !plan.roots.is_empty()
        || !plan.comments.is_empty()
        || plan.providers.is_some()
        || plan.lfs_attributes
        || !plan.legacy.is_empty()
        || config != text;
    // 0.63.1: the files of evidence, reviews and findings, as soon as every record has the format of 0.58. No other command runs
    // before that, so it comes before any other step that is left.
    let more_left = has_pre_058b_work || crate::migrate_lint::waits(&repo);
    if let Some(code) = crate::migrate_058b::maybe_run_layout(&repo, mode, more_left, json) {
        return code;
    }
    if !has_pre_058b_work
        && let Some(code) = crate::migrate_058b::maybe_run(&repo, mode, &relay_args, json)
    {
        return code;
    }
    // 0.60.1 #314: this run does the earlier-format steps, and the ledger stage or the policy is a run of its own after it.
    let second_run = if has_pre_058b_work {
        SecondRun::follows(&repo)
    } else {
        crate::migrate_lint::waits(&repo).then_some(SecondRun::Policy)
    };
    let index_changes = index_changes(&repo, &plan, &names);
    // The old reviews are judged before a line of the plan is printed: a clone that lacks the history to judge one
    // refuses the whole run. A repo that is renamed first is judged in its renamed state: a scratch copy of the ledger
    // holds the files under their new names.
    let old_world = names.old_evidence();
    let pins = match migrate_pins::run_in(
        &repo,
        world.as_ref().map(migrate_names::Scratch::ledger_root),
        &old_world,
        false,
    ) {
        Err(migrate_pins::MigratePinsError::HistoryMissing(missing)) => {
            return crate::cli_error::refused("MIGRATION_CONFLICT", missing.to_string())
                .reason("HISTORY_MISSING")
                .hint(atip::Hint::text(migrate_pins::MissingHistory::HINT))
                .emit("canon migrate", json);
        }
        Err(e @ migrate_pins::MigratePinsError::History(_)) => {
            return preview_refusal(
                e.to_string(),
                "check that `git` runs in the repository (`git fsck`), then run `canon migrate` again; nothing was changed",
            )
            .emit("canon migrate", json);
        }
        pins => pins,
    };
    // The read-only compaction step after the file moves, judged on the same renamed state.
    let ledger_lines = match crate::ledger::migrate_lines(view, true) {
        Ok(lines) => lines,
        Err(e) => return e.emit("canon migrate", json),
    };
    let ledger_effects = match crate::ledger::migrate_effects(view) {
        Ok(effects) => effects,
        Err(e) => return e.emit("canon migrate", json),
    };
    let mut listed = effects(
        &repo,
        &plan,
        &progress,
        &names,
        &step,
        config != text,
        ledger_effects,
        pins.as_ref().ok(),
        index_changes,
    );
    listed.extend(briefs.effects());
    listed.extend(retired.effects());
    // 0.73: the policy after every step that needs no person, so that its approval holds none of them up. The rebuild of the
    // index is none: a corpus that is not clean plans it every time.
    if listed.iter().all(|effect| !acts_on_a_file(effect))
        && let Some(code) = crate::migrate_lint::run(
            &repo,
            mode,
            &relay_args,
            crate::migrate_lint::Beside {
                old_reviews: pins.as_ref().ok(),
                left: &briefs.kept_lines(),
            },
            json,
        )
    {
        return code;
    }
    print_plan(
        &repo,
        &plan,
        &progress,
        &names,
        &step,
        &briefs,
        &retired,
        config != text,
        index_changes,
        &mut log,
    );
    // What the plan read: canon.yaml and every path it moves, rewrites, renames or removes, by content (the files and the
    // trees under the directories it moves).
    let mut reads = safety::Reads::new()
        .path(&repo, "canon.yaml")
        .effect_paths(&repo, &listed);
    if !retired.row_keys().is_empty() {
        reads = reads.set("retired-rows", retired.row_keys());
    }
    let safe_plan = match safety::Plan::new("migrate", listed, reads) {
        Ok(plan) => plan,
        Err(e) => return e.emit("canon migrate", json),
    };
    // A commit that names no digest is of the plan this session was shown: it is looked up before any call names a digest.
    if let Err(e) = safe_plan.check_shown(mode) {
        return e.emit("canon migrate", json);
    }
    // A plan that re-binds an `Approved:` line or a review pin is the human's to commit.
    let mut relay = None;
    let mut quoted_from = None;
    if matches!(mode, Mode::Commit(_)) && (briefs.rebinds() || relay_args.via.is_some()) {
        let human_call = safe_plan.commit_command();
        let relay_call = format!(
            "{human_call} --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
        );
        let call = crate::relay::Call {
            via: relay_args.via.as_deref(),
            actor: relay_args.actor.as_deref(),
            approver: relay_args.approver.as_deref(),
            note: relay_args.note.as_deref(),
            relay_ref: relay_args.relay_ref.as_deref(),
        };
        match crate::relay::authorize("canon migrate", &human_call, &relay_call, &repo, call) {
            Ok(found) => {
                quoted_from = found
                    .as_ref()
                    .and_then(|_| crate::relay::quoted_from_of(&call));
                relay = found.map(|found| canon_model::ApprovalRelay {
                    approver: relay_args.approver.as_ref().map(|a| a.trim().to_string()),
                    answer: relay_args.note.as_ref().map(|n| n.trim().to_string()),
                    ..found
                });
            }
            Err(error) => return error.emit("canon migrate", json),
        }
    }
    let commit = match safe_plan.gate(mode) {
        Ok(commit) => commit,
        Err(e) => return e.emit("canon migrate", json),
    };
    if !commit {
        crate::legacy::warn_stale_guide(&repo);
        for line in ledger_lines {
            log.line(line);
        }
        match &pins {
            Ok(report) => {
                for line in report.lines(true) {
                    log.line(line);
                }
            }
            Err(e) => log.line(format!("canon migrate: could not check the reviews against their evidence ({e}); a run that applies the plan checks them again")),
        }
        if let Some(second_run) = second_run {
            log.line(second_run.line());
        }
        log.line(safe_plan.commit_hint());
        let report = MigrateReport {
            steps: log.into_lines(),
            policy: None,
            backup_dir: None,
            index_records_written: None,
            index: None,
            left_reviews: pins.map_or_default(|report| report.left),
            plan: safe_plan.preview(),
        };
        if json {
            crate::json_out::data_with_next(
                "migrate",
                &report,
                &safe_plan.next_step(
                    "the plan only lists what would change; applying it takes its planDigest",
                ),
            );
        }
        return 0;
    }
    let committed_plan = safe_plan.committed();

    // Every file the run rewrites or removes is copied first (D9), then the 0.27-era hooks, scripts and skill are rewritten.
    let mut backed_up = plan.legacy.backed_up();
    backed_up.extend(names.backed_up());
    if config != text {
        backed_up.push("canon.yaml".to_string());
    }
    if (!plan.gitignore.is_empty() || progress.replaces_gitignore_line())
        && !backed_up.iter().any(|path| path == ".gitignore")
    {
        backed_up.push(".gitignore".to_string());
    }
    // The backup directory, canon.yaml and .gitignore are what the run writes first: refused before any copy is made.
    let (backup_root, yaml_path, gitignore_path) = (
        repo.join(canon_model::paths::MIGRATE_BACKUP_DIR),
        repo.join("canon.yaml"),
        repo.join(".gitignore"),
    );
    let retired_targets = retired.targets(&repo);
    let progress_targets = progress.targets(&repo);
    let mut writes: Vec<&Path> = vec![&backup_root];
    writes.extend(retired_targets.iter().map(PathBuf::as_path));
    writes.extend(progress_targets.iter().map(PathBuf::as_path));
    if config != text {
        writes.push(&yaml_path);
    }
    if !plan.gitignore.is_empty() {
        writes.push(&gitignore_path);
    }
    if let Some(code) = crate::write_mode::refuse_unwritable(&writes, "canon migrate", json) {
        return code;
    }
    // The progress database is taken for the move before anything is written: another connection holding it open refuses the
    // run here (`STORAGE_UNAVAILABLE`), with nothing moved or copied.
    let original = match progress.original(&repo) {
        Ok(original) => original,
        Err(e) => return e.emit("canon migrate", json),
    };
    if let Err(e) = progress.take(&repo) {
        return e.emit("canon migrate", json);
    }
    let backup_path = match crate::legacy::backup(&repo, &backed_up) {
        Ok(dir) => dir,
        Err(e) => return crate::cli_error::refused(
            "WRITE_FAILED",
            format!("{e}; nothing was rewritten"),
        )
        .hint(atip::Hint::text(
            "check that .canon/ is writable and the disk has room, then run `canon migrate` again",
        ))
        .emit("canon migrate", json),
    };
    // Everything a step may touch is copied once more, whole, so `canon migrate-revert` can undo every step; a
    // repeat that only rebuilds the index leaves no snapshot (the newest one stays the one to revert).
    let snapshotted = safe_plan.effects().iter().any(acts_on_a_file);
    let resume = migrate_briefs::resume_backup(&repo);
    let backup_path = if resume.is_some() {
        resume.clone()
    } else if names.renames() || snapshotted {
        match migrate_names::backup_dir(&repo, backup_path) {
            Ok(dir) => Some(dir),
            Err(e) => return crate::cli_error::refused("WRITE_FAILED", format!("{e}; nothing was rewritten")).hint(atip::Hint::text("check that .canon/ is writable and the disk has room, then run `canon migrate` again")).emit("canon migrate", json),
        }
    } else {
        backup_path
    };
    if let Some(dir) = backup_path
        .as_ref()
        .filter(|_| snapshotted && resume.is_none())
    {
        let extra = snapshot_paths(&plan, &names);
        if let Err(e) = migrate_names::snapshot(&repo, dir, &migrate_names::scope(&repo, extra)) {
            return crate::cli_error::refused("WRITE_FAILED", format!("{e}; nothing was rewritten")).hint(atip::Hint::text("check that .canon/ is writable and the disk has room, then run `canon migrate` again")).emit("canon migrate", json);
        }
        let rekeyed = names.sqlite.as_ref().map_or(0, |rows| rows.rekeys.len());
        if let Err(e) = migrate_progress::backup(
            &repo,
            dir,
            &progress,
            original.as_ref(),
            retired.row_keys().len(),
            rekeyed,
        ) {
            return crate::cli_error::refused("WRITE_FAILED", format!("{e}; nothing was rewritten")).hint(atip::Hint::text("check that .canon/ is writable and the disk has room, then run `canon migrate` again")).emit("canon migrate", json);
        }
    }
    let backup_dir = backup_path.as_ref().map(|dir| {
        log.line(format!(
            "canon migrate: backed up {} file(s) it rewrites under {}/",
            backed_up.len(),
            canon_model::paths::MIGRATE_BACKUP_DIR
        ));
        rel(&repo, dir)
    });
    // The progress database moves before every other step: the steps after it write `.canon/progress.db`.
    if let Err(e) = progress.apply(&repo) {
        return e.emit("canon migrate", json);
    }
    if let Some(line) = progress.done_line() {
        log.line(line);
    }
    // The renaming comes before every other step after it; one that fails reverts itself.
    if let Some(dir) = backup_path.as_ref().filter(|_| names.renames()) {
        if let Err(e) = migrate_names::apply(&repo, &names, dir, git) {
            return stopped("STOPPED", e, "fix what the message names, then run `canon migrate` again; the originals are in .canon/migrate-backup/").emit("canon migrate", json);
        }
        log.line(format!("canon migrate: renamed {} record file(s) to the 0.30 rule (kind=<kind>/<components>_<digest8>.json)", names.moves.len()));
    }
    if let Some(dir) = backup_path.as_ref() {
        if let Err(e) =
            migrate_briefs::apply(&repo, &briefs, dir, relay.as_ref(), quoted_from.as_ref())
        {
            return stopped("STOPPED", format!("{e}; running `canon migrate` again finishes the rest"), "fix what the message names, then run `canon migrate` again; the originals are in .canon/migrate-backup/")
                .emit("canon migrate", json);
        }
        if briefs.writes() {
            log.line(format!(
                "canon migrate: rewrote {} brief(s) to the 0.31 format{}",
                briefs.briefs.len(),
                if briefs.rebinds() {
                    format!(
                        " and re-bound {} `Approved:` line(s) and {} review pin(s)",
                        briefs
                            .briefs
                            .iter()
                            .filter(|b| b.rebinds_approval())
                            .count(),
                        briefs.reviews.len()
                    )
                } else {
                    String::new()
                }
            ));
        }
    }
    if let Err(e) = plan.legacy.apply(&repo) {
        return stopped("STOPPED", format!("{e}; running `canon migrate` again finishes the rest"), "fix what the message names, then run `canon migrate` again; the originals are in .canon/migrate-backup/").emit("canon migrate", json);
    }
    for effect in plan.legacy.effects() {
        log.line(format!("canon migrate:{}", safety::effect_line(&effect)));
    }
    for note in plan.legacy.notes() {
        log.line(format!("canon migrate: {note}"));
    }

    if !retired.is_empty() {
        if let Err(e) = retired.apply(&repo) {
            return stopped("STOPPED", format!("{e}; running `canon migrate` again finishes the rest, and `canon migrate-revert` restores what this run deleted"), "fix what the message names, then run `canon migrate` again; the originals are in .canon/migrate-backup/").emit("canon migrate", json);
        }
        log.line(retired.done_line());
    }
    let applied = apply(&repo, &plan, git, &mut log);
    let written = render_config(&renamed_config, &plan, applied.roots)
        .map_err(|e| format!("could not rewrite canon.yaml: {e}"))
        .and_then(|config| {
            if config == text {
                Ok(())
            } else {
                canon_store::write_atomic(&canon_yaml, config.as_bytes())
                    .map_err(|e| format!("failed to write {}: {e}", canon_yaml.display()))
            }
        });
    if let Err(e) = written {
        return stopped("STOPPED", format!("{e}; canon.yaml is unchanged, and running `canon migrate` again finishes what this run started"), "fix what the message names, then run `canon migrate` again; canon.yaml is unchanged").emit("canon migrate", json);
    }
    if config != text && applied.error.is_none() {
        log.line("canon migrate: rewrote canon.yaml");
    }
    if let Some(e) = applied.error {
        return stopped("STOPPED", format!("{e}; what moved is recorded in canon.yaml, so running `canon migrate` again finishes the rest"), "run `canon migrate` again; it finishes the rest").emit("canon migrate", json);
    }
    // the progress database's line is replaced in place before the lines the repository lacks are added
    if let Err(e) = progress.apply_gitignore(&repo) {
        return e.emit("canon migrate", json);
    }
    match crate::init::scaffold_gitignore(&repo) {
        Ok(added) if !added.is_empty() => log.line(format!(
            "canon migrate: added to .gitignore: {}",
            added.join(", ")
        )),
        Ok(_) => {}
        Err(e) => {
            return crate::cli_error::refused(
                "WRITE_FAILED",
                format!("failed to update .gitignore: {e}"),
            )
            .hint(atip::Hint::text(
                "check that the path is writable and the disk has room, then run the command again",
            ))
            .emit("canon migrate", json);
        }
    }
    if plan.lfs_attributes {
        match canon_gate::artifact_store::ensure_lfs_attributes(&repo) {
            Ok(true) => log.line(
                "canon migrate: wrote .canon/artifacts/.gitattributes (the git LFS filter line)",
            ),
            Ok(false) => {}
            Err(e) => {
                return stopped(
                    "STOPPED",
                    format!("failed to write .canon/artifacts/.gitattributes: {e}"),
                    "check that .canon/artifacts is writable, then run `canon migrate` again",
                )
                .emit("canon migrate", json);
            }
        }
    }
    if plan.record_attributes {
        match canon_store::evidence_files::ensure_attributes(&repo) {
            Ok(true) => log.line(format!(
                "canon migrate: added to {}: {}",
                paths::RECORD_ATTRIBUTES_FILE,
                paths::RECORD_ATTRIBUTES_LINE
            )),
            Ok(false) => {}
            Err(e) => {
                return stopped(
                    "STOPPED",
                    format!("failed to write {}: {e}", paths::RECORD_ATTRIBUTES_FILE),
                    "check that .canon is writable, then run `canon migrate` again",
                )
                .emit("canon migrate", json);
            }
        }
    }
    if git {
        let tracked = tracked_index_files(&repo);
        if tracked > 0 {
            log.line(format!(
                "canon migrate: note — {tracked} scenario index file(s) under {} are tracked in git; the index is derived and now ignored, so `git rm -r --cached {}` stops tracking them",
                paths::SCENARIO_INDEX_GITIGNORE,
                paths::SCENARIO_INDEX_GITIGNORE
            ));
        }
    }
    match crate::ledger::migrate_lines(&repo, false) {
        Ok(lines) => {
            for line in lines {
                log.line(line);
            }
        }
        Err(e) => {
            return stopped("STOPPED", format!("{}; what moved is in the archive, so running `canon migrate` again finishes the rest", e.message()), "run `canon ledger compact` (or `canon migrate`) again; it finishes the rest")
                .emit("canon migrate", json);
        }
    }
    // A run that wrote something, or that finished a stopped one in its backup (whose plan may have nothing left but
    // the index), seals the backup.
    rebuild_index(
        &repo,
        log,
        committed_plan,
        backup_dir,
        snapshotted || resume.is_some(),
        &old_world,
        second_run,
        json,
    )
}

/// What a second `canon migrate` does after a run of the earlier-format steps (0.60.1 #314).
#[derive(Debug, Clone, Copy)]
pub(crate) enum SecondRun {
    /// `.canon/format` does not say that the records have the format of 0.58. Judged by the marker alone, because the earlier
    /// steps move and rename the files a scan would read. Files laid out as before 0.63.1 are never left here: with records of
    /// 0.58 they are moved first.
    Ledger,
    /// The policy has keys that move into `lint` (0.73).
    Policy,
}

impl SecondRun {
    fn follows(repo: &Path) -> Option<Self> {
        let marker = crate::migrate_058b::read_format_marker(repo);
        if !crate::migrate_layout::records_are_current(marker.as_deref()) {
            Some(Self::Ledger)
        } else if crate::migrate_lint::waits(repo) {
            Some(Self::Policy)
        } else {
            None
        }
    }

    /// The step line of the run before it.
    pub(crate) fn line(self) -> String {
        let does = match self {
            Self::Ledger => format!(
                "it migrates the ledger to format {} when it needs it",
                paths::FORMAT_VERSION
            ),
            Self::Policy => {
                "it moves the old keys of the policy into `lint`, which a person approves"
                    .to_string()
            }
        };
        format!("canon migrate: after this plan is committed, run `canon migrate` again; {does}")
    }

    /// `meta.next` after a committed run that did the earlier-format steps: `canon migrate` again.
    pub(crate) fn next(self) -> crate::next::After {
        run_again(match self {
            Self::Ledger => {
                "the earlier-format steps are done; a second `canon migrate` previews the ledger stage"
            }
            Self::Policy => {
                "the earlier-format steps are done; a second `canon migrate` previews the move of the policy"
            }
        })
    }
}

/// `meta.next` after a committed run that another one follows, and why.
pub(crate) fn run_again(why: &str) -> crate::next::After {
    crate::next::After::fixed(vec![crate::status::NextStep {
        command: "canon migrate".to_string(),
        why: why.to_string(),
        actor: crate::status::StepActor::Agent,
        role: Some(crate::role::Role::Orchestrator),
    }])
}

/// Whether `effect` writes, moves or deletes: a `keep` names what stays, and the index is rebuilt from the records.
fn acts_on_a_file(effect: &safety::Effect) -> bool {
    effect.action != "rebuild" && effect.action != "keep"
}
