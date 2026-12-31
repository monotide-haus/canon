//! Writing the plan of `canon migrate` for a person.

use std::path::Path;

use super::Plan;
use super::RootConfigEdit;
use super::effects::storage_detail;
use crate::migrate_briefs;
use crate::migrate_names;
use crate::migrate_progress;
use crate::migrate_retired;
use crate::migrate_storage;
use crate::safety;

pub(crate) fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The 0.30 renaming's lines of the plan.
fn print_names(names: &migrate_names::Plan, log: &mut crate::json_out::Log) {
    if names.renames() {
        log.line(format!(
            "canon migrate: plan: rename {} record file(s) to the 0.30 rule (`kind=<kind>/<components>_<digest8>.json`; evidence is `kind=evidence`, its body's kind value and digest change), before any other step",
            names.moves.len()
        ));
        let old = names.moves.iter().filter(|m| m.evidence.is_some()).count();
        if old > 0 {
            log.line(format!("canon migrate: plan: record the 0.29 key, 12-hex digest and body of each of the {old} evidence file(s) first; the pre-0.23 review pins are judged against that record"));
        }
        if let Some(rows) = &names.sqlite {
            log.line(format!(
                "canon migrate: plan: re-key {} sqlite row(s)",
                rows.rekeys.len()
            ));
        }
    }
    if !names.gitignore_lines.is_empty() {
        log.line(
            "canon migrate: plan: .gitignore: `kind=evidence_record` becomes `kind=evidence`"
                .to_string(),
        );
    }
}

/// The storage step's lines of the plan.
fn print_storage(step: &migrate_storage::Step, log: &mut crate::json_out::Log) {
    if let Some(detail) = storage_detail(step) {
        log.line(format!("canon migrate: plan: canon.yaml: {detail}"));
    }
    for item in &step.not_carried {
        log.line(format!("canon migrate: note: {}", item.message));
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one part of the migration plan that the step prints or lists"
)]
pub(crate) fn print_plan(
    repo: &Path,
    plan: &Plan,
    progress: &migrate_progress::Step,
    names: &migrate_names::Plan,
    storage: &migrate_storage::Step,
    briefs: &migrate_briefs::Plan,
    retired: &migrate_retired::Plan,
    config_changes: bool,
    index_changes: bool,
    log: &mut crate::json_out::Log,
) {
    for line in progress.lines() {
        log.line(line);
    }
    for line in briefs.lines() {
        log.line(line);
    }
    print_names(names, log);
    print_storage(storage, log);
    for line in retired.lines() {
        log.line(line);
    }
    let names_work = !progress.is_empty()
        || names.renames()
        || !names.gitignore_lines.is_empty()
        || !storage.is_empty()
        || !retired.is_empty();
    if !plan.changes_files() {
        if !names_work && !briefs.writes() {
            log.line("canon migrate: nothing to migrate; the repo is on the 0.17 layout, the 0.30 names and the `storage:` setting");
        }
        if index_changes {
            log.line("canon migrate: plan: rebuild the scenario index (full sync)");
        }
        return;
    }
    log.line("canon migrate: plan:");
    for root in &plan.roots {
        let config = match &root.config {
            Some(RootConfigEdit::Entry {
                new_root,
                former,
                explicit_root: true,
                ..
            }) => format!("; canon.yaml root: {new_root}, former_roots: [{former}]"),
            Some(RootConfigEdit::Entry {
                former,
                explicit_root: false,
                ..
            }) => format!("; canon.yaml former_roots: [{former}]"),
            Some(RootConfigEdit::Section { new_root, former }) => format!(
                "; canon.yaml gains specs.roots: id root, root: {new_root}, former_roots: [{former}]"
            ),
            None => String::new(),
        };
        match &root.from {
            Some(from) => log.line(format!("  move {} -> {} (spec root `{}`{config})", rel(repo, from), rel(repo, &root.to), root.id)),
            None => log.line(format!("  spec root `{}` is already at {} (an earlier run stopped before writing canon.yaml){config}", root.id, rel(repo, &root.to))),
        }
    }
    for line in &plan.comments {
        log.line(match line.new {
            Some(new) => format!(
                "  canon.yaml line {}: `{}` -> `{}` (a scaffold comment an earlier `canon init` wrote)",
                line.line,
                line.old.trim_start(),
                new.trim_start()
            ),
            None => format!(
                "  canon.yaml line {}: `{}` is removed (a scaffold comment an earlier `canon init` wrote)",
                line.line,
                line.old.trim_start()
            ),
        });
    }
    if let Some(providers) = &plan.providers {
        log.line(format!(
            "  canon.yaml: skills.providers: [{}] (from the install lock)",
            providers
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !plan.gitignore.is_empty() {
        log.line(format!("  .gitignore: add {}", plan.gitignore.join(", ")));
    }
    if plan.record_attributes {
        log.line(safety::effect_line(
            &crate::migrate_layout::attributes_effect(),
        ));
    }
    for effect in plan.legacy.effects() {
        log.line(safety::effect_line(&effect));
    }
    for note in plan.legacy.notes() {
        log.line(format!("  {note}"));
    }
    if config_changes {
        log.line("  canon.yaml: every other byte kept");
    }
    if index_changes {
        log.line("  rebuild the scenario index (full sync)");
    }
}
