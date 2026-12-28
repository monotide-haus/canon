//! Staging and promotion: the staging root, `canon gate promote`, and the promote a write command makes of its own record.

use std::path::{Path, PathBuf};

use canon_gate::{promote as gate_promote, promote_staged, PromoteReport, Promoted, STAGED_KINDS};
use canon_model::RecordKind;
use canon_store::git_tier::GitTier;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::checked_ctx;

/// The staging [`GitTier`] root `canon evidence add` writes to and
/// [`run_promote`] drains: `<ledger_root>/_staging`, a SIBLING of the
/// committed `kind=<k>/` tree — a committed read walks
/// `<ledger_root>/kind=evidence/`, so a staged record is
/// invisible to `canon tasks done`/`canon gate check` until promotion
/// (the same sibling-directory arrangement `canon_gate::
/// divergence_staging_dir`'s `_staging_divergence` already uses).
///
/// One function since s42 (`close-the-open-loops`) gave the directory
/// its first writer: the author and the promoter disagreeing by one
/// path literal would strand every staged record silently, with both
/// commands reporting success.
pub(crate) fn evidence_staging_dir(ledger_root: &Path) -> PathBuf {
    ledger_root.join("_staging")
}

/// One staged record `canon gate promote` committed or recovered.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromotedEntry {
    pub kind: &'static str,
    pub label: String,
    /// The ledger path it landed at.
    pub target: String,
}

/// One staged record `canon gate promote` refused.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefusedEntry {
    pub class: &'static str,
    pub subject: String,
    pub message: String,
}

/// `canon gate promote`: what left staging. A refusal (`PROMOTION_INVALID`, exit 2) carries no `data`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GatePromoteReport {
    pub dry_run: bool,
    pub promoted: Vec<PromotedEntry>,
    pub recovered: Vec<PromotedEntry>,
    pub refused: Vec<RefusedEntry>,
}

impl crate::reports::Report for GatePromoteReport {}

/// Whether `dir` holds a file at any depth (an absent directory holds none).
fn holds_a_file(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            if entry.path().is_dir() {
                holds_a_file(&entry.path())
            } else {
                true
            }
        })
    })
}

/// `canon gate promote [--repo] [--dry-run]` (task 2.2/2.3's CLI wiring;
/// s43 extends it to every kind in `canon_gate::STAGED_KINDS`):
/// `_staging/` → committed, with a monotonic per-(role, surface)
/// `run_seq` for the one kind that needs one.
///
/// Safe to retry after an interrupted run: `canon_gate::promote` is
/// idempotent per staged candidate (its own recovery section), so a
/// re-run drains a candidate whose record already landed instead of
/// committing it twice, and still exits `0`.
pub fn run_promote(repo: &Path, kind: Option<RecordKind>, dry_run: bool, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    if !dry_run {
        match crate::op_journal::reconcile_ops(&repo) {
            Ok(summary) => {
                for warning in summary.warnings {
                    crate::human_err!("canon gate promote: warning: {warning}");
                }
            }
            Err(err) => {
                return err.into_cli_error().emit("canon gate promote", json);
            }
        }
    }
    let ctx = match checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(e) => {
            return e.emit("canon gate promote", json);
        }
    };
    let staging_dir = evidence_staging_dir(&ctx.ledger_root);
    if !dry_run && holds_a_file(&staging_dir) {
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[staging_dir.as_path(), ctx.ledger_root.as_path()],
            "canon gate promote",
            json,
        ) {
            return code;
        }
    }
    let staging = GitTier::new(evidence_staging_dir(&ctx.ledger_root));
    let committed = GitTier::new(ctx.ledger_root);
    let drain = |dry_run: bool| match kind {
        Some(kind) => canon_gate::promote_only(kind, &staging, &committed, dry_run),
        None => gate_promote(&staging, &committed, dry_run),
    };
    // The gate judges every staged record before the first is promoted: one refused makes the whole run a refusal that wrote nothing
    // (spec 8.3, 11.2), and the records stay staged.
    if !dry_run {
        if let Ok(preview) = drain(true) {
            if !preview.refused.is_empty() {
                crate::say_raw!(json, "{}", format_candidate_lines(&preview, true));
                return refused_promotion(&preview.refused).emit("canon gate promote", json);
            }
        }
    }
    let promoted = drain(dry_run);
    match promoted {
        Ok(report) => {
            crate::say_raw!(json, "{}", format_promote_report(&report, dry_run));
            let data = promote_report(&report, dry_run);
            if report.is_clean() && report.promoted.is_empty() && report.recovered.is_empty() {
                crate::json_out::mark_unchanged();
            }
            if report.is_clean() {
                if dry_run {
                    if json {
                        crate::json_out::data("gate promote", &data);
                    }
                } else {
                    crate::next::finish(&repo, "gate promote", &crate::next::Scope::Repo, false, json, &data);
                }
                0
            } else {
                refused_promotion(&report.refused).emit("canon gate promote", json)
            }
        }
        Err(e) => {
            crate::cli_error::refused("PROMOTION_FAILED", e.to_string()).hint(atip::Hint::text("the records stay staged; fix the cause the message names, then run `canon gate promote`")).emit("canon gate promote", json)
        }
    }
}

