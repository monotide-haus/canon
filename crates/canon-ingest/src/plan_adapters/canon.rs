//! The `PlanAdapter` for canon's own plan source, `.canon/changes/`
//! (0.17 D2): one `<slug>/` directory per change, holding `brief.md`
//! (the brief's sections; the human's `Approved:` line lives there) and
//! `tasks.md` (the task-row grammar). `canon changes create` writes it,
//! and every plan reader reads it with no `plans:` entry
//! ([`crate::plan_registry::native`]).
//!
//! The change-dir grammar is the engine's ([`super::change_dir`]): the
//! brief is `brief.md`, the source root is always the changes dir
//! itself, and a `brief.md` whose `Source:` line, in a paragraph of its
//! own ([`crate::contract::source_of`]), is one path of the repository
//! is not a change. That file is the canon brief of a change imported
//! from an external plan (0.17 D3): it points at the external document
//! and holds the approval, while the change itself, its summary and its
//! tasks come from that external source. Such a directory is invisible
//! here, so the external source keeps owning the change id;
//! [`left_to_external_plans`] names it. A `Source:` line that says
//! anything else is a note on where the change comes from (0.69, #451):
//! that brief is read like every brief.
//!
//! Every record this dialect emits carries the actor
//! `canon-plan-import-canon`: a `Change` with that actor was written by
//! canon (`canon changes create`), never by an external plan.

use std::path::{Path, PathBuf};

use canon_model::ids::{ChangeId, TaskId};
use serde::Serialize;

use super::change_dir::{self, ChangeDirLayout};
use crate::plan_adapter::{
    PlanAdapter, PlanParseOutcome, PlanSourceConfig, PlanSourceHandle, resolve_path_source,
};
use crate::plan_registry::NATIVE_DIALECT;
use crate::plan_writeback::{FlipDocOutcome, PlanTaskLocation, PlanWriteBack, WriteBackError};

/// Canon's own change-dir layout (module doc).
const CANON_LAYOUT: ChangeDirLayout = ChangeDirLayout {
    brief: "brief.md",
    missing_brief: "missing-brief-md",
    actor: "canon-plan-import-canon",
    pointer_briefs: true,
};

#[derive(Debug)]
pub struct CanonPlanAdapter;

/// A brief of `.canon/changes` that is left to an external plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LeftBrief {
    /// The change the brief is of: the name of its directory.
    pub change: String,
    /// The brief, relative to the repository.
    pub brief: String,
    /// The path its `Source:` line names.
    pub plan: String,
    /// `false` when nothing is at `plan`: the plan was moved or removed, or the path is wrong.
    pub plan_exists: bool,
}

/// Every brief under `changes`, the repository's `.canon/changes`, that is left to an external plan, archived ones too, in
/// path order.
pub fn left_to_external_plans(changes: &Path) -> Vec<LeftBrief> {
    change_dir::pointer_dirs(&CANON_LAYOUT, changes)
        .into_iter()
        .map(|(dir, pointer)| left_brief_of(changes, &dir, pointer))
        .collect()
}

/// The brief of `change_id` under `changes` when it is left to an external plan.
pub fn left_brief(changes: &Path, change_id: &ChangeId) -> Option<LeftBrief> {
    let repo = change_dir::repo_of(changes);
    [changes.to_path_buf(), changes.join("archive")]
        .iter()
        .map(|parent| change_dir::change_dir(parent, change_id))
        .find_map(|dir| {
            change_dir::pointer_in(&CANON_LAYOUT, repo, &dir)
                .map(|pointer| left_brief_of(changes, &dir, pointer))
        })
}

fn left_brief_of(changes: &Path, dir: &Path, pointer: change_dir::PlanPointer) -> LeftBrief {
    let brief = dir.join(CANON_LAYOUT.brief);
    let repo = change_dir::repo_of(changes);
    LeftBrief {
        change: dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        brief: brief
            .strip_prefix(repo)
            .unwrap_or(&brief)
            .to_string_lossy()
            .into_owned(),
        plan: pointer.path,
        plan_exists: pointer.exists,
    }
}

