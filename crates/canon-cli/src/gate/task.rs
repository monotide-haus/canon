//! Running `canon tasks done`: locating the task, reading its evidence and typed contract, and flipping its box.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_gate::lint::{At, RuleId};
use canon_gate::{EvidenceNote, TaskFlipDecision, evidence_note_of, gate_task};
use canon_ingest::{PlanWriteBack, WriteBackError};
use canon_model::{
    Actor, ChangeId, Envelope, RawRecord, RecordKind, TaskId, validate_evidence_batch,
};
use canon_store::git_tier::GitTier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::checked_ctx;

/// The plan source that owns `task_id`'s document: the winning
/// dialect's write-back, the document itself, and THAT source's root —
/// the typed-atoms file is resolved against the same root, never a
/// neighbouring source's. `document_path` lies under `source_root`,
/// which for a named commit is a copy that ends with this value.
pub(crate) struct LocatedTask {
    pub write_back: &'static dyn PlanWriteBack,
    pub document_path: PathBuf,
    pub source_root: crate::plans::ReadRoot,
}

/// Resolve `task_id`'s plan document across the configured sources,
/// first-hit-wins (module doc). Extracted out of [`run_task`]'s body by
/// s42 (`close-the-open-loops`) so `canon evidence add`'s typed-contract
/// pre-flight ([`typed_evidence_contract_for_task`]) predicts the flip
/// against the SAME resolution the flip itself performs — a second copy
/// could pick a different source's typed-atoms file and pre-approve a
/// record this function's caller then refuses.
///
/// `Err` carries the operator-facing message ALREADY formed, including
/// the sources consulted, minus the `canon tasks done: ` prefix: every
/// location failure is a usage failure (exit `2`) for the flip, so the
/// caller needs no further discrimination between them.
fn locate_task(repo: &Path, task_id: &TaskId) -> Result<LocatedTask, LocateFailure> {
    let sources = crate::plans::load_plan_sources_from_config(&repo.join("canon.yaml"), repo)
        .map_err(|plans_err| match plans_err.cli_error() {
            Some(error) => LocateFailure::Corpus(error),
            None => LocateFailure::NotFound(plans_err.to_string()),
        })?;
    if sources.is_empty() {
        // Distinct from "consulted N sources, none held it": this repo
        // has no `.canon/changes/` and names no external plan in
        // `plans.sources` (an absent `plans:` key names none either, #178),
        // so there is no plan corpus for ANY task id to live in — the same
        // refusal `crate::dispatch::DispatchError::NoPlanSources` makes for `--task`.
        return Err(LocateFailure::NotFound(format!(
            "this repo configures no plan sources (no `{}` and no `plans.sources` entries in canon.yaml), so no plan document exists for {task_id} to live in — write the change with `canon changes create`, or list your external plans under `plans.sources`{}",
            canon_model::paths::CHANGES_DIR,
            crate::served::within("canon.yaml")
        )));
    }
    let mut consulted: Vec<String> = Vec::new();
    for src in &sources {
        consulted.push(format!("{} @ {}", src.dialect(), src.root().display()));
        let Some(entry) = src.entry() else {
            return Err(LocateFailure::NotFound(format!(
                "`{}` is not a registered plan dialect",
                src.dialect()
            )));
        };
        // A dialect that registered no write-back capability at all
        // cannot own a flip — skip it for location (a later source may
        // still hold the task); it stays in `consulted` for the loud
        // not-found message.
        let Some(write_back) = entry.write_back else {
            continue;
        };
        let Some(source_root) = src.read_root(repo) else {
            continue;
        };
        if let Some(location) = write_back.locate_task(source_root.path(), task_id) {
            return Ok(LocatedTask {
                write_back,
                document_path: location.document_path,
                source_root,
            });
        }
    }
    // On a server the sources are folders of its own.
    let consulted = if crate::served::served() {
        String::new()
    } else {
        format!(" (consulted: {})", consulted.join("; "))
    };
    Err(LocateFailure::NotFound(format!(
        "no plan source locates {task_id}{consulted}"
    )))
}

