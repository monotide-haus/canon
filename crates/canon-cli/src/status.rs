//! `canon status [--repo <dir>] [--json]`: where this repo stands and
//! what to do next.
//!
//! `canon context` answers what CAN be authored; this answers what HAS
//! been: the policy's level (0.16 D3, [`crate::policy_level`]), each
//! subject's scenario, evidence and review counts, its open
//! blockers and missing required cases, the scenarios no subject owns,
//! the audit obligations `spec_coverage.require_audit` sampled and every refuted
//! audit (0.15 D3), and a short `next:` list of concrete commands.
//!
//! # One set of joins
//! Every count is read through the joins the gate itself uses, over a
//! [`GateContext`] loaded exactly as `canon gate check` loads it:
//! [`subject_scenarios`] for ownership, [`latest_verdicts`] for evidence
//! (the `verifying → shipped` gate's verdict fold), [`case_gaps`] for
//! required cases, [`review_gap`] for review (the `require_review` rule)
//! and [`open_blockers`] for findings. `spec_coverage.exclude_lanes`
//! removes scenarios from the counts as it does from the gate. Nothing is
//! re-derived here, so status and the gate cannot disagree about a gap.
//!
//! # A read
//! Status always exits `0` and writes nothing. A problem reading the
//! repo is reported as a warning with the command that fixes it.
//!
//! # `next:`
//! Deterministic rules over the counts, at most [`NEXT_LIMIT`] entries
//! (the rest are counted, never listed). Subjects are visited closest to
//! done first: verifying, building, specced, proposed, then shipped.
//!
//! # Roles and the write commands (0.21 D2, D3)
//! Every step carries the `role` that takes it (`null` for the `human`
//! step). With a declared role ([`crate::role::Role::current`]) `next`
//! keeps that role's steps (the orchestrator's also include the human
//! step) and `waitingOn` counts the rest per role, `human` included;
//! unset, nothing is filtered. A successful write command does not call
//! this module's renderer: [`crate::next`] reads [`StatusReport::all_next`]
//! (the steps before the limit and the role filter) and keeps the ones
//! about the subject it touched, so a write and `canon status` share one
//! set of rules.
//!
//! # The brief (0.16 D1, M7; 0.17 D3)
//! One human answer approves a subject's scope: its brief and the
//! policy. [`crate::brief::brief_of`] decides whether a subject's brief
//! is approved, and the `verifying → shipped` guard of `canon subjects
//! move` and `canon evidence add` refuse on the same call, so status
//! and the guards cannot disagree. A subject whose newest change has a
//! brief to answer (its `.canon/changes/<change>/brief.md`)
//! and no `Approved:` line in the canon `brief.md` (the brief is
//! enforced) gets the one `human` step status ever emits once `canon briefs
//! check` has no blocker left for it (0.22 D4); while it has some, the
//! subject's step is the planner's `canon briefs check <slug>`,
//! `N blocker(s): write the brief`. With no blocker but advisories left
//! (0.26 D4), a planner step to polish the brief
//! (`canon skills get brief-polish`) and re-run `canon briefs check` comes
//! first, naming the count and the top rule ids; the human step stays after
//! it (advisories never refuse an approval). Those steps are the
//! subject's only ones, whatever its status: the agent stops and reports
//! the brief, and nothing is built or attested for the subject (no
//! `features create`, `scenarios create`, `evidence add`, review or status
//! advance) before the human answers. The step names the canon file to
//! write, with its `Source:` pointer for an external plan. With no brief
//! to answer, the `brief:` line still says not approved, as an advisory,
//! and nothing is withheld. A `proposed` subject shows its brief once its
//! newest change has one. Evidence attested under a brief
//! override is listed as a warning ([`crate::brief::override_lines`]).
//! Every other step is the agent's.
//!
//! # The move to shipped is named only when it would be made (0.68)
//! A `verifying` subject no gap rule has a step for is asked what `canon
//! subjects move <id> --to shipped` would refuse it on
//! ([`crate::subject::ship_refusals`], the move's own checks): the first
//! reason and its command are the step, the rest a count. A subject with
//! another step pays for none of it.
//!
//! # A shipped subject whose gate went red (0.18 D3)
//! Evidence, specs and reviews keep moving after a subject ships. A
//! `shipped` subject that the `verifying → shipped` guard would now
//! refuse ([`crate::subject::shipped_gate_gaps`], the guard's own checks:
//! ownership, verdicts, required cases, audits, and the review guard,
//! open blockers only under `block_on_findings`, where `require_review`
//! covers `shipped`) is flagged red ([`SubjectSummary::red`]), and its
//! only step is the reopen, `canon subjects move <id> --to verifying
//! --reason …`: the follow-up goes into its approved change as tasks,
//! then scenario, evidence and review, and it ships again through every
//! guard. A subject's changes are joined from both sides
//! ([`subject_change_ids`]), so a change shared by two subjects counts
//! its blockers against both.
//!
//! # No bookkeeping steps (0.16 M6)
//! A stale scenario index is read as a refresh would leave it, in memory
//! ([`crate::inventory::overlay_stale_index`]; `status` is a read command and
//! writes nothing), so no step says "then `canon inventory sync`": the sync
//! step appears only when the refresh would be refused (a format violation or a duplicate id), and
//! `canon inventory sync` names why (see Failing closed). The evidence step names
//! `canon gate promote` only when `canon.yaml` keeps writes staged
//! (`write.promote: manual`, the default without a `write:` key).
//!
//! # Failing closed
//! Status never suggests progress the gate would refuse. A spec root
//! whose changed `.feature` files the index refresh could not take
//! ([`crate::inventory::unrefreshable_roots`], the decision `canon gate
//! check` and the ship guard also fail on) makes `canon inventory sync`
//! the only step, since every count would describe the old specs. A corpus kind
//! routed away from the rung status reads (`scenario`, `subject`,
//! `review`, `finding`) would read as empty, so status then lists only
//! the routing repair, like the ship gate and `spec_coverage` refuse
//! rather than judge an empty corpus. An unusable `spec_coverage`
//! section is a blocking gap: the policy repair comes first and no
//! subject is suggested to move on until `canon gate check` can run.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use canon_gate::audit;
use canon_gate::policy::subject_status_name;
use canon_gate::remedy::{brief_review_step, is_reverify, look_step};
use canon_gate::review_gate::active_require_review;
use canon_gate::review_gate::{open_blockers, review_gap, BriefStep, Look, ReviewGapKind};
use canon_gate::review_round_cap::{plan_review_ids, stage_of};
use canon_gate::spec_coverage::{
    case_gaps, latest_scenarios, latest_subjects, subject_change_ids, subject_scenarios,
};
use canon_gate::staleness::StaleCell;
use canon_gate::{
    latest_verdicts, CellKey, GateContext, GateCtx, LedgerEntry, PolicyDiagnostic,
    PolicyResolution, RequireReview, SpecCoverage,
};
use canon_model::{
    AuditResult, ChangeId, EvidenceVerdict, Finding, FindingStage, ProjectId, RecordKind, Scenario,
    ScenarioId, Subject, SubjectStatus,
};
use canon_policy::SchemaRegistry;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief::BriefStatus;
use crate::cli_error::CliErrorExt as _;
use crate::context::{resolve_repo_root, spec_coverage_surface, SpecCoverageSurface};
use crate::inventory::{load_spec_roots, scan_feature_corpus};
use crate::json_out::{Report, Warning};
use crate::next::Scope;
use crate::role::Role;
use crate::stale_list::StaleEvidence;

/// `canon status --json`'s shape version. Bumped when a field changes
/// meaning or is removed; an added field does not bump it. `2` (0.16):
/// a `next` entry's `command` is a canon command line only when its
/// `actor` is `agent`. `3` (0.17): `brief.proposal` is removed; the canon
/// `brief.md` is `brief.brief`, with `briefExists` and `source`. `4` (0.31):
/// a subject's `brief` is replaced by `briefs`, one entry per change the
/// subject answers for (tagged, approved or chore), each with its `status`
/// and `reason`; `pendingDrafts` holds only drafts, and `flow` the steps of
/// every tagged change. `5` (0.58a): subjects gain `validated` (verification +
/// faithful validation with no divergent validation), and `divergent`/`accepted`
/// follow the 0.58a F3 verification+validation decision table.
const STATUS_VERSION: u32 = 5;

/// The most `next:` entries status prints.
pub const NEXT_LIMIT: usize = 5;

/// Lifecycle order: how subjects are grouped in the report.
const DISPLAY_ORDER: [SubjectStatus; 6] = [
    SubjectStatus::Proposed,
    SubjectStatus::Specced,
    SubjectStatus::Building,
    SubjectStatus::Verifying,
    SubjectStatus::Shipped,
    SubjectStatus::Retired,
];

