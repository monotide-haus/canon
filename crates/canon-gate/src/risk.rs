//! Effect-aware risk-tier approval verification.
//!
//! This check is deliberately separate from `risk_routing`: routing derives
//! ordinary role cells, while these declarative rules select a highest-ranked
//! tier from the CURRENT faithful evidence generation's surface references
//! and require verified, accountable human approvals. `evidence_sha` is the
//! existing binding axis; if it is absent, or a required tier cannot be
//! evaluated against a current surface/effect binding, the check fails closed.
//! It uses the existing `uncovered-cell` failure class so the gate's closed
//! failure vocabulary remains unchanged.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::{EvidenceApproval, EvidenceRecord, EvidenceVerdict};
use canon_store::git::{GitCall, GitError};
use canon_store::partition::content_digest;

use crate::approval::{
    load_allowed_signers, verify_risk_approval_envelope, verify_strategy_promotion_envelope,
    verify_strategy_rollback_envelope, AllowedSigner, ApprovalError, RiskApprovalBinding,
};
use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};
use crate::policy::{allowed_signers_path, PolicyDiagnostic, RiskTierRule};

/// Verifies minimum distinct human approvals for the highest matching risk
/// tier in each existing evidence subject group.
#[derive(Debug)]
pub struct RiskApprovalCheck;

impl GateCheck for RiskApprovalCheck {
    fn name(&self) -> &'static str {
        "risk-approval"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        if let Some(detail) =
            ctx.policy
                .diagnostics
                .iter()
                .find_map(|diagnostic| match diagnostic {
                    PolicyDiagnostic::InvalidSection {
                        section: "risk_tiers",
                        detail,
                    } => Some(detail.as_str()),
                    PolicyDiagnostic::Malformed { detail, .. } => Some(detail.as_str()),
                    _ => None,
                })
        {
            return vec![Violation::new(
                FailureClass::UncoveredCell,
                "risk_tiers",
                format!("risk policy-invalid: {detail}"),
            )];
        }
        if ctx.policy.risk_tiers.is_empty() {
            return Vec::new();
        }
        let allowed_signers = match allowed_signers_path(&ctx.ctx.repo) {
            Ok(path) => path,
            Err(detail) => {
                return vec![Violation::new(
                    FailureClass::UncoveredCell,
                    "risk_tiers",
                    format!("approval verifier policy-invalid: {detail}"),
                )];
            }
        };

        let stale_subjects: BTreeSet<String> = ctx
            .commit_staleness()
            .iter()
            .filter(|violation| violation.class == FailureClass::StaleEvidence)
            .map(|violation| violation.subject.clone())
            .collect();
        let mut groups: BTreeMap<(CellSubject, Option<String>), Vec<&EvidenceRecord>> =
            BTreeMap::new();
        for record in &ctx.evidence {
            for subject in CellSubject::all_of(record) {
                groups
                    .entry((subject, record.project_id.as_ref().map(ToString::to_string)))
                    .or_default()
                    .push(record);
            }
        }
        let mut changed_paths: BTreeMap<String, Option<Vec<String>>> = BTreeMap::new();
        // A commit git could not be asked about in time (or answered past the output limit) closes the analysis as
        // unknown, and the commits after it are not asked: one stuck git costs one deadline, not one per commit.
        let mut git_stopped = false;

