//! `canon strategies promote <strategy_id>` (S6 `role-strategy-memory` task
//! group 4): promote a distilled [`canon_learn::StrategyItem`] from the
//! operator-local parquet warm tier up into the git-tracked, PR-reviewed
//! tier (`<repo>/.canon/strategies/<role>/<id>.md`, `LearnConfig::
//! strategies_root`). The write path itself is `canon-learn`'s
//! ([`canon_learn::promote_strategy`]); this module only resolves the
//! repo's `canon.yaml`-configured store roots (mirroring
//! `canon_cli::artifact_ingest`'s own `learn.root`/`strategies_root`
//! resolution — never a second config-reading convention) and handles
//! the `--dry-run` preview + advisory-lint surfacing.
//!
//! Exit codes mirror the rest of `canon-cli`: `0` on a written (or
//! previewed) promotion, `2` on a usage error (an unparseable
//! `strategy_id` never reaches here — clap rejects it first), `1` on a
//! real failure (a malformed `learn:` config, an unknown `strategy_id`,
//! or a filesystem write error) OR on a promotion the S7 statistical
//! gate REFUSES. The advisory lint (content length, a literal
//! machine-specific absolute path) NEVER changes the exit code: its
//! warnings go to stderr and the promotion proceeds.
//!
//! # The statistical gate is the primary enforcement point
//! S6's own design says so verbatim: "[Mitigation] S7's
//! statistical-promotion gate is the primary enforcement point; this
//! change's `canon strategies promote` adds a content-length +
//! literal-path-pattern lint as defense-in-depth (documented as
//! advisory)". S6 shipped this command BEFORE S7's gates existed, and
//! nothing came back to wire them (s37 `execution-graph-topology`) — so
//! for the whole interval between, the advisory lint was the only check
//! standing between a distilled item and the git-tracked, PR-reviewed
//! tier. Any item could graduate, including one whose every trajectory
//! was still `VerdictOutcome::Pending`.
//!
//! [`canon_learn::PromotionGate::evaluate`] is deliberately a PURE
//! function over already-resolved samples ("neither gate reads a store
//! OR a wall clock directly", `canon_learn::promotion`'s module doc),
//! so RESOLVING those samples is this integration layer's job, exactly
//! as `canon_learn::webhook`'s own doc assigns the mirror-image task
//! ("gathers candidates from a live store is `canon-cli`'s job"). This
//! module therefore: resolves the item to recover its `regime_key` +
//! `role`, reads that regime's trajectories, picks the per-role gate
//! [`canon_model::files::canon_yaml::PromotionMode`] from `canon.yaml`, and evaluates.
//!
//! FAILS CLOSED, with no `--force` escape: `canon.yaml`'s own parser
//! already rejects `promotion.<role>.n_min: 0` precisely because it
//! "would let `OccurrencePromotionGate` promote with zero corroborating
//! successes … defeating the n-occurrence gate entirely" (`config.rs`'s
//! own test). An override flag would reintroduce exactly the defeat that
//! validation exists to prevent. A rejected promotion is a statement
//! that the evidence is not there yet — the fix is to resolve the
//! trajectories (`canon ingest-records`), not to bypass the gate.

use std::path::Path;
use std::process::ExitCode;

use canon_learn::{
    demote_strategy, evaluate_now, plan_promotion, promote_strategy, promote_strategy_approved,
    rollback_strategy_authenticated, AuthenticatedRollback, CrnPromotionGate, DemotionPolicy,
    LearnConfig, LearnError, OccurrencePromotionGate, ParquetStrategyStore, ParquetTrajectoryStore,
    Promotion, PromotionApproval, PromotionDecision, PromotionEvaluation, StrategyId,
    StrategyLifecycle, StrategyStore, TrajectoryStore,
};
use canon_model::files::canon_yaml::PromotionMode;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// clap `value_parser` for the positional `<strategy_id>` — a ULID
/// ([`canon_learn::StrategyId::parse`]); a malformed id is a clap usage
/// error (exit `2`), never reaching [`run_promote`].
pub fn parse_strategy_id(s: &str) -> Result<StrategyId, LearnError> {
    StrategyId::parse(s)
}

/// `canon strategies promote <strategy_id> [--repo <dir>] [--dry-run]`.
pub fn run_promote(repo: &Path, strategy_id: &StrategyId, dry_run: bool, json: bool) -> ExitCode {
    run_promote_with_evidence(repo, strategy_id, dry_run, None, None, None, json)
}

