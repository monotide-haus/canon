//! The finding record: one review issue, kept coherent on every way of building or reading it.

use super::{
    is_false, present_value, Escalation, FindingDisposition, FindingSeverity, FindingStage,
    FirstFixed,
};
#[cfg(doc)]
use super::{Divergence, DivergenceStatus, Review};
use crate::envelope::{CanonRecord, Envelope, RecordActivity, RecordKind};
use crate::evidence::{EvidenceViolation, FailureClass};
use crate::ids::{ChangeId, ReviewId, ScenarioId, Sha};
use crate::provenance::{RecordPointer, TextQuote};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One code-review finding (s43, the reviewed 14th kind): the durable
/// home for a single issue one reviewer raised in one review round on
/// one change. Before this kind existed, canon already CLASSIFIED
/// these during ingest
/// (`canon_ingest::artifact_adapter::ArtifactEventKind::CodeReviewFinding`,
/// a transient normalization enum) and then discarded them for want of
/// a record kind to write them into — so a release
/// narrative's issue counts could only ever be hand-typed into prose,
/// which is exactly how v0.4.0's git tag shipped two wrong numbers in
/// one sentence with nothing in canon able to contradict them.
///
/// Deliberately NOT a [`Review`] (a scenario-scoped parity attestation
/// with no finding text, round, disposition, or resolution) and NOT a
/// [`Divergence`] (which mandates a `scenario_id`, carries a single
/// `sha` with no raised-vs-resolved distinction, and has no rejected
/// disposition). A finding is scoped to the CHANGE under review, never
/// to a scenario, so it is a flat, non-area-scoped kind
/// ([`RecordKind::is_area_scoped`] is false for it) whose natural key
/// is the composite `{change_id}__{round:04}__{seq:04}`
/// (`canon_store::partition::resolve_partition`). No new join-spine
/// newtype is owed: `change_id` is [`crate::ids::ChangeId`], already
/// on the spine, so a finding joins finding → change → task through
/// keys that exist — and nothing joins TO a finding by id, since
/// [`Finding::introduced_by`] points at a SHA that [`crate::ids::Sha`]
/// already spines. `ChangeId`'s kebab grammar forbids `_`, which keeps
/// `__` an unambiguous split point in the composite.
///
/// # `reviewed_sha` is OPTIONAL, because most rounds review a worktree
/// A review round usually examines UNCOMMITTED work: the reviewer
/// reads a working tree, the author fixes what came back, and only the
/// result gets committed. That round has no sha for what it saw.
/// Round 8 of this very repo's v0.4.0 campaign was exactly that — ten
/// findings against a tree whose reviewed state was never committed
/// (its FIXES landed as `f438c610`, which is a different thing) — so a
/// required `reviewed_sha` would have silently excluded a third of the
/// backfill this kind exists to produce. `Some` means the reviewed
/// state WAS committed and this names it; `None` means it was a
/// worktree. `None` is never backfilled with "the commit nearest the
/// round", which would fabricate a provenance nobody reviewed.
/// Ordering rounds therefore uses `round`, never `reviewed_sha`.
///
/// # `resolution_sha` is the commit that CLOSED the finding
/// It is present if and only if `disposition` is
/// [`FindingDisposition::Fixed`]. `Fixed` without one, or one set
/// while `Open`, is incoherent and canon never stores it. The wire
/// form keeps `resolution_sha` a FLAT top-level field rather than
/// folding it into a `Fixed { resolution_sha }` struct variant (the
/// [`DivergenceStatus::Deferred`] idiom this crate otherwise reaches
/// for) precisely because the fix-of-fix join below reads it as a
/// top-level field, and a nested variant payload would bury the one
/// query this kind exists to serve under
/// `$.disposition.fixed.resolution_sha`.
///
/// A flat pair cannot make the incoherent state UNREPRESENTABLE, so
/// the type makes it unREACHABLE instead — on EVERY construction path
/// there is, because the claim is a biconditional and one open route
/// falsifies it:
///
/// - **Constructors.** [`Finding::fixed_by`] is the only path to
///   `Fixed` and it cannot be called without the closing sha, while
///   [`Finding::rejected`]/[`Finding::deferred`] clear it.
/// - **Mutation.** `disposition` and `resolution_sha` are the two
///   PRIVATE fields of an otherwise-`pub` record, read through
///   [`Finding::disposition`]/[`Finding::resolution_sha`]. While they
///   were `pub`, a clone-and-mutate reached either invalid state in
///   one line, so "the constructors are the only path" was a
///   convention rather than a guarantee.
/// - **Deserialization.** `Finding`'s [`Deserialize`] is hand-written,
///   not derived, and runs [`Finding::check_coherence`] before it
///   yields a value — so `serde_json::from_value` REFUSES an
///   incoherent body instead of materializing one that no constructor
///   could have produced.
///
/// The consequence worth stating plainly, because it is the property
/// the round trip rests on: every `Finding` VALUE that exists is
/// coherent, so a record canon itself wrote is always a record canon
/// can read back. A hand-authored on-disk body is the only remaining
/// way to express the incoherent pair, and [`Finding::from_body`] —
/// the read path's own entry point
/// (`canon_store::partition::validate_body`'s `Finding` arm) — reports
/// it as [`FailureClass::Malformed`] against `resolution_sha` BY NAME
/// rather than as an opaque deserialize failure, so it never quietly
/// counts as a fix nobody can point at a commit for.
///
/// # `introduced_by` is the commit that INTRODUCED the defect
/// `None` means the introducing commit could not be SOURCED — never
/// "there probably isn't one". It is never inferred from timing,
/// adjacency, `git blame` heuristics, or whichever commit happens to
/// precede the review round.
///
/// The consequence is load-bearing, and it is ONE sentence that every
/// consumer repeats verbatim rather than paraphrasing. This doc used
/// to assert a one-directional bound instead, which was wrong in the
/// over-counting direction and had already been copied into the CLI
/// help, the mart docs, the report panel, the dashboard and the skill
/// before anyone checked it against a corpus (s43 round 1 seq 1, and
/// round 2 findings 5 and 7 for the four surfaces the first correction
/// missed). The retired word is deliberately not repeated here: a
/// denial makes a reader weigh it against the word, and the word wins
/// — `canon_report::render::FIX_OF_FIX_MEANING` is the one place that
/// records the history, and this is its sentence, character for
/// character:
///
/// `fix_of_fix` bounds NOTHING — not from below, not from above: it
/// UNDER-counts, because an unsourced finding is never counted and a
/// fix in one change that breaks something first found while reviewing
/// a DIFFERENT change is not counted at all; it OVER-counts, because a
/// `resolution_sha` commit may carry work BEYOND the fix and every
/// finding recording that commit is counted regardless; and for any
/// individual match the data cannot say whether the fix or the other
/// work in that commit introduced the defect.
///
/// # Fix-of-fix is DERIVED, never stored
/// A finding is a *fix-of-fix* when its `introduced_by` equals some
/// EARLIER finding's `resolution_sha`. **EARLIER means lower
/// `(round, seq)` within the same `change_id`** — never "an earlier
/// `reviewed_sha`", because a round that reviewed a worktree has none,
/// and never `Envelope.at`, which is authoring time and can be
/// backfilled out of order. That relationship is computed by joining
/// findings to each other, and it MUST never become a stored boolean,
/// an `is_fix_of_fix` field, a severity variant, or a reviewer-set
/// label. The whole reason this kind exists is that the number stopped
/// being hand-typed; a stored flag would merely relocate the
/// hand-typing from the release notes into the record.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct Finding {
    #[serde(flatten)]
    pub envelope: Envelope,
    /// The change under review — the finding's scope, the first
    /// component of its natural key, and its join onto the existing
    /// spine (finding → change → task).
    pub change_id: ChangeId,
    /// The commit whose state this round reviewed, when that state was
    /// committed at all — see this type's doc: `None` is a round that
    /// reviewed an uncommitted working tree, which is the common case,
    /// and is never backfilled by guessing a nearby commit.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub reviewed_sha: Option<Sha>,
    /// `true` when the call named no commit and a canon server filled [`Self::reviewed_sha`] in, as
    /// [`Review::commit_defaulted`]; a close carries it. No part of [`Finding::identity_key`]: a canon older than 0.63
    /// closes the finding without it, and that close is still a version of this finding.
    #[serde(default, skip_serializing_if = "is_false")]
    pub commit_defaulted: bool,
    /// Which review round on this change raised it (1-based). This, not
    /// `reviewed_sha`, is what orders rounds — a round that reviewed a
    /// worktree has no sha to order by.
    pub round: u32,
    /// This finding's index WITHIN `round` (1-based) — `round` alone
    /// does not identify a finding, so the two together with
    /// `change_id` form the natural key.
    pub seq: u32,
    pub severity: FindingSeverity,
    /// PRIVATE, with [`Finding::disposition`] the reader (type doc):
    /// half of the biconditional, and a `pub` half is a one-line route
    /// around every constructor that upholds it.
    disposition: FindingDisposition,
    /// Who raised it. A plain string for the same reason
    /// [`Divergence::reviewer`] is one — a reviewer may be a human name
    /// a canon [`crate::ids::RoleId`] does not model.
    pub reviewer: String,
    /// One line of what the finding IS, in the reviewer's own words.
    pub summary: String,
    /// The commit that closed it — see this type's doc: present iff
    /// `disposition` is [`FindingDisposition::Fixed`]. PRIVATE for the
    /// same reason `disposition` is, and read through
    /// [`Finding::resolution_sha`].
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    resolution_sha: Option<Sha>,
    /// The commit that introduced the defect — see this type's doc:
    /// `None` means UNSOURCED, never "no cause", and is one of the two
    /// reasons a derived fix-of-fix count UNDER-counts.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub introduced_by: Option<Sha>,
    /// The reviewer SAYS the introducing commit is not known (0.30
    /// `record-links`): a defect finding (`blocker`, `should_fix`) that
    /// `canon findings create` writes names its introducing commit in
    /// `introduced_by` or sets this mark, never both and never neither. It
    /// is its own field so "not known" is never mixed into the commit slot
    /// and a derived count still reads an unsourced finding as UNKNOWN.
    /// Absent unless `true`; a finding written before 0.30 has neither.
    #[serde(default, skip_serializing_if = "is_false")]
    pub introduced_unknown: bool,
    /// The `canon reviews` run this finding came out of (0.30
    /// `record-links`): the `review_id` its reviews carry. Absent when the
    /// finding was not raised in a recorded review, and on every finding
    /// written before 0.30.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub review_id: Option<ReviewId>,
    /// Where in the tree, as `path/to/file.rs:120-134`. A plain string:
    /// a line range is not a canon join key and inventing a newtype for
    /// it would spine nothing.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub file_ref: Option<String>,
    /// TextQuoteSelector lines extracted from a ranged `--file-ref` at the reviewed revision (0.58a F3).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub file_quote: Option<TextQuote>,
    /// RFC 6901 JSON Pointer target inside a committed newest-generation record (0.58a F5).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub pointer: Option<RecordPointer>,
    /// After a `fixed` close, fresh evidence for these alone re-verifies
    /// the fix; empty (the default, and absent from the wire) means the
    /// whole subject, as before 0.24.1. An id names the scenario in every
    /// spec root that carries it; a close inherits the list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenario_ids: Vec<ScenarioId>,
    /// Why the closing version closed it (0.25, #98): the rationale a
    /// `rejected` or `deferred` finding owes its reader, optional on
    /// `fixed`. Absent on every record written before 0.25 and on an
    /// `open` finding, and absent from the wire then, so an old record
    /// re-serializes byte-identically. Part of the disposition
    /// transition, not of the finding's identity
    /// ([`Finding::is_disposition_transition_of`]).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub reason: Option<String>,
    /// The git tree id of the code the round reviewed (0.28 D7b): the
    /// working tree for the default `HEAD`, the commit's own code for an
    /// explicit `--rev`. Absent on a finding written before 0.28; a close
    /// copies it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub code_tree: Option<String>,
    /// Whether the working tree's code differed from `HEAD`'s when the round
    /// was raised (0.28 D7b).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub worktree_dirty: Option<bool>,
    /// The code tree at the resolution commit, set with `resolution_sha` by a
    /// `fixed` close (0.28 D7b).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub resolution_code_tree: Option<String>,
    /// Whether the working tree differed from `HEAD`'s when the finding was
    /// closed `fixed` (0.28 D7b).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub resolution_worktree_dirty: Option<bool>,
    /// Preserved close timestamp when a `fixed` finding's `resolution_sha` is updated to a
    /// squash-merged or rebased commit with the same `resolution_code_tree` (0.58 F2 / #288).
    /// `canon_gate::review_gate::fixed_blockers` uses `fixed_at.unwrap_or(envelope.at)` so
    /// post-fix evidence recorded before the SHA update stays valid. Absent on ordinary closes.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub fixed_at: Option<DateTime<Utc>>,
    /// The first `fixed` close (0.68). Its presence is what asks for a look at the fix by somebody else: a finding closed
    /// by a canon before 0.68 has none and is asked for nothing new. A later dismissal carries it; an open finding has none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub first_fixed: Option<FirstFixed>,
    /// The workflow version (`<id>@<version>`) the record was made in (0.58, `--workflow`): a tag that names where
    /// the record belongs and never settles the step. Absent on a record written without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The step of `workflow` (0.58, `--step`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The review stage of the finding (0.61), decided when it is written ([`FindingStage`]); a close carries it.
    /// Absent on a finding written before 0.61, whose stage a reader derives from `review_id` the same way.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub stage: Option<FindingStage>,
    /// The escalation an over-cap round rests on (0.61, `--escalation`): set only on a finding whose round is past the
    /// policy's `max_rounds`. A close carries it, so a closed over-cap finding never reads as unescalated.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub escalation: Option<Escalation>,
    /// The command that reproduces the defect (0.78.0, `--repro-cmd`). Carried over on close.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub repro_cmd: Option<String>,
    /// What the reviewer observed when reproducing the defect (0.78.0, `--observed`). Carried over on close.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub observed: Option<String>,
    /// What the reviewer expected instead (0.78.0, `--expected-outcome`). Carried over on close.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub expected_outcome: Option<String>,
}