        groups
            .into_iter()
            .filter_map(|((subject, _project), records)| {
                let current = latest_record(&records)?;
                let current_records: Vec<&EvidenceRecord> = match current.evidence_sha.as_ref() {
                    Some(current_sha) => records
                        .iter()
                        .copied()
                        .filter(|record| !stale_subjects.contains(subject.as_str())
                            && record.evidence_sha.as_ref() == Some(current_sha)
                            && record.project_id == current.project_id
                            && record.run_id == current.run_id
                            && record.verification_verdict() == Some(EvidenceVerdict::Faithful))
                        .collect(),
                    None => Vec::new(),
                };
                let analysis = match current.evidence_sha.as_ref() {
                    None => None,
                    // Groups of one generation share a commit: two git
                    // processes per commit, not per group.
                    Some(sha) => changed_paths
                        .entry(sha.to_string())
                        .or_insert_with(|| {
                            if git_stopped {
                                return None;
                            }
                            match artifact_changed_paths(&ctx.ctx.repo, sha) {
                                Ok(paths) => Some(paths),
                                Err(error) => {
                                    git_stopped = error.is_stopped();
                                    None
                                }
                            }
                        })
                        .clone(),
                };
                let analysis_known = analysis.is_some();
                let mut derived_surfaces = analysis.unwrap_or_default();
                // Effects are supplemental; self-declared paths cannot hide
                // security-sensitive changes present in the verified commit.
                derived_surfaces.extend(current.surface_ref.iter().filter(|surface| surface.starts_with("effect:")).cloned());
                derived_surfaces.sort_unstable();
                derived_surfaces.dedup();
                let surfaces: BTreeSet<&str> = derived_surfaces.iter().map(String::as_str).collect();
                // Known, unaffected surfaces are clean. Only an unknown binding
                // (empty surfaces) falls back to the highest required tier.
                let selected = ctx.policy.risk_tiers.iter()
                    .filter(|(_, rule)| surfaces.iter().any(|surface| surface_matches(surface, rule)))
                    .max_by(|(name_a, rule_a), (name_b, rule_b)| rule_a.rank.cmp(&rule_b.rank).then_with(|| name_b.cmp(name_a)));
                let (tier_name, rule) = match selected {
                    Some(selected) => selected,
                    None if !analysis_known => ctx.policy.risk_tiers.iter()
                        .filter(|(_, rule)| rule.min_human_approvals > 0)
                        .max_by(|(name_a, rule_a), (name_b, rule_b)| rule_a.rank.cmp(&rule_b.rank).then_with(|| name_b.cmp(name_a)))?,
                    None => return None,
                };
                if rule.min_human_approvals == 0 {
                    return None;
                }
                if !analysis_known {
                    return Some(Violation::new(FailureClass::UncoveredCell, subject.as_str(), format!("risk tier `{tier_name}` requires a resolvable artifact Git SHA; unknown analysis cannot establish safety")));
                }
                if current.verification_verdict() != Some(EvidenceVerdict::Faithful) {
                    return Some(Violation::new(FailureClass::UncoveredCell, subject.as_str(), format!("risk tier `{tier_name}` has no current faithful verdict; old approvals cannot override divergence")));
                }
                let Some(current_sha) = current.evidence_sha.as_ref() else {
                    return Some(Violation::new(FailureClass::UncoveredCell, subject.as_str(), format!("risk tier `{tier_name}` requires a resolvable artifact Git SHA")));
                };
                let Some(allowed_signers) = allowed_signers.as_deref() else {
                    return Some(Violation::new(FailureClass::UncoveredCell, subject.as_str(), format!("risk tier `{tier_name}` requires authenticated human approvals, but no allowed_signers verifier is configured")));
                };
                let authenticated: BTreeSet<&str> = current_records
                    .iter()
                    .filter_map(|record| record.approval.as_ref().and_then(|approval| {
                        approval_is_authenticated(approval, &subject, current, current_sha, &derived_surfaces, allowed_signers)
                            .then_some(approval.approver.as_str())
                    }))
                    .collect();

                let observed = authenticated.len();
                (observed < rule.min_human_approvals as usize).then(|| Violation::new(
                    FailureClass::UncoveredCell,
                    subject.as_str(),
                    format!("risk tier `{tier_name}` requires at least {} distinct authenticated human approval(s), observed {observed}", rule.min_human_approvals),
                ))
            })
            .collect()
    }
}

