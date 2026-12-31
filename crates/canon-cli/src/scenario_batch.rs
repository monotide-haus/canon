//! A batch of `scenarios retire` or `scenarios supersede` on the records of a folder is written whole or not at all (#468).
//!
//! The process that runs the elements ([`crate::input::serve_batch`]) is told what the batch closes and runs each element
//! twice: first judged, when nothing is written and what it would record is kept for the elements after it, then, when every
//! element passed, written. It holds the repository write lock of each repository from the first judgement to its last write.
//! A canon server is sent one element after another, and judges each alone.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use canon_model::{ProjectId, ScenarioId, ScenarioState};
use serde::{Deserialize, Serialize};

use crate::cli::{Cli, Command, ScenarioCommand};
use crate::cli_error::CliError;
use crate::write_lock::{Hold, canonical_root};

/// What one element of a batch closes.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Closing {
    /// The repository as the file system names it, however the element spells it.
    pub(crate) root: PathBuf,
    /// The spec root the element names; without one it is the only root that knows the scenario.
    pub(crate) project: Option<ProjectId>,
    pub(crate) scenario: ScenarioId,
    pub(crate) preview: bool,
}

impl Closing {
    /// What the call `cli` closes; `None` for another command than `scenarios retire` and `scenarios supersede`.
    pub(crate) fn of(cli: &Cli) -> Option<Closing> {
        let Command::Scenario { action } = &cli.command else {
            return None;
        };
        let (repo, project, scenario, preview) = match action {
            ScenarioCommand::Retire(args) => (
                &args.repo,
                &args.project_id,
                &args.scenario_id,
                args.dry_run.dry_run,
            ),
            ScenarioCommand::Supersede(args) => (
                &args.repo,
                &args.project_id,
                &args.scenario_id,
                args.dry_run.dry_run,
            ),
            ScenarioCommand::Amend(args) => (
                &args.repo,
                &args.project_id,
                &args.scenario_id,
                args.dry_run.dry_run,
            ),
            ScenarioCommand::New(_) => return None,
        };
        Some(Closing {
            root: canonical_root(&crate::context::resolve_repo_root(repo)),
            project: project.clone(),
            scenario: scenario.clone(),
            preview,
        })
    }
}

/// What the process that runs the elements is told before a pass over them.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Pass {
    /// Every element is judged and nothing is written.
    pub(crate) judging: bool,
    pub(crate) closing: Vec<Closing>,
}

impl Pass {
    /// Whether every element is a preview, so the batch writes nothing and its judgement is its answer.
    pub(crate) fn is_preview(&self) -> bool {
        self.closing.iter().all(|element| element.preview)
    }
}

struct Running {
    pass: Pass,
    /// What the elements judged so far would record, which the ones after them are judged against.
    judged: Vec<(PathBuf, ScenarioState)>,
    locks: Vec<Hold>,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
}

/// Starts `pass`. The locks a pass before it took stay held.
pub(crate) fn enter(pass: Pass) {
    RUNNING.with_borrow_mut(|running| {
        let locks = running.take().map_or_default(|before| before.locks);
        *running = Some(Running {
            pass,
            judged: Vec::new(),
            locks,
        });
    });
}

/// Ends a batch that was refused: its locks go, and with them what taking them made.
pub(crate) fn abandon() {
    if let Some(running) = RUNNING.take() {
        for lock in running.locks {
            lock.leave_no_trace();
        }
    }
}

/// Whether the element that runs is only judged.
pub(crate) fn judging() -> bool {
    RUNNING.with_borrow(|running| running.as_ref().is_some_and(|running| running.pass.judging))
}

/// Takes the write lock of `root` for the rest of a batch that writes, before its first element reads a record.
pub(crate) fn hold(root: &Path) -> Result<(), CliError> {
    RUNNING.with_borrow_mut(|running| {
        let Some(running) = running
            .as_mut()
            .filter(|running| running.pass.judging && !running.pass.is_preview())
        else {
            return Ok(());
        };
        running.locks.push(crate::write_lock::hold(root)?);
        Ok(())
    })
}

/// What the elements judged before this one would record in `root`.
pub(crate) fn judged(root: &Path) -> Vec<ScenarioState> {
    let root = canonical_root(root);
    RUNNING.with_borrow(|running| {
        running
            .iter()
            .flat_map(|running| &running.judged)
            .filter(|(of, _)| *of == root)
            .map(|(_, state)| state.clone())
            .collect()
    })
}

/// Keeps what a judged element would record. A preview among elements that write records nothing for the others.
pub(crate) fn note(root: &Path, state: &ScenarioState, preview: bool) {
    RUNNING.with_borrow_mut(|running| {
        if let Some(running) = running
            .as_mut()
            .filter(|running| running.pass.judging && (!preview || running.pass.is_preview()))
        {
            running.judged.push((canonical_root(root), state.clone()));
        }
    });
}

/// The scenarios of the spec root `project` of `root` the batch closes. A preview among elements that write closes none.
pub(crate) fn closes(root: &Path, project: &ProjectId) -> Vec<ScenarioId> {
    let root = canonical_root(root);
    RUNNING.with_borrow(|running| {
        let Some(running) = running else {
            return Vec::new();
        };
        let preview = running.pass.is_preview();
        running
            .pass
            .closing
            .iter()
            .filter(|element| {
                element.root == root
                    && (preview || !element.preview)
                    && element
                        .project
                        .as_ref()
                        .is_none_or(|named| named == project)
            })
            .map(|element| element.scenario.clone())
            .collect()
    })
}
