//! What `canon status` answers with: the report, its subjects and the next steps.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_model::paths;
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief::BriefStatus;
use crate::context::SpecCoverageSurface;
use crate::json_out::{Report, Warning};
use crate::role::Role;
use crate::stale_list::StaleEvidence;
#[cfg(doc)]
use crate::status::{subjects::Joins, NEXT_LIMIT};

/// The whole report, in the order it prints.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    pub status_version: u32,
    pub canon_version: &'static str,
    pub policy: PolicyStatus,
    /// Advisory mode (0.62): on or off, its date and its reason. `canon status` itself fills it; absent for a policy
    /// without the `advisory` key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advisory_mode: Option<crate::advisory::AdvisoryState>,
    /// One line per condition that makes the counts below incomplete or
    /// the gate weaker than it looks.
    pub warnings: Vec<String>,
    /// The same warnings with their codes: `meta.warnings` of the envelope. Not part of `data`.
    #[serde(skip)]
    pub coded_warnings: Vec<Warning>,
    /// Lifecycle order (proposed → retired), then subject id.
    pub subjects: Vec<SubjectSummary>,
    /// Scenario ids (latest generation) whose `@subject:` tag is absent.
    pub unowned: Vec<String>,
    /// Audit obligations and refutations (0.15 D3). Omitted when
    /// `require_audit` is off and no latest audit is refuted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audits: Option<AuditSummary>,
    /// What the lint rules of the policy say of the repository (0.72): `canon status` itself fills it, for a policy with a
    /// `lint` section; absent when no rule says anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lint: Option<LintStanding>,
    /// References of findings, evidence and subjects to a source nothing committed holds
    /// (0.30 `record-links`), in all and per kind of reference. Absent when they were not
    /// checked: a run that stopped early, or sources that could not be read (a warning says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dangling_references: Option<crate::references::DanglingSummary>,
    /// The files this run read, as the ledger's readers saw them (0.50): the sorted repository-relative paths, and `digest`, the sha256 of
    /// their lines `<path> <sha256 of the bytes read>`. The same repository state gives the same digest; a read file that changes changes it,
    /// a file nothing read does not. A file that could not be read is not in it, nor what canon keeps for itself under `.canon/index/`.
    /// Select `inputs.digest` alone with `--fields`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<StatusInputs>,
    /// Where the records are kept (0.51): `canon status` itself fills it; absent where canon.yaml cannot be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<StatusStorage>,
    /// Declarative roadmap and status snapshot health summary (0.60); absent when `roadmap:` is not configured in `canon.yaml`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roadmap: Option<crate::roadmap::RoadmapStatusSummary>,
    /// The writes answered as done that are missing since the git host of a server's records was put back (0.63):
    /// `canon status` itself fills it; absent when none is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_missing: Option<crate::missing::RecordsMissing>,
    /// The next steps, role-filtered: carried in `meta.next`, not in `data`; `nextOmitted` and `waitingOn` are in `data`.
    #[serde(skip)]
    #[schemars(skip)]
    pub next: Vec<NextStep>,
    /// How many further `next` entries the rules produced past
    /// [`NEXT_LIMIT`]: `data.nextOmitted`.
    #[serde(skip)]
    #[schemars(skip)]
    pub next_omitted: usize,
    /// With a declared role: how many steps each other owner holds
    /// (`human` for the steps only the human takes): `data.waitingOn`.
    #[serde(skip)]
    #[schemars(skip)]
    pub waiting_on: Option<BTreeMap<String, usize>>,
    /// Every step the rules produced, before the limit and the role
    /// filter: what [`crate::next`] scopes a write's `meta.next` from.
    #[serde(skip)]
    pub all_next: Vec<NextStep>,
    /// The subject each `all_next` entry belongs to (`None`: repo-wide).
    #[serde(skip)]
    pub step_subjects: Vec<Option<String>>,
    /// Scenario id → owning subject id.
    #[serde(skip)]
    pub scenario_owner: BTreeMap<String, String>,
    /// Change id → the subjects joined to it.
    #[serde(skip)]
    pub change_subjects: BTreeMap<String, Vec<String>>,
    /// Whether the ledger was read at all. False when canon.yaml or the
    /// ledger could not be loaded: nothing was examined (D3), so the run is
    /// `unverifiable` rather than a report of empty counts.
    #[serde(skip)]
    pub examined: bool,
}

impl Report for StatusReport {
    /// 1.4 (0.72): the optional `lint`, `policy.lint` and `audits.warned`; 1.3 (0.70): the optional `subjects[].staleEvidence`; 1.2 (0.62): the optional `danglingReferences.settled` and
    /// `advisoryMode`; 1.1 (0.51): the optional `storage`.
    const SCHEMA_VERSION: &'static str = "1.4";
}

