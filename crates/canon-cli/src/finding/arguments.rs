//! The values of the `canon findings` arguments and their clap parsers.

use canon_model::{ChangeId, FindingDisposition, FindingSeverity, ReviewId};

/// `--severity`'s accepted values, in blocking order: `blocker` must be
/// resolved before the reviewed work is claimed done, `should-fix` may be
/// scheduled, `note` carries no obligation. `canon context` lists these.
pub const SEVERITY_VALUES: [&str; 3] = ["blocker", "should-fix", "note"];

/// `--disposition`'s accepted values. `canon context` lists these.
pub const DISPOSITION_VALUES: [&str; 4] = ["open", "fixed", "rejected", "deferred"];

/// `--severity` for clap, with the accepted values known to it.
pub fn severity_parser() -> impl clap::builder::TypedValueParser<Value = FindingSeverity> {
    crate::cli_error::closed_set(SEVERITY_VALUES, parse_severity)
}

/// `--disposition` for clap, with the accepted values known to it.
pub fn disposition_parser() -> impl clap::builder::TypedValueParser<Value = FindingDisposition> {
    crate::cli_error::closed_set(DISPOSITION_VALUES, parse_disposition)
}

/// `canon findings close`'s `--disposition`: the three that close a finding. A finding is not reopened; a defect that came back is a new finding.
pub const CLOSE_DISPOSITION_VALUES: [&str; 3] = ["fixed", "rejected", "deferred"];

/// `canon findings close`'s `--disposition` for clap, with the accepted values known to it.
pub fn close_disposition_parser() -> impl clap::builder::TypedValueParser<Value = FindingDisposition>
{
    crate::cli_error::closed_set(CLOSE_DISPOSITION_VALUES, parse_disposition)
}

/// A `canon findings` value that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FindingArgError {
    /// `--severity` outside [`SEVERITY_VALUES`].
    #[error("`{0}` is not a finding severity — expected one of: {allowed}", allowed = SEVERITY_VALUES.join(", "))]
    UnknownSeverity(String),
    /// `--disposition` outside [`DISPOSITION_VALUES`].
    #[error("`{0}` is not a finding disposition — expected one of: {allowed}", allowed = DISPOSITION_VALUES.join(", "))]
    UnknownDisposition(String),
    /// `--introduced-rev self`.
    #[error(
        "--introduced-rev names the COMMIT that introduced the defect, not who found it; to record a defect you found in your own work, set --actor to your own id, and leave --introduced-rev unset unless the introducing commit was sourced"
    )]
    IntroducedRevIsSelf,
    /// `--introduced-rev` empty or blank.
    #[error("--introduced-rev must name a git revision")]
    IntroducedRevBlank,
}

/// `--severity`'s clap `value_parser`. Kebab-cased on the CLI, matching
/// `crate::divergence::parse_status`'s established spelling for a
/// snake_case-serialized model enum, and exhaustive over
/// [`FindingSeverity`].
pub fn parse_severity(s: &str) -> Result<FindingSeverity, FindingArgError> {
    match s {
        "blocker" => Ok(FindingSeverity::Blocker),
        "should-fix" => Ok(FindingSeverity::ShouldFix),
        "note" => Ok(FindingSeverity::Note),
        other => Err(FindingArgError::UnknownSeverity(other.to_string())),
    }
}

/// `--disposition`'s clap `value_parser`, exhaustive over
/// [`FindingDisposition`].
pub fn parse_disposition(s: &str) -> Result<FindingDisposition, FindingArgError> {
    match s {
        "open" => Ok(FindingDisposition::Open),
        "fixed" => Ok(FindingDisposition::Fixed),
        "rejected" => Ok(FindingDisposition::Rejected),
        "deferred" => Ok(FindingDisposition::Deferred),
        other => Err(FindingArgError::UnknownDisposition(other.to_string())),
    }
}

/// `--change`'s clap `value_parser` — grammar-level
/// [`ChangeId::parse`], the same shape `crate::query::parse_change_id`
/// and `crate::subject::parse_change_id` already expose.
pub fn parse_change_id(s: &str) -> Result<ChangeId, canon_model::ids::JoinKeyError> {
    ChangeId::parse(s)
}

/// A finding's key as one id, `<change>_<round>_<seq>` (the key `findings list` and `trace` show): `findings close <ID>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingKey {
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
}

/// The clap parser of a finding key: the change, then the round and the seq, each a whole number from 1, joined by `_`.
pub fn parse_finding_key(s: &str) -> Result<FindingKey, String> {
    let shape =
        || format!("`{s}` is not a finding key `<change>_<round>_<seq>` (e.g. add-login_1_2)");
    let mut parts = s.rsplitn(3, '_');
    let (Some(seq), Some(round), Some(change)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(shape());
    };
    let number = |text: &str| {
        text.parse::<u32>()
            .ok()
            .filter(|n| *n >= 1 && text.bytes().all(|b| b.is_ascii_digit()))
    };
    let (Some(round), Some(seq)) = (number(round), number(seq)) else {
        return Err(shape());
    };
    let change_id = ChangeId::parse(change).map_err(|error| format!("{}: {error}", shape()))?;
    Ok(FindingKey {
        change_id,
        round,
        seq,
    })
}

/// `--introduced-rev`'s value parser: any revision, except that `self` (the
/// spelling an author reaches for when recording its own defect) is refused
/// with a pointer to the option that records who found it.
/// The clap parser of `--introduced-rev`: it takes the text; [`parse_introduced_rev`] judges it in the stateless stage.
pub fn accept_introduced_rev(s: &str) -> Result<String, std::convert::Infallible> {
    Ok(s.to_string())
}

pub fn parse_introduced_rev(s: &str) -> Result<String, FindingArgError> {
    if s == "self" {
        return Err(FindingArgError::IntroducedRevIsSelf);
    }
    if s.trim().is_empty() {
        return Err(FindingArgError::IntroducedRevBlank);
    }
    Ok(s.to_string())
}

/// `--review`'s clap `value_parser`: the ULID a review run printed.
pub fn parse_review_id(s: &str) -> Result<ReviewId, canon_model::ids::JoinKeyError> {
    ReviewId::parse(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::severity_slug;

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_severity("minor").unwrap_err();
        parse_disposition("wontfix").unwrap_err();
        parse_introduced_rev("self").unwrap_err();
        parse_introduced_rev(" ").unwrap_err();
        parse_change_id("Bad Id").unwrap_err();
    }

    #[test]
    fn severity_slug_round_trips_through_parse_severity() {
        for severity in [
            FindingSeverity::Blocker,
            FindingSeverity::ShouldFix,
            FindingSeverity::Note,
        ] {
            assert_eq!(
                parse_severity(severity_slug(severity)),
                Ok(severity),
                "{severity:?}"
            );
        }
    }

    #[test]
    fn parse_disposition_accepts_exactly_the_models_own_wire_spellings() {
        for disposition in [
            FindingDisposition::Open,
            FindingDisposition::Fixed,
            FindingDisposition::Rejected,
            FindingDisposition::Deferred,
        ] {
            assert_eq!(
                parse_disposition(disposition.as_str()),
                Ok(disposition),
                "{disposition:?}"
            );
        }
        assert!(
            parse_disposition("fix-of-fix").is_err(),
            "fix-of-fix is DERIVED and must never be an authorable disposition"
        );
    }
}