/// Why [`locate_task`] found no task: the plan corpus could not be read (canon.yaml, answered with its own refusal: `PLAN_CORPUS_UNAVAILABLE`,
/// `CONFIG_DENIED` or `CONFIG_INVALID`), or it was read and does not hold the task (`TASK_NOT_FOUND`).
enum LocateFailure {
    Corpus(CliError),
    NotFound(String),
}

/// `canon tasks done`: the task row flipped, or already done.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskDoneReport<'a> {
    pub task_id: &'a str,
    /// False when the row was already `[x]`.
    pub flipped: bool,
    /// The task document written; absent when nothing was flipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
}

impl crate::reports::Report for TaskDoneReport<'_> {}

/// The clap parser of `tasks done <n> --parent <change>`: the task's number in its plan, digits with `.` between levels (`3`, `3.1`); the change is
/// `--parent`, so a `<change>#<n>` id is refused here.
pub fn parse_task_number(s: &str) -> Result<String, String> {
    if !s.is_empty()
        && s.split('.')
            .all(|level| !level.is_empty() && level.bytes().all(|b| b.is_ascii_digit()))
    {
        Ok(s.to_string())
    } else {
        Err(
            "not a task number (`3`, `3.1`): give the number as the id and the change as --parent"
                .to_string(),
        )
    }
}

