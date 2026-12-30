//! The review record: verdict, pins of what was reviewed, outcome, and the approval relayed or delegated with it.

use std::collections::BTreeMap;

#[cfg(doc)]
use super::Finding;
use super::{deserialize_sha256_hex, is_false, EvidenceVerdict};
use crate::envelope::{Actor, CanonRecord, Envelope, RecordKind};
use crate::files::brief::BriefRead;
use crate::ids::{ChangeId, ProjectId, ReviewId, ScenarioId, SpecDigest, SubjectId};
use crate::provenance::{is_ticket_reference, EvidenceJudgmentKind};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which provenance a `Review` cites — exactly one of the two ref
/// fields the donor parity harness's review-ref set (`upstream_ref`,
/// `original_spec_ref`) requires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceRef {
    UpstreamRef(String),
    OriginalSpecRef(String),
}

/// A review attestation (join-spine `scenario_id` row: spec ↔ test ↔
/// ledger ↔ divergence). Mirrors the donor parity harness's required
/// review fields (`scenario_id`, `reviewer`, `pin`) plus its
/// provenance-ref requirement.
///
/// 0.15 adds what the review saw and how the reviewer's run ended, all
/// optional and absent when unset, so a review written before 0.15
/// reserializes byte-identically:
/// - `pins` (D1): the scenario's source digest and its latest evidence
///   records at review time. `canon reviews scenario` computes them; a pinned
///   review only counts while both still match the corpus.
/// - `outcome` (D4): `signed` (the default, and what every pre-0.15
///   review is), `indeterminate` or `unavailable`. Only `signed` is an
///   approval; the other two are recorded gaps.
/// - `reviewer_provider`/`reviewer_model`/`reviewer_harness` (D4): the
///   runtime that produced the review, as the caller reports it.
///
/// 0.16 D5 adds `artifacts`: the files the reviewer looked at
/// (screenshots, recordings), stored like evidence attachments and
/// re-hashed by the gate. Absent when empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Review {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    /// The scenario reviewed. Absent on a change-level review (0.23),
    /// which names the change in `change_id` instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_id: Option<ScenarioId>,
    /// The change reviewed, on a change-level review (0.23): a chore's
    /// sign-off, recorded by `canon reviews change`. Absent on a
    /// scenario review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<ChangeId>,
    pub reviewer: String,
    pub pin: String,
    /// `true` when the call named no commit and a canon server filled [`Self::pin`] in from the tip of its default
    /// branch. Absent when the caller named the commit, which is every record written in a folder.
    #[serde(default, skip_serializing_if = "is_false")]
    pub commit_defaulted: bool,
    pub provenance_ref: ProvenanceRef,
    /// What the review saw (D1). `None` on a review written before 0.15;
    /// `canon migrate` pins it (0.23), and until then it does not count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<ReviewPins>,
    /// How the reviewer's run ended (D4). Absent on the wire when
    /// `signed`, so a pre-0.15 review (no key) reads as signed.
    #[serde(default, skip_serializing_if = "ReviewOutcome::is_signed")]
    pub outcome: ReviewOutcome,
    /// The reviewer runtime's provider (D4), e.g. `anthropic`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_provider: Option<String>,
    /// The reviewer runtime's model id (D4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_model: Option<String>,
    /// The harness that ran the reviewer (D4), e.g. `omp` or `codex`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer_harness: Option<String>,
    /// What the reviewer looked at (0.16 D5), each file stored in the
    /// artifact store under its digest. Absent on the wire when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<ReviewArtifact>,
    /// The git tree id of the code the writing command saw (0.28 D7b):
    /// the working tree for the default `HEAD`, the commit's own code for
    /// an explicit rev; `.canon/`, spec roots and `code.exclude` are not
    /// part of it. Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Whether the working tree's code differed from `HEAD`'s when this was
    /// written (0.28 D7b). Absent on a record written before 0.28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree_dirty: Option<bool>,
    /// The id of the `canon reviews` run that wrote this review (0.30
    /// `record-links`): one ULID per run, shared by every review the run
    /// wrote, kept in the body so a rename, a rewrite or the move to the
    /// archive never changes it. A finding's `review_id` points at it. Absent
    /// on a review written before 0.30; such a review stays valid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<ReviewId>,
    /// Set on a plan review (0.46, `canon reviews brief`): the independent reviewer's verdict on a change's brief, bound to the digest of the brief as the
    /// reviewer read it. A review with `plan` is not a chore's sign-off: it has no `pins`, `code_tree` or `worktree_dirty`, and every reader that
    /// folds or counts reviews by change tells the two apart. Absent on every other review, so those reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanReview>,
    /// The workflow version (`<id>@<version>`) the record was made in (0.58, `--workflow`): a tag that names where
    /// the record belongs and never settles the step. Absent on a record written without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The step of `workflow` (0.58, `--step`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// What a plan review or a chore's sign-off read of the brief (0.62), beside the digest it holds. Absent on a
    /// scenario review and on a record of 0.61, so those reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_read: Option<BriefRead>,
    /// The blockers closed `fixed` whose fix this review is the look at (0.68). Decided when the review is recorded, from what
    /// was on record then. Absent when none waited for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixes_seen: Vec<FixSeen>,
    /// Surface-level review payload (`canon reviews surface`). Absent on scenario, change, and plan reviews so existing
    /// records reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceReview>,
    /// Number of candidate defects the reviewer dropped after verification (0.78.0, `--dropped-count`). Absent when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped_count: Option<u32>,
    /// `true` when the reviewer explicitly attested a clean pass with zero remaining defects (0.78.0, `--clean-pass`). Absent unless `true`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clean_pass: bool,
}

