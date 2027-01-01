//! Relayed approvals (0.32 `relay-approval`): an agent records the answer a
//! human gave in the conversation.
//!
//! `briefs approve`, `policy approve`, `divergences accept` and the re-binding
//! `migrate --commit` are the human's decisions, so a declared agent role is
//! refused (`ACTOR_DENIED`). With `--relayed-via <tool>` (the tool the human was
//! asked with) the agent records the human's answer for them, and the record
//! says so: the agent's role and actor and the tool. Canon cannot tell that
//! the human really answered; the marker and the answer on the record are the
//! whole guarantee, and they are what a reader later tells a relayed approval
//! from the human's own by.
//!
//! The marker in an `Approved:` line sits before the digest and outside it,
//! and before the code tree marker (0.37) when the line has one:
//! `Approved: <who> <when> — "<words>" (relayed by <role> <actor> via <tool>) (code tree <id>) (brief sha256:<digest>)`.
//! A line without it is the human's own and reads as before.
//!
//! `canon.yaml` turns relaying off with `approval: { relay: deny }`; absent or
//! `allow` permits it.

use std::path::Path;

use canon_model::ApprovalRelay;
use canon_model::files::canon_yaml::{ApprovalSection, RelayMode};

/// The option that declares a relayed approval.
pub const FLAG: &str = "--relayed-via";
/// The `canon.yaml` key that allows or denies relaying.
pub const CONFIG_KEY: &str = "approval.relay";
/// The environment variable that names the relaying agent's actor.
pub const ACTOR_ENV: &str = "CANON_ACTOR";

/// Whether `canon.yaml` at `repo` allows relayed approvals: `approval.relay`
/// is `allow` (the default when the file, the section or the key is absent)
/// or `deny`. `Err` names a malformed section; a typo meant to turn relaying
/// off must not leave it on.
pub fn relay_allowed(repo: &Path) -> Result<bool, String> {
    let Ok(text) = std::fs::read_to_string(repo.join("canon.yaml")) else {
        return Ok(true);
    };
    let doc: serde_yaml::Value =
        serde_yaml::from_str(&text).map_err(|e| format!("canon.yaml is not valid YAML: {e}"))?;
    let Some(section) = doc.get("approval") else {
        return Ok(true);
    };
    let section: ApprovalSection = serde_yaml::from_value(section.clone()).map_err(|e| format!("canon.yaml `approval:` section is malformed (expected `approval: {{ relay: allow | deny }}`): {e}"))?;
    Ok(section.relay != Some(RelayMode::Deny))
}

/// Whether `value` can sit in an `Approved:` line's marker: one token with no
/// whitespace, parentheses or quotes.
pub fn is_token(value: &str) -> bool {
    !value.is_empty()
        && !value.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | '\''))
}

/// The marker of an `Approved:` line: `(relayed by <role> <actor> via <tool>)`.
pub fn marker(relay: &ApprovalRelay) -> String {
    format!(
        "(relayed by {} {} via {})",
        relay.role, relay.actor, relay.tool
    )
}

/// The relay an `Approved:` line's value records, `None` for the human's own
/// line (and for every line written before 0.32).
pub fn parse_marker(line: &str) -> Option<ApprovalRelay> {
    let line = line.trim_end();
    let without_digest = match line.rsplit_once("(brief ") {
        Some((head, digest)) if digest.ends_with(')') => head.trim_end(),
        _ => line,
    };
    let without_digest =
        crate::brief::split_tree_marker(without_digest).map_or(without_digest, |(head, _)| head);
    let inner = without_digest.strip_suffix(')')?;
    let (_, relayed) = inner.rsplit_once("(relayed by ")?;
    let mut words = relayed.split(' ');
    let (role, actor, via, tool) = (words.next()?, words.next()?, words.next()?, words.next()?);
    if via != "via" || words.next().is_some() || ![role, actor, tool].into_iter().all(is_token) {
        return None;
    }
    Some(ApprovalRelay {
        role: role.to_string(),
        actor: actor.to_string(),
        tool: tool.to_string(),
        approver: None,
        answer: None,
    })
}

/// The text of the relay for a human reading a status line.
pub fn describe(relay: &ApprovalRelay) -> String {
    format!(
        "relayed by {} `{}` via {}",
        relay.role, relay.actor, relay.tool
    )
}