pub fn run_promote_with_evidence(
    repo: &Path,
    strategy_id: &StrategyId,
    dry_run: bool,
    evaluation_path: Option<&Path>,
    approval_path: Option<&Path>,
    signature_path: Option<&Path>,
    json: bool,
) -> ExitCode {
    let repo = resolve_repo_root(repo);
    let canon_yaml_text = std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default();
    // A genuinely absent `learn:` section resolves to `LearnConfig::default()`
    // inside `from_manifest`; only a MALFORMED section reaches `Err`, and that
    // fails loud rather than silently promoting into the wrong store root
    // (same discipline `canon ingest-records` holds).
    let learn_config = match LearnConfig::from_manifest(&canon_yaml_text) {
        Ok(config) => config,
        Err(err) => {
            return ExitCode::from(
                crate::read_cause::config_error(err.to_string())
                    .emit("canon strategies promote", json),
            );
        }
    };

    let strategy_store =
        ParquetStrategyStore::open(repo.join(&learn_config.root).join("strategies"));

    let evidence = match (evaluation_path, approval_path) {
        (None, None) => None,
        (Some(eval), Some(approval)) => {
            let evaluation: PromotionEvaluation = match read_json(eval) {
                Ok(value) => value,
                Err(error) => {
                    return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid evaluation: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies promote", json));
                }
            };
            let mut approval: PromotionApproval = match read_json(approval) {
                Ok(value) => value,
                Err(error) => {
                    return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid approval: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies promote", json));
                }
            };
            if let Some(signature) = signature_path {
                match canon_store::eio::read_to_string(signature) {
                    Ok(value) => {
                        approval.signature = Some(value);
                        approval
                            .signer_key
                            .get_or_insert_with(|| approval.approver_identity.clone());
                        approval.integrity_digest = approval.recomputed_integrity_digest();
                    }
                    Err(error) => {
                        return ExitCode::from(crate::cli_error::refused(crate::read_cause::signature_code(&error), format!("cannot read detached signature: {error}")).hint(atip::Hint::text("pass --signature <file> pointing at a readable detached SSH signature")).emit("canon strategies promote", json));
                    }
                }
            }
            Some((evaluation, approval))
        }
        _ => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_ARGUMENT_INVALID", "--evaluation and --approval must be supplied together").hint(atip::Hint::text("`canon schema strategies.promote` lists the accepted arguments and their forms")).emit("canon strategies promote", json));
        }
    };
    let git_tier_root = repo.join(&learn_config.strategies_root);

    // The S7 gate runs BEFORE any write (module doc). `None` means the
    // id resolved to nothing — deliberately NOT reported here, so the
    // canonical `LearnError::UnknownStrategyId` from `plan_promotion`/
    // `promote_strategy` below stays the single source of that message.
    let decision = match promotion_decision(&repo, &learn_config, &strategy_store, strategy_id) {
        Ok(decision) => decision,
        Err(err) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_PROMOTION_FAILED", err.to_string()).hint(atip::Hint::text("the message names the cause; fix it and run `canon strategies promote` again (`--dry-run` previews)")).emit("canon strategies promote", json));
        }
    };
    // A promotion writes the strategy store and the strategy files: refused before the first write. A blocked or already-recorded one writes nothing here.
    if !dry_run
        && decision
            .as_ref()
            .is_some_and(canon_learn::PromotionDecision::is_promote)
        && !already_promoted(
            &strategy_store,
            strategy_id,
            &git_tier_root,
            evidence.as_ref(),
        )
    {
        let strategy_dir = repo.join(&learn_config.root).join("strategies");
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[strategy_dir.as_path(), git_tier_root.as_path()],
            "canon strategies promote",
            json,
        ) {
            return ExitCode::from(code);
        }
    }
    let blocked = decision.as_ref().is_some_and(|d| !d.is_promote());
    let mut demotion_failure: Option<String> = None;
    let mut demoted = false;
    if blocked && !dry_run {
        if let Ok(Some(item)) = strategy_store.find_by_id(strategy_id) {
            if item.lifecycle == Some(StrategyLifecycle::Active) {
                if let Ok(samples) =
                    ParquetTrajectoryStore::open(repo.join(&learn_config.root).join("trajectories"))
                        .query_by_regime_key(&item.regime_key)
                {
                    if let Some(contradiction) = samples.iter().find(|sample| {
                        matches!(
                            sample.verdict_record.outcome,
                            canon_learn::VerdictOutcome::Failure
                                | canon_learn::VerdictOutcome::RolledBack
                        )
                    }) {
                        let demotion_policy = if learn_config.demotion.hard_delete {
                            DemotionPolicy::HARD_DELETE
                        } else {
                            DemotionPolicy::SOFT_FLAG
                        };
                        if let Err(error) = demote_strategy(
                            &strategy_store,
                            *strategy_id,
                            contradiction.id,
                            &git_tier_root,
                            demotion_policy,
                        ) {
                            demotion_failure = Some(error.to_string());
                        } else {
                            demoted = true;
                            crate::warn_err!("STRATEGY_DEMOTED", "canon strategies promote: later contradictory evidence demoted {strategy_id}");
                        }
                    }
                }
            }
        }
    }

    // A blocked NON-dry-run stops here: nothing is rendered, nothing is
    // written. A blocked dry-run still renders its preview first — the
    // operator asked what WOULD be written, and seeing the content
    // alongside the refusal reason is the whole point of a preview — but
    // its exit code stays honest about the refusal.
    if blocked && !dry_run {
        return report_block(
            decision.as_ref().expect("blocked implies a decision"),
            demotion_failure.as_deref(),
            demoted.then_some(*strategy_id),
            json,
        );
    }

    // A repeat of a promotion that is already in place writes nothing.
    let already = !dry_run
        && already_promoted(
            &strategy_store,
            strategy_id,
            &git_tier_root,
            evidence.as_ref(),
        );
    let outcome = if dry_run || already {
        plan_promotion(&strategy_store, strategy_id, &git_tier_root)
    } else if let Some((evaluation, approval)) = evidence.as_ref() {
        promote_strategy_approved(
            &strategy_store,
            strategy_id,
            &git_tier_root,
            evaluation,
            approval,
        )
    } else {
        promote_strategy(&strategy_store, strategy_id, &git_tier_root)
    };

    match outcome {
        Ok(Promotion { path, warnings, .. }) => {
            for warning in &warnings {
                crate::human_err!("canon strategies promote: advisory: {warning}");
            }
            if dry_run {
                crate::say!(
                    json,
                    "[dry-run] would promote {strategy_id} -> {}",
                    path.display()
                );
                if blocked {
                    return report_block(
                        decision.as_ref().expect("blocked implies a decision"),
                        None,
                        None,
                        json,
                    );
                }
            } else if already {
                crate::json_out::mark_unchanged();
                crate::say!(
                    json,
                    "unchanged: {strategy_id} is already promoted at {}; nothing written",
                    path.display()
                );
            } else {
                crate::say!(json, "promoted {strategy_id} -> {}", path.display());
            }
            if json {
                crate::json_out::data(
                    "strategies promote",
                    &StrategyPromoteReport {
                        strategy_id: strategy_id.to_string(),
                        path: path.display().to_string(),
                        dry_run,
                        advisories: warnings,
                    },
                );
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            crate::cli_error::failed("STRATEGY_PROMOTION_FAILED", err.to_string()).hint(atip::Hint::text("the message names the cause; fix it and run `canon strategies promote` again (`--dry-run` previews)")).emit("canon strategies promote", json);
            ExitCode::from(1)
        }
    }
}