/// [`Finding`]'s deserialize-only twin: the SAME wire shape, with no
/// coherence rule attached.
///
/// It exists because `Finding`'s own [`Deserialize`] must run
/// [`Finding::check_coherence`] before yielding a value (type doc), and
/// a hand-written `Deserialize` that called itself would recurse. So
/// the derive lives here, on a type nothing outside this module can
/// name, and both entry points ([`Finding::deserialize`] and
/// [`Finding::from_body`]) funnel through [`FindingWire::into_finding`]
/// — ONE place where the wire form becomes a `Finding`, so the two can
/// never disagree about what a valid body is.
///
/// The duplicated field list is compile-guarded rather than trusted:
/// `into_finding` builds `Finding` with a struct literal, so a field
/// added to `Finding` and not to this twin fails to compile. Serde
/// ATTRIBUTE drift is caught by `finding_with_every_optional_round_trips`,
/// which round-trips a fully-populated record through this exact path.
/// `skip_serializing_if` is deliberately absent: this type is never
/// serialized, and [`Finding`]'s own `Serialize` derive still owns the
/// absent-vs-`null` wire rule.
#[derive(Deserialize)]
struct FindingWire {
    #[serde(flatten)]
    envelope: Envelope,
    change_id: ChangeId,
    #[serde(default, deserialize_with = "present_value")]
    reviewed_sha: Option<Sha>,
    #[serde(default)]
    commit_defaulted: bool,
    round: u32,
    seq: u32,
    severity: FindingSeverity,
    disposition: FindingDisposition,
    reviewer: String,
    summary: String,
    #[serde(default, deserialize_with = "present_value")]
    resolution_sha: Option<Sha>,
    #[serde(default, deserialize_with = "present_value")]
    introduced_by: Option<Sha>,
    #[serde(default)]
    introduced_unknown: bool,
    #[serde(default, deserialize_with = "present_value")]
    review_id: Option<ReviewId>,
    #[serde(default, deserialize_with = "present_value")]
    file_ref: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    file_quote: Option<TextQuote>,
    #[serde(default, deserialize_with = "present_value")]
    pointer: Option<RecordPointer>,
    #[serde(default)]
    scenario_ids: Vec<ScenarioId>,
    #[serde(default, deserialize_with = "present_value")]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    code_tree: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    worktree_dirty: Option<bool>,
    #[serde(default, deserialize_with = "present_value")]
    resolution_code_tree: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    resolution_worktree_dirty: Option<bool>,
    #[serde(default, deserialize_with = "present_value")]
    fixed_at: Option<DateTime<Utc>>,
    #[serde(default, deserialize_with = "present_value")]
    first_fixed: Option<FirstFixed>,
    #[serde(default, deserialize_with = "present_value")]
    workflow: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    step: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    stage: Option<FindingStage>,
    #[serde(default, deserialize_with = "present_value")]
    escalation: Option<Escalation>,
    #[serde(default, deserialize_with = "present_value")]
    repro_cmd: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    observed: Option<String>,
    #[serde(default, deserialize_with = "present_value")]
    expected_outcome: Option<String>,
}