/// Closest to done first: the order the `next:` rules visit subjects.
const NEXT_ORDER: [SubjectStatus; 5] = [
    SubjectStatus::Verifying,
    SubjectStatus::Building,
    SubjectStatus::Specced,
    SubjectStatus::Proposed,
    SubjectStatus::Shipped,
];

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
    /// References of findings, evidence and subjects to a source nothing committed holds
    /// (0.30 `record-links`), in all and per kind of reference. Absent when they were not
    /// checked: a run that stopped early, or sources that could not be read (a warning says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dangling_references: Option<crate::references::DanglingSummary>,
    /// The files this run read, as the ledger's readers saw them (0.50): the sorted repository-relative paths, and `digest`, the sha256 of
    /// their lines `<path> <sha256 of the bytes read>`. The same repository state gives the same digest; a read file that changes changes it,
    /// a file nothing read does not. A file that could not be read is not in it. Select `inputs.digest` alone with `--fields`.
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
    /// 1.3 (0.70): the optional `subjects[].staleEvidence`; 1.2 (0.62): the optional `danglingReferences.settled` and
    /// `advisoryMode`; 1.1 (0.51): the optional `storage`.
    const SCHEMA_VERSION: &'static str = "1.3";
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
    fn of(repo: &Path) -> Option<Self> {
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
    /// In-scope scenarios `spec_coverage.require_audit` sampled (0 when
    /// it is off).
    pub sampled: usize,
    /// Sampled scenarios whose latest audit is `confirmed`.
    pub confirmed: usize,
    /// Sampled scenarios still owing an audit: none recorded, or the
    /// latest is `indeterminate`.
    pub owed: Vec<AuditEntry>,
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
    /// From what the run read (`canon_store::eio::tap::finish`): the files under `repo`, sorted by their relative path.
    fn of(repo: &Path, read: BTreeMap<PathBuf, String>) -> Self {
        let root = std::path::absolute(repo).unwrap_or_else(|_| repo.to_path_buf());
        let mut lines: Vec<(String, String)> = read
            .into_iter()
            .filter_map(|(path, sha)| {
                path.strip_prefix(&root).ok().map(|relative| {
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

/// The latest evidence of a scenario that binds a JUnit report: when it was written, and each report as `(path, sha256)`.
struct JunitEvidence {
    at: chrono::DateTime<Utc>,
    reports: Vec<(String, String)>,
}

/// The JUnit evidence of every scenario, by `(project, scenario)`: the latest record of the scenario, kept when it binds a JUnit report.
fn junit_index(ctx: &GateContext) -> BTreeMap<(String, String), JunitEvidence> {
    let mut latest: BTreeMap<(&str, &str), &canon_model::EvidenceRecord> = BTreeMap::new();
    for record in &ctx.evidence {
        let (Some(project), Some(scenario)) =
            (record.project_id.as_ref(), record.scenario_id.as_ref())
        else {
            continue;
        };
        let slot = latest
            .entry((project.as_str(), scenario.as_str()))
            .or_insert(record);
        if record.envelope.at > slot.envelope.at {
            *slot = record;
        }
    }
    latest
        .into_iter()
        .filter_map(|((project, scenario), record)| {
            let mut reports: Vec<(String, String)> = record
                .attachments
                .iter()
                .filter(|a| a.format == Some(canon_model::ReportFormat::Junit))
                .map(|a| (a.path.clone(), a.sha256.clone()))
                .collect();
            reports.sort();
            reports.dedup();
            (!reports.is_empty()).then(|| {
                (
                    (project.to_string(), scenario.to_string()),
                    JunitEvidence {
                        at: record.envelope.at,
                        reports,
                    },
                )
            })
        })
        .collect()
}

/// `(tests, failures)` of the JUnit report bound as `path` with `sha256`: from the artifact store, else the working tree, either only when
/// its bytes are the ones the record names. `None` when no copy reads, or what reads is no JUnit report.
fn junit_totals(repo: &Path, path: &str, sha256: &str) -> Option<(u64, u64)> {
    let stored = canon_gate::artifact_store::blob_path(repo, sha256);
    let bytes = std::iter::once(stored)
        .chain(canon_gate::artifact_store::working_tree_path(repo, path))
        .find_map(|candidate| {
            canon_store::eio::read(&candidate)
                .ok()
                .filter(|bytes| crate::brief_approve::sha256_hex(bytes) == sha256)
        })?;
    let cases = crate::evidence_attach::parse_junit(&String::from_utf8(bytes).ok()?).ok()?;
    Some((
        cases.len() as u64,
        cases
            .iter()
            .filter(|case| case.outcome == canon_model::ReportOutcome::Failed)
            .count() as u64,
    ))
}

/// [`SubjectSummary::evidence`] of the counted scenarios of a subject.
fn evidence_totals(
    repo: &Path,
    counted: &[&Scenario],
    derived: &Derived<'_>,
) -> Option<EvidenceTotals> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let (mut tests, mut failures, mut latest) = (0u64, 0u64, None::<chrono::DateTime<Utc>>);
    for scenario in counted {
        let Some(evidence) = derived.junit_evidence.get(&(
            scenario.project_id.as_str().to_string(),
            scenario.scenario_id.as_str().to_string(),
        )) else {
            continue;
        };
        for (path, sha256) in &evidence.reports {
            let totals = *derived
                .junit_totals
                .borrow_mut()
                .entry(sha256.clone())
                .or_insert_with(|| junit_totals(repo, path, sha256));
            let Some((report_tests, report_failures)) = totals else {
                derived.unreadable.borrow_mut().insert(path.clone());
                continue;
            };
            latest = latest.max(Some(evidence.at));
            if seen.insert(sha256.as_str()) {
                tests += report_tests;
                failures += report_failures;
            }
        }
    }
    latest.map(|at| EvidenceTotals {
        tests,
        failures,
        run_at: at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    })
}

/// [`SubjectSummary::approval`]: the newest approved `change_state` record among the subject's approved briefs (0.58b F4).
fn latest_approval(ctx: &GateContext, briefs: &[BriefStatus]) -> Option<SubjectApproval> {
    let who_when = |line: &str| {
        let (head, _) = line.split_once(" — \"")?;
        let head = head.trim_end();
        let head_no_meaning = head
            .rsplit_once(' ')
            .and_then(|(rest, last)| {
                last.strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .filter(|m| canon_model::ApprovalMeaning::parse(m).is_some())
                    .map(|_| rest.trim_end())
            })
            .unwrap_or(head);
        head_no_meaning
            .rsplit_once(' ')
            .map(|(by, when)| (by.to_string(), when.to_string()))
    };
    let (brief, head, by, when) = briefs
        .iter()
        .filter(|brief| brief.approved)
        .filter_map(|brief| {
            let head = brief
                .change
                .as_deref()
                .and_then(|c| canon_model::ChangeId::parse(c).ok())
                .and_then(|id| crate::change_state::approved_head(&ctx.change_states, &id));
            if let Some(record) = head {
                let by = record.approver.clone();
                let when = record
                    .envelope
                    .at
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                Some((brief, Some(record), by, when))
            } else {
                let (by, when) = who_when(brief.approval.as_deref()?)?;
                Some((brief, None, by, when))
            }
        })
        .max_by(|a, b| a.3.cmp(&b.3))?;
    let relay_info = match head.as_ref() {
        Some(h) => h.relay.as_ref(),
        None => brief.relay.as_ref(),
    };
    let reference = relay_info.and_then(|_| {
        head.as_ref().and_then(|h| {
            h.quoted_from
                .as_ref()
                .map(|q| q.source.clone())
                .or_else(|| h.legacy_relay_ref.clone())
        })
    });
    Some(SubjectApproval {
        approved_by: by,
        at: when,
        relay: relay_info.map(|relay| ApprovalRelayStatus {
            tool: relay.tool.clone(),
            reference,
        }),
    })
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

/// The policy warning `canon status` and `canon context`'s header print:
/// `Some` when no `spec_coverage` section is in force — the policy file
/// is absent or unreadable or has no such section (the gate requires
/// nothing), or the section is invalid (the gate refuses) — saying which.
/// `None` when a well-formed section is in force.
pub fn policy_warning(policy: &PolicyResolution) -> Option<String> {
    policy_diagnosis(policy).map(|warning| warning.message)
}

/// [`policy_warning`] with the code of the situation it names.
fn policy_diagnosis(policy: &PolicyResolution) -> Option<Warning> {
    const NOTHING: &str = "`canon gate check` requires no evidence, failure cases or review here";
    for diagnostic in &policy.diagnostics {
        match diagnostic {
            PolicyDiagnostic::Missing { .. } => {
                return Some(Warning::new(
                    "POLICY_MISSING",
                    format!(
                        "no policy: {} not found, so {NOTHING}",
                        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                    ),
                ))
            }
            PolicyDiagnostic::Malformed { detail, .. } => {
                return Some(Warning::new(
                    "POLICY_UNREADABLE",
                    format!(
                        "policy unreadable: {} ({detail}) falls back to defaults, so {NOTHING}",
                        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                    ),
                ))
            }
            _ => {}
        }
    }
    match &policy.spec_coverage {
        None => Some(Warning::new("POLICY_SPEC_COVERAGE_ABSENT", format!("policy has no `spec_coverage` section, so {NOTHING}"))),
        Some(SpecCoverage::Invalid { detail }) => Some(Warning::new("POLICY_SPEC_COVERAGE_INVALID", format!("policy's `spec_coverage` section is unusable ({detail}); `canon gate check` refuses until it is fixed"))),
        Some(SpecCoverage::Active { .. }) => None,
    }
}

/// `canon status`: resolve, report, exit `0`.
pub fn run(repo: &Path, json: bool, fields: Option<&str>) -> u8 {
    if let Err(e) = crate::fields::select("status", fields, None) {
        return e.emit("canon status", json);
    }
    let repo = resolve_repo_root(repo);
    crate::legacy::announce(&repo);
    // Only a `canon.yaml` key the store refuses stops the report; a file that does not parse is reported as unverifiable below.
    if let Err(error @ crate::stores::StoreCliError::Storage { .. }) =
        crate::stores::read_storage(&repo.join("canon.yaml"))
    {
        if matches!(&error, crate::stores::StoreCliError::Storage { source, .. } if source.field().is_some())
        {
            return crate::read_cause::store_cli_error(&error).emit("canon status", json);
        }
    }
    canon_store::eio::tap::start();
    let mut report = resolve_for_status(&repo);
    report.inputs = Some(StatusInputs::of(&repo, canon_store::eio::tap::finish()));
    report.storage = StatusStorage::of(&repo);
    report.records_missing = crate::missing::told(&repo);
    report.apply_role(Role::current(None));
    // A ledger that could not be read gave the report nothing to count (D3): `unverifiable`, never a silent pass.
    let coverage = status_coverage(&repo, &report);
    let unverifiable = coverage.examined_nothing();
    let error = unverifiable.then(|| {
        crate::coverage::unverifiable_error(
            "canon status",
            "nothing: canon.yaml or the ledger could not be read",
            format!(
                "fix what `warnings` names{}, then run `canon status` again",
                if crate::served::served() {
                    crate::served::within("canon.yaml")
                } else {
                    " (`canon init-check` reports what is wrong in canon.yaml)".into()
                }
            ),
        )
    });
    if json {
        let after = crate::next::After::of_status(&report);
        let mut meta = crate::json_out::warnings_meta(&report.coded_warnings);
        if !meta.is_object() {
            meta = serde_json::json!({});
        }
        meta["coverage"] = coverage.meta()["coverage"].clone();
        match &error {
            Some(error) => {
                return error.emit_with_data_and_meta("canon status", true, &report, meta)
            }
            None => crate::json_out::data_with_next_and_meta("status", &report, &after, meta),
        }
    } else {
        print!("{}", render(&report));
        if let Some(error) = &error {
            eprintln!("{}", error.human_text());
        }
    }
    if let Some(error) = error {
        return error.exit();
    }
    0
}

/// What the report counted: the subjects and scenarios it joined, under the
/// spec roots `canon.yaml` configures.
pub fn status_coverage(repo: &Path, report: &StatusReport) -> crate::coverage::Coverage {
    let mut coverage = crate::coverage::Coverage::new();
    let mut readable = true;
    match crate::inventory::load_spec_roots(&repo.join("canon.yaml")) {
        Ok(roots) => {
            for root in roots {
                coverage.root(
                    root.id.as_str(),
                    root.root
                        .strip_prefix(repo)
                        .unwrap_or(&root.root)
                        .display()
                        .to_string(),
                    0,
                );
            }
        }
        Err(err) => {
            readable = false;
            coverage.skip("specs.roots", err.to_string());
        }
    }
    coverage.count("subjects", report.subjects.len()).count(
        "scenarios",
        report.scenario_owner.len() + report.unowned.len(),
    );
    // A canon.yaml that does not parse leaves nothing the report can call examined: unverifiable, never a silent pass.
    coverage.count("ledgers", usize::from(report.examined && readable));
    if !report.examined || !readable {
        coverage.skip("ledger", "canon.yaml or the ledger could not be read");
    }
    coverage
}

impl StatusReport {
    /// With a declared role, `next` keeps that role's steps and
    /// `waiting_on` counts the rest per owner (0.21 D3). No role: nothing
    /// changes.
    pub fn apply_role(&mut self, role: Option<Role>) {
        let Some(role) = role else { return };
        let (mine, waiting) = split_by_role(self.all_next.clone(), role);
        self.next_omitted = mine.len().saturating_sub(NEXT_LIMIT);
        self.next = mine.into_iter().take(NEXT_LIMIT).collect();
        self.waiting_on = Some(waiting);
    }
}

/// Whether `role` carries out `step`: its own steps, and the human steps
/// (role-less) for the orchestrator, who reports them to the human.
fn owned_by(step: &NextStep, role: Role) -> bool {
    step.role
        .map_or(role == Role::Orchestrator, |owner| owner == role)
}

/// `steps` split into `role`'s steps (order kept) and a count per other
/// owner (`human` for a step only the human takes).
pub fn split_by_role(steps: Vec<NextStep>, role: Role) -> (Vec<NextStep>, BTreeMap<String, usize>) {
    let mut waiting = BTreeMap::new();
    let mut mine = Vec::new();
    for step in steps {
        if owned_by(&step, role) {
            mine.push(step);
        } else {
            *waiting
                .entry(step.role.map_or("human", Role::as_str).to_string())
                .or_insert(0) += 1;
        }
    }
    (mine, waiting)
}

/// Build the report for an already-resolved repo root. The caller has
/// refreshed a stale scenario index (a writer that reports does, first);
/// `canon status` itself reads it in memory, as [`resolve_for_next`] does.
pub fn resolve(repo: &Path) -> StatusReport {
    resolve_with(repo, false, false, None, None)
}

/// The report behind the `next:` of a write that touched `scope` ([`crate::next`]). The write may have changed `.feature`
/// files and must not write the index, so the scenario index a refresh would leave is read in memory
/// ([`crate::inventory::overlay_stale_index`]) and the steps are those `canon status` gives after its own refresh. Only the
/// subjects the write joins to are summarised, and what only a status prints (warnings, audits, roadmap) is not worked out:
/// [`crate::next::scoped`] keeps the same steps of this report as of one that summarises every subject.
pub fn resolve_for_next(repo: &Path, scope: &Scope) -> StatusReport {
    // one that cannot be picked is answered from every record
    let ledger = || GateCtx::from_repo(repo).ledger_root;
    let picked = match scope {
        Scope::ChangeAlone(change) => ChangeId::parse(change)
            .ok()
            .and_then(|change| crate::record_scope::Scope::of_subjects(repo, &ledger(), &change)),
        Scope::Scenarios(ids) => ids
            .iter()
            .map(ScenarioId::parse)
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .and_then(|ids| crate::record_scope::Scope::of_scenarios(repo, &ledger(), &ids)),
        _ => None,
    };
    let narrowed = picked.is_some() && matches!(scope, Scope::Scenarios(_));
    let report = resolve_with(repo, true, false, Some(scope), picked);
    // No scenario asked about has an owner: the steps of every subject are kept, and those take every record.
    if narrowed
        && scope
            .subjects(&report.change_subjects, &report.scenario_owner)
            .is_none()
    {
        return resolve_with(repo, true, false, Some(scope), None);
    }
    report
}

/// The report of `canon status` itself: it also checks the references of findings, evidence and subjects against the
/// committed sources ([`crate::references`]) and counts the plugin overlays that do not read, which the commands that only
/// need the next steps do not pay for: neither names a step.
fn resolve_for_status(repo: &Path) -> StatusReport {
    resolve_with(repo, true, true, None, None)
}

fn resolve_with(
    repo: &Path,
    pending_index: bool,
    whole: bool,
    next_of: Option<&Scope>,
    // the records the steps of `next_of` turn on, when they were picked: the scenario index is then current
    picked: Option<crate::record_scope::Scope>,
) -> StatusReport {
    // The report reads the repository and writes nothing.
    let _one_answer = crate::one_answer::hold();
    let registry = SchemaRegistry::load();
    let mut warnings = Vec::new();
    let mut next = Vec::new();

    if !repo.join("canon.yaml").is_file() {
        let message = if crate::served::served() {
            "no canon.yaml in the repository — canon is not set up in it; whoever runs the server sets it up".to_string()
        } else {
            format!(
                "no canon.yaml at {} — canon is not set up in this repo",
                repo.display()
            )
        };
        warnings.push(Warning::new("CONFIG_MISSING", message));
        next.push(NextStep {
            command: "canon init".into(),
            why: "set canon up here".into(),
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
        });
    }

    let loaded = match &picked {
        Some(picked) => GateContext::load_over(
            GateCtx::from_repo(repo),
            picked.records.clone(),
            &registry,
            Utc::now(),
        ),
        None => GateContext::load(GateCtx::from_repo(repo), &registry, Utc::now()),
    }
    .map_err(|e| e.to_string());
    let mut ctx = match loaded {
        Ok(ctx) => ctx,
        Err(e) => {
            // The ledger cannot be read, so nothing below can be counted.
            let policy = PolicyResolution::resolve(repo, &registry);
            warnings.extend(policy_diagnosis(&policy));
            warnings.extend(crate::policy_approval::advisory(repo));
            warnings.push(Warning::new(
                "LEDGER_UNREADABLE",
                format!("cannot read this repo's ledger: {e}"),
            ));
            next.push(NextStep {
                command: crate::served::or("canon init-check", "canon texts get canon.yaml").into(),
                why: format!(
                    "{} must load before anything can be counted",
                    crate::served::place("canon.yaml", "canon.yaml")
                ),
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
            });
            let mut report = finish(repo, &policy, warnings, Vec::new(), Vec::new(), None, next);
            report.examined = false;
            report.advisory_mode = whole
                .then(|| crate::advisory::mode(repo, Utc::now()))
                .and_then(|mode| crate::advisory::AdvisoryState::of(&mode));
            return report;
        }
    };

    if pending_index && picked.is_none() {
        crate::inventory::overlay_stale_index(&mut ctx);
    } else {
        crate::set_aside::attach(&mut ctx);
    }
    crate::brief_findings::attach(&mut ctx);
    let code_tree = crate::reverify::CodeTreeMemo::kept();
    let advisory_mode = whole
        .then(|| advisory_state(repo, &mut ctx, &code_tree))
        .flatten();
    if ctx.set_aside.history_unavailable() {
        warnings.push(Warning::new(
            "CHANGE_HISTORY_MISSING",
            crate::served::or(
                "git history is too short to read when a closed change's brief was first committed (a shallow clone), so the scenarios that change made stay required (reason `history_unavailable`); run `git fetch --unshallow` to read it",
                "the server's history is too short to read when a closed change's brief was first saved, so the scenarios that change made stay required (reason `history_unavailable`); whoever runs the server restores the history",
            )
            .to_string(),
        ));
    }
    // A write's `next:` prints no warning, so none is worked out for it.
    if next_of.is_none() {
        record_warnings(repo, &ctx, whole, &mut warnings);
    }

    let joins = Joins {
        verdicts: latest_verdicts(&ctx),
        blockers: open_blockers(&ctx),
    };
    let subjects = latest_subjects(&ctx);
    let spec_roots = load_spec_roots(&repo.join("canon.yaml")).unwrap_or_default();
    let roots: Vec<ProjectId> = spec_roots.iter().map(|r| r.id.clone()).collect();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let derived = Derived {
        code_tree,
        flow_changes: &flow_changes,
        workflows: crate::workflow::record::Workflows::lazy(repo, ctx.records(), &flow_changes),
        flow_scenarios: match picked.as_ref().and_then(|picked| picked.features.as_ref()) {
            Some(features) => crate::brief_check::FlowScenarios::made(
                repo,
                &ctx.scenario_states,
                crate::record_scope::flows(repo, &ctx.scenario_states, features),
            ),
            None => crate::brief_check::FlowScenarios::lazy(repo, &ctx.scenario_states),
        },
        junit_evidence: junit_index(&ctx),
        junit_totals: std::cell::RefCell::new(BTreeMap::new()),
        unreadable: std::cell::RefCell::new(BTreeSet::new()),
    };
    let stale_cells = if next_of.is_none() {
        code_warnings(repo, &ctx, &derived.code_tree, whole, &mut warnings)
    } else {
        Vec::new()
    };
    let scenarios = latest_scenarios(&ctx);
    // the numbers in use: of picked records only those of the joined subjects are held, so every scenario on record
    let taken: Vec<(&ProjectId, &ScenarioId)> = match picked
        .as_ref()
        .and_then(|picked| picked.on_record.as_deref())
    {
        Some(on_record) => on_record
            .iter()
            .filter(|s| !s.closed && !ctx.set_aside.is_set_aside(&s.project, &s.scenario))
            .map(|s| (&s.project, &s.scenario))
            .collect(),
        None => scenarios
            .iter()
            .map(|s| (&s.project_id, &s.scenario_id))
            .collect(),
    };
    let scenario_owner: BTreeMap<String, String> = scenarios
        .iter()
        .filter_map(|s| {
            Some((
                s.scenario_id.as_str().to_string(),
                s.subject_id.as_ref()?.as_str().to_string(),
            ))
        })
        .collect();
    let change_subjects = {
        let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for subject in &subjects {
            for change in subject_change_ids(&ctx, subject) {
                map.entry(change.as_str().to_string())
                    .or_default()
                    .push(subject.subject_id.as_str().to_string());
            }
        }
        map
    };
    // A subject's summary is by far the dearest part, and the steps of one the write does not join to are dropped.
    let joined = next_of.and_then(|scope| scope.subjects(&change_subjects, &scenario_owner));
    let mut summaries: Vec<(&Subject, SubjectSummary)> = subjects
        .iter()
        .filter(|s| {
            joined
                .as_ref()
                .is_none_or(|ids| ids.iter().any(|id| id == s.subject_id.as_str()))
        })
        .map(|s| (*s, summarize(&ctx, &joins, repo, &derived, s)))
        .collect();
    if !derived.unreadable.borrow().is_empty() {
        let names: Vec<String> = derived.unreadable.borrow().iter().cloned().collect();
        warnings.push(Warning::new("EVIDENCE_ARTIFACT_UNREADABLE", format!("{} JUnit artifact(s) bound to evidence cannot be read, so their tests are not in the subjects' `evidence` totals: {}", names.len(), names.join(", "))));
    }
    summaries.sort_by_key(|(s, _)| {
        (
            rank(&DISPLAY_ORDER, s.status),
            s.subject_id.as_str().to_string(),
        )
    });
    if next_of.is_none() {
        attach_replacements(repo, &ctx, &mut summaries, &mut warnings);
    }
    // only `canon status` itself prints the list
    if whole {
        crate::stale_list::attach(repo, &ctx, &derived.code_tree, &stale_cells, &mut summaries);
    }

    let unowned: Vec<&Scenario> = scenarios
        .iter()
        .copied()
        .filter(|s| s.subject_id.is_none())
        .collect();
    let known: BTreeSet<&str> = subjects.iter().map(|s| s.subject_id.as_str()).collect();
    let mut dangling: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for scenario in &scenarios {
        if let Some(id) = scenario
            .subject_id
            .as_ref()
            .map(canon_model::SubjectId::as_str)
            .filter(|id| !known.contains(*id))
        {
            dangling
                .entry(id)
                .or_default()
                .push(scenario.scenario_id.as_str());
        }
    }
    let audits = next_of.is_none().then(|| audit_summary(&ctx)).flatten();

    // ── fail closed: .feature edits the index refresh could not take ──
    // The same decision `canon gate check` and the ship guard fail on:
    // every count below would describe specs the files no longer say, so
    // the step that unblocks it is the only step. A root still on the
    // pre-0.17 layout is never read: `canon migrate` moves it (0.17 D1).
    let unrefreshable = if picked.is_some() {
        Vec::new()
    } else {
        crate::inventory::unrefreshable_roots(repo, ctx.records())
    };
    if !unrefreshable.is_empty() {
        let quote = |roots: &[&crate::inventory::UnrefreshableRoot]| {
            roots
                .iter()
                .map(|root| format!("`{}`", root.id.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (old, stale): (Vec<_>, Vec<_>) = unrefreshable
            .iter()
            .partition(|root| root.pre_0_17.is_some());
        if scenarios.is_empty() {
            warnings.push(Warning::new(
                "LEDGER_NO_SCENARIOS",
                "the ledger holds no scenario records, so every subject reads as owning none",
            ));
        }
        if !old.is_empty() {
            let ids = quote(&old);
            warnings.push(Warning::new("LAYOUT_MIGRATION_REQUIRED", format!("spec root(s) {ids} are on the pre-0.17 layout (`features/kind=feature/`), which canon no longer reads, so `canon gate check` fails and no subject is suggested to move on")));
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
                command: "canon migrate".into(),
                why: format!("spec root(s) {ids} hold their .feature files under `features/kind=feature/`; `canon migrate` moves them to `kind=feature/` directly under the root"),
            });
        }
        if !stale.is_empty() {
            let ids = quote(&stale);
            let (violations, errors) = stale.iter().fold((0, 0), |(v, e), root| {
                (v + root.violations, e + root.sync_errors)
            });
            warnings.push(Warning::new("SCENARIO_INDEX_NOT_REFRESHED", format!("the scenario index for spec root(s) {ids} is stale and could not be refreshed, so `canon gate check` fails and no subject is suggested to move on")));
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
                command: "canon inventory sync".into(),
                why: format!(
                    "the .feature files under spec root(s) {ids} changed, but the automatic refresh could not index them ({violations} format violation(s), {errors} sync error(s)); this names each format violation or duplicate id to fix{}", crate::served::within(".canon/specs")
                ),
            });
        }
        let summaries = summaries.into_iter().map(|(_, summary)| summary).collect();
        let unowned = unowned
            .iter()
            .map(|s| s.scenario_id.as_str().to_string())
            .collect();
        let mut report = finish(
            repo,
            &ctx.policy,
            warnings,
            summaries,
            unowned,
            audits,
            next,
        );
        report.advisory_mode = advisory_mode;
        return report;
    }

    // ── next: global rules ──
    // An unusable `spec_coverage` makes `canon gate check` refuse, so it
    // blocks every subject: repair it first, and suggest no status move.
    let policy_blocks = match &ctx.policy.spec_coverage {
        Some(SpecCoverage::Invalid { detail }) => {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Orchestrator),
                command: "canon gate check".into(),
                why: format!("fix `spec_coverage` in {} ({detail}); the gate refuses until it parses, so no subject is suggested to move on", crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)),
            });
            true
        }
        _ => false,
    };
    for (id, tagged) in &dangling {
        warnings.push(Warning::new("SCENARIO_SUBJECT_UNKNOWN", format!("{} scenario(s) are tagged `@subject:{id}` but no subject `{id}` exists (first: {})", tagged.len(), tagged[0])));
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: format!("canon subjects create --id {id} --domain <domain> --title \"<title>\" --actor <unit> --session <session>"),
            why: format!("{} scenario(s) are tagged @subject:{id}, which no subject record carries", tagged.len()),
        });
    }
    if subjects.is_empty() && dangling.is_empty() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: "canon subjects create --id <id> --domain <domain> --title \"<title>\" --actor <unit> --session <session>".into(),
            why: "no subject exists yet; a subject is the unit status, review and shipping track".into(),
        });
    }

    // ── next: per-subject rules, closest to done first ──
    // `canon status` refreshes a stale scenario index before this runs
    // (module doc), so an empty index under a .feature corpus that holds
    // scenarios means the refresh refused: a format violation or a
    // duplicate id, which `canon inventory sync` names. Say that once
    // instead of one "owns no scenario" step per subject. But when the
    // .feature corpus itself holds no scenario, there is nothing to
    // index: the next step is writing features and scenarios, so each
    // subject gets its `scenarios create --id … --subject` step below.
    let corpus_has_scenarios = || {
        spec_roots
            .iter()
            .any(|root| !scan_feature_corpus(&root.root).is_empty())
    };
    let promote_manual = !matches!(
        crate::write_mode::configured_promote_mode(&repo.join("canon.yaml")),
        Ok(canon_model::files::canon_yaml::PromoteMode::Auto)
    );
    let mut owners: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    // picked records hold no scenario of other subjects, and a current index none only where the files hold none
    if picked.is_none() && scenarios.is_empty() && !subjects.is_empty() && corpus_has_scenarios() {
        warnings.push(Warning::new(
            "LEDGER_NO_SCENARIOS",
            "the ledger holds no scenario records, so every subject reads as owning none",
        ));
        next.push(NextStep {
            command: "canon inventory sync".into(),
            why: format!("the .feature files hold scenarios but the index holds none, so the automatic refresh could not index them; this names each format violation or duplicate id to fix{}", crate::served::within(".canon/specs")),
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
        });
    } else {
        // A subject waiting on its brief starts no work, so it asks for
        // no feature either.
        if scenarios.is_empty() && summaries.iter().any(|(_, summary)| !awaits_brief(summary)) {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!("canon features create --id <area>.<surface> --title \"<feature>\" --actor <unit> --session <session>{}", project_flag(&roots, None)),
                why: format!("no .feature file holds a scenario yet; write the features{}, then each subject's scenarios with `canon scenarios create --id … --subject <id>`", crate::served::or("", " with `canon features create`")),
            });
        }
        let mut by_priority: Vec<&(&Subject, SubjectSummary)> = summaries
            .iter()
            .filter(|(s, _)| NEXT_ORDER.contains(&s.status))
            .collect();
        by_priority.sort_by_key(|(s, _)| {
            (
                rank(&NEXT_ORDER, s.status),
                s.subject_id.as_str().to_string(),
            )
        });
        let inputs = StepInputs {
            ctx: &ctx,
            joins: &joins,
            all: &scenarios,
            taken: &taken,
            roots: &roots,
            policy_never_approved: matches!(
                crate::policy_approval::approval_state(repo),
                crate::policy_approval::ApprovalState::Unapproved
            ),
            ship: crate::subject::ShipReads {
                code_tree: &derived.code_tree,
                flow_changes: derived.flow_changes,
                workflows: &derived.workflows,
                flow_scenarios: &derived.flow_scenarios,
            },
        };
        for (subject, summary) in by_priority {
            let start = next.len();
            subject_steps(
                &inputs,
                !policy_blocks,
                promote_manual,
                subject,
                summary,
                &mut next,
            );
            owners.push((start..next.len(), subject.subject_id.as_str().to_string()));
        }
    }

    if let Some(first) = unowned.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: "canon status".into(),
            why: format!(
                "{} scenario(s) carry no @subject tag (first: {}); add `@subject:<id>` above each in its .feature file{}, then check again: status re-indexes the edited files itself",
                unowned.len(),
                first.scenario_id.as_str(),
                crate::served::within(".canon/specs")
            ),
        });
    }

    let summaries = summaries.into_iter().map(|(_, summary)| summary).collect();
    let unowned = unowned
        .iter()
        .map(|s| s.scenario_id.as_str().to_string())
        .collect();
    let dangling_references = if whole {
        dangling_references(repo, &ctx, &mut warnings)
    } else {
        None
    };
    let mut report = finish(
        repo,
        &ctx.policy,
        warnings,
        summaries,
        unowned,
        audits,
        next,
    );
    report.advisory_mode = advisory_mode;
    report.dangling_references = dangling_references;
    if next_of.is_none() {
        report.roadmap = crate::roadmap::status_summary(repo, &ctx);
    }
    for (range, id) in owners {
        for slot in &mut report.step_subjects[range] {
            *slot = Some(id.clone());
        }
    }
    report.scenario_owner = scenario_owner;
    report.change_subjects = change_subjects;
    report
}

