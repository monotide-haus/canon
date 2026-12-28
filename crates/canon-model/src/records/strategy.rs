//! The strategy item record and the approvals that promote or roll it back.

use crate::approval::{DsseEnvelope, RetiredApproval};
use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{RegimeKey, RoleId, TaskId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Durable Ed25519 DSSE promotion approval stored on [`StrategyItem`] (0.58b F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyPromotionApproval {
    pub approver: String,
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// Durable Ed25519 DSSE rollback approval stored on [`StrategyItem`] (0.58b F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyRollbackApproval {
    pub actor: String,
    pub at: DateTime<Utc>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// A written strategy insight (join-spine `regime_key` row: strategy
/// write ↔ retrieval, identical at both ends). S6
/// (`role-strategy-memory`) owns retrieval/promotion policy; this type
/// only carries the join key + content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyItem {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub regime_key: RegimeKey,
    pub role: RoleId,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_task_id: Option<TaskId>,
    /// Strategy identifier when this record carries durable promotion or rollback approval (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_id: Option<String>,
    /// Durable DSSE promotion approval envelope (or retired SSH metadata) (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promotion_approval: Option<StrategyPromotionApproval>,
    /// Durable DSSE rollback approval envelope (or retired SSH metadata) (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<StrategyRollbackApproval>,
}

impl StrategyItem {
    pub fn new(
        envelope: Envelope,
        regime_key: RegimeKey,
        role: RoleId,
        content: impl Into<String>,
        source_task_id: Option<TaskId>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::StrategyItem);
        Self {
            envelope,
            regime_key,
            role,
            content: content.into(),
            source_task_id,
            strategy_id: None,
            promotion_approval: None,
            rollback: None,
        }
    }
}

impl CanonRecord for StrategyItem {
    const KIND: RecordKind = RecordKind::StrategyItem;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(
        strategy_item_round_trips,
        StrategyItem::new(
            envelope(RecordKind::StrategyItem),
            RegimeKey::parse("implementer/canon/join-spine/9c93d024b1a2").unwrap(),
            RoleId::parse("implementer").unwrap(),
            "content",
            None
        )
    );
}