/// `canon tasks done <n> --parent <change> [--repo]` (task 3.2's CLI wiring, extended
/// by S10 part2 task 4.4, made dialect-agnostic by s35 `gate-plan-
/// dialect-seam`): resolves the task's plan document via the configured
/// plan sources' [`PlanWriteBack::locate_task`] (first hit wins: canon's own
/// `.canon/changes/`, then `plans.sources` — module doc), reads
/// the evidence records bound to the task, runs the pure dialect-free
/// `canon_gate::gate_task` decision, and delegates the file mutation to
/// the winning dialect's [`PlanWriteBack::flip_task`]. The row-state
/// facts (already-`[x]`, no-such-row) come from `flip_task`, never from
/// the evidence decision — so an already-done row is a success no-op and
/// a missing row is a gate-red "no matching row" regardless of what the
/// evidence says (the pre-s35 precedence, preserved).
pub fn run_task(repo: &Path, task_id_str: &str, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let task_id = match TaskId::parse(task_id_str) {
        Ok(t) => t,
        Err(e) => {
            return crate::cli_error::refused(
                "INPUT_INVALID",
                format!("the task does not match the grammar `{}`", e.grammar),
            )
            .reason("INVALID_VALUE")
            .hint(atip::Hint::text(
                "`canon schema tasks.done` lists the accepted arguments and their forms",
            ))
            .field("/id")
            .emit("canon tasks done", json);
        }
    };

    // Resolve + locate the task's plan document across the configured
    // sources, first-hit-wins ([`locate_task`], module doc). `located`
    // carries the winning dialect's write-back, its document path, and
    // that source's root (the typed-atoms file is resolved from the
    // SAME source).
    let LocatedTask {
        write_back,
        document_path,
        source_root,
    } = match locate_task(&repo, &task_id) {
        Ok(located) => located,
        Err(LocateFailure::Corpus(error)) => return error.emit("canon tasks done", json),
        Err(LocateFailure::NotFound(e)) => {
            let hint = if crate::served::served() {
                format!(
                    "task ids look like <change_id>#<n>; `canon files get tasks.md --parent {}` reads the change's task list",
                    task_id.change_id().as_str()
                )
            } else {
                "task ids look like <change_id>#<n>; open the change's plan document to find the right number".to_string()
            };
            return crate::cli_error::refused("TASK_NOT_FOUND", e)
                .hint(atip::Hint::text(hint))
                .emit("canon tasks done", json);
        }
    };

    let document = match std::fs::read_to_string(&document_path) {
        Ok(d) => d,
        Err(e) => {
            let code = crate::read_cause::plan_corpus_code(&e);
            return crate::cli_error::refused(
                code,
                format!("cannot read {}: {e}", document_path.display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "make the plan document a readable text file, then run the command again",
            )))
            .emit("canon tasks done", json);
        }
    };

    let ctx = match checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(e) => {
            return e.emit("canon tasks done", json);
        }
    };
    // The row counts every record bound to the task and scans every note it carries, so this is a history read: the
    // ledger's records and the archive's, of this task alone.
    let raw_records = match task_records(&repo, &ctx.ledger_root, &task_id) {
        Ok(records) => records,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string()).emit("canon tasks done", json);
        }
    };

    // D4 (S10 part2): the winning dialect's typed-atoms file for this
    // change, if the dialect has one AND it carries an atom for
    // `task_id`, narrows BOTH the evidence slice AND its `EvidenceNote`
    // companions to exactly the raw records whose own `evidence.kind`/
    // `ref` companion matches the compiled task's declared kind/ref
    // (`typed_path_evidence`'s own doc). No atom at all: unchanged free
    // path, every non-`Divergent` record for `task_id` regardless of
    // kind supplies BOTH the evidence and the notes.
    let typed_atoms_path = write_back.typed_atoms_path(source_root.path(), &task_id.change_id());
    let (evidence, notes) = match typed_atom_for_task(typed_atoms_path.as_deref(), &task_id) {
        Ok(Some(atom)) => match typed_path_evidence(&repo, &atom, &raw_records, &task_id) {
            Ok(pair) => pair,
            Err(e) => {
                return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
            }
        },
        Ok(None) => {
            let notes = match notes_of(raw_records.iter().map(AsRef::as_ref), &task_id) {
                Ok(n) => n,
                Err(e) => {
                    return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
                }
            };
            // an audit record is not evidence of a task
            let (mut evidence, _violations) = validate_evidence_batch(&raw_records);
            evidence.retain(|record| !record.is_audit());
            (evidence, notes)
        }
        Err(e) => {
            return crate::cli_error::refused("TYPED_ATOMS_INVALID", e).hint(atip::Hint::text("fix the typed evidence atom in the plan task (the message names it), then run the command again")).emit("canon tasks done", json);
        }
    };

    // Pure, dialect-free evidence decision (canon-gate).
    let decision = gate_task(&task_id, &evidence, &notes);
    // Below `error`, and under advisory mode (0.62), a task with no evidence is flipped and its line says so; a fabricated note
    // is not a missing step.
    let mut tolerance = crate::advisory::Tolerance::of(&repo);
    let mut refusal = None;
    let decision = match decision {
        TaskFlipDecision::Blocked { violations }
            if violations.iter().all(canon_gate::Violation::is_lint)
                && notes
                    .iter()
                    .all(|note| canon_gate::scan_fake_markers(note).is_empty()) =>
        {
            match tolerance.judge(
                RuleId::TASK_EVIDENCE,
                At::Now,
                task_refusal(&violations),
                task_id.as_str(),
            ) {
                Ok(()) => TaskFlipDecision::Approved {
                    evidence_note: match tolerance.mark() {
                        Some(mark) => {
                            format!("advisory mode until {}: no passing evidence", mark.until)
                        }
                        None => "no passing evidence".to_string(),
                    },
                },
                Err(error) => {
                    refusal = Some(error);
                    TaskFlipDecision::Blocked { violations }
                }
            }
        }
        other => other,
    };
    let approved_note = match &decision {
        TaskFlipDecision::Approved { evidence_note } => Some(evidence_note.clone()),
        TaskFlipDecision::Blocked { .. } => None,
    };

    // Delegate the document mutation to the winning dialect. A Blocked
    // decision passes an empty note; `flip_task` still establishes
    // row-presence/state so a missing/already-done row is reported
    // correctly regardless of the evidence verdict — its mutated
    // document is DISCARDED in the Blocked branch below, never written.
    let flip = match write_back.flip_task(
        &document,
        &task_id,
        approved_note.as_deref().unwrap_or(""),
    ) {
        Ok(o) => o,
        Err(e @ WriteBackError::RowNotFound(_)) => {
            return crate::cli_error::failed("PLAN_DOCUMENT_INVALID", e.to_string()).hint(atip::Hint::text(crate::served::or(
                "check that the task number exists in the plan document; `canon ingest-plans` re-reads the plans",
                "check that the task number exists in the plan document (`canon files get tasks.md --parent <change>` reads a change's)",
            ))).emit("canon tasks done", json);
        }
        // Gate-red, not usage (the variant's own doc): the offending
        // text came from an already-COMMITTED ledger record's approved
        // note, so it is evidence that cannot support a flip — the same
        // grade `fabricated-evidence` and `unevidenced-flip` get. s42
        // (`close-the-open-loops`) review: `canon evidence add` refuses a
        // line separator at authoring time, and this arm is why a record
        // authored some other way still cannot forge a second checked
        // row.
        Err(e @ WriteBackError::MultiLineEvidenceNote { .. }) => {
            return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e.to_string()).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
        }
        Err(e @ WriteBackError::Unsupported { .. }) => {
            return crate::cli_error::refused("TASK_UNSUPPORTED", e.to_string()).hint(atip::Hint::text("use a form the command supports (`canon schema tasks.done` lists the arguments)")).emit("canon tasks done", json);
        }
    };

    if !flip.flipped {
        // Row already `[x]` — idempotent no-op, regardless of the
        // evidence decision (fail-open only for an ALREADY-satisfied
        // row, never a fresh flip).
        crate::say!(
            json,
            "canon tasks done: {task_id} already done (unchanged; nothing written)"
        );
        crate::json_out::mark_unchanged();
        if json {
            crate::json_out::data(
                "tasks done",
                &TaskDoneReport {
                    task_id: task_id.as_str(),
                    flipped: false,
                    document: None,
                },
            );
        }
        return 0;
    }

    match decision {
        TaskFlipDecision::Approved { .. } => {
            if let Some(code) =
                crate::write_mode::refuse_unwritable(&[&document_path], "canon tasks done", json)
            {
                return code;
            }
            if let Err(e) = std::fs::write(&document_path, &flip.document) {
                return crate::cli_error::refused("WRITE_FAILED", format!("failed to write {}: {e}", document_path.display())).hint(atip::Hint::text(crate::served::operators("check that the path is writable and the disk has room, then run the command again"))).emit("canon tasks done", json);
            }
            crate::say!(
                json,
                "canon tasks done: {task_id} flipped — {}",
                crate::write_mode::DIRECT
            );
            tolerance.say("canon tasks done");
            if let Some(warning) = canon_command_proof_warning(&task_id, &raw_records) {
                crate::warn_err!("TASK_PROOF_IS_CANON_COMMAND", "{warning}");
            }
            refresh_task_status(&repo, &task_id.change_id());
            let change = crate::next::Scope::ChangeAlone(task_id.change_id().as_str().to_string());
            crate::next::finish(
                &repo,
                "tasks done",
                &change,
                false,
                json,
                &TaskDoneReport {
                    task_id: task_id.as_str(),
                    flipped: true,
                    document: Some(document_path.display().to_string()),
                },
            );
            0
        }
        TaskFlipDecision::Blocked { violations } => {
            let refusal = refusal.unwrap_or_else(|| task_refusal(&violations));
            refusal.emit("canon tasks done", json)
        }
    }
}

