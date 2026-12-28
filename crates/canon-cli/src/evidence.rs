//! `canon evidence add` (s42 `close-the-open-loops`, task 4.1): the
//! MISSING SEAM in canon's own evidence loop.
//!
//! `canon tasks done` refuses an `unevidenced-flip` and `canon gate
//! promote` moves staged evidence into the committed ledger — but until
//! this module there was no way to author an `EvidenceRecord` at all.
//! The only production writer was `crate::demo`, which seeds one for a
//! throwaway scenario in a scaffolded demo repo. The measurable
//! consequence: this repo's plan corpus carries hundreds of checked
//! task boxes (**675** when s42 was proposed) and, across the whole
//! committed ledger, **exactly one `EvidenceRecord`** — so every real
//! flip in its history is a hand flip, while the gate that would have
//! refused those flips shipped working and unused. That is the gap this
//! module closes; it is
//! deliberately NOT a backfill (`proposal.md`: fabricating evidence for
//! work whose proof was never captured is the precise failure the gate
//! exists to prevent).
//!
//! # What a record from here IS: an attributed, auditable ATTESTATION
//! Not machine-verified proof. This command never executes, resolves,
//! fetches, or checks `--ref` in any way — it writes down that a named
//! actor, in a named role, at a stamped time, CLAIMED that the named
//! evidence supports the named task. `--class test-run --ref 'cargo test
//! -p canon-cli'` produces exactly the same record whether that command
//! passed, failed, or was never run. State it the blunt way, because s42
//! (`close-the-open-loops`)'s own review had to:
//!
//! - **An agent that can run this command can authorize its own
//!   checkbox.** There is no separation between the author of an
//!   attestation and its beneficiary, no signature, and no second party.
//!   `canon evidence add --task <id> --class test-run --ref never-ran
//!   --role implementer` stages, promotes, and satisfies `canon tasks
//!   done <id>`.
//! - The value is ATTRIBUTION and AUDIT, not verification: every flip
//!   acquires a permanent, append-only committed record naming who
//!   claimed what, when, in which role, against which reference — which a
//!   reviewer or a later reader can go check. Before this module the same
//!   flips happened by hand, leaving nothing at all. That is the whole
//!   delta, and it is worth having; it is not proof.
//! - A risk approval is a separate authenticated attestation. `--approver`
//!   identifies the signer for the policy's JSON allowed-signers file; the gate
//!   counts it only after in-process Ed25519 DSSE 1.0.2 verification succeeds
//!   over the deterministic JCS statement (`application/vnd.canon.risk-approval+json`)
//!   bound to subject, project, artifact SHA, run, normalized surface/effects,
//!   actor, and timestamp. `CANON_ACTOR` and the persisted `verified` display
//!   bit are never authentication.
//! - `--surface-ref` records an explicitly bound path pattern or `effect:<slug>`: a pattern from
//!   the repository root ([`canon_model::path_glob`]; `src/`, `src/**`) that `canon gate check`
//!   reads against the paths that changed since `evidence_sha`, and one that matches no file of
//!   the work tree is recorded with `SURFACE_REF_UNMATCHED` (0.39).
//!   Risk approvals additionally require `--approval-at` and an externally
//!   produced `--signature-file`, bound to the commit `--rev` names (HEAD by
//!   default, recorded as `evidence_sha`); canon never signs
//!   or reads private keys.
//!
//! Making the underlying evidence verifiable is a DIFFERENT change: canon
//! would have to capture evidence through an execution path it controls (a
//! run it launched, a transcript it recorded, a signed artifact) rather than
//! a string a caller typed. Shelling out to `--ref` here would be worse
//! than the honest gap — it would let a caller pick the command whose
//! exit code becomes canon's proof.
//!
//! ## Exactly what `canon tasks done` checks on this path
//! Checked: a non-`Divergent` [`EvidenceRecord`] exists for that
//! `task_id`; its `evidence_note` companion (when present) passes
//! `canon_gate::scan_fake_markers` — the three-marker fabrication
//! blocklist, plus a bare `verified` summary with no `command_result`;
//! that note is a single line
//! (`canon_ingest::reject_multi_line_note`); on the typed path, that the
//! record's `evidence: {kind, ref}` companion equals the task atom's
//! declared contract; and that the plan document actually carries an
//! open row for the task.
//!
//! NOT checked, on this path, at all: whether `--ref` names anything
//! real, let alone anything that ran. None of `canon gate check`'s
//! registered checks execute here either — `canon_gate::check_set` is
//! `coverage`, `ledger`, `staleness`, `trust-ladder` and (under
//! `--release`) `release-trust-required`, and `canon tasks done` runs NONE
//! of them: an attestation older than the staleness policy allows, one
//! whose trust-ladder tag is below what `policy.yaml` requires for the
//! surface, and one whose surface carries an open `Divergence` all flip
//! the row exactly the same. Those checks guard `canon gate check`'s
//! corpus-wide verdict; they are not a second opinion on this flip.
//!
//! `--command-result` is the one cheap strengthening available without
//! an execution path canon owns: an author who pastes the real captured
//! output makes the claim auditable against something concrete, and it
//! is scanned for fabrication markers exactly like `--summary`. It is
//! still text the author supplied — it raises the cost of a false
//! attestation, it does not verify one.
//!
//! # Staged, never committed
//! [`run_add`] writes to [`crate::gate::evidence_staging_dir`] —
//! `<ledger_root>/_staging`, a `GitTier` sibling of the committed
//! `kind=evidence/` tree — exactly the mechanism `canon gate
//! promote` already drains (`canon_gate::promote`), never a parallel
//! one. So the three-command loop is:
//!
//! ```text
//! canon evidence add --task <id> --kind <k> --ref <r> --role <role>
//! canon gate promote
//! canon tasks done <n> --parent <change>
//! ```
//!
//! Staging (rather than committing directly, the way `canon reviews scenario`
//! does) is not a stylistic choice: `EvidenceRecord.run_seq` is assigned
//! by `canon gate promote`, monotonically per `(role, surface)`, and a
//! record that skipped promotion would carry none. `--role` is therefore
//! REQUIRED, not defaulted — `canon_gate::promote`'s partition key is
//! `(actor.role, scenario_id|task_id.change_id())`, and a record with no
//! `actor.role` is refused at promotion with `malformed-evidence`.
//!
//! # What is authored, and what is a raw companion
//! `task_id`/`scenario_id`/`run_id`/`verdict` are
//! [`EvidenceRecord`]'s own typed fields. `--kind`/`--ref` are NOT: they
//! land as the top-level `evidence: {kind, ref}` companion key
//! `EvidenceRecord`'s strict `Deserialize` silently drops and
//! `crate::gate`'s typed path re-reads off the raw JSON — the shape the
//! single committed record in this repo already carries. `--kind` names
//! the CLASS of evidence being attested to (`test-run`, `review`, …) and
//! `--ref` the reference a reader can go resolve; neither is resolved
//! here (the attestation section above). `--summary`/`--command-result`
//! likewise land as the `evidence_note` companion
//! `canon_gate::evidence_note_of` reads, which is what a flipped row's
//! ` — ✅ ` suffix is built from. A scenario-only record carries the same
//! companion (0.14 D5): the summary is part of the attestation whether or
//! not a task row exists, and only a task-keyed record's flip turns it
//! into a row suffix.
//!
//! # Bound files are stored (0.14 D4)
//! `--artifact`/`--report` bytes are copied into the content-addressed
//! store `.canon/artifacts/sha256/<hex>` (`canon_gate::artifact_store`)
//! after every refusal has passed and before the record is staged, so a
//! staged record never names bytes the store lacks. `canon gate check`
//! re-hashes them. `--max-artifact-mib` raises the per-file limit
//! (`canon_gate::DEFAULT_MAX_ARTIFACT_MIB`); a larger file is refused.
//! [`run_store`] stores the bytes for records written before the store
//! existed.
//!
//! # The suffix is a DOCUMENT write, so its inputs are refused, not escaped
//! `--summary` becomes that suffix verbatim (`canon_gate::gate_task`
//! returns it as the approved note), and with no `--summary` the
//! fallback suffix `canon_gate`'s `default_evidence_text` builds embeds
//! `--actor`. A `tasks.md` row is ONE LINE, so a line separator in
//! either value does not produce a longer row — it produces a second
//! document line. s42's own review found the consequence:
//! `--summary $'ok\n- [x] 9.9 Forged task'` appended a fully CHECKED row
//! backed by no evidence record at all, inside the one command whose
//! purpose is refusing unevidenced completion.
//!
//! [`run_add`] therefore refuses any `canon_ingest::task_rows::
//! ROW_LINE_BREAKS` character in `--summary` or `--actor`, as a usage
//! error, before anything is staged — and the write-back refuses a
//! multi-line note again on its own (`canon_ingest::
//! reject_multi_line_note`), so a different author reaching `flip_task`
//! cannot reintroduce it. Refused rather than escaped: there is no
//! escaping that makes a two-line evidence note meaningful in a one-line
//! row, and silently rewriting a caller's attestation text is worse than
//! refusing it.
//!
//! `--kind`/`--ref`/`--command-result` are NOT restricted this way, and
//! that is deliberate rather than an oversight: none of them reaches a
//! plan document (the suffix is built from `summary`/`actor.agent_id`
//! alone), they land only in JSON-escaped ledger bodies, and a captured
//! `--command-result` is legitimately multi-line — being the real output
//! is the entire point of pasting it.
//!
//! # Every refusal is a refusal the GATE would have made
//! A record that stages cleanly but that `canon tasks done` then refuses
//! is a worse outcome than no command at all — worse still because
//! `canon gate promote` would already have committed it into the
//! append-only ledger by then. So [`run_add`] pre-flights every
//! condition an authored record can actually fail downstream, through
//! the gate's OWN functions rather than a second copy of their rules:
//!
//! - `canon_gate::scan_note_text` over the `evidence_note` being
//!   authored (the rules `canon_gate::gate_task` applies through
//!   `scan_fake_markers`, which delegates to it).
//! - `canon_ingest::task_rows::first_row_line_break` over the two
//!   document-bound fields (section above) — the identical predicate
//!   `canon_ingest::reject_multi_line_note` refuses the flip with.
//! - [`crate::gate::typed_evidence_contract_for_task`] — when the task
//!   carries a typed vocabulary atom declaring `evidence: {kind, ref}`,
//!   the gate narrows its evidence slice to records matching it exactly,
//!   so a mismatched `--kind`/`--ref` would be reported two commands
//!   later as a bare `unevidenced-flip` with no hint of the cause.
//!
//! Unknown-task admission is shared the same way:
//! [`crate::dispatch::validate_task_binding`], the very decision `canon
//! runs create --task` makes (s41 extracted the D8 ownership rule
//! into one place precisely because a second copy had already drifted).
//!
//! # Nothing is attested under an unapproved brief (0.16 M7)
//! The approval is the one thing an agent never assumes: it writes the
//! brief, stops and reports it. As the backstop for that stop, an add is
//! refused (exit `1`, nothing staged) while a subject it attests for has
//! a brief [`crate::brief::brief_of`] reads as enforced and not approved:
//! the scenario's `@subject` owner, and every subject adopting the
//! task's change ([`crate::brief::attested_briefs`]). Each refusal is an
//! `unreviewed-promotion` naming the subject and its canon `brief.md`
//! (with the `Source:` pointer to write, for a change from an external
//! plan), as the ship guard prints it. `--override-reason` attests anyway and
//! records a [`BriefOverride`] (reason, waived refusals, actor) on the
//! record, which `canon status` and `canon gate check` list. A subject
//! with no brief to answer is unaffected. `canon reviews scenario` and `canon
//! findings create` are not refused.
//!
//! # Exit-code contract (`crate::gate`'s, unchanged)
//! `0` staged, `1` the authored record would be gate-red (a fabrication
//! marker, or a typed atom that fails vocabulary validation) or a brief
//! refuses it, `2`
//! usage-or-infra (an unknown/ungrammatical task, no plan corpus, a
//! malformed flag combination, a line separator in a document-bound
//! field, an unparseable typed-atoms file, a tier write failure). Each
//! grade matches what `canon tasks done` returns for the SAME condition,
//! so the operator sees one verdict, earlier.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::advisory::Tolerance;
use crate::brief::Carried;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::{evidence_staging_dir, typed_evidence_contract_for_task};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_gate::review_gate::{in_effect_reviews, looks_by, review_gap, ReviewGapKind};
use canon_gate::{
    find_signer_by_principal, load_allowed_signers, scan_note_text, verify_and_wrap_signature,
    ApprovalError, FailureClass, GateContext, GateCtx, Violation,
};
use canon_ingest::task_rows::first_row_line_break;
use canon_model::approval::{
    dsse_pae, ApprovalKey, RiskApprovalStatement, ED25519_ALGORITHM, RISK_APPROVAL_PAYLOAD_TYPE,
};
use canon_model::{
    Actor, AuditResult, BriefOverride, ChangeId, Envelope, EvidenceApproval, EvidenceAudit,
    EvidenceRecord, EvidenceVerdict, PreservationEvent, PreservationEventType, PreservationObject,
    PreservationOutcome, ProjectId, ProofLevel, ProvenanceRef, RawRecord, RecordKind, ReportFormat,
    Review, RoleId, RunId, Scenario, ScenarioId, SessionId, Sha, SpecDigest, TaskId,
    WaivedViolation,
};
use canon_policy::SchemaRegistry;
use canon_store::evidence_files::file_of;
use canon_store::git_tier::GitTier;
use canon_store::storage::Attachments;
use canon_store::tier::{RawWrite, StoredRecord, Tier, TierQuery};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

/// What `canon evidence add` tells the agent when a brief refuses the
/// attestation (0.16 M7): the stop belongs at the brief.
fn brief_stop() -> String {
    format!(
        "stop and get the human's answer to the brief: nothing is built or attested for a subject before its brief is approved. Show it (`canon briefs get --body`), ask with the harness question tool, and on their explicit approval record it with `canon briefs approve --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or they approve {page}); never unset your role to run it; to attest anyway, pass --override-reason <text>, which is recorded on the evidence record",
        page = crate::served::approval_place()
    )
}

/// The refusal for a note a fabrication-marker scan rejected: one line per
/// violation, exit 1 like every other gate-red refusal of this command
/// (0.18 D5, #32).
fn fabricated(violations: &[Violation]) -> CliError {
    crate::cli_error::failed("EVIDENCE_NOTE_INVALID", violations.iter().map(Violation::line).collect::<Vec<_>>().join("\n")).hint(atip::Hint::text("replace the placeholder in --summary / --command-result with what was actually run and observed, or bind the artifact that backs the claim (`--artifact <file>`, `--report junit:<path>`)"))
}

/// The code of a refused binding: the file is not usable (`INVALID`), is not there (`NOT_FOUND`) or may not be bound (`DENIED`).
fn binding_code(kind: crate::evidence_attach::BindKind) -> &'static str {
    use crate::evidence_attach::BindKind;
    match kind {
        BindKind::Invalid => "EVIDENCE_BINDING_INVALID",
        BindKind::NotFound => "EVIDENCE_BINDING_NOT_FOUND",
        BindKind::Denied => "EVIDENCE_BINDING_DENIED",
        BindKind::Unavailable => "EVIDENCE_BINDING_UNAVAILABLE",
    }
}

/// A `--artifact`/`--report` binding refusal, with the exit its kind
/// carries. A usage refusal always has a hint and names its flag when one
/// caused it.
fn bind_refusal(error: &crate::evidence_attach::BindError) -> CliError {
    use crate::evidence_attach::BindError;
    match error {
        BindError::Usage { message, hint, field, kind, .. } => {
            let refusal = crate::cli_error::refused(binding_code(*kind), message.as_str()).hint(atip::Hint::text(hint.as_str()));
            match field {
                Some(flag) => refusal.field(*flag),
                None => refusal,
            }
        }
        BindError::Contradiction(message) => crate::cli_error::failed("EVIDENCE_REPORT_CONFLICT", message.as_str()).hint(atip::Hint::text("make the claim match the report: re-run the suite, or correct the outcome you declared (`canon schema evidence.add` lists the flags)")),
    }
}

/// The steps digest of each scenario of `project`, by id, for evidence about `commit` (0.68): of the text in a commit `--rev`
/// names, and of the text as it stands for a scenario that commit has no readable text of. A server judges every commit by the
/// text as it stands: the scenarios are among its records, and a copy left in the product's commit is not theirs.
fn steps_digests(
    repo: &Path,
    commit: &crate::git_rev::Bound,
    project: &ProjectId,
) -> Result<BTreeMap<String, SpecDigest>, crate::cli_error::CliError> {
    let mut digests = crate::inventory::steps_digests(repo, project, None)?.unwrap_or_default();
    if commit.named && !crate::served::served() {
        let there = crate::inventory::steps_digests(repo, project, Some(commit.sha.as_str()))?;
        digests.extend(there.unwrap_or_default());
    }
    Ok(digests)
}

/// The declared evidence that waits in staging for `canon gate promote`: recorded, though no gate counts it yet. A record that
/// does not read is no record, and promotion refuses it.
pub(crate) fn staged(ledger_root: &Path) -> Result<Vec<EvidenceRecord>, CliError> {
    let read = GitTier::new(evidence_staging_dir(ledger_root))
        .read_shared(&TierQuery::kind(RecordKind::Evidence))
        .map_err(|e| {
            crate::read_cause::repo_error(format!("the staged evidence cannot be read: {e}"))
        })?;
    let (mut records, _) = canon_model::validate_evidence_batch(&read.records);
    records.retain(|record| !record.is_audit());
    Ok(records)
}

/// The blockers whose fix `recorder` looked at and that wait for this evidence of `scenario` (0.68), as `<change>#<round>.<seq>`.
fn own_looks(
    ctx: &GateContext,
    project: &ProjectId,
    scenario: &ScenarioId,
    recorder: &Actor,
) -> Vec<String> {
    canon_gate::spec_coverage::latest_scenario(ctx, project, scenario).map_or_default(|scenario| {
        looks_by(ctx, scenario, recorder)
            .iter()
            .map(canon_gate::review_gate::FixedBlocker::id)
            .collect()
    })
}

/// What a recorder that looked at a fix is told of `scenario`, one of whose `blockers` waits for this evidence.
fn own_look_line(scenario: &ScenarioId, blockers: &[String], recorder: &Actor) -> String {
    let session = recorder
        .session_id
        .as_ref()
        .map_or_else(String::new, |session| format!(" (session `{session}`)"));
    format!(
        "`{}`{session} looked at the fix of blocker(s) {}, which wait for the first evidence of `{}` since they were closed; whoever read a fix does not record that evidence",
        recorder.agent_id,
        blockers.join(", "),
        scenario.as_str()
    )
}

const OWN_LOOK_HINT: &str = "whoever fixed it, or CI, records this run; after that you may record evidence of it as before. If you wrote the fix yourself, have another session look at it";

/// The refusal of evidence its recorder may not be the first to record ([`own_looks`]), one line for each scenario.
fn own_look_refusal(lines: &[String]) -> CliError {
    crate::cli_error::refused(
        "EVIDENCE_DENIED",
        format!("{}; no record is written", lines.join("; ")),
    )
    .reason("SELF_REVIEW")
    .hint(atip::Hint::text(OWN_LOOK_HINT))
}

/// The gate's view of the repository, as every check here reads it.
fn load_gate_context(repo: &Path) -> Result<GateContext, String> {
    GateContext::load(
        GateCtx::from_repo(repo),
        &SchemaRegistry::load(),
        Utc::now(),
    )
    .map_err(|e| e.to_string())
}

/// [`load_gate_context`] with the scenario index as a refresh would leave it, in memory ([`crate::inventory::overlay_stale_index`]):
/// what a writer reads, so that a refusal writes nothing; the refresh itself runs once the call is past its last refusal
/// (`refresh_stale_index`, before the first record is staged). Records are picked only over an index that is current, so
/// there is then nothing to lay over it.
fn load_gate_context_refreshed(
    repo: &Path,
    picked: Option<&crate::record_scope::Scope>,
) -> Result<GateContext, String> {
    let Some(picked) = picked else {
        let mut context = load_gate_context(repo)?;
        crate::inventory::overlay_stale_index(&mut context);
        return Ok(context);
    };
    let mut context = GateContext::load_over(
        GateCtx::from_repo(repo),
        picked.records.clone(),
        &SchemaRegistry::load(),
        Utc::now(),
    )
    .map_err(|e| e.to_string())?;
    crate::set_aside::attach(&mut context);
    Ok(context)
}

/// The brief refusals for this attestation (module doc, 0.16 M7): one
/// `unreviewed-promotion` per subject it attests for whose brief
/// [`crate::brief::brief_of`] reads as enforced and not approved, the
/// class and subject the ship guard's brief check prints. The subjects
/// come from [`crate::brief::attested_briefs`]: the scenario's
/// `@subject` owner and every subject adopting the task's change.
///
/// Beside them, the briefs edited since an approval that holds (0.62.2), which refuse nothing.
fn brief_refusals(
    repo: &Path,
    ctx: &GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    task_id: Option<&TaskId>,
    scenario: Option<(&ProjectId, &ScenarioId)>,
) -> Result<(Vec<BriefRefusal>, Vec<Carried>), CliError> {
    let what = [
        scenario.map(|(_, s)| s.as_str().to_string()),
        task_id.map(ToString::to_string),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" and ");
    let attested = crate::brief::attested_briefs(repo, ctx, flow_changes, task_id, scenario);
    // 0.31: a brief in the 0.30 format is not judged but refused, approved or not, and `--override-reason` does not waive it.
    let mut old: Vec<crate::old_briefs::OldBrief> = Vec::new();
    for found in attested
        .iter()
        .filter_map(|(_, brief)| brief.old_format.as_ref())
        .cloned()
        .chain(crate::brief::old_format_governing(
            repo,
            ctx,
            flow_changes,
            task_id,
            scenario,
        ))
    {
        if !old.contains(&found) {
            old.push(found);
        }
    }
    if let Some(error) = crate::old_briefs::refusal(&old) {
        return Err(error);
    }
    let carried = carried_among(ctx, &attested);
    let refusals = attested
        .into_iter()
        .filter(|(_, brief)| brief.enforced)
        .map(|(subject, brief)| BriefRefusal {
            violation: unapproved(&what, subject.subject_id.as_str(), &brief),
            changed: brief.changed,
        })
        .collect();
    Ok((refusals, carried))
}

/// The briefs among `attested` whose approval holds past an edit, each once.
fn carried_among(
    ctx: &GateContext,
    attested: &[(&canon_model::Subject, crate::brief::BriefStatus)],
) -> Vec<Carried> {
    let mut out: Vec<Carried> = Vec::new();
    for (_, brief) in attested {
        if let Some(found) = crate::brief::carried(ctx, brief).filter(|found| !out.contains(found))
        {
            out.push(found);
        }
    }
    out
}

/// One brief refusal: the `unreviewed-promotion` violation it prints, and
/// whether the brief was approved once and edited since (the code readers
/// branch on is `BRIEF_APPROVAL_STALE` then, `BRIEF_APPROVAL_REQUIRED`
/// otherwise). Carried as a field, not read back out of the refusal text.
#[derive(Clone)]
struct BriefRefusal {
    violation: Violation,
    changed: bool,
}

impl BriefRefusal {
    /// The code a reader branches on.
    fn code(&self) -> &'static str {
        if self.changed {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        }
    }

    fn error(&self) -> CliError {
        crate::cli_error::failed(self.code(), self.violation.line())
            .hint(atip::Hint::text(brief_stop()))
    }
}