/// Why the paths a commit changed could not be derived.
#[derive(Debug, thiserror::Error)]
pub enum ArtifactPathsError {
    /// Git did not start, ran past its deadline or wrote past its output limit while the SHA was resolved.
    #[error("resolve artifact SHA: {0}")]
    Resolve(#[source] GitError),
    #[error("artifact SHA is not a commit: {0}")]
    NotACommit(String),
    /// Git did not start, ran past its deadline or wrote past its output limit while the paths were listed.
    #[error("derive artifact paths: {0}")]
    Derive(#[source] GitError),
    #[error("cannot derive changed paths for artifact SHA: {0}")]
    Underivable(String),
    #[error("artifact path output is not UTF-8: {0}")]
    NotUtf8(#[from] std::string::FromUtf8Error),
}

impl ArtifactPathsError {
    /// Whether git was stopped for time or size: the answer is unknown, and asking again costs the same.
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Resolve(error) | Self::Derive(error) if error.is_stopped())
    }
}

/// The paths `sha` changed, sorted and unique. Names are read NUL-terminated (`-z`), so a name with a non-ASCII
/// character, a quote or a space is the string the surface declares; a name that is not UTF-8 is [`ArtifactPathsError::NotUtf8`].
pub fn artifact_changed_paths(
    repo: &Path,
    sha: &canon_model::Sha,
) -> Result<Vec<String>, ArtifactPathsError> {
    let sha = sha.to_string();
    match GitCall::new(repo)
        .args(["rev-parse", "--verify", &format!("{sha}^{{commit}}")])
        .run()
    {
        Ok(_) => {}
        Err(error) if error.is_exit() => return Err(ArtifactPathsError::NotACommit(sha)),
        Err(error) => return Err(ArtifactPathsError::Resolve(error)),
    }
    let output = match GitCall::new(repo)
        .args([
            "diff-tree",
            "--root",
            "--no-commit-id",
            "-r",
            "-m",
            "--no-renames",
            "--name-only",
            "-z",
            &sha,
        ])
        .run()
    {
        Ok(output) => output,
        Err(error) if error.is_exit() => return Err(ArtifactPathsError::Underivable(sha)),
        Err(error) => return Err(ArtifactPathsError::Derive(error)),
    };
    let text = String::from_utf8(output.stdout)?;
    let mut paths: Vec<String> = text
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect();
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

fn approval_is_authenticated(
    approval: &EvidenceApproval,
    subject: &CellSubject,
    current: &EvidenceRecord,
    current_sha: &canon_model::Sha,
    derived_surfaces: &[String],
    allowed_signers: &Path,
) -> bool {
    let Some(envelope) = approval.envelope.as_ref() else {
        return false;
    };
    if approval.retired.is_some()
        || approval.role.as_str() != "human"
        || approval.approver.trim().is_empty()
        || approval.subject.as_deref() != Some(subject.as_str())
        || approval.artifact_sha.as_ref() != Some(current_sha)
        || approval.project_id != current.project_id
        || approval.run_id != current.run_id
        || normalized(&approval.surface) != normalized(derived_surfaces)
        || normalized(&approval.effects) != normalized(&effects_for(derived_surfaces))
    {
        return false;
    }
    let Ok(signers) = load_allowed_signers(allowed_signers) else {
        return false;
    };
    let artifact_sha = current_sha.to_string();
    let project = current.project_id.as_ref().map(ToString::to_string);
    let run_id = current.run_id.as_ref().map(ToString::to_string);
    let signed_at = approval
        .at
        .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    let binding = RiskApprovalBinding {
        approver: &approval.approver,
        signed_at_rfc3339: &signed_at,
        subject: subject.as_str(),
        project: project.as_deref(),
        artifact_sha: &artifact_sha,
        run: run_id.as_deref(),
        surface: &approval.surface,
        effects: &approval.effects,
    };
    verify_risk_approval_envelope(envelope, &signers, &binding).is_ok()
}

/// Unconditional 0.58b F5 DSSE envelope re-verification across all three durable
/// storage locations (`EvidenceRecord.approval.envelope`,
/// `StrategyItem.promotion_approval.envelope`, `StrategyItem.rollback.envelope`).
#[derive(Debug)]
pub struct DsseEnvelopeCheck;

fn map_dsse_error(subject: &str, err: ApprovalError) -> Violation {
    match err {
        ApprovalError::EnvelopeMalformed { detail } => {
            Violation::new(FailureClass::ApprovalEnvelopeMalformed, subject, detail)
        }
        other => Violation::new(
            FailureClass::ApprovalSignatureInvalid,
            subject,
            other.to_string(),
        ),
    }
}

impl GateCheck for DsseEnvelopeCheck {
    fn name(&self) -> &'static str {
        "dsse-approval-envelopes"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        let mut violations = Vec::new();
        let loaded_signers: std::cell::OnceCell<Result<Vec<AllowedSigner>, String>> =
            std::cell::OnceCell::new();
        let get_signers = || -> Result<&[AllowedSigner], String> {
            let slot = loaded_signers.get_or_init(|| {
                let path = allowed_signers_path(&ctx.ctx.repo)
                    .map_err(|e| format!("approval verifier policy-invalid: {e}"))?
                    .ok_or_else(|| "no approval.allowed_signers file configured".to_string())?;
                load_allowed_signers(&path).map_err(|e| e.to_string())
            });
            match slot {
                Ok(v) => Ok(v.as_slice()),
                Err(e) => Err(e.clone()),
            }
        };
        let mut changed_paths: BTreeMap<String, Option<Vec<String>>> = BTreeMap::new();
        let mut git_stopped = false;
        // 1. EvidenceRecord.approval
        for record in &ctx.evidence {
            let Some(approval) = record.approval.as_ref() else {
                continue;
            };
            let subjects: Vec<CellSubject> = CellSubject::all_of(record).collect();
            let subj = record
                .scenario_id
                .as_ref()
                .map(canon_model::ScenarioId::as_str)
                .or_else(|| record.task_id.as_ref().map(canon_model::TaskId::as_str))
                .or(approval.subject.as_deref())
                .unwrap_or("evidence");
            if let Some(envelope) = approval.envelope.as_ref() {
                let signers = match get_signers() {
                    Ok(s) => s,
                    Err(msg) => {
                        violations.push(Violation::new(
                            FailureClass::ApprovalSignatureInvalid,
                            subj,
                            msg,
                        ));
                        continue;
                    }
                };
                let matched_subject = approval
                    .subject
                    .as_deref()
                    .filter(|s| subjects.iter().any(|cs| cs.as_str() == *s));
                let analysis = match record.evidence_sha.as_ref() {
                    None => None,
                    Some(sha) => changed_paths
                        .entry(sha.to_string())
                        .or_insert_with(|| {
                            if git_stopped {
                                return None;
                            }
                            match artifact_changed_paths(&ctx.ctx.repo, sha) {
                                Ok(paths) => Some(paths),
                                Err(error) => {
                                    git_stopped = error.is_stopped();
                                    None
                                }
                            }
                        })
                        .clone(),
                };
                let analysis_known = analysis.is_some();
                let mut derived_surfaces = analysis.unwrap_or_default();
                derived_surfaces.extend(
                    record
                        .surface_ref
                        .iter()
                        .filter(|surface| surface.starts_with("effect:"))
                        .cloned(),
                );
                derived_surfaces.sort_unstable();
                derived_surfaces.dedup();
                let derived_effects = effects_for(&derived_surfaces);
                let artifact_sha = record
                    .evidence_sha
                    .as_ref()
                    .map_or_default(ToString::to_string);
                let project = record.project_id.as_ref().map(ToString::to_string);
                let run = record.run_id.as_ref().map(ToString::to_string);
                let signed_at = approval
                    .at
                    .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
                let binding = RiskApprovalBinding {
                    approver: &approval.approver,
                    signed_at_rfc3339: &signed_at,
                    subject: matched_subject.unwrap_or(subj),
                    project: project.as_deref(),
                    artifact_sha: &artifact_sha,
                    run: run.as_deref(),
                    surface: &derived_surfaces,
                    effects: &derived_effects,
                };
                if let Err(err) = verify_risk_approval_envelope(envelope, signers, &binding) {
                    violations.push(map_dsse_error(subj, err));
                    continue;
                }
                if approval.retired.is_some()
                    || approval.role.as_str() != "human"
                    || approval.approver.trim().is_empty()
                    || matched_subject.is_none()
                    || record.evidence_sha.is_none()
                    || approval.artifact_sha.as_ref() != record.evidence_sha.as_ref()
                    || approval.project_id != record.project_id
                    || approval.run_id != record.run_id
                    || !analysis_known
                    || normalized(&approval.surface) != normalized(&derived_surfaces)
                    || normalized(&approval.effects) != normalized(&derived_effects)
                {
                    violations.push(Violation::new(
                        FailureClass::ApprovalSignatureInvalid,
                        subj,
                        "risk approval envelope or metadata does not bind strictly to enclosing evidence record",
                    ));
                }
            } else if approval.signature.is_some() && approval.retired.is_none() {
                violations.push(Violation::new(
                    FailureClass::ApprovalSignatureInvalid,
                    subj,
                    "retired SSH approval signature is not accepted in 0.58b",
                ));
            }
        }

        // 2 & 3. StrategyItem.promotion_approval and StrategyItem.rollback
        for item in &ctx.strategy_items {
            let sid = item
                .strategy_id
                .as_deref()
                .unwrap_or_else(|| item.regime_key.as_str());
            if let Some(promo) = item.promotion_approval.as_ref() {
                if let Some(envelope) = promo.envelope.as_ref() {
                    let signers = match get_signers() {
                        Ok(s) => s,
                        Err(msg) => {
                            violations.push(Violation::new(
                                FailureClass::ApprovalSignatureInvalid,
                                sid,
                                msg,
                            ));
                            continue;
                        }
                    };
                    let eval_digest = promo.evaluation_digest.as_deref().unwrap_or_default();
                    if let Err(err) = verify_strategy_promotion_envelope(
                        envelope,
                        signers,
                        sid,
                        eval_digest,
                        &promo.approver,
                    ) {
                        violations.push(map_dsse_error(sid, err));
                    }
                }
            }
            if let Some(rb) = item.rollback.as_ref() {
                if let Some(envelope) = rb.envelope.as_ref() {
                    let signers = match get_signers() {
                        Ok(s) => s,
                        Err(msg) => {
                            violations.push(Violation::new(
                                FailureClass::ApprovalSignatureInvalid,
                                sid,
                                msg,
                            ));
                            continue;
                        }
                    };
                    if let Err(err) = verify_strategy_rollback_envelope(
                        envelope, signers, sid, &rb.reason, &rb.actor,
                    ) {
                        violations.push(map_dsse_error(sid, err));
                    }
                }
            }
        }
        violations
    }
}

/// Non-blocking 0.58b gate advisory (`approval-signature-retired`, `approval-line-missing`, `preservation-event-missing`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateAdvisory {
    pub rule: &'static str,
    pub subject: String,
    pub detail: String,
}

