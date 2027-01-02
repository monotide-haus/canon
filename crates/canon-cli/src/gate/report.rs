//! What `canon gate check` answers with: the report types of the check and the row of one violation.

use canon_gate::lint::Level;
use canon_model::ChangeId;
use canon_store::code_commit;
use schemars::JsonSchema;
use serde::Serialize;

use crate::pull_request::{PullRequest, Verdict};

/// One violation of `canon gate check`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateViolation {
    pub class: &'static str,
    pub subject: String,
    pub message: String,
    /// The grep-stable wire line: `<class> <subject> — <message>`.
    pub line: String,
    /// The name of the violation's reason, for a class that has several: a reader counts on it and never reads it back
    /// out of `message`. `ship_unproven` is an `open-blocker` an older brief approval would settle, had the history
    /// proven the ship.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The lint rule the violation is of (0.73); absent for one no level reaches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<&'static str>,
    /// The level the rule is broken at: `error` in `violations`, below it in `warnings`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
}

/// How many earlier records one lint rule judged more leniently than the policy in force says.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GatePassedOver {
    pub rule: &'static str,
    pub count: usize,
}

/// A lint rule the policy sets below its default.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateLowered {
    pub rule: &'static str,
    pub level: Level,
}

/// A condition `canon gate check` reports without failing on it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAdvisory {
    /// `spec_coverage_off`, `policy_approval`, `chore_code_scopes`, `code_scopes`, `staleness_unresolvable`, `stale_evidence`, `missing_tests`, `untold_tests`, `evidence_binding`, `review_waivers`, `accepted_divergence`, `unmigrated_review`, `unjudged_workflows`, `approval_carried`, `brief_overrides`, `unstored_attachments`, `advisory_off`, `advisory_records`, `record-unreadable`, `concurrent_events`, `items_compared`, `items_not_compared`, `milestone_items`, `item_text_lost`, `unknown_scenarios`, `roadmap_missing` or `feature_without_scenario`.
    pub kind: String,
    pub message: String,
    pub items: Vec<String>,
}

/// ALCOA+ `Original` evidence provenance grouping (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaOriginal {
    pub report_bound: usize,
    pub artifact_only: usize,
    pub no_bound_source: usize,
    pub no_digest: usize,
}

/// ALCOA+ `Complete` scenario verification completeness summary (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaComplete {
    pub total_scenarios: usize,
    pub unverified_scenarios: usize,
    pub spec_coverage_configured: bool,
}

/// ALCOA+ summary reported by `canon gate check` (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaSummary {
    pub original: GateAlcoaOriginal,
    pub complete: GateAlcoaComplete,
    pub inconsistent: usize,
}

/// A previously verified formal property or theorem no longer verified by the cell's latest evidence.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateRemovedProperty {
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub model_path: String,
    pub property: String,
}

/// An explicit assumption added to a formal check since the reviewed (or earliest) formal baseline.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAddedAssumption {
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub model_path: String,
    pub property: String,
    pub assumption: String,
}

/// `canon gate check`: violations and advisories. On exit 1 the report stays in `data`.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateCheckReport {
    /// Whether nothing fails the check; `true` too when no change is linked to the pull request and its range raises no
    /// workflow trigger.
    pub clean: bool,
    /// Present (`true`) when nothing was examined, so a vacuous pass does not read as clean, and when what the check asks
    /// about could not be read (`reasons`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unverifiable: Option<bool>,
    /// What a check of a pull request or of a named commit came to (0.63); absent from any other check.
    #[serde(flatten)]
    pub asked: Option<GateAsked>,
    /// Formal properties or theorems removed since the reviewed (or earliest) formal baseline; absent when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed_properties: Vec<GateRemovedProperty>,
    /// Explicit assumptions added to formal checks since the reviewed (or earliest) formal baseline; absent when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub added_assumptions: Vec<GateAddedAssumption>,
    /// What fails the check.
    pub violations: Vec<GateViolation>,
    /// What the lint rules below `error` say (0.73) and the process problems advisory mode lets pass (0.62), shaped like
    /// violations; absent when there is none and the mode is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<GateViolation>>,
    /// The lint rules that judged earlier records by what was approved when they were written (0.73); absent when none did.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub passed_over: Vec<GatePassedOver>,
    /// The lint rules below their default (0.73), whether or not anything breaks them; absent when none is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lowered: Vec<GateLowered>,
    /// Advisory mode, while it is on (0.62).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advisory_mode: Option<GateAdvisoryMode>,
    /// The waivers among the answers to the requirements a `--diff` check met (0.62.3): a waiver speaks for the other
    /// changes of the pull request.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waived_requirements: Vec<GateWaivedRequirement>,
    /// The requirements of a `--diff` check that the `touches` of the briefs asked of some changes and not of others
    /// (0.73); absent when each was asked of all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub trigger_claims: Vec<GateTriggerClaim>,
    pub advisories: Vec<GateAdvisory>,
    /// ALCOA+ evidence provenance, completeness, and consistency summary (0.58a F3).
    pub alcoa: GateAlcoaSummary,
    /// The writes answered as done that are missing since the git host of a server's records was put back (0.63);
    /// absent when none is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_missing: Option<crate::missing::RecordsMissing>,
    /// Of each scenario whose evidence the code moved under, the changed paths (0.70); absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale_evidence: Vec<crate::stale_list::StaleEvidence>,
}