/// The refusal of a promotion the gate refused: exit 2, the first record's code, and an entry of `error.details` for each record when
/// there are several (`atip.codeexit.03`). No `data`: the refusals are the answer.
pub(crate) fn refused_promotion(refused: &[canon_gate::promote::Refused]) -> CliError {
    let mut causes: Vec<crate::gate_refusal::Cause> = refused
        .iter()
        .map(|r| {
            let msg = format!("{}: {}", r.violation.subject, r.violation.detail);
            let corrupt_reason = crate::cli_error::record_corrupt_reason(&r.violation.detail);
            if r.violation.class == canon_gate::FailureClass::RecordMalformed
                || corrupt_reason.is_some()
            {
                crate::gate_refusal::Cause {
                    code: "RECORD_CORRUPT",
                    reason: corrupt_reason,
                    message: msg,
                }
            } else {
                crate::gate_refusal::Cause::new(crate::gate_refusal::PROMOTION_CODE, msg)
            }
        })
        .collect();
    if causes.is_empty() {
        causes.push(crate::gate_refusal::Cause::new(
            "PROMOTION_INVALID",
            "promotion landed nothing".to_string(),
        ));
    }
    crate::gate_refusal::refusal(causes, "the records stay staged: fix each one the error names (or re-add it), then run `canon gate promote` again")
}

/// The `--json` data for one [`PromoteReport`].
pub(crate) fn promote_report(report: &PromoteReport, dry_run: bool) -> GatePromoteReport {
    let landed = |list: &[Promoted]| -> Vec<PromotedEntry> {
        list.iter()
            .map(|p| PromotedEntry {
                kind: p.kind.as_str(),
                label: p.label(),
                target: p.target.display().to_string(),
            })
            .collect()
    };
    GatePromoteReport {
        dry_run,
        promoted: landed(&report.promoted),
        recovered: landed(&report.recovered),
        refused: report
            .refused
            .iter()
            .map(|r| RefusedEntry {
                class: r.violation.class.as_str(),
                subject: r.violation.subject.clone(),
                message: r.violation.detail.clone(),
            })
            .collect(),
    }
}

/// Where a staged write ended up once its command decided whether to
/// promote ([`crate::write_mode::should_promote`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StagedOutcome {
    /// Not asked to promote: the record waits in staging.
    Staged,
    /// Promoted in this run: the record left staging for the ledger, at
    /// `target` (relative to the ledger root, like the staged location).
    Promoted { target: String },
    /// Promotion ran and refused this record (or failed): it is still
    /// staged, and the printed report says why.
    Refused,
}