impl FindingWire {
    /// The one gate every wire body passes through on its way to being
    /// a [`Finding`] value.
    fn into_finding(self) -> Result<Finding, EvidenceViolation> {
        let finding = Finding {
            envelope: self.envelope,
            change_id: self.change_id,
            reviewed_sha: self.reviewed_sha,
            commit_defaulted: self.commit_defaulted,
            round: self.round,
            seq: self.seq,
            severity: self.severity,
            disposition: self.disposition,
            reviewer: self.reviewer,
            summary: self.summary,
            resolution_sha: self.resolution_sha,
            introduced_by: self.introduced_by,
            introduced_unknown: self.introduced_unknown,
            review_id: self.review_id,
            file_ref: self.file_ref,
            file_quote: self.file_quote,
            pointer: self.pointer,
            scenario_ids: self.scenario_ids,
            reason: self.reason,
            code_tree: self.code_tree,
            worktree_dirty: self.worktree_dirty,
            resolution_code_tree: self.resolution_code_tree,
            resolution_worktree_dirty: self.resolution_worktree_dirty,
            fixed_at: self.fixed_at,
            first_fixed: self.first_fixed,
            workflow: self.workflow,
            step: self.step,
            stage: self.stage,
            escalation: self.escalation,
            repro_cmd: self.repro_cmd,
            observed: self.observed,
            expected_outcome: self.expected_outcome,
        };
        finding.check_coherence()?;
        Ok(finding)
    }
}

/// Hand-written so the `disposition` ⇔ `resolution_sha` biconditional
/// holds for every `Finding` VALUE, not merely for every value some
/// constructor produced (type doc). A derived `Deserialize` was the
/// open route: `serde_json::from_value` built `Fixed` with no closing
/// sha, and that value then serialized to a body the read path
/// rejects — a record canon wrote and canon could not read.
///
/// The violation's own `detail` is carried into the serde error rather
/// than a restated message, so a caller that only has the `Err` still
/// reads the same sentence [`Finding::check_coherence`] produces.
/// [`Finding::from_body`] is the entry point that keeps the STRUCTURED
/// [`EvidenceViolation`] (subject `resolution_sha`, class
/// [`FailureClass::Malformed`]) instead of flattening it to text.
impl<'de> Deserialize<'de> for Finding {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        FindingWire::deserialize(deserializer)?
            .into_finding()
            .map_err(|violation| serde::de::Error::custom(violation.detail))
    }
}

