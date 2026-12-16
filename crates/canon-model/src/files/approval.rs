//! The approval files: `.canon/policy.approval.json` (0.15 D5) and a change's `approval-relay.json` (0.50, #167).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::files::DIGEST_PATTERN;
use crate::ApprovalRelay;

/// `.canon/policy.approval.json`: who approved the policy, and which bytes they approved. Unknown keys are refused on
/// read, like every other authored canon file, so a hand edit that adds a key reads as unreadable rather than as
/// silently approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "canon policy approval (.canon/policy.approval.json)")]
pub struct PolicyApproval {
    /// `sha256:<hex>` over the policy file's exact bytes.
    #[schemars(pattern(DIGEST_PATTERN))]
    pub policy_digest: String,
    /// Who approved the policy.
    #[schemars(length(min = 1))]
    pub approved_by: String,
    /// When, RFC 3339 UTC to the second.
    #[schemars(extend("format" = "date-time"))]
    pub approved_at: String,
    /// The approver's words, `null` when none.
    pub note: Option<String>,
    /// Set when an agent recorded the approval for the human (0.32): its role, actor and the tool the human was asked
    /// with. Absent for the human's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
}

/// One entry of `approval-relay.json`: the reference (`--relay-ref`) of the approval of the brief whose approval
/// digest is `digest`. The file is a list of entries, at most one per digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRelayEntry {
    /// The brief's approval digest the reference belongs to (the `(brief sha256:…)` of its `Approved:` line).
    #[schemars(pattern(DIGEST_PATTERN))]
    pub digest: String,
    /// What the human answered to: a question id, a message link.
    #[serde(rename = "ref")]
    #[schemars(length(min = 1))]
    pub reference: String,
}
