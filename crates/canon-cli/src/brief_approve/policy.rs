//! Whether one approval also approves the policy: kept, co-approved or held back, and what the output says of it.

use std::path::Path;

use crate::cli_error::CliError;
use crate::policy_approval::ApprovalState;

/// What a call does about the policy approval, decided once from [`crate::policy_approval::approval_state`] (0.61 #324): an approval of
/// the current policy digest is kept as it is, a policy with no approval or one of another digest is approved with the brief, and an
/// approval file that does not read refuses every id of a direct or relayed call. The same plan drives the write pre-check
/// ([`check_one`](crate::brief_approve::check::check_one)) and the journal targets ([`write_one`](crate::brief_approve::write::write_one)).
#[derive(Debug, Clone, Default)]
pub(crate) struct PolicyPlan {
    /// The policy is approved after the call, kept or written (`policyApproved`).
    pub(crate) approved: bool,
    /// The call writes the policy approval with the brief's: the policy was never approved.
    pub(crate) co_approve: bool,
    /// The policy changed since its approval, so it needs its own.
    pub(crate) changed: bool,
    /// The policy keys that keep the call from approving the policy ([`held_note`]).
    pub(crate) held: Option<Vec<String>>,
    /// The refusal of an approval file that does not read ([`crate::policy_approval::unreadable_refusal`]).
    pub(crate) unreadable: Option<CliError>,
}

/// What the call does about the policy approval ([`PolicyPlan`]). An approval file that does not read refuses every call, delegated or
/// not (0.61.6). Otherwise a delegated call records none (0.46): its delegation check refuses an unapproved or changed policy. For the
/// rest: an approval of the current digest is kept; a policy that changed since its approval is never approved by the approval of a brief,
/// because the person answered for the brief and the gate grades by the policy; a policy that was never approved is approved with the brief,
/// unless its `code_scopes` (0.38), `delegation` (0.46) or `advisory` (0.62) keys hold that back, so that an agent cannot widen the scopes,
/// write itself a delegation or turn the checks into warnings with its first brief approval, or unless the call is a click on the server's
/// web page, which shows the brief and no policy.
pub(crate) fn policy_plan(repo: &Path, delegated: bool) -> PolicyPlan {
    let state = crate::policy_approval::approval_state(repo);
    if delegated && !matches!(state, ApprovalState::Unreadable { .. }) {
        return PolicyPlan::default();
    }
    let changed = matches!(state, ApprovalState::Changed { .. });
    let co_approve = match state {
        ApprovalState::Unreadable { detail } => {
            return PolicyPlan {
                unreadable: Some(crate::policy_approval::unreadable_refusal(
                    &detail,
                    "canon briefs approve",
                )),
                ..PolicyPlan::default()
            };
        }
        ApprovalState::NoPolicy | ApprovalState::Changed { .. } => None,
        ApprovalState::Approved(_) => Some(false),
        ApprovalState::Unapproved => Some(true),
    };
    if co_approve == Some(true) && crate::served::by_click() {
        return PolicyPlan::default();
    }
    let mut held: Vec<String> =
        crate::code_scopes::changed_since_approval(repo).unwrap_or_default();
    held.extend(crate::delegation::held_keys(repo).unwrap_or_default());
    held.extend(crate::advisory::held_key(repo).map(str::to_string));
    if !held.is_empty() {
        held.sort();
        held.dedup();
        return PolicyPlan {
            held: Some(held),
            changed,
            ..PolicyPlan::default()
        };
    }
    PolicyPlan {
        approved: co_approve.is_some(),
        co_approve: co_approve == Some(true),
        changed,
        ..PolicyPlan::default()
    }
}

/// The command that approves the policy, in the form whoever reads the answer can run: an agent that relays a human's answer
/// records that answer, a person approves in their own name.
pub(crate) fn policy_command(relayed: bool) -> &'static str {
    if relayed {
        "canon policy approve --approver <human> --note \"<their words>\" --relayed-via <tool> --relay-ref <source> --actor <your actor id>"
    } else {
        "canon policy approve --approver <human> --note \"<words>\""
    }
}

/// What the output says when the policy approval was held back ([`policy_plan`]).
pub(crate) fn held_note(keys: &[String], relayed: bool) -> String {
    let named = keys
        .iter()
        .map(|k| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "; the policy needs its own approval: its `code_scopes`, `delegation` or `advisory` differs from the last approved policy ({named}), so it stays unapproved until a human reads it and `{}` records the approval",
        policy_command(relayed)
    )
}

/// What the output says of a policy that changed since its approval.
pub(crate) fn changed_note(relayed: bool) -> String {
    format!(
        "; the policy needs its own approval: it changed since it was approved, so the gate stays closed until a human reads it and `{}` records the approval",
        policy_command(relayed)
    )
}