/// `--verdict`'s clap `value_parser`. Kebab-cased on the CLI, matching
/// `crate::divergence::parse_status`'s established spelling for a
/// snake_case-serialized model enum, and exhaustive over
/// [`EvidenceVerdict`] — including `divergent`, which is the one verdict
/// `canon_gate::gate_task` treats as blocking. Authoring it is a real
/// operation ("the evidence says this did NOT hold"), not a mistake to
/// be prevented here; refusing to flip on it is the gate's job.
pub fn verdict_parser() -> impl clap::builder::TypedValueParser<Value = EvidenceVerdict> {
    crate::cli_error::closed_set(["faithful", "not-applicable", "divergent"], parse_verdict)
}

/// A `canon evidence add` value that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum EvidenceArgError {
    /// `--verdict` outside the three verdicts.
    #[error(
        "`{0}` is not an evidence verdict — expected one of: faithful, not-applicable, divergent"
    )]
    UnknownVerdict(String),
    /// A `--surface-ref` that is empty, padded or multi-line.
    #[error("surface refs must be non-empty, trimmed, and contain no line separators or NUL")]
    SurfaceRefMalformed,
    /// An `effect:` ref whose slug is not kebab-case.
    #[error("effect surface refs must use `effect:<kebab-slug>`")]
    EffectRefMalformed,
    /// A path ref that is absolute or leaves the repository.
    #[error("path surface refs must be repository-relative and stay inside the repository")]
    PathRefOutside,
}

/// `--verdict`'s clap `value_parser`.
pub fn parse_verdict(s: &str) -> Result<EvidenceVerdict, EvidenceArgError> {
    match s {
        "faithful" => Ok(EvidenceVerdict::Faithful),
        "not-applicable" => Ok(EvidenceVerdict::NotApplicable),
        "divergent" => Ok(EvidenceVerdict::Divergent),
        other => Err(EvidenceArgError::UnknownVerdict(other.to_string())),
    }
}

/// Validate one explicit risk-surface binding. Effects use the unambiguous
/// `effect:<kebab-slug>` form; all other refs are repository-relative paths.
/// This validates shape only — the CLI still records an attestation, not
/// proof that the caller's ref equals the changed paths.
/// The clap parser of `--surface-ref`: it takes the text; [`parse_surface_ref`] judges it in the stateless stage (`arg_rules::semantic`).
pub fn accept_surface_ref(s: &str) -> Result<String, std::convert::Infallible> {
    Ok(s.to_string())
}

/// Says `SURFACE_REF_UNMATCHED` for each `--surface-ref` value that is not `effect:...` and matches no file of the
/// working tree (0.39): a surface ref is a path pattern from the repository root ([`canon_model::path_glob`]), and
/// evidence that declares one nothing matches can never go stale. The value is recorded as given. Nothing is said
/// when git cannot list the files.
fn warn_unmatched_surface_refs(repo: &Path, values: &[String]) {
    let paths: Vec<&String> = values
        .iter()
        .filter(|value| !value.starts_with("effect:"))
        .collect();
    if paths.is_empty() {
        return;
    }
    let Some(files) = crate::git_rev::worktree_files(repo) else {
        return;
    };
    for value in paths {
        let glob = canon_model::path_glob::Glob::new(value, canon_model::path_glob::Anchor::Root);
        if !files.iter().any(|file| file == value || glob.matches(file)) {
            crate::json_out::warn_at(
                "SURFACE_REF_UNMATCHED",
                Some("/surfaceRef"),
                format!("--surface-ref `{value}` matches no file of {}, so this evidence never goes stale for it; it is a path pattern from the repository root (`src/` or `src` the directory, `src/**`, `src/*.rs`; `*` and `?` stop at `/`, `**` does not), recorded as given", crate::served::or("the working tree", "the repository")),
            );
        }
    }
}

pub fn parse_surface_ref(s: &str) -> Result<String, EvidenceArgError> {
    if s.is_empty() || s.trim() != s || s.contains('\n') || s.contains('\r') || s.contains('\0') {
        return Err(EvidenceArgError::SurfaceRefMalformed);
    }
    if let Some(effect) = s.strip_prefix("effect:") {
        if effect.is_empty()
            || !effect.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
            })
        {
            return Err(EvidenceArgError::EffectRefMalformed);
        }
        return Ok(s.to_string());
    }
    let path = std::path::Path::new(s);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(EvidenceArgError::PathRefOutside);
    }
    Ok(s.to_string())
}

fn normalized_strings(values: &[String]) -> Vec<String> {
    let mut values = values.to_vec();
    values.sort_unstable();
    values.dedup();
    values
}

/// One `canon evidence add` invocation's already-parsed flags.
///
/// A named struct rather than a positional parameter list: thirteen
/// arguments, of which `kind`/`evidence_ref`/`summary`/`command_result`/
/// `actor_id`/`surface_ref`/`approval_by` are plain strings — every adjacent
/// pair of them would silently compile if transposed, and approval fields
/// end up in the permanent ledger body.
#[derive(Debug)]
pub struct EvidenceArgs {
    /// The plan task this evidence attests to, validated against the
    /// live plan corpus by [`crate::dispatch::validate_task_binding`]
    /// rather than merely grammar-checked. `None` for a SCENARIO-keyed
    /// attestation (s44): the spec corpus is a first-class attestation
    /// subject, not only a secondary join hanging off a task.
    /// At least one of `task_id`/`scenario_id` is required — a record
    /// with neither carries no coverage subject at all
    /// (`canon_gate::coverage::CellSubject::of` returns `None`) and
    /// could never be read back by any gate.
    pub task_id: Option<TaskId>,
    /// The spec corpus this evidence's `scenario_id` belongs to. Canon
    /// keys a scenario by the COMPOSITE `(project_id, scenario_id)`
    /// (`Scenario`'s own `project_id` is required), so a scenario-keyed
    /// record without one cannot close that join — two spec roots may
    /// carry the same scenario id.
    pub project_id: Option<ProjectId>,
    /// The `evidence.kind` companion — what CLASS of evidence is being
    /// attested to (`test-run`, `review`, …). Free text on the untyped
    /// path; on the typed path it must match the task atom's declared
    /// kind, and the vocabulary is what constrains the domain.
    pub kind: String,
    /// The `evidence.ref` companion — the reference a reader can go
    /// resolve (a command line, a commit sha, a report path). NEVER
    /// resolved, executed, or checked by this command (module doc's
    /// attestation section): the record says what was claimed, not what
    /// was observed.
    pub evidence_ref: String,
    /// Explicit `--verification` judgment (`None` defaults to `faithful` or derived from bound report).
    pub verification: Option<EvidenceVerdict>,
    /// Explicit `--validation` judgment (exclusive with `--verification`, `--report`, and `add-all`).
    pub validation: Option<EvidenceVerdict>,
    /// The `evidence_note.summary` companion: the one line a flipped
    /// row's ` — ✅ ` suffix is built from. Absent, `canon_gate::
    /// gate_task` falls back to its own `default_evidence_text`. Refused
    /// when it carries a line separator — it is written into a plan
    /// document as one row (module doc).
    pub summary: Option<String>,
    /// The `evidence_note.command_result` companion — a captured
    /// command result. Requires `summary`: the companion's own
    /// deserialize makes `summary` mandatory, so a command-result-only
    /// note is unreadable to the gate rather than partially readable.
    /// Legitimately multi-line (it is pasted output), and never part of
    /// the row suffix, so the line-separator refusal does not apply.
    pub command_result: Option<String>,
    pub scenario_id: Option<ScenarioId>,
    pub run_id: Option<RunId>,
    /// Explicit risk binding, persisted on the EvidenceRecord. This is
    /// caller-supplied attestation data; gate checks fail closed whenever a
    /// configured rule cannot be matched to a current binding.
    pub surface_ref: Vec<String>,
    /// The attesting actor's id — the ATTRIBUTION half of what this
    /// command buys (module doc). Refused when it carries a line
    /// separator: with no `--summary`, `default_evidence_text` embeds it
    /// in the row suffix, making it the second injection vector.
    pub actor_id: String,
    /// REQUIRED (module doc): `canon_gate::promote` derives its
    /// `run_seq` partition key from `actor.role`, and refuses a record
    /// that carries none.
    pub role: RoleId,
    /// The attesting session, recorded as `actor.session_id`. Under
    /// `require_review.distinct_actor` a review from this session does
    /// not count for the scenario.
    pub session_id: Option<SessionId>,
    /// Optional authenticated approval. A complete approval additionally
    /// requires a detached SSH signature and exact artifact SHA binding.
    pub approval_by: Option<String>,
    pub approval_role: Option<RoleId>,
    pub approval_signature_file: Option<PathBuf>,
    /// RFC 3339 date-time covered by the external signature.
    pub approval_at: Option<String>,
    /// Signing meaning verified inside the DSSE statement (default `"approval"`).
    pub approval_meaning: String,
    /// Optional SPKI DER fingerprint (`sha256:<hex>`).
    pub fingerprint: Option<String>,
    /// Optional idempotency key for the `digital signature validation` preservation event.
    pub idempotency_key: Option<String>,
    /// The commit the evidence is about (`--rev`, resolved by the caller): its
    /// sha is persisted as `evidence_sha` and bound by an approval, with the
    /// code tree the command saw (0.28 D7b).
    pub commit: crate::git_rev::Bound,
    /// Experimental evidence binding: files bound by sha256
    /// ([`crate::evidence_attach`]). Never executed.
    pub artifacts: Vec<PathBuf>,
    /// Experimental evidence binding: parsed test reports.
    pub reports: Vec<(ReportFormat, PathBuf)>,
    /// Report cases to bind IN ADDITION to every case carrying the
    /// scenario id (repeatable; 0.14 D5).
    pub report_cases: Vec<String>,
    /// Optional explicit source test file inside the repository backing `--report` attachments (#285).
    pub test_file: Option<PathBuf>,
    /// `--proof` (0.56): where the code under test ran. `None` is `package` on a declared record; an audit has none.
    pub proof: Option<ProofLevel>,
    /// `--environment` (0.56): the host or device and the build, one non-blank line; required for `--proof live`
    /// ([`check_proof`] refuses it elsewhere).
    pub environment: Option<String>,
    /// `evidence add-all` (0.18 D1): one record per indexed scenario of
    /// `--project` that owns a case in the `--report`s
    /// ([`run_add_all`]).
    pub all_scenarios: bool,
    /// `--from-ci` (0.40): record the batch as a CI run, with the `ci` block the CI environment says ([`crate::ci_env`]).
    pub from_ci: bool,
    /// The artifact store's per-file size limit, in MiB.
    pub max_artifact_mib: u64,
    /// `--kind audit` only (0.15 D3): the external evaluator's id,
    /// version, and sha256, and what it concluded. Required together with
    /// `--kind audit`, refused on every other kind. The digest and result
    /// are validated here, not by clap, so a `canon status` suggestion
    /// with placeholders still parses as printed.
    pub evaluator_id: Option<String>,
    pub evaluator_version: Option<String>,
    pub evaluator_digest: Option<String>,
    pub audit_result: Option<String>,
    /// 0.16 M7: attest anyway while a subject this record attests for has
    /// an enforced, unapproved brief ([`brief_refusals`]); recorded on the
    /// record as its [`BriefOverride`], with the actor.
    pub override_reason: Option<String>,
    /// `--workflow` and `--step` (0.58): the tag every record of the run carries, checked before anything is written.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2): whether this run promotes
    /// the record it stages ([`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

impl EvidenceArgs {
    /// The command path this invocation is, for `meta.command` and next steps: an audit is `evidence audit`.
    fn command(&self) -> &'static str {
        if self.all_scenarios {
            "evidence add-all"
        } else if self.kind == AUDIT_KIND {
            "evidence audit"
        } else {
            "evidence add"
        }
    }

    /// [`Self::command`] as the human lines name it.
    fn full(&self) -> String {
        format!("canon {}", self.command())
    }
}

/// The `--kind` value that marks an audited outcome (0.15 D3).
pub const AUDIT_KIND: &str = "audit";

/// `--audit-result`'s accepted values.
fn parse_audit_result(s: &str) -> Result<AuditResult, String> {
    match s {
        "confirmed" => Ok(AuditResult::Confirmed),
        "refuted" => Ok(AuditResult::Refuted),
        "indeterminate" => Ok(AuditResult::Indeterminate),
        other => Err(format!("--audit-result `{other}` is not an audit result — expected one of: confirmed, refuted, indeterminate")),
    }
}

/// `--evaluator-digest`: a sha256, 64 lowercase hex characters, as every
/// other digest canon records.
fn parse_sha256(s: &str) -> Result<String, String> {
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(s.to_string())
    } else {
        Err("not a sha256: expected 64 lowercase hex characters".to_string())
    }
}

/// The verdict an audit record carries, derived from its result so a
/// reader that ignores `audit` still fails closed on a refutation:
/// `confirmed` → faithful, `refuted` → divergent, `indeterminate` →
/// not-applicable. The gate never reads it as the scenario's declared
/// verdict — audits are folded apart (`canon_gate::audit`).
pub fn audit_verdict(result: AuditResult) -> EvidenceVerdict {
    match result {
        AuditResult::Confirmed => EvidenceVerdict::Faithful,
        AuditResult::Refuted => EvidenceVerdict::Divergent,
        AuditResult::Indeterminate => EvidenceVerdict::NotApplicable,
    }
}

/// The refusal of an argument: what is wrong, and the argument at fault as the command line writes it (spec 7.1.1).
#[derive(Debug, Clone)]
struct ArgRefusal {
    message: String,
    field: Option<&'static str>,
    /// The condition: a value the caller gave is wrong, one is missing, or two contradict each other.
    code: &'static str,
}

impl ArgRefusal {
    /// A value of `field` is empty, malformed or outside its form.
    fn at(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_INVALID",
        }
    }

    /// `field` needs an argument that was not given.
    fn required(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_REQUIRED",
        }
    }

    /// `field` contradicts another argument.
    fn conflict(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_ARGUMENT_CONFLICT",
        }
    }

    /// Neither a task nor a scenario was given: the record has no subject.
    fn subject_required(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field),
            code: "EVIDENCE_REQUIRED",
        }
    }

    /// `error` naming the argument at fault, when this refusal knows it.
    fn name(&self, error: CliError) -> CliError {
        match self.field {
            Some(field) => error.field(field),
            None => error,
        }
    }
}

/// The audit an `--kind audit` invocation records, or `None` for every
/// other kind (0.15 D3). The four evaluator/result flags are required
/// with `--kind audit` and refused elsewhere; the declared-record flags
/// the gate reads only off declared evidence (`--task`, `--verdict`,
/// `--surface-ref`, the approval set) are refused on an audit, so no
/// value is recorded that nothing would ever read.
fn audit_of(args: &EvidenceArgs) -> Result<Option<EvidenceAudit>, ArgRefusal> {
    let audit_flags = [
        ("--evaluator", args.evaluator_id.is_some()),
        ("--evaluator-version", args.evaluator_version.is_some()),
        ("--evaluator-digest", args.evaluator_digest.is_some()),
        ("--audit-result", args.audit_result.is_some()),
    ];
    if args.kind != AUDIT_KIND {
        let given: Vec<&str> = audit_flags
            .iter()
            .filter(|(_, set)| *set)
            .map(|(flag, _)| *flag)
            .collect();
        if given.is_empty() {
            return Ok(None);
        }
        return Err(ArgRefusal::conflict(
            given[0],
            format!(
                "{} belong(s) to `--class {AUDIT_KIND}` only; this record is `--class {}`",
                given.join(", "),
                args.kind
            ),
        ));
    }
    let missing: Vec<&str> = audit_flags
        .iter()
        .filter(|(_, set)| !*set)
        .map(|(flag, _)| *flag)
        .collect();
    if !missing.is_empty() {
        return Err(ArgRefusal::required(
            missing[0],
            format!(
                "`--class {AUDIT_KIND}` records an external evaluator's re-audit and needs {}; canon never generates or runs the audit, it records the evaluator's result",
                missing.join(", ")
            ),
        ));
    }
    let declared_only = [
        ("--task", args.task_id.is_some()),
        ("--verification", args.verification.is_some()),
        ("--validation", args.validation.is_some()),
        ("--surface-ref", !args.surface_ref.is_empty()),
        ("--approver", args.approval_by.is_some()),
        ("--approval-role", args.approval_role.is_some()),
        ("--signature-file", args.approval_signature_file.is_some()),
        ("--approval-at", args.approval_at.is_some()),
    ];
    let refused: Vec<&str> = declared_only
        .iter()
        .filter(|(_, set)| *set)
        .map(|(flag, _)| *flag)
        .collect();
    if !refused.is_empty() {
        return Err(ArgRefusal::conflict(
            refused[0],
            format!(
                "{} do(es) not apply to `--class {AUDIT_KIND}`: an audit re-checks one scenario (--scenario/--project), its verdict is its --audit-result, and it never flips a task or approves a risk",
                refused.join(", ")
            ),
        ));
    }
    if args.scenario_id.is_none() {
        return Err(ArgRefusal::required("--scenario", format!("`--class {AUDIT_KIND}` needs --scenario and --project: an audit re-checks one scenario's declared success")));
    }
    let (Some(evaluator_id), Some(evaluator_version), Some(evaluator_digest), Some(result)) = (
        &args.evaluator_id,
        &args.evaluator_version,
        &args.evaluator_digest,
        &args.audit_result,
    ) else {
        unreachable!("every audit flag is present, checked above");
    };
    for (flag, value) in [
        ("--evaluator", evaluator_id),
        ("--evaluator-version", evaluator_version),
    ] {
        if value.is_empty() || value.trim() != value || first_row_line_break(value).is_some() {
            return Err(ArgRefusal::at(
                flag,
                format!("{flag} must be a non-empty, trimmed, single-line value"),
            ));
        }
    }
    Ok(Some(EvidenceAudit {
        evaluator_id: evaluator_id.clone(),
        evaluator_version: evaluator_version.clone(),
        evaluator_digest: parse_sha256(evaluator_digest)
            .map_err(|message| ArgRefusal::at("--evaluator-digest", message))?,
        result: parse_audit_result(result)
            .map_err(|message| ArgRefusal::at("--audit-result", message))?,
    }))
}

/// Inputs shared by payload export and authenticated evidence staging.
#[derive(Debug)]
pub struct ApprovalPayloadArgs {
    pub task_id: Option<TaskId>,
    pub scenario_id: Option<ScenarioId>,
    pub project_id: Option<ProjectId>,
    pub run_id: Option<RunId>,
    pub artifact_sha: Sha,
    pub surface_ref: Vec<String>,
    pub approval_by: String,
    pub approval_at: String,
    pub meaning: String,
    pub fingerprint: Option<String>,
    pub json: bool,
}

struct ApprovalBinding {
    statement: RiskApprovalStatement,
    jcs_bytes: Vec<u8>,
    pae_bytes: Vec<u8>,
    surface: Vec<String>,
    effects: Vec<String>,
}

fn approval_binding(
    repo: &Path,
    args: &ApprovalPayloadArgs,
) -> Result<ApprovalBinding, ApprovalRefusal> {
    let subject = args
        .task_id
        .as_ref()
        .map(ToString::to_string)
        .or_else(|| args.scenario_id.as_ref().map(ToString::to_string))
        .ok_or_else(|| ArgRefusal::subject_required("--task", "give --task or --scenario"))?;
    if args.scenario_id.is_some() && args.project_id.is_none() {
        return Err(ArgRefusal::required("--project", "--scenario requires --project").into());
    }
    if args.approval_by.is_empty()
        || args.approval_by.trim() != args.approval_by
        || first_row_line_break(&args.approval_by).is_some()
    {
        return Err(ArgRefusal::at(
            "--approver",
            "--approver must be a non-empty trimmed single-line identity",
        )
        .into());
    }
    let at = canon_model::timestamp::parse_date_time(&args.approval_at).map_err(|error| {
        ArgRefusal::at(
            "--approval-at",
            format!("--approval-at is not an RFC 3339 date-time: {error}"),
        )
    })?;
    // An argument that is wrong is refused before any state is read: a surface ref that is no repository-relative path or `effect:<slug>` is the
    // same `EVIDENCE_ARGUMENT_INVALID` `canon evidence add` answers (the argument validator already stops one in the command line).
    for value in &args.surface_ref {
        parse_surface_ref(value).map_err(|error| {
            ArgRefusal::at(
                "--surface-ref",
                format!("--surface-ref `{value}` is invalid: {error}"),
            )
        })?;
    }
    // A task that names no task is the same refusal `canon evidence add` makes for it (`TASK_NOT_FOUND`, or the plan document's own code).
    if let Some(task) = &args.task_id {
        crate::dispatch::validate_task_binding(repo, task).map_err(|error| error.to_cli_error())?;
    }
    // The commit was resolved before this: a failure here is the repository's (git cannot run, the object is gone).
    let mut surface = canon_gate::risk::artifact_changed_paths(repo, &args.artifact_sha)
        .map_err(|error| crate::read_cause::repo_error(error.to_string()))?;
    surface.extend(
        args.surface_ref
            .iter()
            .filter(|value| value.starts_with("effect:"))
            .cloned(),
    );
    let surface = normalized_strings(&surface);
    let effects = normalized_strings(
        &surface
            .iter()
            .filter_map(|value| value.strip_prefix("effect:").map(str::to_string))
            .collect::<Vec<_>>(),
    );
    let fingerprint = args.fingerprint.clone().unwrap_or_else(|| {
        canon_gate::policy::allowed_signers_path(repo)
            .ok()
            .flatten()
            .and_then(|path| load_allowed_signers(&path).ok())
            .and_then(|signers| {
                find_signer_by_principal(&signers, &args.approval_by)
                    .map(|entry| entry.fingerprint.clone())
            })
            .unwrap_or_else(|| "sha256:<signer-spki-der-sha256>".to_string())
    });
    let statement = RiskApprovalStatement {
        signer: args.approval_by.clone(),
        signed_at: at.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
        meaning: args.meaning.clone(),
        key: ApprovalKey {
            algorithm: ED25519_ALGORITHM.to_string(),
            fingerprint,
        },
        subject,
        project: args.project_id.as_ref().map(ToString::to_string),
        artifact_sha: args.artifact_sha.to_string(),
        run: args.run_id.as_ref().map(ToString::to_string),
        surface: surface.clone(),
        effects: effects.clone(),
        role: "human".to_string(),
    };
    let jcs_bytes = statement.jcs_bytes().map_err(|err| {
        ApprovalRefusal::Refused(crate::cli_error::failed(
            "SERIALIZE_FAILED",
            format!("cannot serialize DSSE risk approval statement: {err}"),
        ))
    })?;
    let pae_bytes = dsse_pae(RISK_APPROVAL_PAYLOAD_TYPE, &jcs_bytes);
    Ok(ApprovalBinding {
        statement,
        jcs_bytes,
        pae_bytes,
        surface,
        effects,
    })
}

/// `canon evidence approval-payload --json`: the DSSE 1.0.2 statement and PAE bytes an external signer signs.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceApprovalPayloadReport {
    pub payload_type: String,
    pub statement: canon_model::approval::RiskApprovalStatement,
    /// The DSSE PAE bytes, standard base64-encoded.
    pub pae_base64: String,
    /// The DSSE PAE bytes, hex-encoded.
    pub payload_hex: String,
    /// The JCS statement JSON as UTF-8 text.
    pub payload: Option<String>,
    /// Example external signing command (Canon never reads private keys).
    pub signing_command: String,
    pub surface: Vec<String>,
    pub effects: Vec<String>,
}
impl crate::reports::Report for EvidenceApprovalPayloadReport {}

