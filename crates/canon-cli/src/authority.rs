//! 0.58a F1 authority resolution for records written by `canon-cli`.
//!
//! Precedence (brief F1):
//! 1. `decision:<source>` / `decision:direct` (F2 decision commands only)
//! 2. `delegation:sha256:<hex>#<role>` (under an approved policy's `delegation:` entry)
//! 3. `policy:sha256:<hex>` (when `.canon/policy.approval.json` matches `.canon/policy.yaml`)
//! 4. `unapproved-policy` (when no approved policy matches `.canon/policy.yaml`)

use std::path::Path;

use canon_model::{
    decision_authority, delegation_authority, policy_authority, UNAPPROVED_POLICY_AUTHORITY,
};

use crate::policy_approval::{approval_state, ApprovalState};

/// Resolve the policy authority string in force at `repo`:
/// `policy:sha256:<hex>` when `.canon/policy.approval.json` matches `.canon/policy.yaml`,
/// otherwise `unapproved-policy`.
pub fn for_policy(repo: &Path) -> String {
    match approval_state(repo) {
        ApprovalState::Approved(approval) => policy_authority(&approval.policy_digest),
        _ => UNAPPROVED_POLICY_AUTHORITY.to_string(),
    }
}

/// Resolve a delegation authority string under an approved policy.
pub fn for_delegation(policy_digest: &str, role: &str) -> String {
    delegation_authority(policy_digest, role)
}

/// Resolve a decision authority string: `decision:<source>` when relayed, `decision:direct` when direct.
pub fn for_decision(relay_source: Option<&str>) -> String {
    decision_authority(relay_source)
}