impl Finding {
    /// A freshly raised finding: `Open`, with no resolution, no sourced
    /// introducing commit, no reviewed sha, and no file ref. A round
    /// that reviewed a COMMITTED state adds it with
    /// [`Self::reviewing_sha`]. Every closed state is reached through
    /// [`Self::fixed_by`]/[`Self::rejected`]/[`Self::deferred`], which
    /// is what makes the `disposition`/`resolution_sha` pairing
    /// unconstructible-wrong through this API (see the type doc).
    pub fn new(
        mut envelope: Envelope,
        change_id: ChangeId,
        round: u32,
        seq: u32,
        severity: FindingSeverity,
        reviewer: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Finding);
        if envelope.schema >= RecordKind::Finding.schema_version() && envelope.activity.is_none() {
            envelope.activity = Some(RecordActivity::FindingRaised);
        }
        Self {
            envelope,
            change_id,
            reviewed_sha: None,
            commit_defaulted: false,
            round,
            seq,
            severity,
            disposition: FindingDisposition::Open,
            reviewer: reviewer.into(),
            summary: summary.into(),
            resolution_sha: None,
            introduced_by: None,
            introduced_unknown: false,
            review_id: None,
            file_ref: None,
            file_quote: None,
            pointer: None,
            scenario_ids: Vec::new(),
            reason: None,
            code_tree: None,
            worktree_dirty: None,
            resolution_code_tree: None,
            resolution_worktree_dirty: None,
            fixed_at: None,
            first_fixed: None,
            workflow: None,
            step: None,
            stage: None,
            escalation: None,
            repro_cmd: None,
            observed: None,
            expected_outcome: None,
        }
    }

    /// Tag the finding version with the workflow version and step it was made in (0.58): state, not identity, so
    /// a close may carry another tag than the finding it closes.
    pub fn with_workflow_tag(
        mut self,
        workflow: impl Into<String>,
        step: impl Into<String>,
    ) -> Self {
        self.workflow = Some(workflow.into());
        self.step = Some(step.into());
        self
    }

    /// Record the code the round reviewed (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    /// Record the code at the resolution commit (0.28 D7b); only meaningful
    /// with [`Self::fixed_by`].
    pub fn with_resolution_code(
        mut self,
        code_tree: impl Into<String>,
        worktree_dirty: bool,
    ) -> Self {
        self.resolution_code_tree = Some(code_tree.into());
        self.resolution_worktree_dirty = Some(worktree_dirty);
        self
    }

    /// Name the COMMITTED state this round reviewed. Only call it when
    /// the reviewed state really was a commit — a round that read a
    /// working tree leaves `reviewed_sha` absent rather than borrowing
    /// an adjacent sha (type doc).
    pub fn reviewing_sha(mut self, reviewed_sha: Sha) -> Self {
        self.reviewed_sha = Some(reviewed_sha);
        self
    }

    /// What became of this finding. A reader, because the field is
    /// private (type doc): the biconditional cannot survive a `pub`
    /// half that a clone-and-mutate flips in one line.
    pub fn disposition(&self) -> FindingDisposition {
        self.disposition
    }

    /// The commit that closed it — `Some` if and only if
    /// [`Self::disposition`] is [`FindingDisposition::Fixed`] (type
    /// doc). Private for [`Self::disposition`]'s reason.
    pub fn resolution_sha(&self) -> Option<&Sha> {
        self.resolution_sha.as_ref()
    }

    /// Close it as `Fixed` BY `resolution_sha` — the only path to
    /// [`FindingDisposition::Fixed`], so the state can never exist
    /// without the commit that produced it.
    pub fn fixed_by(mut self, resolution_sha: Sha) -> Self {
        self.disposition = FindingDisposition::Fixed;
        self.resolution_sha = Some(resolution_sha);
        if self.envelope.schema >= RecordKind::Finding.schema_version() {
            self.envelope.activity = Some(RecordActivity::FindingClosed);
        }
        self
    }

    /// Preserves the original `fixed` close timestamp across a squash-merge/rebase SHA update
    /// when `resolution_code_tree` did not change (0.58 F2 / #288).
    pub fn with_fixed_at(mut self, at: DateTime<Utc>) -> Self {
        self.fixed_at = Some(at);
        self
    }

    /// Records the first `fixed` close ([`Finding::first_fixed`]) on this one or on a later close.
    pub fn with_first_fixed(mut self, first_fixed: FirstFixed) -> Self {
        self.first_fixed = Some(first_fixed);
        self
    }

    /// Close it as `Rejected` — no commit closed it, so any
    /// previously-set `resolution_sha` is cleared rather than left to
    /// contradict the disposition.
    pub fn rejected(mut self) -> Self {
        self.disposition = FindingDisposition::Rejected;
        self.resolution_sha = None;
        self.resolution_code_tree = None;
        self.resolution_worktree_dirty = None;
        self.fixed_at = None;
        if self.envelope.schema >= RecordKind::Finding.schema_version() {
            self.envelope.activity = Some(RecordActivity::FindingClosed);
        }
        self
    }

    /// Postpone it — same clearing rule as [`Self::rejected`].
    pub fn deferred(mut self) -> Self {
        self.disposition = FindingDisposition::Deferred;
        self.resolution_sha = None;
        self.resolution_code_tree = None;
        self.resolution_worktree_dirty = None;
        self.fixed_at = None;
        if self.envelope.schema >= RecordKind::Finding.schema_version() {
            self.envelope.activity = Some(RecordActivity::FindingClosed);
        }
        self
    }

    /// Say why it was closed (see [`Finding::reason`]).
    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// Record the SOURCED introducing commit. There is deliberately no
    /// "guess it" counterpart: if it cannot be sourced, the field stays
    /// `None`, which is one of the two reasons a derived fix-of-fix
    /// count UNDER-counts (type doc's canonical sentence).
    pub fn with_introduced_by(mut self, introduced_by: Sha) -> Self {
        self.introduced_by = Some(introduced_by);
        self
    }

    /// Say the introducing commit is not known (0.30): the other half of
    /// the rule that a new defect finding names a commit or says so.
    pub fn introduced_unknown(mut self) -> Self {
        self.introduced_unknown = true;
        self
    }

    /// Name the `canon reviews` run this finding came out of (0.30).
    pub fn raised_in_review(mut self, review_id: ReviewId) -> Self {
        self.review_id = Some(review_id);
        self
    }

    /// Record the review stage the finding belongs to (0.61).
    pub fn in_stage(mut self, stage: FindingStage) -> Self {
        self.stage = Some(stage);
        self
    }

    /// Record the escalation an over-cap round rests on (0.61).
    pub fn escalated(mut self, escalation: Escalation) -> Self {
        self.escalation = Some(escalation);
        self
    }

    pub fn with_file_ref(mut self, file_ref: impl Into<String>) -> Self {
        self.file_ref = Some(file_ref.into());
        self
    }

    pub fn with_file_quote(mut self, file_quote: TextQuote) -> Self {
        self.file_quote = Some(file_quote);
        self
    }

    pub fn with_pointer(mut self, pointer: RecordPointer) -> Self {
        self.pointer = Some(pointer);
        self
    }

    /// Record the reproduction command for this finding (0.78.0, `--repro-cmd`).
    pub fn with_repro_cmd(mut self, repro_cmd: impl Into<String>) -> Self {
        self.repro_cmd = Some(repro_cmd.into());
        self
    }

    /// Record what was observed when reproducing this finding (0.78.0, `--observed`).
    pub fn with_observed(mut self, observed: impl Into<String>) -> Self {
        self.observed = Some(observed.into());
        self
    }

    /// Record what was expected instead (0.78.0, `--expected-outcome`).
    pub fn with_expected_outcome(mut self, expected_outcome: impl Into<String>) -> Self {
        self.expected_outcome = Some(expected_outcome.into());
        self
    }
    /// Name the scenarios this finding is about (see
    /// [`Finding::scenario_ids`]); each id once, in the order given.
    pub fn with_scenario_ids(mut self, scenario_ids: impl IntoIterator<Item = ScenarioId>) -> Self {
        for id in scenario_ids {
            if !self.scenario_ids.contains(&id) {
                self.scenario_ids.push(id);
            }
        }
        self
    }

    /// Is `self` the SAME finding as `earlier`, differing only in how it
    /// was DISPOSED of?
    ///
    /// This is the one exemption `canon_gate`'s natural-key uniqueness
    /// rule makes, and it is stated here rather than there because only
    /// this type knows which of its fields carry identity and which
    /// carry state. Every identity/content field must be byte-equal;
    /// only `disposition`, its coupled `resolution_sha` and the closing
    /// `reason` may move.
    /// `Envelope` is excluded deliberately — a transition is authored at
    /// a later instant by whoever closed it, and requiring the original
    /// author's `at` would make closing a finding impossible.
    ///
    /// # Why an exemption exists at all
    /// A finding is raised `Open` and later becomes `Fixed`/`Rejected`/
    /// `Deferred`; every reader folds by natural key to the latest
    /// version, which is what makes the derived dispositions "what is
    /// open NOW". Without a way to write that second version the
    /// disposition columns could only ever report the state a finding
    /// was BORN in, and a repo that recorded its findings at review time
    /// — rather than after fixing them — could never say it fixed
    /// anything. The uniqueness rule still holds where it matters: two
    /// DIFFERENT findings under one `{change_id}__{round}__{seq}` are
    /// two reviewers' work collapsed into one identity, and this
    /// predicate refuses that exactly as before.
    pub fn is_disposition_transition_of(&self, earlier: &Finding) -> bool {
        // A no-op resubmission is not a transition: it carries no
        // new fact, and admitting it would let an identical body
        // append forever at one key. Updating `resolution_sha` on an
        // already-`Fixed` finding (e.g. after squash-merge or rebase,
        // 0.58 F2 / #288) is a real state transition when the SHA moves.
        let state_moved = self.disposition != earlier.disposition
            || (self.disposition == FindingDisposition::Fixed
                && self.resolution_sha != earlier.resolution_sha);
        state_moved && self.identity_key() == earlier.identity_key()
    }

    /// What makes records versions of ONE finding: the natural key
    /// (`change_id`, `round`, `seq`) and every field a close carries over
    /// unchanged, spelled as one string. Two records with the same key
    /// and the same `identity_key` are one finding at two points of its
    /// life; with the same key and another `identity_key` they are two
    /// findings that two reviewers' checkouts put under one id, and a
    /// reader that folds them to "the latest of the id" loses one.
    ///
    /// `disposition`, `resolution_sha`, `resolution_code_tree`,
    /// `resolution_worktree_dirty`, `first_fixed`, `reason` and the `Envelope` are state,
    /// not identity ([`Finding::is_disposition_transition_of`]).
    pub fn identity_key(&self) -> String {
        #[derive(Serialize)]
        struct Identity<'a> {
            change_id: &'a ChangeId,
            round: u32,
            seq: u32,
            severity: FindingSeverity,
            reviewer: &'a str,
            summary: &'a str,
            reviewed_sha: Option<&'a Sha>,
            code_tree: Option<&'a str>,
            worktree_dirty: Option<bool>,
            introduced_by: Option<&'a Sha>,
            introduced_unknown: bool,
            review_id: Option<&'a ReviewId>,
            file_ref: Option<&'a str>,
            file_quote: Option<&'a TextQuote>,
            pointer: Option<&'a RecordPointer>,
            scenario_ids: &'a [ScenarioId],
            #[serde(skip_serializing_if = "Option::is_none")]
            repro_cmd: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            observed: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            expected_outcome: Option<&'a str>,
        }
        serde_json::to_string(&Identity {
            change_id: &self.change_id,
            round: self.round,
            seq: self.seq,
            severity: self.severity,
            reviewer: &self.reviewer,
            summary: &self.summary,
            reviewed_sha: self.reviewed_sha.as_ref(),
            code_tree: self.code_tree.as_deref(),
            worktree_dirty: self.worktree_dirty,
            introduced_by: self.introduced_by.as_ref(),
            introduced_unknown: self.introduced_unknown,
            review_id: self.review_id.as_ref(),
            file_ref: self.file_ref.as_deref(),
            file_quote: self.file_quote.as_ref(),
            pointer: self.pointer.as_ref(),
            scenario_ids: &self.scenario_ids,
            repro_cmd: self.repro_cmd.as_deref(),
            observed: self.observed.as_deref(),
            expected_outcome: self.expected_outcome.as_deref(),
        })
        .expect("a finding identity always serializes")
    }

    /// [`Finding::identity_key`] as a digest (`sha256:<hex>`): what a settlement names its finding by (0.62).
    pub fn identity_digest(&self) -> String {
        use sha2::{Digest as _, Sha256};
        format!(
            "sha256:{:x}",
            Sha256::digest(self.identity_key().as_bytes())
        )
    }

    /// The `disposition` ⇔ `resolution_sha` biconditional, re-checked
    /// on the READ path. `Finding`'s constructors already make an
    /// incoherent pair unconstructible in Rust, but a record read back
    /// from a tier was hand-authorable, so
    /// `canon_store::partition::validate_body` calls this after the
    /// concrete `Deserialize` succeeds — an incoherent record lands as
    /// [`FailureClass::Malformed`] ("malformed evidence is no
    /// evidence") instead of quietly counting as a fix nobody can point
    /// at a commit for.
    pub fn check_coherence(&self) -> Result<(), EvidenceViolation> {
        if self.introduced_unknown && self.introduced_by.is_some() {
            return Err(EvidenceViolation::new(
                FailureClass::Malformed,
                "introduced_unknown",
                "`introduced_unknown` is set beside `introduced_by`: a finding names the commit that introduced the defect or says it is not known, never both",
            ));
        }
        match (self.disposition, &self.resolution_sha) {
            (FindingDisposition::Fixed, None) => {
                return Err(EvidenceViolation::new(
                    FailureClass::Malformed,
                    "resolution_sha",
                    "disposition is `fixed` but no `resolution_sha` names the commit that closed it",
                ));
            }
            (disposition, Some(_)) if disposition != FindingDisposition::Fixed => {
                return Err(EvidenceViolation::new(
                    FailureClass::Malformed,
                    "resolution_sha",
                    format!(
                        "`resolution_sha` is set but disposition is `{}` — only a `fixed` finding was closed by a commit",
                        disposition.as_str()
                    ),
                ));
            }
            _ => {}
        }
        if self.fixed_at.is_some() && self.disposition != FindingDisposition::Fixed {
            return Err(EvidenceViolation::new(
                FailureClass::Malformed,
                "fixed_at",
                format!(
                    "`fixed_at` is set but disposition is `{}` — only a `fixed` finding carries `fixed_at`",
                    self.disposition.as_str()
                ),
            ));
        }
        if self.first_fixed.is_some() && self.disposition == FindingDisposition::Open {
            return Err(EvidenceViolation::new(
                FailureClass::Malformed,
                "first_fixed",
                "`first_fixed` is set but disposition is `open` — only a closed finding was ever `fixed`",
            ));
        }
        Ok(())
    }

    /// The READ path's entry point: a raw ledger body to a validated
    /// `Finding`, with a STRUCTURED [`EvidenceViolation`] for either
    /// failure mode (`canon_store::partition::validate_body`'s
    /// `Finding` arm is one call to this).
    ///
    /// Distinct from `serde_json::from_value::<Finding>` only in what
    /// it reports, never in what it accepts — both run
    /// [`FindingWire::into_finding`], so they cannot disagree about
    /// validity. This one keeps the coherence failure's own subject
    /// (`resolution_sha`) and class instead of collapsing it into a
    /// serde error string, so the read path still names the field a
    /// hand-authored record got wrong.
    pub fn from_body(json: &serde_json::Value) -> Result<Self, EvidenceViolation> {
        serde_json::from_value::<FindingWire>(json.clone())
            .map_err(|e| {
                EvidenceViolation::new(FailureClass::Malformed, "<candidate>", e.to_string())
            })?
            .into_finding()
    }
}