/// [`StatusReport::lint`]. What a rule says at `info` or `hint` is `canon gate check`'s alone to tell.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LintStanding {
    /// What `canon gate check` fails on, of the rules at `error`.
    pub violations: Vec<LintLine>,
    /// How many warnings each rule at `warn` has.
    pub warned: BTreeMap<String, usize>,
}

/// One violation of a lint rule.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LintLine {
    pub rule: &'static str,
    pub level: canon_gate::lint::Level,
    pub subject: String,
    pub message: String,
}

/// Where the records are kept (0.51).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StatusStorage {
    /// `local` (in the product repository) or `remote` (on a canon server).
    pub mode: &'static str,
}

impl StatusStorage {
    /// The storage of the repository at `repo`; `None` when canon.yaml cannot be read.
    pub(crate) fn of(repo: &Path) -> Option<Self> {
        crate::stores::read_storage(&repo.join("canon.yaml")).ok()?;
        let mode = if canon_store::code_commit::records_ref().is_some() {
            "remote"
        } else {
            "local"
        };
        Some(Self { mode })
    }
}

/// Where audits stand (0.15 D3).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditSummary {
    /// In-scope scenarios `audit-missing` sampled (0 below `warn`).
    pub sampled: usize,
    /// Sampled scenarios whose latest audit is `confirmed`.
    pub confirmed: usize,
    /// Sampled scenarios still owing an audit: none recorded, or the
    /// latest is `indeterminate`. Empty at `warn`, which only counts them ([`Self::warned`]).
    pub owed: Vec<AuditEntry>,
    /// How many sampled scenarios owe an audit `audit-missing` only warns of (0.72); absent when none does.
    #[serde(skip_serializing_if = "is_zero")]
    pub warned: usize,
    /// Every scenario whose latest audit is `refuted` (`false-success`),
    /// sampled or not.
    pub refuted: Vec<AuditEntry>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub scenario: String,
    pub project_id: String,
    /// `missing`, `indeterminate`, or `refuted`.
    pub state: &'static str,
    /// The latest audit's evaluator, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evaluator: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PolicyStatus {
    /// Whether `.canon/policy.yaml` exists.
    pub present: bool,
    /// The effective `spec_coverage` section, keyed like `policy.yaml`
    /// (the same shape `canon context --json` prints); `null` when absent.
    pub spec_coverage: Option<SpecCoverageSurface>,
    /// The rules the policy's `lint` section writes (0.72); absent without the section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lint: Option<Vec<crate::lint_view::RuleLine>>,
    /// The policy's level (0.16 D3, [`crate::policy_level::detect`]):
    /// `light`, `standard`, `strict`, or `custom`; `null` when the
    /// policy is absent.
    pub level: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectSummary {
    pub id: String,
    pub title: String,
    pub status: &'static str,
    /// Owned scenarios the gate counts (after `exclude_lanes`).
    pub scenarios: usize,
    /// Owned scenarios `exclude_lanes` removes from every count.
    pub excluded: usize,
    /// Counted scenarios with a verification judgment.
    pub evidenced: usize,
    /// Counted scenarios that have a verification, at least one faithful validation, and no divergent validation (0.58a F3).
    pub validated: usize,
    /// Counted scenarios whose latest verification or validation is divergent and uncovered (0.58a F3).
    pub divergent: usize,
    /// Counted divergent scenarios a reviewer accepted as known gaps
    /// (`canon divergences accept`) whose acceptance still holds, each as
    /// `accepted-divergence <id> — <tracking> (expires <date>)`. They are
    /// not in `divergent`; omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accepted_divergences: Vec<String>,
    /// Counted scenarios with a qualifying review under the
    /// `require_review` rule (any current signed review when it is off).
    pub reviewed: usize,
    /// Counted scenarios whose only signed reviews are stale: pinned to a
    /// spec or evidence that has since changed (0.15 D1).
    pub stale_reviews: usize,
    /// Counted scenarios whose latest reviews are all `indeterminate` or
    /// `unavailable` (0.15 D4).
    pub unsigned_reviews: usize,
    /// Whether `require_review` covers this subject's status or the next
    /// one on the chain, i.e. whether its reviews are due now.
    pub review_due: bool,
    /// Open blocker findings on the subject's adopted changes.
    pub open_blockers: usize,
    pub missing_cases: Vec<MissingCase>,
    /// The briefs the subject answers for (0.31): one entry per adopted
    /// change that is tagged by one of its scenarios, has an `Approved:`
    /// line, or is a chore, in adoption order, each with whether it reads as
    /// approved, why it governs and what `canon briefs check` found. A subject
    /// with no such change has the one entry of its newest adopted change,
    /// which its reopen, ship and evidence wait on for a first approval, with
    /// no `reason` (or, adopting no change, an entry with no `change`).
    /// Present for `building`, `verifying` and `shipped` subjects, and for a
    /// `proposed` subject whose change has a brief to answer; omitted when
    /// empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub briefs: Vec<BriefStatus>,
    /// The briefs of [`Self::pending_drafts`]: the next step's input, not part of the report.
    #[serde(skip)]
    pub draft_briefs: Vec<BriefStatus>,
    /// The adopted changes that are pending drafts ([`crate::brief::governing`]):
    /// never approved, not a chore, and no scenario of the subject tagged
    /// `@flow:<change>.*` for them, so reopen, evidence and ship do not read
    /// them. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pending_drafts: Vec<String>,
    /// For a `shipped` subject, what makes its gate red now (0.18 D3):
    /// what the `verifying → shipped` guard would refuse it on
    /// ([`crate::subject::shipped_gate_gaps`], the same checks), one
    /// phrase per failure class: `<n> <class> (first: <subject>)`; a
    /// `spec_coverage.require_ci_run` violation adds its reason:
    /// `<n> <class>: <reason> (first: <subject>)` (0.40), and for any
    /// other subject whose status that policy's scope covers, it is the
    /// only source. Status then names the reopen command (shipped; the
    /// brief review alone when nothing else is missing) or the CI record to
    /// make. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub red: Vec<String>,
    /// What the rules at `warn` say of the subject where [`Self::red`] is what they say at `error`: counted in
    /// [`StatusReport::lint`], not part of the report by itself.
    #[serde(skip)]
    #[schemars(skip)]
    pub told: Vec<canon_gate::Violation>,
    /// Whether an unapproved brief holds the subject back (`brief-unapproved` at `error`). Not part of the report.
    #[serde(skip)]
    pub brief_holds: bool,
    /// Whether a red `shipped` subject has to be reopened: something other than a brief review is missing. Not part of the report.
    #[serde(skip)]
    pub reopens: bool,
    /// The blockers closed `fixed` that wait for a brief review (0.61.4): the next step's input, not part of the report.
    #[serde(skip)]
    pub brief_waits: Vec<crate::reverify::BriefWait>,
    /// The blockers closed `fixed` whose fix nobody else looked at yet (0.68): the next step's input, not part of the report.
    #[serde(skip)]
    pub look_waits: Vec<crate::reverify::LookWait>,
    /// How many of the subject's counted `@proof:live` scenarios still wait for live evidence (0.56): their newest declared evidence is
    /// not `live` with an environment, or they have none yet. Read whatever the policy says. Omitted when none waits.
    #[serde(skip_serializing_if = "is_zero")]
    pub live_proof_waiting: usize,
    /// The flow steps of the briefs of every tagged change the subject answers
    /// for, with the scenarios tagged `@flow:<change>.<F-id>` (0.19 D4, 0.31).
    /// Omitted for a brief with no flow steps (a legacy brief) or no brief.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flow: Vec<FlowStep>,
    /// What the subject must be re-verified for before it ships (0.22 D2,
    /// [`crate::reverify`]): the next step's input, not part of the report.
    #[serde(skip)]
    pub reverify: Vec<crate::reverify::Gap>,
    /// Approved chore changes with no qualifying change-level review (0.23 D5).
    pub chore_reviews: Vec<(canon_model::ChangeId, String)>,
    /// The changes a human closed (0.42 `change-drop`) that this subject adopted: they read as absent from the
    /// subject's change list. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub set_aside_changes: Vec<SetAsideChange>,
    /// The scenarios this subject owns that only closed changes made: no check asks for them. Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub set_aside_scenarios: Vec<SetAsideScenario>,
    /// The adopted changes an agent recorded as replaced, or as replacing another (`changes link --replaced-by`). Omitted
    /// when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced_changes: Vec<ReplacedChange>,
    /// The JUnit totals of the evidence bound to the subject's scenarios (0.50): the tests and failures of each distinct JUnit report the
    /// latest evidence of a counted scenario binds, and the latest `at` among that evidence. Omitted when no JUnit report could be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceTotals>,
    /// Who approved the subject's newest approved brief, and when (0.50): the `Approved:` line of the most recently approved brief among the
    /// changes it answers for. Omitted when no brief is approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<SubjectApproval>,
    /// Of each scenario of the subject whose evidence the code moved under, the changed paths (0.70,
    /// [`crate::stale_list`]). Omitted when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale_evidence: Vec<StaleEvidence>,
}