/// One record `canon evidence add` wrote, or found already written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceRecordEntry {
    #[serde(flatten)]
    pub landing: crate::retry::Landing,
    /// The task or scenario id the record is about.
    pub subject: String,
    /// `verdict <verdict>` or `audit <result>`.
    pub outcome: String,
    /// The step that follows (a single-subject add).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// `true` when an identical record already existed and nothing was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<bool>,
}

/// A case of `evidence add-all` that was not recorded: its scenario is not indexed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkippedCase {
    pub scenario_id: String,
    pub case: String,
    pub reason: &'static str,
}

/// A scenario of `evidence add-all` that was not recorded because a brief it answers to refuses it (0.48).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefSkipped {
    pub scenario_id: String,
    pub briefs: Vec<HeldBrief>,
}

/// A scenario of `evidence add-all` that was not recorded because its recorder looked at the fix of a blocker that waits for
/// this evidence (0.68).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LookSkipped {
    pub scenario_id: String,
    /// The blockers, as `<change>#<round>.<seq>`.
    pub blockers: Vec<String>,
}

/// A brief that stops a scenario: its change, its subject, and the code a single `evidence add` refuses with.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HeldBrief {
    pub change: String,
    pub subject: String,
    pub code: &'static str,
}

/// A review the new evidence makes stale, with the command that re-pins it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StaleReview {
    pub reviewer: String,
    pub scenario_id: String,
    pub repin: String,
}

/// `canon evidence add` and `canon evidence audit`: the records written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceAddReport {
    pub records: Vec<EvidenceRecordEntry>,
    /// `evidence add-all` only: cases skipped because their scenario is not indexed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<Vec<SkippedCase>>,
    /// `evidence add-all` only: the scenarios the batch skipped because a brief of theirs refuses them, empty when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_skipped: Option<Vec<BriefSkipped>>,
    /// `evidence add-all` only: the scenarios the batch skipped because the recorder looked at a fix that waits for their evidence, empty when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look_skipped: Option<Vec<LookSkipped>>,
    /// `evidence add-all` only: cases that carry no scenario id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cases_without_scenario_id: Option<usize>,
    pub stale_reviews: Vec<StaleReview>,
    /// The refusals `--override-reason` waived for these records (D12); empty when nothing was waived.
    pub overrides: Vec<crate::reports::Override>,
    /// `evidence add-all` only: what each `--report` held, case by case (`passed`, `failed`, `skipped`), counting the cases no scenario owns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<canon_model::CiReport>>,
    /// `evidence add-all` only: the scenarios of the project with evidence that no case of a report named, furthest behind HEAD first; retired and superseded ones are left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unnamed: Option<Vec<UnnamedScenario>>,
}

/// A scenario with evidence that no case of the reports of `evidence add-all` named.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnnamedScenario {
    pub scenario_id: String,
    /// How many commits HEAD has that the commit of its latest evidence does not; absent when git cannot say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits_behind: Option<u32>,
}

impl crate::reports::Report for EvidenceAddReport {
    /// 1.1: `reports` (a batch says how many cases each `--report` held). 1.2: `briefSkipped` (a batch says which scenarios a brief stopped).
    /// 1.3: `unnamed`. 1.4: `lookSkipped`. `evidence audit` shares the type and never writes any of them.
    const SCHEMA_VERSION: &'static str = "1.4";
}

/// Emit only the exact signable bytes to stdout; never stage or sign.
pub fn run_approval_payload(repo: &Path, args: &ApprovalPayloadArgs) -> u8 {
    use std::io::Write;
    let repo = resolve_repo_root(repo);
    if let Some(project_id) = &args.project_id {
        if let Err(error) = crate::inventory::require_spec_root(&repo, project_id) {
            return error.emit("canon evidence approval-payload", args.json);
        }
    }
    let bound = approval_binding(&repo, args).and_then(|bound| {
        ensure_scenario_indexed(&repo, args)?;
        Ok(bound)
    });
    match bound {
        Ok(binding) if args.json => {
            let hex: String = binding
                .pae_bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            crate::json_out::data(
                "evidence approval-payload",
                &EvidenceApprovalPayloadReport {
                    payload_type: RISK_APPROVAL_PAYLOAD_TYPE.to_string(),
                    statement: binding.statement,
                    pae_base64: BASE64_STANDARD.encode(&binding.pae_bytes),
                    payload_hex: hex,
                    payload: String::from_utf8(binding.jcs_bytes).ok(),
                    signing_command: "openssl pkeyutl -sign -rawin -inkey <key> -in <file>"
                        .to_string(),
                    surface: binding.surface,
                    effects: binding.effects,
                },
            );
            0
        }
        Ok(binding) => match std::io::stdout().lock().write_all(&binding.pae_bytes) {
            Ok(()) => 0,
            Err(error) => {
                crate::cli_error::refused("WRITE_FAILED", error.to_string()).hint(atip::Hint::text(crate::served::operators("check that the path is writable and the disk has room, then run the command again"))).emit("canon evidence approval-payload", false)
            }
        },
        Err(ApprovalRefusal::Refused(error)) => error.emit("canon evidence approval-payload", args.json),
        Err(ApprovalRefusal::Binding(error)) => {
            error.name(crate::cli_error::refused(error.code, error.message.clone()).hint(atip::Hint::text("fix what the message names, then run `canon evidence approval-payload` again (`canon schema evidence.approval-payload` lists the arguments)"))).emit("canon evidence approval-payload", args.json)
        }
    }
}

/// Why `approval-payload` printed no bytes.
enum ApprovalRefusal {
    /// The binding itself was refused by an argument (the refusal says which argument condition).
    Binding(ArgRefusal),
    /// A refusal that has its own code: a task that names no task in the plan corpus (`TASK_NOT_FOUND`), a plan document or git state that
    /// cannot be read, a scenario the index does not hold (`SCENARIO_INDEX_REQUIRED`).
    Refused(CliError),
}

impl From<ArgRefusal> for ApprovalRefusal {
    fn from(refusal: ArgRefusal) -> Self {
        Self::Binding(refusal)
    }
}

impl From<CliError> for ApprovalRefusal {
    fn from(error: CliError) -> Self {
        Self::Refused(error)
    }
}

/// Refuse a `--scenario` the scenario index does not hold: there is nothing a signer could attest to.
fn ensure_scenario_indexed(repo: &Path, args: &ApprovalPayloadArgs) -> Result<(), ApprovalRefusal> {
    let (Some(scenario), Some(project)) = (&args.scenario_id, &args.project_id) else {
        return Ok(());
    };
    let context = load_gate_context(repo)
        .map_err(|e| ApprovalRefusal::Refused(crate::read_cause::repo_error(e)))?;
    if canon_gate::spec_coverage::all_scenarios(&context)
        .iter()
        .any(|s| &s.project_id == project && &s.scenario_id == scenario)
    {
        return Ok(());
    }
    Err(ApprovalRefusal::Refused(
        crate::cli_error::refused("SCENARIO_INDEX_REQUIRED", format!("scenario `{scenario}` is not in the scenario index of spec root `{project}`; no bytes were produced")).hint(atip::Hint::text("run `canon inventory sync` so the spec root's scenarios are indexed (and check the id), then run `canon evidence approval-payload` again")),
    ))
}