/// What a human-only act is called with: the options a relayed run needs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Call<'a> {
    /// `--relayed-via`.
    pub via: Option<&'a str>,
    /// `--actor` (else [`ACTOR_ENV`]).
    pub actor: Option<&'a str>,
    /// The human's name, `--approver`.
    pub approver: Option<&'a str>,
    /// The human's answer, `--note` or `--reason`.
    pub note: Option<&'a str>,
    /// Where the human gave the answer (`--relay-ref`), required for every relayed decision in 0.58a (F2).
    pub relay_ref: Option<&'a str>,
}

/// The value of a decision reference option with a ticket typed `gt-<number>` spelled `GT-<number>`, as records hold it.
/// Every other value, a malformed ticket included, is as given, so a refusal repeats what the caller typed.
pub(crate) fn spell_ticket(text: &str) -> String {
    if let Some(number) = text.strip_prefix("gt-") {
        let ticket = format!("GT-{number}");
        if canon_model::is_ticket_reference(&ticket) {
            return ticket;
        }
    }
    text.to_string()
}

/// The value parser of `--relay-ref`: trimmed, and a ticket spelled [`spell_ticket`]'s way.
pub(crate) fn parse_relay_ref(text: &str) -> Result<String, std::convert::Infallible> {
    Ok(spell_ticket(text.trim()))
}

/// Build a [`canon_model::QuotedFrom`] from a validated relayed [`Call`].
pub fn quoted_from_of(call: &Call<'_>) -> Option<canon_model::QuotedFrom> {
    let via = call.via?;
    let source = call.relay_ref?.trim();
    let exact = call.note?;
    Some(canon_model::QuotedFrom {
        source: source.to_string(),
        via: via.to_string(),
        exact: exact.to_string(),
        prefix: None,
        suffix: None,
    })
}

/// The tool a relayed approval names (`--relayed-via`) is one word.
fn check_via(tool: &str) -> Result<(), crate::cli_error::CliError> {
    if !is_token(tool) {
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} names the tool the human was asked with as one word")).reason("INVALID_VALUE")
            .field("/relayedVia").hint(atip::Hint::text("pass the question tool's name without spaces, parentheses or quotes: `ask` (omp), `AskUserQuestion` (Claude Code) or `chat`")));
    }
    Ok(())
}

/// The actor that records a relayed approval (`--actor`, trimmed) is one word.
fn check_actor(actor: &str) -> Result<(), crate::cli_error::CliError> {
    if actor.is_empty() {
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("a relayed approval names the agent that recorded it: pass --actor <your actor id> (or set {ACTOR_ENV})")).reason("VALIDATOR")
            .field("/actor").hint(atip::Hint::text("give the actor id of your unit, as on every record you write")));
    }
    if !is_token(actor) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "--actor must be one word for a relayed approval",
        )
        .reason("VALIDATOR")
        .field("/actor")
        .hint(atip::Hint::text(
            "use your unit's actor id, without spaces, parentheses or quotes",
        )));
    }
    Ok(())
}

/// Validate `--relay-ref` for a relayed decision (0.58a F2): required (`QUOTE_REQUIRED`)
/// and must match the neutral source grammar (`QUOTE_INVALID`).
pub(crate) fn check_relay_ref(call: &Call<'_>) -> Result<(), crate::cli_error::CliError> {
    if call.via.is_none() {
        return Ok(());
    }
    let Some(raw) = call.relay_ref.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "a relayed decision requires --relay-ref <source> naming where the human answered",
        )
        .reason("QUOTE_REQUIRED")
        .field("/relayRef")
        .hint(atip::Hint::text(
            "pass --relay-ref as `GT-<number>` (a decision ticket), `session:<session-id>#<turn>`, `<scheme>:<id>` (e.g. `issue:123`), or an `https://` URL",
        )));
    };
    if let Err(why) = canon_model::validate_quote_source(raw) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!("--relay-ref `{raw}` is not a valid decision source: {why}"),
        )
        .reason("QUOTE_INVALID")
        .field("/relayRef")
        .hint(atip::Hint::text(
            "use `GT-<number>` (a decision ticket), `session:<session-id>#<turn>`, `<scheme>:<id>` (lowercase scheme, no whitespace), or an `https://` URL",
        )));
    }
    Ok(())
}