/// The refusal of a flip the evidence does not support.
fn task_refusal(violations: &[canon_gate::Violation]) -> CliError {
    let lines = violations
        .iter()
        .map(canon_gate::Violation::line)
        .collect::<Vec<_>>()
        .join("\n");
    crate::cli_error::failed("TASK_EVIDENCE_REQUIRED", lines).hint(atip::Hint::text("record the missing evidence with `canon evidence add --task <id> ...`, then run `canon tasks done` again"))
}

/// The warning `canon tasks done` prints, without refusing, when a task
/// flips on evidence that cannot prove it (0.15 D6, dogfood eval 2
/// G13): none of the task's evidence records binds a file, and one of
/// them cites a canon command (`--ref "canon gate check"`) as its proof.
/// A canon command reports on canon's own records, so citing one makes
/// the task's evidence circular; the artifact or report that shows the
/// tasks done is what belongs bound. Read from the raw records, where
/// `evidence.ref` and `attachments` live.
fn canon_command_proof_warning(
    task_id: &TaskId,
    task_records: &[Arc<RawRecord>],
) -> Option<String> {
    let binds_a_file = task_records.iter().any(|raw| {
        raw.0
            .get("attachments")
            .and_then(|v| v.as_array())
            .is_some_and(|files| !files.is_empty())
    });
    if binds_a_file {
        return None;
    }
    let canon_ref = task_records.iter().find_map(|raw| {
        raw.0
            .get("evidence")
            .and_then(|e| e.get("ref"))
            .and_then(|r| r.as_str())
            .filter(|r| r.starts_with("canon "))
    })?;
    Some(format!(
        "canon tasks done: warning — {task_id}'s evidence binds no file, and its --ref is a canon command (`{canon_ref}`), which reports on canon's own records rather than proving the task; bind the artifact or report that proves it: canon evidence add --task {task_id} --artifact <path> (or --report <format>:<path>)"
    ))
}