/// What a report says of the records it read; `whole` as in [`unread_records`].
fn record_warnings(repo: &Path, ctx: &GateContext, whole: bool, warnings: &mut Vec<Warning>) {
    warnings.extend(policy_diagnosis(&ctx.policy));
    warnings.extend(crate::policy_approval::advisory(repo));
    warnings.extend(unread_records(ctx, whole));
    let corpus: Vec<_> = ctx
        .corpus_violations
        .iter()
        .filter(|(_, v)| v.class != canon_model::FailureClass::OldLayout)
        .collect();
    if !corpus.is_empty() {
        let mut kinds: Vec<&str> = corpus.iter().map(|(kind, _)| kind.as_str()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let queries = kinds
            .iter()
            .map(|k| format!("`canon query --kind {k}`"))
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(Warning::new(
            "LEDGER_RECORDS_UNREADABLE",
            format!(
                "{} ledger record(s) of kind {} could not be read and are not counted; {queries} reports each",
                corpus.len(),
                kinds.join(", ")
            ),
        ));
    }
    if let Some(note) = canon_gate::review_gate::unmigrated_review_note(ctx) {
        warnings.push(Warning::new(
            "REVIEW_RECORDS_UNMIGRATED",
            crate::served::gate_said(note),
        ));
    }
    warnings.extend(
        crate::brief::override_lines(ctx)
            .into_iter()
            .map(|line| Warning::new("BRIEF_OVERRIDE_ON_RECORD", line)),
    );
    warnings.extend(
        crate::subject::override_lines(ctx)
            .into_iter()
            .map(|line| Warning::new("SUBJECT_OVERRIDE_ON_RECORD", line)),
    );
}

/// What a report says of the code and the configuration the records are held against. With `listed`, also the cells
/// the commits moved under.
fn code_warnings(
    repo: &Path,
    ctx: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    listed: bool,
    warnings: &mut Vec<Warning>,
) -> Vec<StaleCell> {
    warnings.extend(
        crate::reverify::scope_warnings(repo, ctx, code_tree)
            .into_iter()
            .map(|line| Warning::new("CODE_SCOPES_UNMATCHED", line)),
    );
    warnings.extend(crate::delegation::warnings(repo));
    // The cells of passing evidence whose base commit git could not read (0.39): the sentence `canon gate check` says as an advisory.
    let (unresolvable, stale) =
        canon_gate::staleness::looked(ctx, || code_tree.get(repo).map(str::to_string), listed);
    let unresolvable = unresolvable.named(ctx);
    if !unresolvable.is_empty() {
        warnings.push(Warning::new(
            "STALENESS_UNRESOLVABLE",
            crate::served::unresolvable(&unresolvable),
        ));
    }
    stale
}

/// Advisory mode as `canon status` reports it; `None` for a policy without the key. In the last days of the mode it counts
/// what blocks after it, the process problems `canon gate check` warns of now: only then are the gate's checks run here.
fn advisory_state(
    repo: &Path,
    ctx: &mut GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
) -> Option<crate::advisory::AdvisoryState> {
    let mode = crate::advisory::mode(repo, ctx.now);
    let mut state = crate::advisory::AdvisoryState::of(&mode)?;
    if let crate::advisory::Mode::On(on) = &mode {
        if on.is_ending(ctx.now) {
            ctx.code_tree = code_tree.get(repo).map(str::to_string);
            // No record that does not read is a process problem, so the records are not judged: the archive stays closed.
            let found = crate::gate::collect_violations(
                repo,
                ctx,
                code_tree,
                &crate::gate::Asked::default(),
            )
            .0;
            state.ending = on.ending(
                ctx.now,
                found
                    .iter()
                    .filter(|violation| violation.is_process())
                    .map(canon_gate::Violation::line),
            );
        }
    }
    Some(state)
}

/// The warnings about record files that are not counted: named by the 0.29 rule, or not readable. `whole` adds the plugin
/// overlays. Only the records status reads are counted: no archived or migration record and no event of a work is opened for
/// this, and damage in one is `canon gate check`'s to report (#374).
fn unread_records(ctx: &GateContext, whole: bool) -> impl Iterator<Item = Warning> {
    let overlays = if whole {
        ctx.overlay_violations()
    } else {
        Vec::new()
    };
    let old_layout = ctx
        .violations
        .iter()
        .chain(&overlays)
        .chain(ctx.corpus_violations.iter().map(|(_, v)| v))
        .filter(|v| v.class == canon_model::FailureClass::OldLayout)
        .count();
    // The always-on ledger check names what is in `violations`; a corpus-kind file is named by the gate only
    // as a layout violation under a `spec_coverage` section that judges the corpus. `canon query` reports all.
    let named = ctx
        .violations
        .iter()
        .chain(&overlays)
        .filter(|v| v.class != canon_model::FailureClass::OldLayout)
        .count();
    let old_layout = (old_layout > 0).then(|| {
        Warning::new("OLD_LAYOUT_FOUND", format!("{old_layout} ledger record file(s) are named by the 0.29 rule and are not counted; {}", crate::served::or("run `canon migrate --json` to preview the rename, then `canon migrate --commit --plan-digest <digest>`", "whoever runs the server renames them")))
    });
    let named = (named > 0).then(|| {
        Warning::new("LEDGER_RECORDS_UNREADABLE", format!("{named} ledger record(s) could not be read and are not counted; `canon gate check` names them"))
    });
    old_layout.into_iter().chain(named)
}

/// Fills [`SubjectSummary::replaced_changes`]. Every links file is read once; no next step and no verdict turns on it.
fn attach_replacements(
    repo: &Path,
    ctx: &GateContext,
    summaries: &mut [(&Subject, SubjectSummary)],
    warnings: &mut Vec<Warning>,
) {
    let all = match crate::links::replacements(repo) {
        Ok(all) => all,
        Err(e) => {
            warnings.push(Warning::new(
                "LEDGER_RECORDS_UNREADABLE",
                e.message().to_string(),
            ));
            return;
        }
    };
    if all.is_empty() {
        return;
    }
    let open: BTreeSet<ChangeId> = all
        .keys()
        .filter(|change| !ctx.set_aside.closed.contains_key(*change))
        .cloned()
        .collect();
    let shipped = crate::change_state::shipped_among(repo, ctx, &open);
    for (subject, summary) in summaries {
        summary.replaced_changes = canon_gate::spec_coverage::adopted_change_ids(ctx, subject)
            .iter()
            .filter_map(|change| {
                let replaced_by = all.get(change).cloned().unwrap_or_default();
                let replaces = crate::links::replaced_of(&all, change);
                if replaced_by.is_empty() && replaces.is_empty() {
                    return None;
                }
                let drop_command = (!replaced_by.is_empty()
                    && open.contains(change)
                    && !shipped.contains(change))
                .then(|| {
                    format!("canon changes drop {change} --reason \"<why>\" --ref \"<ref>\" --approver <name>")
                });
                Some(ReplacedChange {
                    change: change.as_str().to_string(),
                    replaced_by,
                    replaces,
                    drop_command,
                })
            })
            .collect();
    }
}

fn finish(
    repo: &Path,
    policy: &PolicyResolution,
    warnings: Vec<Warning>,
    subjects: Vec<SubjectSummary>,
    unowned: Vec<String>,
    audits: Option<AuditSummary>,
    mut next: Vec<NextStep>,
) -> StatusReport {
    next.retain(|step| crate::served::runs(&step.command));
    let all_next = next.clone();
    let next_omitted = next.len().saturating_sub(NEXT_LIMIT);
    next.truncate(NEXT_LIMIT);
    StatusReport {
        status_version: STATUS_VERSION,
        canon_version: env!("CARGO_PKG_VERSION"),
        policy: PolicyStatus {
            present: !policy
                .diagnostics
                .iter()
                .any(|d| matches!(d, PolicyDiagnostic::Missing { .. })),
            spec_coverage: spec_coverage_surface(policy),
            level: crate::policy_level::detect(repo, policy),
        },
        advisory_mode: None,
        warnings: warnings
            .iter()
            .map(|warning| warning.message.clone())
            .collect(),
        coded_warnings: warnings,
        subjects,
        unowned,
        audits,
        dangling_references: None,
        inputs: None,
        storage: None,
        roadmap: None,
        records_missing: None,
        next,
        next_omitted,
        waiting_on: None,
        step_subjects: vec![None; all_next.len()],
        all_next,
        scenario_owner: BTreeMap::new(),
        change_subjects: BTreeMap::new(),
        examined: true,
    }
}

/// The references of the ledger's findings, evidence and subjects that no committed source holds
/// ([`crate::references`]). `None`, with a warning, when the sources cannot be read.
fn dangling_references(
    repo: &Path,
    ctx: &GateContext,
    warnings: &mut Vec<Warning>,
) -> Option<crate::references::DanglingSummary> {
    let sources = match crate::references::Sources::load(repo) {
        Ok(sources) => sources,
        Err(error) => {
            warnings.push(Warning::new(
                "REFERENCES_UNCHECKED",
                format!("references to missing sources were not checked: {error}"),
            ));
            return None;
        }
    };
    let mut summary = crate::references::DanglingSummary::default();
    crate::references::summarize(&sources, RecordKind::Finding, &ctx.findings, &mut summary);
    crate::references::summarize(
        &sources,
        RecordKind::Evidence,
        ctx.evidence.iter().chain(&ctx.audits),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        RecordKind::Subject,
        latest_subjects(ctx),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        RecordKind::ScenarioState,
        &ctx.scenario_states,
        &mut summary,
    );
    Some(summary)
}

/// The `require_audit` sample's state and every refuted latest audit,
/// through the gate's own folds ([`canon_gate::audit`]). `None` when the
/// rule is off and nothing is refuted.
fn audit_summary(ctx: &GateContext) -> Option<AuditSummary> {
    let evaluator = |record: &canon_model::EvidenceRecord| {
        record
            .audit
            .as_ref()
            .map(|a| format!("{} {}", a.evaluator_id, a.evaluator_version))
    };
    let refuted: Vec<AuditEntry> = audit::latest_audits(ctx)
        .into_iter()
        .filter(|(_, record)| {
            record
                .audit
                .as_ref()
                .is_some_and(|a| a.result == AuditResult::Refuted)
        })
        .map(|((project, scenario), record)| AuditEntry {
            scenario: scenario.as_str().to_string(),
            project_id: project.as_str().to_string(),
            state: "refuted",
            evaluator: evaluator(record),
        })
        .collect();
    let active = audit::active_require_audit(ctx);
    if active.is_none() && refuted.is_empty() {
        return None;
    }
    let sampled = active.map_or_default(|(ra, lanes)| audit::sampled(ctx, ra, lanes));
    let owed = sampled
        .iter()
        .filter(|o| o.state.is_owed())
        .map(|o| AuditEntry {
            scenario: o.scenario.scenario_id.as_str().to_string(),
            project_id: o.scenario.project_id.as_str().to_string(),
            state: o.state.as_str(),
            evaluator: match o.state {
                audit::AuditState::Indeterminate(record) => evaluator(record),
                _ => None,
            },
        })
        .collect();
    Some(AuditSummary {
        sampled: sampled.len(),
        confirmed: sampled
            .iter()
            .filter(|o| matches!(o.state, audit::AuditState::Confirmed(_)))
            .count(),
        owed,
        refuted,
    })
}

fn rank(order: &[SubjectStatus], status: SubjectStatus) -> usize {
    order
        .iter()
        .position(|s| *s == status)
        .unwrap_or(order.len())
}

/// The status after `status` on the forward chain.
fn next_status(status: SubjectStatus) -> Option<SubjectStatus> {
    match status {
        SubjectStatus::Proposed => Some(SubjectStatus::Specced),
        SubjectStatus::Specced => Some(SubjectStatus::Building),
        SubjectStatus::Building => Some(SubjectStatus::Verifying),
        SubjectStatus::Verifying => Some(SubjectStatus::Shipped),
        SubjectStatus::Shipped | SubjectStatus::Retired => None,
    }
}

/// `spec_coverage`'s `exclude_lanes` and `require_cases`, empty when the
/// section is absent or unusable.
fn coverage_settings(ctx: &GateContext) -> (&[String], &[String]) {
    match &ctx.policy.spec_coverage {
        Some(SpecCoverage::Active {
            exclude_lanes,
            require_cases,
            ..
        }) => (exclude_lanes, require_cases),
        _ => (&[], &[]),
    }
}

/// The gate's corpus-wide folds, computed once per report.
struct Joins<'a> {
    verdicts: &'a BTreeMap<CellKey, LedgerEntry>,
    blockers: Vec<&'a Finding>,
}