impl CanonRecord for Finding {
    const KIND: RecordKind = RecordKind::Finding;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envelope::Actor;
    use crate::ids::RoleId;
    use crate::records::tests::{envelope, round_trip_test};

    fn sha(byte: char) -> Sha {
        Sha::parse(std::iter::repeat_n(byte, 40).collect::<String>()).unwrap()
    }

    fn change_id() -> ChangeId {
        ChangeId::parse("s42-close-the-open-loops").unwrap()
    }

    /// The COMMON case (s43): a round that reviewed an uncommitted
    /// working tree, so it carries no `reviewed_sha` at all.
    fn finding(round: u32, seq: u32) -> Finding {
        Finding::new(
            envelope(RecordKind::Finding),
            change_id(),
            round,
            seq,
            FindingSeverity::Blocker,
            "review-voice",
            "teardown races HMR",
        )
    }

    round_trip_test!(finding_reviewing_a_worktree_round_trips, finding(8, 10));

    round_trip_test!(
        finding_with_every_optional_round_trips,
        finding(11, 4)
            .reviewing_sha(sha('a'))
            .fixed_by(sha('b'))
            .with_fixed_at(Utc::now())
            .with_first_fixed(FirstFixed {
                at: Utc::now(),
                by: Actor::new("closer", RoleId::parse("reviewer").unwrap()),
                looked: true,
            })
            .with_introduced_by(sha('c'))
            .with_file_ref("crates/canon-model/src/records.rs:120-134")
            .with_scenario_ids([ScenarioId::parse("world.demo.01").unwrap()])
            .with_reason("covered by the retry in the caller")
            .in_stage(FindingStage::Code)
            .escalated(Escalation {
                reference: "guillotine#12".to_string(),
                actor: "review-voice".to_string(),
            })
            .with_repro_cmd("cargo test -p canon-model")
            .with_observed("exit 101: assertion failed")
            .with_expected_outcome("exit 0: all tests pass")
    );