/// Re-import the change that owns a just-flipped row (0.14 D5, dogfood
/// F14), so the record store's `Task` status agrees with the checkbox
/// and `canon query --kind task` matches the plan document. Only that
/// change is read ([`crate::plans::refresh_change`]), never the whole
/// plan source: a source rooted at a JS repository root used to cost
/// ~10 s per flip (0.14 acceptance rerun G1). The new `Task` version
/// carries the document's fresh mtime, so it supersedes the open one in
/// every folded read, and the change keeps its adopted subject. A repo
/// that routes no tier for tasks has nothing to disagree with, so an
/// unwritten task is silent. The flip itself already succeeded; a
/// failure here is reported, never turned into a failed flip.
fn refresh_task_status(repo: &Path, change_id: &ChangeId) {
    match crate::plans::refresh_change(repo, change_id) {
        Ok(refresh) if refresh.changes_parsed > 0 && refresh.malformed == 0 => {}
        Ok(_) => crate::warn_err!(
            "TASK_REIMPORT_INCOMPLETE",
            "canon tasks done: WARN the change `{}` did not re-import cleanly; {}",
            change_id.as_str(),
            crate::served::or(
                "run `canon ingest-plans` to see why",
                "whoever runs the server reads why"
            )
        ),
        Err(e) => crate::warn_err!(
            "TASK_STATUS_NOT_REFRESHED",
            "canon tasks done: WARN the task status record was not refreshed ({e}); {} so `canon query --kind task` matches the plan",
            crate::served::or(
                "run `canon ingest-plans`",
                "whoever runs the server re-imports the change"
            )
        ),
    }
}

/// Build the [`EvidenceNote`] companions carried by `records` (S10 part2
/// fix, `ReviewS10Part2` finding): a note and the evidence it may pair
/// with inside `canon_gate::gate_task` MUST be derived from the exact
/// SAME raw-record set a caller already narrowed to — the free path's
/// every-record-sharing-`task_id` set, or [`typed_path_evidence`]'s own
/// kind/ref-narrowed set — so a record a caller's filter already
/// excluded (stale, wrong kind, whatever the filter was) can never
/// still slip its `evidence_note` companion into the notes `gate_task`
/// pairs against the narrowed evidence slice.
///
/// Returned oldest first by each record's own `at` (0.14 D5): `gate_task`
/// reads the LAST note as the task's latest summary, and a tier read is
/// in path order, not time order.
fn notes_of<'a>(
    records: impl IntoIterator<Item = &'a RawRecord>,
    task_id: &TaskId,
) -> Result<Vec<EvidenceNote>, String> {
    let mut notes = Vec::new();
    for raw in records {
        match evidence_note_of(&raw.0, task_id) {
            Some(Ok(note)) => {
                let at = raw
                    .0
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<chrono::DateTime<Utc>>().ok());
                notes.push((at, note));
            }
            Some(Err(e)) => {
                return Err(format!(
                    "{task_id}'s `evidence_note` companion is present but unparseable ({e}) — never silently treated as absent"
                ));
            }
            None => {}
        }
    }
    notes.sort_by_key(|(at, _)| *at);
    Ok(notes.into_iter().map(|(_, note)| note).collect())
}

