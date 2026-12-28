//! The `reviews` and `advisory` sections.

use canon_model::files::policy_yaml::{
    AdvisorySection as RawAdvisory, PolicyYaml as RawPolicy, ReviewsSection as RawReviews,
};
use chrono::{DateTime, NaiveDate, Utc};

use super::diagnostic::PolicyDiagnostic;
#[cfg(doc)]
use super::spec_coverage::resolve_spec_coverage;
#[cfg(doc)]
use super::PolicyResolution;

/// The review round cap `reviews:` sets: at most `max_rounds` rounds in each stage of a change without an escalation, and,
/// with `since` (0.61.5), only rounds recorded at or after that time judged ([`crate::review_round_cap::Limit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewCap {
    pub max_rounds: u32,
    pub since: Option<DateTime<Utc>>,
}

/// `policy.yaml`'s optional `reviews:` section (0.61), resolved. `None` on [`PolicyResolution::reviews`] means the
/// section is absent: no round is capped, and neither the gate nor a write command reads any review state for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewsPolicy {
    /// A well-formed section.
    Active(ReviewCap),
    /// Present but unusable — see [`PolicyDiagnostic::InvalidSection`]. `crate::review_round_cap` reports it once,
    /// and the write commands that take a round refuse, rather than read it as "no cap".
    Invalid { detail: String },
}

/// Parse the `reviews:` section, poisoning it (never dropping it) when it is present and broken, as
/// [`resolve_spec_coverage`] does: `reviews: null`, `reviews: {}`, an unknown key, a `max_rounds` that is not a whole
/// number of at least 1, and a `since` that names no time or one later than now are each `Some(Invalid)` with an
/// [`PolicyDiagnostic::InvalidSection`]. A cap that starts later would cap nothing while the policy looks capped.
pub(crate) fn resolve_reviews(
    raw: Option<serde_yaml::Value>,
    diagnostics: &mut Vec<PolicyDiagnostic>,
) -> Option<ReviewsPolicy> {
    let raw = raw?;
    let resolved = if raw.is_mapping() {
        serde_yaml::from_value::<RawReviews>(raw)
            .map_err(|e| format!("`reviews`: {e}"))
            .and_then(|parsed| {
                let written = |value: &serde_yaml::Value| {
                    serde_yaml::to_string(value)
                        .map_or_else(|_| "?".to_string(), |text| text.trim().to_string())
                };
                let max_rounds = parsed
                    .max_rounds
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| {
                        format!(
                            "`reviews.max_rounds` must be a whole number of at least 1, got {}",
                            written(&parsed.max_rounds)
                        )
                    })?;
                let since = parsed
                    .since
                    .map(|value| {
                        let refused = |why: &str| {
                            format!("`reviews.since` {why}, got {}", written(&value))
                        };
                        let time = value
                            .as_str()
                            .ok_or_else(|| refused("must be a date `YYYY-MM-DD` or a date-time `YYYY-MM-DDTHH:MM:SSZ`"))
                            .and_then(|text| {
                                canon_model::timestamp::parse(text)
                                    .map_err(|e| refused(&format!("is no time of RFC 3339 ({e})")))
                            })?;
                        if time > Utc::now() {
                            return Err(refused("must not be later than now"));
                        }
                        Ok(time)
                    })
                    .transpose()?;
                Ok(ReviewCap { max_rounds, since })
            })
    } else {
        Err("`reviews` must be a mapping with `max_rounds` (for example `reviews: { max_rounds: 3 }`)".to_string())
    };
    Some(match resolved {
        Ok(cap) => ReviewsPolicy::Active(cap),
        Err(detail) => {
            diagnostics.push(PolicyDiagnostic::InvalidSection {
                section: "reviews",
                detail: detail.clone(),
            });
            ReviewsPolicy::Invalid { detail }
        }
    })
}

/// `advisory:` (0.62), resolved: until when and why process checks only warn. Whether the mode is on also depends on the
/// policy's approval, which `canon-cli` reads (`canon_cli::advisory`): this is the section alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advisory {
    /// The last day of the mode, in UTC.
    pub until: NaiveDate,
    pub reason: String,
}

/// The `advisory:` section of the policy text `raw`: `None` when the key is absent or the text is no policy (another
/// diagnostic's concern), `Err` with what is wrong with a section that is present and malformed.
pub fn advisory_in(raw: &str) -> Option<Result<Advisory, String>> {
    let policy: RawPolicy = serde_yaml::from_str(raw).ok()?;
    let section = policy.advisory?;
    // The readers that hold an approval back read the file as a plain document, which refuses a key written twice where
    // this one takes the last: what they cannot read, nothing here switches on.
    Some(match serde_yaml::from_str::<serde_yaml::Value>(raw) {
        Ok(_) => resolve_advisory(section),
        Err(e) => Err(format!("the file is no plain YAML document: {e}")),
    })
}

fn resolve_advisory(raw: serde_yaml::Value) -> Result<Advisory, String> {
    if !raw.is_mapping() {
        return Err("it must be a mapping with `until` and `reason`".to_string());
    }
    let parsed: RawAdvisory = serde_yaml::from_value(raw).map_err(|e| e.to_string())?;
    let until = Some(parsed.until.as_str())
        .filter(|text| text.len() == "YYYY-MM-DD".len())
        .and_then(|text| canon_model::timestamp::parse(text).ok())
        .ok_or_else(|| {
            format!(
                "`until` must be a date `YYYY-MM-DD`, got `{}`",
                parsed.until
            )
        })?
        .date_naive();
    let reason = parsed.reason.trim();
    if reason.is_empty() || reason.contains(['\n', '\r']) {
        return Err("`reason` must be one non-blank line".to_string());
    }
    Ok(Advisory {
        until,
        reason: reason.to_string(),
    })
}