/// Collect non-blocking advisories: a record file that does not read and that no verdict rests on, and the 0.58b ones
/// (`approval-signature-retired`, `preservation-event-missing`).
pub fn collect_advisories(ctx: &GateContext) -> Vec<GateAdvisory> {
    let mut out: Vec<GateAdvisory> = ctx
        .unread_files()
        .iter()
        .filter(|file| !file.judged)
        .map(|file| GateAdvisory {
            rule: "record-unreadable",
            subject: file.subject.clone(),
            detail: file.detail.clone(),
        })
        .collect();
    let promoted_ops = &ctx.promoted_operations;

    for record in &ctx.evidence {
        let Some(approval) = record.approval.as_ref() else {
            continue;
        };
        let subj = approval
            .subject
            .as_deref()
            .or_else(|| {
                record
                    .scenario_id
                    .as_ref()
                    .map(canon_model::ScenarioId::as_str)
            })
            .unwrap_or("evidence");
        if approval.retired.is_some() {
            out.push(GateAdvisory {
                rule: "approval-signature-retired",
                subject: subj.to_string(),
                detail: "retired pre-0.58b SSH risk approval counts zero credit; re-sign with Ed25519 DSSE".to_string(),
            });
        }
        if let Some(op_id) = approval.operation_id.as_deref() {
            if !promoted_ops.contains(op_id) {
                out.push(GateAdvisory {
                    rule: "preservation-event-missing",
                    subject: subj.to_string(),
                    detail: format!(
                        "risk approval operation `{op_id}` has no promoted preservation_event"
                    ),
                });
            }
        }
    }
    for item in &ctx.strategy_items {
        let sid = item
            .strategy_id
            .as_deref()
            .unwrap_or_else(|| item.regime_key.as_str());
        if let Some(promo) = item.promotion_approval.as_ref() {
            if promo.retired.is_some() {
                out.push(GateAdvisory {
                    rule: "approval-signature-retired",
                    subject: sid.to_string(),
                    detail: "retired pre-0.58b SSH strategy promotion approval counts zero credit"
                        .to_string(),
                });
            }
            if let Some(op_id) = promo.operation_id.as_deref() {
                if !promoted_ops.contains(op_id) {
                    out.push(GateAdvisory {
                        rule: "preservation-event-missing",
                        subject: sid.to_string(),
                        detail: format!("strategy promotion operation `{op_id}` has no promoted preservation_event"),
                    });
                }
            }
        }
        if let Some(rb) = item.rollback.as_ref() {
            if rb.retired.is_some() {
                out.push(GateAdvisory {
                    rule: "approval-signature-retired",
                    subject: sid.to_string(),
                    detail: "retired pre-0.58b SSH strategy rollback approval counts zero credit"
                        .to_string(),
                });
            }
            if let Some(op_id) = rb.operation_id.as_deref() {
                if !promoted_ops.contains(op_id) {
                    out.push(GateAdvisory {
                        rule: "preservation-event-missing",
                        subject: sid.to_string(),
                        detail: format!("strategy rollback operation `{op_id}` has no promoted preservation_event"),
                    });
                }
            }
        }
    }
    for cs in &ctx.change_states {
        if let Some(op_id) = cs.operation_id.as_deref() {
            if !promoted_ops.contains(op_id) {
                out.push(GateAdvisory {
                    rule: "preservation-event-missing",
                    subject: cs.change_id.as_str().to_string(),
                    detail: format!(
                        "change_state operation `{op_id}` has no promoted preservation_event"
                    ),
                });
            }
        }
    }
    // F4: report advisory `approval-line-missing` when an approved change_state head has no
    // matching `Approved:` display line in `.canon/changes/<change_id>/brief.md`.
    let mut by_change: BTreeMap<&canon_model::ChangeId, Vec<&canon_model::ChangeState>> =
        BTreeMap::new();
    for cs in &ctx.change_states {
        by_change.entry(&cs.change_id).or_default().push(cs);
    }
    for (change_id, group) in by_change {
        if let Ok(Some(head)) = crate::set_aside::resolve_chain_head(change_id, &group) {
            if head.state == canon_model::ChangeDecision::Approved {
                let brief_path = ctx
                    .ctx
                    .repo
                    .join(canon_model::paths::CHANGES_DIR)
                    .join(change_id.as_str())
                    .join("brief.md");
                if let Ok(text) = std::fs::read_to_string(&brief_path) {
                    let has_matching_line = text.lines().any(|line| {
                        let trimmed = line.trim_start();
                        let Some(rest) = trimmed.strip_prefix("Approved:") else {
                            return false;
                        };
                        match head.brief_digest.as_deref() {
                            Some(dig) => rest.contains(dig),
                            None => !rest.trim().is_empty(),
                        }
                    });
                    if !has_matching_line {
                        out.push(GateAdvisory {
                            rule: "approval-line-missing",
                            subject: change_id.as_str().to_string(),
                            detail: format!(
                                "approved change `{}` has no matching `Approved:` display line in `.canon/changes/{}/brief.md`",
                                change_id.as_str(),
                                change_id.as_str()
                            ),
                        });
                    }
                }
            }
        }
    }
    // F6: check `.canon/policy.approval.json` operation_id against promoted preservation_event records.
    let policy_approval_path = ctx.ctx.repo.join(canon_model::paths::POLICY_APPROVAL_FILE);
    if let Ok(bytes) = std::fs::read(&policy_approval_path) {
        if let Ok(approval) =
            serde_json::from_slice::<canon_model::files::approval::PolicyApproval>(&bytes)
        {
            if let Some(op_id) = approval.operation_id.as_deref() {
                if !promoted_ops.contains(op_id) {
                    out.push(GateAdvisory {
                        rule: "preservation-event-missing",
                        subject: canon_model::paths::POLICY_FILE.to_string(),
                        detail: format!(
                            "policy approval operation `{op_id}` has no promoted preservation_event"
                        ),
                    });
                }
            }
        }
    }
    let ops_dir = ctx.ctx.repo.join(".canon/migrate/ops");
    if let Ok(entries) = std::fs::read_dir(&ops_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Some(op_id) = path.file_stem().and_then(|s| s.to_str()) {
                    if !promoted_ops.contains(op_id) {
                        out.push(GateAdvisory {
                            rule: "preservation-event-missing",
                            subject: op_id.to_string(),
                            detail: format!("unfinished op-journal witness `.canon/migrate/ops/{op_id}.json` has no promoted preservation_event"),
                        });
                    }
                }
            }
        }
    }
    out
}

