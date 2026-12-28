//! Reading the legacy `Approved:` lines of a brief.

use canon_model::envelope::Actor;
use canon_model::envelope::Envelope;
use canon_model::envelope::RecordActivity;
use canon_model::envelope::RecordKind;
use canon_model::files::approval::ApprovalRelayEntry;
use canon_model::provenance::is_valid_authority;
use canon_model::provenance::UNRECORDED_AUTHORITY;
use canon_model::records::ChangeDecision;
use canon_model::records::ChangeState;
use canon_model::ChangeId;
use canon_model::QuotedFrom;
use canon_model::RoleId;
use chrono::TimeZone as _;
use chrono::Utc;
use std::collections::BTreeSet;

use crate::cli_error::refused;
use crate::cli_error::CliError;

/// Collect ALL `Approved:` lines in `brief.md` outside HTML comments and fenced code blocks.
pub(crate) fn collect_approved_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut in_comment = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if trimmed.starts_with("<!--") {
            if !trimmed.contains("-->") {
                in_comment = true;
            }
            continue;
        }
        if in_comment {
            if trimmed.contains("-->") {
                in_comment = false;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Approved:") {
            let val = rest.trim();
            if !val.is_empty() {
                out.push(val.to_string());
            }
        }
    }
    out
}

pub(crate) fn parse_legacy_approved_line(
    change_id: &ChangeId,
    line: &str,
    relay_entries: &[ApprovalRelayEntry],
    matched_relay: &mut BTreeSet<usize>,
) -> Result<ChangeState, CliError> {
    let is_058a_line = crate::brief::has_approval_meaning(line);
    let at = crate::brief::approved_at(line).unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap());
    let at_token = crate::brief::approved_at_token(line).unwrap_or("");
    let head = line
        .split_once(" — ")
        .or_else(|| line.split_once(" - "))
        .map_or(line, |(h, _)| h)
        .trim_end();
    let head_no_meaning = head
        .rsplit_once(' ')
        .and_then(|(rest, last)| {
            last.strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .filter(|m| canon_model::ApprovalMeaning::parse(m).is_some())
                .map(|_| rest.trim_end())
        })
        .unwrap_or(head);
    let approver = if at_token.is_empty() {
        head_no_meaning
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .to_string()
    } else {
        head_no_meaning
            .strip_suffix(at_token)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                head_no_meaning
                    .split_whitespace()
                    .next()
                    .unwrap_or("unknown")
            })
            .to_string()
    };

    // Extract brief digest `(brief sha256:...)`
    let brief_digest = line
        .rsplit_once("(brief ")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .filter(|d| d.starts_with("sha256:"))
        .map(str::to_string);

    // Extract code tree `(code tree <sha>)`
    let code_tree = crate::brief::approval_tree(line).map(str::to_string);

    // Extract quoted words `"..."`
    let words = extract_quoted_words(line).unwrap_or_else(|| line.to_string());

    // Detect delegation marker `(delegated to <role> <actor> under policy <digest> after review <id>)`
    let parsed_delegation = crate::delegation::parse_marker(line);
    // Detect relayed marker strictly outside the quoted note (never matching quoted text).
    let parsed_relay = if parsed_delegation.is_none() {
        crate::relay::parse_marker(line)
    } else {
        None
    };
    let trailing_markers = line.rfind('"').map_or(line, |i| &line[i + 1..]);
    let is_relayed = parsed_delegation.is_none()
        && (parsed_relay.is_some() || trailing_markers.contains("(relayed by "));

    let mut on_behalf_of: Option<String> = None;
    let mut quoted_from: Option<QuotedFrom> = None;
    let mut legacy_relay_ref: Option<String> = None;
    let mut relay_info: Option<canon_model::ApprovalRelay> = parsed_relay;
    let mut review_id: Option<canon_model::ReviewId> = None;
    let mut authority = UNRECORDED_AUTHORITY.to_string();
    let mut actor_id = approver.clone();
    let mut actor_role = if is_relayed { "orchestrator" } else { "human" }.to_string();

    if let Some(del) = parsed_delegation {
        review_id = del
            .review_id
            .as_deref()
            .and_then(|id| canon_model::ReviewId::parse(id).ok());
        actor_id = del.actor;
        actor_role = del.role;
        let candidate_auth = crate::authority::for_delegation(&del.policy_digest, &actor_role);
        if is_valid_authority(&candidate_auth) {
            authority = candidate_auth;
        }
    } else if is_relayed {
        // Fallback parse for legacy `(relayed by [<role>] <actor> via <tool>)` when `parse_marker` returned None
        if let Some(ref r) = relay_info {
            actor_role.clone_from(&r.role);
            actor_id.clone_from(&r.actor);
        } else if let Some(after) = trailing_markers.split_once("(relayed by ").map(|(_, r)| r) {
            if let Some(inner) = after.split_once(')').map(|(i, _)| i) {
                if let Some((who, via)) = inner.split_once(" via ") {
                    let tokens: Vec<&str> = who.split_whitespace().collect();
                    let (role_str, act_str) = match tokens.as_slice() {
                        [role, rest @ ..] if !rest.is_empty() && RoleId::parse(*role).is_ok() => {
                            ((*role).to_string(), rest.join(" "))
                        }
                        _ => ("orchestrator".to_string(), who.trim().to_string()),
                    };
                    actor_role.clone_from(&role_str);
                    actor_id.clone_from(&act_str);
                    relay_info = Some(canon_model::ApprovalRelay {
                        role: role_str,
                        actor: act_str,
                        tool: via.trim().to_string(),
                        approver: None,
                        answer: None,
                    });
                }
            }
        }

        if is_058a_line {
            // 0.58a relayed line MUST resolve a format-2 entry by `(digest, approved_at)`!
            let found = brief_digest.as_deref().and_then(|dig| {
                relay_entries
                    .iter()
                    .enumerate()
                    .find_map(|(idx, e)| match e {
                        ApprovalRelayEntry::V2(v2)
                            if v2.digest == dig && v2.approved_at == at_token =>
                        {
                            Some((idx, v2))
                        }
                        _ => None,
                    })
            });
            match found {
                Some((idx, v2)) => {
                    matched_relay.insert(idx);
                    authority = format!("decision:{}", v2.quoted_from.source);
                    on_behalf_of = Some(v2.on_behalf_of.clone());
                    quoted_from = Some(v2.quoted_from.clone());
                }
                None => {
                    return Err(refused(
                        "MIGRATION_INVALID",
                        format!(
                            "0.58a relayed `Approved:` line on `{}` is missing its matching format-2 `approval-relay.json` quote entry",
                            change_id.as_str()
                        ),
                    )
                    .reason("QUOTE_MISSING"));
                }
            }
        } else if let Some(dig) = brief_digest.as_deref() {
            // Pre-0.58a relayed line: match V1 entry by digest -> `legacy_relay_ref`, NO fabricated quote!
            // Because no quote was recorded at decision time, authority stays `unrecorded` (F2).
            authority = UNRECORDED_AUTHORITY.to_string();
            if let Some((idx, entry)) = relay_entries
                .iter()
                .enumerate()
                .find(|(_, e)| e.digest() == dig)
            {
                matched_relay.insert(idx);
                legacy_relay_ref = Some(entry.reference().to_string());
            }
        } else {
            authority = UNRECORDED_AUTHORITY.to_string();
        }
    }

    let actor = match RoleId::parse(&actor_role) {
        Ok(r) => Actor::new(actor_id, r),
        Err(_) => Actor::new_unattributed(actor_id),
    };
    let mut env = Envelope::current(RecordKind::ChangeState, at, actor);
    env.authority = Some(authority);
    env.activity = Some(RecordActivity::Approval);

    let mut cs = ChangeState::new(
        env,
        change_id.clone(),
        ChangeDecision::Approved,
        words.clone(),
        Vec::new(),
        approver,
    );
    cs.words = Some(words);
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.brief_digest = brief_digest;
    cs.code_tree = code_tree;
    cs.review_id = review_id;
    cs.relay = relay_info;
    cs.on_behalf_of = on_behalf_of;
    cs.quoted_from = quoted_from;
    cs.legacy_line = Some(line.to_string());
    cs.legacy_relay_ref = legacy_relay_ref;
    Ok(cs)
}

fn extract_quoted_words(line: &str) -> Option<String> {
    let start = line.find('"')?;
    let rest = &line[start + 1..];
    let end = rest.rfind('"')?;
    Some(rest[..end].to_string())
}

pub(crate) fn decision_tie_rank(d: ChangeDecision) -> u8 {
    match d {
        ChangeDecision::Approved => 0,
        ChangeDecision::Reopened => 1,
        ChangeDecision::Deferred => 2,
        ChangeDecision::Dropped => 3,
    }
}
