//! The effects a `canon migrate` plan lists.

use std::fs;
use std::path::Path;

use super::preview::rel;
use super::Plan;
use crate::migrate_names;
use crate::migrate_pins;
use crate::migrate_progress;
use crate::migrate_storage;
use crate::safety::Effect;

/// What `plan` and the ledger and review steps would do, as plan effects
/// (`canon.yaml` is one `rewrite`; the files it moves are listed one by one).
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one part of the migration plan that the step prints or lists"
)]
pub(crate) fn effects(
    repo: &Path,
    plan: &Plan,
    progress: &migrate_progress::Step,
    names: &migrate_names::Plan,
    storage: &migrate_storage::Step,
    config_changes: bool,
    ledger: Vec<Effect>,
    pins: Option<&migrate_pins::Report>,
    index_changes: bool,
) -> Vec<Effect> {
    // The progress database moves first, then the renaming, as they run (0.51 F9, 0.30 `ledger-naming`).
    let mut out = progress.effects();
    out.extend(names.effects());
    for root in &plan.roots {
        if let Some(from) = &root.from {
            out.push(
                Effect::path("move", rel(repo, from)).detail(format!("to {}", rel(repo, &root.to))),
            );
        }
    }
    if config_changes {
        let rewrite = Effect::path("rewrite", "canon.yaml");
        out.push(match storage_detail(storage) {
            Some(detail) => rewrite.detail(detail),
            None => rewrite,
        });
    }
    for line in &plan.comments {
        out.push(Effect::path("rewrite", "canon.yaml").detail(line.describe()));
    }
    if !plan.gitignore.is_empty() {
        out.push(
            Effect::path("rewrite", ".gitignore")
                .detail(format!("add {}", plan.gitignore.join(", "))),
        );
    }
    if plan.lfs_attributes {
        out.push(
            Effect::path("write", ".canon/artifacts/.gitattributes")
                .detail("the git LFS filter line for the evidence blobs"),
        );
    }
    if plan.record_attributes {
        out.push(crate::migrate_layout::attributes_effect());
    }
    out.extend(plan.legacy.effects());
    out.extend(ledger);
    if let Some(pins) = pins {
        for rewrite in &pins.rewrites {
            let effect = Effect::path(
                "rewrite",
                rewrite.from.clone().unwrap_or_else(|| rewrite.to.clone()),
            );
            out.push(match &rewrite.from {
                Some(from) if *from != rewrite.to => effect.detail(format!(
                    "{} pinned to its evidence, filed as {}",
                    rewrite.kind.as_str(),
                    rewrite.to
                )),
                _ => effect.detail(format!("{} pinned to its evidence", rewrite.kind.as_str())),
            });
        }
    }
    let mut backed_up = plan.legacy.backed_up();
    backed_up.extend(names.backed_up());
    if config_changes {
        backed_up.push("canon.yaml".to_string());
    }
    if (!plan.gitignore.is_empty() || progress.replaces_gitignore_line())
        && !backed_up.iter().any(|path| path == ".gitignore")
    {
        backed_up.push(".gitignore".to_string());
    }
    let copies = backed_up
        .iter()
        .filter(|path| fs::symlink_metadata(repo.join(path)).is_ok_and(|meta| meta.is_file()))
        .count();
    if copies > 0 {
        out.push(
            Effect::path(
                "write",
                format!("{}/", canon_model::paths::MIGRATE_BACKUP_DIR),
            )
            .detail(format!("copies of the {copies} file(s) it rewrites")),
        );
    }
    if index_changes {
        out.push(Effect::record("rebuild", "scenario index"));
    }
    out
}

/// What the storage step does to `canon.yaml`, as an effect's detail; `None` when it does nothing.
pub(crate) fn storage_detail(step: &migrate_storage::Step) -> Option<String> {
    if step.is_empty() {
        return None;
    }
    let removed = step
        .removed
        .iter()
        .map(|block| format!("{} ({})", block.key, block.lines()))
        .collect::<Vec<_>>()
        .join(", ");
    Some(if step.writes_storage {
        format!("delete {removed}; write `storage:` (mode: local, attachments: git)")
    } else {
        format!("delete {removed}")
    })
}

/// Whether the index rebuild has anything to do: the plan moves a spec root
/// (the rebuild then reads another corpus), or a full sync of the
/// repo as it is now would write a record or find the corpus unclean. A
/// repo that is migrated and indexed has nothing to rebuild.
pub(crate) fn index_changes(repo: &Path, plan: &Plan, names: &migrate_names::Plan) -> bool {
    names.renames()
        || !plan.roots.is_empty()
        || crate::inventory::preview_sync(repo, None).map_or(true, |outcome| {
            !outcome.is_clean() || outcome.total_written() > 0
        })
}
