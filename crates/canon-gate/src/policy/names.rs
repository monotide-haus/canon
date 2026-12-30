//! The words a policy names things with: subject statuses and kebab-case slugs.

use canon_model::SubjectStatus;

/// Validate a lane/case slug's shape before policy resolution accepts it.
pub(crate) fn is_kebab_slug(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The closed [`SubjectStatus`] wire vocabulary, in lifecycle order —
/// named here so a `scope` rejection can print the legal set in the
/// same "expected one of: …" grammar the typed-atom checker uses.
pub(crate) const SUBJECT_STATUS_NAMES: [&str; 8] = [
    "proposed",
    "specced",
    "building",
    "verifying",
    "shipped",
    "adopted",
    "hotfixed",
    "retired",
];

pub(crate) fn subject_status_from_str(s: &str) -> Option<SubjectStatus> {
    match s {
        "proposed" => Some(SubjectStatus::Proposed),
        "specced" => Some(SubjectStatus::Specced),
        "building" => Some(SubjectStatus::Building),
        "verifying" => Some(SubjectStatus::Verifying),
        "shipped" => Some(SubjectStatus::Shipped),
        "adopted" => Some(SubjectStatus::Adopted),
        "hotfixed" => Some(SubjectStatus::Hotfixed),
        "retired" => Some(SubjectStatus::Retired),
        _ => None,
    }
}

/// A [`SubjectStatus`]'s wire spelling, from the same table
/// [`subject_status_from_str`] parses.
pub fn subject_status_name(status: SubjectStatus) -> &'static str {
    SUBJECT_STATUS_NAMES
        .into_iter()
        .find(|name| subject_status_from_str(name) == Some(status))
        .expect("SUBJECT_STATUS_NAMES covers every SubjectStatus")
}