impl PlanAdapter for CanonPlanAdapter {
    fn dialect_id(&self) -> &'static str {
        NATIVE_DIALECT
    }

    fn parse_version(&self) -> u32 {
        1
    }

    fn resolve_source(&self, config: &PlanSourceConfig) -> Option<PlanSourceHandle> {
        resolve_path_source(&config.root)
    }

    fn parse(&self, source: &PlanSourceHandle) -> PlanParseOutcome {
        let PlanSourceHandle::Path(root) = source;
        change_dir::parse_root(&CANON_LAYOUT, root)
    }

    fn source_files(&self, source: &PlanSourceHandle) -> Vec<PathBuf> {
        let PlanSourceHandle::Path(root) = source;
        change_dir::layout_source_files(&CANON_LAYOUT, root)
    }

    fn parse_change(&self, source: &PlanSourceHandle, change_id: &ChangeId) -> PlanParseOutcome {
        let PlanSourceHandle::Path(root) = source;
        change_dir::parse_one(&CANON_LAYOUT, root, change_id)
    }
}

/// `canon tasks done` flips a row of `.canon/changes/<change>/tasks.md`.
impl PlanWriteBack for CanonPlanAdapter {
    fn locate_task(&self, root: &Path, task_id: &TaskId) -> Option<PlanTaskLocation> {
        change_dir::locate(&CANON_LAYOUT, root, task_id)
    }

    fn flip_task(
        &self,
        document: &str,
        task_id: &TaskId,
        evidence_note: &str,
    ) -> Result<FlipDocOutcome, WriteBackError> {
        change_dir::flip(document, task_id, evidence_note)
    }