/// Whether the strategy is already active with its git-tier file in place:
/// byte-identical to a re-render, or, for an activation with evidence, carrying
/// the digests of this very evaluation and approval.
fn already_promoted(
    store: &ParquetStrategyStore,
    id: &StrategyId,
    git_tier_root: &Path,
    evidence: Option<&(PromotionEvaluation, PromotionApproval)>,
) -> bool {
    let Ok(Some(item)) = store.find_by_id(id) else {
        return false;
    };
    if item.lifecycle != Some(StrategyLifecycle::Active) || item.demotion.is_some() {
        return false;
    }
    let Ok(plan) = plan_promotion(store, id, git_tier_root) else {
        return false;
    };
    let Ok(on_disk) = std::fs::read_to_string(&plan.path) else {
        return false;
    };
    match evidence {
        None => on_disk == plan.rendered,
        Some((evaluation, approval)) => on_disk
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .and_then(|(front, _)| serde_yaml::from_str::<serde_yaml::Value>(front).ok())
            .is_some_and(|front| {
                front["evaluation_digest"].as_str() == Some(evaluation.digest().as_str())
                    && front["approval_digest"].as_str() == Some(approval.integrity_digest.as_str())
            }),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// `canon strategies promote`: what was (or, with `--dry-run`, would be) promoted.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyPromoteReport {
    pub strategy_id: String,
    /// The git-tracked strategy file.
    pub path: String,
    pub dry_run: bool,
    /// Advisory lint findings; they never change the exit code.
    pub advisories: Vec<String>,
}

impl crate::reports::Report for StrategyPromoteReport {}

/// `canon strategies rollback`: the rollback record.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyRollbackReport {
    pub strategy_id: String,
    pub actor: String,
    pub reason: String,
    pub rolled_back_at: chrono::DateTime<Utc>,
    pub evaluation_digest: Option<String>,
    pub approval_digest: Option<String>,
    pub contradicting_trajectory_id: Option<String>,
    pub outcome_provenance: String,
}