/// `canon evidence add` (module doc). Returns the process exit code.
///
/// Order matters and is not incidental: every refusal below happens
/// BEFORE the single `staging.write` at the end, so a refused
/// invocation leaves the staging directory byte-identical — the same
/// "a refused add writes nothing" property `crate::review::run_add`
/// holds, and the reason `crate::dispatch::begin` validates its
/// `--task` before minting anything.
///
/// Not idempotent, deliberately: each call stamps a fresh `at`, so a
/// second identical invocation stages a SECOND record and `canon gate
/// promote` assigns it the next `run_seq`. That mirrors
/// `canon_gate::stage_divergence`, and it is the honest shape — two
/// attestations made at two times are two pieces of evidence, not one
/// re-stated.
pub fn run_add(repo: &Path, args: &EvidenceArgs) -> u8 {
    // `validate_task_binding` resolves `<repo>/canon.yaml` directly, no
    // ancestor walk of its own — so the walk happens HERE, once, exactly
    // as `crate::gate`'s every subcommand does it.
    let repo = resolve_repo_root(repo);
    // It writes evidence: no `canon.yaml`, no brief and no approval.
    let _one_answer = crate::one_answer::hold();
    // What it asks of the records before the write is asked again by the promotion and the next steps (#374).
    let _one_command = crate::record_scope::hold();
    let promote = match crate::write_mode::should_promote(&repo, args.promote) {
        Ok(promote) => promote,
        Err(error) => {
            return crate::read_cause::config_error(error.to_string())
                .emit(&args.full(), args.json);
        }
    };

    if args.kind.trim().is_empty() || args.evidence_ref.trim().is_empty() {
        return crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "--kind and --ref must both be non-empty; an empty companion narrows the gate's typed evidence slice to nothing").field(if args.kind.trim().is_empty() { "/class" } else { "/ref" }).hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
    }
    if args.validation.is_some() {
        if args.verification.is_some() {
            return crate::cli_error::refused(
                "INPUT_INVALID",
                "--validation cannot be combined with --verification; each evidence record carries exactly one judgment",
            )
            .reason("CONSTRAINT")
            .field("/validation")
            .hint(atip::Hint::text("record verification and validation as separate `canon evidence add` calls"))
            .emit(&args.full(), args.json);
        }
        if !args.reports.is_empty() {
            return crate::cli_error::refused(
                "INPUT_INVALID",
                "--validation cannot be combined with --report; use --artifact to bind validation files",
            )
            .reason("CONSTRAINT")
            .field("/validation")
            .hint(atip::Hint::text("drop --report and bind validation files with --artifact"))
            .emit(&args.full(), args.json);
        }
        if args.all_scenarios {
            return crate::cli_error::refused(
                "INPUT_INVALID",
                "--validation is not supported on `canon evidence add-all`",
            )
            .reason("CONSTRAINT")
            .field("/validation")
            .hint(atip::Hint::text("record validations per scenario with `canon evidence add --scenario <id> --validation <verdict>`"))
            .emit(&args.full(), args.json);
        }
    }
    if let Err(error) = check_all_scenarios_flags(args) {
        return error
            .name(
                crate::cli_error::refused(error.code, error.message.clone()).hint(
                    atip::Hint::text(
                        "`canon schema evidence.add` lists the accepted arguments and their forms",
                    ),
                ),
            )
            .emit(&args.full(), args.json);
    }
    // #104: an id no configured spec root carries is refused before
    // anything is staged, bound or written (`evidence add-all` included).
    if let Some(project_id) = &args.project_id {
        if let Err(error) = crate::inventory::require_spec_root(&repo, project_id) {
            return error.emit(&args.full(), args.json);
        }
    }
    let audit = match audit_of(args) {
        Ok(audit) => audit,
        Err(error) => {
            return error
                .name(
                    crate::cli_error::refused(error.code, error.message.clone())
                        .hint(atip::Hint::text(
                        "`canon schema evidence.add` lists the accepted arguments and their forms",
                    )),
                )
                .emit(&args.full(), args.json);
        }
    };
    // An audit's result is a claim; so is `--verification` or `--validation`. With none, a bound
    // report decides (`evidence_attach::bind`, #117).
    let claimed = match &audit {
        Some(audit) => Some(audit_verdict(audit.result)),
        None => args.verification.or(args.validation),
    };
    if let Some(reason) = &args.override_reason {
        if reason.trim().is_empty() || first_row_line_break(reason).is_some() {
            return crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "--override-reason must be one non-empty line; it is recorded on the evidence record as the accountable reason").field("/overrideReason").hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
        }
    }
    for surface in &args.surface_ref {
        if let Err(error) = parse_surface_ref(surface) {
            return crate::cli_error::refused(
                "EVIDENCE_ARGUMENT_INVALID",
                format!("--surface-ref `{surface}` is invalid: {error}"),
            )
            .field("/surfaceRef")
            .hint(atip::Hint::text(
                "`canon schema evidence.add` lists the accepted arguments and their forms",
            ))
            .emit(&args.full(), args.json);
        }
    }
    let approval_requested = args.approval_by.is_some()
        || args.approval_role.is_some()
        || args.approval_signature_file.is_some()
        || args.approval_at.is_some();
    if approval_requested {
        // Its arguments were checked by `validators::check` (`check_approval`); what is left reads the signature file.
        let signature_path = args
            .approval_signature_file
            .as_ref()
            .expect("approval_requested implies --signature-file");
        if !signature_path.is_file() {
            return crate::cli_error::refused("EVIDENCE_APPROVAL_INVALID", format!("detached signature file does not exist: {}", signature_path.display())).field("/signatureFile").reason("SIGNATURE_MISMATCH").hint(atip::Hint::text("pass --approver, --approval-role human, --signature-file and --approval-at together (--rev names the commit it binds); `canon evidence approval-payload` prints the bytes to sign")).emit(&args.full(), args.json);
        }
    }
    if args.summary.is_none() && args.command_result.is_some() {
        return crate::cli_error::refused("EVIDENCE_ARGUMENT_REQUIRED", "--command-result requires --summary; `canon_gate::evidence_note_of` requires `summary`, so a summary-less note is unparseable to the gate rather than partially read").field("/summary").hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
    }

    // The document-bound fields, refused before anything is staged
    // (module doc's injection section). Both of these — and ONLY these —
    // reach a plan document: `--summary` becomes the row's ` — ✅ `
    // suffix verbatim, and `--actor` becomes it via
    // `default_evidence_text` when no summary is given. Checked through
    // the row grammar's OWN separator set rather than a local `contains
    // ('\n')`, so this refusal and the write-back's cannot disagree about
    // which inputs are safe.
    for (flag, ptr, value) in [
        ("--summary", "/summary", args.summary.as_deref()),
        ("--actor", "/actor", Some(args.actor_id.as_str())),
    ] {
        let Some((offset, separator)) = value.and_then(first_row_line_break) else {
            continue;
        };
        return crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", format!("{flag} carries the line separator {separator:?} at byte offset {offset}; it is written into a plan document as ONE checkbox row, so a separator there appends a second row (a `- [x] ` one, if the value says so) that no evidence record backs")).field(ptr).hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
    }
    if args.all_scenarios {
        let attachments = match crate::artifacts::storage_of(&repo) {
            Ok(storage) => storage.attachments,
            Err(error) => return error.emit(&args.full(), args.json),
        };
        return run_add_all(&repo, args, promote, attachments);
    }

    // At least one coverage subject, checked before anything else
    // touches the corpus. A record with neither key is invisible to
    // every gate (`canon_gate::coverage::CellSubject::of` yields
    // `None`), so staging one would be writing an attestation nothing
    // can ever read back.
    if args.task_id.is_none() && args.scenario_id.is_none() {
        return crate::cli_error::refused("EVIDENCE_REQUIRED", "give --task, --scenario, or both; a record with neither carries no coverage subject and no gate can read it back").field("/task").hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
    }

    // A scenario-keyed record needs the COMPOSITE key, because
    // `Scenario`'s own `project_id` is required and two spec roots may
    // carry the same scenario id. Refused rather than defaulted: there
    // is no safe guess when `specs.roots[]` holds more than one entry.
    if args.scenario_id.is_some() && args.project_id.is_none() {
        return crate::cli_error::refused("EVIDENCE_ARGUMENT_REQUIRED", "--scenario needs --project; canon keys a scenario by the composite (project_id, scenario_id) and two spec roots may carry the same scenario id").field("/project").hint(atip::Hint::text("`canon schema evidence.add` lists the accepted arguments and their forms")).emit(&args.full(), args.json);
    }

    // The SAME plan-corpus admission `canon runs create --task` makes
    // (module doc) — an id no import pass would persist as a `Task`
    // record is not an id evidence may be attested against. Skipped
    // entirely for a scenario-only record: there is no task to admit.
    if let Some(task_id) = &args.task_id {
        if let Err(e) = crate::dispatch::validate_task_binding(&repo, task_id) {
            return e.to_cli_error().emit(&args.full(), args.json);
        }
    }
    let attachments = match crate::artifacts::storage_of(&repo) {
        Ok(storage) => storage.attachments,
        Err(error) => return error.emit(&args.full(), args.json),
    };

    // A summary is allowed with or without a task (0.14 D5, dogfood F8:
    // refusing it on scenario-only evidence pushed an agent into
    // inventing a scenario→task mapping just to keep its notes). Only a
    // task-keyed record's flip turns it into a row suffix.
    if let Some(summary) = &args.summary {
        // The gate's own scan, run here so a fabricated note is refused
        // while it is still a flag value — after `canon gate promote`
        // the record is in the append-only committed ledger and the
        // refusal is no longer fixable by re-running the command.
        let subject = match (&args.task_id, &args.scenario_id) {
            (Some(task_id), _) => task_id.to_string(),
            (None, Some(scenario_id)) => scenario_id.as_str().to_string(),
            (None, None) => unreachable!("one of --task/--scenario is required, checked above"),
        };
        // Worded and exited like every other gate-red refusal of this
        // command (0.18 D5, #32): `refused —`, exit 1.
        let violations = scan_note_text(&subject, summary, args.command_result.as_deref());
        if !violations.is_empty() {
            return fabricated(&violations).emit(&args.full(), args.json);
        }
    }

    // The typed `{kind, ref}` contract, read through the gate's own
    // resolution (module doc). `Ok(None)` = the free path, where the
    // gate accepts any non-`Divergent` record for this task regardless
    // of kind, so there is nothing to check. A scenario-only record has
    // no task atom to bind a contract to, so the whole step is skipped.
    if let Some(task_id) = &args.task_id {
        match typed_evidence_contract_for_task(&repo, task_id) {
            Ok(Some(contract))
                if contract.kind != args.kind || contract.evidence_ref != args.evidence_ref =>
            {
                return crate::cli_error::failed("EVIDENCE_CONTRACT_CONFLICT", format!("{} declares a typed evidence contract kind=`{}` ref=`{}`, but this record carries kind=`{}` ref=`{}`; `canon tasks done` narrows to records matching the atom exactly, so this one would be refused as an unevidenced flip",
                    task_id, contract.kind, contract.evidence_ref, args.kind, args.evidence_ref
                )).hint(atip::Hint::text("pass --kind and --ref exactly as the plan task's typed evidence contract declares them")).emit(&args.full(), args.json);
            }
            Ok(_) => {}
            Err(e) => {
                return e.to_cli_error().emit(&args.full(), args.json);
            }
        }
    }
    // 0.16 M7: nothing is attested for a subject whose brief awaits the
    // human's answer (module doc). Before anything is bound or staged.
    // What a scenario's evidence turns on is picked, and no other record is opened (#374); what of all the evidence does
    // not read is told by the index, as an audit asks. A task's `next:` lists every subject, so that reads every record.
    let picked = match (&args.task_id, &args.scenario_id) {
        (None, Some(scenario)) => crate::record_scope::Scope::of_scenarios(
            &repo,
            &GateCtx::from_repo(&repo).ledger_root,
            std::slice::from_ref(scenario),
        ),
        _ => None,
    };
    let mut gate_context = match load_gate_context_refreshed(&repo, picked.as_ref()) {
        Ok(ctx) => ctx,
        Err(e) => {
            return crate::read_cause::repo_error(e).emit(&args.full(), args.json);
        }
    };
    // an audit answers the verdict in force; recording new evidence is how a gap is closed, and goes on
    if args.kind == AUDIT_KIND {
        if let Err(error) = crate::round_cap::whole_evidence(&gate_context) {
            return error.emit(&args.full(), args.json);
        }
    }
    if let (Some(project), Some(scenario)) = (&args.project_id, &args.scenario_id) {
        if let Some(error) =
            crate::scenario_state::closed_refusal(&gate_context.scenario_states, project, scenario)
        {
            return error.emit(&args.full(), args.json);
        }
    }
    let (refusals, carried) = match brief_refusals(
        &repo,
        &gate_context,
        &crate::brief_check::FlowChangesIndex::lazy(),
        args.task_id.as_ref(),
        args.project_id.as_ref().zip(args.scenario_id.as_ref()),
    ) {
        Ok(found) => found,
        Err(error) => return error.emit(&args.full(), args.json),
    };
    let mut tolerance = Tolerance::of(&repo);
    if let Err(error) = report_brief_refusals(args, &refusals, &mut tolerance) {
        return error.emit(&args.full(), args.json);
    }
    crate::brief::say_carried("canon evidence add", &carried);
    let brief_override = brief_override_of(args, &refusals);
    // Experimental binding: read (never run) the files the caller names,
    // before anything is staged, so a refused binding leaves no record.
    if args.test_file.is_some() && args.reports.is_empty() {
        return crate::cli_error::refused(
            "INPUT_INVALID",
            "`--test-file` names the source test file for a `--report`; no `--report` was given",
        )
        .reason("CONSTRAINT")
        .field("/test-file")
        .hint(atip::Hint::text(
            "pass `--report <format>:<path>` alongside `--test-file <path>`, or omit `--test-file`",
        ))
        .emit(&args.full(), args.json);
    }
    if !args.report_cases.is_empty() && args.reports.is_empty() {
        return crate::cli_error::refused(
            "EVIDENCE_ARGUMENT_REQUIRED",
            "--report-case names a case in a --report; none was given",
        )
        .field("/report")
        .hint(atip::Hint::text(
            "`canon schema evidence.add` lists the accepted arguments and their forms",
        ))
        .emit(&args.full(), args.json);
    }
    let bound = match crate::evidence_attach::bind(&crate::evidence_attach::BindRequest {
        repo: &repo,
        artifacts: &args
            .artifacts
            .iter()
            .map(|value| crate::evidence_attach::parse_artifact(value).1)
            .collect::<Vec<_>>(),
        reports: &args.reports,
        report_cases: &args.report_cases,
        test_file: args.test_file.as_deref(),
        scenario_id: args.scenario_id.as_ref().map(ScenarioId::as_str),
        // 0.18 D1: a task's report with no scenario to match binds all
        // of it, so a faithful verdict needs every case to pass.
        all_cases: args.task_id.is_some()
            && args.scenario_id.is_none()
            && args.report_cases.is_empty(),
        verdict: claimed,
        max_bytes: args
            .max_artifact_mib
            .saturating_mul(canon_gate::artifact_store::MIB),
    }) {
        Ok(bound) => bound,
        Err(error) => {
            return bind_refusal(&error).emit(&args.full(), args.json);
        }
    };

    let verdict = bound.verdict;
    let ledger_root = gate_context.ctx.ledger_root.clone();
    // 0.58: the workflow tag, checked in every change the record belongs to before anything is written.
    let tag = {
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        let mut changes: Vec<ChangeId> = args.task_id.iter().map(TaskId::change_id).collect();
        if let (Some(project), Some(scenario)) = (&args.project_id, &args.scenario_id) {
            changes.extend(flows.changes_of(&repo, project, scenario).iter().cloned());
        }
        changes.dedup();
        match crate::workflow::commands::check_tag(
            &repo,
            args.workflow.as_deref(),
            args.step.as_deref(),
            &changes,
            &mut tolerance,
        ) {
            Ok(tag) => tag,
            Err(error) => return error.emit(&args.full(), args.json),
        }
    };

    if approval_requested {
        if let Err(err) = crate::op_journal::reconcile_ops(&repo) {
            return err.into_cli_error().emit(&args.full(), args.json);
        }
        if let Some(key) = args.idempotency_key.as_deref() {
            if crate::op_journal::find_by_idempotency_key(&repo, key).is_some() {
                crate::json_out::mark_unchanged();
                crate::say!(
                    args.json,
                    "canon evidence add: unchanged — idempotency key `{key}` already recorded; nothing written"
                );
                if args.json {
                    crate::json_out::data(
                        args.command(),
                        &EvidenceAddReport {
                            records: Vec::new(),
                            skipped: None,
                            brief_skipped: None,
                            look_skipped: None,
                            cases_without_scenario_id: None,
                            reports: None,
                            unnamed: None,
                            stale_reviews: Vec::new(),
                            overrides: overrides_of(args, &refusals),
                        },
                    );
                }
                return 0;
            }
        }
    }

    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(&args.full(), args.json),
    };
    let steps_digest = match (&args.project_id, &args.scenario_id) {
        (Some(project), Some(scenario)) => match steps_digests(&repo, &args.commit, project) {
            Ok(mut digests) => digests.remove(scenario.as_str()),
            Err(error) => return error.emit(&args.full(), args.json),
        },
        _ => None,
    };
    let at = Utc::now();
    let mut actor = Actor::new(args.actor_id.as_str(), args.role.clone());
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    if let (Some(project), Some(scenario), None) = (&args.project_id, &args.scenario_id, &audit) {
        crate::brief_findings::attach(&mut gate_context);
        let blockers = own_looks(&gate_context, project, scenario, &actor);
        if !blockers.is_empty() {
            return own_look_refusal(&[own_look_line(scenario, &blockers, &actor)])
                .emit(&args.full(), args.json);
        }
    }
    let authority = crate::authority::for_policy(&repo);
    let env = Envelope::current(RecordKind::Evidence, at, actor).with_authority(authority);
    let mut record = if let Some(val) = args.validation {
        EvidenceRecord::new_validation(
            env,
            args.task_id.clone(),
            args.scenario_id.clone(),
            args.run_id,
            val,
        )
    } else {
        EvidenceRecord::new(
            env,
            args.task_id.clone(),
            args.scenario_id.clone(),
            args.run_id,
            verdict,
        )
    }
    .with_attachments(bound.attachments.clone())
    .with_evidence_sha(args.commit.sha.clone())
    .with_code(&args.commit.code_tree, args.commit.worktree_dirty)
    .with_steps_digest(steps_digest);
    if let Some(brief_override) = brief_override {
        record = record.with_brief_override(brief_override);
    }
    if let Some((workflow, step)) = &tag {
        record = record.with_workflow_tag(workflow, step);
    }
    if let Some(audit) = audit {
        record = record.with_audit(audit);
    } else {
        record = with_proof_of(record, args);
    }
    let record_audit_result = record.audit.as_ref().map(|a| a.result);
    if !args.surface_ref.is_empty() {
        warn_unmatched_surface_refs(&repo, &args.surface_ref);
        record = record.with_surface_ref(normalized_strings(&args.surface_ref));
    }
    if let Some(project_id) = &args.project_id {
        record = record.with_project_id(project_id.clone());
    }
    record.envelope.advisory = tolerance.mark();
    record.approval_carried = carried.into_iter().map(|carried| carried.note).collect();
    let mut pending_sig_event: Option<(String, PreservationEvent)> = None;
    if approval_requested {
        let approver = args
            .approval_by
            .as_ref()
            .expect("approval_requested implies --approver");
        let role = args
            .approval_role
            .as_ref()
            .expect("approval_requested implies --approval-role");
        let approval_at = canon_model::timestamp::parse_date_time(
            args.approval_at
                .as_ref()
                .expect("approval_requested implies --approval-at"),
        )
        .expect("--approval-at was validated as an RFC 3339 date-time above");
        let artifact_sha = &args.commit.sha;
        let subject = args
            .task_id
            .as_ref()
            .map(ToString::to_string)
            .or_else(|| args.scenario_id.as_ref().map(ToString::to_string))
            .expect("a task or scenario id was required above");
        let allowed_signers_path = match canon_gate::policy::allowed_signers_path(&repo) {
            Ok(Some(path)) => path,
            Ok(None) => {
                return crate::cli_error::refused(
                    "EVIDENCE_APPROVAL_INVALID",
                    "no policy-pinned approval.allowed_signers verifier is configured",
                )
                .reason("VERIFIER_REQUIRED")
                .hint(atip::Hint::text(
                    format!("set `approval: {{ allowed_signers: <path> }}` in {} pointing to a JSON signer list (`allowed-signers.schema.json`) and approve the policy", crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)),
                ))
                .emit(&args.full(), args.json);
            }
            Err(canon_gate::AllowedSignersError::Read { source, .. }) => {
                let err = crate::read_cause::config_error(source.to_string());
                let err = if err.code() == "CONFIG_INVALID" {
                    err.reason("POLICY")
                } else {
                    err
                };
                return err.emit(&args.full(), args.json);
            }
            Err(error) => {
                return crate::cli_error::refused("CONFIG_INVALID", error.to_string())
                    .reason("POLICY")
                    .hint(atip::Hint::text(format!(
                        "fix the `approval.allowed_signers` entry in {}",
                        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                    )))
                    .emit(&args.full(), args.json);
            }
        };
        let signers = match load_allowed_signers(&allowed_signers_path) {
            Ok(signers) => signers,
            Err(ApprovalError::AllowedSignersUnreadable(source)) => {
                let err = crate::read_cause::config_error(source.to_string());
                let err = if err.code() == "CONFIG_INVALID" {
                    err.reason("POLICY")
                } else {
                    err
                };
                return err.emit(&args.full(), args.json);
            }
            Err(ApprovalError::AllowedSignersInvalid(msg)) => {
                return crate::cli_error::refused("CONFIG_INVALID", msg)
                    .reason("POLICY")
                    .hint(atip::Hint::text(
                        "format `approval.allowed_signers` as JSON matching allowed-signers.schema.json",
                    ))
                    .emit(&args.full(), args.json);
            }
            Err(err) => {
                return crate::cli_error::refused("CONFIG_INVALID", err.to_string())
                    .reason("POLICY")
                    .emit(&args.full(), args.json);
            }
        };
        let signature_path = args
            .approval_signature_file
            .as_ref()
            .expect("approval_requested implies --signature-file");
        let signature_bytes = match crate::served::sent(&repo, signature_path)
            .and_then(|()| std::fs::read(signature_path))
        {
            Ok(bytes) => bytes,
            Err(error) => {
                return crate::cli_error::refused(
                    "EVIDENCE_APPROVAL_INVALID",
                    format!("read detached signature: {error}"),
                )
                .reason("SIGNATURE_REQUIRED")
                .hint(atip::Hint::text(
                    "pass --signature-file <path> pointing at a readable 64-byte raw or base64 Ed25519 signature",
                ))
                .emit(&args.full(), args.json);
            }
        };
        if args.approval_meaning != "approval" {
            return crate::cli_error::refused(
                "EVIDENCE_APPROVAL_INVALID",
                format!(
                    "approval meaning `{}` does not authorize; expected `approval`",
                    args.approval_meaning
                ),
            )
            .reason("MEANING_NOT_AUTHORIZING")
            .emit(&args.full(), args.json);
        }
        if let Err(decode_err) = canon_model::approval::decode_ed25519_signature(&signature_bytes) {
            let (reason, msg) = match decode_err {
                canon_model::approval::SignatureDecodeError::Empty => (
                    "SIGNATURE_REQUIRED",
                    "signature file is empty",
                ),
                canon_model::approval::SignatureDecodeError::SshSignatureRetired => (
                    "SSH_SIGNATURE_RETIRED",
                    "armored SSH signatures are retired in 0.58b; sign the DSSE PAE bytes with Ed25519",
                ),
                canon_model::approval::SignatureDecodeError::Malformed => (
                    "SIGNATURE_MALFORMED",
                    "signature must be 64 raw Ed25519 bytes or standard base64 decoding to 64 bytes",
                ),
            };
            return crate::cli_error::refused("EVIDENCE_APPROVAL_INVALID", msg)
                .reason(reason)
                .emit(&args.full(), args.json);
        }
        let resolved_fp = match args.fingerprint.as_deref() {
            Some(fp) => fp.to_string(),
            None => match find_signer_by_principal(&signers, approver) {
                Some(entry) => entry.fingerprint.clone(),
                None => {
                    return crate::cli_error::refused(
                        "EVIDENCE_APPROVAL_INVALID",
                        format!("signer `{approver}` is not listed in approval.allowed_signers"),
                    )
                    .reason("SIGNER_DENIED")
                    .emit(&args.full(), args.json);
                }
            },
        };
        let binding = match approval_binding(
            &repo,
            &ApprovalPayloadArgs {
                task_id: args.task_id.clone(),
                scenario_id: args.scenario_id.clone(),
                project_id: args.project_id.clone(),
                run_id: args.run_id,
                artifact_sha: artifact_sha.clone(),
                surface_ref: args.surface_ref.clone(),
                approval_by: approver.clone(),
                approval_at: args
                    .approval_at
                    .clone()
                    .expect("approval_requested implies --approval-at"),
                meaning: args.approval_meaning.clone(),
                fingerprint: Some(resolved_fp.clone()),
                json: args.json,
            },
        ) {
            Ok(binding) => binding,
            Err(ApprovalRefusal::Refused(error)) => return error.emit(&args.full(), args.json),
            Err(ApprovalRefusal::Binding(error)) => {
                return error.name(crate::cli_error::refused(error.code, error.message.clone()).hint(atip::Hint::text("fix what the message names, then run `canon evidence add` again (`canon schema evidence.add` lists the arguments)"))).emit(&args.full(), args.json);
            }
        };
        record = record.with_surface_ref(binding.surface.clone());
        let envelope = match verify_and_wrap_signature(
            &signers,
            approver,
            &resolved_fp,
            &args.approval_meaning,
            RISK_APPROVAL_PAYLOAD_TYPE,
            &binding.jcs_bytes,
            &signature_bytes,
        ) {
            Ok(env) => env,
            Err(err) => {
                let reason = match &err {
                    ApprovalError::SshSignatureRetired => "SSH_SIGNATURE_RETIRED",
                    ApprovalError::SignatureRequired => "SIGNATURE_REQUIRED",
                    ApprovalError::SignatureMalformed => "SIGNATURE_MALFORMED",
                    ApprovalError::SignerDenied { .. } => "SIGNER_DENIED",
                    ApprovalError::MeaningNotAuthorizing { .. } => "MEANING_NOT_AUTHORIZING",
                    _ => "SIGNATURE_MISMATCH",
                };
                return crate::cli_error::refused("EVIDENCE_APPROVAL_INVALID", err.to_string())
                    .reason(reason)
                    .hint(atip::Hint::text(
                        "sign the exact DSSE PAE bytes `canon evidence approval-payload` prints with an Ed25519 key listed in `approval.allowed_signers`",
                    ))
                    .emit(&args.full(), args.json);
            }
        };
        let op_id = crate::op_journal::new_operation_id();
        let env_digest =
            crate::op_journal::sha256_prefixed(&serde_json::to_vec(&envelope).unwrap_or_default());
        let mut ev_envelope = Envelope::current(
            RecordKind::PreservationEvent,
            Utc::now(),
            Actor::new(&args.actor_id, args.role.clone()),
        );
        ev_envelope.authority = Some(crate::authority::for_policy(&repo));
        let mut pres_event = PreservationEvent::new(
            ev_envelope,
            PreservationEventType::DigitalSignatureValidation,
            PreservationOutcome::Success,
            format!("validated Ed25519 DSSE risk approval by `{approver}` for `{subject}`"),
            vec![PreservationObject {
                r#ref: format!("evidence:{subject}"),
                digest: env_digest,
            }],
            op_id.clone(),
        );
        pres_event.idempotency_key.clone_from(&args.idempotency_key);
        pending_sig_event = Some((op_id.clone(), pres_event));
        record = record.with_approval(EvidenceApproval {
            approver: approver.clone(),
            role: role.clone(),
            at: approval_at,
            verified: true,
            signature: None,
            envelope: Some(envelope),
            retired: None,
            operation_id: Some(op_id),
            subject: Some(subject),
            project_id: args.project_id.clone(),
            artifact_sha: Some(artifact_sha.clone()),
            run_id: args.run_id,
            surface: binding.surface,
            effects: binding.effects,
        });
    }
    let body = record_body(&record, args);

    // A repeat of the subject's latest record writes nothing (`crate::retry`).
    let (subject, next) = match &args.task_id {
        Some(task_id) => (
            task_id.to_string(),
            format!(
                "then `canon tasks done {} --parent {}`",
                task_id.to_string().split_once('#').map_or("", |(_, n)| n),
                task_id.change_id().as_str()
            ),
        ),
        None => (
            args.scenario_id
                .as_ref()
                .expect("one of --task/--scenario is required, checked above")
                .as_str()
                .to_string(),
            "then `canon gate check`".to_string(),
        ),
    };
    let outcome = match &record_audit_result {
        Some(result) => format!("audit {}", result.as_str()),
        None => format!("verdict {}", verdict_slug(verdict)),
    };
    if let Some(existing) = repeat_of_latest(&ledger_root, picked.as_ref(), &body) {
        crate::say!(args.json, "canon evidence add: unchanged — an identical record for {subject} ({outcome}) is already {}; nothing written", existing.describe());
        if args.json {
            let entry = EvidenceRecordEntry {
                landing: existing.landing(),
                subject,
                outcome,
                next: Some(next),
                unchanged: None,
            };
            crate::json_out::mark_unchanged();
            crate::json_out::data(
                args.command(),
                &EvidenceAddReport {
                    records: vec![entry],
                    skipped: None,
                    brief_skipped: None,
                    look_skipped: None,
                    cases_without_scenario_id: None,
                    reports: None,
                    unnamed: None,
                    stale_reviews: Vec::new(),
                    overrides: overrides_of(args, &refusals),
                },
            );
        }
        return 0;
    }
    let stale_reviews = stale_review_notices(&mut gate_context, std::slice::from_ref(&record));

    // The staging directory (and, with --promote, the ledger) must be writable before a bound blob is stored.
    let staging_dir = evidence_staging_dir(&ledger_root);
    let store_targets = if bound.files.is_empty() {
        Vec::new()
    } else {
        crate::artifacts::store_targets(&repo)
    };
    let mut targets: Vec<&Path> = if promote {
        vec![staging_dir.as_path(), ledger_root.as_path()]
    } else {
        vec![staging_dir.as_path()]
    };
    targets.extend(store_targets.iter().map(PathBuf::as_path));
    if let Some(code) = crate::write_mode::refuse_unwritable(&targets, &args.full(), args.json) {
        return code;
    }

    // Store the bound bytes before staging (module doc): every refusal
    // is behind us, and a record must never name a blob the store lacks.
    let stored = match crate::evidence_attach::store_files(
        &repo,
        crate::evidence_attach::Attached {
            files: &bound.files,
            attachments,
        },
    ) {
        Ok(stored) => stored,
        Err((file, e)) => {
            let (code, reason) = crate::artifacts::evidence_store_code(&e);
            return with_reason(
                crate::cli_error::refused(
                    code,
                    format!(
                        "could not store {} in the artifact store: {e}",
                        file.resolved.display()
                    ),
                )
                .hint(atip::Hint::text(e.hint())),
                reason,
            )
            .emit(&args.full(), args.json);
        }
    };
    if !bound.files.is_empty() {
        crate::say!(
            args.json,
            "{}",
            crate::evidence_attach::stored_line(&args.full(), bound.files.len(), stored)
        );
    }

    // Every refusal is behind us: the refresh this writer owes (`effectNote`) happens now, with the record it belongs to.
    // None is owed where the records could be picked: that needs an index that lags no `.feature` file.
    if picked.is_none() {
        crate::inventory::refresh_stale_index(
            &repo,
            if args.kind == AUDIT_KIND {
                "canon evidence audit"
            } else {
                "canon evidence add"
            },
        );
    }
    let (location, settled) = if let Some((op_id, pres_event)) = pending_sig_event {
        // F6 Steps 0–3: stage the `preservation_event` and write `.canon/migrate/ops/<op_id>.json`
        // with real `before_sha256` -> `after_sha256` BEFORE writing the evidence file on disk.
        let (loc_str, target_abs, final_body, outcome_state) = if promote {
            match canon_gate::promote::plan_promoted_evidence(&GitTier::new(&ledger_root), &body) {
                Ok((rel_under_ledger, committed_body)) => {
                    let loc = rel_under_ledger.display().to_string();
                    let abs = ledger_root.join(&rel_under_ledger);
                    (
                        loc.clone(),
                        abs,
                        committed_body,
                        crate::gate::StagedOutcome::Promoted { target: loc },
                    )
                }
                Err(err) => {
                    return crate::cli_error::failed(
                        "WRITE_FAILED",
                        format!("could not plan promoted evidence record: {err}"),
                    )
                    .emit(&args.full(), args.json);
                }
            }
        } else {
            let mut staged_body = body;
            if let Err(err) = canon_store::seal_record(RecordKind::Evidence, &mut staged_body) {
                return crate::cli_error::failed(
                    "WRITE_FAILED",
                    format!("could not seal staged evidence record: {err}"),
                )
                .emit(&args.full(), args.json);
            }
            let rel_under_staging = match file_of(std::slice::from_ref(&staged_body)) {
                Ok((p, _)) => p,
                Err(err) => {
                    return crate::cli_error::failed(
                        "WRITE_FAILED",
                        format!("could not name staged evidence record: {err}"),
                    )
                    .emit(&args.full(), args.json);
                }
            };
            let loc = rel_under_staging.display().to_string();
            let abs = evidence_staging_dir(&ledger_root).join(&rel_under_staging);
            (loc, abs, staged_body, crate::gate::StagedOutcome::Staged)
        };
        let target_bytes = match file_of(std::slice::from_ref(&final_body)) {
            Ok((_, bytes)) => bytes,
            Err(err) => {
                return crate::cli_error::failed(
                    "WRITE_FAILED",
                    format!("could not encode evidence record: {err}"),
                )
                .emit(&args.full(), args.json);
            }
        };
        let target_rel = target_abs
            .strip_prefix(&repo)
            .unwrap_or(&target_abs)
            .to_string_lossy()
            .replace('\\', "/");
        let target = match crate::op_journal::OpTarget::file(&repo, target_rel, &target_bytes) {
            Ok(t) => t,
            Err(err) => {
                return crate::cli_error::failed(
                    "WRITE_FAILED",
                    format!("could not prepare op-journal target: {err}"),
                )
                .emit(&args.full(), args.json);
            }
        };
        let journal = match crate::op_journal::OpJournal::new(
            op_id,
            "evidence add",
            args.idempotency_key.clone(),
            vec![target],
            Some(&pres_event),
        ) {
            Ok(j) => j,
            Err(err) => return err.into_cli_error().emit(&args.full(), args.json),
        };
        if let Err(err) = crate::op_journal::execute_op(&repo, &journal) {
            return err.into_cli_error().emit(&args.full(), args.json);
        }
        (loc_str, outcome_state)
    } else {
        let staging = GitTier::new(evidence_staging_dir(&ledger_root));
        match staging.write(&RawWrite(RawRecord(body))) {
            Ok(receipt) => {
                let settled = crate::gate::promote_after_stage_into(
                    committed(&ledger_root, picked.as_ref()),
                    &args.full(),
                    "EVIDENCE_INCOMPLETE",
                    &ledger_root,
                    &receipt.location,
                    promote,
                    args.json,
                );
                (receipt.location, settled)
            }
            Err(err) => {
                return crate::cli_error::refused("WRITE_FAILED", err.to_string())
                    .hint(atip::Hint::text(
                        crate::served::operators("check that the path is writable and the disk has room, then run the command again"),
                    ))
                    .emit(&args.full(), args.json);
            }
        }
    };
    crate::record_scope::wrote(&ledger_root, RecordKind::Evidence);
    {
        tolerance.say("canon evidence add");
        crate::say!(
            args.json,
            "canon evidence add: {} for {} ({outcome}) — {}, {}",
            settled.landed(&location),
            subject,
            settled.suffix(),
            next
        );
        let stale = print_stale_reviews(
            &stale_reviews,
            matches!(settled, crate::gate::StagedOutcome::Promoted { .. }),
            args.json,
        );
        if settled.exit_code() == 0 {
            let record = EvidenceRecordEntry {
                landing: settled.landing(&location),
                subject: subject.clone(),
                outcome,
                next: Some(next),
                unchanged: None,
            };
            let scope = match &args.task_id {
                Some(_) => crate::next::Scope::Repo,
                None => crate::next::Scope::Scenarios(vec![subject]),
            };
            let staged = matches!(settled, crate::gate::StagedOutcome::Staged);
            crate::next::finish(
                &repo,
                args.command(),
                &scope,
                staged,
                args.json,
                &EvidenceAddReport {
                    records: vec![record],
                    skipped: None,
                    brief_skipped: None,
                    look_skipped: None,
                    cases_without_scenario_id: None,
                    reports: None,
                    unnamed: None,
                    stale_reviews: stale,
                    overrides: overrides_of(args, &refusals),
                },
            );
        }
        settled.exit_code()
    }
}

/// The existing evidence record that `body` would repeat (`crate::retry`):
/// the subject's latest one says the same, and no review of the scenario
/// landed after it (evidence added again after a review is deliberate: it
/// verifies again what the review saw, and the review stays current when
/// the new record says the same).
fn repeat_of_latest(
    ledger_root: &Path,
    picked: Option<&crate::record_scope::Scope>,
    body: &serde_json::Value,
) -> Option<crate::retry::Existing> {
    repeats_of_latest(ledger_root, picked, std::slice::from_ref(body))
        .into_iter()
        .next()
        .flatten()
}

/// [`repeat_of_latest`] for each of `bodies`, which a batch checks before
/// it writes any of them: the ledger, the staging area and the reviews are
/// read once for all of them, not once per body.
fn repeats_of_latest(
    ledger_root: &Path,
    picked: Option<&crate::record_scope::Scope>,
    bodies: &[serde_json::Value],
) -> Vec<Option<crate::retry::Existing>> {
    let staging = evidence_staging_dir(ledger_root);
    let at_hand = picked.and_then(|picked| {
        let (evidence, _) = picked.evidence.as_ref()?;
        Some((evidence, picked.reviews.as_deref()?))
    });
    let corpus = match at_hand {
        Some((evidence, reviews)) => crate::retry::RepeatCorpus::picked(
            ledger_root,
            &staging,
            RecordKind::Evidence,
            evidence,
            (RecordKind::Review, reviews),
        ),
        None => crate::retry::RepeatCorpus::read(
            ledger_root,
            Some(&staging),
            RecordKind::Evidence,
            Some(RecordKind::Review),
        ),
    };
    bodies
        .iter()
        .map(|body| {
            let reviewed = |review: &serde_json::Value| {
                ["project_id", "scenario_id"]
                    .iter()
                    .all(|key| review.get(key) == body.get(key))
            };
            corpus.repeats(
                body,
                |stored| same_evidence_subject(stored, body),
                Some(&reviewed),
            )
        })
        .collect()
}

/// The ledger a promotion writes to, told what is known of its evidence files.
fn committed(ledger_root: &Path, picked: Option<&crate::record_scope::Scope>) -> GitTier {
    let tier = GitTier::new(ledger_root);
    match picked.and_then(|picked| picked.outline.clone()) {
        Some(outline) => tier.with_outline(outline),
        None => tier,
    }
}

/// Whether the stored record `stored` attests the same subject as `body`:
/// the same task, scenario and spec root, and the same fold (a declared
/// record never repeats an audit).
fn same_evidence_subject(stored: &serde_json::Value, body: &serde_json::Value) -> bool {
    ["task_id", "scenario_id", "project_id"]
        .iter()
        .all(|key| stored.get(key) == body.get(key))
        && stored.get("audit").is_some() == body.get("audit").is_some()
}

