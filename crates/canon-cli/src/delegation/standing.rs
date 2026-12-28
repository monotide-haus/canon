//! Where a repository stands for a delegated act: the loaded ledger, the checks of the arguments and the grant of a role.

#[cfg(doc)]
use super::check::check;
use super::policy::{declared_in, Declared, Grant};
use super::{Act, FLAG, KEY};
use crate::cli_error::CliError;
use crate::policy_approval;
use crate::policy_approval::ApprovalState;
use crate::role::Role;
use canon_gate::{GateContext, GateCtx};
use canon_model::files::policy_yaml::ReviewHolds;
use canon_model::paths;
use canon_store::snapshot::Snapshot;
use std::path::Path;

/// The ledger the conditions of [`check`] are read from, loaded as `canon gate check` loads it.
pub fn load_context(repo: &Path) -> Result<GateContext, CliError> {
    let ctx = crate::gate::checked_ctx(repo)?;
    let records = Snapshot::new(&ctx.ledger_root);
    load_over(ctx, records)
}

/// [`load_context`] over `records` of the repository's ledger, for who holds those its questions turn on (#374).
pub(crate) fn load_context_over(repo: &Path, records: Snapshot) -> Result<GateContext, CliError> {
    load_over(crate::gate::checked_ctx(repo)?, records)
}

fn load_over(ctx: GateCtx, records: Snapshot) -> Result<GateContext, CliError> {
    GateContext::load_over(
        ctx,
        records,
        &canon_policy::SchemaRegistry::load(),
        chrono::Utc::now(),
    )
    .map_err(|e| crate::read_cause::config_error(e.to_string()))
}

/// The arguments of `canon briefs approve --delegated` that need no state: an agent role is declared (`--as` or `CANON_ROLE`), the actor
/// (`--actor`, else `CANON_ACTOR`) is named and one word, since both sit in the `Approved:` line's marker, and the approving session
/// (`--session`, else `CANON_SESSION`, else the harness's own, 0.56: [`crate::authors::resolve_session`]) is named, since it is compared with the author records.
pub(crate) fn check_arguments(
    actor: Option<&str>,
    session: Option<&canon_model::SessionId>,
) -> Result<(), CliError> {
    if Role::current(None).is_none() {
        // `CANON_ROLE` holds something that is no role: that is the refusal, as for every other command.
        if let Some(unknown) = crate::role::unknown_env_role() {
            return Err(unknown);
        }
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} approves as the role the policy's delegation names, and no role is declared")).reason("VALIDATOR")
            .field("/delegated").hint(atip::Hint::text("declare the role you act as (`--as <role>` or CANON_ROLE), the `to` of a `delegation:` entry")));
    }
    let actor = actor.unwrap_or_default().trim();
    if actor.is_empty() {
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} names the agent that records the approval: pass --actor <your actor id> (or set {})", crate::relay::ACTOR_ENV)).reason("VALIDATOR").field("/delegated").hint(atip::Hint::text("give the actor id of your unit, as on every record you write")));
    }
    if !crate::relay::is_token(actor) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!("--actor must be one word under {FLAG}"),
        )
        .reason("VALIDATOR")
        .field("/actor")
        .hint(atip::Hint::text(
            "use your unit's actor id, without spaces, parentheses or quotes",
        )));
    }
    crate::authors::resolve_session(session, crate::authors::SessionUse::Approval)?;
    Ok(())
}

/// The `delegation:` of `<repo>/.canon/policy.yaml`: nothing declared when the file is absent or unreadable.
pub fn read(repo: &Path) -> Declared {
    std::fs::read_to_string(repo.join(paths::POLICY_FILE))
        .map_or_else(|_| Declared::default(), |raw| declared_in(&raw))
}

/// Whether a valid entry of the policy at `repo`, approved or not, has `review_holds: later-edits`: a plan review then records
/// which lines about deleting or contacting it read.
pub(crate) fn reviews_may_hold(repo: &Path) -> bool {
    read(repo)
        .grants
        .iter()
        .any(|grant| grant.review_holds == ReviewHolds::LaterEdits)
}

/// Whether a plan review counts for later edits under an entry in force: [`reviews_may_hold`] of the approved policy.
pub(crate) fn reviews_hold(repo: &Path) -> bool {
    reviews_may_hold(repo)
        && matches!(
            policy_approval::approval_state(repo),
            ApprovalState::Approved(_)
        )
}