/// The evidence records bound to `task_id`, the ledger's and then the archive's: the only ones its row counts. Of the
/// ledger the records its change turns on are read, of the archive only a line that names the task is parsed (#374).
fn task_records(
    repo: &Path,
    ledger: &Path,
    task_id: &TaskId,
) -> Result<Vec<Arc<RawRecord>>, canon_store::tier::StoreError> {
    let bound = |raw: &Arc<RawRecord>| {
        raw.0.get("task_id").and_then(|v| v.as_str()) == Some(task_id.as_str())
    };
    let scope = crate::record_scope::Scope::of(repo, ledger, &task_id.change_id());
    let mut found: Vec<Arc<RawRecord>> = scope
        .records
        .ledger(RecordKind::Evidence)?
        .records
        .iter()
        .filter(|raw| bound(raw))
        .cloned()
        .collect();
    let named = canon_store::evidence_files::FieldText::new("task_id");
    let (archived, _violations) = GitTier::new(ledger)
        .evidence_with(&|line| named.values(line).any(|id| id == task_id.as_str()))?;
    found.extend(archived.into_iter().map(|(_, raw)| raw).filter(bound));
    Ok(found)
}

/// Look up `task_id` in the typed-atoms file the winning dialect
/// resolved (`PlanWriteBack::typed_atoms_path`, s35), if any. `path`
/// `None` = the dialect has no typed-vocabulary convention at all;
/// `Ok(None)` additionally covers "no such file" (this change has not
/// opted into the typed vocabulary) and "file exists but no atom carries
/// this `id`" — all three fall through to the untyped free path
/// identically (module doc). `Err` is reserved for a PRESENT file that
/// fails to PARSE — a real authoring mistake, reported as a usage/infra
/// failure (exit `2`), never silently treated as "no typed atom".
fn typed_atom_for_task(
    path: Option<&Path>,
    task_id: &TaskId,
) -> Result<Option<canon_vocab::AtomRecord>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(None);
    };
    let atoms = canon_vocab::atom::parse_atoms_file(&text)
        .map_err(|e| format!("{} is not a valid typed-atoms file: {e}", path.display()))?;
    Ok(atoms.into_iter().find(|a| a.id == task_id.as_str()))
}

/// The `{kind, ref}` pair a task's TYPED atom declares its evidence must
/// carry — the gate's narrowing key on the typed path
/// ([`typed_path_evidence`]) and, since s42 (`close-the-open-loops`),
/// the contract `canon evidence add` checks `--kind`/`--ref` against
/// before it stages anything. Named fields, not the `(String, String)`
/// tuple this used to be threaded around as: both halves are strings,
/// so a swap would compile and silently narrow the evidence slice to
/// nothing.
pub(crate) struct TypedEvidenceContract {
    pub kind: String,
    pub evidence_ref: String,
}

/// Why [`typed_evidence_contract_for_task`] could not decide, split by
/// the exit code [`run_task`] itself grades the SAME condition with
/// (module doc's exit-code contract) — so `canon evidence add` reports
/// the identical verdict two commands earlier instead of inventing its
/// own grading for a condition the gate already classifies.
#[derive(Debug, thiserror::Error)]
pub(crate) enum TypedContractError {
    /// A PRESENT typed-atoms file that fails to PARSE: an authoring
    /// mistake in the plan corpus, not in the record being staged —
    /// usage/infra, exit `2`, exactly as [`typed_atom_for_task`]'s own
    /// doc specifies.
    #[error("{0}")]
    Corpus(String),
    /// The atom parsed but fails vocabulary validation (e.g. an
    /// `evidence.kind` outside the policy-derived domain), or compiled
    /// with no `evidence` to gate against at all: gate-red `1`, the
    /// same grade [`run_task`] gives a `typed_path_evidence` failure.
    #[error("{0}")]
    Invalid(String),
}