fn normalized(values: &[String]) -> Vec<&str> {
    let mut values: Vec<&str> = values.iter().map(String::as_str).collect();
    values.sort_unstable();
    values.dedup();
    values
}

fn effects_for(surface: &[String]) -> Vec<String> {
    let mut effects: Vec<String> = surface
        .iter()
        .filter_map(|surface| surface.strip_prefix("effect:").map(str::to_string))
        .collect();
    effects.sort_unstable();
    effects.dedup();
    effects
}

/// Select the current artifact generation with the same deterministic order
/// used by other evidence readers. Approval attestations are restricted to
/// records carrying this generation's `evidence_sha`; when the current record
/// cannot bind an artifact, the required-risk path fails closed.
fn latest_record<'a>(records: &[&'a EvidenceRecord]) -> Option<&'a EvidenceRecord> {
    records.iter().copied().max_by(|left, right| {
        let left_digest = content_digest(&serde_json::to_value(left).unwrap_or_default());
        let right_digest = content_digest(&serde_json::to_value(right).unwrap_or_default());
        (left.envelope.at, left.envelope.schema, left_digest).cmp(&(
            right.envelope.at,
            right.envelope.schema,
            right_digest,
        ))
    })
}

fn surface_matches(surface: &str, rule: &RiskTierRule) -> bool {
    if let Some(effect) = surface.strip_prefix("effect:") {
        return rule.effects.iter().any(|candidate| candidate == effect);
    }
    rule.paths
        .iter()
        .any(|pattern| wildcard_matches(pattern, surface))
}