/// The staged body of `record`: the record, plus the `evidence: {kind,
/// ref}` companion and, with `--summary`, the `evidence_note` companion
/// (module doc).
fn record_body(record: &EvidenceRecord, args: &EvidenceArgs) -> serde_json::Value {
    // `serde_json::to_value` on a record canon just constructed, and
    // `as_object_mut` on the object that produced — the identical pair
    // of canon-originated-data `expect`s `canon_gate::promote` states
    // when it stamps `run_seq` onto a body it just read.
    let mut body = serde_json::to_value(record).expect("an EvidenceRecord always serializes");
    let object = body
        .as_object_mut()
        .expect("an EvidenceRecord's serialized body is always a JSON object");
    object.insert(
        "evidence".to_string(),
        serde_json::json!({ "kind": args.kind, "ref": args.evidence_ref }),
    );
    if let Some(summary) = &args.summary {
        // The SAME values that were scanned, so the bytes on disk are the
        // bytes the scan cleared. `task_id` is already the record's own
        // typed field; the companion carries only what
        // `evidence_note_of` reads back.
        let mut companion = serde_json::Map::new();
        companion.insert(
            "summary".to_string(),
            serde_json::Value::String(summary.clone()),
        );
        if let Some(command_result) = &args.command_result {
            companion.insert(
                "command_result".to_string(),
                serde_json::Value::String(command_result.clone()),
            );
        }
        object.insert(
            "evidence_note".to_string(),
            serde_json::Value::Object(companion),
        );
    }
    body
}

/// Prints `refusals` (0.16 M7, module doc). `Err(1)` when they refuse
/// the attestation; with `--override-reason` they are printed as waived, and under advisory mode `tolerance` takes each.
fn report_brief_refusals(
    args: &EvidenceArgs,
    refusals: &[BriefRefusal],
    tolerance: &mut Tolerance<'_>,
) -> Result<(), CliError> {
    if refusals.is_empty() {
        say_override(args, refusals);
        return Ok(());
    }
    if args.override_reason.is_none() {
        if tolerance.on().is_some() {
            return allow_briefs(refusals, tolerance);
        }
        let lines = refusals
            .iter()
            .map(|r| r.violation.line())
            .collect::<Vec<_>>()
            .join("\n");
        let code = if refusals.iter().any(|r| r.changed) {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        };
        return Err(crate::cli_error::failed(code, lines).hint(atip::Hint::text(brief_stop())));
    }
    say_override(args, refusals);
    Ok(())
}

/// Lets each brief refusal through under advisory mode.
fn allow_briefs(refusals: &[BriefRefusal], tolerance: &mut Tolerance<'_>) -> Result<(), CliError> {
    for refusal in refusals {
        tolerance.allow(refusal.error(), &refusal.violation.subject)?;
    }
    Ok(())
}

/// What `--override-reason` did for an attestation: it says each refusal it waived, or that it waived none. Says nothing
/// without `--override-reason`.
fn say_override(args: &EvidenceArgs, refusals: &[BriefRefusal]) {
    let Some(reason) = &args.override_reason else {
        return;
    };
    if refusals.is_empty() {
        crate::warn_err!("OVERRIDE_REASON_UNUSED", "canon evidence add: --override-reason not recorded — no unapproved brief refused this attestation");
        return;
    }
    for refusal in refusals {
        crate::warn_err!(
            "OVERRIDE_REFUSAL_WAIVED",
            "canon evidence add: waived {}",
            refusal.violation.line()
        );
    }
    crate::warn_err!(
        "OVERRIDE_RECORDED",
        "canon evidence add: override recorded by `{}` for the {} brief refusal(s) above: {reason}",
        args.actor_id,
        refusals.len()
    );
}

/// The refusals `--override-reason` waived, as the report echoes them
/// (`data.overrides[]`): one entry per distinct refusal code.
fn overrides_of(args: &EvidenceArgs, refusals: &[BriefRefusal]) -> Vec<crate::reports::Override> {
    let Some(reason) = args.override_reason.as_ref() else {
        return Vec::new();
    };
    let mut out: Vec<crate::reports::Override> = Vec::new();
    for refusal in refusals {
        let code = refusal.code();
        if !out.iter().any(|o| o.code == code) {
            out.push(crate::reports::Override {
                code: code.to_string(),
                reason: reason.clone(),
            });
        }
    }
    out
}

/// One brief that stops one scenario of a batch (0.48): the subject whose brief it is, the code a single add would refuse
/// with ([`crate::brief::hold_code`]) and the brief itself.
struct BriefHold {
    change: String,
    subject: String,
    code: &'static str,
    brief: crate::brief::BriefStatus,
}

/// The holds among the briefs a scenario answers to ([`crate::brief::attested_briefs`]).
fn holds_of(attested: Vec<(&canon_model::Subject, crate::brief::BriefStatus)>) -> Vec<BriefHold> {
    attested
        .into_iter()
        .filter_map(|(subject, brief)| {
            let code = crate::brief::hold_code(&brief)?;
            let change = brief
                .change
                .clone()
                .expect("a brief a scenario answers to names its change");
            Some(BriefHold {
                change,
                subject: subject.subject_id.as_str().to_string(),
                code,
                brief,
            })
        })
        .collect()
}

/// The `unreviewed-promotion` an unapproved `brief` of `subject` makes of evidence for `what`.
fn unapproved(what: &str, subject: &str, brief: &crate::brief::BriefStatus) -> Violation {
    Violation::new(
        FailureClass::UnreviewedPromotion,
        subject,
        format!(
            "evidence for {what}: brief not approved — {}, so the human has not answered it; {}",
            brief.unanswered(),
            brief.record()
        ),
    )
}

/// The refusal of a batch every scenario of which is skipped (0.48): today's refusal, for the most urgent reason among
/// them (`BRIEF_MIGRATION_REQUIRED`, then `BRIEF_APPROVAL_STALE`, then `BRIEF_APPROVAL_REQUIRED`), made from the holds of
/// that code only.
fn all_held(scenarios: &[(&ScenarioId, &[BriefHold])]) -> CliError {
    let holds = || {
        scenarios
            .iter()
            .flat_map(|(id, holds)| holds.iter().map(move |hold| (*id, hold)))
    };
    let error = if holds().any(|(_, hold)| hold.code == crate::old_briefs::CODE) {
        let mut old: Vec<crate::old_briefs::OldBrief> = Vec::new();
        for found in holds()
            .filter(|(_, hold)| hold.code == crate::old_briefs::CODE)
            .filter_map(|(_, hold)| hold.brief.old_format.as_ref())
        {
            if !old.contains(found) {
                old.push(found.clone());
            }
        }
        crate::old_briefs::refusal(&old).expect("a migration hold carries an old-format brief")
    } else {
        let code = if holds().any(|(_, hold)| hold.code == crate::brief::CHANGED_CODE) {
            crate::brief::CHANGED_CODE
        } else {
            crate::brief::REQUIRED_CODE
        };
        let lines = holds()
            .filter(|(_, hold)| hold.code == code)
            .map(|(id, hold)| unapproved(id.as_str(), &hold.subject, &hold.brief).line())
            .collect::<Vec<_>>()
            .join("\n");
        crate::cli_error::failed(code, lines).hint(atip::Hint::text(brief_stop()))
    };
    let hint = format!(
        "no record of the batch is written; {}",
        crate::cli_error::hint_text(&error).unwrap_or_default()
    );
    error.hint(atip::Hint::text(hint))
}

/// Says `BRIEF_SCENARIO_SKIPPED` for each scenario of the batch a brief stopped (0.48) and returns them as `data.briefSkipped`,
/// in the order of the batch.
fn say_held_back(
    scenario_ids: &[ScenarioId],
    held: &[Vec<BriefHold>],
    held_back: &[usize],
) -> Vec<BriefSkipped> {
    held_back
        .iter()
        .map(|&i| {
            let id = scenario_ids[i].as_str();
            let why = held[i]
                .iter()
                .map(|hold| match hold.code {
                    code if code == crate::old_briefs::CODE => format!("brief `{}` of `{}` is in the format canon 0.30 and earlier wrote ({code}): {}", hold.change, hold.subject, crate::served::or("`canon migrate --json` previews the rewrite", "its brief is rewritten in the current format with `canon texts put`")),
                    code if code == crate::brief::CHANGED_CODE => format!("brief `{}` of `{}` changed after its approval ({code}){}: restore the text, or the human approves it again with `canon briefs approve {}`", hold.change, hold.subject, hold.brief.what_changed(), hold.change),
                    code => format!("brief `{}` of `{}` is not approved ({code}): the human approves it with `canon briefs approve {}`", hold.change, hold.subject, hold.change),
                })
                .collect::<Vec<_>>()
                .join("; ");
            crate::json_out::warn("BRIEF_SCENARIO_SKIPPED", format!("canon evidence add: skipped {id} — {why}; the batch records no evidence for it and `canon gate check` counts it as without evidence; run the same batch again once the brief is answered"));
            BriefSkipped { scenario_id: id.to_string(), briefs: held[i].iter().map(|hold| HeldBrief { change: hold.change.clone(), subject: hold.subject.clone(), code: hold.code }).collect() }
        })
        .collect()
}

/// Says `EVIDENCE_SCENARIO_SKIPPED` for each scenario of the batch its recorder may not record first ([`own_looks`]) and returns
/// them as `data.lookSkipped`.
fn say_looked_at(
    scenario_ids: &[ScenarioId],
    looked_at: Vec<(usize, Vec<String>)>,
    recorder: &Actor,
) -> Vec<LookSkipped> {
    looked_at
        .into_iter()
        .map(|(i, blockers)| {
            let id = &scenario_ids[i];
            crate::json_out::warn(
                "EVIDENCE_SCENARIO_SKIPPED",
                format!(
                    "canon evidence add: skipped {} — {}; {OWN_LOOK_HINT}",
                    id.as_str(),
                    own_look_line(id, &blockers, recorder)
                ),
            );
            LookSkipped {
                scenario_id: id.as_str().to_string(),
                blockers,
            }
        })
        .collect()
}

/// The [`BriefOverride`] a record carries for the brief `refusals` it
/// waived, or `None` when nothing was waived.
fn brief_override_of(args: &EvidenceArgs, refusals: &[BriefRefusal]) -> Option<BriefOverride> {
    let reason = args
        .override_reason
        .as_ref()
        .filter(|_| !refusals.is_empty())?;
    Some(BriefOverride {
        reason: reason.clone(),
        waived: refusals
            .iter()
            .map(|r| WaivedViolation {
                class: r.violation.class.as_str().to_string(),
                subject: r.violation.subject.clone(),
            })
            .collect(),
        actor: Actor::new_unattributed(args.actor_id.as_str()),
    })
}

/// `evidence add-all` (0.18 D1) checks its flag combination before
/// anything else: it needs a `--report` to split and the `--project`
/// whose indexed scenarios own the cases, and refuses every flag that
/// names one subject (`--scenario`, `--task`, `--report-case`, an
/// audit, an approval).
fn check_all_scenarios_flags(args: &EvidenceArgs) -> Result<(), ArgRefusal> {
    if !args.all_scenarios {
        return Ok(());
    }
    let one_subject = [
        ("--scenario", args.scenario_id.is_some()),
        ("--task", args.task_id.is_some()),
        ("--report-case", !args.report_cases.is_empty()),
        ("--class audit", args.kind == AUDIT_KIND),
        ("--approver", args.approval_by.is_some()),
        ("--approval-role", args.approval_role.is_some()),
        ("--signature-file", args.approval_signature_file.is_some()),
        ("--approval-at", args.approval_at.is_some()),
    ];
    let refused: Vec<&str> = one_subject
        .iter()
        .filter(|(_, set)| *set)
        .map(|(flag, _)| *flag)
        .collect();
    if !refused.is_empty() {
        return Err(ArgRefusal::conflict(
            refused[0].split(' ').next().unwrap_or("--scenario"),
            format!(
                "{} name(s) one subject and do(es) not combine with `evidence add-all`, which writes one record per scenario the --report owns; attest one scenario on its own with `evidence add --scenario`",
                refused.join(", ")
            ),
        ));
    }
    if args.reports.is_empty() {
        return Err(ArgRefusal::required("--report", "`evidence add-all` splits a --report <format>:<path> by the scenario each case belongs to; none was given"));
    }
    if args.project_id.is_none() {
        return Err(ArgRefusal::required("--project", "`evidence add-all` needs --project: the cases are matched against that spec root's indexed scenarios"));
    }
    Ok(())
}

const PROOF_HINT: &str = "`--proof live` records the run on the real server or device with `--environment \"<host or device, and the build>\"` (one line); `--proof package` and `--proof stack` take no --environment";

/// `--proof` and `--environment` of a declared record (0.56): `live` needs one non-blank line of `--environment`
/// (`EVIDENCE_ARGUMENT_REQUIRED` when absent, `EVIDENCE_ARGUMENT_INVALID` when blank or more than one line), and the
/// other levels refuse it (`EVIDENCE_ARGUMENT_CONFLICT`).
fn check_proof(proof: Option<ProofLevel>, environment: Option<&str>) -> Result<(), CliError> {
    let hint = || atip::Hint::text(PROOF_HINT);
    match (proof.unwrap_or(ProofLevel::DEFAULT), environment) {
        (ProofLevel::Live, None) => Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_REQUIRED", "`--proof live` needs --environment: one line naming the host or device and the build the run was on")
            .field("/environment")
            .hint(hint())),
        (ProofLevel::Live, Some(environment)) => {
            if environment.trim().is_empty() {
                return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "--environment must name the host or device and the build the run was on; it is blank")
                    .field("/environment")
                    .hint(hint()));
            }
            if let Some((offset, separator)) = first_row_line_break(environment) {
                return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", format!("--environment must be one line; it carries the line separator {separator:?} at byte offset {offset}"))
                    .field("/environment")
                    .hint(hint()));
            }
            Ok(())
        }
        (level, Some(_)) => Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", format!("--environment belongs to `--proof live` only; this record is `--proof {}`", level.as_str()))
            .field("/environment")
            .hint(hint())),
        (_, None) => Ok(()),
    }
}

/// `record` with the `proof` and `environment` the invocation names (`package` when it names none), the environment
/// as one trimmed line.
fn with_proof_of(record: EvidenceRecord, args: &EvidenceArgs) -> EvidenceRecord {
    record.with_proof(
        args.proof.unwrap_or(ProofLevel::DEFAULT),
        args.environment.as_deref().map(|e| e.trim().to_string()),
    )
}

/// `canon evidence add`: `--class audit` is `canon evidence audit`'s; `--artifact` binds to one record.
pub(crate) fn check_add(args: &crate::cli::evidence::EvidenceAddArgs) -> Result<(), CliError> {
    if args.class.as_deref() == Some(AUDIT_KIND) {
        return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", "`--class audit` is not an `evidence add` class: an external evaluator's re-audit is its own command")
            .field("/class").hint(atip::Hint::text("use `canon evidence audit <SCENARIO_ID> --ref <REF> --evaluator <ID> --evaluator-version <TEXT> --evaluator-digest <SHA256> --audit-result <confirmed|refuted|indeterminate>`")));
    }
    check_artifact_scopes(
        &args.artifacts,
        args.all_scenarios,
        args.scenario_id.as_ref(),
    )?;
    check_proof(args.proof, args.environment.as_deref())?;
    crate::authors::resolve_optional_session(args.session_id.as_ref())?;
    check_approval(args)
}

/// `canon evidence add-all`: every explicit attachment must name its scenario.
pub(crate) fn check_add_all(
    args: &crate::cli::evidence::EvidenceAddAllArgs,
) -> Result<(), CliError> {
    check_artifact_scopes(&args.artifacts, true, None)?;
    check_proof(args.proof, args.environment.as_deref())?;
    crate::authors::resolve_optional_session(args.session_id.as_ref()).map(|_| ())
}

const APPROVAL_HINT: &str = "pass --approver, --approval-role human, --signature-file and --approval-at together (--rev names the commit it binds); `canon evidence approval-payload` prints the bytes to sign";

/// The authenticated approval's arguments alone (spec 10.8.3, the validator of `EVIDENCE_APPROVAL_INVALID`, reason `MALFORMED`): the four
/// go together, the approver is one trimmed line, the role is `human`, the time is RFC 3339. That the signature file exists and verifies
/// reads state and is the precondition's, reason `SIGNATURE_MISMATCH`.
pub(crate) fn check_approval(args: &crate::cli::evidence::EvidenceAddArgs) -> Result<(), CliError> {
    let refuse = |message: &str, field: &str| {
        Err(
            crate::cli_error::refused("EVIDENCE_APPROVAL_INVALID", message)
                .reason("MALFORMED")
                .field(field)
                .hint(atip::Hint::text(APPROVAL_HINT)),
        )
    };
    let missing = |message: &str, field: &str| {
        Err(
            crate::cli_error::refused("EVIDENCE_APPROVAL_REQUIRED", message)
                .field(field)
                .hint(atip::Hint::text(APPROVAL_HINT)),
        )
    };
    let given = [
        args.approver.is_some(),
        args.approval_role.is_some(),
        args.signature_file.is_some(),
        args.approval_at.is_some(),
    ];
    // `evidence add-all` forbids the approval options: that rule (a constraint, which precedes a validator, spec 11.7) refuses first.
    if !given.iter().any(|one| *one) || args.all_scenarios {
        return Ok(());
    }
    if let Some(at) = given.iter().position(|one| !*one) {
        return missing("authenticated approval requires --approver, --approval-role human, --signature-file and --approval-at", ["--approver", "--approval-role", "--signature-file", "--approval-at"][at]);
    }
    let approver = args.approver.as_deref().unwrap_or_default();
    if approver.trim().is_empty()
        || approver.trim() != approver
        || approver.chars().any(|ch| matches!(ch, '\n' | '\r'))
    {
        return refuse(
            "approval identity must be a non-empty trimmed single-line value",
            "--approver",
        );
    }
    if args
        .approval_role
        .as_ref()
        .is_none_or(|role| role.as_str() != "human")
    {
        return refuse(
            "only the human approval role can satisfy risk approval",
            "--approval-role",
        );
    }
    if args
        .approval_at
        .as_deref()
        .and_then(|value| canon_model::timestamp::parse_date_time(value).ok())
        .is_none()
    {
        return refuse(
            "--approval-at must be an RFC 3339 date-time (`2030-01-01T10:00:00Z`)",
            "--approval-at",
        );
    }
    Ok(())
}

/// `canon evidence audit`: `--artifact` binds to the audited scenario's record.
pub(crate) fn check_audit(args: &crate::cli::evidence::EvidenceAuditArgs) -> Result<(), CliError> {
    for (flag, ptr, given) in [
        ("--proof", "/proof", args.proof.is_some()),
        ("--environment", "/environment", args.environment.is_some()),
    ] {
        if given {
            return Err(crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", format!("{flag} does not apply to `canon evidence audit`: an audit re-checks one scenario and proves no level; record where the run happened with `canon evidence add --proof`"))
                .field(ptr)
                .hint(atip::Hint::text("an audit takes neither --proof nor --environment")));
        }
    }
    check_artifact_scopes(&args.artifacts, false, Some(&args.scenario_id))?;
    crate::authors::resolve_optional_session(args.session_id.as_ref()).map(|_| ())
}