    round_trip_test!(
        finding_unsourced_by_choice_and_raised_in_a_review_round_trips,
        finding(11, 5)
            .introduced_unknown()
            .raised_in_review(ReviewId::parse("01J9ZXQ4M2K7V8R3T5W6Y0N1PA").unwrap())
    );

    /// 0.30 `record-links`: "not known" is its own field, never the commit slot, and the two never
    /// share one finding; both new fields are part of a finding's identity, so a transition cannot move them.
    #[test]
    fn introduced_unknown_is_its_own_field_and_never_beside_a_commit() {
        let unknown = finding(1, 1).introduced_unknown();
        let json = serde_json::to_value(&unknown).unwrap();
        assert_eq!(json["introduced_unknown"], true);
        assert!(json.get("introduced_by").is_none());
        assert!(
            serde_json::to_value(finding(1, 1))
                .unwrap()
                .get("introduced_unknown")
                .is_none(),
            "an unset mark is absent, never false"
        );

        let both = finding(1, 1)
            .introduced_unknown()
            .with_introduced_by(sha('c'));
        let violation = both.check_coherence().unwrap_err();
        assert_eq!(
            (violation.class, violation.subject.as_str()),
            (FailureClass::Malformed, "introduced_unknown")
        );
        assert!(
            Finding::from_body(&serde_json::to_value(&both).unwrap()).is_err(),
            "the read path refuses the pair too"
        );

        let review_id = ReviewId::parse("01J9ZXQ4M2K7V8R3T5W6Y0N1PA").unwrap();
        let open = finding(1, 1)
            .introduced_unknown()
            .raised_in_review(review_id);
        assert!(open
            .clone()
            .fixed_by(sha('b'))
            .is_disposition_transition_of(&open));
        assert!(
            !open
                .clone()
                .fixed_by(sha('b'))
                .raised_in_review(ReviewId::new())
                .is_disposition_transition_of(&open),
            "a transition cannot change the review id"
        );
        assert!(
            !finding(1, 1)
                .raised_in_review(review_id)
                .fixed_by(sha('b'))
                .is_disposition_transition_of(&open),
            "a transition cannot drop the unknown mark"
        );
        assert!(
            !finding(1, 1)
                .introduced_unknown()
                .fixed_by(sha('b'))
                .is_disposition_transition_of(&open),
            "a transition cannot drop the review id"
        );
    }

    /// `reviewed_sha` is provenance, not identity: a round that read a
    /// worktree simply omits it, and it is never backfilled with a
    /// nearby commit. The v0.4.0 campaign's round 8 was exactly this
    /// shape, and a required `reviewed_sha` would have excluded it.
    #[test]
    fn a_worktree_round_omits_reviewed_sha_and_a_committed_one_names_it() {
        let worktree = serde_json::to_value(finding(8, 10)).unwrap();
        assert!(
            worktree.get("reviewed_sha").is_none(),
            "a worktree round must not invent a reviewed_sha"
        );
        assert_eq!(
            worktree.get("change_id").and_then(|v| v.as_str()),
            Some("s42-close-the-open-loops")
        );

        let committed = serde_json::to_value(finding(9, 1).reviewing_sha(sha('a'))).unwrap();
        assert_eq!(
            committed.get("reviewed_sha").and_then(|v| v.as_str()),
            Some(sha('a').as_str())
        );
    }

    /// The additive-field discipline every canon optional follows: an
    /// unset optional is ABSENT from the wire form, never a literal
    /// `null` (which would change the record's `content_digest` and
    /// break write-time idempotence).
    #[test]
    fn finding_omits_its_unset_optionals_entirely() {
        let json = serde_json::to_value(finding(1, 1)).unwrap();
        for field in [
            "reviewed_sha",
            "resolution_sha",
            "introduced_by",
            "file_ref",
            "reason",
        ] {
            assert!(
                json.get(field).is_none(),
                "an unset `{field}` must be absent from the wire form, not null"
            );
        }
    }