/// The arguments of a relayed approval that need no state, in the order [`authorize`] holds them.
pub(crate) fn check_arguments(
    command: &str,
    call: &Call<'_>,
) -> Result<(), crate::cli_error::CliError> {
    if call.via.is_none() {
        return Ok(());
    }
    check_companions(command, call)?;
    check_answer(command, call)?;
    check_relay_ref(call)
}

/// What stands beside `--relayed-via`: a declared role, a tool name of one word and the recording actor. `workflows retire`
/// and `findings settle` check these alone before any state is read: a commit of theirs with no reason has its own
/// refusal, which the answer check would take.
pub(crate) fn check_companions(
    command: &str,
    call: &Call<'_>,
) -> Result<(), crate::cli_error::CliError> {
    let Some(tool) = call.via else { return Ok(()) };
    check_role(command)?;
    check_via(tool)?;
    check_actor_of(call)
}

/// A relayed approval is an agent's: a role is declared for it.
fn check_role(command: &str) -> Result<(), crate::cli_error::CliError> {
    if crate::role::Role::current(None).is_none() {
        // `CANON_ROLE` holds something that is no role: that is the refusal, as for every other command.
        if let Some(unknown) = crate::role::unknown_env_role() {
            return Err(unknown);
        }
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} records a human's answer on behalf of an agent, and no agent role is declared for `{command}`")).reason("VALIDATOR")
            .field("/relayedVia").hint(atip::Hint::text("declare the role you act as (`--as <role>` or CANON_ROLE) to relay a human's answer; in the human's own shell, run the call without the relay option")));
    }
    Ok(())
}

/// The actor that records the relayed approval: `--actor`, else the environment's.
fn check_actor_of(call: &Call<'_>) -> Result<(), crate::cli_error::CliError> {
    check_actor(call.actor.unwrap_or_default().trim())
}

/// A relayed approval carries the human's own name and non-blank words:
/// blank words refuse with `INPUT_INVALID` reason `QUOTE_REQUIRED` (0.58a F2).
pub(crate) fn check_answer(
    command: &str,
    call: &Call<'_>,
) -> Result<(), crate::cli_error::CliError> {
    if call.via.is_none() {
        return Ok(());
    }
    if call.approver.is_none_or(|v| v.trim().is_empty()) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "a relayed approval carries the human's own name: pass --approver",
        )
        .reason("VALIDATOR")
        .field("/approver")
        .hint(atip::Hint::text(
            "the name of the human who gave the answer in the conversation",
        )));
    }
    if call.note.is_none_or(|v| v.trim().is_empty()) {
        let field = if command.starts_with("canon changes ") {
            "/reason"
        } else {
            "/note"
        };
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "a relayed decision requires non-blank words from the human: pass --note (or --reason)",
        )
        .reason("QUOTE_REQUIRED")
        .field(field)
        .hint(atip::Hint::text(
            "quote the human's decision words verbatim",
        )));
    }
    Ok(())
}