impl Joins<'_> {
    /// Whether `scenario` has a ledger verdict, and whether any role's
    /// latest one is divergent — the `verifying → shipped` gate's reading.
    fn verdict_state(&self, scenario: &Scenario) -> (bool, bool) {
        let id = scenario.scenario_id.as_str();
        let mut entries = canon_gate::verdicts_of(self.verdicts, id)
            .map(|(_, entry)| entry)
            .peekable();
        let evidenced = entries.peek().is_some();
        (
            evidenced,
            entries.any(|e| e.verdict == EvidenceVerdict::Divergent),
        )
    }

    /// Open blocker findings on `changes`, a subject's adopted changes
    /// ([`subject_change_ids`]).
    fn blockers_of(&self, changes: &[ChangeId]) -> Vec<&Finding> {
        self.blockers
            .iter()
            .copied()
            .filter(|f| changes.contains(&f.change_id))
            .collect()
    }
}

/// The active `require_review` rule, if any.
fn review_rule(ctx: &GateContext) -> Option<&RequireReview> {
    active_require_review(ctx).map(|(rr, _)| rr)
}

/// The owned scenarios the gate counts (after `exclude_lanes`).
fn counted<'a>(ctx: &'a GateContext, subject: &Subject) -> (Vec<&'a Scenario>, usize) {
    let (exclude_lanes, _) = coverage_settings(ctx);
    let owned = subject_scenarios(ctx, &subject.subject_id);
    let total = owned.len();
    let counted: Vec<&Scenario> = owned
        .into_iter()
        .filter(|s| {
            !s.lane
                .as_ref()
                .is_some_and(|lane| exclude_lanes.contains(lane))
        })
        .collect();
    let excluded = total - counted.len();
    (counted, excluded)
}

