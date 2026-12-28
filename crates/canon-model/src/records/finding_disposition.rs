//! A finding's severity and disposition.

#[cfg(doc)]
use super::Finding;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How much a [`Finding`] blocks — the reviewer's own judgement at the
/// moment they raised it, never a score canon derives. `Blocker` must
/// be resolved before the reviewed line of work ships; `ShouldFix` is
/// a real defect that may be scheduled; `Note` is an observation that
/// carries no obligation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Blocker,
    ShouldFix,
    Note,
}

/// What became of a [`Finding`]. `Open` is raised-and-outstanding;
/// `Fixed` is closed BY A COMMIT (and is the only disposition that
/// carries a [`Finding::resolution_sha`]); `Rejected` is closed by the
/// reviewer withdrawing or the author declining, with no commit
/// involved; `Deferred` is acknowledged and postponed. There is
/// deliberately no `FixOfFix` variant — see [`Finding`]'s own doc for
/// why that relationship is DERIVED by join and can never be stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingDisposition {
    Open,
    Fixed,
    Rejected,
    Deferred,
}

impl FindingDisposition {
    /// This disposition's wire string — the value
    /// `#[serde(rename_all = "snake_case")]` above already produces,
    /// exposed so a diagnostic can name a disposition in the same
    /// spelling an operator will grep the corpus for (asserted
    /// against serde by a test, mirroring
    /// [`crate::envelope::RecordKind::as_str`]).
    pub fn as_str(self) -> &'static str {
        match self {
            FindingDisposition::Open => "open",
            FindingDisposition::Fixed => "fixed",
            FindingDisposition::Rejected => "rejected",
            FindingDisposition::Deferred => "deferred",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_disposition_as_str_matches_its_serde_encoding() {
        for disposition in [
            FindingDisposition::Open,
            FindingDisposition::Fixed,
            FindingDisposition::Rejected,
            FindingDisposition::Deferred,
        ] {
            let json = serde_json::to_string(&disposition).unwrap();
            assert_eq!(
                json,
                format!("\"{}\"", disposition.as_str()),
                "{disposition:?} as_str() disagrees with its own serde encoding"
            );
        }
    }
}