impl crate::reports::Report for StrategyRollbackReport {}

impl From<&canon_learn::RollbackRecord> for StrategyRollbackReport {
    fn from(record: &canon_learn::RollbackRecord) -> Self {
        Self {
            strategy_id: record.strategy_id.to_string(),
            actor: record.actor.clone(),
            reason: record.reason.clone(),
            rolled_back_at: record.rolled_back_at,
            evaluation_digest: record.evaluation_digest.clone(),
            approval_digest: record.approval_digest.clone(),
            contradicting_trajectory_id: record
                .contradicting_trajectory_id
                .as_ref()
                .map(ToString::to_string),
            outcome_provenance: record.outcome_provenance.clone(),
        }
    }
}

/// `canon strategies approval-payload --json`: the payload an external signer signs.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StrategyApprovalPayloadReport {
    /// The exact bytes to sign, hex-encoded.
    pub payload_hex: String,
    pub approver: String,
    /// The approval time signed into the payload (RFC3339, UTC).
    pub approval_at: String,
    /// The signed subject, `strategy:<id>`.
    pub subject: String,
    pub instructions: String,
}

impl crate::json_out::Report for StrategyApprovalPayloadReport {}

/// Emit the exact domain-separated bytes an external SSH signer must sign:
/// raw bytes on stdout (no trailing newline), or the enveloped
/// [`StrategyApprovalPayloadReport`] with `--json`. A read: `approval_at` is
/// signed into the bytes, so identical arguments give identical bytes and no
/// clock is consulted. This command never reads a private key and never sets
/// `verified`.
pub fn run_approval_payload(
    repo: &Path,
    strategy_id: &StrategyId,
    evaluation_path: &Path,
    approver: &str,
    approval_at: chrono::DateTime<Utc>,
    json: bool,
) -> ExitCode {
    let repo = resolve_repo_root(repo);
    let config = match LearnConfig::from_manifest(
        &std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::config_error(error.to_string())
                    .emit("canon strategies approval-payload", json),
            );
        }
    };
    let store = ParquetStrategyStore::open(repo.join(&config.root).join("strategies"));
    let Some(candidate) = (match store.find_by_id(strategy_id) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::repo_error(error.to_string())
                    .emit("canon strategies approval-payload", json),
            );
        }
    }) else {
        return ExitCode::from(
            crate::cli_error::refused(
                "STRATEGY_NOT_FOUND",
                format!("unknown strategy {strategy_id}"),
            )
            .hint(atip::Hint::text(
                "check the StrategyId (a ULID) against the strategies this repository holds",
            ))
            .emit("canon strategies approval-payload", json),
        );
    };
    let evaluation: PromotionEvaluation = match read_json(evaluation_path) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid evaluation: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies approval-payload", json));
        }
    };
    if let Err(error) = evaluation.validate_for(&candidate) {
        return ExitCode::from(crate::cli_error::failed("STRATEGY_EVALUATION_INVALID", format!("evaluation rejected: {error}")).hint(atip::Hint::text("re-run the paired evaluation so it meets the promotion bar, then run `canon strategies approval-payload` again")).emit("canon strategies approval-payload", json));
    }
    let subject = format!("strategy:{strategy_id}");
    let payload = canon_model::approval_payload_bytes(&canon_model::ApprovalPayload {
        namespace: "canon-learning-approval-v1",
        subject: &subject,
        project: None,
        artifact_sha: &evaluation.digest(),
        run_id: None,
        surface: &[],
        effects: &[],
        actor: approver,
        timestamp: &approval_at,
    });
    if json {
        let report = StrategyApprovalPayloadReport {
            payload_hex: payload.iter().map(|byte| format!("{byte:02x}")).collect(),
            approver: approver.to_string(),
            approval_at: approval_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            subject,
            instructions: "Sign payloadHex externally (`ssh-keygen -Y sign -n canon-learning-approval-v1`); put the armored detached signature in approval.signature, set signer_key to the approver, and run canon strategies promote with --evaluation and --approval.".to_string(),
        };
        let step = crate::status::NextStep {
            command: format!("canon strategies promote {strategy_id} --evaluation {} --approval approval.json", evaluation_path.display()),
            why: "approval-payload only prints the bytes to sign; it never reads a private key, so the approval needs a human signature, saved as approval.json".into(),
            actor: crate::status::StepActor::Human,
            role: None,
        };
        crate::json_out::data_with_next(
            "strategies approval-payload",
            &report,
            &crate::next::After::fixed(vec![step]),
        );
    } else {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        if out.write_all(&payload).and_then(|()| out.flush()).is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// The `strategies rollback` flag set, passed from `run/strategy.rs`.
#[derive(Debug)]
pub struct RollbackRequest<'a> {
    pub repo: &'a Path,
    pub strategy_id: &'a StrategyId,
    pub reason: &'a str,
    pub actor: &'a str,
    pub contradicting: Option<&'a str>,
    pub signature_path: &'a Path,
    pub approved_at: &'a str,
    pub json: bool,
}

