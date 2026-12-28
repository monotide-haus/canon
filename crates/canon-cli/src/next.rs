//! What to do after a successful write (0.21 D2).
//!
//! A write command that succeeds names the next step itself, so the agent
//! does not call `canon status` only to learn it. The steps are
//! [`crate::status`]'s own: the same engine, run on the state after the
//! write, then narrowed to what the write touched ([`Scope`]). Nothing is
//! re-derived here, so a write and `canon status` cannot disagree about
//! the next step. canon never runs a step; `actor: human` marks the ones
//! only a human takes.
//!
//! JSON mode puts them in `meta.next` as steps `{operation, arguments, reason, x-canon}` (ATIP-0021 1.1), at most
//! [`NEXT_LIMIT`] (`data.nextOmitted` counts the rest): the engine says a step as the canon command line a person types,
//! and [`step_of`] reads it back through the command tree into the operation and the input document it gives, so a
//! step is the request that command line makes and runs as it stands. `x-canon` carries who takes the step (`actor`,
//! `role`). A step that still holds a `<placeholder>` for a value only the agent knows is not in `meta.next` (the guidance
//! is the error's `hint` or the report's text), and neither is a step that is not a canon command line. Human mode ends
//! with one `next: <command> — <why>` line and `(+N more)`.
//! With a declared role ([`Role::current`]) only that role's steps are
//! kept and the rest are counted per role (`data.waitingOn`,
//! `waiting on reviewer: 2`), as in `canon status`.
//!
//! # Scope
//! A write names its subject, change or scenario; the steps are those of
//! the subject(s) it joins to, plus the repo-wide steps that block every
//! subject (setup, a stale or unreadable index, an unusable policy). A
//! write that touched nothing subject-shaped uses [`Scope::Repo`]: every
//! step. A scenario no subject owns yet falls back to the repo-wide list.
//! Only the subjects a write joins to are summarised for it
//! ([`status::resolve_for_next`]).
//!
//! # Staged writes
//! A record staged for `canon gate promote` is not in the ledger yet, so
//! the engine cannot count it: the one step is the promote.
//!
//! # Batches
//! A batch answers with its items alone, so the run of one item ([`BATCH_CHILD_ENV`]) works out no steps: they cost a
//! whole `canon status` per item, and nobody reads them.

use std::collections::BTreeMap;
use std::path::Path;

use atip::Step;
use serde::Serialize;
use serde_json::Value;

use crate::json_out::Report;
use crate::role::Role;
use crate::status::{self, NextStep, StatusReport, StepActor, NEXT_LIMIT};

/// The internal variable a batch run sets for the process that runs its items.
pub(crate) const BATCH_CHILD_ENV: &str = "CANON_BATCH_CHILD";