    /// The whole point of the predicate: `open` → `fixed` on an
    /// otherwise byte-identical finding is the ONE shape
    /// `canon_gate::promote` lets past `NaturalKeyRule::Unique`.
    #[test]
    fn a_disposition_only_change_is_a_transition() {
        let open = finding(3, 2)
            .reviewing_sha(sha('a'))
            .with_introduced_by(sha('c'))
            .with_file_ref("src/a.rs:1-2");
        let fixed = open.clone().fixed_by(sha('b'));
        assert!(
            fixed.is_disposition_transition_of(&open),
            "open -> fixed on an otherwise identical finding is the transition this exists for"
        );
        assert!(
            open.is_disposition_transition_of(&fixed),
            "and it is symmetric by construction: a fix that did not hold reopens, and a ledger that could only close would record half a life"
        );
    }

    /// The closing reason travels with the disposition move (0.25, #98),
    /// but a reason change with the disposition held is still no
    /// transition, and an old record without one reads unchanged.
    #[test]
    fn a_reason_rides_a_transition_and_never_makes_one() {
        let open = finding(3, 2);
        let rejected = open.clone().rejected().with_reason("works as designed");
        assert!(
            rejected.is_disposition_transition_of(&open),
            "a close that carries its reason is the transition"
        );
        assert!(
            !rejected
                .clone()
                .with_reason("a different story")
                .is_disposition_transition_of(&rejected),
            "a reason change outside a close is refused"
        );

        let old = serde_json::to_value(finding(3, 2).rejected()).unwrap();
        assert!(old.get("reason").is_none());
        let read: Finding = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(read.reason, None);
        assert_eq!(
            serde_json::to_value(&read).unwrap(),
            old,
            "an old record re-serializes byte-identically"
        );
    }

    /// A resubmission carrying no new fact is not a transition. Without
    /// this, an identical body could append forever at one key — each
    /// copy a new `content_digest` from its fresh envelope alone.
    #[test]
    fn an_unchanged_disposition_is_not_a_transition() {
        let earlier = finding(3, 2);
        assert!(
            !finding(3, 2).is_disposition_transition_of(&earlier),
            "same disposition carries no new fact, so it is an append with nothing in it"
        );
    }

    /// Every identity/content field is load-bearing: two DIFFERENT
    /// findings under one `{change_id}__{round}__{seq}` are two
    /// reviewers' work collapsed into one identity, and the exemption
    /// must never admit that. Each case below moves exactly ONE field
    /// AND the disposition, so a predicate that checked only the
    /// disposition would pass all of them.
    #[test]
    fn every_identity_field_defeats_the_transition() {
        let base = finding(3, 2)
            .reviewing_sha(sha('a'))
            .with_introduced_by(sha('c'))
            .with_file_ref("src/a.rs:1-2");
        let cases: Vec<(&str, Finding)> = vec![
            (
                "round",
                finding(4, 2)
                    .reviewing_sha(sha('a'))
                    .with_introduced_by(sha('c'))
                    .with_file_ref("src/a.rs:1-2")
                    .rejected(),
            ),
            (
                "seq",
                finding(3, 9)
                    .reviewing_sha(sha('a'))
                    .with_introduced_by(sha('c'))
                    .with_file_ref("src/a.rs:1-2")
                    .rejected(),
            ),
            (
                "severity",
                Finding::new(
                    envelope(RecordKind::Finding),
                    change_id(),
                    3,
                    2,
                    FindingSeverity::Note,
                    "review-voice",
                    "teardown races HMR",
                )
                .reviewing_sha(sha('a'))
                .with_introduced_by(sha('c'))
                .with_file_ref("src/a.rs:1-2")
                .rejected(),
            ),
            (
                "reviewer",
                Finding::new(
                    envelope(RecordKind::Finding),
                    change_id(),
                    3,
                    2,
                    FindingSeverity::Blocker,
                    "someone-else",
                    "teardown races HMR",
                )
                .reviewing_sha(sha('a'))
                .with_introduced_by(sha('c'))
                .with_file_ref("src/a.rs:1-2")
                .rejected(),
            ),
            (
                "summary",
                Finding::new(
                    envelope(RecordKind::Finding),
                    change_id(),
                    3,
                    2,
                    FindingSeverity::Blocker,
                    "review-voice",
                    "a defect nobody raised",
                )
                .reviewing_sha(sha('a'))
                .with_introduced_by(sha('c'))
                .with_file_ref("src/a.rs:1-2")
                .rejected(),
            ),
            (
                "reviewed_sha",
                finding(3, 2)
                    .reviewing_sha(sha('d'))
                    .with_introduced_by(sha('c'))
                    .with_file_ref("src/a.rs:1-2")
                    .rejected(),
            ),
            (
                "introduced_by",
                finding(3, 2)
                    .reviewing_sha(sha('a'))
                    .with_introduced_by(sha('d'))
                    .with_file_ref("src/a.rs:1-2")
                    .rejected(),
            ),
            (
                "file_ref",
                finding(3, 2)
                    .reviewing_sha(sha('a'))
                    .with_introduced_by(sha('c'))
                    .with_file_ref("src/b.rs:9-9")
                    .rejected(),
            ),
        ];
        for (field, moved) in cases {
            assert!(
                !moved.is_disposition_transition_of(&base),
                "`{field}` moved as well as the disposition, so this is a DIFFERENT finding claiming an occupied identity — never a transition"
            );
        }
    }

    /// The envelope is excluded, and must be: a transition is authored
    /// later, by whoever closed it. Requiring the original author's
    /// stamp would make closing a finding impossible.
    #[test]
    fn a_later_author_at_a_later_instant_still_transitions() {
        let open = finding(3, 2);
        let mut fixed = open.clone().fixed_by(sha('b'));
        fixed.envelope = Envelope::new(
            RecordKind::Finding.schema_version(),
            RecordKind::Finding,
            open.envelope.at + chrono::Duration::hours(9),
            Actor::new(
                "someone-who-fixed-it",
                RoleId::parse("implementer").unwrap(),
            ),
        );
        assert!(fixed.is_disposition_transition_of(&open), "a transition is authored later, by whoever closed it — the envelope carries exactly that and must not be compared");
    }

    #[test]
    fn finding_with_a_present_null_optional_fails_to_deserialize() {
        let mut json = serde_json::to_value(finding(1, 1)).unwrap();
        for field in [
            "reviewed_sha",
            "resolution_sha",
            "introduced_by",
            "file_ref",
        ] {
            json[field] = serde_json::Value::Null;
            assert!(
                serde_json::from_value::<Finding>(json.clone()).is_err(),
                "a present `{field}: null` must fail deserialize, never collapse to the absent default"
            );
            json.as_object_mut().unwrap().remove(field);
        }
    }