/// The verdict of a surface review (`canon reviews surface`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceVerdict {
    Pass,
    Reject,
}

impl SurfaceVerdict {
    pub const ALL: [SurfaceVerdict; 2] = [SurfaceVerdict::Pass, SurfaceVerdict::Reject];

    pub fn as_str(self) -> &'static str {
        match self {
            SurfaceVerdict::Pass => "pass",
            SurfaceVerdict::Reject => "reject",
        }
    }

    pub fn parse(s: &str) -> Result<Self, SurfaceVerdictError> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .ok_or_else(|| SurfaceVerdictError {
                value: s.to_string(),
            })
    }
}

/// `s` names no [`SurfaceVerdict`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown surface review verdict `{value}` (expected one of: pass, reject)")]
pub struct SurfaceVerdictError {
    pub value: String,
}

/// How completely the surface was shown to the reviewer during a surface review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SurfaceFidelity {
    Shown,
    Partly,
    NotShown,
}

impl SurfaceFidelity {
    pub const ALL: [SurfaceFidelity; 3] = [
        SurfaceFidelity::Shown,
        SurfaceFidelity::Partly,
        SurfaceFidelity::NotShown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SurfaceFidelity::Shown => "shown",
            SurfaceFidelity::Partly => "partly",
            SurfaceFidelity::NotShown => "not-shown",
        }
    }

    pub fn parse(s: &str) -> Result<Self, SurfaceFidelityError> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .ok_or_else(|| SurfaceFidelityError {
                value: s.to_string(),
            })
    }
}

/// `s` names no [`SurfaceFidelity`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown surface fidelity `{value}` (expected one of: shown, partly, not-shown)")]
pub struct SurfaceFidelityError {
    pub value: String,
}

/// Surface-level review payload recorded by `canon reviews surface`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceReview {
    /// Surface identifier (kebab-case slug).
    pub surface: String,
    /// Subjects covered by this surface review.
    pub subjects: Vec<SubjectId>,
    /// Overall verdict for the surface.
    pub verdict: SurfaceVerdict,
    /// Per-subject verdict overrides recorded from `--except <subject>=<verdict>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subject_verdicts: BTreeMap<SubjectId, SurfaceVerdict>,
    /// How completely the surface was shown during review.
    pub fidelity: SurfaceFidelity,
    /// Digest of covered subjects' scenario and brief meaning (`sha256:<64 hex>`).
    #[serde(deserialize_with = "deserialize_prefixed_sha256")]
    pub meaning_digest: String,
    /// Optional path globs from policy `code_scopes` for this surface.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_scopes: Vec<String>,
    /// Optional reviewer note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Reason workflow tagging was exempted when `workflows.required: true` (e.g. legacy subjects with no workflow records).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_exempt_reason: Option<String>,
}