/// [`SubjectSummary::evidence`].
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceTotals {
    pub tests: u64,
    pub failures: u64,
    /// The latest `at` (UTC, RFC 3339) of the evidence the totals come from.
    pub run_at: String,
}

/// [`SubjectSummary::approval`].
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectApproval {
    pub approved_by: String,
    /// When the line says it was approved (UTC, RFC 3339).
    pub at: String,
    /// Present when an agent recorded the approval for the human.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelayStatus>,
}

/// [`SubjectApproval::relay`]: the tool, and the `ref` of `approval-relay.json` for the approved digest, when there is one.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ApprovalRelayStatus {
    pub tool: String,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// [`StatusReport::inputs`].
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct StatusInputs {
    pub digest: String,
    pub files: Vec<String>,
}

impl StatusInputs {
    /// From what the run read (`canon_store::eio::tap::finish`): the files under `repo`, sorted by their relative path. What is
    /// kept under [`paths::INDEX_DIR`] is derived from them, and is there or not by what ran before.
    pub(crate) fn of(repo: &Path, read: BTreeMap<PathBuf, String>) -> Self {
        let root = std::path::absolute(repo).unwrap_or_else(|_| repo.to_path_buf());
        let mut lines: Vec<(String, String)> = read
            .into_iter()
            .filter_map(|(path, sha)| {
                let relative = path.strip_prefix(&root).ok()?;
                (!relative.starts_with(paths::INDEX_DIR)).then(|| {
                    (
                        relative
                            .components()
                            .map(|part| part.as_os_str().to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("/"),
                        sha,
                    )
                })
            })
            .collect();
        lines.sort();
        let text: String = lines
            .iter()
            .map(|(path, sha)| format!("{path} {sha}\n"))
            .collect();
        use sha2::Digest as _;
        Self {
            digest: format!("sha256:{:x}", sha2::Sha256::digest(text.as_bytes())),
            files: lines.into_iter().map(|(path, _)| path).collect(),
        }
    }
}

/// One closed change of a subject ([`SubjectSummary::set_aside_changes`]).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetAsideChange {
    pub change: String,
    /// `deferred` or `dropped`.
    pub state: String,
    pub reason: String,
    pub refs: Vec<String>,
    pub approver: String,
    /// When the decision was recorded (UTC, seconds).
    pub at: String,
}