/// `--artifact` binds to ONE record (0.24 D4, #83): `evidence add-all` refuses a bare
/// `--artifact <path>` (it would bind to every record of the batch) and takes
/// `--artifact <scenario-id>=<path>`; a single record accepts the bare form and the form naming
/// its own scenario.
fn check_artifact_scopes(
    artifacts: &[std::path::PathBuf],
    all_scenarios: bool,
    scenario: Option<&ScenarioId>,
) -> Result<(), CliError> {
    let refuse = |message: String, hint: &str| {
        crate::cli_error::refused("EVIDENCE_ARGUMENT_CONFLICT", message)
            .field("/artifact")
            .hint(atip::Hint::text(hint.to_string()))
    };
    for value in artifacts {
        match crate::evidence_attach::parse_artifact(value) {
            (None, path) if all_scenarios => {
                return Err(refuse(
                    format!("--artifact `{}` would be bound to every scenario's record of the batch; no record is written", path.display()),
                    "let the report carry per-test attachments (Playwright's JUnit reporter writes `[[ATTACHMENT|<path>]]` per test; Cucumber JSON embeddings do the same), or bind a file to one scenario with `--artifact <scenario-id>=<path>`",
                ));
            }
            (Some(scope), path)
                if !all_scenarios && scenario.map(ScenarioId::as_str) != Some(scope.as_str()) =>
            {
                let own = scenario.map_or("this record names no scenario".to_string(), |id| {
                    format!("this record is for `{}`", id.as_str())
                });
                return Err(refuse(
                    format!("--artifact `{scope}={}` is scoped to scenario `{scope}`, but {own}", path.display()),
                    "pass the plain path (`--artifact <path>`) to bind the file to this record, or `--artifact <this-scenario-id>=<path>`; a path that really contains `=` is written `./<path>`",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The scenarios of `project` that have declared evidence and that no case of this run's reports named (`named` holds those a case
/// did), retired and superseded ones left out, each with how far HEAD is past its latest evidence: furthest first, those git
/// cannot place last (#222).
fn unnamed_scenarios(
    ctx: &GateContext,
    repo: &Path,
    project: &ProjectId,
    named: &[ScenarioId],
) -> Vec<UnnamedScenario> {
    let named: HashSet<&ScenarioId> = named.iter().collect();
    let latest = canon_gate::spec_coverage::latest_by_scenario(&ctx.evidence);
    let left: Vec<(&ScenarioId, Option<&str>)> = canon_gate::spec_coverage::latest_scenarios(ctx)
        .into_iter()
        .filter(|scenario| {
            &scenario.project_id == project
                && !named.contains(&scenario.scenario_id)
                && crate::scenario_state::closed_scenario_for(
                    &ctx.scenario_states,
                    project,
                    &scenario.scenario_id,
                )
                .is_none()
        })
        .filter_map(|scenario| {
            let record = latest.get(&(project.clone(), scenario.scenario_id.clone()))?;
            Some((
                &scenario.scenario_id,
                record.evidence_sha.as_ref().map(Sha::as_str),
            ))
        })
        .collect();
    let behind = commits_behind(repo, &left.iter().filter_map(|(_, sha)| *sha).collect());
    let mut unnamed: Vec<UnnamedScenario> = left
        .into_iter()
        .map(|(id, sha)| UnnamedScenario {
            scenario_id: id.as_str().to_string(),
            commits_behind: sha.and_then(|sha| behind.get(sha).copied()),
        })
        .collect();
    unnamed.sort_by(|a, b| {
        b.commits_behind
            .cmp(&a.commits_behind)
            .then_with(|| a.scenario_id.cmp(&b.scenario_id))
    });
    unnamed
}

/// How many commits HEAD has that each of `shas` does not (`git rev-list --count <sha>..HEAD`), all from one walk of the history.
/// A commit git does not hold is left out, and every one when git gives no answer.
fn commits_behind<'s>(repo: &Path, shas: &BTreeSet<&'s str>) -> HashMap<&'s str, u32> {
    if shas.is_empty() {
        return HashMap::new();
    }
    let mut asked = String::from("HEAD\n");
    for sha in shas {
        asked.push_str(sha);
        asked.push('\n');
    }
    let walk = canon_store::git::GitCall::new(repo)
        .args([
            "rev-list",
            "--ignore-missing",
            "--format=%P%x09%D",
            "--stdin",
        ])
        .stdin(asked.as_bytes())
        .run();
    match walk {
        Ok(walk) => distances(&String::from_utf8_lossy(&walk.stdout), shas),
        Err(_) => HashMap::new(),
    }
}

/// [`commits_behind`] of the walk `rev-list` printed: for each commit a `commit <id>` line, then its parents and the names on it.
fn distances<'s>(walk: &str, shas: &BTreeSet<&'s str>) -> HashMap<&'s str, u32> {
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut listed: Vec<&str> = Vec::new();
    let mut head = None;
    let mut lines = walk.lines();
    while let (Some(commit), Some(line)) = (lines.next(), lines.next()) {
        let Some(commit) = commit.strip_prefix("commit ") else {
            break;
        };
        let (parents, names) = line.split_once('\t').unwrap_or((line, ""));
        if names
            .split(", ")
            .any(|name| name == "HEAD" || name.starts_with("HEAD -> "))
        {
            head = Some(listed.len());
        }
        at.insert(commit, listed.len());
        listed.push(parents);
    }
    let Some(head) = head else {
        return HashMap::new();
    };
    let parents: Vec<Vec<usize>> = listed
        .iter()
        .map(|line| {
            line.split_whitespace()
                .filter_map(|parent| at.get(parent).copied())
                .collect()
        })
        .collect();
    let mut seen = vec![0; parents.len()];
    let mut of_head = vec![false; parents.len()];
    let mut total = 0_usize;
    visit_ancestors(&parents, head, &mut seen, 1, |commit| {
        of_head[commit] = true;
        total += 1;
    });
    shas.iter()
        .zip(2..)
        .filter_map(|(sha, stamp)| {
            let from = *at.get(sha)?;
            let mut shared = 0;
            visit_ancestors(&parents, from, &mut seen, stamp, |commit| {
                shared += usize::from(of_head[commit]);
            });
            Some((*sha, u32::try_from(total - shared).ok()?))
        })
        .collect()
}

/// Calls `visit` once for `from` and for each of its ancestors; `seen` marks those of the walk `stamp`.
fn visit_ancestors(
    parents: &[Vec<usize>],
    from: usize,
    seen: &mut [usize],
    stamp: usize,
    mut visit: impl FnMut(usize),
) {
    let mut open = vec![from];
    while let Some(commit) = open.pop() {
        if seen[commit] != stamp {
            seen[commit] = stamp;
            visit(commit);
            open.extend_from_slice(&parents[commit]);
        }
    }
}

/// How many of the scenarios `evidence add-all` did not reach the text answer names.
const UNNAMED_SHOWN: usize = 10;

/// The text answer's lines for `unnamed`: how many, and the furthest behind.
fn say_unnamed(json: bool, project: &ProjectId, unnamed: &[UnnamedScenario]) {
    if unnamed.is_empty() {
        return;
    }
    crate::say!(
        json,
        "canon evidence add: {} scenario(s) of `{}` have evidence and no case of this run names them; furthest behind HEAD:",
        unnamed.len(),
        project.as_str()
    );
    for one in unnamed.iter().take(UNNAMED_SHOWN) {
        let behind = one.commits_behind.map_or_else(
            || "an unknown number of commits".to_string(),
            |count| format!("{count} commit(s)"),
        );
        crate::say!(json, "canon evidence add:   {} — {behind}", one.scenario_id);
    }
}

/// `canon evidence add-all` (0.18 D1): one record per indexed
/// scenario of `--project` that owns a case in the reports
/// ([`crate::evidence_attach::read_batch`]), each with its own
/// cases and its own verdict (`--verdict` when given, else derived from
/// its cases). The checks of the whole batch run first and refuse all of
/// it: the fabrication scan and a claimed `faithful` verdict over any
/// failed case. A scenario whose own briefs refuse it (0.48: unapproved,
/// changed after approval, or in the 0.30 format) is skipped, named in
/// `data.briefSkipped` and `BRIEF_SCENARIO_SKIPPED`, and the rest are
/// recorded; so is one whose recorder looked at a fix that waits for its
/// evidence (0.68, `data.lookSkipped`, `EVIDENCE_SCENARIO_SKIPPED`). When
/// every scenario is skipped the batch is refused and writes nothing. The records share the stored report blob and
/// `--artifact` files. Prints one line per record, then each unindexed
/// scenario id it skipped, then any review the batch makes stale.
fn run_add_all(repo: &Path, args: &EvidenceArgs, promote: bool, attachments: Attachments) -> u8 {
    let operation = args.command();
    let project_id = args
        .project_id
        .as_ref()
        .expect("`evidence add-all` requires --project, checked by check_all_scenarios_flags");
    // `--from-ci` (0.40): the environment and the work tree are judged before anything is read or written. The
    // record's code is the work tree the tests ran in, so it must be HEAD's (`--rev` and `--verdict` are refused
    // with `--from-ci` by the command's rules).
    let ci_env = if args.from_ci {
        let env = match crate::ci_env::read(|name| std::env::var(name).ok()) {
            Ok(env) => env,
            Err(error) => return error.emit(operation, args.json),
        };
        if args.commit.worktree_dirty {
            return crate::cli_error::refused("CI_WORKTREE_CONFLICT", "--from-ci records the work tree the tests ran in, and its code differs from HEAD's: a CI record of code no commit holds can never be told current; no record is written").hint(atip::Hint::text(format!("the usual cause is a report file git does not ignore (an untracked junit.xml changes the code tree): {}list it in `code.exclude` of {}, and record again on a clean checkout", crate::served::or("write the report to a gitignored directory or under .canon/, or ", ""), crate::served::place("canon.yaml", "canon.yaml"))))
                .emit(operation, args.json);
        }
        Some(env)
    } else {
        None
    };
    let scoped_artifacts: Vec<(String, PathBuf)> = args
        .artifacts
        .iter()
        .filter_map(|value| {
            let (scope, path) = crate::evidence_attach::parse_artifact(value);
            scope.map(|scope| (scope, path))
        })
        .collect();
    let read = match crate::evidence_attach::read_batch(&crate::evidence_attach::BatchRequest {
        repo,
        scoped_artifacts: &scoped_artifacts,
        reports: &args.reports,
        verdict: args.verification,
        max_bytes: args
            .max_artifact_mib
            .saturating_mul(canon_gate::artifact_store::MIB),
    }) {
        Ok(read) => read,
        Err(error) => {
            return bind_refusal(&error).emit(operation, args.json);
        }
    };
    // What the scenarios the reports name turn on is picked (#374).
    let picked = crate::record_scope::Scope::of_batch(
        repo,
        &GateCtx::from_repo(repo).ledger_root,
        project_id,
        &|id| read.names(id),
    );
    let mut gate_context = match load_gate_context_refreshed(repo, picked.as_ref()) {
        Ok(ctx) => ctx,
        Err(e) => {
            return crate::read_cause::repo_error(e).emit(operation, args.json);
        }
    };
    let mut indexed: Vec<&ScenarioId> = canon_gate::spec_coverage::latest_scenarios(&gate_context)
        .into_iter()
        .filter(|s| &s.project_id == project_id)
        .map(|s| &s.scenario_id)
        .collect();
    indexed.sort();
    let indexed: Vec<&str> = indexed.into_iter().map(ScenarioId::as_str).collect();
    let batch = match read.bind(&indexed) {
        Ok(batch) => batch,
        Err(error) => {
            return bind_refusal(&error).emit(operation, args.json);
        }
    };
    let scenario_ids: Vec<ScenarioId> = match batch
        .scenarios
        .iter()
        .map(|b| ScenarioId::parse(&b.scenario_id))
        .collect()
    {
        Ok(ids) => ids,
        Err(e) => {
            return crate::cli_error::refused("EVIDENCE_ARGUMENT_INVALID", e.to_string())
                .hint(atip::Hint::text(
                    "`canon schema evidence.add` lists the accepted arguments and their forms",
                ))
                .emit(operation, args.json);
        }
    };
    let ci = ci_env.map(|env| env.into_run(batch.reports.clone()));
    for report in &batch.reports {
        crate::say!(
            args.json,
            "canon evidence add: {}: {} passed, {} failed, {} skipped",
            report.path,
            report.passed,
            report.failed,
            report.skipped
        );
    }

    if let Some(summary) = &args.summary {
        let subject = scenario_ids
            .iter()
            .map(ScenarioId::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let violations = scan_note_text(&subject, summary, args.command_result.as_deref());
        if !violations.is_empty() {
            return fabricated(&violations)
                .hint(atip::Hint::text("no record of the batch is written"))
                .emit(operation, args.json);
        }
    }

    // One flow-change index for the whole batch: each lookup is then a map
    // read, not a walk of every spec root per scenario (0.29 D3).
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    // 0.48: every scenario answers to its own briefs ([`crate::brief::attested_briefs`], [`crate::brief::hold_code`]). Unlike a single add, which also refuses on the 0.30-format briefs of every change governing the subject, the batch looks only at the briefs the scenario answers to.
    // A scenario a brief stops is skipped and reported; the rest are recorded. `--override-reason` waives the approval refusals, never a brief in the 0.30 format.
    let (held, carried): (Vec<Vec<BriefHold>>, Vec<Vec<Carried>>) = scenario_ids
        .iter()
        .map(|id| {
            let attested = crate::brief::attested_briefs(
                repo,
                &gate_context,
                &flow_changes,
                None,
                Some((project_id, id)),
            );
            let carried = carried_among(&gate_context, &attested);
            (holds_of(attested), carried)
        })
        .unzip();
    // Advisory mode (0.62) records a scenario an unanswered brief would skip, and its record says so.
    let mut tolerance = Tolerance::of(repo);
    let skips_held = args.override_reason.is_none()
        && held.iter().any(|holds| !holds.is_empty())
        && tolerance.on().is_none();
    let (kept, held_back): (Vec<usize>, Vec<usize>) = (0..scenario_ids.len()).partition(|&i| {
        !held[i]
            .iter()
            .any(|hold| skips_held || hold.code == crate::old_briefs::CODE)
    });
    if kept.is_empty() {
        let all: Vec<(&ScenarioId, &[BriefHold])> = scenario_ids
            .iter()
            .zip(&held)
            .map(|(id, holds)| (id, holds.as_slice()))
            .collect();
        return all_held(&all).emit(operation, args.json);
    }
    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(operation, args.json),
    };
    let mut actor = Actor::new(args.actor_id.as_str(), args.role.clone());
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    // A scenario whose recorder looked at a fix that waits for its evidence is skipped like one a brief stops (0.68).
    crate::brief_findings::attach(&mut gate_context);
    let mut looked_at: Vec<(usize, Vec<String>)> = Vec::new();
    let kept: Vec<usize> = kept
        .into_iter()
        .filter(|&i| {
            let blockers = own_looks(&gate_context, project_id, &scenario_ids[i], &actor);
            let free = blockers.is_empty();
            if !free {
                looked_at.push((i, blockers));
            }
            free
        })
        .collect();
    if kept.is_empty() {
        let lines: Vec<String> = looked_at
            .iter()
            .map(|(i, blockers)| own_look_line(&scenario_ids[*i], blockers, &actor))
            .collect();
        return own_look_refusal(&lines).emit(operation, args.json);
    }
    let refusals: Vec<Vec<BriefRefusal>> = kept
        .iter()
        .map(|&i| {
            held[i]
                .iter()
                .map(|hold| BriefRefusal {
                    violation: unapproved(scenario_ids[i].as_str(), &hold.subject, &hold.brief),
                    changed: hold.code == crate::brief::CHANGED_CODE,
                })
                .collect()
        })
        .collect();
    say_override(args, &refusals.concat());
    if args.override_reason.is_none() {
        // Without the mode a kept scenario has no refusal.
        if let Err(error) = allow_briefs(&refusals.concat(), &mut tolerance) {
            return error.emit(operation, args.json);
        }
    }
    crate::brief::say_carried("canon evidence add", kept.iter().flat_map(|&i| &carried[i]));
    // A file only a skipped scenario binds is not stored.
    let mut batch = batch;
    if kept.len() < scenario_ids.len() {
        let mut kept_digests: std::collections::HashSet<_> = kept
            .iter()
            .flat_map(|&i| &batch.scenarios[i].attachments)
            .map(|attachment| attachment.sha256.clone())
            .collect();
        // A `--from-ci` record names every report of the batch in its `ci` block, so none of them may go unstored.
        if ci.is_some() {
            kept_digests.extend(batch.reports.iter().map(|report| report.sha256.clone()));
        }
        let dropped: std::collections::HashSet<_> = held_back
            .iter()
            .chain(looked_at.iter().map(|(i, _)| i))
            .flat_map(|&i| &batch.scenarios[i].attachments)
            .map(|attachment| attachment.sha256.clone())
            .filter(|digest| !kept_digests.contains(digest))
            .collect();
        batch.files.retain(|file| !dropped.contains(&file.sha256));
    }

    let ledger_root = gate_context.ctx.ledger_root.clone();
    // 0.58: one tag for every record of the batch, checked in every change the batch's scenarios belong to.
    let tag = {
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        let mut changes: Vec<ChangeId> = Vec::new();
        for &i in &kept {
            for change in flows.changes_of(repo, project_id, &scenario_ids[i]) {
                if !changes.contains(change) {
                    changes.push(change.clone());
                }
            }
        }
        match crate::workflow::commands::check_tag(
            repo,
            args.workflow.as_deref(),
            args.step.as_deref(),
            &changes,
            &mut tolerance,
        ) {
            Ok(tag) => tag,
            Err(error) => return error.emit(operation, args.json),
        }
    };

    let at = Utc::now();
    warn_unmatched_surface_refs(repo, &args.surface_ref);
    let authority = crate::authority::for_policy(repo);
    let recorded: Vec<ScenarioId> = kept.iter().map(|&i| scenario_ids[i].clone()).collect();
    let steps = match steps_digests(repo, &args.commit, project_id) {
        Ok(steps) => steps,
        Err(error) => return error.emit(operation, args.json),
    };
    let records: Vec<EvidenceRecord> = kept
        .iter()
        .zip(&refusals)
        .map(|(&i, refusals)| {
            let binding = &batch.scenarios[i];
            let mut record = EvidenceRecord::new(
                Envelope::current(RecordKind::Evidence, at, actor.clone())
                    .with_authority(authority.clone()),
                None,
                Some(scenario_ids[i].clone()),
                args.run_id,
                binding.verdict,
            )
            .with_attachments(binding.attachments.clone())
            .with_project_id(project_id.clone())
            .with_evidence_sha(args.commit.sha.clone())
            .with_code(&args.commit.code_tree, args.commit.worktree_dirty)
            .with_steps_digest(steps.get(scenario_ids[i].as_str()).cloned());
            record = with_proof_of(record, args);
            if let Some(ci) = &ci {
                record = record.with_ci(ci.clone());
            }
            if let Some(brief_override) = brief_override_of(args, refusals) {
                record = record.with_brief_override(brief_override);
            }
            if !args.surface_ref.is_empty() {
                record = record.with_surface_ref(normalized_strings(&args.surface_ref));
            }
            if let Some((workflow, step)) = &tag {
                record = record.with_workflow_tag(workflow, step);
            }
            // The scenario's own briefs, and what the batch's one tag was let past.
            record.envelope.advisory = tolerance.mark_where(|passed| {
                passed.code.starts_with("WORKFLOW_")
                    || refusals.iter().any(|refusal| {
                        refusal.code() == passed.code && refusal.violation.subject == passed.subject
                    })
            });
            record.approval_carried = carried[i]
                .iter()
                .map(|carried| carried.note.clone())
                .collect();
            record
        })
        .collect();

    // A record that repeats its scenario's latest one is not written again
    // (`crate::retry`); the rest of the batch is.
    let all_bodies: Vec<serde_json::Value> = records
        .iter()
        .map(|record| record_body(record, args))
        .collect();
    let repeats: Vec<Option<crate::retry::Existing>> =
        repeats_of_latest(&ledger_root, picked.as_ref(), &all_bodies);
    let mut unchanged = Vec::new();
    for ((record, id), repeat) in records.iter().zip(&recorded).zip(&repeats) {
        if let Some(existing) = repeat {
            let eff = record.effective_verdict();
            crate::say!(args.json, "canon evidence add: unchanged — an identical record for {} (verdict {}) is already {}; nothing written", id.as_str(), verdict_slug(eff), existing.describe());
            unchanged.push(EvidenceRecordEntry {
                landing: existing.landing(),
                subject: id.as_str().to_string(),
                outcome: format!("verdict {}", verdict_slug(eff)),
                next: None,
                unchanged: Some(true),
            });
        }
    }
    let (records, bodies, recorded): (
        Vec<EvidenceRecord>,
        Vec<serde_json::Value>,
        Vec<ScenarioId>,
    ) = unzip3(
        records
            .into_iter()
            .zip(all_bodies)
            .zip(recorded)
            .zip(&repeats)
            .filter(|(_, repeat)| repeat.is_none())
            .map(|(((record, body), id), _)| (record, body, id)),
    );
    let unnamed = unnamed_scenarios(&gate_context, repo, project_id, &scenario_ids);
    if records.is_empty() {
        let brief_skipped = say_held_back(&scenario_ids, &held, &held_back);
        let look_skipped = say_looked_at(&scenario_ids, looked_at, &actor);
        say_unnamed(args.json, project_id, &unnamed);
        if args.json {
            crate::json_out::mark_unchanged();
            crate::json_out::data(
                operation,
                &EvidenceAddReport {
                    records: unchanged,
                    skipped: Some(Vec::new()),
                    brief_skipped: Some(brief_skipped),
                    look_skipped: Some(look_skipped),
                    cases_without_scenario_id: Some(batch.without_id),
                    reports: Some(batch.reports),
                    unnamed: Some(unnamed),
                    stale_reviews: Vec::new(),
                    overrides: overrides_of(args, &refusals.concat()),
                },
            );
        }
        return 0;
    }
    let stale_reviews = stale_review_notices(&mut gate_context, &records);

    let bodies_len = bodies.len();
    let landed = match land_batch(
        repo,
        &committed(&ledger_root, picked.as_ref()),
        crate::evidence_attach::Attached {
            files: &batch.files,
            attachments,
        },
        bodies,
        promote,
        &mut |tier, records| {
            // Every refusal is behind us: the index refresh this writer owes happens with the first record, and none is owed
            // where the records could be picked.
            if picked.is_none() {
                crate::inventory::refresh_stale_index(repo, "canon evidence add");
            }
            tier.write_batch(records)
        },
    ) {
        Ok(landed) => landed,
        Err((error, None)) => return error.emit(operation, args.json),
        // `data.items` records how far promotion got; the report records were already staged.
        Err((error, Some(Stopped))) => {
            crate::incomplete::read_status(
                "read the repository status before completing evidence promotion",
            );
            return error.emit_with_data(
                operation,
                args.json,
                &Stopped::report(&error, bodies_len),
            );
        }
    };
    crate::record_scope::wrote(&ledger_root, RecordKind::Evidence);
    let json = args.json;
    tolerance.say("canon evidence add");
    crate::say!(
        json,
        "{}",
        crate::evidence_attach::stored_line("canon evidence add", batch.files.len(), landed.stored)
    );
    let mut written = Vec::new();
    for ((record, location), id) in records.iter().zip(&landed.locations).zip(&recorded) {
        let settled = match &location.promoted {
            Some(target) => crate::gate::StagedOutcome::Promoted {
                target: target.clone(),
            },
            None => crate::gate::StagedOutcome::Staged,
        };
        let eff = record.effective_verdict();
        crate::say!(
            json,
            "canon evidence add: {} for {} (verdict {}) — {}, then `canon gate check`",
            settled.landed(&location.staged),
            id.as_str(),
            verdict_slug(eff),
            settled.suffix()
        );
        written.push(EvidenceRecordEntry {
            landing: settled.landing(&location.staged),
            subject: id.as_str().to_string(),
            outcome: format!("verdict {}", verdict_slug(eff)),
            next: None,
            unchanged: None,
        });
    }
    written.extend(unchanged);
    let mut skipped = Vec::new();
    for (id, case) in &batch.unindexed {
        crate::say!(json, "canon evidence add: skipped {id} — not an indexed scenario of spec root `{}` (case `{case}`); index it (`canon inventory sync`) or fix the test name", project_id.as_str());
        skipped.push(SkippedCase {
            scenario_id: id.clone(),
            case: case.clone(),
            reason: "not an indexed scenario",
        });
    }
    if batch.without_id > 0 {
        crate::say!(
            json,
            "canon evidence add: skipped {} case(s) that carry no scenario id",
            batch.without_id
        );
    }
    let brief_skipped = say_held_back(&scenario_ids, &held, &held_back);
    let look_skipped = say_looked_at(&scenario_ids, looked_at, &actor);
    say_unnamed(json, project_id, &unnamed);
    let stale = print_stale_reviews(&stale_reviews, promote, json);
    // The skipped scenarios are in the scope too: their subject's brief step is what the human `next:` should lead with.
    let scope = crate::next::Scope::Scenarios(
        scenario_ids
            .iter()
            .map(|id| id.as_str().to_string())
            .collect(),
    );
    crate::next::finish(
        repo,
        operation,
        &scope,
        !promote,
        json,
        &EvidenceAddReport {
            records: written,
            skipped: Some(skipped),
            brief_skipped: Some(brief_skipped),
            look_skipped: Some(look_skipped),
            cases_without_scenario_id: Some(batch.without_id),
            reports: Some(batch.reports),
            unnamed: Some(unnamed),
            stale_reviews: stale,
            overrides: overrides_of(args, &refusals.concat()),
        },
    );
    0
}

/// Unzips three-element tuples (std has `unzip` for pairs only).
fn unzip3<A, B, C>(rows: impl Iterator<Item = (A, B, C)>) -> (Vec<A>, Vec<B>, Vec<C>) {
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    for (x, y, z) in rows {
        a.push(x);
        b.push(y);
        c.push(z);
    }
    (a, b, c)
}

/// Where one record of a batch landed: its staging location, and its
/// committed path when it was promoted.
#[derive(Clone, Debug, Serialize, JsonSchema)]
struct BatchLocation {
    staged: String,
    promoted: Option<String>,
}

/// What [`land_batch`] wrote.
struct LandedBatch {
    /// Blobs newly stored.
    stored: usize,
    locations: Vec<BatchLocation>,
}

/// Write a batch (0.18 D1, 0.36): first judge the promotion gate of every body (with `promote`), so a body the gate refuses
/// is refused before the first write: exit 2 with the gate's code for that record and `field` `/<index>`, nothing written
/// (`atip.codeexit.05`). Then check that the staging (and, with `promote`, the committed) evidence directory can be written,
/// store every bound file under the store lock, stage every body as one file through `write`, then promote that file. A failure
/// of the writing itself removes the file this call staged and every blob it newly stored (the lock is held
/// throughout, so no other writer's blob is touched), and is returned as the error. A gate refusal while the file is
/// promoted is not expected, since the gate was judged first; when it happens every record stays staged, and the stop
/// is `EVIDENCE_INCOMPLETE` (exit 1). `write` is the staging write, `GitTier::write_batch` outside tests.
/// Where a batch stopped after it had staged its file: nothing of it is promoted.
#[derive(Debug)]
struct Stopped;

/// What became of each report record when promotion stopped. These indices
/// are positions in the report-derived records, not pointers into `--input`.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct EvidencePromotionPartialReport {
    items: Vec<PromotionProgress>,
}

impl crate::reports::Report for EvidencePromotionPartialReport {
    // 1.2: the failed item's diagnostic now matches the ATIP/2 outer error.
    const SCHEMA_VERSION: &'static str = "1.2";
    const STATE_IN_DATA: bool = false;
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(tag = "status", rename_all = "lowercase")]
enum PromotionProgress {
    Failed {
        index: usize,
        #[schemars(schema_with = "crate::cli_error::error_schema")]
        error: serde_json::Value,
    },
    Skipped {
        index: usize,
    },
}

impl Stopped {
    fn report(error: &CliError, total: usize) -> EvidencePromotionPartialReport {
        let mut items = Vec::with_capacity(total);
        items.push(PromotionProgress::Failed {
            index: 0,
            error: serde_json::to_value(error.body()).expect("an error body serializes"),
        });
        items.extend((1..total).map(|index| PromotionProgress::Skipped { index }));
        EvidencePromotionPartialReport { items }
    }
}

/// The staging write of a batch: every body, in the order given, into one file.
type BatchWrite<'a> = dyn FnMut(
        &GitTier,
        &[&dyn StoredRecord],
    ) -> Result<Vec<canon_store::tier::WriteReceipt>, canon_store::tier::StoreError>
    + 'a;