pub fn run_rollback(request: &RollbackRequest<'_>) -> ExitCode {
    let RollbackRequest {
        repo,
        strategy_id,
        reason,
        actor,
        contradicting,
        signature_path,
        approved_at,
        json,
    } = *request;
    let repo = resolve_repo_root(repo);
    let config = match LearnConfig::from_manifest(
        &std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::config_error(error.to_string())
                    .emit("canon strategies rollback", json),
            );
        }
    };
    let store = ParquetStrategyStore::open(repo.join(&config.root).join("strategies"));
    // The id is looked up before anything else is read or checked: an unknown strategy is refused as `strategies approval-payload` refuses it.
    match store.find_by_id(strategy_id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return ExitCode::from(
                crate::cli_error::refused(
                    "STRATEGY_NOT_FOUND",
                    format!("unknown strategy {strategy_id}"),
                )
                .hint(atip::Hint::text(
                    "check the StrategyId (a ULID) against the strategies this repository holds",
                ))
                .emit("canon strategies rollback", json),
            );
        }
        Err(error) => {
            return ExitCode::from(
                crate::read_cause::repo_error(error.to_string())
                    .emit("canon strategies rollback", json),
            );
        }
    }
    let contradicting = match contradicting
        .map(canon_learn::TrajectoryId::parse)
        .transpose()
    {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_ARGUMENT_INVALID", format!("invalid contradicting trajectory id: {error}")).hint(atip::Hint::text("`canon schema strategies.rollback` lists the accepted arguments and their forms")).emit("canon strategies rollback", json));
        }
    };
    let trajectory_store =
        ParquetTrajectoryStore::open(repo.join(&config.root).join("trajectories"));
    if let Some(id) = contradicting.as_ref() {
        match trajectory_store.find_by_id(id) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return ExitCode::from(crate::cli_error::refused("TRAJECTORY_NOT_FOUND", "contradicting trajectory does not exist").hint(atip::Hint::text("check --contradicting-trajectory against the recorded trajectories, or omit it")).emit("canon strategies rollback", json));
            }
            Err(error) => {
                return ExitCode::from(
                    crate::read_cause::repo_error(format!(
                        "cannot verify contradicting trajectory: {error}"
                    ))
                    .emit("canon strategies rollback", json),
                );
            }
        }
    }
    let signature = match canon_store::eio::read_to_string(signature_path) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(
                crate::cli_error::refused(
                    crate::read_cause::signature_code(&error),
                    format!("cannot read detached signature: {error}"),
                )
                .hint(atip::Hint::text(
                    "pass --signature <file> pointing at a readable detached SSH signature",
                ))
                .emit("canon strategies rollback", json),
            );
        }
    };
    let approved_at = match crate::timestamp::parse_date_time(approved_at) {
        Ok(value) => value,
        Err(error) => {
            return ExitCode::from(crate::cli_error::failed("STRATEGY_ARGUMENT_INVALID", format!("invalid --approval-at timestamp: {error}")).hint(atip::Hint::text("`canon schema strategies.rollback` lists the accepted arguments and their forms")).emit("canon strategies rollback", json));
        }
    };
    let was_rolled_back = matches!(store.find_by_id(strategy_id), Ok(Some(item)) if item.lifecycle == Some(StrategyLifecycle::RolledBack));
    // A rollback that is not already recorded writes the strategy store and the strategy files: refused before the first write.
    if !was_rolled_back {
        let (strategy_dir, files_dir) = (
            repo.join(&config.root).join("strategies"),
            repo.join(&config.strategies_root),
        );
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[strategy_dir.as_path(), files_dir.as_path()],
            "canon strategies rollback",
            json,
        ) {
            return ExitCode::from(code);
        }
    }
    match rollback_strategy_authenticated(AuthenticatedRollback {
        strategy_store: &store,
        strategy_id: *strategy_id,
        reason,
        actor,
        contradicting_trajectory_id: contradicting,
        git_tier_root: &repo.join(&config.strategies_root),
        signature: &signature,
        approved_at,
    }) {
        Ok(record) => {
            if was_rolled_back {
                crate::json_out::mark_unchanged();
            }
            if json {
                let data = StrategyRollbackReport::from(&record);
                crate::next::finish(
                    &repo,
                    "strategies rollback",
                    &crate::next::Scope::Repo,
                    false,
                    true,
                    &data,
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string(&record).expect("rollback record serializes")
                );
            }
            ExitCode::SUCCESS
        }
        // The signature, the signer and the verifier are judged before anything is recorded (exit 2), each by its own condition; a failure of the
        // record is a failure of the work (exit 1).
        Err(canon_learn::LearnError::InvalidPromotionEvidence(evidence)) => ExitCode::from(
            rollback_refusal(&evidence, reason, actor).emit("canon strategies rollback", json),
        ),
        Err(error) => ExitCode::from(
            crate::cli_error::failed("STRATEGY_ROLLBACK_FAILED", error.to_string())
                .hint(atip::Hint::text(
                    "the message names the cause; fix it and run `canon strategies rollback` again",
                ))
                .emit("canon strategies rollback", json),
        ),
    }
}