/// Whole-corpus values derived at most once per `canon status` run, each
/// computed on first need so a run that never asks pays nothing.
struct Derived<'a> {
    code_tree: crate::reverify::CodeTreeMemo,
    flow_changes: &'a crate::brief_check::FlowChangesIndex,
    workflows: crate::workflow::record::Workflows<'a>,
    flow_scenarios: crate::brief_check::FlowScenarios<'a>,
    /// The JUnit reports the latest evidence of each scenario binds ([`junit_index`]).
    junit_evidence: BTreeMap<(String, String), JunitEvidence>,
    /// `(tests, failures)` per report digest, read once per run; `None` for a report that cannot be read.
    junit_totals: std::cell::RefCell<BTreeMap<String, Option<(u64, u64)>>>,
    /// The paths of reports bound to evidence that could not be read.
    unreadable: std::cell::RefCell<BTreeSet<String>>,
}

fn summarize(
    ctx: &GateContext,
    joins: &Joins,
    repo: &Path,
    derived: &Derived<'_>,
    subject: &Subject,
) -> SubjectSummary {
    let (counted, excluded) = counted(ctx, subject);
    let (_, require_cases) = coverage_settings(ctx);
    let rr = review_rule(ctx);
    let distinct_actor = rr.is_some_and(|rr| rr.distinct_actor);

    let mut evidenced = 0;
    let mut validated = 0;
    let mut divergent = 0;
    let mut accepted_divergences = Vec::new();
    for scenario in &counted {
        let (has, _) = joins.verdict_state(scenario);
        evidenced += usize::from(has);
        validated += usize::from(canon_gate::acceptance::is_validated(ctx, scenario));
        if canon_gate::acceptance::uncovered_divergence(ctx, scenario).is_some() {
            divergent += 1;
        } else if canon_gate::acceptance::is_accepted(ctx, scenario) {
            if let Some(canon_gate::acceptance::Held::Holds(acceptance)) =
                canon_gate::acceptance::held(ctx, scenario)
            {
                accepted_divergences.push(acceptance.line());
            }
        }
    }
    let gaps: Vec<ReviewGapKind> = counted
        .iter()
        .filter_map(|s| review_gap(ctx, s, distinct_actor))
        .map(|gap| gap.kind)
        .collect();
    let reviewed = counted.len() - gaps.len();
    let gap_count = |kind| gaps.iter().filter(|k| **k == kind).count();
    let changes = subject_change_ids(ctx, subject);
    let open_blockers = joins.blockers_of(&changes).len();
    let missing_cases: Vec<MissingCase> = case_gaps(counted.iter().copied(), require_cases)
        .into_iter()
        .map(|gap| MissingCase {
            project_id: gap.project_id.as_str().to_string(),
            surface: gap.surface,
            case: gap.case,
        })
        .collect();
    let review_due = rr.is_some_and(|rr| {
        rr.covers(subject.status) || next_status(subject.status).is_some_and(|n| rr.covers(n))
    });
    let stale_reviews = gap_count(ReviewGapKind::Stale);
    let red = gate_red(repo, ctx, derived, subject);
    let (mut brief_waits, mut look_waits) = if matches!(
        subject.status,
        SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
    ) {
        (
            crate::reverify::brief_waits(ctx, subject),
            crate::reverify::look_waits(ctx, subject),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    // A shipped subject's gate reports what its policy scope covers and its waiver does not.
    if subject.status == SubjectStatus::Shipped {
        let reported = |finding: &str, step: fn(&canon_gate::Violation) -> Option<&str>| {
            red.iter()
                .any(|v| step(v).is_some() && v.subject == finding)
        };
        brief_waits.retain(|wait| reported(&wait.finding, brief_review_step));
        look_waits.retain(|wait| reported(&wait.finding, look_step));
    }
    // A review alone clears these two; anything else needs the subject open.
    let reopens = red
        .iter()
        .any(|v| brief_review_step(v).is_none() && (look_step(v).is_none() || is_reverify(v)));

    // The subject answers for its tagged, approved and chore changes (0.31);
    // a pending draft is shown, never judged.
    let governing = crate::brief::governing(repo, ctx, derived.flow_changes, subject, &changes);
    let one = |change: &ChangeId| {
        brief_with_findings(repo, ctx, derived, subject, std::slice::from_ref(change))
    };
    let mut briefs: Vec<BriefStatus> = governing
        .governed
        .iter()
        .filter_map(|(change, reason)| {
            let mut brief = one(change)?;
            brief.reason = Some(*reason);
            brief.tree_unchanged =
                crate::reverify::tree_unchanged(repo, ctx, &derived.code_tree, change);
            brief.workflow = crate::workflow::commands::summary(&derived.workflows, change);
            Some(brief)
        })
        .collect();
    if matches!(
        subject.status,
        SubjectStatus::Building | SubjectStatus::Verifying
    ) {
        for (change, scenarios, keys) in
            crate::reverify::chore_exemptions(repo, ctx, &derived.code_tree, subject)
        {
            if let Some(brief) = briefs
                .iter_mut()
                .find(|b| b.change.as_deref() == Some(change.as_str()))
            {
                brief.scope_exempt = Some(crate::brief::ScopeExempt { scenarios, keys });
            }
        }
    }
    // No governing change: the newest adopted change awaits its first approval.
    briefs.extend(if changes.is_empty() {
        crate::brief::brief_of(repo, &ctx.change_states, subject, &[])
    } else {
        governing.awaiting.as_ref().and_then(one)
    });
    let held = crate::brief::held_scenarios(repo, ctx, derived.flow_changes, subject, &briefs);
    for (brief, held) in briefs.iter_mut().zip(held) {
        brief.held_scenarios = (held > 0).then_some(held);
    }
    let draft_briefs: Vec<BriefStatus> = governing.drafts.iter().filter_map(one).collect();
    let flow = governing
        .governed
        .iter()
        .filter(|(_, reason)| *reason == crate::brief::Reason::Tagged)
        .flat_map(|(change, _)| flow_steps(ctx, joins, repo, derived, change, distinct_actor))
        .collect();
    let evidence = evidence_totals(repo, &counted, derived);
    let approval = latest_approval(ctx, &briefs);
    SubjectSummary {
        evidence,
        approval,
        stale_evidence: Vec::new(),
        id: subject.subject_id.as_str().to_string(),
        title: subject.title.clone(),
        status: subject_status_name(subject.status),
        scenarios: counted.len(),
        excluded,
        evidenced,
        validated,
        divergent,
        accepted_divergences,
        reviewed,
        stale_reviews,
        unsigned_reviews: gap_count(ReviewGapKind::Unsigned),
        review_due,
        open_blockers,
        missing_cases,
        briefs,
        draft_briefs,
        pending_drafts: governing
            .drafts
            .iter()
            .map(|c| c.as_str().to_string())
            .collect(),
        red: red_phrases(red),
        reopens,
        brief_waits,
        look_waits,
        live_proof_waiting: canon_gate::proof::live_waiting(ctx, &subject.subject_id).len(),
        flow,
        reverify: if matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying
        ) {
            crate::reverify::gaps(repo, ctx, &derived.code_tree, subject)
        } else {
            Vec::new()
        },
        chore_reviews: if matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying
        ) {
            crate::reverify::chore_review_gaps(repo, ctx, &derived.code_tree, subject)
        } else {
            Vec::new()
        },
        set_aside_changes: canon_gate::spec_coverage::adopted_change_ids(ctx, subject)
            .iter()
            .filter_map(|change| ctx.set_aside.closed.get(change))
            .map(|closed| SetAsideChange {
                change: closed.change_id.as_str().to_string(),
                state: closed.state.as_str().to_string(),
                reason: closed.reason.clone(),
                refs: closed.refs.clone(),
                approver: closed.approver.clone(),
                at: closed.at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            })
            .collect(),
        // Filled for the full report alone ([`attach_replacements`]).
        replaced_changes: Vec::new(),
        set_aside_scenarios: canon_gate::spec_coverage::all_scenarios(ctx)
            .into_iter()
            .filter(|s| s.subject_id.as_ref() == Some(&subject.subject_id))
            .filter_map(|s| {
                ctx.set_aside
                    .scenarios
                    .get(&(s.project_id.clone(), s.scenario_id.clone()))
                    .map(|by| (s, by))
            })
            .map(|(s, by)| SetAsideScenario {
                scenario: s.scenario_id.as_str().to_string(),
                project: s.project_id.as_str().to_string(),
                changes: by.iter().map(|c| c.as_str().to_string()).collect(),
            })
            .collect(),
    }
}

/// [`SubjectSummary::flow`]: each step of `change`'s brief, joined to its
/// scenarios through [`crate::brief_check::FlowScenarios`] (the one
/// `@flow:` lookup the brief rules also read) and to their evidence and
/// review state through the gate's own joins.
fn flow_steps(
    ctx: &GateContext,
    joins: &Joins,
    repo: &Path,
    derived: &Derived<'_>,
    change: &ChangeId,
    distinct_actor: bool,
) -> Vec<FlowStep> {
    let ids = crate::brief_check::flow_ids(repo, change);
    if ids.is_empty() {
        return Vec::new();
    }
    // With a spec root that cannot be read, no step has a scenario.
    let index = derived.flow_scenarios.of(change).ok();
    // The first record per id wins, as the linear search it replaces did.
    let mut known: BTreeMap<&str, &Scenario> = BTreeMap::new();
    for scenario in latest_scenarios(ctx) {
        known
            .entry(scenario.scenario_id.as_str())
            .or_insert(scenario);
    }
    ids.into_iter()
        .map(|id| {
            let scenarios: Vec<FlowScenarioState> = index
                .and_then(|index| index.get(&id))
                .into_iter()
                .flatten()
                .map(|found| {
                    let record = known.get(found.id.as_str()).copied();
                    let (evidenced, review) = match record {
                        None => (false, "not-indexed"),
                        Some(record) => (
                            joins.verdict_state(record).0,
                            match review_gap(ctx, record, distinct_actor).map(|gap| gap.kind) {
                                None => "reviewed",
                                Some(ReviewGapKind::Missing) => "missing",
                                Some(ReviewGapKind::Unsigned) => "unsigned",
                                Some(ReviewGapKind::Stale) => "stale",
                                Some(ReviewGapKind::NotDistinct) => "not-distinct",
                            },
                        ),
                    };
                    FlowScenarioState {
                        id: found.id.clone(),
                        title: found.title.clone(),
                        failure: found.failure,
                        evidenced,
                        review,
                    }
                })
                .collect();
            let mut gaps = Vec::new();
            if scenarios.is_empty() {
                gaps.push("no scenario");
            } else if !scenarios.iter().any(|s| s.failure) {
                gaps.push("no failure case");
            }
            FlowStep {
                id,
                change: change.as_str().to_string(),
                scenarios,
                gaps,
            }
        })
        .collect()
}

/// [`crate::brief::brief_of`] of the one change in `changes` plus what
/// `canon briefs check` found in the brief's text (0.19 D2): the counts
/// `canon status` shows. Omitted for a pre-0.19 brief and for a brief that
/// does not exist yet.
fn brief_with_findings(
    repo: &Path,
    ctx: &GateContext,
    derived: &Derived<'_>,
    subject: &Subject,
    changes: &[ChangeId],
) -> Option<BriefStatus> {
    let mut brief = crate::brief::brief_of(repo, &ctx.change_states, subject, changes)?;
    if let (true, Some(change)) = (brief.brief_exists, changes.last()) {
        let building = matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
        );
        if let Some((counts, rules)) =
            crate::brief_check::status_report(repo, ctx, &derived.flow_scenarios, change, building)
        {
            brief.findings = Some(counts);
            brief.advisory_rules = rules;
        }
    }
    Some(brief)
}

/// What makes a subject's gate red ([`SubjectSummary::red`]): for a `shipped` subject the ship guard's own
/// gaps ([`crate::subject::shipped_gate_gaps`]), for any other subject `spec_coverage.require_ci_run`'s and `require_proof`'s
/// violations when the policy's scope covers its status ([`canon_gate::ci_run::subject_violations`], the rule
/// `gate check` applies).
fn gate_red(
    repo: &Path,
    ctx: &GateContext,
    derived: &Derived<'_>,
    subject: &Subject,
) -> Vec<canon_gate::Violation> {
    if subject.status == SubjectStatus::Shipped {
        crate::subject::shipped_gate_gaps(
            repo,
            ctx,
            &derived.code_tree,
            derived.flow_changes,
            &derived.workflows,
            subject,
        )
    } else {
        let mut violations = canon_gate::ci_run::subject_violations(
            ctx,
            &subject.subject_id,
            subject.status,
            || derived.code_tree.get(repo).map(str::to_string),
        );
        violations.extend(canon_gate::proof::subject_violations(
            ctx,
            &subject.subject_id,
            subject.status,
        ));
        violations
    }
}

