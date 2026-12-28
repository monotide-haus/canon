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

use canon_learn::StrategyStore;
use canon_learn::TrajectoryStore;
mod approval_payload;
mod rollback;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
pub use approval_payload::{
    run_approval_payload, run_approval_payload_with_options, StrategyApprovalPayloadReport,
    StrategyApprovalPayloadRequest, StrategyApprovalStatement,
};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use canon_gate::ApprovalError;
use canon_learn::{
    demote_strategy, evaluate_now, plan_promotion, plan_promotion_approved, promote_strategy,
    CrnPromotionGate, DemotionPolicy, LearnConfig, LearnError, OccurrencePromotionGate,
    ParquetStrategyStore, ParquetTrajectoryStore, Promotion, PromotionApproval, PromotionDecision,
    PromotionEvaluation, StrategyId, StrategyLifecycle,
};
use canon_model::files::canon_yaml::PromotionMode;
use canon_model::{
    Actor, Envelope, PreservationEvent, PreservationEventType, PreservationObject,
    PreservationOutcome, RecordKind, RoleId, StrategyItem as LedgerStrategyItem,
    StrategyPromotionApproval,
};
use canon_store::storage::LEDGER_ROOT;
use chrono::Utc;
pub use rollback::{run_rollback, RollbackRequest, StrategyRollbackReport};
use schemars::JsonSchema;
use serde::Serialize;
use std::path::Path;
use std::process::ExitCode;

/// clap `value_parser` for the positional `<strategy_id>` — a ULID
/// ([`canon_learn::StrategyId::parse`]); a malformed id is a clap usage
/// error (exit `2`), never reaching [`run_promote`].
pub fn parse_strategy_id(s: &str) -> Result<StrategyId, LearnError> {
    StrategyId::parse(s)
}

