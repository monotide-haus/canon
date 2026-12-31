//! 0.58a provenance, quote-selector, approval-meaning, evidence-judgment and
//! record-pointer types (F1, F2, F3, F5).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::{RoleId, SessionId};
use crate::jcs::is_valid_jcs_digest;

/// Authority value written when no approved `.canon/policy.approval.json`
/// matches the policy file in force (F1).
pub const UNAPPROVED_POLICY_AUTHORITY: &str = "unapproved-policy";
/// Authority value written exclusively by `canon migrate` for migrated pre-0.58a records (0.58b F2).
pub const UNRECORDED_AUTHORITY: &str = "unrecorded";

/// What an approver meant by signing or recording an approval (21 CFR 11.50(b), F2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMeaning {
    Approval,
    Review,
    Authorship,
    Responsibility,
}

impl ApprovalMeaning {
    pub const ALL: [ApprovalMeaning; 4] = [
        ApprovalMeaning::Approval,
        ApprovalMeaning::Review,
        ApprovalMeaning::Authorship,
        ApprovalMeaning::Responsibility,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ApprovalMeaning::Approval => "approval",
            ApprovalMeaning::Review => "review",
            ApprovalMeaning::Authorship => "authorship",
            ApprovalMeaning::Responsibility => "responsibility",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == s)
    }
}

/// Which half of the verification/validation split an evidence record or
/// acceptance pin carries (F3).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceJudgmentKind {
    Verification,
    Validation,
}

impl EvidenceJudgmentKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            EvidenceJudgmentKind::Verification => "verification",
            EvidenceJudgmentKind::Validation => "validation",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "verification" => Some(EvidenceJudgmentKind::Verification),
            "validation" => Some(EvidenceJudgmentKind::Validation),
            _ => None,
        }
    }
}

/// W3C Web Annotation TextQuoteSelector for a relayed human decision (F2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuotedFrom {
    /// Where the human said the words (`GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>`, or `https://...`).
    pub source: String,
    /// The question tool used to ask the human (`ask`, `AskUserQuestion`, `chat`, ...).
    pub via: String,
    /// Verbatim words as given by the human; never blank.
    pub exact: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
}

impl QuotedFrom {
    /// Validate that `source`, `via`, and `exact` all conform to F2 rules.
    pub fn is_well_formed(&self) -> bool {
        validate_quote_source(&self.source).is_ok()
            && !self.via.trim().is_empty()
            && !self.exact.trim().is_empty()
    }
}

/// W3C Web Annotation TextQuoteSelector for a finding's ranged file citation (F3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TextQuote {
    pub exact: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
}

/// RFC 6901 JSON Pointer target stored on a finding (F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecordPointer {
    /// Target record's JCS `digest` (`sha256:<64-lower-hex>`), used to resolve across ledger and archive.
    pub digest: String,
    /// RFC 6901 JSON Pointer into the target record (e.g. `/verification`).
    pub pointer: String,
    /// Record path as written when the finding was created.
    pub path: String,
}

/// Whether `s` is a decision ticket as tools and records write it: `GT-` and a number with no leading zero
/// (`^GT-[1-9][0-9]*$`).
pub fn is_ticket_reference(s: &str) -> bool {
    s.strip_prefix("GT-").is_some_and(|number| {
        !number.starts_with('0') && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Validate a relayed decision source (`quoted_from.source`, `--relay-ref`) per 0.58a F2:
/// - `GT-<number>`, a decision ticket ([`is_ticket_reference`]);
/// - `session:<session id>#<positive decimal turn>` where `<session id>` passes [`SessionId::parse`];
/// - `<scheme>:<id>` matching `^[a-z][a-z0-9-]*:[^\s]+$` for any lowercase scheme other than `session`, `http`, `https`;
/// - an absolute `https://` URL without whitespace (plain `http://` is refused).
pub fn validate_quote_source(s: &str) -> Result<(), &'static str> {
    if is_ticket_reference(s) {
        return Ok(());
    }
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        return Err("source must be non-empty and contain no whitespace");
    }
    if let Some(rest) = s.strip_prefix("session:") {
        let Some((session_part, turn_part)) = rest.rsplit_once('#') else {
            return Err("session source must be `session:<session-id>#<positive-turn>`");
        };
        if SessionId::parse(session_part).is_err() {
            return Err("session source carries an invalid session id");
        }
        let valid_turn = !turn_part.is_empty()
            && !turn_part.starts_with('0')
            && turn_part.bytes().all(|b| b.is_ascii_digit())
            && turn_part.parse::<u64>().is_ok_and(|n| n >= 1);
        if !valid_turn {
            return Err("session source turn must be a positive decimal integer");
        }
        return Ok(());
    }
    if let Some(rest) = s.strip_prefix("https://") {
        // Must have a non-empty host portion (not empty, not starting with '/').
        if rest.is_empty() || rest.starts_with('/') {
            return Err("https URL source must include a host");
        }
        return Ok(());
    }
    if s.starts_with("http://") || s.starts_with("http:") || s.starts_with("https:") {
        return Err("plain http URLs and non-absolute https URLs are refused; use `https://...`");
    }
    let Some((scheme, id)) = s.split_once(':') else {
        return Err(
            "source must be `GT-<number>`, `session:<id>#<turn>`, `<scheme>:<id>`, or `https://...`",
        );
    };
    if id.is_empty() {
        return Err("source identifier after `:` must be non-empty");
    }
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return Err("source scheme must be non-empty");
    };
    if !first.is_ascii_lowercase()
        || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("source scheme must match `^[a-z][a-z0-9-]*$`");
    }
    Ok(())
}