/// The next step when the policy or the allowed-signers file it names is wrong, and when the system will not read it.
const POLICY_FIX: &str = "fix `.canon/policy.yaml` and the allowed-signers file it names, then run `canon strategies rollback` again; nothing was recorded";
const POLICY_UNREADABLE: &str = "make `.canon/policy.yaml` and the allowed-signers file it names readable (wait a moment if the system failed the read), then run `canon strategies rollback` again; nothing was recorded";

/// The refusal of a rollback the signature check turned away, by the condition that failed (nothing was recorded in any of them):
/// - a blank `--reason` or `--actor` is `STRATEGY_ARGUMENT_INVALID`, naming the argument;
/// - a policy that names no `approval.allowed_signers` verifier is `STRATEGY_VERIFIER_REQUIRED`;
/// - a policy that cannot be used, or an allowed-signers file that cannot be read, is the config's: `CONFIG_DENIED` when the system refuses
///   the read, `CONFIG_UNAVAILABLE` when a repeat can pass, `CONFIG_INVALID` (reason `POLICY`) otherwise;
/// - an actor the allowed-signers file does not list is `STRATEGY_SIGNER_DENIED`;
/// - an empty signature file is `STRATEGY_SIGNATURE_REQUIRED`;
/// - only a signature that does not verify is `STRATEGY_SIGNATURE_INVALID`.
fn rollback_refusal(
    evidence: &canon_learn::PromotionEvidenceError,
    reason: &str,
    actor: &str,
) -> CliError {
    use canon_learn::PromotionEvidenceError as Evidence;
    let message = evidence.to_string();
    match evidence {
        Evidence::RollbackReasonAndActor => {
            let field = if reason.trim().is_empty() { "--reason" } else if actor.trim().is_empty() { "--actor" } else { "--reason" };
            crate::cli_error::refused("STRATEGY_ARGUMENT_INVALID", message).field(field).hint(atip::Hint::text("pass a non-blank --reason and --actor, then run `canon strategies rollback` again; nothing was recorded"))
        }
        Evidence::NoVerifierConfigured | Evidence::RollbackUnauthenticated => crate::cli_error::refused("STRATEGY_VERIFIER_REQUIRED", message).hint(atip::Hint::text("set `approval: { allowed_signers: <path> }` in .canon/policy.yaml and have the human approve it with `canon policy approve`, then run `canon strategies rollback` again; nothing was recorded")),
        Evidence::AllowedSigners(canon_gate::AllowedSignersError::Read { .. }) | Evidence::AllowedSignersUnreadable(_) => {
            let error = crate::read_cause::config_error(message);
            let hint = if error.code() == "CONFIG_INVALID" { POLICY_FIX } else { POLICY_UNREADABLE };
            let error = if error.code() == "CONFIG_INVALID" { error.reason("POLICY") } else { error };
            error.hint(atip::Hint::text(hint))
        }
        Evidence::AllowedSigners(_) => crate::cli_error::refused("CONFIG_INVALID", message).reason("POLICY").hint(atip::Hint::text(POLICY_FIX)),
        Evidence::RollbackActorNotListed => crate::cli_error::refused("STRATEGY_SIGNER_DENIED", message).hint(atip::Hint::text("pass an --actor the policy's allowed_signers file lists, or have the human add the actor's key to it and approve the policy, then run `canon strategies rollback` again; nothing was recorded")),
        Evidence::RollbackSignatureRequired => crate::cli_error::refused("STRATEGY_SIGNATURE_REQUIRED", message).hint(atip::Hint::text("the --signature-file is empty: sign the rollback's payload with the actor's key and pass the armored signature, then run `canon strategies rollback` again; nothing was recorded")),
        _ => crate::cli_error::refused("STRATEGY_SIGNATURE_INVALID", message).hint(atip::Hint::text("sign the rollback again with a key the policy's allowed_signers lists for the actor, then run `canon strategies rollback` again; nothing was recorded")),
    }
}

