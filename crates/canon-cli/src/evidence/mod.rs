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
//! of them: an attestation older than `evidence-stale` allows, one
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
//! records a [`BriefOverride`](canon_model::BriefOverride) (reason, waived refusals, actor) on the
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

mod add_all;
mod approval_payload;
mod args;
mod argument_checks;
mod briefs;
mod own_looks;
mod record;
mod report;
mod stale_reviews;
mod store;
mod unnamed_scenarios;

use crate::advisory::Tolerance;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::{evidence_staging_dir, typed_evidence_contract_for_task};
use add_all::run_add_all;
pub(crate) use add_all::EvidencePromotionPartialReport;
use approval_payload::{approval_binding, ApprovalRefusal};
pub use approval_payload::{
    run_approval_payload, ApprovalPayloadArgs, EvidenceApprovalPayloadReport,
};
pub use args::{
    accept_surface_ref, audit_verdict, parse_surface_ref, parse_verdict, verdict_parser,
    EvidenceArgError, EvidenceArgs, EvidenceCheckInput, AUDIT_KIND,
};
use args::{audit_of, normalized_strings, resolve_evidence_check, warn_unmatched_surface_refs};
use argument_checks::check_all_scenarios_flags;
pub(crate) use argument_checks::{check_add, check_add_all, check_audit};
use briefs::{brief_override_of, brief_refusals, overrides_of, report_brief_refusals};
use canon_gate::{
    find_signer_by_principal, load_allowed_signers, scan_note_text, verify_and_wrap_signature,
    ApprovalError, GateContext, GateCtx, Violation,
};
use canon_ingest::task_rows::first_row_line_break;
use canon_model::approval::RISK_APPROVAL_PAYLOAD_TYPE;
use canon_model::{
    Actor, ChangeId, Envelope, EvidenceApproval, EvidenceRecord, EvidenceVerdict,
    PreservationEvent, PreservationEventType, PreservationObject, PreservationOutcome, ProjectId,
    RawRecord, RecordKind, ScenarioId, SpecDigest, TaskId,
};
use canon_policy::SchemaRegistry;
use canon_store::evidence_files::file_of;
use canon_store::git_tier::GitTier;
use canon_store::tier::{RawWrite, Tier, TierQuery};
use chrono::Utc;
use own_looks::{own_look_line, own_look_refusal, own_looks};
use record::{committed, record_body, repeat_of_latest, with_proof_of};
pub use report::{
    BriefSkipped, EvidenceAddReport, EvidenceRecordEntry, HeldBrief, LookSkipped, SkippedCase,
    StaleReview, UnnamedScenario,
};
use stale_reviews::{print_stale_reviews, stale_review_notices};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
pub use store::{run_store, ArtifactsStoreReport};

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
    let resolved_check = match resolve_evidence_check(&repo, &args.commit, &args.check) {
        Ok(check) => check,
        Err(error) => return error.emit(&args.full(), args.json),
    };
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
    if let Some(check) = resolved_check {
        record = record.with_check(check);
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
    use super::*;
    use canon_model::RoleId;
    use tempfile::TempDir;

    /// The smallest repo `canon evidence add` → `canon gate promote` →
    /// `canon tasks done` can actually run against: canon's own
    /// `.canon/changes` carrying one change with an open row `1.1`.
    /// `brief.md` is the admission bar of that source — a
    /// change dir without one yields no `Task` candidate at all, so no
    /// id under it would be bindable.
    pub(crate) fn repo_with_plan_corpus() -> TempDir {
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
            check: EvidenceCheckInput::default(),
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

    pub(crate) fn staged_count(repo: &Path) -> usize {
        let root = evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root);
        GitTier::new(root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .map_or(0, |read| read.records.len())
    }

    pub(crate) fn committed(repo: &Path) -> Vec<RawRecord> {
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
}