/// Validate the F1 `authority` string grammar:
/// 1. `decision:direct` or `decision:<valid quote source>`
/// 2. `delegation:sha256:<64-lower-hex>#<valid role>`
/// 3. `policy:sha256:<64-lower-hex>`
/// 4. `unapproved-policy`
pub fn is_valid_authority(s: &str) -> bool {
    if s == UNAPPROVED_POLICY_AUTHORITY || s == UNRECORDED_AUTHORITY {
        return true;
    }
    if let Some(rest) = s.strip_prefix("decision:") {
        return rest == "direct" || validate_quote_source(rest).is_ok();
    }
    if let Some(rest) = s.strip_prefix("delegation:") {
        let Some((digest, role)) = rest.split_once('#') else {
            return false;
        };
        return is_valid_jcs_digest(digest) && RoleId::parse(role).is_ok();
    }
    if let Some(digest) = s.strip_prefix("policy:") {
        return is_valid_jcs_digest(digest);
    }
    false
}

/// Format `policy:<digest>` authority.
pub fn policy_authority(policy_digest: &str) -> String {
    format!("policy:{policy_digest}")
}

/// Format `delegation:<digest>#<role>` authority.
pub fn delegation_authority(policy_digest: &str, role: &str) -> String {
    format!("delegation:{policy_digest}#{role}")
}

/// Format `decision:direct` or `decision:<source>` authority.
pub fn decision_authority(source: Option<&str>) -> String {
    match source {
        Some(src) => format!("decision:{src}"),
        None => "decision:direct".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_source_grammar_accepts_valid_forms() {
        validate_quote_source("GT-1").unwrap();
        validate_quote_source("GT-1263").unwrap();
        validate_quote_source("session:ses_abc123#1").unwrap();
        validate_quote_source("session:01a28251-6f7e-75e2-aa39-016765fd34a6#42").unwrap();
        validate_quote_source("issue:123").unwrap();
        validate_quote_source("ticket:42").unwrap();
        validate_quote_source("chat:abcdef01").unwrap();
        validate_quote_source("review-board:item/99").unwrap();
        validate_quote_source("https://example.com/issues/123").unwrap();
    }

    #[test]
    fn quote_source_grammar_rejects_invalid_forms() {
        assert!(validate_quote_source("").is_err());
        assert!(validate_quote_source("not-a-source").is_err());
        assert!(validate_quote_source("http://example.com/issues/1").is_err());
        assert!(validate_quote_source("https://").is_err());
        assert!(validate_quote_source("https://example.com/a b").is_err());
        assert!(validate_quote_source("https:no-slashes").is_err());
        assert!(validate_quote_source("session:ses_abc123").is_err());
        assert!(validate_quote_source("session:ses_abc123#0").is_err());
        assert!(validate_quote_source("session:ses_abc123#01").is_err());
        assert!(validate_quote_source("session:ses_abc123#-1").is_err());
        assert!(validate_quote_source("session:bad id!#1").is_err());
        assert!(validate_quote_source("Issue:123").is_err());
        assert!(validate_quote_source("issue:").is_err());
        assert!(validate_quote_source("issue:123 456").is_err());
        for ticket in [
            "GT-",
            "GT-0",
            "GT-012",
            "GT-12x",
            "GT 1263",
            "gt-1263",
            "guillotine#1263",
        ] {
            assert!(validate_quote_source(ticket).is_err(), "{ticket}");
        }
    }

    #[test]
    fn authority_grammar_validation() {
        let hex = "a".repeat(64);
        assert!(is_valid_authority("unapproved-policy"));
        assert!(is_valid_authority("decision:direct"));
        assert!(is_valid_authority("decision:issue:123"));
        assert!(is_valid_authority("decision:https://example.com/pr/1"));
        assert!(is_valid_authority(&format!("policy:sha256:{hex}")));
        assert!(is_valid_authority(&format!(
            "delegation:sha256:{hex}#orchestrator"
        )));

        assert!(!is_valid_authority(""));
        assert!(!is_valid_authority("policy:sha256:short"));
        assert!(!is_valid_authority(&format!("delegation:sha256:{hex}")));
        assert!(!is_valid_authority("decision:http://example.com/1"));
        assert!(!is_valid_authority("unknown:foo"));
    }
}
