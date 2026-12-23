//! `canon strategies` — the clap tree of the group.

use canon_learn::StrategyId;
use clap::{Args, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Subcommand)]
pub enum StrategyCommand {
    /// Promote a strategy after paired evaluation and signed approval
    Promote(StrategyPromoteArgs),
    /// The unsigned approval payload bytes an external signer signs (a read: identical arguments give identical bytes)
    ApprovalPayload(StrategyApprovalPayloadArgs),
    /// Disable an active strategy with durable rollback provenance
    Rollback(StrategyRollbackArgs),
}

#[derive(Debug, Args)]
pub struct StrategyPromoteArgs {
    /// The StrategyId (ULID) to promote, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID", value_parser = crate::learn::parse_strategy_id)]
    pub strategy_id: StrategyId,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    /// Evaluation bundle produced by the honest promotion adapter
    #[arg(long, value_name = "FILE")]
    pub evaluation: Option<PathBuf>,
    /// Approval JSON containing the Ed25519 detached signature
    #[arg(long, value_name = "FILE")]
    pub approval: Option<PathBuf>,
    /// Detached Ed25519 signature file to attach to the approval JSON (64 raw bytes or standard base64)
    #[arg(long, value_name = "FILE")]
    pub signature_file: Option<PathBuf>,
    /// Optional idempotency key for the `digital signature validation` preservation event
    #[arg(long, value_name = "KEY", value_parser = crate::cli::trimmed)]
    pub idempotency_key: Option<String>,
    #[command(flatten)]
    pub dry_run: crate::cli::DryRunArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct StrategyApprovalPayloadArgs {
    /// The StrategyId (ULID) whose approval payload to print, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID", value_parser = crate::learn::parse_strategy_id)]
    pub strategy_id: StrategyId,
    /// The paired evaluation bundle the promotion approval is for (required unless --rollback)
    #[arg(long, value_name = "FILE")]
    pub evaluation: Option<PathBuf>,
    /// Print the strategy rollback DSSE payload instead of the promotion payload (requires --reason)
    #[arg(long)]
    pub rollback: bool,
    /// Rollback reason text whose sha256 digest is signed into the rollback statement (with --rollback)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// Who approves (the human whose Ed25519 signature the payload is for)
    #[arg(long, value_name = "NAME", value_parser = crate::cli::trimmed)]
    pub approver: String,
    /// The approval time that is signed into the payload: an RFC 3339 date-time (`2030-01-01T10:00:00Z`; a date alone is refused). Fix it once and give the same value to the signature and to `strategies promote`/`strategies rollback`
    #[arg(long, value_name = "TIMESTAMP", value_parser = canon_model::timestamp::shape_only_date_time)]
    pub approval_at: chrono::DateTime<chrono::Utc>,
    /// Signing meaning recorded in the DSSE statement (default: `approval`)
    #[arg(long, default_value = "approval", value_name = "MEANING", value_parser = crate::cli::trimmed)]
    pub meaning: String,
    /// Ed25519 SPKI DER key fingerprint (`sha256:<hex>`); inferred from `approval.allowed_signers` when omitted
    #[arg(long, value_name = "SHA256", value_parser = crate::cli::trimmed)]
    pub fingerprint: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct StrategyRollbackArgs {
    /// The StrategyId (ULID) to roll back, or 8 or more digits of its short number
    #[arg(id = "id", value_name = "ID", value_parser = crate::learn::parse_strategy_id)]
    pub strategy_id: StrategyId,
    /// Why the strategy is rolled back (signed: `strategy:<id>:rollback:<sha256(reason)>`)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: String,
    /// The approver; must be a policy-pinned approver
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// Detached Ed25519 signature file over the rollback DSSE PAE bytes (64 raw bytes or standard base64)
    #[arg(long, value_name = "FILE")]
    pub signature_file: PathBuf,
    /// When the approver signed: an RFC 3339 date-time (`2030-01-01T10:00:00Z`; a date alone is refused), the value the signature was made over
    #[arg(long, value_name = "TIMESTAMP")]
    pub approval_at: String,
    /// Signing meaning verified inside the DSSE statement (default: `approval`)
    #[arg(long, default_value = "approval", value_name = "MEANING", value_parser = crate::cli::trimmed)]
    pub meaning: String,
    /// Optional Ed25519 SPKI DER key fingerprint (`sha256:<hex>`); inferred from `approval.allowed_signers` when omitted
    #[arg(long, value_name = "SHA256", value_parser = crate::cli::trimmed)]
    pub fingerprint: Option<String>,
    /// Optional idempotency key for the `digital signature validation` preservation event
    #[arg(long, value_name = "KEY", value_parser = crate::cli::trimmed)]
    pub idempotency_key: Option<String>,
    /// A trajectory that contradicts the strategy (must exist in the trajectory store)
    #[arg(long = "contradicting-trajectory", value_name = "TRAJECTORY_ID")]
    pub contradicting_trajectory_id: Option<String>,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}