impl SurfaceReview {
    /// Effective verdict for `subject_id`, or `None` when this surface review does not cover it.
    pub fn verdict_for(&self, subject_id: &SubjectId) -> Option<SurfaceVerdict> {
        if !self.subjects.contains(subject_id) {
            return None;
        }
        Some(
            self.subject_verdicts
                .get(subject_id)
                .copied()
                .unwrap_or(self.verdict),
        )
    }

    /// Whether this surface review qualifies `subject_id` as verified on the surface (`shown` + `pass`).
    pub fn passes_for(&self, subject_id: &SubjectId) -> bool {
        self.fidelity == SurfaceFidelity::Shown
            && self.verdict_for(subject_id) == Some(SurfaceVerdict::Pass)
    }
}

/// A fix a [`Review`] looked at (0.68).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FixSeen {
    /// The blocker, as `<change>#<round>.<seq>`.
    pub finding: String,
    /// `first_fixed.at` of the blocker: the same blocker fixed on another branch is another fix.
    pub first_fixed: DateTime<Utc>,
}

/// A file a [`Review`] binds (0.16 D5): what the reviewer looked at,
/// by repository-relative path and the sha256 of its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewArtifact {
    /// Repository-relative path, `/`-separated, as read at review time.
    pub path: String,
    /// 64 lowercase hex characters: sha256 over the file's bytes.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub sha256: String,
}

/// The verdict of a plan review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlanVerdict {
    /// The brief has no blocker left in the reviewer's view.
    Approve,
    /// The brief needs changes; its blockers are findings of the review.
    Revise,
}

impl PlanVerdict {
    pub const ALL: [PlanVerdict; 2] = [PlanVerdict::Approve, PlanVerdict::Revise];

    pub fn as_str(self) -> &'static str {
        match self {
            PlanVerdict::Approve => "approve",
            PlanVerdict::Revise => "revise",
        }
    }

    pub fn parse(s: &str) -> Result<Self, PlanVerdictError> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .ok_or_else(|| PlanVerdictError {
                value: s.to_string(),
            })
    }
}

/// `s` names no [`PlanVerdict`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown plan review verdict `{value}` (expected one of: approve, revise)")]
pub struct PlanVerdictError {
    pub value: String,
}

/// What a plan review (0.46) says: the round, the verdict and the digest of the brief it read (`sha256:<64 lowercase hex>`, the digest `canon briefs get
/// --body` prints). The review counts only while that digest is the brief's current one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PlanReview {
    /// The review's round, from 1: the planner's next brief after a `revise` is round 2.
    pub round: u32,
    pub verdict: PlanVerdict,
    /// `sha256:` and 64 lowercase hex characters.
    #[serde(deserialize_with = "deserialize_prefixed_sha256")]
    pub digest: String,
    /// The escalation an over-cap round rests on (0.61, `--escalation`): set only on a review whose round is past the
    /// policy's `max_rounds`, and absent on every other review, so those reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation: Option<Escalation>,
}

/// The human decision a review round past the policy's cap rests on (0.61, `--escalation`): the reference the writing
/// actor claims for it (a decision ticket `GT-<number>`, a memory id `MEM-<id>`, or an `https://` URL; an older record
/// holds `guillotine#<digits>`) and that actor. canon stores
/// the claim as made and never judges what it points at: it is a recorded claim, not a human act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Escalation {
    /// The reference, one line in one of the shapes [`Escalation::well_formed`] accepts.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The actor that wrote the record and claims the escalation.
    pub actor: String,
}