/// What canon adds to a next step: who takes it.
#[derive(Debug, Clone, Serialize)]
pub struct NextExt {
    /// `agent`, or `human` for the one step only a human takes.
    pub actor: StepActor,
    /// Who in the role set carries the step out; absent for a step only the human takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

/// The clap tree, built once: what the command line of a step parses on, in place (cloning it per step cost most of a write
/// that names several, 0.52 #180).
static TREE: std::sync::LazyLock<std::sync::Mutex<clap::Command>> =
    std::sync::LazyLock::new(|| {
        let mut tree = crate::cli::command();
        tree.build();
        std::sync::Mutex::new(tree)
    });

/// The step the canon command line `command` makes: its operation and the input document its arguments give (ATIP-0034
/// 3.2 step 2), with `reason` and who takes it; none for a line that is no canon command or still holds a placeholder.
///
/// # Panics
/// In a debug build, when canon wrote a command line that does not parse or misses a required argument: a step runs as it
/// stands (ATIP-0021 1.1).
pub fn step_from(command: &str, reason: &str, x_canon: Option<NextExt>) -> Option<Step> {
    if !command.starts_with("canon ") || crate::shell::has_placeholder(command) {
        return None;
    }
    let read = || -> Result<Step, String> {
        let mut tree = TREE.lock().expect("the step tree is not poisoned");
        let matches = tree
            .try_get_matches_from_mut(crate::shell::split_argv(command))
            .map_err(|error| error.kind().to_string())?;
        let leaf = atip::help::leaf(&tree, &matches);
        let operation =
            atip::help::require_operation(crate::spec::structure().for_crate(), &leaf.words)
                .map_err(|(_, error)| error.message().to_string())?;
        let spec = crate::spec::input_spec(&operation).ok_or("no catalog entry")?;
        let arguments = atip::input::argv_document(&spec, leaf.command, leaf.matches)
            .map_err(|error| error.message().to_string())?;
        atip::input::document(&spec, &arguments).map_err(|error| error.message().to_string())?;
        Ok(Step::new(operation, arguments))
    };
    let step = match read() {
        Ok(step) => step,
        Err(problem) => {
            debug_assert!(
                false,
                "canon wrote the step `{command}`, which is no request: {problem}"
            );
            return None;
        }
    };
    let step = if reason.is_empty() {
        step
    } else {
        step.reason(reason)
    };
    Some(match x_canon {
        Some(x_canon) => {
            let mut step = step;
            step.extensions.insert(
                "x-canon".to_string(),
                serde_json::to_value(x_canon).expect("the extension serializes"),
            );
            step
        }
        None => step,
    })
}

/// The step of a status step, or none when it is not a runnable canon command line.
pub fn step_of(step: &NextStep) -> Option<Step> {
    step_from(
        &step.command,
        &step.why,
        Some(NextExt {
            actor: step.actor,
            role: step.role,
        }),
    )
}

/// `step` as the command line a person types: `canon`, the words of its operation, each argument as its flag
/// (`--name=value`), the operands after `--`, every word quoted as a shell reads it.
pub fn command_line(step: &Step) -> String {
    let words: Vec<String> = atip::id::words(&step.operation)
        .map(str::to_string)
        .collect();
    let tree = TREE.lock().expect("the step tree is not poisoned");
    let line = match words
        .iter()
        .try_fold(&*tree, |node, word| node.find_subcommand(word))
    {
        Some(leaf) => crate::input::render(leaf, &words, &step.arguments, false),
        None => step.to_argv(),
    };
    std::iter::once("canon".to_string())
        .chain(line.iter().map(|word| crate::shell::quote(word)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a write touched, to narrow the status steps to it.
#[derive(Debug, Clone)]
pub enum Scope {
    /// Nothing subject-shaped: every step.
    Repo,
    Subject(String),
    /// A change: the subjects joined to it.
    Change(String),
    /// [`Self::Change`], with the steps worked out from the records of those subjects alone (#374).
    ChangeAlone(String),
    /// Scenario ids: their owning subjects.
    Scenarios(Vec<String>),
}

impl Scope {
    /// The subjects the write joins to, read from a report's `change_subjects` and `scenario_owner`; none when the steps
    /// of every subject are kept: a write that named nothing subject-shaped, or only scenarios no subject owns.
    pub(crate) fn subjects(
        &self,
        change_subjects: &BTreeMap<String, Vec<String>>,
        scenario_owner: &BTreeMap<String, String>,
    ) -> Option<Vec<String>> {
        match self {
            Self::Repo => None,
            Self::Subject(id) => Some(vec![id.clone()]),
            Self::Change(id) | Self::ChangeAlone(id) => {
                Some(change_subjects.get(id).cloned().unwrap_or_default())
            }
            Self::Scenarios(ids) => {
                let mut owners: Vec<String> = ids
                    .iter()
                    .filter_map(|id| scenario_owner.get(id).cloned())
                    .collect();
                owners.dedup();
                (!owners.is_empty()).then_some(owners)
            }
        }
    }
}

/// The steps after one write.
#[derive(Debug, Clone, Default)]
pub struct After {
    pub steps: Vec<NextStep>,
    /// Steps past [`NEXT_LIMIT`].
    pub omitted: usize,
    /// With a declared role: the steps each other owner holds.
    pub waiting_on: Option<BTreeMap<String, usize>>,
}

/// Steps that block every subject, so a scoped list keeps them.
fn blocks_everything(step: &NextStep) -> bool {
    matches!(
        step.command.as_str(),
        "canon init"
            | "canon init-check"
            | "canon migrate"
            | "canon inventory sync"
            | "canon gate check"
    )
}

/// The report's steps narrowed to `scope`.
#[must_use]
pub fn scoped(report: &StatusReport, scope: &Scope) -> Vec<NextStep> {
    let Some(subjects) = scope.subjects(&report.change_subjects, &report.scenario_owner) else {
        return report.all_next.clone();
    };
    report
        .all_next
        .iter()
        .zip(&report.step_subjects)
        .filter(|(step, owner)| match owner {
            Some(owner) => subjects.contains(owner),
            None => blocks_everything(step),
        })
        .map(|(step, _)| step.clone())
        .collect()
}

/// [`scoped`] under `role`, limited to [`NEXT_LIMIT`].
fn present(mut steps: Vec<NextStep>, role: Option<Role>) -> After {
    steps.retain(|step| crate::served::runs(&step.command));
    let (steps, waiting_on) = match role {
        Some(role) => {
            let (mine, waiting) = status::split_by_role(steps, role);
            (mine, Some(waiting))
        }
        None => (steps, None),
    };
    // JSON mode lists only steps a caller can run as they are, so the limit counts those.
    let steps: Vec<NextStep> = if atip::json_mode() {
        steps
            .into_iter()
            .filter(|step| step_of(step).is_some())
            .collect()
    } else {
        steps
    };
    let omitted = steps.len().saturating_sub(NEXT_LIMIT);
    After {
        steps: steps.into_iter().take(NEXT_LIMIT).collect(),
        omitted,
        waiting_on,
    }
}

/// The steps after `command` wrote under `repo`, from the state now.
/// `staged`: the write waits for `canon gate promote` and is not in the
/// ledger.
pub fn after(repo: &Path, scope: &Scope, staged: bool) -> After {
    after_with(repo, scope, staged, Vec::new())
}

/// [`after`] with `extra` steps the command itself knows, listed after
/// the engine's: `canon changes create` on a shipped subject names the reopen,
/// which status only offers once the subject's gate is red.
pub fn after_with(repo: &Path, scope: &Scope, staged: bool, extra: Vec<NextStep>) -> After {
    if std::env::var_os(BATCH_CHILD_ENV).is_some() {
        return After::default();
    }
    let role = Role::current(None);
    if staged {
        let promote = NextStep {
            command: "canon gate promote".into(),
            why: "the record is staged, not in the ledger yet; promote it so status and the gate count it".into(),
            actor: StepActor::Agent,
            role: Some(Role::Implementer),
        };
        return present(vec![promote], role);
    }
    let repo = crate::context::resolve_repo_root(repo);
    let mut steps = scoped(&status::resolve_for_next(&repo, scope), scope);
    steps.extend(extra);
    present(steps, role)
}

impl After {
    /// A command's own steps, filtered and limited like the engine's.
    pub fn fixed(steps: Vec<NextStep>) -> Self {
        present(steps, Role::current(None))
    }

    /// The steps as `meta.next` entries: the runnable ones.
    pub fn entries(&self) -> Vec<Step> {
        self.steps.iter().filter_map(step_of).collect()
    }

    /// The steps `canon status` reports, as a write's `After` would list
    /// them: every step the rules produced, under the declared role, limited.
    pub fn of_status(report: &StatusReport) -> Self {
        present(report.all_next.clone(), Role::current(None))
    }

    /// The human form: one `next:` line, then a `waiting on` line per
    /// other role. Empty when there is nothing to say.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(step) = self.steps.first() {
            let more = if self.steps.len() + self.omitted > 1 {
                format!(" (+{} more)", self.steps.len() + self.omitted - 1)
            } else {
                String::new()
            };
            let command = match step.actor {
                StepActor::Agent => step.command.clone(),
                StepActor::Human => format!("human: {}", step.command),
            };
            lines.push(format!("next: {command} — {}{more}", step.why));
        }
        for (role, count) in self.waiting_on.iter().flatten() {
            lines.push(format!("waiting on {role}: {count}"));
        }
        lines
    }
}

/// A write's last output: its JSON result with `meta.next` (JSON mode), or
/// the human `next:` line.
pub fn finish<R: Report>(
    repo: &Path,
    command: &str,
    scope: &Scope,
    staged: bool,
    json: bool,
    data: &R,
) {
    finish_with_meta(repo, command, scope, staged, json, data, Value::Null);
}

/// [`finish`] with extra `meta` keys beside `next` (a page's cursor).
pub fn finish_with_meta<R: Report>(
    repo: &Path,
    command: &str,
    scope: &Scope,
    staged: bool,
    json: bool,
    data: &R,
    extra_meta: Value,
) {
    finish_with_steps(
        repo,
        command,
        scope,
        staged,
        json,
        data,
        Extras {
            meta: extra_meta,
            steps: Vec::new(),
        },
    );
}

/// What [`finish_with_steps`] adds beside the scope's own `next:`.
#[derive(Debug)]
pub struct Extras {
    /// Extra `meta` keys (a page's cursor, warnings).
    pub meta: Value,
    /// Extra steps ([`after_with`]).
    pub steps: Vec<NextStep>,
}

/// [`finish_with_meta`] with extra steps ([`after_with`]).
pub fn finish_with_steps<R: Report>(
    repo: &Path,
    command: &str,
    scope: &Scope,
    staged: bool,
    json: bool,
    data: &R,
    extras: Extras,
) {
    let Extras { meta, steps } = extras;
    // the write has landed, so what it computed of the code may be written beside it
    crate::git_rev::keep_code_trees();
    let after = after_with(repo, scope, staged, steps);
    if json {
        crate::json_out::data_with_next_and_meta(command, data, &after, meta);
    } else {
        for line in after.lines() {
            println!("{line}");
        }
    }
}