    /// `fixed_by` is the ONLY path to `Fixed`, and the two closed-
    /// without-a-commit dispositions clear any resolution rather than
    /// leaving one to contradict them — so the incoherent pair the read
    /// path guards against is unconstructible through this API.
    #[test]
    fn only_fixed_by_produces_a_fixed_finding_and_it_always_names_its_commit() {
        let raised = finding(1, 1);
        assert_eq!(raised.disposition(), FindingDisposition::Open);
        assert_eq!(raised.resolution_sha(), None);
        raised.check_coherence().unwrap();

        let fixed = finding(1, 1).fixed_by(sha('b'));
        assert_eq!(fixed.disposition(), FindingDisposition::Fixed);
        assert_eq!(fixed.resolution_sha(), Some(&sha('b')));
        fixed.check_coherence().unwrap();

        for closed in [
            finding(1, 1).fixed_by(sha('b')).rejected(),
            finding(1, 1).fixed_by(sha('b')).deferred(),
        ] {
            assert_eq!(
                closed.resolution_sha(),
                None,
                "a disposition that no commit closed must not keep a resolution_sha"
            );
            closed.check_coherence().unwrap();
        }
    }

    #[test]
    fn check_coherence_rejects_both_incoherent_directions() {
        let mut fixed_without_commit = finding(1, 1).fixed_by(sha('b'));
        fixed_without_commit.resolution_sha = None;
        let err = fixed_without_commit.check_coherence().unwrap_err();
        assert_eq!(err.class, FailureClass::Malformed);
        assert!(err.detail.contains("no `resolution_sha`"), "{}", err.detail);

        let mut open_with_commit = finding(1, 1);
        open_with_commit.resolution_sha = Some(sha('b'));
        let err = open_with_commit.check_coherence().unwrap_err();
        assert_eq!(err.class, FailureClass::Malformed);
    }

    /// The route the DERIVED `Deserialize` left open, and the reason
    /// the type doc's biconditional was a claim stronger than the code:
    /// `serde_json::from_value` happily built `Fixed` with no closing
    /// sha, so `fixed_by` was not in fact the only path to `Fixed`, and
    /// the resulting value re-serialized to a body the read path
    /// rejects. Both directions are now refused BY DESERIALIZE, before
    /// any value exists to be written.
    #[test]
    fn deserialize_refuses_an_incoherent_body_instead_of_materializing_one() {
        let mut fixed_without_commit = serde_json::to_value(finding(1, 1)).unwrap();
        fixed_without_commit["disposition"] = serde_json::json!("fixed");
        serde_json::from_value::<Finding>(fixed_without_commit.clone()).unwrap_err();

        let mut open_with_commit = serde_json::to_value(finding(1, 1)).unwrap();
        open_with_commit["resolution_sha"] = serde_json::to_value(sha('b')).unwrap();
        serde_json::from_value::<Finding>(open_with_commit.clone()).unwrap_err();

        // `from_body` accepts EXACTLY the same bodies `from_value` does
        // (one `into_finding`, two entry points) and keeps the
        // STRUCTURED violation the read path reports — the diagnostic a
        // flattened serde error string would have lost.
        for incoherent in [fixed_without_commit, open_with_commit] {
            let violation = Finding::from_body(&incoherent).unwrap_err();
            assert_eq!(violation.class, FailureClass::Malformed);
            assert_eq!(
                violation.subject, "resolution_sha",
                "the read path must still name the field, not merely fail"
            );
        }
    }

    /// The round-trip contract the sealed biconditional exists to make
    /// TRUE: every `Finding` a constructor can produce serializes to a
    /// body the read path accepts and returns unchanged. A record canon
    /// itself wrote is never a record canon rejects.
    #[test]
    fn every_constructible_finding_round_trips_through_the_read_path() {
        for constructed in [
            finding(1, 1),
            finding(1, 2).fixed_by(sha('b')),
            finding(1, 3).rejected(),
            finding(1, 4).deferred(),
            finding(1, 5).fixed_by(sha('b')).rejected(),
            finding(1, 6).fixed_by(sha('b')).deferred(),
            finding(1, 7)
                .reviewing_sha(sha('a'))
                .fixed_by(sha('b'))
                .with_introduced_by(sha('c'))
                .with_file_ref("a.rs:1-2"),
        ] {
            let body = serde_json::to_value(&constructed).expect("a Finding always serializes");
            let read_back = Finding::from_body(&body).unwrap_or_else(|v| {
                panic!(
                    "canon wrote a body canon cannot read: {} — {}",
                    v.subject, v.detail
                )
            });
            assert_eq!(
                read_back, constructed,
                "the read path must return the record that was written"
            );
        }
    }

    /// Fix-of-fix is DERIVED by joining findings to each other, never
    /// stored. This test IS the derivation, and it deliberately orders
    /// by `(round, seq)` rather than by `reviewed_sha`: the round that
    /// raised the fix-of-fix reviewed an uncommitted worktree and has
    /// no sha to order by, which is precisely the case a sha-ordered
    /// derivation would drop.
    #[test]
    fn fix_of_fix_is_derived_by_round_order_and_the_count_bounds_nothing() {
        let closed_round_one = finding(1, 1).reviewing_sha(sha('a')).fixed_by(sha('b'));
        let caused_by_that_fix = finding(2, 1).with_introduced_by(sha('b'));
        let unsourced = finding(2, 2);

        let mut corpus = vec![&caused_by_that_fix, &unsourced, &closed_round_one];
        corpus.sort_by_key(|f| (f.round, f.seq));
        assert!(
            corpus.iter().all(|f| f.change_id == change_id()),
            "the join is scoped to one change"
        );

        let mut resolved_so_far: std::collections::HashSet<&Sha> = std::collections::HashSet::new();
        let mut fix_of_fix: Vec<(u32, u32)> = Vec::new();
        for f in &corpus {
            if f.introduced_by
                .as_ref()
                .is_some_and(|sha| resolved_so_far.contains(sha))
            {
                fix_of_fix.push((f.round, f.seq));
            }
            if let Some(resolution) = f.resolution_sha.as_ref() {
                resolved_so_far.insert(resolution);
            }
        }

        assert_eq!(
            fix_of_fix,
            vec![(2, 1)],
            "only the finding whose introduced_by names an EARLIER round's resolution_sha joins"
        );
        assert_eq!(
            caused_by_that_fix.reviewed_sha, None,
            "the fix-of-fix round reviewed a worktree — sha ordering would have lost it"
        );
        assert_eq!(
            unsourced.introduced_by, None,
            "an unsourced finding stays None — never inferred from being in a later round"
        );

        // No stored flag anywhere on the wire form: the relationship
        // exists only in the join above.
        let json = serde_json::to_value(&caused_by_that_fix).unwrap();
        let keys: Vec<&String> = json.as_object().unwrap().keys().collect();
        assert!(
            !keys.iter().any(|k| k.contains("fix_of_fix")),
            "fix-of-fix must never become a stored field: {keys:?}"
        );
    }
}