/// The one place a refusal is reported, so the real and dry-run paths
/// can never drift in wording.
///
/// `demotion_failure` is the error of the demotion a contradicting
/// trajectory triggered, when that demotion failed: the promotion is still
/// blocked, but the strategy stays active, which a caller must be able to
/// tell apart (`STRATEGY_DEMOTION_FAILED`).
///
/// `demoted` is the strategy the refused run demoted (a contradicting trajectory turned an active strategy off): that is an effect
/// the refusal came after, so the answer is `STRATEGY_INCOMPLETE` (spec 8.3.2) with the refusal as its reason, and its first next step reads
/// what was done. A refusal that changed nothing is exit 2.
fn report_block(
    decision: &PromotionDecision,
    demotion_failure: Option<&str>,
    demoted: Option<StrategyId>,
    json: bool,
) -> ExitCode {
    if let (Some(id), None) = (demoted, demotion_failure) {
        crate::incomplete::read_first(&format!("canon strategies promote {id} --dry-run --json"), "read what the run already did (the strategy was demoted by a contradicting trajectory) before running anything again");
        let error = crate::cli_error::failed("STRATEGY_INCOMPLETE", format!("the strategy was demoted, then the promotion gate blocked it: {}", decision.reason()))
            .reason("STRATEGY_PROMOTION_INVALID").hint(atip::Hint::text("the strategy stays demoted: read it with `canon strategies promote <id> --dry-run`, then record the evidence the gate asks for (`canon ingest-records`)"));
        return ExitCode::from(error.emit("canon strategies promote", json));
    }
    let error = match demotion_failure {
        Some(failure) => crate::cli_error::failed("STRATEGY_DEMOTION_FAILED", format!("blocked by the promotion gate: {}; demoting the strategy after a contradicting trajectory also failed: {failure}", decision.reason())).hint(atip::Hint::text("the strategy is still active; fix the strategy store named above and run `canon strategies promote` again to retry the demotion")),
        None => crate::cli_error::failed("STRATEGY_PROMOTION_INVALID", format!("blocked by the promotion gate: {}", decision.reason())).hint(atip::Hint::text("the gate reads each trajectory's RESOLVED `verdict_record.outcome`, not its raw verdict rows — \
         run `canon ingest-records` to resolve pending trajectories for this regime, then retry.")),
    };
    ExitCode::from(error.emit("canon strategies promote", json))
}

