//! The approval files: `.canon/policy.approval.json` (0.15 D5) and a change's `approval-relay.json` (0.50, #167).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::files::lint::LevelAndOptions;
use crate::files::policy_yaml::FlatOrCel;
use crate::files::DIGEST_PATTERN;
use crate::{ApprovalMeaning, ApprovalRelay, QuotedFrom};

/// `.canon/policy.approval.json`: who approved the policy, and which bytes they approved.
/// Format 2 (0.58a F2) carries `format: 2`, `meaning: approval`, and when relayed
/// `on_behalf_of` and `quoted_from`. Files without `format` read as 0.57 wrote them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "canon policy approval (.canon/policy.approval.json)")]
pub struct PolicyApproval {
    /// File format version (`2` for 0.58a writes; absent on pre-0.58a files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    /// `sha256:<hex>` over the policy file's exact bytes.
    #[schemars(pattern(DIGEST_PATTERN))]
    pub policy_digest: String,
    /// Who approved the policy.
    #[schemars(length(min = 1))]
    pub approved_by: String,
    /// When, RFC 3339 UTC to the second.
    #[schemars(extend("format" = "date-time"))]
    pub approved_at: String,
    /// What the approver meant by recording this approval (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<ApprovalMeaning>,
    /// The approver's words, `null` when none.
    pub note: Option<String>,
    /// Set when an agent recorded the approval for the human (0.32): its role, actor and the tool the human was asked
    /// with. Absent for the human's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Human principal on whose behalf an agent relayed this approval (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// Source and verbatim quote for a relayed approval (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// Unified operation journal ULID linking this approval to its `policy assignment` `preservation_event` (0.58b F6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// What the approved policies asked over time (0.73), the earliest step first: a record is judged by what was approved
    /// when it was written. Absent while no approval had a `lint` section or a changed `risk_routing` to keep; a `null`
    /// breaks the schema, so a history somebody blanked never reads as one that was not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<PolicyHistoryStep>")]
    pub history: Option<Vec<PolicyHistoryStep>>,
}

/// One step of `history`: only what an approval changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolicyHistoryStep {
    /// Since when it holds, RFC 3339 UTC to the second: the time of the approval, or `1970-01-01T00:00:00Z` for what held
    /// from the beginning.
    #[schemars(extend("format" = "date-time"))]
    pub at: String,
    /// Each rule that changed, with every option; `null` for one the policy no longer writes, which has its default again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rules: BTreeMap<String, Option<LevelAndOptions>>,
    /// `lint.exclude_lanes`, whole, when it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<String>")]
    pub exclude_lanes: Option<Vec<String>>,
    /// `risk_routing`, whole, when it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "BTreeMap<String, FlatOrCel<bool>>")]
    pub risk_routing: Option<BTreeMap<String, serde_json::Value>>,
}

/// Legacy 0.57 entry of `approval-relay.json`: `{digest, ref}` with no `format` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRelayEntryV1 {
    /// The brief's approval digest the reference belongs to (the `(brief sha256:…)` of its `Approved:` line).
    #[schemars(pattern(DIGEST_PATTERN))]
    pub digest: String,
    /// What the human answered to: a question id, a message link. Source only; never presented as a quote.
    #[serde(rename = "ref")]
    #[schemars(length(min = 1))]
    pub reference: String,
}

/// 0.58a format-2 entry of `approval-relay.json`, keyed by `(digest, approved_at)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRelayEntryV2 {
    /// Format version (`2`).
    pub format: u32,
    /// The brief's approval digest (`sha256:<hex>`).
    #[schemars(pattern(DIGEST_PATTERN))]
    pub digest: String,
    /// The UTC timestamp on the corresponding `Approved:` line.
    #[schemars(extend("format" = "date-time"))]
    pub approved_at: String,
    /// The human on whose behalf the approval was relayed.
    #[schemars(length(min = 1))]
    pub on_behalf_of: String,
    /// Verbatim source and words of the human's approval.
    pub quoted_from: QuotedFrom,
}

/// One entry of `approval-relay.json`: either a 0.58a format-2 entry (`{format: 2, digest, approved_at,
/// on_behalf_of, quoted_from}`) or a legacy 0.57 entry (`{digest, ref}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ApprovalRelayEntry {
    V2(ApprovalRelayEntryV2),
    V1(ApprovalRelayEntryV1),
}

impl ApprovalRelayEntry {
    pub fn digest(&self) -> &str {
        match self {
            ApprovalRelayEntry::V2(e) => &e.digest,
            ApprovalRelayEntry::V1(e) => &e.digest,
        }
    }

    pub fn reference(&self) -> &str {
        match self {
            ApprovalRelayEntry::V2(e) => &e.quoted_from.source,
            ApprovalRelayEntry::V1(e) => &e.reference,
        }
    }

    pub fn approved_at(&self) -> Option<&str> {
        match self {
            ApprovalRelayEntry::V2(e) => Some(&e.approved_at),
            ApprovalRelayEntry::V1(_) => None,
        }
    }
}