impl Escalation {
    /// Whether `reference` is one of the shapes an escalation takes: a decision ticket `GT-<number>`
    /// ([`is_ticket_reference`]), `MEM-` and an id of letters, digits and `-`, or `https://` and a URL with no white
    /// space. `guillotine#` and one or more digits, the ticket spelling of older records, is one too. Nothing around it
    /// is trimmed.
    pub fn well_formed(reference: &str) -> bool {
        if is_ticket_reference(reference) {
            return true;
        }
        if let Some(number) = reference.strip_prefix("guillotine#") {
            return !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        }
        if let Some(id) = reference.strip_prefix("MEM-") {
            return !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        }
        if let Some(rest) = reference.strip_prefix("https://") {
            return !rest.is_empty() && !rest.chars().any(char::is_whitespace);
        }
        false
    }
}

/// When a finding was first closed `fixed`, and by whom (0.68). Its presence asks for one look at the fix by somebody else
/// (`canon_gate::review_gate::FixedBlocker::look`). Every later close carries it, a dismissal too, so a look that was taken is
/// not asked for again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FirstFixed {
    pub at: DateTime<Utc>,
    /// Who closed it, with the role the call declared: none when it declared none.
    pub by: Actor,
    /// A close by an independent reviewer was the look (0.68), decided when it was recorded, as [`Review::fixes_seen`] is.
    #[serde(default, skip_serializing_if = "is_false")]
    pub looked: bool,
}

/// The review stage a [`Finding`] belongs to (0.61): `plan` when its `review_id` names a plan review, active or
/// archived, and `code` otherwise, `review_id` absent included. Decided once when the finding is written; a close
/// carries it. Rounds are counted per change and per stage, so a code review starts at its own round 1.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FindingStage {
    Plan,
    Code,
}

impl FindingStage {
    /// The wire spelling, as `#[serde(rename_all = "snake_case")]` writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            FindingStage::Plan => "plan",
            FindingStage::Code => "code",
        }
    }
}

impl Review {
    /// Tag the review with the workflow version and step it was made in (0.58).
    pub fn with_workflow_tag(
        mut self,
        workflow: impl Into<String>,
        step: impl Into<String>,
    ) -> Self {
        self.workflow = Some(workflow.into());
        self.step = Some(step.into());
        self
    }

    /// Name the `canon reviews` run that wrote this review (0.30).
    pub fn with_review_id(mut self, review_id: ReviewId) -> Self {
        self.review_id = Some(review_id);
        self
    }