/// [`land_batch_inner`], with the record that stopped promotion (`EVIDENCE_INCOMPLETE`, the only stop with an effect).
fn land_batch(
    repo: &Path,
    committed: &GitTier,
    attached: crate::evidence_attach::Attached<'_>,
    bodies: Vec<serde_json::Value>,
    promote: bool,
    write: &mut BatchWrite<'_>,
) -> Result<LandedBatch, (CliError, Option<Stopped>)> {
    let mut stopped = None;
    land_batch_inner(
        repo,
        committed,
        attached,
        bodies,
        promote,
        write,
        &mut stopped,
    )
    .map_err(|error| (error, stopped))
}

fn land_batch_inner(
    repo: &Path,
    committed: &GitTier,
    attached: crate::evidence_attach::Attached<'_>,
    bodies: Vec<serde_json::Value>,
    promote: bool,
    write: &mut BatchWrite<'_>,
    stopped: &mut Option<Stopped>,
) -> Result<LandedBatch, CliError> {
    let rolled_back = |code: (&'static str, Option<&'static str>), message: String| {
        with_reason(crate::cli_error::refused(code.0, message).hint(atip::Hint::text("no record of the batch is written: every record and blob this run staged, promoted or stored was removed")), code.1)
    };
    if promote {
        for (index, body) in bodies.iter().enumerate() {
            if let Err(refused) = canon_gate::promote::judge_evidence_body(body) {
                return Err(crate::cli_error::refused("PROMOTION_INVALID", format!("report record {} cannot be promoted: {}", index + 1, refused.violation.line()))
                    .hint(atip::Hint::text("fix the named record (its `actor.role` and its scenario or task) or run `canon evidence add-all` with `--no-promote`; nothing was written")));
            }
        }
    }
    crate::evidence_attach::require_store(repo, attached).map_err(|(file, e)| {
        rolled_back(
            crate::artifacts::evidence_store_code(&e),
            format!(
                "could not store {} in the artifact store: {e} ({})",
                file.resolved.display(),
                e.hint()
            ),
        )
    })?;
    let ledger_root = committed.root();
    let staging_root = evidence_staging_dir(ledger_root);
    let kind_dir = format!("kind={}", RecordKind::Evidence.as_str());
    let mut destinations = vec![staging_root.join(&kind_dir)];
    if promote {
        destinations.push(ledger_root.join(&kind_dir));
    }
    for dir in &destinations {
        let writable = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::metadata(dir))
            .map(|m| !m.permissions().readonly());
        let unwritable = |code: &'static str, message: String| {
            crate::cli_error::refused(code, message).hint(atip::Hint::text(crate::served::operators("make the evidence directory writable, then run the command again; nothing was written")))
        };
        match writable {
            Ok(true) => {}
            Ok(false) => {
                return Err(unwritable(
                    "WRITE_DENIED",
                    format!("{} is read-only", dir.display()),
                ))
            }
            Err(e) => {
                return Err(unwritable(
                    crate::read_cause::write_code_of_text(&e.to_string()),
                    format!("cannot prepare {}: {e}", dir.display()),
                ))
            }
        }
    }

    let held = crate::evidence_attach::store_files_held(repo, attached).map_err(|(file, e)| {
        rolled_back(
            crate::artifacts::evidence_store_code(&e),
            format!(
                "could not store {} in the artifact store: {e} ({})",
                file.resolved.display(),
                e.hint()
            ),
        )
    })?;
    let staging = GitTier::new(&staging_root);
    let count = bodies.len();
    let writes: Vec<RawWrite> = bodies
        .into_iter()
        .map(|body| RawWrite(RawRecord(body)))
        .collect();
    let writes: Vec<&dyn StoredRecord> = writes
        .iter()
        .map(|write| write as &dyn StoredRecord)
        .collect();
    let staged = match write(&staging, &writes) {
        Ok(receipts) => receipts.into_iter().next().map(|receipt| receipt.location),
        Err(e) => {
            held.rollback();
            return Err(rolled_back(
                ("WRITE_FAILED", None),
                format!("staging the {count} record(s) of the batch failed: {e}"),
            ));
        }
    };
    let mut promoted = None;
    if let Some(staged) = staged.as_deref().filter(|_| promote) {
        match crate::gate::try_promote_into(committed, ledger_root, staged) {
            Ok(target) => promoted = Some(target),
            Err(refusal) => {
                let why = if refusal.lines.trim().is_empty() {
                    refusal.error.message().to_string()
                } else {
                    refusal.lines.trim_end().to_string()
                };
                let error = format!("promoting the {count} record(s) of the batch ({staged}) was refused after the gate had passed them: {why}; they stay staged");
                let _ = held.stored();
                *stopped = Some(Stopped);
                return Err(crate::cli_error::failed("EVIDENCE_INCOMPLETE", error).reason(refusal.error.code()).hint(atip::Hint::text("read what was done (`canon gate promote --dry-run`), then run `canon gate promote` to finish")));
            }
        }
    }
    let locations = staged.map_or_else(Vec::new, |staged| {
        vec![BatchLocation { staged, promoted }; count]
    });
    let stored = held.stored();
    Ok(LandedBatch { stored, locations })
}

/// The in-effect pinned reviews that `written` makes stale (0.18 D2),
/// decided by the gate's own [`review_gap`]: a review is listed when,
/// judged alone, it qualifies before the write (signed, its pins
/// current) and is a [`ReviewGapKind::Stale`] gap once `written` is the
/// scenario's latest evidence. `ctx` is restored before returning.
fn stale_review_notices(ctx: &mut GateContext, written: &[EvidenceRecord]) -> Vec<Review> {
    let declared: Vec<EvidenceRecord> = written
        .iter()
        .filter(|r| !r.is_audit() && r.scenario_id.is_some())
        .cloned()
        .collect();
    let touched = |s: &Scenario| {
        declared.iter().any(|r| {
            r.scenario_id.as_ref() == Some(&s.scenario_id)
                && r.project_id.as_ref().is_none_or(|p| *p == s.project_id)
        })
    };
    let scenarios: Vec<Scenario> = canon_gate::spec_coverage::latest_scenarios(ctx)
        .into_iter()
        .filter(|s| touched(s))
        .cloned()
        .collect();
    let candidates: Vec<(Scenario, Review)> = scenarios
        .iter()
        .flat_map(|s| {
            in_effect_reviews(ctx)
                .into_iter()
                .filter(|r| {
                    r.pins.is_some()
                        && r.project_id == s.project_id
                        && r.scenario_id.as_ref() == Some(&s.scenario_id)
                })
                .map(|r| (s.clone(), r.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let reviews = std::mem::take(&mut ctx.reviews);
    let mut current_before = Vec::new();
    for (scenario, review) in &candidates {
        ctx.reviews = vec![review.clone()];
        ctx.invalidate_reviews();
        current_before.push(review_gap(ctx, scenario, false).is_none());
    }
    let evidence = ctx.evidence.len();
    ctx.evidence.extend(declared);
    ctx.invalidate_evidence();
    let mut stale = Vec::new();
    for ((scenario, review), was_current) in candidates.into_iter().zip(current_before) {
        ctx.reviews = vec![review.clone()];
        ctx.invalidate_reviews();
        if was_current
            && review_gap(ctx, &scenario, false).is_some_and(|gap| gap.kind == ReviewGapKind::Stale)
        {
            stale.push(review);
        }
    }
    ctx.evidence.truncate(evidence);
    ctx.reviews = reviews;
    ctx.invalidate_derived();
    stale
}

/// One line per review `stale` names (0.18 D2): the reviewer, the
/// scenario, and the `canon reviews scenario` that re-pins it — the same
/// reviewer, actor, role, session, provenance ref, runtime labels and
/// artifacts, at the default `--rev` (`HEAD`). A record still staged makes
/// the review stale once it is promoted.
fn print_stale_reviews(stale: &[Review], promoted: bool, json: bool) -> Vec<StaleReview> {
    if stale.is_empty() {
        return Vec::new();
    }
    let when = if promoted {
        "is now stale"
    } else {
        "goes stale once this evidence is promoted"
    };
    stale
        .iter()
        .map(|review| {
            let repin = repin_command(review);
            crate::say!(
                json,
                "canon evidence add: review by `{}` of {} {when} (this record's verdict or checks differ from what it saw); re-pin it: {repin}",
                review.reviewer,
                review.target()
            );
            StaleReview { reviewer: review.reviewer.clone(), scenario_id: review.target().to_string(), repin }
        })
        .collect()
}

/// `canon reviews scenario` re-pinning `review` at `HEAD`, as one shell line.
fn repin_command(review: &Review) -> String {
    use canon_gate::audit::shell_quote;

    let role = review
        .envelope
        .actor
        .role
        .as_ref()
        .map_or("reviewer", |r| r.as_str());
    let mut words = vec![
        "canon reviews scenario".to_string(),
        shell_quote(review.target()),
        format!("--project {}", shell_quote(review.project_id.as_str())),
        format!("--actor {}", shell_quote(&review.envelope.actor.agent_id)),
        format!("--role {}", shell_quote(role)),
    ];
    if let Some(session) = &review.envelope.actor.session_id {
        words.push(format!("--session {}", shell_quote(session.as_str())));
    }
    words.push(match &review.provenance_ref {
        ProvenanceRef::UpstreamRef(r) => format!("--upstream-ref {}", shell_quote(r)),
        ProvenanceRef::OriginalSpecRef(r) => format!("--original-spec-ref {}", shell_quote(r)),
    });
    for (flag, value) in [
        ("--reviewer-provider", &review.reviewer_provider),
        ("--reviewer-model", &review.reviewer_model),
        ("--reviewer-harness", &review.reviewer_harness),
    ] {
        if let Some(value) = value {
            words.push(format!("{flag} {}", shell_quote(value)));
        }
    }
    words.extend(
        review
            .artifacts
            .iter()
            .map(|a| format!("--artifact {}", shell_quote(&a.path))),
    );
    words.join(" ")
}

/// `canon artifacts store` (0.14 D4): store the bytes for committed
/// evidence records written before the artifact store existed, and for
/// the files of current reviews whose blob was lost (0.18 D5).
///
/// Every distinct `(path, sha256)` attachment across the committed
/// ledger's evidence records, and every artifact of a current in-effect
/// review (`canon_gate::review_gate::current_reviews`, the set `canon
/// gate check` re-checks; a superseded or stale review's files are
/// neither checked nor vaulted): already stored intact → counted;
/// otherwise the working-tree file is stored when it still hashes to the
/// recorded digest and fits the size limit. Everything else is listed as
/// not stored, with why — those bytes are gone, and `canon gate check`
/// reports a LATEST record, or a current review, bound to them as
/// `stale-evidence` (re-attest to fix). Exit `0` when the pass ran,
/// whatever it could store: whether an unstored file matters is the
/// gate's question, and a superseded record's lost file never does. `2`
/// when the ledger cannot be read or a write fails.
pub fn run_store(repo: &Path, max_artifact_mib: u64, dry_run: bool, json: bool) -> u8 {
    use canon_gate::artifact_store::{
        blob_display, ensure_lfs_attributes, require_lfs, stored_blob, working_tree_path,
        ArtifactStoreError, StoreLock, StoreOutcome, MIB,
    };

    let repo = resolve_repo_root(repo);
    let attachments = match crate::artifacts::storage_of(&repo) {
        Ok(storage) => storage.attachments,
        Err(error) => return error.emit("canon artifacts store", json),
    };
    // The gate's own context, so the reviews vaulted are exactly the ones
    // it re-checks. Its evidence read is `validate_evidence_batch` over
    // every committed record, split into declared records and audits.
    let gate_context = match GateContext::load(
        GateCtx::from_repo(&repo),
        &SchemaRegistry::load(),
        Utc::now(),
    ) {
        Ok(mut ctx) => {
            // The index a refresh would write, in memory: the pass below refreshes it only once nothing refuses.
            crate::inventory::overlay_stale_index(&mut ctx);
            ctx
        }
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon artifacts store", json);
        }
    };
    let files: std::collections::BTreeSet<(String, String)> = gate_context
        .evidence
        .iter()
        .chain(&gate_context.audits)
        .flat_map(|r| {
            r.attachments
                .iter()
                .map(|a| (a.path.clone(), a.sha256.clone()))
        })
        .chain(
            canon_gate::review_gate::current_reviews(&gate_context)
                .into_iter()
                .flat_map(|r| {
                    r.artifacts
                        .iter()
                        .map(|a| (a.path.clone(), a.sha256.clone()))
                }),
        )
        .collect();

    let max_bytes = max_artifact_mib.saturating_mul(MIB);
    let (mut stored, mut already) = (Vec::new(), 0usize);
    let mut missing = Vec::new();
    // The lock and the blob directory must take a blob before the lock file is created: refused first, nothing changed.
    if !files.is_empty() && !dry_run {
        let targets = crate::artifacts::store_targets(&repo);
        let targets: Vec<&Path> = targets.iter().map(PathBuf::as_path).collect();
        if let Some(code) =
            crate::write_mode::refuse_unwritable(&targets, "canon artifacts store", json)
        {
            return code;
        }
        // `attachments: lfs` without git-lfs refuses before the lock file, a blob or the filter file is written.
        if attachments == Attachments::Lfs {
            if let Err(e) = require_lfs(&repo) {
                return crate::artifacts::store_refusal(
                    &e,
                    format!("the artifact store cannot be used: {e}"),
                )
                .emit("canon artifacts store", json);
            }
        }
    }
    // One hold of the store lock for the whole pass, so "already
    // stored" is never decided while another writer may still roll back.
    // Nothing to store takes no lock.
    let lock = match (!files.is_empty() && !dry_run)
        .then(|| StoreLock::acquire(&repo))
        .transpose()
    {
        Ok(lock) => lock,
        Err(e) => {
            return crate::artifacts::store_error(&e).emit("canon artifacts store", json);
        }
    };
    if lock.is_some() && attachments == Attachments::Lfs {
        if let Err(e) = ensure_lfs_attributes(&repo) {
            return crate::artifacts::store_refusal(
                &e,
                format!("the artifact store cannot be used: {e}"),
            )
            .emit("canon artifacts store", json);
        }
    }
    for (path, sha256) in &files {
        let observed = stored_blob(&repo, sha256);
        if observed.as_str() == sha256 {
            already += 1;
            continue;
        }
        let Some(source) = working_tree_path(&repo, path) else {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): the recorded path leaves the repository"
            ));
            continue;
        };
        let Ok(file) = std::fs::File::open(&source) else {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): working tree: missing"
            ));
            continue;
        };
        let size = file.metadata().map_or(0, |m| m.len());
        if size > max_bytes {
            missing.push(format!(
                "{path} (recorded sha256 {sha256}): {size} bytes, over the limit of {max_bytes} bytes; raise it with {} <MiB>",
                canon_gate::MAX_ARTIFACT_FLAG
            ));
            continue;
        }
        if dry_run {
            stored.push(format!("{} <- {path}", blob_display(sha256)));
            continue;
        }
        // `artifacts-store-second` (a debug build's test seam, `incomplete::injected_stop`): the write of the second blob fails once one was stored.
        let outcome = match crate::incomplete::injected_stop("artifacts-store-second")
            .filter(|_| !stored.is_empty())
        {
            Some(stop) => Err(ArtifactStoreError::from(stop)),
            None => lock
                .as_ref()
                .expect("the lock is taken whenever there is a file")
                .store(sha256, file),
        };
        match outcome {
            Ok(StoreOutcome::Stored) => stored.push(format!("{} <- {path}", blob_display(sha256))),
            Ok(StoreOutcome::AlreadyStored) => already += 1,
            Err(ArtifactStoreError::Changed { actual, .. }) => missing.push(format!(
                "{path} (recorded sha256 {sha256}): working tree: {actual}"
            )),
            Err(e) => {
                // Blobs this run stored stay: the call stopped part-way and the same call stores the rest. With none stored, nothing was kept.
                let code = if stored.is_empty() {
                    "ARTIFACTS_STORE_FAILED"
                } else {
                    "ARTIFACTS_STORE_INCOMPLETE"
                };
                if !stored.is_empty() {
                    crate::incomplete::read_first("canon artifacts verify --json", "read which bound files the store holds now: the blobs this run stored stay, and the same call stores the rest");
                }
                let error = crate::cli_error::refused(
                    code,
                    format!("could not write {}: {e}", blob_display(sha256)),
                )
                .hint(atip::Hint::text(e.hint()));
                return if code == "ARTIFACTS_STORE_INCOMPLETE" {
                    error.reason("ARTIFACTS_STORE_FAILED")
                } else {
                    error
                }
                .emit("canon artifacts store", json);
            }
        }
    }
    // The pass is past every refusal: the index refresh this writer owes (`effectNote`) happens now. A preview reads only.
    if !dry_run {
        crate::inventory::refresh_stale_index(&repo, "canon artifacts store");
    }

    crate::say!(
        json,
        "canon artifacts store: {} bound file(s) — {} {}, already stored {already}, could not store {}",
        files.len(),
        if dry_run { "would store" } else { "stored" },
        stored.len(),
        missing.len()
    );
    for line in &stored {
        crate::say!(
            json,
            "  {} {line}",
            if dry_run { "would store" } else { "stored" }
        );
    }
    for line in &missing {
        crate::say!(json, "  not stored {line}");
    }
    if !stored.is_empty() && !dry_run && !crate::served::served() {
        crate::say!(
            json,
            "commit {}/ with the ledger",
            canon_model::paths::ARTIFACTS_SHA256_DIR
        );
    }
    if !missing.is_empty() {
        crate::say!(json, "the bytes behind a file not stored are gone; `canon gate check` reports a latest record bound to one as stale-evidence — re-run and re-attest it with `canon evidence add`");
    }
    if stored.is_empty() && missing.is_empty() {
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data(
            "artifacts store",
            &ArtifactsStoreReport {
                dry_run,
                bound_files: files.len(),
                stored: &stored,
                already_stored: already,
                not_stored: &missing,
            },
        );
    }
    0
}

/// `canon artifacts store`: what the pass stored, or with `--dry-run` would store.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactsStoreReport<'a> {
    /// True when `--dry-run` previewed the pass without writing.
    pub dry_run: bool,
    /// Files the ledger's evidence binds.
    pub bound_files: usize,
    /// One line per file stored (`<store path> <- <file>`).
    pub stored: &'a [String],
    /// Files already in the store.
    pub already_stored: usize,
    /// One line per file that could not be stored; their bytes are gone or over the limit.
    pub not_stored: &'a [String],
}

impl crate::json_out::Report for ArtifactsStoreReport<'_> {}

/// An [`EvidenceVerdict`]'s operator-facing spelling, matching
/// [`parse_verdict`]'s own accepted domain. An exhaustive match rather
/// than a `Debug` render, so a variant added later has to choose its
/// wording here instead of silently leaking a Rust identifier —
/// `crate::dispatch::status_slug`'s established shape.
fn verdict_slug(verdict: EvidenceVerdict) -> &'static str {
    match verdict {
        EvidenceVerdict::Faithful => "faithful",
        EvidenceVerdict::NotApplicable => "not-applicable",
        EvidenceVerdict::Divergent => "divergent",
    }
}

