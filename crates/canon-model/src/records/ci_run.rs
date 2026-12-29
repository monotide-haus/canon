//! `CiRunRecord` (0.74, `kind = "ci_run"`): one complete CI test run recorded against a repository
//! commit, holding the CI run identity, commit, code tree, default-branch flag, and per-case
//! pass/fail/skipped outcomes used by CI-run staleness judgment.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::Sha;
use crate::records::evidence::{CiRun, ReportOutcome};

/// One test case reported in a [`CiRunRecord`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CiRunCase {
    /// Package name extracted from the report's `classname` (e.g. `canon-cli` from
    /// `canon-cli::works_commands`), when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Case name as reported by the runner.
    pub name: String,
    /// Full classname / group from the report when present, for scenario-id matching.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classname: Option<String>,
    /// Pass, fail, or skipped.
    pub outcome: ReportOutcome,
}

/// One complete CI test run recorded against a repository commit (`kind = "ci_run"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CiRunRecord {
    #[serde(flatten)]
    pub envelope: Envelope,
    /// CI run identity and bound report summaries.
    pub ci: CiRun,
    /// Git commit the CI run executed against.
    pub commit: Sha,
    /// Tree hash of non-excluded code at `commit`, matching `EvidenceRecord.code_tree`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Whether the run executed on the repository's default branch.
    pub default_branch: bool,
    /// All test cases collected across the run's reports.
    pub cases: Vec<CiRunCase>,
}

impl CanonRecord for CiRunRecord {
    const KIND: RecordKind = RecordKind::CiRun;

    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::evidence::{CiReport, ReportFormat};
    use crate::records::tests::{envelope, round_trip_test};

    round_trip_test!(
        ci_run_record_round_trips,
        CiRunRecord {
            envelope: envelope(RecordKind::CiRun),
            ci: CiRun {
                provider: "github-actions".to_string(),
                run: "52478083146".to_string(),
                attempt: 1,
                url: "https://github.com/monotide-haus/canon/actions/runs/52478083146/attempts/1"
                    .to_string(),
                repository: "monotide-haus/canon".to_string(),
                sha: "3f2a91bc3f2a91bc3f2a91bc3f2a91bc3f2a91bc".to_string(),
                workflow: Some("Test".to_string()),
                job: Some("ci-run-record".to_string()),
                reports: vec![CiReport {
                    path: "junit/shard-1.xml".to_string(),
                    sha256: "a".repeat(64),
                    format: ReportFormat::Junit,
                    passed: 2,
                    failed: 0,
                    skipped: 0,
                }],
            },
            commit: Sha::parse("3f2a91bc3f2a91bc3f2a91bc3f2a91bc3f2a91bc").unwrap(),
            code_tree: Some("9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f1e0d".to_string()),
            default_branch: true,
            cases: vec![
                CiRunCase {
                    package: Some("canon-cli".to_string()),
                    name: "works_list_09".to_string(),
                    classname: Some("canon-cli::works_commands".to_string()),
                    outcome: ReportOutcome::Passed,
                },
                CiRunCase {
                    package: None,
                    name: "platformer.jump.01".to_string(),
                    classname: None,
                    outcome: ReportOutcome::Passed,
                },
            ],
        }
    );
}