/// What the policy delegates and whether it stands.
#[derive(Debug, Clone)]
pub struct Standing {
    pub declared: Declared,
    /// The digest of the approved policy, `Some` only while the policy stands approved.
    pub policy_digest: Option<String>,
}

impl Standing {
    pub fn read(repo: &Path) -> Self {
        let declared = read(repo);
        let policy_digest = match policy_approval::approval_state(repo) {
            ApprovalState::Approved(approval) => Some(approval.policy_digest),
            _ => None,
        };
        Self {
            declared,
            policy_digest,
        }
    }

    /// The valid entry that gives `role` the `act`, whether or not the policy is approved.
    pub fn grant_for(&self, role: Role, act: Act) -> Option<&Grant> {
        self.declared
            .grants
            .iter()
            .find(|grant| grant.to == role && grant.act == act)
    }

    /// The valid entries that delegate the approval of a brief.
    pub(crate) fn brief_grants(&self) -> impl Iterator<Item = &Grant> {
        self.declared
            .grants
            .iter()
            .filter(|grant| grant.act == Act::BriefApprove)
    }

    /// Whether any entry has authority now: a valid entry under an approved policy.
    pub fn in_force(&self) -> bool {
        self.policy_digest.is_some() && !self.declared.grants.is_empty()
    }
}

/// `DELEGATION_REQUIRED` with `reason`, for the acts that are not a brief's approval (0.62): nothing is written.
pub fn act_refusal(
    reason: &'static str,
    field: Option<&'static str>,
    message: String,
    hint: String,
) -> CliError {
    let error = crate::cli_error::refused("DELEGATION_REQUIRED", message)
        .reason(reason)
        .hint(atip::Hint::text(hint));
    match field {
        Some(field) => error.field(field),
        None => error,
    }
}

/// The entry `role` holds for `act` (`NO_GRANT` without one): `canon workflows retire` and `canon findings settle` (0.62).
pub fn act_grant(standing: &Standing, role: Role, act: Act) -> Result<&Grant, CliError> {
    standing.grant_for(role, act).ok_or_else(|| {
        act_refusal(
            "NO_GRANT",
            Some("/as"),
            format!(
                "the declared role holds no valid `{}` entry in `{KEY}:` of {}",
                act.as_str(),
                paths::POLICY_FILE
            ),
            format!(
                "the owner writes an entry{} for your role with `acts: [{}]` and `requires: approver-reading` and approves the policy (`canon policy approve`); until then a person decides (--approver <name>), or you relay their answer; `canon status` names invalid entries (DELEGATION_INVALID)",
                crate::served::within(paths::POLICY_FILE),
                act.as_str()
            ),
        )
    })
}

/// The digest of the approved policy (`POLICY_UNAPPROVED` when it does not stand approved).
pub fn approved_digest(standing: &Standing) -> Result<String, CliError> {
    standing.policy_digest.clone().ok_or_else(|| {
        act_refusal(
            "POLICY_UNAPPROVED",
            None,
            format!("{} is not the approved policy (it was never approved, or changed since), so its `{KEY}:` gives no authority", paths::POLICY_FILE),
            "a human reads `delegation:` and runs `canon policy approve --approver <human>`; an entry has no authority while the policy is not the approved one".to_string(),
        )
    })
}

/// The keys of the policy that `canon briefs approve` must not approve with a brief (0.46): `["delegation"]` when the policy declares
/// a `delegation:` (an entry, valid or not, or a key that is not a list) that the last approved policy did not declare, or that is not
/// approved at all. A first approval, an approved policy, and a policy without the key are `None`: only the human's
/// `canon policy approve`, having read the entries, gives them effect.
pub fn held_keys(repo: &Path) -> Option<Vec<String>> {
    let now = read(repo);
    if !now.declares() {
        return None;
    }
    match policy_approval::approval_state(repo) {
        ApprovalState::NoPolicy | ApprovalState::Approved(_) => None,
        ApprovalState::Unapproved | ApprovalState::Unreadable { .. } => Some(vec![KEY.to_string()]),
        ApprovalState::Changed { approval, .. } => {
            let before = crate::code_scopes::approved_bytes(repo, &approval.policy_digest)
                .map(|raw| declared_in(&raw).value);
            (before.as_ref() != Some(&now.value)).then(|| vec![KEY.to_string()])
        }
    }
}