impl StagedOutcome {
    /// The success-line suffix ([`crate::write_mode`]).
    pub(crate) fn suffix(&self) -> &'static str {
        match self {
            Self::Promoted { .. } => crate::write_mode::PROMOTED,
            Self::Staged | Self::Refused => crate::write_mode::STAGED_FOR_GATE_PROMOTE,
        }
    }

    /// What the success line says landed where: the committed record
    /// once promoted, otherwise the staged one at `staged`. One path
    /// either way, so the line never names a staged file that promotion
    /// already moved (dogfood eval 3 H2).
    pub(crate) fn landed(&self, staged: &str) -> String {
        match self {
            Self::Promoted { target } => crate::served::wrote(target),
            Self::Staged | Self::Refused if crate::served::served() => {
                "staged the record".to_string()
            }
            Self::Staged | Self::Refused => format!("staged {staged}"),
        }
    }

    /// The `--json` record of where the write landed: `staged` is the staged
    /// location, `committed` the ledger path once promoted (`null` otherwise).
    pub(crate) fn landing(&self, staged: &str) -> crate::retry::Landing {
        let committed = match self {
            Self::Promoted { target } => Some(target.clone()),
            Self::Staged | Self::Refused => None,
        };
        crate::retry::Landing {
            staged: Some(staged.to_string()),
            committed,
        }
    }

    /// The exit code: a refused promotion is refused-by-policy.
    pub(crate) fn exit_code(&self) -> u8 {
        match self {
            Self::Refused => 1,
            Self::Staged | Self::Promoted { .. } => 0,
        }
    }
}

/// A staged write's own promotion (`--promote` / `write: { promote:
/// auto }`): `canon_gate::promote_staged` over exactly the record this
/// command staged at `location` (tier-relative under
/// [`evidence_staging_dir`]) — the same validation and assignment
/// `canon gate promote` applies, but never another author's staged
/// record. Reads the outcome off the report, which carries only that
/// record: committed (or recovered) means promoted, and the caller's
/// one success line names the committed path; refused means it is
/// still staged, and the refusal lines are printed here. A refusal after the staging is `incomplete` (the `<SUBJECT>_INCOMPLETE`
/// code of the record's subject) with the gate's code as its reason.
pub(crate) fn promote_after_stage(
    command: &str,
    incomplete: &'static str,
    ledger_root: &Path,
    location: &str,
    promote: bool,
    json: bool,
) -> StagedOutcome {
    promote_after_stage_into(
        GitTier::new(ledger_root),
        command,
        incomplete,
        ledger_root,
        location,
        promote,
        json,
    )
}

/// [`promote_after_stage`] into `committed`, the tier over `ledger_root`.
pub(crate) fn promote_after_stage_into(
    committed: GitTier,
    command: &str,
    incomplete: &'static str,
    ledger_root: &Path,
    location: &str,
    promote: bool,
    json: bool,
) -> StagedOutcome {
    if !promote {
        return StagedOutcome::Staged;
    }
    // `promote-staged-corrupt` (a debug build's test seam, `incomplete::injected_stop`): another process damages the staged file between the staging and
    // the promotion, so the gate refuses the record it was just given and the record stays staged.
    if let Some(stop) = crate::incomplete::injected_stop("promote-staged-corrupt") {
        let _ = std::fs::write(
            evidence_staging_dir(ledger_root).join(location),
            format!("{{ {stop}"),
        );
    }
    match try_promote_into(&committed, ledger_root, location) {
        Ok(target) => StagedOutcome::Promoted { target },
        Err(refusal) => {
            crate::say_raw!(json, "{}", refusal.lines);
            // The record was staged before the gate refused it, so it stays staged: the command stopped after an effect (spec 8.3.2),
            // and the refusal is the reason. A promotion that failed for another cause (`PROMOTION_FAILED`) keeps its own code.
            let error = if refusal.data.is_some() {
                crate::incomplete::read_first(
                    "canon gate promote --dry-run --json",
                    "read what is staged and why the gate refuses it before running anything again",
                );
                // The causes the gate named stay: each is an entry of `details` with its own code, the first being the error itself.
                let details = refusal.error.detail_errors().to_vec();
                let stopped = crate::cli_error::failed(incomplete, format!("the record is staged, but promotion refused it, so it stays staged: {}", refusal.error.message()))
                    .reason(refusal.error.code()).hint(atip::Hint::text("fix the record the message names and run `canon gate promote` (the refused record is still staged); do not add it again"));
                if details.len() > 1 {
                    stopped.details(details)
                } else {
                    stopped
                }
            } else {
                refusal.error
            };
            error.emit(command, json);
            StagedOutcome::Refused
        }
    }
}

/// Why [`try_promote`] did not land a record: the per-candidate lines the
/// promotion printed (empty when promotion itself failed), the error, and the
/// refusal detail for `--json`.
pub(crate) struct PromoteRefusal {
    pub(crate) lines: String,
    pub(crate) error: CliError,
    pub(crate) data: Option<GatePromoteReport>,
}

