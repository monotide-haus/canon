//! Who decides a previewed write that a person takes unless the owner delegated it (0.62): `canon workflows retire` and
//! `canon findings settle`. A person decides in their own shell, an agent records their relayed answer ([`crate::relay`]),
//! or a role decides under a `delegation:` entry ([`crate::delegation`]).

use std::path::Path;

use canon_model::{ActDelegation, Actor, ApprovalRelay, QuotedFrom, RoleId, SessionId};

use crate::cli_error::CliError;
use crate::delegation::Grant;
use crate::role::Role;

/// The arguments that say who decides, as both commands take them.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub approver: Option<&'a str>,
    pub relayed_via: Option<&'a str>,
    pub relay_ref: Option<&'a str>,
    pub actor: Option<&'a str>,
    pub session: Option<&'a SessionId>,
    pub delegated: bool,
}

/// What a record says of who decided, and the envelope it is written under.
#[derive(Debug, Clone)]
pub struct Decision {
    /// The person who decided, or the owner who delegated.
    pub approver: String,
    pub relay: Option<ApprovalRelay>,
    pub quoted_from: Option<QuotedFrom>,
    pub delegation: Option<ActDelegation>,
    /// The writer.
    pub actor: Actor,
    pub authority: String,
}

/// Who asks to decide, as far as the arguments tell. A person's decision is complete; a delegate's is not before the
/// command read its conditions ([`Delegate::decide`]).
#[derive(Debug)]
pub enum Asked {
    Person(Box<Decision>),
    Delegate(Delegate),
}

/// The role, actor and session of a `--delegated` call.
#[derive(Debug)]
pub struct Delegate {
    pub role: Role,
    pub actor: String,
    pub(crate) session: crate::authors::Session,
}

impl Delegate {
    /// The decision under `grant` of the approved policy `policy_digest`.
    pub fn decide(self, grant: &Grant, policy_digest: String) -> Decision {
        let role = self.role.as_str();
        Decision {
            approver: grant.approver.clone(),
            relay: None,
            quoted_from: None,
            actor: self.session.attribute(writer(&self.actor, role)),
            authority: crate::authority::for_delegation(&policy_digest, role),
            delegation: Some(ActDelegation {
                approver: grant.approver.clone(),
                role: role.to_string(),
                actor: self.actor,
                policy_digest,
            }),
        }
    }
}

fn writer(actor: &str, role: &str) -> Actor {
    RoleId::parse(role).map_or_else(
        |_| Actor::new_unattributed(actor),
        |role| Actor::new(actor, role),
    )
}

/// Who decides the call of `command`. `words` is the person's answer (`--rationale`, `--reason`), not blank;
/// `person_call` and `relay_call` are the calls the refusals name.
pub fn ask(
    repo: &Path,
    command: &'static str,
    words: &str,
    person_call: &str,
    relay_call: &str,
    request: Request<'_>,
) -> Result<Asked, CliError> {
    if request.delegated {
        crate::delegation::check_arguments(request.actor, request.session)?;
        let session =
            crate::authors::resolve_session(request.session, crate::authors::SessionUse::Approval)?;
        let role = Role::current(None).expect("`check_arguments` holds a declared role");
        return Ok(Asked::Delegate(Delegate {
            role,
            actor: request.actor.unwrap_or_default().trim().to_string(),
            session,
        }));
    }
    let call = crate::relay::Call {
        via: request.relayed_via,
        actor: request.actor,
        approver: request.approver,
        note: Some(words),
        relay_ref: request.relay_ref,
    };
    let relay = crate::relay::authorize(command, person_call, relay_call, repo, call)?;
    let Some(approver) = request
        .approver
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return Err(crate::cli_error::refused(
            "APPROVAL_INVALID",
            format!("`{command} --commit` names who decided: pass --approver <name>, or {} under a delegation", crate::delegation::FLAG),
        )
        .field("/approver")
        .hint(atip::Hint::text(format!("a person runs `{person_call}`"))));
    };
    let relay = relay.map(|relay| ApprovalRelay {
        approver: Some(approver.to_string()),
        answer: Some(words.to_string()),
        ..relay
    });
    let quoted_from = relay
        .as_ref()
        .and_then(|_| crate::relay::quoted_from_of(&call));
    let mut actor = match &relay {
        Some(relay) => writer(&relay.actor, &relay.role),
        None => Actor::new_unattributed(approver),
    };
    if let Some(session) = crate::authors::resolve_optional_session(request.session)? {
        actor = session.attribute(actor);
    }
    let authority =
        crate::authority::for_decision(quoted_from.as_ref().map(|quote| quote.source.as_str()));
    Ok(Asked::Person(Box::new(Decision {
        approver: approver.to_string(),
        relay,
        quoted_from,
        delegation: None,
        actor,
        authority,
    })))
}