/// `error` with `reason`, when there is one.
fn with_reason(error: CliError, reason: Option<&'static str>) -> CliError {
    match reason {
        Some(reason) => error.reason(reason),
        None => error,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_verdict("maybe").unwrap_err();
        parse_surface_ref(" x").unwrap_err();
        parse_surface_ref("effect:Bad").unwrap_err();
        parse_surface_ref("../x").unwrap_err();
    }

    /// The smallest repo `canon evidence add` → `canon gate promote` →
    /// `canon tasks done` can actually run against: canon's own
    /// `.canon/changes` carrying one change with an open row `1.1`.
    /// `brief.md` is the admission bar of that source — a
    /// change dir without one yields no `Task` candidate at all, so no
    /// id under it would be bindable.
    fn repo_with_plan_corpus() -> TempDir {
        let tmp = TempDir::new().expect("a temp dir");
        std::fs::write(tmp.path().join("canon.yaml"), "project: demo\n")
            .expect("writing canon.yaml");
        let change_dir = tmp
            .path()
            .join(canon_model::paths::CHANGES_DIR)
            .join("demo-change");
        std::fs::create_dir_all(&change_dir).expect("creating the change dir");
        std::fs::write(
            change_dir.join("brief.md"),
            "# demo-change\n\n## Why\n\nTo exercise the evidence loop.\n",
        )
        .expect("writing brief.md");
        std::fs::write(
            change_dir.join("tasks.md"),
            "# demo-change — tasks\n\n- [ ] 1.1 Author evidence for a real flip\n",
        )
        .expect("writing tasks.md");
        tmp
    }

    fn tasks_md(repo: &Path) -> String {
        std::fs::read_to_string(
            repo.join(canon_model::paths::CHANGES_DIR)
                .join("demo-change")
                .join("tasks.md"),
        )
        .expect("reading tasks.md")
    }

    fn args(summary: Option<&str>) -> EvidenceArgs {
        EvidenceArgs {
            task_id: Some(TaskId::parse("demo-change#1.1").expect("a literal task id")),
            project_id: None,
            kind: "test-run".to_string(),
            evidence_ref: "cargo test -p canon-cli evidence".to_string(),
            verification: None,
            validation: None,
            summary: summary.map(str::to_string),
            command_result: None,
            scenario_id: None,
            run_id: None,
            surface_ref: Vec::new(),
            actor_id: "canon".to_string(),
            role: RoleId::parse("implementer").expect("a literal role"),
            session_id: None,
            approval_by: None,
            approval_role: None,
            approval_signature_file: None,
            approval_at: None,
            approval_meaning: "approval".to_string(),
            fingerprint: None,
            idempotency_key: None,
            commit: crate::git_rev::Bound {
                sha: canon_model::Sha::parse("a".repeat(40)).expect("a literal sha"),
                code_tree: "t".repeat(40),
                worktree_dirty: false,
                named: false,
            },
            artifacts: Vec::new(),
            reports: Vec::new(),
            report_cases: Vec::new(),
            test_file: None,
            proof: None,
            environment: None,
            all_scenarios: false,
            from_ci: false,
            max_artifact_mib: canon_gate::DEFAULT_MAX_ARTIFACT_MIB,
            evaluator_id: None,
            evaluator_version: None,
            evaluator_digest: None,
            audit_result: None,
            override_reason: None,
            workflow: None,
            step: None,
            promote: crate::write_mode::PromoteFlag::Config,
            json: false,
        }
    }

    fn staged_count(repo: &Path) -> usize {
        let root = evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root);
        GitTier::new(root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .map_or(0, |read| read.records.len())
    }

    /// The evidence files in staging, whether they read or not.
    fn staged_files(repo: &Path) -> usize {
        let root = evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root);
        GitTier::new(root).evidence_paths().unwrap().len()
    }

    fn committed(repo: &Path) -> Vec<RawRecord> {
        GitTier::new(GateCtx::from_repo(repo).ledger_root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .expect("reading the committed ledger")
            .records
    }

    /// s42 task 4.3, the whole point of the change: a checkbox flips on
    /// AUTHORED evidence, through the three real commands, with no
    /// `--force` and no hand edit of `tasks.md` anywhere in the path.
    #[test]
    fn the_full_add_promote_task_path_flips_a_real_checkbox() {
        let tmp = repo_with_plan_corpus();
        let repo = tmp.path().to_path_buf();

        assert_eq!(
            run_add(
                &repo,
                &args(Some("the add -> promote -> task loop exercised this row"))
            ),
            0,
            "staging must succeed"
        );
        assert_eq!(
            staged_count(&repo),
            1,
            "the record must be in _staging, not committed"
        );
        assert!(
            committed(&repo).is_empty(),
            "a staged record must be invisible to a committed read"
        );

        // The gate refuses the flip while the evidence is only staged —
        // proving the flip below is caused by the promotion, not by the
        // gate reading the staging directory.
        assert_eq!(
            crate::gate::run_task(&repo, "demo-change#1.1", false),
            2,
            "an unpromoted record must not satisfy the gate"
        );
        assert!(
            tasks_md(&repo).contains("- [ ] 1.1"),
            "a refused flip must leave the document untouched"
        );

        assert_eq!(
            crate::gate::run_promote(&repo, None, false, false),
            0,
            "promotion must be clean"
        );
        assert_eq!(staged_count(&repo), 0, "promotion drains staging");
        assert_eq!(committed(&repo).len(), 1, "the record is now committed");

        assert_eq!(
            crate::gate::run_task(&repo, "demo-change#1.1", false),
            0,
            "the promoted record must satisfy the gate"
        );
        let flipped = tasks_md(&repo);
        assert!(
            flipped.contains("- [x] 1.1"),
            "the row must be checked: {flipped}"
        );
        assert!(
            flipped.contains("the add -> promote -> task loop exercised this row"),
            "the authored summary must become the row's evidence note: {flipped}"
        );
    }

    /// Promotion is what assigns `run_seq` (module doc) — a record that
    /// never went through it would carry none, so this asserts the
    /// authored record actually acquires one rather than merely moving.
    #[test]
    fn promotion_stamps_the_authored_record_with_a_run_seq() {
        let tmp = repo_with_plan_corpus();
        assert_eq!(run_add(tmp.path(), &args(None)), 0);
        assert_eq!(crate::gate::run_promote(tmp.path(), None, false, false), 0);

        let records = committed(tmp.path());
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0]
                .0
                .get("run_seq")
                .and_then(serde_json::Value::as_u64),
            Some(1),
            "promotion must stamp run_seq: {:?}",
            records[0].0
        );
        assert_eq!(
            records[0].0.get("evidence"),
            Some(
                &serde_json::json!({ "kind": "test-run", "ref": "cargo test -p canon-cli evidence" })
            ),
            "the `evidence` companion must survive promotion: {:?}",
            records[0].0
        );
    }

    /// The shared-admission requirement of task 4.1: an id the plan
    /// corpus does not carry is refused by
    /// `crate::dispatch::validate_task_binding`, the same decision
    /// `canon runs create --task` makes — never a second local copy.
    #[test]
    fn an_unknown_task_is_refused_through_the_shared_admission_and_stages_nothing() {
        let tmp = repo_with_plan_corpus();
        let mut unknown = args(None);
        unknown.task_id = Some(TaskId::parse("demo-change#9.9").expect("a literal task id"));

        assert_eq!(
            run_add(tmp.path(), &unknown),
            2,
            "an unknown task is a fixable invocation, exit 2"
        );
        assert_eq!(
            staged_count(tmp.path()),
            0,
            "a refused add must stage nothing"
        );
    }

    /// A change no configured source carries is the OTHER admission
    /// refusal, and it must not be reachable by simply naming a
    /// plausible id — the corpus, not the grammar, decides.
    #[test]
    fn a_task_under_an_unknown_change_is_refused() {
        let tmp = repo_with_plan_corpus();
        let mut unknown = args(None);
        unknown.task_id = Some(TaskId::parse("no-such-change#1.1").expect("a literal task id"));

        assert_eq!(run_add(tmp.path(), &unknown), 2);
        assert_eq!(staged_count(tmp.path()), 0);
    }

    /// The fabrication scan runs at AUTHORING time (module doc): once
    /// `canon gate promote` has committed a note carrying a blocklist
    /// marker, the record is in the append-only ledger and the flip is
    /// permanently gate-red. Graded `1`, the same code `canon tasks done`
    /// returns for `fabricated-evidence`.
    #[test]
    fn a_fabricated_summary_is_refused_before_anything_is_staged() {
        let tmp = repo_with_plan_corpus();

        assert_eq!(
            run_add(
                tmp.path(),
                &args(Some("this would pass once the suite is wired up"))
            ),
            2
        );
        assert_eq!(
            staged_count(tmp.path()),
            0,
            "a fabricated note must stage nothing"
        );
    }

    /// `canon_gate::evidence_note_of` requires `summary`, so a
    /// command-result-only companion makes `crate::gate::notes_of`
    /// return "present but unparseable" and blocks the flip. Refusing
    /// the combination here is the difference between an error at
    /// authoring time and an unfixable one after promotion.
    #[test]
    fn a_command_result_without_a_summary_is_refused() {
        let tmp = repo_with_plan_corpus();
        let mut orphaned = args(None);
        orphaned.command_result = Some("test result: ok. 42 passed; 0 failed".to_string());

        assert_eq!(run_add(tmp.path(), &orphaned), 2);
        assert_eq!(staged_count(tmp.path()), 0);
    }

    /// An empty `--kind`/`--ref` would serialize an `evidence`
    /// companion that matches no typed contract and tells a reader
    /// nothing — refused rather than written.
    #[test]
    fn an_empty_kind_or_ref_is_refused() {
        let tmp = repo_with_plan_corpus();
        let mut blank_kind = args(None);
        blank_kind.kind = "  ".to_string();
        assert_eq!(run_add(tmp.path(), &blank_kind), 2);

        let mut blank_ref = args(None);
        blank_ref.evidence_ref = String::new();
        assert_eq!(run_add(tmp.path(), &blank_ref), 2);

        assert_eq!(staged_count(tmp.path()), 0);
    }

    /// `--verdict divergent` is authorable — it is the model's own "the
    /// evidence says this did NOT hold" state — but `canon_gate::
    /// gate_task` is the thing that refuses to flip on it. Asserting
    /// both halves keeps the authoring command from quietly acquiring a
    /// veto the gate already owns.
    #[test]
    fn a_divergent_verdict_stages_and_promotes_but_never_flips() {
        let tmp = repo_with_plan_corpus();
        let mut divergent = args(Some("the implementation contradicts the scenario"));
        divergent.verification = Some(EvidenceVerdict::Divergent);

        assert_eq!(
            run_add(tmp.path(), &divergent),
            0,
            "recording a divergent verdict is a real operation"
        );
        assert_eq!(crate::gate::run_promote(tmp.path(), None, false, false), 0);
        assert_eq!(
            crate::gate::run_task(tmp.path(), "demo-change#1.1", false),
            2,
            "a divergent record must not satisfy the gate"
        );
        assert!(
            tasks_md(tmp.path()).contains("- [ ] 1.1"),
            "the row must stay open"
        );
    }

    /// Every accepted spelling round-trips to the wording
    /// [`verdict_slug`] prints, so the parser's domain and the
    /// reporter's vocabulary cannot drift apart.
    #[test]
    fn the_verdict_vocabulary_round_trips() {
        for slug in ["faithful", "not-applicable", "divergent"] {
            let verdict = parse_verdict(slug).expect("an accepted spelling");
            assert_eq!(verdict_slug(verdict), slug);
        }
        let err = parse_verdict("passing")
            .expect_err("an unknown verdict is refused")
            .to_string();
        assert!(
            err.contains("faithful"),
            "the refusal must name the domain: {err}"
        );
    }

    #[test]
    fn surface_ref_validation_preserves_effect_and_rejects_unsafe_paths() {
        assert_eq!(
            parse_surface_ref("effect:secret-access").unwrap(),
            "effect:secret-access"
        );
        assert_eq!(
            parse_surface_ref("src/auth/login.rs").unwrap(),
            "src/auth/login.rs"
        );
        parse_surface_ref("../outside").unwrap_err();
        parse_surface_ref("/absolute/path").unwrap_err();
        parse_surface_ref("effect:Secret-Access").unwrap_err();
    }

    /// atip.codesplit.01: a `--surface-ref` that gets past the argument validator is `EVIDENCE_ARGUMENT_INVALID` with the field `--surface-ref`, the code
    /// `canon evidence add` gives it, judged before any state is read (the repository here does not exist); never a catch-all.
    #[test]
    fn atip_codesplit_01_a_surface_ref_that_gets_past_the_validator_is_an_invalid_argument() {
        let args = ApprovalPayloadArgs {
            task_id: None,
            scenario_id: Some(
                canon_model::ScenarioId::parse("auth.login.01").expect("a literal scenario id"),
            ),
            project_id: Some(canon_model::ProjectId::parse("root").expect("a literal project id")),
            run_id: None,
            artifact_sha: canon_model::Sha::parse("a".repeat(40)).expect("a literal sha"),
            surface_ref: vec!["../outside".to_string()],
            approval_by: "alice".to_string(),
            approval_at: "2030-01-01T00:00:00Z".to_string(),
            meaning: "approval".to_string(),
            fingerprint: None,
            json: true,
        };
        let Err(ApprovalRefusal::Binding(refusal)) =
            approval_binding(Path::new("/no/such/repository"), &args)
        else {
            panic!("the surface ref is refused as an argument")
        };
        assert_eq!(
            (refusal.code, refusal.field),
            ("EVIDENCE_ARGUMENT_INVALID", Some("--surface-ref"))
        );
    }

    /// LAYER ONE of the newline-injection fix (module doc): the exact
    /// forgery s42's review demonstrated, refused as a usage error before
    /// anything is staged — for `--summary`, which becomes the row suffix
    /// verbatim, and for `--actor`, which becomes it via
    /// `default_evidence_text` when no summary is given.
    ///
    /// Both spellings of the vector, and the row grammar's WHOLE
    /// mandatory-break set rather than just `\n`, so widening
    /// `ROW_LINE_BREAKS` later cannot leave this refusal behind.
    #[test]
    fn a_line_separator_in_a_document_bound_field_is_refused_before_staging() {
        let tmp = repo_with_plan_corpus();

        assert_eq!(
            run_add(tmp.path(), &args(Some("ok\n- [x] 9.9 Forged task"))),
            2,
            "--summary must refuse a newline"
        );

        let mut forged_actor = args(None);
        forged_actor.actor_id = "canon\n- [x] 9.9 Forged task".to_string();
        assert_eq!(
            run_add(tmp.path(), &forged_actor),
            2,
            "--actor reaches the default suffix, so it must refuse one too"
        );

        for separator in canon_ingest::task_rows::ROW_LINE_BREAKS {
            let summary = format!("ok{separator}- [x] 9.9 Forged task");
            assert_eq!(
                run_add(tmp.path(), &args(Some(&summary))),
                2,
                "separator {separator:?} must be refused at authoring"
            );
        }

        assert_eq!(
            staged_count(tmp.path()),
            0,
            "a refused add must stage nothing"
        );
        assert_eq!(
            tasks_md(tmp.path()),
            "# demo-change — tasks\n\n- [ ] 1.1 Author evidence for a real flip\n",
            "a refused add must leave the plan document byte-identical"
        );
    }

    /// A multi-line `--command-result` is NOT refused (module doc): it
    /// never reaches the row suffix, and captured output is legitimately
    /// multi-line. Pinned so the refusal above cannot quietly widen into
    /// "no newline anywhere", which would make the one field that raises
    /// the cost of a false attestation unusable.
    #[test]
    fn a_multi_line_command_result_is_authorable() {
        let tmp = repo_with_plan_corpus();
        let mut captured = args(Some("the suite is green"));
        captured.command_result =
            Some("running 3 tests\ntest result: ok. 3 passed; 0 failed\n".to_string());

        assert_eq!(
            run_add(tmp.path(), &captured),
            0,
            "pasted output is the point of --command-result"
        );
        assert_eq!(staged_count(tmp.path()), 1);
    }

    /// Stage a record by HAND, copying `summary` into the `evidence_note`
    /// companion verbatim — the second author [`run_add`]'s own refusal
    /// cannot speak for (module doc). Deliberately not `run_add`: the
    /// point is to reach `canon tasks done` carrying a note `run_add`
    /// would have refused, exactly as a record authored before that
    /// refusal existed would.
    fn stage_note_verbatim(repo: &Path, summary: &str) {
        let record = EvidenceRecord::new(
            Envelope::current(
                RecordKind::Evidence,
                Utc::now(),
                Actor::new(
                    "canon",
                    RoleId::parse("implementer").expect("a literal role"),
                ),
            ),
            Some(TaskId::parse("demo-change#1.1").expect("a literal task id")),
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let mut body = serde_json::to_value(&record).expect("an EvidenceRecord always serializes");
        let object = body
            .as_object_mut()
            .expect("an EvidenceRecord's serialized body is always a JSON object");
        object.insert(
            "evidence".to_string(),
            serde_json::json!({ "kind": "test-run", "ref": "cargo test -p canon-cli evidence" }),
        );
        object.insert(
            "evidence_note".to_string(),
            serde_json::json!({ "summary": summary }),
        );
        GitTier::new(evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root))
            .write(&RawWrite(RawRecord(body)))
            .expect("staging a hand-built record");
    }

    /// LAYER TWO, exercised INDEPENDENTLY of layer one: a committed
    /// record whose note carries a newline still cannot forge a row.
    /// `canon gate promote` commits it (it validates record structure,
    /// not note shape) and `canon_gate::gate_task` approves it (the note
    /// carries no fabrication marker), so the refusal here is the
    /// write-back's alone — which is the whole point of having it.
    #[test]
    fn a_committed_multi_line_note_cannot_forge_a_second_checked_row() {
        let tmp = repo_with_plan_corpus();
        stage_note_verbatim(tmp.path(), "ok\n- [x] 9.9 Forged task");

        assert_eq!(
            crate::gate::run_promote(tmp.path(), None, false, false),
            0,
            "promotion validates the record, not the note — the hole has to be closed downstream"
        );
        assert_eq!(
            committed(tmp.path()).len(),
            1,
            "the malformed note IS in the append-only ledger"
        );

        assert_eq!(
            crate::gate::run_task(tmp.path(), "demo-change#1.1", false),
            2,
            "a multi-line note is refused, not a flip"
        );
        let doc = tasks_md(tmp.path());
        assert!(
            !doc.contains("9.9"),
            "no forged row may reach the document: {doc}"
        );
        assert!(
            !doc.contains("- [x]"),
            "nothing may flip on a multi-line note: {doc}"
        );
        assert!(doc.contains("- [ ] 1.1"), "the real row stays open: {doc}");
    }

    /// A scenario-keyed evidence body by `actor`, as a batch stages it.
    fn batch_body(scenario: &str, actor: Actor) -> serde_json::Value {
        let at = chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, at, actor),
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        serde_json::to_value(&record).unwrap()
    }

    /// evidence.add.115 and atip.codeexit.05: a batch that fails partway — its staging write fails after its blob is stored — leaves no committed
    /// record, no staged record and no new blob; a batch whose second record the promotion gate would refuse is refused before the first
    /// write (exit 2, `PROMOTION_INVALID`, no input field), so nothing at all is written.
    #[test]
    fn evidence_add_115_a_batch_that_fails_partway_leaves_nothing_behind() {
        let tmp = repo_with_plan_corpus();
        let repo = tmp.path();
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        std::fs::write(repo.join("junit.xml"), "<testsuite/>").unwrap();
        let files: Vec<crate::evidence_attach::BoundFile> =
            crate::evidence_attach::bind_artifacts(repo, &[repo.join("junit.xml")], 1024)
                .unwrap()
                .into_iter()
                .map(|(_, file)| file)
                .collect();
        let store = canon_gate::artifact_store::store_dir(repo);
        let blobs = || std::fs::read_dir(&store).map_or(0, std::iter::Iterator::count);
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let bodies = || {
            vec![
                batch_body("cart.add.01", implementer()),
                batch_body("cart.add.02", implementer()),
            ]
        };

        // The staging write fails: the disk is full.
        let mut failing = |_: &GitTier, _: &[&dyn StoredRecord]| {
            Err(canon_store::tier::StoreError::Io(std::io::Error::other(
                "disk full",
            )))
        };
        let Err((error, _)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut failing,
        ) else {
            panic!("the write fails")
        };
        assert_eq!(
            (error.code(), error.exit()),
            ("WRITE_FAILED", 1),
            "{}",
            error.message()
        );
        assert_eq!(
            (staged_count(repo), committed(repo).len(), blobs()),
            (0, 0, 0),
            "nothing staged, committed or stored"
        );

        // The gate judges every record before the first write; the report-derived second record has no role.
        let refused = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", Actor::new_unattributed("legacy-writer")),
        ];
        let Err((error, _)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            refused,
            true,
            &mut |tier, records| tier.write_batch(records),
        ) else {
            panic!("the second record is refused")
        };
        assert_eq!(
            (error.code(), error.exit()),
            ("PROMOTION_INVALID", 2),
            "{}",
            error.message()
        );
        assert_eq!(error.field_pointer(), None);
        assert_eq!(
            (staged_count(repo), committed(repo).len(), blobs()),
            (0, 0, 0),
            "nothing was written, not even the first record"
        );

        // A read-only destination is refused before anything is written.
        let staging_kind = evidence_staging_dir(&ledger_root).join("kind=evidence");
        let original = std::fs::metadata(&staging_kind).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        std::fs::set_permissions(&staging_kind, readonly).unwrap();
        let outcome = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut |tier, records| tier.write_batch(records),
        );
        std::fs::set_permissions(&staging_kind, original).unwrap();
        assert!(
            matches!(&outcome, Err((e, _)) if e.code() == "WRITE_DENIED" && e.exit() == 2),
            "{:?}",
            outcome.as_ref().err()
        );
        assert_eq!(blobs(), 0);

        let landed = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies(),
            true,
            &mut |tier, records| tier.write_batch(records),
        )
        .unwrap();
        assert_eq!(
            (
                landed.stored,
                landed.locations.len(),
                committed(repo).len(),
                blobs()
            ),
            (1, 2, 2, 1),
            "the same batch lands whole"
        );
        assert!(landed.locations.iter().all(|l| l.promoted.is_some()
            && l.promoted == landed.locations[0].promoted
            && l.staged == landed.locations[0].staged));
    }

    fn batch_fixture() -> (
        tempfile::TempDir,
        std::path::PathBuf,
        Vec<crate::evidence_attach::BoundFile>,
    ) {
        let tmp = repo_with_plan_corpus();
        let repo = tmp.path();
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        std::fs::write(repo.join("junit.xml"), "<testsuite/>").unwrap();
        let files = crate::evidence_attach::bind_artifacts(repo, &[repo.join("junit.xml")], 1024)
            .unwrap()
            .into_iter()
            .map(|(_, file)| file)
            .collect();
        (tmp, ledger_root, files)
    }

    /// atip.codeexit.05: a real batch run (`land_batch` over the real tiers) whose second record the gate refuses is refused before the first
    /// write: exit 2, `PROMOTION_INVALID`, no input field, and not one staged file, committed record or blob.
    #[test]
    fn atip_codeexit_05_a_batch_whose_second_record_the_gate_refuses_writes_nothing() {
        let (tmp, ledger_root, files) = batch_fixture();
        let repo = tmp.path();
        let before = (staged_count(repo), committed(repo).len());
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let mut writes = 0;
        let bodies = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", Actor::new_unattributed("legacy-writer")),
        ];
        let Err((error, stopped)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies,
            true,
            &mut |tier, records| {
                writes += 1;
                tier.write_batch(records)
            },
        ) else {
            panic!("the second record is refused")
        };
        assert_eq!(
            (error.code(), error.exit(), error.field_pointer()),
            ("PROMOTION_INVALID", 2, None),
            "{}",
            error.message()
        );
        assert!(
            error.message().contains("report record 2") && error.message().contains("cart.add.02"),
            "{}",
            error.message()
        );
        assert!(
            stopped.is_none(),
            "a refusal before the first write has no place it stopped at"
        );
        assert_eq!(writes, 0, "the write closure was never called");
        assert_eq!((staged_count(repo), committed(repo).len()), before);
        assert!(
            !canon_gate::artifact_store::store_dir(repo).exists()
                || std::fs::read_dir(canon_gate::artifact_store::store_dir(repo))
                    .unwrap()
                    .next()
                    .is_none(),
            "no blob was stored"
        );
    }

    /// A report-derived record the gate passed but refuses while promoting yields `EVIDENCE_INCOMPLETE`, not an input batch error.
    #[test]
    fn atip_codeexit_05_a_refusal_found_while_promoting_is_evidence_incomplete_without_an_input_pointer(
    ) {
        let (tmp, ledger_root, files) = batch_fixture();
        let repo = tmp.path();
        let implementer = || Actor::new("impl", RoleId::parse("implementer").unwrap());
        let bodies = vec![
            batch_body("cart.add.01", implementer()),
            batch_body("cart.add.02", implementer()),
            batch_body("cart.add.03", implementer()),
        ];
        let staging = evidence_staging_dir(&ledger_root);
        // The staged file is damaged after it was written, which the gate's earlier judgement of the bodies could not see.
        let Err((error, stopped)) = land_batch(
            repo,
            &GitTier::new(&ledger_root),
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            bodies,
            true,
            &mut |tier, records| {
                let receipts = tier.write_batch(records)?;
                let file = staging.join(&receipts[0].location);
                let text = std::fs::read_to_string(&file).unwrap();
                std::fs::write(&file, text.replacen("cart.add.02", "cart.add.04", 1)).unwrap();
                Ok(receipts)
            },
        ) else {
            panic!("the file is refused when promoted")
        };
        assert_eq!(
            (error.code(), error.exit(), error.field_pointer()),
            ("EVIDENCE_INCOMPLETE", 1, None),
            "{}",
            error.message()
        );
        assert_eq!(error.reason_name(), Some("PROMOTION_INVALID"));
        assert!(stopped.is_some(), "the batch wrote before it stopped");
        assert_eq!(
            (committed(repo).len(), staged_files(repo)),
            (0, 1),
            "nothing is promoted, and the one staged file stays"
        );
        let answer = crate::json_out::failure_value(
            "canon evidence add-all",
            &error,
            Some(&Stopped::report(&error, 3)),
        );
        assert_eq!(answer["meta"]["output"], "EvidencePromotionPartialReport");
        assert_eq!(answer["meta"]["schemaVersion"], "1.2");
        let items = &answer["data"]["items"];
        assert_eq!(items[0]["error"], answer["error"]);
        let of = |i: usize| (items[i]["index"].clone(), items[i]["status"].clone());
        assert_eq!(
            [of(0), of(1), of(2)],
            [
                (0.into(), "failed".into()),
                (1.into(), "skipped".into()),
                (2.into(), "skipped".into())
            ]
        );
    }
}