/// [`promote_after_stage`]'s promotion, without its reporting: the committed
/// path (relative to the ledger root), or why not.
pub(crate) fn try_promote(
    ledger_root: &Path,
    location: &str,
) -> Result<String, Box<PromoteRefusal>> {
    try_promote_into(&GitTier::new(ledger_root), ledger_root, location)
}

pub(crate) fn try_promote_into(
    committed: &GitTier,
    ledger_root: &Path,
    location: &str,
) -> Result<String, Box<PromoteRefusal>> {
    let promoted = promote_staged(
        &GitTier::new(evidence_staging_dir(ledger_root)),
        committed,
        Path::new(location),
    );
    match promoted {
        // The report carries exactly the records of this one file: committed or
        // recovered in one ledger file, or refused.
        Ok(report) => match report.promoted.iter().chain(&report.recovered).next().filter(|_| report.is_clean()) {
            Some(landed) => Ok(landed.target.display().to_string()),
            None => Err(Box::new(PromoteRefusal {
                lines: format_candidate_lines(&report, false),
                error: refused_promotion(&report.refused),
                data: Some(promote_report(&report, false)),
            })),
        },
        Err(e) => Err(Box::new(PromoteRefusal { lines: String::new(), error: crate::cli_error::failed("PROMOTION_FAILED", format!("staged, but promoting it failed: {e}")).hint(atip::Hint::text("the records stay staged; fix the cause the message names, then run `canon gate promote`")), data: None })),
    }
}

/// One [`PromoteReport`] as an operator reads it: a line per candidate,
/// then a PER-KIND tally.
///
/// The tally is not decoration. `canon gate promote` drains several
/// kinds in one call, and a batch that silently drained none of the
/// kind you cared about is the failure mode this command has: a bare
/// "promoted 7" cannot be checked against a ledger, where "promoted
/// evidence=1, finding=6" can. Every registered kind appears
/// with its count INCLUDING zero, so the output also answers "which
/// kinds can be promoted at all" — the question an author whose
/// records went nowhere is actually asking.
fn format_promote_report(report: &PromoteReport, dry_run: bool) -> String {
    let verb = if dry_run { "would promote" } else { "promoted" };
    let drain_verb = if dry_run { "would drain" } else { "drained" };
    let mut out = format_candidate_lines(report, dry_run);

    if report.promoted.is_empty() && report.recovered.is_empty() && report.refused.is_empty() {
        // Named explicitly rather than left as silence: an author whose
        // `add` command printed "run `canon gate promote`" and then saw
        // a clean exit with no output has no way to tell success from a
        // record that went nowhere.
        out.push_str(&format!("canon gate promote: nothing staged — no records under `_staging/` for any promotable kind ({})\n", promotable_kinds()));
        return out;
    }

    out.push_str(&format!(
        "canon gate promote: {verb} {}",
        kind_tally(&report.promoted)
    ));
    if !report.recovered.is_empty() {
        out.push_str(&format!("; {drain_verb} {}", kind_tally(&report.recovered)));
    }
    if !report.refused.is_empty() {
        out.push_str(&format!("; refused {}", report.refused.len()));
    }
    out.push('\n');
    out
}

/// One line per candidate in `report`: what was promoted, drained, or
/// refused. [`format_promote_report`]'s body, and what a refused
/// promote on write prints for its one record.
fn format_candidate_lines(report: &PromoteReport, dry_run: bool) -> String {
    let verb = if dry_run { "would promote" } else { "promoted" };
    let drain_verb = if dry_run { "would drain" } else { "drained" };
    let mut out = String::new();
    for p in &report.promoted {
        out.push_str(&format!("{verb} {} -> {}\n", p.label(), p.target.display()));
    }
    // Reported distinctly from `promoted`, never folded into it: the
    // record already existed, this call only finished the interrupted
    // run's staging cleanup, and an operator comparing promote output
    // against the ledger has to be able to tell which happened.
    for p in &report.recovered {
        out.push_str(&format!("{drain_verb} {} -> {} (already committed by an interrupted promote; not re-committed)\n", p.label(), p.target.display()));
    }
    for r in &report.refused {
        out.push_str(&format!("refused: {}\n", r.violation.line()));
    }
    out
}