/// `canon strategies promote <strategy_id> [--repo <dir>] [--dry-run]`.
pub fn run_promote(repo: &Path, strategy_id: &StrategyId, dry_run: bool, json: bool) -> ExitCode {
    run_promote_with_options(repo, strategy_id, dry_run, None, None, None, None, json)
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
    run_promote_with_options(
        repo,
        strategy_id,
        dry_run,
        evaluation_path,
        approval_path,
        signature_path,
        None,
        json,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "CLI strategy promotion entry carries evaluation, approval, signature, and idempotency options"
)]
pub fn run_promote_with_options(
    repo: &Path,
    strategy_id: &StrategyId,
    dry_run: bool,
    evaluation_path: Option<&Path>,
    approval_path: Option<&Path>,
    signature_path: Option<&Path>,
    idempotency_key: Option<&str>,
    json: bool,
) -> ExitCode {
    let repo = resolve_repo_root(repo);
    if !dry_run {
        if let Err(err) = crate::op_journal::reconcile_ops(&repo) {
            return ExitCode::from(err.into_cli_error().emit("canon strategies promote", json));
        }
        if let Some(key) = idempotency_key {
            if crate::op_journal::find_by_idempotency_key(&repo, key).is_some() {
                crate::json_out::mark_unchanged();
                crate::say!(
                    json,
                    "unchanged: idempotency key `{key}` already recorded; nothing written"
                );
                if json {
                    crate::json_out::data(
                        "strategies promote",
                        &StrategyPromoteReport {
                            strategy_id: strategy_id.to_string(),
                            path: String::new(),
                            dry_run: false,
                            advisories: Vec::new(),
                        },
                    );
                }
                return ExitCode::SUCCESS;
            }
        }
    }
    let canon_yaml_text = std::fs::read_to_string(repo.join("canon.yaml")).unwrap_or_default();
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
            let evaluation: PromotionEvaluation = match read_json(&repo, eval) {
                Ok(value) => value,
                Err(error) => {
                    return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid evaluation: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies promote", json));
                }
            };
            let mut approval: PromotionApproval = match read_json(&repo, approval) {
                Ok(value) => value,
                Err(error) => {
                    return ExitCode::from(crate::cli_error::failed("STRATEGY_FILE_INVALID", format!("invalid approval: {error}")).hint(atip::Hint::text("fix the JSON file the message names (`canon schema strategies.promote` documents the inputs), then run the command again")).emit("canon strategies promote", json));
                }
            };
            if let Some(signature) = signature_path {
                match read_signature(&repo, signature) {
                    Ok(bytes) => {
                        let sig_str = match String::from_utf8(bytes.clone()) {
                            Ok(s) => s,
                            Err(_) => BASE64_STANDARD.encode(&bytes),
                        };
                        approval.signature = Some(sig_str);
                        approval
                            .signer_key
                            .get_or_insert_with(|| approval.approver_identity.clone());
                        approval.integrity_digest = approval.recomputed_integrity_digest();
                    }
                    Err(error) => {
                        return ExitCode::from(crate::cli_error::refused(crate::read_cause::signature_code(&error), format!("cannot read detached signature: {error}")).hint(atip::Hint::text("pass --signature-file <file> pointing at a readable 64-byte raw or base64 Ed25519 signature")).emit("canon strategies promote", json));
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
    let mut planned_before_lifecycle: Option<StrategyLifecycle> = None;
    let outcome = if dry_run || already {
        plan_promotion(&strategy_store, strategy_id, &git_tier_root)
    } else if let Some((evaluation, approval)) = evidence.as_ref() {
        // F6 Steps 0–3: verify DSSE signature & plan markdown WITHOUT writing disk or parquet yet!
        plan_promotion_approved(
            &repo,
            &strategy_store,
            strategy_id,
            &git_tier_root,
            evaluation,
            approval,
        )
        .map(|(promo, before_lc)| {
            planned_before_lifecycle = Some(before_lc);
            promo
        })
    } else {
        promote_strategy(&strategy_store, strategy_id, &git_tier_root)
    };

    match outcome {
        Ok(Promotion {
            path,
            warnings,
            rendered,
            envelope,
        }) => {
            if !dry_run && !already {
                if let (Some((evaluation, approval)), Some(dsse_env)) =
                    (evidence.as_ref(), envelope.as_ref())
                {
                    let before_lc =
                        planned_before_lifecycle.unwrap_or(StrategyLifecycle::Quarantined);
                    let item = match strategy_store.find_by_id(strategy_id) {
                        Ok(Some(item)) => item,
                        Ok(None) => {
                            return ExitCode::from(
                                crate::cli_error::failed(
                                    "WRITE_FAILED",
                                    format!("strategy `{strategy_id}` disappeared before journal staging"),
                                )
                                .emit("canon strategies promote", json),
                            );
                        }
                        Err(err) => {
                            return ExitCode::from(
                                crate::read_cause::repo_error(err.to_string())
                                    .emit("canon strategies promote", json),
                            );
                        }
                    };
                    let op_id = crate::op_journal::new_operation_id();
                    let mut ledger_item = LedgerStrategyItem::new(
                        Envelope::current(
                            RecordKind::StrategyItem,
                            Utc::now(),
                            Actor::new(
                                &approval.approver_identity,
                                RoleId::parse("human").expect("human role"),
                            ),
                        ),
                        item.regime_key.clone(),
                        item.role.clone(),
                        item.content,
                        None,
                    );
                    ledger_item.envelope.authority = Some(crate::authority::for_decision(None));
                    ledger_item.strategy_id = Some(strategy_id.to_string());
                    ledger_item.promotion_approval = Some(StrategyPromotionApproval {
                        approver: approval.approver_identity.clone(),
                        at: approval.approved_at,
                        evaluation_digest: Some(evaluation.digest()),
                        envelope: Some(dsse_env.clone()),
                        retired: None,
                        operation_id: Some(op_id.clone()),
                    });
                    let mut item_body = match serde_json::to_value(&ledger_item) {
                        Ok(v) => v,
                        Err(err) => {
                            return ExitCode::from(
                                crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                    .emit("canon strategies promote", json),
                            );
                        }
                    };
                    if let Err(err) =
                        canon_store::seal_record(RecordKind::StrategyItem, &mut item_body)
                    {
                        return ExitCode::from(
                            crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                .emit("canon strategies promote", json),
                        );
                    }
                    let item_digest = item_body["digest"].as_str().unwrap_or_default().to_string();
                    let name = match canon_store::partition::resolve_name(
                        RecordKind::StrategyItem,
                        &item_body,
                    ) {
                        Ok(n) => n,
                        Err(err) => {
                            return ExitCode::from(
                                crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                    .emit("canon strategies promote", json),
                            );
                        }
                    };
                    let ledger_rel = format!(
                        "{LEDGER_ROOT}/kind={}/{}_{}.json",
                        RecordKind::StrategyItem.as_str(),
                        name.key,
                        name.digest
                    );
                    let mut item_bytes = match serde_json::to_vec_pretty(&item_body) {
                        Ok(b) => b,
                        Err(err) => {
                            return ExitCode::from(
                                crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                    .emit("canon strategies promote", json),
                            );
                        }
                    };
                    item_bytes.push(b'\n');
                    let md_rel = path
                        .strip_prefix(&repo)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let strategies_root_rel = repo
                        .join(&learn_config.root)
                        .join("strategies")
                        .strip_prefix(&repo)
                        .unwrap_or(Path::new(".canon/learn/strategies"))
                        .to_string_lossy()
                        .replace('\\', "/");
                    let mut ev_env = Envelope::current(
                        RecordKind::PreservationEvent,
                        Utc::now(),
                        Actor::new(
                            &approval.approver_identity,
                            RoleId::parse("human").expect("human role"),
                        ),
                    );
                    ev_env.authority = Some(crate::authority::for_decision(None));
                    let mut pres = PreservationEvent::new(
                        ev_env,
                        PreservationEventType::DigitalSignatureValidation,
                        PreservationOutcome::Success,
                        format!(
                            "validated Ed25519 DSSE strategy promotion by `{}` for `{strategy_id}`",
                            approval.approver_identity
                        ),
                        vec![PreservationObject {
                            r#ref: ledger_rel.clone(),
                            digest: item_digest,
                        }],
                        op_id.clone(),
                    );
                    pres.idempotency_key = idempotency_key.map(str::to_string);
                    let ledger_target =
                        match crate::op_journal::OpTarget::file(&repo, ledger_rel, &item_bytes) {
                            Ok(t) => t,
                            Err(err) => {
                                return ExitCode::from(
                                    crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                        .emit("canon strategies promote", json),
                                );
                            }
                        };
                    let md_target =
                        match crate::op_journal::OpTarget::file(&repo, md_rel, rendered.as_bytes())
                        {
                            Ok(t) => t,
                            Err(err) => {
                                return ExitCode::from(
                                    crate::cli_error::failed("WRITE_FAILED", err.to_string())
                                        .emit("canon strategies promote", json),
                                );
                            }
                        };
                    let targets = vec![
                        ledger_target,
                        md_target,
                        crate::op_journal::OpTarget::strategy_lifecycle(
                            strategies_root_rel,
                            strategy_id,
                            before_lc,
                            StrategyLifecycle::Active,
                        ),
                    ];
                    let journal = match crate::op_journal::OpJournal::new(
                        op_id,
                        "strategies promote",
                        idempotency_key.map(str::to_string),
                        targets,
                        Some(&pres),
                    ) {
                        Ok(j) => j,
                        Err(err) => {
                            return ExitCode::from(
                                err.into_cli_error().emit("canon strategies promote", json),
                            );
                        }
                    };
                    if let Err(err) = crate::op_journal::execute_op(&repo, &journal) {
                        return ExitCode::from(
                            err.into_cli_error().emit("canon strategies promote", json),
                        );
                    }
                }
            }
            for warning in &warnings {
                crate::human_err!("canon strategies promote: advisory: {warning}");
            }
            // On a server the line ends at the strategy: the caller has no file of it.
            let at = |word: &str| {
                if crate::served::served() {
                    String::new()
                } else {
                    format!("{word}{}", path.display())
                }
            };
            if dry_run {
                crate::say!(json, "[dry-run] would promote {strategy_id}{}", at(" -> "));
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
                    "unchanged: {strategy_id} is already promoted{}; nothing written",
                    at(" at ")
                );
            } else {
                crate::say!(json, "promoted {strategy_id}{}", at(" -> "));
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
        Err(canon_learn::LearnError::InvalidPromotionEvidence(evidence)) => {
            ExitCode::from(promotion_refusal(&evidence).emit("canon strategies promote", json))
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

fn read_json<T: serde::de::DeserializeOwned>(repo: &Path, path: &Path) -> Result<T, String> {
    crate::served::sent(repo, path).map_err(|error| error.to_string())?;
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

fn read_signature(repo: &Path, path: &Path) -> std::io::Result<Vec<u8>> {
    crate::served::sent(repo, path)?;
    canon_store::eio::read(path)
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

fn policy_fix() -> String {
    format!("fix {} and the allowed-signers file it names, then run the command again; nothing was recorded", crate::served::place("`.canon/policy.yaml`", canon_model::paths::POLICY_FILE))
}

const POLICY_UNREADABLE: &str = "make `.canon/policy.yaml` and the allowed-signers file it names readable (wait a moment if the system failed the read), then run the command again; nothing was recorded";

/// Map `PromotionEvidenceError` from `promote_strategy_approved` onto exact F5 refusal codes/reasons.
fn promotion_refusal(evidence: &canon_learn::PromotionEvidenceError) -> CliError {
    use canon_learn::PromotionEvidenceError as Evidence;
    let message = evidence.to_string();
    match evidence {
        Evidence::NoVerifierConfigured => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
                .reason("VERIFIER_REQUIRED")
                .hint(atip::Hint::text(format!(
                    "set `approval: {{ allowed_signers: <path> }}` in {} and approve the policy",
                    crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                )))
        }
        Evidence::AllowedSigners(canon_gate::AllowedSignersError::Read { .. })
        | Evidence::AllowedSignersUnreadable(_)
        | Evidence::Signature(ApprovalError::AllowedSignersUnreadable(_)) => {
            let error = crate::read_cause::config_error(message);
            let hint = if error.code() == "CONFIG_INVALID" {
                policy_fix()
            } else {
                crate::served::operators(POLICY_UNREADABLE).into_owned()
            };
            let error = if error.code() == "CONFIG_INVALID" {
                error.reason("POLICY")
            } else {
                error
            };
            error.hint(atip::Hint::text(hint))
        }
        Evidence::AllowedSigners(_)
        | Evidence::Signature(ApprovalError::AllowedSignersInvalid(_)) => {
            crate::cli_error::refused("CONFIG_INVALID", message)
                .reason("POLICY")
                .hint(atip::Hint::text(policy_fix()))
        }
        Evidence::ApprovalSignatureRequired
        | Evidence::ApprovalSignatureMissing
        | Evidence::Signature(ApprovalError::SignatureRequired) => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
                .reason("SIGNATURE_REQUIRED")
        }
        Evidence::Signature(ApprovalError::SshSignatureRetired) => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
                .reason("SSH_SIGNATURE_RETIRED")
        }
        Evidence::Signature(ApprovalError::SignatureMalformed) => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
                .reason("SIGNATURE_MALFORMED")
        }
        Evidence::Signature(ApprovalError::SignerDenied { .. }) => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message).reason("SIGNER_DENIED")
        }
        Evidence::Signature(ApprovalError::MeaningNotAuthorizing { .. }) => {
            crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
                .reason("MEANING_NOT_AUTHORIZING")
        }
        Evidence::Signature(_) => crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message)
            .reason("SIGNATURE_INVALID"),
        _ => crate::cli_error::refused("STRATEGY_PROMOTION_INVALID", message),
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
}