    /// Record the code this review saw (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    pub fn new(
        envelope: Envelope,
        project_id: ProjectId,
        scenario_id: ScenarioId,
        reviewer: impl Into<String>,
        pin: impl Into<String>,
        provenance_ref: ProvenanceRef,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Review);
        Self {
            envelope,
            project_id,
            scenario_id: Some(scenario_id),
            change_id: None,
            reviewer: reviewer.into(),
            pin: pin.into(),
            commit_defaulted: false,
            provenance_ref,
            pins: None,
            outcome: ReviewOutcome::Signed,
            reviewer_provider: None,
            reviewer_model: None,
            reviewer_harness: None,
            artifacts: Vec::new(),
            code_tree: None,
            worktree_dirty: None,
            review_id: None,
            plan: None,
            workflow: None,
            step: None,
            brief_read: None,
            fixes_seen: Vec::new(),
            surface: None,
            dropped_count: None,
            clean_pass: false,
        }
    }

    /// What this review is of, as a label: its scenario id, its change
    /// id, or its surface name.
    pub fn target(&self) -> &str {
        match (&self.scenario_id, &self.change_id, &self.surface) {
            (Some(scenario_id), _, _) => scenario_id.as_str(),
            (None, Some(change_id), _) => change_id.as_str(),
            (None, None, Some(surface)) => surface.surface.as_str(),
            (None, None, None) => "",
        }
    }

    /// A change-level review (0.23): the sign-off of one change, as a
    /// chore's reviewer gives it. Pin it with a [`PinnedSpec::Brief`] pin.
    pub fn for_change(
        envelope: Envelope,
        project_id: ProjectId,
        change_id: ChangeId,
        reviewer: impl Into<String>,
        pin: impl Into<String>,
        provenance_ref: ProvenanceRef,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Review);
        Self {
            envelope,
            project_id,
            scenario_id: None,
            change_id: Some(change_id),
            reviewer: reviewer.into(),
            pin: pin.into(),
            commit_defaulted: false,
            provenance_ref,
            pins: None,
            outcome: ReviewOutcome::Signed,
            reviewer_provider: None,
            reviewer_model: None,
            reviewer_harness: None,
            artifacts: Vec::new(),
            code_tree: None,
            worktree_dirty: None,
            review_id: None,
            plan: None,
            workflow: None,
            step: None,
            brief_read: None,
            fixes_seen: Vec::new(),
            surface: None,
            dropped_count: None,
            clean_pass: false,
        }
    }

    /// A surface-level review (`canon reviews surface`): covers one or more subjects on a named surface.
    pub fn for_surface(
        envelope: Envelope,
        project_id: ProjectId,
        reviewer: impl Into<String>,
        pin: impl Into<String>,
        provenance_ref: ProvenanceRef,
        surface: SurfaceReview,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Review);
        Self {
            envelope,
            project_id,
            scenario_id: None,
            change_id: None,
            reviewer: reviewer.into(),
            pin: pin.into(),
            commit_defaulted: false,
            provenance_ref,
            pins: None,
            outcome: ReviewOutcome::Signed,
            reviewer_provider: None,
            reviewer_model: None,
            reviewer_harness: None,
            artifacts: Vec::new(),
            code_tree: None,
            worktree_dirty: None,
            review_id: None,
            plan: None,
            workflow: None,
            step: None,
            brief_read: None,
            fixes_seen: Vec::new(),
            surface: Some(surface),
            dropped_count: None,
            clean_pass: false,
        }
    }

    /// Whether this is a surface review (`canon reviews surface`).
    pub fn is_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// A plan review (0.46): the verdict of an independent reviewer on `change_id`'s brief, whose digest `plan` binds. It pins nothing and records no code.
    pub fn for_plan(
        envelope: Envelope,
        project_id: ProjectId,
        change_id: ChangeId,
        reviewer: impl Into<String>,
        pin: impl Into<String>,
        provenance_ref: ProvenanceRef,
        plan: PlanReview,
    ) -> Self {
        let mut review = Self::for_change(
            envelope,
            project_id,
            change_id,
            reviewer,
            pin,
            provenance_ref,
        );
        review.plan = Some(plan);
        review
    }

    /// Whether this is a plan review (0.46), not a scenario review or a chore's sign-off.
    pub fn is_plan(&self) -> bool {
        self.plan.is_some()
    }

    /// Record how many candidate defects the reviewer dropped after verification (0.78.0, `--dropped-count`).
    pub fn with_dropped_count(mut self, dropped_count: u32) -> Self {
        self.dropped_count = Some(dropped_count);
        self
    }

    /// Mark that the reviewer explicitly attested a clean pass with zero remaining defects (0.78.0, `--clean-pass`).
    pub fn with_clean_pass(mut self, clean_pass: bool) -> Self {
        self.clean_pass = clean_pass;
        self
    }
}

impl CanonRecord for Review {
    const KIND: RecordKind = RecordKind::Review;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// What a [`Review`] saw (0.15 D1, reshaped by 0.23 D5): the reviewed
/// scenario's digest (`scenario_digest`, of the kind `scenario_digest_scope`
/// names) and, per role, what the scenario's latest evidence said — its
/// verdict and the identity of the checks it bound (`checks`). A new
/// evidence record with the same verdict from the same checks leaves the
/// review current. `checks` is written even when empty, so "pinned with no
/// evidence" never reads as "unpinned".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReviewPins {
    pub scenario_digest: SpecDigest,
    /// Which digest `scenario_digest` holds, so the gate compares like
    /// with like. Absent means `file`: the review was pinned to the
    /// `.feature` file's `source_digest`, the only kind before
    /// `Scenario.scenario_digest` existed.
    #[serde(default, skip_serializing_if = "PinnedSpec::is_file")]
    pub scenario_digest_scope: PinnedSpec,
    /// The latest evidence's verdict and checks per role (0.23). `None`
    /// on a review pinned the 0.15–0.22 way, to evidence record ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<CheckPin>>,
    /// The evidence record files the review saw (0.15–0.22). Read only by
    /// `canon migrate`, which rewrites the review to `checks`; the gate
    /// does not count a review that carries only these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidencePin>,
}