    fn typed_atoms_path(&self, root: &Path, change_id: &ChangeId) -> Option<PathBuf> {
        Some(change_dir::change_dir(root, change_id).join("tasks.vocab.yaml"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use canon_model::records::{ChangeStatus, TaskStatus};

    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn parse(root: &Path) -> PlanParseOutcome {
        CanonPlanAdapter.parse(&PlanSourceHandle::Path(root.to_path_buf()))
    }

    #[test]
    fn a_change_dir_imports_from_brief_md_with_canon_provenance() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "add-login/brief.md",
            "# Add login\n\n## Why\n\nUsers sign in.\n",
        );
        write(
            tmp.path(),
            "add-login/tasks.md",
            "# Tasks\n\n- [x] 1 Write the scenarios\n- [ ] 2 Implement\n",
        );
        let outcome = parse(tmp.path());
        assert!(outcome.malformed.is_empty(), "{:?}", outcome.malformed);
        let change = &outcome.changes[0];
        assert_eq!(change.change_id.as_str(), "add-login");
        assert_eq!(change.summary, "Users sign in.");
        assert_eq!(change.status, ChangeStatus::InProgress);
        assert_eq!(change.envelope.actor.agent_id, "canon-plan-import-canon");
        let statuses: Vec<_> = outcome
            .tasks
            .iter()
            .map(|t| (t.task_id.as_str().to_string(), t.status))
            .collect();
        assert_eq!(
            statuses,
            vec![
                ("add-login#1".to_string(), TaskStatus::Done),
                ("add-login#2".to_string(), TaskStatus::Open)
            ]
        );
        assert!(
            outcome
                .tasks
                .iter()
                .all(|t| t.envelope.actor.agent_id == "canon-plan-import-canon")
        );
    }

    #[test]
    fn a_pointer_brief_is_not_a_change_and_locates_no_task() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "ext-change/brief.md",
            "# Brief\n\nSource: docs/superpowers/plans/ext-change.md\n\nApproved: ana 2026-10-12 — \"go\"\n",
        );
        write(tmp.path(), "ext-change/tasks.md", "- [ ] 1 Stray row\n");
        write(
            tmp.path(),
            "own/brief.md",
            "## Why\n\nOwn.\n<!-- Source: not a pointer, it is commented out -->\n",
        );
        let outcome = parse(tmp.path());
        let ids: Vec<&str> = outcome
            .changes
            .iter()
            .map(|c| c.change_id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["own"],
            "the pointer brief's dir is invisible; a commented `Source:` is not one"
        );
        assert!(outcome.malformed.is_empty());
        let task = TaskId::parse("ext-change#1").unwrap();
        assert!(CanonPlanAdapter.locate_task(tmp.path(), &task).is_none());
        let files =
            CanonPlanAdapter.source_files(&PlanSourceHandle::Path(tmp.path().to_path_buf()));
        assert_eq!(files, vec![tmp.path().join("own/brief.md")]);
    }

    #[test]
    fn a_source_line_inside_a_paragraph_makes_no_pointer_and_one_alone_in_a_section_does() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "wrapped/brief.md",
            "# Brief\n\nThe rows come from the\nSource: column.\n",
        );
        write(
            tmp.path(),
            "sectioned/brief.md",
            "## Why\n\nSource: docs/plans/later.md\n",
        );
        write(
            tmp.path(),
            "pointer/brief.md",
            "# Brief\nSource: docs/plans/pointer.md\n\n## Why\n\nExternal.\n",
        );
        let outcome = parse(tmp.path());
        let ids: Vec<&str> = outcome
            .changes
            .iter()
            .map(|c| c.change_id.as_str())
            .collect();
        assert_eq!(ids, vec!["wrapped"]);
    }

    /// ingest.plans.15 and .16: only a line that is one path of the repository is a pointer.
    #[test]
    fn only_a_source_line_that_is_a_path_of_the_repository_makes_a_pointer() {
        let repo = tempfile::tempdir().unwrap();
        let changes = repo.path().join(".canon/changes");
        write(repo.path(), "docs/plans/here.md", "# Plan\n");
        write(repo.path(), "tickets/7", "seven\n");
        for (slug, source) in [
            ("bare", "docs/plans/here.md"),
            ("quoted", "`docs/plans/here.md`."),
            ("linked", "[the plan](docs/plans/here.md)"),
            ("folder", "docs/plans"),
            ("any-file", "tickets/7"),
            ("moved", "docs/plans/gone.md"),
            ("note", "a note in our tracker"),
            ("issue", "acme/shop#12."),
            ("sentence", "issue 7; [Login](docs/plans/here.md)."),
            ("section", "[Login](docs/plans/here.md#login)"),
            ("url", "https://example.com/plan.md"),
            ("outside", "../elsewhere/plan.md"),
            ("no-such-folder", "tickets/8"),
        ] {
            write(
                &changes,
                &format!("{slug}/brief.md"),
                &format!("# T\n\nSource: {source}\n\n## Intent\n\nDo it.\n"),
            );
        }
        let read: Vec<String> = parse(&changes)
            .changes
            .iter()
            .map(|change| change.change_id.as_str().to_string())
            .collect();
        assert_eq!(
            read,
            [
                "issue",
                "no-such-folder",
                "note",
                "outside",
                "section",
                "sentence",
                "url"
            ]
        );
        let left: Vec<(String, bool)> = left_to_external_plans(&changes)
            .into_iter()
            .map(|brief| (brief.change, brief.plan_exists))
            .collect();
        let expected = [
            ("any-file", true),
            ("bare", true),
            ("folder", true),
            ("linked", true),
            ("moved", false),
            ("quoted", true),
        ]
        .map(|(change, exists)| (change.to_string(), exists));
        assert_eq!(left, expected);
    }

    #[test]
    fn a_dir_without_brief_md_is_named_malformed() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "half/proposal.md", "## Why\n\nWrong file.\n");
        let outcome = parse(tmp.path());
        assert!(outcome.changes.is_empty());
        assert_eq!(outcome.malformed[0].reason, "missing-brief-md");
        assert_eq!(outcome.malformed[0].path, "half");
    }

    #[test]
    fn gate_task_locates_and_flips_a_canon_tasks_md_row() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "add-login/brief.md", "## Why\n\nx\n");
        write(tmp.path(), "add-login/tasks.md", "- [ ] 1 Implement\n");
        let task = TaskId::parse("add-login#1").unwrap();
        let located = CanonPlanAdapter
            .locate_task(tmp.path(), &task)
            .expect("located");
        assert_eq!(located.document_path, tmp.path().join("add-login/tasks.md"));
        let flipped = CanonPlanAdapter
            .flip_task("- [ ] 1 Implement\n", &task, "evidence ok")
            .unwrap();
        assert!(flipped.flipped);
        assert!(
            flipped.document.starts_with("- [x] 1 Implement"),
            "{}",
            flipped.document
        );
    }
}