impl TypedContractError {
    /// The shared error contract for this failure (0.20 D3): a corpus
    /// problem is a fixable invocation fault (exit `2`), a vocabulary
    /// failure is gate-red (exit `1`) — the grades [`run_task`] gives the
    /// same two conditions.
    pub(crate) fn to_cli_error(&self) -> CliError {
        match self {
            Self::Corpus(message) => crate::cli_error::refused("TYPED_ATOMS_INVALID", message.as_str()).hint(atip::Hint::text("fix the typed evidence atom in the plan task (the message names it), then run the command again")),
            Self::Invalid(message) => crate::cli_error::failed("TASK_EVIDENCE_INVALID", message.as_str()).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")),
        }
    }
}

/// Compile `atom` against a FRESH vocabulary snapshot (module doc —
/// never the authoring-time snapshot) and read the `{kind, ref}` it
/// declares. Split out of [`typed_path_evidence`] by s42
/// (`close-the-open-loops`) so `canon evidence add` reads the contract
/// through the same compile, never a second raw read of the atom's
/// `attrs`: the compile is what VALIDATES the declared kind against the
/// policy-derived domain, so a reader that skipped it would happily
/// pre-approve a record against an atom the gate itself rejects.
fn typed_evidence_contract(
    repo: &Path,
    atom: &canon_vocab::AtomRecord,
) -> Result<TypedEvidenceContract, String> {
    let (snapshot, _resolve_diags) = canon_vocab::resolve_snapshot(repo, None);
    // A record canon itself originates on the fly, purely to extract the
    // atom's own validated `evidence.kind`/`ref` — never an agent-authored
    // record, so `Actor::new_unattributed` (never a `RoleId` needing an
    // infallible-by-construction parse). This `Utc::now()` stamps only the
    // throwaway envelope's `at`; it is NOT the gate clock (that is the single
    // dispatch-boundary `now` threaded on `GateContext`) and never enters a
    // verdict — `compile_task` reads the atom's evidence, not this `at`.
    let envelope = Envelope::current(
        RecordKind::Task,
        Utc::now(),
        Actor::new_unattributed("canon-gate"),
    );
    let task = canon_vocab::compile_task(atom, &snapshot, envelope).map_err(|diags| {
        let rendered = diags
            .iter()
            .map(|d| format!("{}: {} ({})", d.code, d.message, d.subject))
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "typed task atom `{}` failed vocabulary validation: {rendered}",
            atom.id
        )
    })?;

    let Some((kind, evidence_ref)) = task_evidence_kind_ref(&task) else {
        return Err(format!(
            "typed task atom `{}` compiled with no `evidence.kind`/`ref` to gate against",
            atom.id
        ));
    };
    Ok(TypedEvidenceContract { kind, evidence_ref })
}

/// Whatever typed evidence contract binds `task_id`, resolved exactly as
/// [`run_task`] will resolve it at flip time — s42
/// (`close-the-open-loops`) task 4.2's half of the loop: a record that
/// stages cleanly but that the gate then refuses is a worse outcome than
/// no authoring command at all, and a `--kind`/`--ref` disagreeing with
/// the task's atom is the ONE way an authored record can be narrowed
/// out of [`typed_path_evidence`]'s matched set and reported back as a
/// bare `unevidenced-flip` with no hint of why.
///
/// `Ok(None)` is the free path — the gate accepts any non-`Divergent`
/// record for `task_id` regardless of kind, so there is no contract to
/// enforce. It covers all four fall-through cases [`run_task`] itself
/// treats identically (the winning dialect has no typed-vocabulary
/// convention, the change never opted in, the file carries no atom for
/// this id) plus one more: no source LOCATES the task under the gate's
/// resolution. That last collapses into `None` rather than an error
/// because `canon evidence add` reaches here only after
/// `crate::dispatch::validate_task_binding` has already proved the
/// configured corpus both parses and carries the task — what remains is
/// a dialect whose write-back cannot locate a document, and such a
/// dialect has no typed-atoms file to declare a contract in either.
pub(crate) fn typed_evidence_contract_for_task(
    repo: &Path,
    task_id: &TaskId,
) -> Result<Option<TypedEvidenceContract>, TypedContractError> {
    let Ok(located) = locate_task(repo, task_id) else {
        return Ok(None);
    };
    let atoms_path = located
        .write_back
        .typed_atoms_path(located.source_root.path(), &task_id.change_id());
    let Some(atom) =
        typed_atom_for_task(atoms_path.as_deref(), task_id).map_err(TypedContractError::Corpus)?
    else {
        return Ok(None);
    };
    typed_evidence_contract(repo, &atom)
        .map(Some)
        .map_err(TypedContractError::Invalid)
}

