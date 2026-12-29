//! The `advisory` section.

use canon_model::files::policy_yaml::{AdvisorySection as RawAdvisory, PolicyYaml as RawPolicy};
use chrono::NaiveDate;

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