/// What one role's latest evidence for a scenario said (0.23 D5): its
/// verdict and the identity of the checks it bound. A report-backed
/// record's checks are `<format>:<case name>` for each matched case; an
/// artifact-only record's are `sha256:<digest>` for each file. New
/// evidence with the same verdict and the same checks is the same pin.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct CheckPin {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Legacy pre-0.58a verdict (reads as `verification`). Absent on 0.58a+ records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<EvidenceVerdict>,
    /// 0.58a verification verdict (F3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<EvidenceVerdict>,
    /// 0.58a validation verdict (F3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<EvidenceVerdict>,
    /// Sorted, each once.
    pub checks: Vec<String>,
}

impl CheckPin {
    /// Build a 0.58a verification check pin.
    pub fn for_verification(
        role: Option<String>,
        verdict: EvidenceVerdict,
        checks: Vec<String>,
    ) -> Self {
        Self {
            role,
            verdict: None,
            verification: Some(verdict),
            validation: None,
            checks,
        }
    }

    /// Build a 0.58a validation check pin.
    pub fn for_validation(
        role: Option<String>,
        verdict: EvidenceVerdict,
        checks: Vec<String>,
    ) -> Self {
        Self {
            role,
            verdict: None,
            verification: None,
            validation: Some(verdict),
            checks,
        }
    }

    /// Resolve the pin's `(judgment_kind, verdict)` across legacy (`verdict`) and 0.58a (`verification`/`validation`).
    pub fn judgment(&self) -> Option<(EvidenceJudgmentKind, EvidenceVerdict)> {
        if let Some(v) = self.verification {
            Some((EvidenceJudgmentKind::Verification, v))
        } else if let Some(v) = self.validation {
            Some((EvidenceJudgmentKind::Validation, v))
        } else {
            self.verdict
                .map(|v| (EvidenceJudgmentKind::Verification, v))
        }
    }

    /// Effective verdict regardless of generation or judgment kind.
    pub fn effective_verdict(&self) -> Option<EvidenceVerdict> {
        self.judgment().map(|(_, v)| v)
    }
}

/// What a review's spec pin covers (0.15 D1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PinnedSpec {
    /// The whole `.feature` file (`Scenario.source_digest`): any edit to
    /// the file stales the review.
    #[default]
    File,
    /// The scenario alone (`Scenario.scenario_digest`): only an edit to
    /// the scenario or the context it inherits stales the review.
    Scenario,
    /// A change's brief (`brief.md` less its approval line): a
    /// change-level review (0.23) goes stale when the brief is edited.
    Brief,
}

impl PinnedSpec {
    pub fn is_file(&self) -> bool {
        *self == PinnedSpec::File
    }
}

/// One pinned evidence record (0.15–0.22): its ledger natural key (the
/// `task_id`, else the `scenario_id`, it is filed under) and its 12-hex
/// content digest, together the record's ledger file stem `<key>__<digest>`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct EvidencePin {
    pub key: String,
    pub digest: String,
}

/// How a reviewer's run ended (0.15 D4). Only `Signed` is an approval.
/// `Indeterminate` (the reviewer ran but could not reach a verdict) and
/// `Unavailable` (the reviewer could not run) are recorded so a failed
/// review is visible, never mistaken for a sign-off or a rejection.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReviewOutcome {
    #[default]
    Signed,
    Indeterminate,
    Unavailable,
}

impl ReviewOutcome {
    pub const ALL: [ReviewOutcome; 3] = [
        ReviewOutcome::Signed,
        ReviewOutcome::Indeterminate,
        ReviewOutcome::Unavailable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ReviewOutcome::Signed => "signed",
            ReviewOutcome::Indeterminate => "indeterminate",
            ReviewOutcome::Unavailable => "unavailable",
        }
    }

    pub fn parse(s: &str) -> Result<Self, ReviewOutcomeError> {
        Self::ALL
            .into_iter()
            .find(|o| o.as_str() == s)
            .ok_or_else(|| ReviewOutcomeError {
                value: s.to_string(),
            })
    }

    pub fn is_signed(&self) -> bool {
        *self == ReviewOutcome::Signed
    }
}