/// Deterministic glob matching where `*` matches any sequence, including `/`.
fn wildcard_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    let mut p = 0;
    let mut v = 0;
    let mut star = None;
    let mut star_value = 0;

    while v < value.len() {
        if p < pattern.len() && pattern[p] == value[v] {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            star_value = v;
        } else if let Some(star_position) = star {
            p = star_position + 1;
            star_value += 1;
            v = star_value;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::context::GateCtx;
    use crate::policy::{PolicyField, PolicyResolution, StalenessPolicy};
    use canon_model::{Actor, Envelope, RecordKind, RoleId, ScenarioId, Sha, TaskId};
    use chrono::{DateTime, Utc};

    fn git(dir: &Path, args: &[&str]) -> String {
        GitCall::new(dir)
            .args(args)
            .run()
            .unwrap_or_else(|error| panic!("{error}"))
            .stdout_trimmed()
    }

    fn repo_with_files(names: &[&str]) -> (tempfile::TempDir, Sha) {
        let dir = tempfile::TempDir::new().unwrap();
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "t@example.com"]);
        git(dir.path(), &["config", "user.name", "t"]);
        for name in names {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, name).unwrap();
        }
        git(dir.path(), &["add", "-A"]);
        git(dir.path(), &["commit", "-q", "-m", "files"]);
        let head = Sha::parse(git(dir.path(), &["rev-parse", "HEAD"])).unwrap();
        (dir, head)
    }

    /// A repo whose one commit holds `src/auth/\xff.rs`: a name no UTF-8 string spells. The file is never written to disk
    /// (a file system may refuse such a name); the entry goes into the index and the commit takes the index.
    fn repo_with_a_name_that_is_not_utf8() -> (tempfile::TempDir, Sha) {
        let dir = tempfile::TempDir::new().unwrap();
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "t@example.com"]);
        git(dir.path(), &["config", "user.name", "t"]);
        let blob = GitCall::new(dir.path())
            .args(["hash-object", "-w", "--stdin"])
            .stdin(b"x")
            .run()
            .unwrap()
            .stdout_trimmed();
        let mut entry = format!("100644 {blob}\tsrc/auth/").into_bytes();
        entry.extend_from_slice(b"\xff.rs\n");
        GitCall::new(dir.path())
            .args(["update-index", "--add", "--index-info"])
            .stdin(&entry)
            .run()
            .unwrap();
        git(
            dir.path(),
            &["commit", "-q", "-m", "a name that is not UTF-8"],
        );
        let head = Sha::parse(git(dir.path(), &["rev-parse", "HEAD"])).unwrap();
        (dir, head)
    }

    #[test]
    fn changed_paths_are_the_names_the_surface_declares_whatever_their_characters() {
        let names = [
            "é.rs",
            "a\"b.rs",
            "with space.rs",
            " lead.rs",
            "dir/ü ñ.rs",
            "plain.rs",
        ];
        let (dir, head) = repo_with_files(&names);
        let mut expected: Vec<String> = names.iter().map(ToString::to_string).collect();
        expected.sort_unstable();
        assert_eq!(artifact_changed_paths(dir.path(), &head).unwrap(), expected);
    }

    #[test]
    fn a_name_that_is_not_utf8_is_not_derived() {
        let (dir, head) = repo_with_a_name_that_is_not_utf8();
        let err = artifact_changed_paths(dir.path(), &head).unwrap_err();
        assert!(matches!(err, ArtifactPathsError::NotUtf8(_)), "{err}");
        assert!(
            !err.is_stopped(),
            "an unreadable name is not a deadline: asking the next commit is fine"
        );
    }

    #[test]
    fn gate_git_boundary_07_a_commit_that_changed_a_name_that_is_not_utf8_closes_the_risk_check() {
        let (dir, head) = repo_with_a_name_that_is_not_utf8();
        let mut ctx = context(vec![record("src/auth/login.rs", None)]);
        ctx.ctx.repo = dir.path().to_path_buf();
        ctx.evidence = vec![record("src/auth/login.rs", None).with_evidence_sha(head)];
        let violations = RiskApprovalCheck.run(&ctx);
        assert_eq!(violations.len(), 1, "{violations:?}");
    }

    #[test]
    fn only_a_stopped_git_makes_the_risk_check_skip_the_commits_after_it() {
        let spawn = GitError::Spawn {
            subcommand: "diff-tree".to_string(),
            source: std::io::Error::other("boom"),
        };
        assert!(!ArtifactPathsError::Derive(spawn).is_stopped());
        let deadline = GitError::Deadline {
            subcommand: "diff-tree".to_string(),
            deadline: "300s".to_string(),
        };
        assert!(ArtifactPathsError::Derive(deadline).is_stopped());
        let limit = GitError::OutputLimit {
            subcommand: "diff-tree".to_string(),
            stream: "stdout",
            limit: "8 MiB".to_string(),
        };
        assert!(ArtifactPathsError::Resolve(limit).is_stopped());
    }

    fn now() -> DateTime<Utc> {
        "2026-10-01T00:00:00Z".parse().unwrap()
    }

    fn record(surface: &str, approver: Option<(&str, &str)>) -> EvidenceRecord {
        let mut record = EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                now(),
                Actor::new("agent", RoleId::parse("implementer").unwrap()),
            ),
            Some(TaskId::parse("change#1.1").unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        )
        .with_surface_ref(vec![surface.to_string()])
        .with_evidence_sha(Sha::parse("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap());
        if let Some((approver, role)) = approver {
            record = record.with_approval(EvidenceApproval {
                approver: approver.to_string(),
                role: RoleId::parse(role).unwrap(),
                at: now(),
                verified: role == "human",
                signature: None,
                envelope: None,
                retired: None,
                operation_id: None,
                subject: None,
                project_id: None,
                artifact_sha: None,
                run_id: None,
                surface: Vec::new(),
                effects: Vec::new(),
            });
        }
        record
    }

    fn context(evidence: Vec<EvidenceRecord>) -> GateContext {
        let risk_tiers = [
            (
                "high".to_string(),
                RiskTierRule {
                    rank: 3,
                    paths: vec!["src/auth/**".to_string()],
                    effects: vec!["secret-access".to_string()],
                    min_human_approvals: 1,
                },
            ),
            (
                "very-high".to_string(),
                RiskTierRule {
                    rank: 4,
                    paths: vec!["deploy/**".to_string()],
                    effects: vec!["production-deploy".to_string()],
                    min_human_approvals: 2,
                },
            ),
        ]
        .into_iter()
        .collect();
        GateContext {
            ctx: GateCtx {
                repo: "/tmp/repo".into(),
                ledger_root: "/tmp/repo/.canon/ledger".into(),
            },
            policy: PolicyResolution {
                trust_required: BTreeMap::new(),
                trust_sample: BTreeMap::new(),
                staleness: StalenessPolicy {
                    mode: crate::policy::StalenessMode::Require,
                    max_commits_behind: PolicyField::Flat(50),
                    surface_scoped: PolicyField::Flat(true),
                },
                risk_routing: BTreeMap::new(),
                risk_tiers,
                spec_coverage: None,
                evidence_binding: None,
                reviews: None,
                test_targets: crate::policy::TestTargetsMode::default(),
                lint: crate::lint::LintPolicy::default(),
                diagnostics: Vec::new(),
            },
            evidence,
            audits: Vec::new(),
            scenarios: Vec::new(),
            divergences: Vec::new(),
            subjects: Vec::new(),
            changes: Vec::new(),
            reviews: Vec::new(),
            findings: Vec::new(),
            violations: Vec::new(),
            corpus_violations: Vec::new(),
            review_record_violations: Vec::new(),
            tombstoned_scenarios: BTreeSet::default(),
            change_states: Vec::new(),
            scenario_states: Vec::new(),
            set_aside: crate::set_aside::SetAside::default(),
            judge_brief_review: None,
            scenario_written: None,
            softened: std::sync::Mutex::default(),
            strategy_items: Vec::new(),
            promoted_operations: BTreeSet::new(),
            code_tree: None,
            derived: crate::derived::Derived::default(),
            now: now(),
        }
    }

    #[test]
    fn absent_tiers_are_clean() {
        let mut ctx = context(vec![record("src/auth/login.rs", None)]);
        ctx.policy.risk_tiers.clear();
        assert!(RiskApprovalCheck.run(&ctx).is_empty());
        assert!(RiskApprovalCheck.run(&context(Vec::new())).is_empty());
    }

    #[test]
    fn malformed_risk_policy_is_a_gate_violation_not_an_empty_map() {
        let mut ctx = context(Vec::new());
        ctx.policy
            .diagnostics
            .push(PolicyDiagnostic::InvalidSection {
                section: "risk_tiers",
                detail: "tier `high` is invalid".to_string(),
            });
        let violations = RiskApprovalCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::UncoveredCell);
        assert_eq!(violations[0].subject, "risk_tiers");
    }

    #[test]
    fn unsigned_and_legacy_verified_approvals_never_count() {
        let violations = RiskApprovalCheck.run(&context(vec![record(
            "src/auth/login.rs",
            Some(("alice", "human")),
        )]));
        assert_eq!(violations.len(), 1);
    }

    #[test]
    fn task_and_scenario_subjects_are_separate_groups() {
        let mut scenario = record("effect:production-deploy", None);
        scenario.task_id = None;
        scenario.scenario_id = Some(ScenarioId::parse("auth.login.01").unwrap());
        let violations = RiskApprovalCheck.run(&context(vec![
            scenario,
            record("docs/plain.txt", Some(("alice", "human"))),
        ]));
        assert!(
            violations
                .iter()
                .any(|violation| violation.subject == "auth.login.01")
                || violations
                    .iter()
                    .any(|violation| violation.subject == "change#1.1")
        );
    }

    #[test]
    fn wildcard_spans_separators_but_other_metacharacters_are_literal() {
        for (pattern, value, expected) in [
            ("src/auth/**", "src/auth/deep/login.rs", true),
            ("deploy/*", "deploy/prod/app.yaml", true),
            ("src/auth/**", "src/api/login.rs", false),
            ("*", "", true),
            ("a*b*c", "axybzc", true),
            ("a*b", "ac", false),
            ("a?b", "axb", false),
            ("a?b", "a?b", true),
            ("x*", "x", true),
        ] {
            assert_eq!(
                wildcard_matches(pattern, value),
                expected,
                "{pattern} {value}"
            );
        }
    }
}