/// Resolves `strategy_id`'s own regime, reads that regime's
/// trajectories, and evaluates the per-role gate `canon.yaml` selects.
///
/// `Ok(None)` means no strategy matched — the caller deliberately lets
/// the downstream `plan_promotion`/`promote_strategy` raise the
/// canonical [`LearnError::UnknownStrategyId`] instead of duplicating
/// that message here.
///
/// Both stores are opened under the SAME `learn.root` the rest of this
/// module (and `crate::artifact_ingest`) resolves, never a second
/// config-reading convention.
fn promotion_decision(
    repo: &Path,
    learn_config: &LearnConfig,
    strategy_store: &dyn StrategyStore,
    strategy_id: &StrategyId,
) -> Result<Option<PromotionDecision>, LearnError> {
    let Some(item) = strategy_store.find_by_id(strategy_id)? else {
        return Ok(None);
    };

    let trajectory_store =
        ParquetTrajectoryStore::open(repo.join(&learn_config.root).join("trajectories"));
    let samples = trajectory_store.query_by_regime_key(&item.regime_key)?;
    let promotion_config = learn_config.promotion_config_for(&item.role);

    // `evaluate_now` is the ONE place canon-learn reads the wall clock
    // for a promotion decision; the trailing-window semantics the
    // occurrence gate wants are exactly "ending now" for a live caller.
    let decision = match promotion_config.mode {
        PromotionMode::Crn => evaluate_now(&CrnPromotionGate, &item.regime_key, &samples),
        PromotionMode::Occurrence => evaluate_now(
            &OccurrencePromotionGate::from_config(promotion_config),
            &item.regime_key,
            &samples,
        ),
    };
    Ok(Some(decision))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_malformed_strategy_id_is_refused_in_its_old_words() {
        parse_strategy_id("nope").unwrap_err();
    }

    /// atip.codesplit.06: each condition the signature check of a rollback fails on is the code of its own condition (the real calls are the test of
    /// `spec030_reads.rs`); an operating-system error that a repeat can pass, which no real call can provoke, is `CONFIG_UNAVAILABLE` (retryable).
    #[test]
    fn atip_codesplit_06_each_condition_of_a_refused_rollback_has_its_own_code() {
        use canon_learn::PromotionEvidenceError as Evidence;
        let code = |evidence: Evidence| {
            let error = rollback_refusal(&evidence, "regressed", "alice");
            (error.code(), error.exit(), error.retryable())
        };
        let eio = || std::io::Error::from_raw_os_error(5);
        assert_eq!(
            code(Evidence::RollbackActorNotListed),
            ("STRATEGY_SIGNER_DENIED", 2, false)
        );
        assert_eq!(
            code(Evidence::RollbackSignatureRequired),
            ("STRATEGY_SIGNATURE_REQUIRED", 2, false)
        );
        assert_eq!(
            code(Evidence::NoVerifierConfigured),
            ("STRATEGY_VERIFIER_REQUIRED", 2, false)
        );
        assert_eq!(
            code(Evidence::RollbackReasonAndActor),
            ("STRATEGY_ARGUMENT_INVALID", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(eio())),
            ("CONFIG_UNAVAILABLE", 2, true)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(
                std::io::Error::from_raw_os_error(13)
            )),
            ("CONFIG_DENIED", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSignersUnreadable(
                std::io::Error::from_raw_os_error(2)
            )),
            ("CONFIG_INVALID", 2, false)
        );
        assert_eq!(
            code(Evidence::AllowedSigners(
                canon_gate::AllowedSignersError::Read {
                    path: "policy.yaml".into(),
                    source: eio()
                }
            )),
            ("CONFIG_UNAVAILABLE", 2, true)
        );
        assert_eq!(
            code(Evidence::AllowedSigners(
                canon_gate::AllowedSignersError::Empty
            )),
            ("CONFIG_INVALID", 2, false)
        );
        let blank = |reason: &str, actor: &str| {
            rollback_refusal(&Evidence::RollbackReasonAndActor, reason, actor)
        };
        assert_eq!(
            (
                blank(" ", "alice").field_pointer(),
                blank("r", " ").field_pointer()
            ),
            (Some("--reason"), Some("--actor"))
        );
    }
}