/// `s` names no [`ReviewOutcome`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown review outcome `{value}` (expected one of: signed, indeterminate, unavailable)")]
pub struct ReviewOutcomeError {
    pub value: String,
}

/// How an approval reached canon when an agent recorded it for a human
/// (0.32): the agent's declared role and actor, the tool the human was asked
/// with, and, where the record has no field of its own for them, the human's
/// name and answer. Written only for a relayed approval; a record without it
/// is the human's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalRelay {
    /// The role the recording agent declared (`--as` / `CANON_ROLE`).
    pub role: String,
    /// The agent's actor id.
    pub actor: String,
    /// The tool the human was asked with (`ask`, `AskUserQuestion`, `chat`).
    pub tool: String,
    /// The human's name, when the record holds it nowhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    /// The human's answer as given, when the record holds it nowhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// The delegation a finding settlement or a workflow retirement was recorded under (0.62): the owner of the policy entry
/// that gave the act, the role and the agent that took it, and the approved policy the entry stood in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActDelegation {
    /// The policy entry's `approver`: the owner who delegated.
    pub approver: String,
    /// The role the act was taken as.
    pub role: String,
    /// The agent that recorded it.
    pub actor: String,
    /// The digest of the approved policy (`sha256:<hex>`).
    pub policy_digest: String,
}

