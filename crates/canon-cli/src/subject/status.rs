//! A subject's ids and statuses: their parsers, their words, and which moves between statuses are allowed.

#[cfg(doc)]
use super::transition::run_move;
use canon_model::{ChangeId, SubjectId, SubjectStatus};

/// `<id>` / `--subject`'s `clap` value parser — grammar-level
/// [`SubjectId::parse`] (kebab-case slug).
pub fn parse_subject_id(s: &str) -> Result<SubjectId, canon_model::ids::JoinKeyError> {
    SubjectId::parse(s)
}

/// `<change_id>`'s `clap` value parser — grammar-level
/// [`ChangeId::parse`].
pub fn parse_change_id(s: &str) -> Result<ChangeId, canon_model::ids::JoinKeyError> {
    ChangeId::parse(s)
}

/// `<state>`'s `clap` value parser — the closed [`SubjectStatus`]
/// vocabulary, snake_case wire spelling (mirrors the model's
/// `#[serde(rename_all = "snake_case")]`), never a second casing.
pub fn status_parser() -> impl clap::builder::TypedValueParser<Value = SubjectStatus> {
    crate::cli_error::closed_set(
        [
            "proposed",
            "specced",
            "building",
            "verifying",
            "shipped",
            "adopted",
            "hotfixed",
            "retired",
        ],
        parse_status,
    )
}

/// `<state>` named no subject status.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SubjectMoveError {
    #[error(
        "unknown subjects move `{0}` (expected one of: proposed, specced, building, verifying, shipped, adopted, hotfixed, retired)"
    )]
    Unknown(String),
}

/// A subjects move, as the CLI spells it.
pub fn parse_status(s: &str) -> Result<SubjectStatus, SubjectMoveError> {
    match s {
        "proposed" => Ok(SubjectStatus::Proposed),
        "specced" => Ok(SubjectStatus::Specced),
        "building" => Ok(SubjectStatus::Building),
        "verifying" => Ok(SubjectStatus::Verifying),
        "shipped" => Ok(SubjectStatus::Shipped),
        "adopted" => Ok(SubjectStatus::Adopted),
        "hotfixed" => Ok(SubjectStatus::Hotfixed),
        "retired" => Ok(SubjectStatus::Retired),
        _ => Err(SubjectMoveError::Unknown(s.to_string())),
    }
}

/// The stable wire string for a [`SubjectStatus`] — the same value its
/// `#[serde(rename_all = "snake_case")]` serialization produces, used
/// for human-readable messages only.
pub(crate) fn status_str(status: SubjectStatus) -> &'static str {
    match status {
        SubjectStatus::Proposed => "proposed",
        SubjectStatus::Specced => "specced",
        SubjectStatus::Building => "building",
        SubjectStatus::Verifying => "verifying",
        SubjectStatus::Shipped => "shipped",
        SubjectStatus::Adopted => "adopted",
        SubjectStatus::Hotfixed => "hotfixed",
        SubjectStatus::Retired => "retired",
    }
}

/// The subject lifecycle transition rule (s36 design D1) plus explicit exception statuses:
/// - Forward chain: `proposed → specced → building → verifying → shipped`
/// - Reopen: `shipped → verifying` (with `--reason`)
/// - Exception `adopted`: `proposed|specced|building|verifying → adopted` (with `--reason` and passing surface review),
///   and `adopted → verifying` to enter full verification
/// - Exception `hotfixed`: any non-retired, non-hotfixed state → `hotfixed` (with `--reason` and PIR deadline `<= 7` days),
///   and `hotfixed → <prior_status>` on PIR completion (enforced in [`run_move`]) or `hotfixed → verifying`
/// - Retirement: any non-retired state → `retired`
pub fn is_valid_transition(from: SubjectStatus, to: SubjectStatus) -> bool {
    use SubjectStatus::{
        Adopted, Building, Hotfixed, Proposed, Retired, Shipped, Specced, Verifying,
    };
    if from == to {
        return false;
    }
    if to == Retired {
        return from != Retired;
    }
    if from == Retired {
        return false;
    }
    matches!(
        (from, to),
        (Proposed, Specced)
            | (Specced, Building)
            | (Building | Shipped | Adopted, Verifying)
            | (Verifying, Shipped)
            | (Proposed | Specced | Building | Verifying, Adopted)
            | (
                Proposed | Specced | Building | Verifying | Shipped | Adopted,
                Hotfixed
            )
            | (
                Hotfixed,
                Proposed | Specced | Building | Verifying | Shipped | Adopted
            )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_forward_chain_and_the_reopen_are_the_only_paths() {
        use SubjectStatus::*;
        assert!(is_valid_transition(Proposed, Specced));
        assert!(is_valid_transition(Specced, Building));
        assert!(is_valid_transition(Building, Verifying));
        assert!(is_valid_transition(Verifying, Shipped));
        // The one backward step: reopening a shipped subject (0.18 D3).
        assert!(is_valid_transition(Shipped, Verifying));
        // Exception transitions: adopted and hotfixed.
        assert!(is_valid_transition(Proposed, Adopted));
        assert!(is_valid_transition(Building, Adopted));
        assert!(is_valid_transition(Adopted, Verifying));
        assert!(!is_valid_transition(Shipped, Adopted));
        assert!(!is_valid_transition(Adopted, Shipped));
        assert!(is_valid_transition(Shipped, Hotfixed));
        assert!(is_valid_transition(Hotfixed, Shipped));
        assert!(is_valid_transition(Hotfixed, Building));
        // Skips, other backward steps, and self-loops are all invalid.
        assert!(!is_valid_transition(Proposed, Building));
        assert!(!is_valid_transition(Building, Proposed));
        assert!(!is_valid_transition(Building, Building));
        assert!(!is_valid_transition(Shipped, Building));
        assert!(!is_valid_transition(Verifying, Building));
    }

    #[test]
    fn any_non_retired_state_may_retire_but_retired_is_terminal() {
        use SubjectStatus::*;
        for from in [
            Proposed, Specced, Building, Verifying, Shipped, Adopted, Hotfixed,
        ] {
            assert!(
                is_valid_transition(from, Retired),
                "{from:?} must be allowed to retire"
            );
        }
        assert!(!is_valid_transition(Retired, Retired));
        assert!(!is_valid_transition(Retired, Proposed));
        assert!(!is_valid_transition(Retired, Adopted));
        assert!(!is_valid_transition(Retired, Hotfixed));
    }

    #[test]
    fn status_wire_strings_round_trip_through_the_parser() {
        for status in [
            SubjectStatus::Proposed,
            SubjectStatus::Specced,
            SubjectStatus::Building,
            SubjectStatus::Verifying,
            SubjectStatus::Shipped,
            SubjectStatus::Adopted,
            SubjectStatus::Hotfixed,
            SubjectStatus::Retired,
        ] {
            assert_eq!(parse_status(status_str(status)).unwrap(), status);
        }
        parse_status("not-a-state").unwrap_err();
    }
}