/// `kind=N` for every kind in `canon_gate::STAGED_KINDS`, in that
/// order — zeros included (see [`format_promote_report`]), and driven
/// off the registry so a newly promotable kind appears here without a
/// second list to remember to update.
fn kind_tally(landed: &[Promoted]) -> String {
    STAGED_KINDS
        .iter()
        .map(|staged| {
            format!(
                "{}={}",
                staged.kind.as_str(),
                landed.iter().filter(|p| p.kind == staged.kind).count()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn promotable_kinds() -> String {
    STAGED_KINDS
        .iter()
        .map(|staged| staged.kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use canon_model::{
        Actor, Envelope, EvidenceRecord, EvidenceVerdict, RawRecord, RoleId, TaskId,
    };
    use canon_store::tier::{RawWrite, Tier, TierQuery};
    use chrono::Utc;

    use super::*;

    /// Stage one task-keyed evidence record by `actor`; returns its
    /// staging-relative location.
    fn stage(ledger_root: &Path, actor: Actor) -> String {
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, Utc::now(), actor),
            Some(TaskId::parse("demo-change#1.1").unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let body = serde_json::to_value(&record).unwrap();
        GitTier::new(evidence_staging_dir(ledger_root))
            .write(&RawWrite(RawRecord(body)))
            .unwrap()
            .location
    }

    #[test]
    fn promote_after_stage_reads_the_records_own_outcome_off_staging() {
        let dir = tempfile::tempdir().unwrap();
        let ledger_root = dir.path().join(".canon/ledger");

        // Another author's well-formed record, staged and not promoted:
        // no promote on write may commit it.
        let bystander = stage(
            &ledger_root,
            Actor::new("other", RoleId::parse("reviewer").unwrap()),
        );

        let kept = stage(
            &ledger_root,
            Actor::new("impl", RoleId::parse("implementer").unwrap()),
        );
        assert_eq!(
            promote_after_stage(
                "t",
                "EVIDENCE_INCOMPLETE",
                &ledger_root,
                &kept,
                false,
                false
            ),
            StagedOutcome::Staged
        );
        assert!(
            evidence_staging_dir(&ledger_root).join(&kept).exists(),
            "not asked to promote: nothing moves"
        );

        let promoted =
            promote_after_stage("t", "EVIDENCE_INCOMPLETE", &ledger_root, &kept, true, false);
        let StagedOutcome::Promoted { target } = &promoted else {
            panic!("promoted: {promoted:?}")
        };
        assert!(
            ledger_root.join(target).is_file(),
            "the outcome names the committed record: {target}"
        );
        assert_ne!(
            target, &kept,
            "promotion assigns the committed record its own name"
        );
        assert_eq!(
            promoted.landed(&kept),
            format!("wrote {target}"),
            "the success line names one path, the committed one"
        );
        assert_eq!(
            StagedOutcome::Staged.landed(&kept),
            format!("staged {kept}")
        );
        assert!(!evidence_staging_dir(&ledger_root).join(&kept).exists());
        assert!(
            evidence_staging_dir(&ledger_root).join(&bystander).exists(),
            "promoting this record leaves another author's staged"
        );

        // The command's OWN record has no `actor.role`: promotion cannot
        // assign a run_seq and refuses it — while the well-formed
        // bystander beside it stays untouched rather than being promoted
        // in its place.
        let refused = stage(&ledger_root, Actor::new_unattributed("legacy-writer"));
        let outcome = promote_after_stage(
            "t",
            "EVIDENCE_INCOMPLETE",
            &ledger_root,
            &refused,
            true,
            false,
        );
        assert_eq!(
            (outcome.exit_code(), outcome.suffix()),
            (1, crate::write_mode::STAGED_FOR_GATE_PROMOTE)
        );
        assert_eq!(outcome, StagedOutcome::Refused);
        assert!(
            evidence_staging_dir(&ledger_root).join(&refused).exists(),
            "a refused record stays staged"
        );
        assert!(
            evidence_staging_dir(&ledger_root).join(&bystander).exists(),
            "a refusal promotes nothing else either"
        );
        let committed = GitTier::new(&ledger_root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert_eq!(
            committed.records.len(),
            1,
            "only the command's own promoted record is committed"
        );
    }
}