/// [`gate_red`]'s violations grouped by failure class (and, for `require_ci_run`, its reason), one phrase each, in the order
/// the guard reports them.
fn red_phrases(violations: Vec<canon_gate::Violation>) -> Vec<String> {
    let mut classes: Vec<(&'static str, Option<String>, usize, String)> = Vec::new();
    for violation in violations {
        let class = violation.class.as_str();
        let reason = canon_gate::ci_run::reason_of(&violation.detail)
            .or(violation.reason.as_deref())
            .map(str::to_string);
        match classes
            .iter_mut()
            .find(|(c, r, _, _)| *c == class && *r == reason)
        {
            Some((_, _, count, _)) => *count += 1,
            None => classes.push((class, reason, 1, violation.subject)),
        }
    }
    classes
        .into_iter()
        .map(|(class, reason, count, first)| match reason {
            Some(reason) => format!("{count} {class}: {reason} (first: {first})"),
            None => format!("{count} {class} (first: {first})"),
        })
        .collect()
}

/// `canon subjects move <id> --to verifying --reason …`: the reopen command
/// status names for a red shipped subject (0.18 D3).
pub(crate) fn reopen_command(id: &str) -> String {
    format!("canon subjects move {id} --to verifying --reason \"<why it reopens>\" --actor <unit> --session <session>")
}

/// The next scenario number free on `surface` within spec root `project`, beside the `(project, id)` in `taken`.
fn next_number(taken: &[(&ProjectId, &ScenarioId)], project: &str, surface: &str) -> String {
    let max = taken
        .iter()
        .filter(|(of, _)| of.as_str() == project)
        .filter_map(|(_, id)| id.as_str().rsplit_once('.'))
        .filter(|(prefix, _)| *prefix == surface)
        .filter_map(|(_, n)| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{surface}.{:02}", max + 1)
}

/// `canon scenarios create`'s `--project` flag: needed (and refused when
/// absent) only when the repo configures more than one spec root. A
/// known owning root is named exactly; otherwise a placeholder.
fn project_flag(roots: &[ProjectId], project: Option<&str>) -> String {
    if roots.len() <= 1 {
        return String::new();
    }
    format!(" --project {}", project.unwrap_or("<root-id>"))
}

/// The step for the first brief flow step with no scenario or no failure
/// case: `canon scenarios create --id … --flow <F-id>`, which tags the scenario
/// `@flow:<change>.<F-id>` so it covers that step. `hint` is the
/// `(project, <area>.<surface>)` to number the suggested id on, when the
/// subject has one; a flow step that already has a scenario numbers on its
/// surface.
fn flow_step(
    id: &str,
    all: &[&Scenario],
    taken: &[(&ProjectId, &ScenarioId)],
    roots: &[ProjectId],
    summary: &SubjectSummary,
    hint: Option<(String, String)>,
) -> Option<NextStep> {
    let step = summary.flow.iter().find(|step| !step.gaps.is_empty())?;
    let (case, role, gap, title) = if step.scenarios.is_empty() {
        ("happy", Role::Implementer, "no scenario", "<behavior>")
    } else {
        (
            "failure",
            Role::Implementer,
            "no failure case",
            "<what happens on this path>",
        )
    };
    let located = step
        .scenarios
        .first()
        .and_then(|covering| all.iter().find(|s| s.scenario_id.as_str() == covering.id))
        .and_then(|s| {
            s.scenario_id
                .as_str()
                .rsplit_once('.')
                .map(|(surface, _)| (s.project_id.as_str().to_string(), surface.to_string()))
        })
        .or(hint);
    let (suggested, project) = match located {
        Some((project, surface)) => (next_number(taken, &project, &surface), Some(project)),
        None => ("<area>.<surface>.01".to_string(), None),
    };
    Some(NextStep {
        actor: StepActor::Agent,
        role: Some(role),
        command: format!("canon scenarios create --id {suggested} --subject {id} --case {case} --flow {} --title \"{title}\" --actor <unit> --session <session>{}", step.id, project_flag(roots, project.as_deref())),
        why: format!("{id}: brief flow step {} has {gap}, and the ship guard refuses until it has one; tag it with --flow so it covers the step", step.id),
    })
}

/// The briefs the subject answers for that wait for the human (module doc):
/// enforced and not approved, among its governing changes and, with none, its
/// newest adopted change ([`SubjectSummary::briefs`]). A pending draft is not
/// one of them.
fn blocking(summary: &SubjectSummary) -> Vec<&BriefStatus> {
    summary
        .briefs
        .iter()
        .filter(|brief| brief.enforced && !brief.approved)
        .collect()
}

/// The planner's polish step for a brief with no blockers and advisories
/// left (0.26 D4): polish it, then run `canon briefs check` again. It never
/// blocks: the human step stays in the list after it.
fn polish_step(id: &str, brief: &BriefStatus, draft: bool) -> Option<NextStep> {
    let (change, counts) = (
        brief.change.as_deref()?,
        brief
            .findings
            .filter(|counts| counts.blockers == 0 && counts.advisories > 0)?,
    );
    let top = brief
        .advisory_rules
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let draft = if draft {
        format!("; it is a pending draft, so {id} is not blocked meanwhile")
    } else {
        String::new()
    };
    Some(NextStep {
        actor: StepActor::Agent,
        role: Some(Role::Planner),
        command: format!("polish the brief in {} (`canon skills get brief-polish`), then run `canon briefs check {change}`", crate::served::place(brief.report_in(), brief.report_in())),
        why: format!("{id}: {} advisory finding(s) remain in `{change}` ({top}); the check is clean of blockers, so the human can answer now, but a polished brief is easier to read; advisories never refuse an approval{draft}", counts.advisories),
    })
}

/// The steps a standing delegation gives a brief that waits for approval (0.46, [`crate::delegation::steps`]): the plan review it lacks, the fixes it
/// needs, or the delegated approval itself, each for the role that takes it. None without a valid entry under an approved policy. The human's step
/// stays after them: a human may answer for the brief as well.
fn delegation_steps(ctx: &GateContext, brief: &BriefStatus) -> Vec<NextStep> {
    let (Some(change), true) = (
        brief
            .change
            .as_deref()
            .and_then(|change| ChangeId::parse(change).ok()),
        brief.brief_exists,
    ) else {
        return Vec::new();
    };
    crate::delegation::steps(
        ctx,
        &crate::delegation::Standing::read(&ctx.ctx.repo),
        &change,
        brief.brief.as_deref().unwrap_or_default(),
    )
}

fn awaits_brief(summary: &SubjectSummary) -> bool {
    !blocking(summary).is_empty()
}

/// The step the blockers closed `fixed` that wait for a brief review need (0.61.4), one per command: the text is the one `canon gate
/// check` reports, and one review settles every such blocker of a change.
fn brief_review_steps(id: &str, summary: &SubjectSummary) -> Vec<NextStep> {
    let mut groups: Vec<(&BriefStep, Vec<&str>)> = Vec::new();
    for wait in &summary.brief_waits {
        match groups
            .iter_mut()
            .find(|(step, _)| step.command == wait.step.command)
        {
            Some((_, findings)) => findings.push(wait.finding.as_str()),
            None => groups.push((&wait.step, vec![wait.finding.as_str()])),
        }
    }
    groups
        .into_iter()
        .map(|(step, findings)| NextStep {
            actor: StepActor::Agent,
            role: Some(if step.planner {
                Role::Planner
            } else {
                Role::Reviewer
            }),
            command: step.command.clone(),
            why: format!(
                "{id}: blocker finding(s) {} closed `fixed` wait for a brief review: {}",
                findings.join(", "),
                step.text
            ),
        })
        .collect()
}

/// Who fixes the open `blockers`, each with the first one that waits for them (0.68, #442): the planner one of a brief review, the
/// implementer any other. Whoever fixes a blocker closes it `fixed`; the reviewer's part is the look that comes after.
fn blocker_fixers<'a>(ctx: &GateContext, blockers: &[&'a Finding]) -> Vec<(Role, &'a Finding)> {
    let unstaged = blockers
        .iter()
        .any(|finding| finding.stage.is_none() && finding.review_id.is_some());
    let plan_ids = if unstaged {
        plan_review_ids(canon_gate::history::review_history(ctx))
    } else {
        BTreeSet::new()
    };
    let mut fixers: Vec<(Role, &Finding)> = Vec::new();
    for &finding in blockers {
        let role = match stage_of(finding, &plan_ids) {
            FindingStage::Plan => Role::Planner,
            FindingStage::Code => Role::Implementer,
        };
        if fixers.iter().all(|(known, _)| *known != role) {
            fixers.push((role, finding));
        }
    }
    fixers
}

/// The review that is the look at the fix of a blocker closed `fixed` (0.68), one step per command: one review settles every blocker
/// that asks about its scenario.
fn look_steps(id: &str, summary: &SubjectSummary) -> Vec<NextStep> {
    let mut groups: Vec<(&Look, Vec<&str>)> = Vec::new();
    for wait in &summary.look_waits {
        match groups
            .iter_mut()
            .find(|(look, _)| look.command == wait.look.command)
        {
            Some((_, findings)) => findings.push(wait.finding.as_str()),
            None => groups.push((&wait.look, vec![wait.finding.as_str()])),
        }
    }
    groups
        .into_iter()
        .map(|(look, findings)| NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
            command: look.command.clone(),
            why: format!(
                "{id}: blocker finding(s) {} closed `fixed` wait for one look at the fix: {}",
                findings.join(", "),
                look.text
            ),
        })
        .collect()
}

/// What every subject's `next:` rules ([`subject_steps`]) read alike.
#[derive(Clone, Copy)]
struct StepInputs<'a, 'r> {
    ctx: &'a GateContext,
    joins: &'a Joins<'a>,
    all: &'a [&'a Scenario],
    taken: &'a [(&'a ProjectId, &'a ScenarioId)],
    roots: &'a [ProjectId],
    /// One answer approves a brief and the policy only while the policy was never approved.
    policy_never_approved: bool,
    /// What the checks of the move to shipped read, asked only of a subject that move is the next step of.
    ship: crate::subject::ShipReads<'a, 'r>,
}