/// One change of [`SubjectSummary::replaced_changes`].
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplacedChange {
    pub change: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced_by: Vec<crate::links::Replacement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaces: Vec<crate::links::Replacement>,
    /// For a replaced change that is neither closed nor shipped: the command that gives it up. A person decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_command: Option<String>,
}

/// One set-aside scenario of a subject ([`SubjectSummary::set_aside_scenarios`]).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetAsideScenario {
    pub scenario: String,
    pub project: String,
    /// The closed changes that made it.
    pub changes: Vec<String>,
}

/// One flow step of the brief and what covers it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowStep {
    /// `F1`.
    pub id: String,
    /// The change whose brief defines it.
    pub change: String,
    pub scenarios: Vec<FlowScenarioState>,
    /// `no scenario` and/or `no failure case`; empty when covered.
    pub gaps: Vec<&'static str>,
}

/// One scenario covering a flow step, with the evidence and review state
/// the gate reads for it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowScenarioState {
    pub id: String,
    pub title: String,
    /// Tagged `@case:failure`.
    pub failure: bool,
    /// Has a ledger verdict ([`Joins::verdict_state`]).
    pub evidenced: bool,
    /// `reviewed`, or the review gap's kind: `missing`, `stale`,
    /// `unsigned`, `not-distinct`; `not-indexed` when the scenario index
    /// has no record for the id yet (`canon inventory sync`).
    pub review: &'static str,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MissingCase {
    /// The `specs.roots[]` id the surface lives under.
    pub project_id: String,
    /// `<area>.<surface>`.
    pub surface: String,
    pub case: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NextStep {
    /// A canon command line when `actor` is `agent`; what to get from
    /// the human when it is `human`.
    pub command: String,
    pub why: String,
    pub actor: StepActor,
    /// Who in the role set carries the step out (0.21 D3); `null` for a
    /// `human` step.
    pub role: Option<Role>,
}

/// Who carries out a `next` step (0.16 D1). The only `human` step is
/// getting a brief approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StepActor {
    Agent,
    Human,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// atip.release050.18: the code trees kept between calls are read or not by what ran before and by the age of the files, so
    /// they are none of the inputs.
    #[test]
    fn what_canon_keeps_for_itself_is_no_input() {
        let repo = Path::new("/repo");
        let read = |paths: &[&str]| {
            let read = paths.iter().map(|path| (repo.join(path), "0".repeat(64)));
            StatusInputs::of(repo, read.collect())
        };
        let alone = read(&["canon.yaml", ".canon/policy.yaml"]);
        let beside = read(&[
            "canon.yaml",
            ".canon/policy.yaml",
            paths::CODE_TREE_FILE,
            paths::CODE_INDEX_FILE,
        ]);
        assert_eq!(beside.files, [".canon/policy.yaml", "canon.yaml"]);
        assert_eq!(beside.digest, alone.digest);
    }
}