/// Decides how a human-only act runs (0.32/0.58a): `Ok(None)` in the human's own
/// shell (no role declared, no relay option), `Ok(Some(relay))` for an agent
/// recording the human's answer, `Err` for every refusal.
pub fn authorize(
    command: &str,
    human_call: &str,
    relay_call: &str,
    repo: &Path,
    call: Call<'_>,
) -> Result<Option<ApprovalRelay>, crate::cli_error::CliError> {
    use crate::role::Role;
    let role = Role::current(None);
    let (role, tool) = match (role, call.via) {
        (None, None) => return Ok(None),
        (None, Some(_)) => return check_role(command).map(|()| None),
        (Some(role), None) => {
            return Err(crate::cli_error::refused("ACTOR_DENIED", format!("`{command}` records a human's decision and is not available to the {role} role without the relay option"))
                .field("/as").hint(atip::Hint::text(format!(
                "to record an answer the human gave you in this conversation: show them what they approve (`canon briefs get <change> --body` for a brief), ask with the harness question tool, and only on an explicit approval run `{relay_call}`; otherwise the human runs `{human_call}` in their own shell; never remove your role (`env -u CANON_ROLE`, dropping --as) to run it yourself"
            ))));
        }
        (Some(role), Some(tool)) => (role, tool),
    };
    check_via(tool)?;
    match relay_allowed(repo) {
        Ok(true) => {}
        Ok(false) => {
            return Err(crate::cli_error::refused("ACTOR_DENIED", format!("`{command}` was asked to record a relayed approval, and canon.yaml turns relaying off ({CONFIG_KEY}: deny)"))
                .field("/relayedVia").hint(atip::Hint::text(format!("{}, or sets `{CONFIG_KEY}: allow` in {}; never remove your role to run it yourself", if crate::served::served() { "the human approves on the server's web page".to_string() } else { format!("the human runs `{human_call}` in their own shell") }, crate::served::place("canon.yaml", "canon.yaml")))));
        }
        Err(e) => {
            return Err(
                crate::read_cause::config_error(e).hint(atip::Hint::text(format!(
                    "fix the `approval:` section of {}{}, then run the call again",
                    crate::served::place("canon.yaml", "canon.yaml"),
                    crate::served::or(" (`canon init-check` names the problem)", "")
                ))),
            );
        }
    }
    check_actor_of(&call)?;
    check_answer(command, &call)?;
    check_relay_ref(&call)?;
    let actor = call.actor.unwrap_or_default().trim();
    Ok(Some(ApprovalRelay {
        role: role.as_str().to_string(),
        actor: actor.to_string(),
        tool: tool.to_string(),
        approver: None,
        answer: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relay_ref_ticket_is_trimmed_and_spelled_in_capitals() {
        for (given, recorded) in [
            (" gt-1263 ", "GT-1263"),
            ("GT-1263", "GT-1263"),
            ("gt-", "gt-"),
            ("gt-0", "gt-0"),
            ("gt-012", "gt-012"),
            ("gt-12x", "gt-12x"),
            ("Gt-1263", "Gt-1263"),
            ("issue:gt-1", "issue:gt-1"),
        ] {
            assert_eq!(parse_relay_ref(given), Ok(recorded.to_string()), "{given}");
        }
    }

    /// Each command that declares `--relay-ref` reads it through [`parse_relay_ref`].
    #[test]
    fn every_command_with_relay_ref_takes_a_small_gt_as_the_ticket() {
        let taken = crate::cli::tests_support::values_of("relay-ref", "gt-1263");
        assert_eq!(
            taken,
            [
                "briefs approve",
                "changes defer",
                "changes drop",
                "changes reopen",
                "divergences accept",
                "findings settle",
                "migrate",
                "policy approve",
                "scenarios amend",
                "scenarios retire",
                "scenarios supersede",
                "workflows close",
                "workflows retire",
            ]
            .map(|command| (command.to_string(), "GT-1263".to_string()))
        );
    }

    fn relay() -> ApprovalRelay {
        ApprovalRelay {
            role: "planner".into(),
            actor: "impl-1".into(),
            tool: "ask".into(),
            approver: None,
            answer: None,
        }
    }

    #[test]
    fn the_marker_reads_back_from_a_line_with_or_without_a_digest() {
        let line = format!(
            "Ana 2026-10-30T00:00:00Z — \"go\" {} (brief sha256:{})",
            marker(&relay()),
            "a".repeat(64)
        );
        assert_eq!(parse_marker(&line), Some(relay()));
        assert_eq!(
            parse_marker(&format!("Ana 2026-10-30 — \"go\" {}", marker(&relay()))),
            Some(relay())
        );
    }

    #[test]
    fn a_line_without_a_marker_is_the_humans_own() {
        assert_eq!(
            parse_marker(&format!(
                "Ana 2026-10-30T00:00:00Z — \"go\" (brief sha256:{})",
                "a".repeat(64)
            )),
            None
        );
        assert_eq!(
            parse_marker("Ana 2026-10-12 — \"ship (relayed by x y via z)\" (brief sha256:ab)"),
            None
        );
    }

    #[test]
    fn tokens_refuse_whitespace_parentheses_and_quotes() {
        assert!(is_token("AskUserQuestion") && is_token("impl-relay"));
        assert!(!is_token("") && !is_token("a b") && !is_token("a)") && !is_token("a\"b"));
    }
}