/// The per-subject `next:` rules (module doc), each producing at most one
/// step. An enforced unapproved brief is the subject's only step; else
/// the gap rules; the status advance only when none fired and
/// `may_advance` (no blocking policy gap). `promote_manual` is whether
/// `canon.yaml` keeps writes staged for `canon gate promote`.
fn subject_steps(
    inputs: &StepInputs<'_, '_>,
    may_advance: bool,
    promote_manual: bool,
    subject: &Subject,
    summary: &SubjectSummary,
    next: &mut Vec<NextStep>,
) {
    let StepInputs {
        ctx,
        joins,
        all,
        taken,
        roots,
        policy_never_approved,
        ship,
    } = *inputs;
    let id = subject.subject_id.as_str();
    let status = subject.status;

    // A blocker of a brief review closed `fixed` keeps the gate red whatever else the subject waits for, its brief's approval included.
    next.extend(brief_review_steps(id, summary));
    // The same review, asked for by a delegation, is not listed twice.
    let listed = |step: &NextStep| {
        summary
            .brief_waits
            .iter()
            .any(|wait| wait.step.command == step.command)
    };

    // A pending draft blocks nothing: its subject keeps building, attesting
    // and shipping for the scope it answers for. While `canon briefs check` has
    // blockers the draft is the planner's to write; once clean, the human is
    // told it awaits an answer.
    for brief in summary.draft_briefs.iter().filter(|brief| brief.enforced) {
        let draft = brief.change.as_deref().unwrap_or_default();
        if let (Some(change), Some(counts)) = (
            brief.change.as_deref(),
            brief.findings.as_ref().filter(|counts| counts.blockers > 0),
        ) {
            next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Planner),
            command: format!("canon briefs check {change}"),
            why: format!("{id}: `{draft}` is a pending draft with {} blocker(s): write the brief in {} until `canon briefs check` is clean; only then does the human answer it; {id} is not blocked meanwhile", counts.blockers, crate::served::place(brief.report_in(), brief.report_in())),
        });
        } else {
            // Advisories never block the human's answer: the planner's
            // polish step comes first, the human step stays after it.
            next.extend(polish_step(id, brief, true));
            next.extend(
                delegation_steps(ctx, brief)
                    .into_iter()
                    .filter(|step| !listed(step)),
            );
            next.push(NextStep {
                actor: StepActor::Human,
                role: None,
                command: format!("show the pending draft's brief in {} to the human and ask; {id} is not blocked meanwhile", crate::served::place(brief.report_in(), brief.report_in())),
                why: format!(
                    "{id}: `{draft}` is a pending draft ({}) and not yet part of the subject's scope: reopen, evidence and ship do not read it until the human approves it or a scenario is tagged `@flow:{draft}.*`, and then the subject cannot ship until the human answers; {}",
                    brief.unanswered(),
                    brief.record()
                ),
            });
        }
    }
    // The pending-draft step is not a gap: it must not hold back the advance.
    let before = next.len();
    let waiting = blocking(summary);
    if !waiting.is_empty() {
        // A brief `canon briefs check` still has blockers for is the planner's
        // to write; the human is asked only once every one is clean (0.22 D4).
        let unclean: Vec<&&BriefStatus> = waiting
            .iter()
            .filter(|brief| {
                brief
                    .findings
                    .as_ref()
                    .is_some_and(|counts| counts.blockers > 0)
            })
            .collect();
        if !unclean.is_empty() {
            for brief in unclean {
                let (Some(change), Some(counts)) =
                    (brief.change.as_deref(), brief.findings.as_ref())
                else {
                    continue;
                };
                next.push(NextStep {
                    actor: StepActor::Agent,
                    role: Some(Role::Planner),
                    command: format!("canon briefs check {change}"),
                    why: format!("{id}: {} blocker(s): write the brief in {} until `canon briefs check` is clean; only then does the human answer it", counts.blockers, crate::served::place(brief.report_in(), brief.report_in())),
                });
            }
            return;
        }
        for brief in &waiting {
            next.extend(polish_step(id, brief, false));
            next.extend(
                delegation_steps(ctx, brief)
                    .into_iter()
                    .filter(|step| !listed(step)),
            );
        }
        let places = waiting
            .iter()
            .map(|brief| crate::served::place(brief.report_in(), brief.report_in()).into_owned())
            .collect::<Vec<_>>()
            .join(", ");
        let named = waiting
            .iter()
            .map(|brief| brief.unanswered())
            .collect::<Vec<_>>()
            .join("; ");
        let tagged = waiting
            .iter()
            .filter_map(|brief| brief.change.as_deref())
            .map(|change| format!("`@flow:{change}.*`"))
            .collect::<Vec<_>>()
            .join(", ");
        let changes = waiting
            .iter()
            .filter_map(|brief| brief.change.as_deref())
            .map(|change| format!("`{change}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let held: Vec<String> = waiting
            .iter()
            .filter_map(|brief| {
                Some(format!(
                    "`{}`: {}",
                    brief.change.as_deref()?,
                    brief.held_scenarios?
                ))
            })
            .collect();
        let held = if held.is_empty() {
            String::new()
        } else {
            format!(
                "; scenarios held, by brief ({}), are skipped by `canon evidence add-all`",
                held.join(", ")
            )
        };
        let (answers, records) = if policy_never_approved {
            (
                "one answer approves brief and policy",
                "one call records the brief and the policy approval",
            )
        } else {
            (
                "one answer approves the brief",
                "one call records the brief's approval",
            )
        };
        next.push(NextStep {
            actor: StepActor::Human,
            role: None,
            command: format!(
                "show the brief in {places} to the human (`canon briefs get <change> --body`) and ask; build and attest nothing that answers to it until the human answers ({answers})"
            ),
            why: format!(
                "{id}: {named} (an older change's approval does not cover a new scope), and the approval is never assumed: `canon evidence add` refuses the scenarios tagged {tagged} and {changes}'s tasks (and {id}'s untagged scenarios not evidenced before {id} adopted its first change, while no adopted change is approved) until it is recorded; {} ({records}){held}",
                crate::brief::record_all(&waiting)
            ),
        });
        return;
    }

    // A shipped subject whose gate went red (0.18 D3) is reopened first:
    // every gap below is follow-up work inside its approved change. One that
    // waits for a brief review alone has no such work: the review clears it.
    if status == SubjectStatus::Shipped && summary.reopens {
        let tasks = match summary.briefs.last().and_then(|brief| brief.change.as_deref()) {
            Some(change) => format!("keep the follow-up in its approved change `{change}` (never `canon changes create`)"),
            None => "keep the follow-up in its change".to_string(),
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: reopen_command(id),
            why: format!(
                "{id} is shipped but its gate is red ({}); reopen it, {tasks}, then scenario, evidence and review, and ship it again",
                summary.red.join(", ")
            ),
        });
        return;
    }

    if summary.scenarios + summary.excluded == 0 {
        if let Some(step) = flow_step(id, all, taken, roots, summary, None) {
            next.push(step);
            return;
        }
        let roots_note = if roots.len() > 1 {
            format!(
                " (spec roots: {})",
                roots
                    .iter()
                    .map(ProjectId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            String::new()
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Implementer),
            command: format!("canon scenarios create --id <area>.<surface>.01 --title \"<behavior>\" --subject {id} --case happy --actor <unit> --session <session>{}", project_flag(roots, None)),
            why: format!("{id} owns no scenario; specify its behavior, one scenario per behavior{roots_note}"),
        });
        return;
    }

    let attested = matches!(
        status,
        SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
    );
    let (counted, _) = counted(ctx, subject);
    // A brief flow step with no scenario or no failure case is the more specific
    // scenario to add (the ship guard refuses on it), so it replaces the generic one.
    let hint = summary
        .missing_cases
        .first()
        .map(|gap| (gap.project_id.clone(), gap.surface.clone()))
        .or_else(|| {
            counted.first().and_then(|s| {
                s.scenario_id
                    .as_str()
                    .rsplit_once('.')
                    .map(|(surface, _)| (s.project_id.as_str().to_string(), surface.to_string()))
            })
        });
    if let Some(step) = flow_step(id, all, taken, roots, summary, hint) {
        next.push(step);
    } else if let Some(gap) = summary.missing_cases.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Implementer),
            command: format!(
                "canon scenarios create --id {} --title \"<what happens on this path>\" --subject {id} --case {} --actor <unit> --session <session>{}",
                next_number(taken, &gap.project_id, &gap.surface),
                gap.case,
                project_flag(roots, Some(&gap.project_id))
            ),
            why: format!("{id}: {} surface(s) lack a @case:{} scenario (first: {}); add one, never retag an existing scenario", summary.missing_cases.len(), gap.case, gap.surface),
        });
    }

    if attested {
        if let Some(first) = counted.iter().find(|s| !joins.verdict_state(s).0) {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!(
                    "{id}: {} of {} scenario(s) have no evidence; attest each{}",
                    summary.scenarios - summary.evidenced,
                    summary.scenarios,
                    if promote_manual { ", then `canon gate promote` (`write.promote: manual`)" } else { "" }
                ),
            });
        }
        // The evidence gate check calls stale because the steps changed (0.68).
        let other: Vec<&Scenario> = counted
            .iter()
            .copied()
            .filter(|s| canon_gate::freshness::evidence_of_other_steps(ctx, s).is_some())
            .collect();
        if let Some(first) = other.first() {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!("{id}: {} scenario(s) have other steps than their newest evidence is of (first: {}); test the steps they have now and record that", other.len(), first.scenario_id.as_str()),
            });
        }
        // A fixed blocker or an approved chore asks for the whole suite
        // again (0.22 D2); the re-review follows the new evidence.
        if let Some(gap) = summary.reverify.first() {
            for command in gap.commands() {
                next.push(NextStep {
                    actor: StepActor::Agent,
                    role: Some(Role::Implementer),
                    command,
                    why: gap.why(id),
                });
            }
        }
        if let Some(first) = counted
            .iter()
            .find(|s| joins.verdict_state(s).1 && !canon_gate::acceptance::is_accepted(ctx, s))
        {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Implementer),
                command: format!(
                    "canon evidence add --scenario {} --project {} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\"",
                    first.scenario_id.as_str(),
                    first.project_id.as_str()
                ),
                why: format!("{id}: {} scenario(s) have a divergent latest verdict; fix the behavior, then re-attest, or have a reviewer accept the tracked gap (`canon divergences accept`)", summary.divergent),
            });
        }
    }

    for (role, blocker) in
        blocker_fixers(ctx, &joins.blockers_of(&subject_change_ids(ctx, subject)))
    {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(role),
            command: format!(
                "canon findings close {}_{}_{} --disposition fixed --actor <unit> --session <session>",
                blocker.change_id.as_str(),
                blocker.round,
                blocker.seq
            ),
            why: format!("{id}: {} open blocker finding(s) (first: {}); fix it, {}then close it", summary.open_blockers, blocker.summary, crate::served::or("commit, ", "")),
        });
    }

    if let Some((change, why)) = summary.chore_reviews.first() {
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
            command: format!(
                "canon reviews change {} --project <root> --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<brief>\"",
                change.as_str()
            ),
            why: format!("{id}: {why}"),
        });
    }

    // One review is the look at a fix and the scenario's own: named once.
    let looks = look_steps(id, summary);
    if summary.review_due {
        let distinct_actor = review_rule(ctx).is_some_and(|rr| rr.distinct_actor);
        if let Some(first) = counted
            .iter()
            .find(|s| joins.verdict_state(s).0 && review_gap(ctx, s, distinct_actor).is_some())
        {
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
                command: format!(
                    "canon reviews scenario {1} --project {0} --actor <reviewer> --session <review-session> --role reviewer --original-spec-ref \"<feature file>\"",
                    first.project_id.as_str(),
                    first.scenario_id.as_str()
                ),
                why: format!(
                    "{id}: {} of {} scenario(s) lack a qualifying review{}; review from another session (--session must differ from every evidence session), as an actor other than the evidence actor",
                    summary.scenarios - summary.reviewed,
                    summary.scenarios,
                    review_breakdown(summary)
                ),
            });
        }
    }
    for look in looks {
        if !next[before..]
            .iter()
            .any(|step| step.command == look.command)
        {
            next.push(look);
        }
    }

    // Audits (0.15 D3): a refuted latest audit always blocks; an owed
    // sampled audit blocks once `require_audit` covers this status or
    // the next one — the same rule the ship guard applies.
    let audit_target = audit::active_require_audit(ctx)
        .and_then(|(ra, _)| {
            [Some(status), next_status(status)]
                .into_iter()
                .flatten()
                .find(|s| ra.covers(*s))
        })
        .unwrap_or(status);
    let audit_gaps = audit::subject_audit_gaps(ctx, &subject.subject_id, audit_target);
    let owned = subject_scenarios(ctx, &subject.subject_id);
    let project_of = |scenario: &str| {
        owned
            .iter()
            .find(|s| s.scenario_id.as_str() == scenario)
            .map_or("<root-id>", |s| s.project_id.as_str())
    };
    let audit_command = |scenario: &str| {
        format!(
            "canon evidence audit {scenario} --project {} --evaluator <evaluator> --evaluator-version <version> --evaluator-digest <sha256> --audit-result <confirmed|refuted|indeterminate> --ref \"<evaluator run>\" --role auditor --actor <evaluator>",
            project_of(scenario)
        )
    };
    for (class, why) in [
        (canon_gate::FailureClass::FalseSuccess, "scenario(s) have a refuted latest audit (false-success); fix the behavior, re-attest, and have the external evaluator re-audit"),
        (canon_gate::FailureClass::UncoveredCell, "sampled scenario(s) owe an audit; an external evaluator re-audits each, canon only records the result"),
    ] {
        let gaps: Vec<&canon_gate::Violation> = audit_gaps.iter().filter(|v| v.class == class).collect();
        if let Some(first) = gaps.first() {
            let command = audit_command(&first.subject);
            next.push(NextStep { command, why: format!("{id}: {} {why} (first: {})", gaps.len(), first.subject), actor: StepActor::Agent, role: Some(Role::Orchestrator) });
        }
    }

    // Every gap rule above was silent: the subject may move on (shipped
    // and retired have nowhere to go), unless a policy gap blocks it.
    if next.len() > before || !summary.brief_waits.is_empty() || !may_advance {
        return;
    }
    // The move to shipped is named only when it would be made (0.68, #441): its own checks run here, and the first thing one of them
    // finds is the step instead.
    if status == SubjectStatus::Verifying {
        if let Some((closed, detail)) = crate::policy_approval::closed_failure(&ctx.ctx.repo) {
            // A file that does not read may still hold an approval, so its cause says what to do.
            let command = match closed {
                crate::policy_approval::Closed::Changed => {
                    "canon policy approve --approver <human> --note \"<words>\"".to_string()
                }
                crate::policy_approval::Closed::Unreadable => crate::policy_approval::closed_hint(
                    &ctx.ctx.repo,
                    closed,
                    &format!("canon subjects move {id} --to shipped"),
                ),
            };
            next.push(NextStep {
                actor: StepActor::Human,
                role: None,
                command,
                why: format!("{id}: `canon subjects move {id} --to shipped` refuses now: {detail}"),
            });
            return;
        }
        let refusals = crate::subject::ship_refusals(&ctx.ctx.repo, ctx, &ship, subject);
        if let Some(first) = refusals.first() {
            let more = match refusals.len() - 1 {
                0 => String::new(),
                more => format!(" (and {more} more)"),
            };
            // A round is past the cap, or a record its count needs does not read, which the gate tells with the digests.
            let reason = if first.class == canon_gate::FailureClass::ReviewRoundCap {
                format!(
                    "{} {}: no override waives it; restore a record that does not read, else escalate the open P0/P1 findings to the human and record the next round of that stage with `--escalation <ref>` ({})",
                    first.class.as_str(),
                    first.subject,
                    crate::round_cap::ESCALATION_SHAPES
                )
            } else {
                first.line()
            };
            next.push(NextStep {
                actor: StepActor::Agent,
                role: Some(
                    first
                        .role()
                        .and_then(Role::parse)
                        .unwrap_or(Role::Orchestrator),
                ),
                command: first.command().unwrap_or("canon gate check").to_string(),
                why: format!(
                    "{id}: `canon subjects move {id} --to shipped` refuses now: {reason}{more}"
                ),
            });
            return;
        }
    }
    if let Some(to) = next_status(status) {
        let to = subject_status_name(to);
        let reviewed = if summary.review_due {
            " and reviewed"
        } else {
            ""
        };
        next.push(NextStep {
            actor: StepActor::Agent,
            role: Some(Role::Orchestrator),
            command: format!("canon subjects move {id} --to {to} --actor <unit> --session <session>"),
            why: match status {
                SubjectStatus::Proposed | SubjectStatus::Specced => format!("{id} has its scenarios and every required case; move it on"),
                SubjectStatus::Verifying => {
                    let approved = !summary.briefs.is_empty() && summary.briefs.iter().all(|brief| brief.approved);
                    let brief = match (!summary.pending_drafts.is_empty(), approved) {
                        (true, true) => "the briefs of its scope are approved (the draft is pending)",
                        (true, false) => "no brief of its scope is approved",
                        (false, true) => "the brief is approved",
                        (false, false) => "no brief is written to approve",
                    };
                    format!("{id}: every scenario is evidenced{reviewed}, with no blocker or case gap, and {brief}; ship it yourself unless the brief says the human ships")
                }
                _ => format!("{id}: every scenario is evidenced{reviewed}, with no blocker or case gap"),
            },
        });
    }
}