/// The part of the report of a check of a pull request or of a named commit (0.63).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAsked {
    pub verdict: Verdict,
    /// The commit that was judged, by its full id; absent when the working tree was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Why the verdict is `unverifiable`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<GatePullRequest>,
}

/// The pull request a check judged.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GatePullRequest {
    pub number: u64,
    /// `<owner>/<name>`; absent when the check was asked about a bare number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The changes linked to it, which are the ones judged.
    pub changes: Vec<String>,
    /// The changes that were linked to it and are not any more.
    pub unlinked: Vec<String>,
    /// The links with this number in another repository; their changes are not judged.
    pub not_counted: Vec<crate::links::NotCounted>,
    /// The settings, texts and links written after the approval of these changes, and of the unlinked ones their
    /// unlinking.
    pub moved_since_approval: Vec<crate::pull_request::Moved>,
}

impl GateAsked {
    /// `None` when the check names neither a pull request nor a commit: the answer is then the one of 0.62.
    pub(crate) fn of(
        pull_request: Option<&PullRequest>,
        verdict: Verdict,
        reasons: Vec<String>,
    ) -> Option<Self> {
        let commit = code_commit::named().map(str::to_string);
        (pull_request.is_some() || commit.is_some()).then(|| Self {
            verdict,
            commit,
            reasons,
            pull_request: pull_request.map(|asked| {
                let names = |changes: &[ChangeId]| {
                    changes
                        .iter()
                        .map(|change| change.as_str().to_string())
                        .collect()
                };
                GatePullRequest {
                    number: asked.asked.number,
                    repository: asked.asked.repository.clone(),
                    changes: names(&asked.changes),
                    unlinked: names(&asked.unlinked),
                    not_counted: asked.not_counted.clone(),
                    moved_since_approval: asked.moved.clone(),
                }
            }),
        })
    }
}

impl crate::reports::Report for GateCheckReport {
    /// 1.1 (0.62): the optional `warnings` and `advisoryMode`. 1.2 (0.62.3): the optional `waivedRequirements`. What 0.63
    /// adds is in the answers to the new arguments and environment only, so every other answer keeps its bytes. 1.3
    /// (0.70): the optional `waivedRequirements[].reason` and `staleEvidence`. 1.4 (0.73): the optional `rule` and `level` of a
    /// violation, `passedOver`, `lowered` and `triggerClaims`. 1.5 (0.78): the optional `removedProperties` and
    /// `addedAssumptions` formal-check summaries.
    const SCHEMA_VERSION: &'static str = "1.5";
}

/// A requirement a waiver is among the answers to: whose waiver, and why.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateWaivedRequirement {
    /// The trigger id.
    pub trigger: String,
    /// The change the waiver is recorded on.
    pub change: String,
    /// The workflow role that waived.
    pub role: String,
    /// The `waive_reasons` entry the waiver stands on, when it names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub rationale: String,
}

/// Who a requirement a trigger raises was asked of, where the `touches` of the briefs left a change out, or where a change's
/// `touches` did not count for its answer (0.73).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateTriggerClaim {
    /// The trigger id.
    pub trigger: String,
    /// The changes it was asked of.
    pub asked: Vec<String>,
    /// The changes it was not asked of: their `touches` names none of the files that raised it, and other changes name
    /// every one.
    pub not_asked: Vec<String>,
    /// The changes whose `touches` leaves no other change out, their answer being older than the first change of a file it
    /// names; absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answered_before: Vec<String>,
    /// The changes whose `touches` leaves no other change out, the dates that would say whether their answer is newer
    /// than the files it names not being readable; absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub undated: Vec<String>,
}

impl GateTriggerClaim {
    /// What `canon gate check --diff` says of it.
    pub(crate) fn line(&self) -> String {
        let named = |changes: &[String]| format!("`{}`", changes.join("`, `"));
        let mut line = format!("  {}: asked of {}", self.trigger, named(&self.asked));
        if !self.not_asked.is_empty() {
            line.push_str(&format!(
                "; not of {}, whose `touches` names none of the files that raised it",
                named(&self.not_asked)
            ));
        }
        if !self.answered_before.is_empty() {
            line.push_str(&format!(
                "; answer older than the files, so `touches` not counted: {}",
                named(&self.answered_before)
            ));
        }
        if !self.undated.is_empty() {
            line.push_str(&format!(
                "; dates could not be read, so `touches` not counted: {}",
                named(&self.undated)
            ));
        }
        line.push('\n');
        line
    }
}

/// Advisory mode as `canon gate check` ran under it (0.62).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAdvisoryMode {
    /// The last day of the mode (`YYYY-MM-DD`, UTC).
    pub until: String,
    /// The policy's reason.
    pub reason: String,
    /// How many entries of `warnings` the mode let pass.
    pub warned: usize,
    /// In the last days of the mode: what blocks from the day after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<crate::advisory::Ending>,
}

pub(crate) fn violation_row(violation: canon_gate::Violation) -> GateViolation {
    GateViolation {
        class: violation.class.as_str(),
        line: violation.line(),
        rule: violation.rule().map(canon_gate::RuleId::as_str),
        level: violation.level(),
        subject: violation.subject,
        message: violation.detail,
        reason: violation.reason,
    }
}