fn deserialize_prefixed_sha256<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    let valid = s.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if !valid {
        return Err(serde::de::Error::custom(format!(
            "plan digest {s:?} is not `sha256:` and 64 lowercase hex characters"
        )));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, project_id, round_trip_test};

    round_trip_test!(
        review_round_trips,
        Review::new(
            envelope(RecordKind::Review),
            project_id(),
            ScenarioId::parse("world.place-lock.01").unwrap(),
            "reviewer",
            "9c93d024b1a2",
            ProvenanceRef::UpstreamRef("routes/world.tsx#onPurchased".into())
        )
    );

    /// 0.15 D1/D4: a pre-0.15 review (no `pins`, `outcome` or reviewer
    /// runtime keys) reads back signed and unpinned, and reserializes
    /// byte-identically, so its content digest is unchanged.
    #[test]
    fn a_pre_015_review_is_byte_identical_and_reads_as_signed_and_unpinned() {
        let legacy = serde_json::json!({
            "schema": 1,
            "kind": "review",
            "at": "2026-07-01T09:00:00Z",
            "actor": {"agent_id": "reviewer-2", "role": "reviewer"},
            "project_id": "root",
            "scenario_id": "cart.add.01",
            "reviewer": "reviewer-2",
            "pin": "r1",
            "provenance_ref": {"original_spec_ref": "specs/x.feature"},
        });
        let review: Review = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(review.pins, None);
        assert_eq!(review.outcome, ReviewOutcome::Signed);
        assert_eq!(review.dropped_count, None);
        assert!(!review.clean_pass);
        assert_eq!(serde_json::to_value(&review).unwrap(), legacy);
    }

    #[test]
    fn review_dropped_count_and_clean_pass_round_trip() {
        let review = Review::new(
            envelope(RecordKind::Review),
            project_id(),
            ScenarioId::parse("world.place-lock.01").unwrap(),
            "reviewer",
            "9c93d024b1a2",
            ProvenanceRef::UpstreamRef("pr#9".into()),
        )
        .with_dropped_count(2)
        .with_clean_pass(true);
        let json = serde_json::to_value(&review).unwrap();
        assert_eq!(json["dropped_count"], 2);
        assert_eq!(json["clean_pass"], true);
        let decoded: Review = serde_json::from_value(json).unwrap();
        assert_eq!(decoded, review);
    }

    /// A pinned review with no checks keeps its empty `checks` list on
    /// the wire (pinned-with-nothing is not unpinned), a non-signed
    /// outcome and the reviewer runtime round-trip, and an unknown
    /// outcome is refused rather than read as signed.
    #[test]
    fn review_pins_and_outcome_round_trip_and_an_unknown_outcome_is_refused() {
        let mut review = Review::new(
            envelope(RecordKind::Review),
            project_id(),
            ScenarioId::parse("world.place-lock.01").unwrap(),
            "reviewer",
            "9c93d024b1a2",
            ProvenanceRef::UpstreamRef("pr#1".into()),
        );
        review.pins = Some(ReviewPins {
            scenario_digest: SpecDigest::of(b"feature"),
            scenario_digest_scope: PinnedSpec::File,
            checks: Some(Vec::new()),
            evidence: Vec::new(),
        });
        let json = serde_json::to_value(&review).unwrap();
        assert_eq!(json["pins"]["checks"], serde_json::json!([]));
        assert!(
            json["pins"].get("evidence").is_none(),
            "the 0.15–0.22 evidence-id list is not written by a 0.23 review"
        );
        assert!(
            json["pins"].get("scenario_digest_scope").is_none(),
            "a file pin is the default and is not written, so pre-scope pins read as file pins"
        );
        review.pins.as_mut().unwrap().scenario_digest_scope = PinnedSpec::Scenario;
        let json = serde_json::to_value(&review).unwrap();
        assert_eq!(json["pins"]["scenario_digest_scope"], "scenario");
        assert!(
            json.get("outcome").is_none(),
            "signed is the default and is not written"
        );
        assert_eq!(serde_json::from_value::<Review>(json).unwrap(), review);

        review.outcome = ReviewOutcome::Indeterminate;
        review.reviewer_provider = Some("openai".into());
        review.reviewer_model = Some("gpt-x".into());
        review.reviewer_harness = Some("codex".into());
        review.pins.as_mut().unwrap().checks = Some(vec![CheckPin::for_verification(
            Some("implementer".into()),
            EvidenceVerdict::Faithful,
            vec!["junit:cart.add.01".into()],
        )]);
        let json = serde_json::to_value(&review).unwrap();
        assert_eq!(json["outcome"], "indeterminate");
        assert_eq!(serde_json::from_value::<Review>(json).unwrap(), review);

        review.artifacts.push(ReviewArtifact {
            path: "reports/title.png".into(),
            sha256: "a".repeat(64),
        });
        let json = serde_json::to_value(&review).unwrap();
        assert_eq!(
            json["artifacts"],
            serde_json::json!([{"path": "reports/title.png", "sha256": "a".repeat(64)}])
        );
        assert_eq!(
            serde_json::from_value::<Review>(json.clone()).unwrap(),
            review
        );
        let mut bad_digest = json.clone();
        bad_digest["artifacts"][0]["sha256"] = serde_json::json!("not-a-digest");
        assert!(
            serde_json::from_value::<Review>(bad_digest).is_err(),
            "a review artifact names a real sha256 or is refused"
        );

        let mut bad = json;
        bad["outcome"] = serde_json::json!("approved");
        serde_json::from_value::<Review>(bad).unwrap_err();
        assert_eq!(
            ReviewOutcome::parse("unavailable"),
            Ok(ReviewOutcome::Unavailable)
        );
        ReviewOutcome::parse("approved").unwrap_err();
    }

    #[test]
    fn an_escalation_takes_a_ticket_a_memory_id_an_https_url_and_the_older_ticket_spelling() {
        for reference in [
            "GT-1",
            "GT-1263",
            "guillotine#1263",
            "MEM-A-1",
            "https://example.com/decision/1",
        ] {
            assert!(Escalation::well_formed(reference), "{reference}");
        }
        for reference in [
            "GT-",
            "GT-0",
            "GT-012",
            "GT-12x",
            "GT 1263",
            "GT-1263 ",
            "gt-1263",
            "guillotine#",
            "guillotine:1263",
        ] {
            assert!(!Escalation::well_formed(reference), "{reference}");
        }
    }
}
