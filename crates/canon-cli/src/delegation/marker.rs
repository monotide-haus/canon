//! The line a delegated approval leaves in a brief: written, read back and described.

use super::Requires;
use crate::role::Role;
use canon_model::EditsSinceReview;
use schemars::JsonSchema;
use serde::Serialize;

/// `delegated to <role> <actor> under policy <digest> after review <id>` (or `after own reading`), what an `Approved:` line records of a
/// delegation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDelegation {
    /// The policy entry's `approver`: the owner who delegated.
    pub approver: String,
    /// The role the approval was given as.
    pub role: String,
    /// The agent that recorded it.
    pub actor: String,
    /// The session that approves, for the `change_state` record; `None` when read back from an `Approved:` line, which does
    /// not carry it.
    #[serde(skip)]
    pub session: Option<String>,
    /// The digest of the approved policy the entry stood in (`sha256:<hex>`).
    pub policy_digest: String,
    /// What the approval rests on: a clean plan review, or the approver's own reading of the brief (0.61.3).
    pub requires: Requires,
    /// The plan review the approval rests on; absent when it rests on the approver's own reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    /// What changed in the brief between that review and the approval (0.68); absent when the review read the text approved, and
    /// when read back from an `Approved:` line, whose words name the sections.
    #[serde(rename = "editsSinceReview", skip_serializing_if = "Option::is_none")]
    pub edits: Option<EditsSinceReview>,
}

/// The marker of an `Approved:` line.
pub fn marker(delegation: &ApprovalDelegation) -> String {
    format!(
        "(delegated to {} {} under policy {} after {})",
        delegation.role,
        delegation.actor,
        delegation.policy_digest,
        delegation
            .review_id
            .as_ref()
            .map_or_else(|| "own reading".to_string(), |id| format!("review {id}")),
    )
}

/// The delegation an `Approved:` line's value records, `None` for a human's own or relayed line (and for every line written before
/// 0.46). The pair of [`crate::relay::parse_marker`]; the two markers never share a line.
pub fn parse_marker(line: &str) -> Option<ApprovalDelegation> {
    let line = line.trim_end();
    let without_digest = match line.rsplit_once("(brief ") {
        Some((head, digest)) if digest.ends_with(')') => head.trim_end(),
        _ => line,
    };
    let without_digest =
        crate::brief::split_tree_marker(without_digest).map_or(without_digest, |(head, _)| head);
    let inner = without_digest.strip_suffix(')')?;
    let (head, delegated) = inner.rsplit_once("(delegated to ")?;
    let mut words = delegated.split(' ');
    let (role, actor, under, policy, digest, after, what, id) = (
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
    );
    let (requires, review_id) = match (what, id) {
        ("review", id) => (Requires::CleanPlanReview, Some(id.to_string())),
        ("own", "reading") => (Requires::ApproverReading, None),
        _ => return None,
    };
    if (under, policy, after) != ("under", "policy", "after")
        || words.next().is_some()
        || ![role, actor, digest, id]
            .into_iter()
            .all(crate::relay::is_token)
        || Role::parse(role).is_none()
        || !digest.starts_with("sha256:")
    {
        return None;
    }
    let (names, _) = head.split_once(" — ")?;
    // `<approver> <when> (approval)` since 0.58, `<approver> <when>` before.
    let names = names.strip_suffix(" (approval)").unwrap_or(names);
    let (approver, _) = names.rsplit_once(' ')?;
    Some(ApprovalDelegation {
        approver: approver.trim().to_string(),
        role: role.to_string(),
        actor: actor.to_string(),
        session: None,
        policy_digest: digest.to_string(),
        requires,
        review_id,
        edits: None,
    })
}

/// The text of the delegation for a human reading a status line.
pub fn describe(delegation: &ApprovalDelegation) -> String {
    let edited = delegation
        .edits
        .as_ref()
        .map_or_default(|edits| format!(", edited since: {edits}"));
    format!(
        "delegated by {} to {} `{}` after {}{edited}",
        delegation.approver,
        delegation.role,
        delegation.actor,
        delegation.review_id.as_ref().map_or_else(
            || "its own reading of the brief".to_string(),
            |id| format!("plan review {id}")
        ),
    )
}