/// D4's typed-evidence path proper: read the atom's declared
/// `{kind, ref}` contract ([`typed_evidence_contract`] — an atom that
/// fails vocabulary validation, e.g. an `evidence.kind` outside the
/// policy-derived domain, yields `Err` there, never a contract), then
/// narrow `raw_records` to exactly the ones whose own
/// `evidence: {kind, ref}` companion ([`raw_evidence_kind_ref`]) matches
/// it — and build BOTH the returned `EvidenceRecord`s AND their
/// `EvidenceNote` companions from that SAME matched set ([`notes_of`]),
/// never from every raw record sharing `task_id` (S10 part2 fix,
/// `ReviewS10Part2` finding: the old shape let a stale/wrong-kind
/// record's note pair with a narrowed evidence slice it never matched
/// into, or block a valid typed flip).
fn typed_path_evidence(
    repo: &Path,
    atom: &canon_vocab::AtomRecord,
    task_records: &[Arc<RawRecord>],
    task_id: &TaskId,
) -> Result<(Vec<canon_model::EvidenceRecord>, Vec<EvidenceNote>), String> {
    let contract = typed_evidence_contract(repo, atom)?;
    // Built ONCE, outside the filter: the pair is the same for every
    // candidate, so cloning it per raw record would allocate twice per
    // ledger row to answer one equality.
    let expected = (contract.kind, contract.evidence_ref);

    let matching: Vec<&RawRecord> = task_records
        .iter()
        .map(AsRef::as_ref)
        .filter(|raw| raw_evidence_kind_ref(&raw.0).as_ref() == Some(&expected))
        .collect();

    let (records, _violations) = validate_evidence_batch(&matching);
    let notes = notes_of(matching.iter().copied(), task_id)?;
    Ok((records, notes))
}

/// Extract `{kind, ref}` off a `compile_task`-produced [`canon_model::Task`]'s
/// `evidence_note` — `compile_task` canonically JSON-encodes the atom's
/// FULL, checker-validated `attrs` map there (`canon_vocab::compile`
/// module doc), so this is a plain JSON navigation, never a second
/// vocabulary parse.
fn task_evidence_kind_ref(task: &canon_model::Task) -> Option<(String, String)> {
    let attrs: serde_json::Value = serde_json::from_str(task.evidence_note.as_deref()?).ok()?;
    let evidence = attrs.get("evidence")?;
    Some((
        evidence.get("kind")?.as_str()?.to_string(),
        evidence.get("ref")?.as_str()?.to_string(),
    ))
}

/// D4's companion convention: an `EvidenceRecord` authored for the typed
/// path carries an extra top-level `evidence: {kind, ref}` key in its raw
/// ledger JSON, mirroring the atom's own `evidence` attr shape 1:1 —
/// silently dropped by [`canon_model::EvidenceRecord`]'s own strict
/// `Deserialize` (no `deny_unknown_fields`), exactly the established
/// "re-read the raw ledger JSON for a companion key" pattern `canon_gate::
/// markers::evidence_note_of`/`trust_ladder`/`evidence_sha` already use
/// (module doc).
fn raw_evidence_kind_ref(raw: &serde_json::Value) -> Option<(String, String)> {
    let evidence = raw.get("evidence")?;
    Some((
        evidence.get("kind")?.as_str()?.to_string(),
        evidence.get("ref")?.as_str()?.to_string(),
    ))
}