/// The human form (module doc).
pub fn render(report: &StatusReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "canon {}", report.canon_version);
    match (&report.policy.present, &report.policy.spec_coverage) {
        (false, _) => {
            let _ = writeln!(out, "policy: absent");
        }
        (true, None) => {
            let _ = writeln!(out, "policy: .canon/policy.yaml (no spec_coverage section)");
        }
        (true, Some(SpecCoverageSurface::Invalid { invalid })) => {
            let _ = writeln!(
                out,
                "policy: .canon/policy.yaml (spec_coverage INVALID — {invalid})"
            );
        }
        (
            true,
            Some(SpecCoverageSurface::Active {
                require_evidence,
                scope,
                exclude_lanes,
                require_cases,
                require_review,
                require_audit,
                require_ci_run,
                require_proof,
            }),
        ) => {
            let _ = writeln!(out, "policy: .canon/policy.yaml");
            let mut coverage = format!(
                "require_evidence={require_evidence} scope={}",
                list_or(scope, "<every scenario>")
            );
            if !exclude_lanes.is_empty() {
                let _ = write!(coverage, " exclude_lanes={}", exclude_lanes.join(", "));
            }
            let _ = writeln!(out, "  spec_coverage: {coverage}");
            let _ = writeln!(out, "  require_cases: {}", list_or(require_cases, "<none>"));
            let _ = match require_review {
                Some(rr) => writeln!(
                    out,
                    "  require_review: scope={} distinct_actor={} block_on_findings={}",
                    list_or(&rr.scope, "<every scenario>"),
                    rr.distinct_actor,
                    rr.block_on_findings
                ),
                None => writeln!(out, "  require_review: <absent>"),
            };
            if let Some(ra) = require_audit {
                let _ = writeln!(
                    out,
                    "  require_audit: {}",
                    crate::context::require_audit_line(ra)
                );
            }
            if let Some(rc) = require_ci_run {
                let _ = writeln!(
                    out,
                    "  require_ci_run: {}",
                    crate::context::require_ci_run_line(rc)
                );
            }
            if let Some(rp) = require_proof {
                let _ = writeln!(
                    out,
                    "  require_proof: {}",
                    crate::context::require_proof_line(rp)
                );
            }
        }
    }
    if let Some(level) = report.policy.level {
        match crate::policy_level::raise_hint(level) {
            Some(hint) => {
                let how = crate::served::within(canon_model::paths::POLICY_FILE);
                let _ = writeln!(out, "  level: {level} — {hint}{how}");
            }
            None => {
                let _ = writeln!(out, "  level: {level}");
            }
        }
    }
    if let Some(mode) = &report.advisory_mode {
        let _ = writeln!(out, "{}", mode.line());
        if let Some(ending) = &mode.ending {
            let _ = writeln!(out, "  {}", ending.line());
            for item in &ending.items {
                let _ = writeln!(out, "    {item}");
            }
        }
    }
    for warning in &report.warnings {
        let _ = writeln!(out, "warning: {warning}");
    }

    let _ = writeln!(out);
    if let Some(kinds) = report
        .dangling_references
        .as_ref()
        .and_then(crate::references::DanglingSummary::describe)
    {
        let count = report
            .dangling_references
            .as_ref()
            .map_or(0, |summary| summary.count);
        let _ = writeln!(
            out,
            "dangling references: {count} point at a source nothing committed holds ({kinds})"
        );
    }
    if let Some(settled) = report
        .dangling_references
        .as_ref()
        .and_then(|summary| summary.settled.as_ref())
    {
        let _ = writeln!(
            out,
            "settled references: {} to a lost source, settled with a reason ({})",
            settled.count,
            settled.describe()
        );
    }
    if let Some(retired) = report
        .dangling_references
        .as_ref()
        .and_then(|summary| summary.retired.as_ref())
        .and_then(|r| r.describe().map(|desc| (r.count, desc)))
    {
        let _ = writeln!(
            out,
            "retired scenario references: {} ({})",
            retired.0, retired.1
        );
    }
    let _ = writeln!(out, "subjects ({}):", report.subjects.len());
    for status in DISPLAY_ORDER {
        let name = subject_status_name(status);
        let group: Vec<&SubjectSummary> = report
            .subjects
            .iter()
            .filter(|s| s.status == name)
            .collect();
        if group.is_empty() {
            continue;
        }
        let _ = writeln!(out, "  {name} ({}):", group.len());
        for s in group {
            let mut line = format!("{} scenarios", s.scenarios);
            if s.excluded > 0 {
                let _ = write!(line, " (+{} excluded by lane)", s.excluded);
            }
            let _ = write!(line, ", {} evidenced", s.evidenced);
            if s.validated > 0 {
                let _ = write!(line, ", {} validated", s.validated);
            }
            if s.divergent > 0 {
                let _ = write!(line, ", {} divergent", s.divergent);
            }
            let _ = write!(line, ", {} reviewed", s.reviewed);
            if s.review_due && s.reviewed < s.scenarios {
                let _ = write!(line, " ({} due)", s.scenarios - s.reviewed);
            }
            if s.stale_reviews > 0 {
                let _ = write!(line, ", {} stale review(s)", s.stale_reviews);
            }
            if s.unsigned_reviews > 0 {
                let _ = write!(line, ", {} unsigned review(s)", s.unsigned_reviews);
            }
            let _ = write!(line, ", {} open blockers", s.open_blockers);
            if s.live_proof_waiting > 0 {
                let _ = write!(
                    line,
                    ", {} @proof:live waiting for live evidence",
                    s.live_proof_waiting
                );
            }
            let _ = writeln!(out, "    {}: {line}", s.id);
            for gap in &s.missing_cases {
                let _ = writeln!(out, "      missing @case:{} on {}", gap.case, gap.surface);
            }
            for line in &s.accepted_divergences {
                let _ = writeln!(out, "      advisory: {line}");
            }
            let many = s.briefs.len() > 1;
            for brief in &s.briefs {
                let of = match (many, brief.change.as_deref()) {
                    (true, Some(change)) => format!(
                        " [{change}{}]",
                        brief
                            .reason
                            .map_or(String::new(), |reason| format!(", {}", reason_word(reason)))
                    ),
                    _ => String::new(),
                };
                let _ = match (&brief.approval, &brief.brief, &brief.change) {
                    (Some(_), Some(_), _) if brief.changed => writeln!(out, "      brief{of}: not approved ({}); {}", brief.unanswered(), brief.record()),
                    (Some(approval), Some(path), _) if brief.legacy_approval => writeln!(
                        out,
                        "      brief{of}: approved in {path} — {approval}\n      advisory: that approval has no digest, so it does not follow the brief's text; to bind it, {}",
                        brief.record_digest_hint()
                    ),
                    (Some(approval), Some(path), _) if brief.carried => writeln!(out, "      brief{of}: approved in {path} — {approval}\n      advisory: {}", brief.holds()),
                    (Some(approval), Some(path), _) => writeln!(out, "      brief{of}: approved in {path} — {approval}"),
                    (None, Some(_), _) => writeln!(out, "      brief{of}: not approved ({})", brief.unanswered()),
                    (_, None, Some(change)) => writeln!(out, "      brief{of}: not approved (change `{change}` has no brief; advisory, nothing to approve yet)"),
                    _ => writeln!(out, "      brief{of}: not approved (no adopted change; advisory, nothing to approve yet)"),
                };
                if let (Some(held), Some(change)) = (brief.held_scenarios, brief.change.as_deref())
                {
                    let _ = writeln!(out, "      brief{of}: {held} scenario(s) held; `canon evidence add-all` skips them until `canon briefs approve {change}`{} answers it", crate::served::or(" (or `canon migrate` for a 0.30 brief)", ""));
                }
                for line in brief
                    .workflow
                    .iter()
                    .flat_map(crate::workflow::commands::WorkflowSummary::lines)
                {
                    let _ = writeln!(out, "      workflow{of}: {line}");
                }
                if brief.tree_unchanged {
                    // The review is named only when the gate asks for it: no current review of this code is on record.
                    let asked = s
                        .chore_reviews
                        .iter()
                        .any(|(change, _)| Some(change.as_str()) == brief.change.as_deref());
                    let _ = writeln!(out, "      chore{of}: the code tree is the one it was approved on, so it asks for no evidence{}", if asked { "; its change-level review is still asked" } else { "" });
                }
                if let Some(exempt) = &brief.scope_exempt {
                    let keys = exempt
                        .keys
                        .iter()
                        .map(|k| format!("`{k}`"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let _ = writeln!(out, "      chore{of}: {} scenario(s) need no new evidence by code scope ({keys}): no path in their scope changed since their evidence", exempt.scenarios);
                }
            }
            if !s.pending_drafts.is_empty() {
                let names = s
                    .pending_drafts
                    .iter()
                    .map(|d| format!("`{d}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let verb = if s.pending_drafts.len() == 1 {
                    "is a pending draft"
                } else {
                    "are pending drafts"
                };
                let _ = writeln!(out, "      {names} {verb}: not yet part of the subject's scope (never approved, not a chore, no scenario tagged `@flow:<change>.*`); reopen, evidence and ship do not read {}", if s.pending_drafts.len() == 1 { "it" } else { "them" });
            }
            for closed in &s.set_aside_changes {
                let refs = if closed.refs.is_empty() {
                    String::new()
                } else {
                    format!(" (refs: {})", closed.refs.join(", "))
                };
                let _ = writeln!(
                    out,
                    "      `{}` is {} by {} at {}: {}{refs}; no check asks for it",
                    closed.change, closed.state, closed.approver, closed.at, closed.reason
                );
                if closed.state == "deferred" {
                    let _ = writeln!(out, "      bring it back with `canon changes reopen {} --reason \"<why>\" --approver <name>` (a human decides; the brief then needs a new approval)", closed.change);
                }
            }
            for replaced in &s.replaced_changes {
                let change = &replaced.change;
                for one in &replaced.replaced_by {
                    let _ = writeln!(
                        out,
                        "      `{change}` is replaced by `{}`, recorded by {}: {}",
                        one.change, one.actor, one.reason
                    );
                }
                for one in &replaced.replaces {
                    let _ = writeln!(
                        out,
                        "      `{change}` replaces `{}`, recorded by {}: {}",
                        one.change, one.actor, one.reason
                    );
                }
                if let Some(command) = &replaced.drop_command {
                    let _ = writeln!(out, "      no verdict moved; giving `{change}` up is a person's decision: `{command}`");
                }
            }
            if !s.set_aside_scenarios.is_empty() {
                let names = s
                    .set_aside_scenarios
                    .iter()
                    .map(|x| format!("`{}`", x.scenario))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "      {} scenario(s) set aside, made only by closed changes: {names}",
                    s.set_aside_scenarios.len()
                );
            }
            for brief in &s.briefs {
                if let Some(counts) = brief.findings {
                    let of = match (many, brief.change.as_deref()) {
                        (true, Some(change)) => format!(" [{change}]"),
                        _ => String::new(),
                    };
                    let _ = writeln!(out, "      brief check{of}: {} blocker(s), {} advisory(ies); `canon briefs get` names the next step", counts.blockers, counts.advisories);
                }
            }
            for step in &s.flow {
                let _ = writeln!(
                    out,
                    "      flow {}{}",
                    step.id,
                    if step.gaps.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", step.gaps.join(", "))
                    }
                );
                for scenario in &step.scenarios {
                    let _ = writeln!(
                        out,
                        "        {} \"{}\"{} — evidence: {}, review: {}",
                        scenario.id,
                        scenario.title,
                        if scenario.failure { " [failure]" } else { "" },
                        if scenario.evidenced { "yes" } else { "none" },
                        scenario.review
                    );
                }
            }
            if !s.red.is_empty() {
                if status != SubjectStatus::Shipped {
                    let _ = writeln!(out, "      gate: red — {}; record the whole suite from CI (`canon evidence add-all --from-ci`, see the canon-gate skill)", s.red.join(", "));
                } else if awaits_brief(s) {
                    let _ = writeln!(out, "      gate: red — {}; reopening is refused until the brief above is approved (answer it, or remove its `@flow:` tags{}, after which `canon subjects unadopt` can take the change back)", s.red.join(", "), crate::served::within(".canon/specs"));
                } else if !s.reopens {
                    let _ = writeln!(
                        out,
                        "      gate: red — {}; a brief review clears it (see `next:`)",
                        s.red.join(", ")
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "      gate: red — {}; reopen with `{}`",
                        s.red.join(", "),
                        reopen_command(&s.id)
                    );
                }
            }
            out.push_str(&crate::stale_list::text(&s.stale_evidence, "      "));
        }
    }

    let _ = writeln!(out);
    if report.unowned.is_empty() {
        let _ = writeln!(out, "unowned: none");
    } else {
        let shown = report
            .unowned
            .iter()
            .take(NEXT_LIMIT)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = report.unowned.len().saturating_sub(NEXT_LIMIT);
        let _ = writeln!(
            out,
            "unowned ({}, no @subject): {shown}{}",
            report.unowned.len(),
            if more > 0 {
                format!(", … {more} more")
            } else {
                String::new()
            }
        );
    }

    if let Some(audits) = &report.audits {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "audits: {} sampled, {} confirmed, {} owed, {} refuted",
            audits.sampled,
            audits.confirmed,
            audits.owed.len(),
            audits.refuted.len()
        );
        for entry in audits.owed.iter().chain(&audits.refuted) {
            let evaluator = entry
                .evaluator
                .as_ref()
                .map_or_default(|e| format!(" by {e}"));
            let label = if entry.state == "refuted" {
                "false-success"
            } else {
                "owes an audit"
            };
            let _ = writeln!(
                out,
                "  {label}: {} ({}{evaluator})",
                entry.scenario, entry.state
            );
        }
    }
    let _ = writeln!(out);
    if report.next.is_empty() {
        if report
            .waiting_on
            .as_ref()
            .is_some_and(|waiting| !waiting.is_empty())
        {
            let _ = writeln!(out, "next: nothing for your role right now");
        } else {
            let _ = writeln!(out, "next: nothing — every subject is shipped or retired and every scenario has a subject");
        }
    } else {
        let _ = writeln!(out, "next:");
        for step in &report.next {
            let _ = writeln!(out, "  # {}", step.why);
            let _ = match step.actor {
                StepActor::Agent => writeln!(out, "  {}", step.command),
                StepActor::Human => writeln!(out, "  human: {}", step.command),
            };
        }
        if report.next_omitted > 0 {
            let _ = writeln!(out, "  … {} more once these are done", report.next_omitted);
        }
    }
    for (role, count) in report.waiting_on.iter().flatten() {
        let _ = writeln!(out, "waiting on {role}: {count}");
    }
    out
}

/// How a [`crate::brief::Reason`] reads in the human form.
fn reason_word(reason: crate::brief::Reason) -> &'static str {
    match reason {
        crate::brief::Reason::Tagged => "tagged",
        crate::brief::Reason::Approved => "approved",
        crate::brief::Reason::Chore => "chore",
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn list_or(values: &[String], empty: &str) -> String {
    if values.is_empty() {
        empty.to_string()
    } else {
        values.join(", ")
    }
}

/// The review next step's breakdown of stale and unsigned gaps, empty
/// when there are none.
fn review_breakdown(summary: &SubjectSummary) -> String {
    let mut parts = Vec::new();
    if summary.stale_reviews > 0 {
        parts.push(format!(
            "{} with a stale review (spec or evidence changed since it was reviewed)",
            summary.stale_reviews
        ));
    }
    if summary.unsigned_reviews > 0 {
        parts.push(format!(
            "{} with only indeterminate or unavailable reviews",
            summary.unsigned_reviews
        ));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join("; "))
    }
}
