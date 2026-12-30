//! The shared record envelope (S1 design D2, task 1.1).
//!
//! Every one of canon-model's twelve record kinds composes [`Envelope`]
//! via `#[serde(flatten)]` — no record type defines its own ad hoc
//! actor/`by` field; the only path to attribution is `Envelope.actor`.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::{RoleId, SessionId};
use crate::provenance::UNAPPROVED_POLICY_AUTHORITY;

/// The twelve closed record kinds `canon-model` recognizes (design D1;
/// `Subject` is the reviewed 13th kind, added by s36, and `Finding` the
/// reviewed 14th, added by s43 — the "a new kind is a reviewed, breaking
/// `canon-model` change" process design D1 mandates, exercised twice for
/// real). A thirteenth kind is again a reviewed, breaking
/// change — never a `kind: String` escape hatch (design D1's explicitly
/// rejected alternative: an untyped `payload: serde_json::Value` would
/// silently recreate the "no documented join key" problem inside canon
/// itself).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    Change,
    Task,
    Scenario,
    Run,
    // One event of a work (0.64), in the place of the kind `handoff`: `crate::work_event`. Plain line comment, NOT a doc
    // comment — see the `Subject` note below.
    WorkEvent,
    Review,
    Divergence,
    Trajectory,
    StrategyItem,
    Evidence,
    // The product/management unit (s36): the durable subject a team
    // plans, designs, builds, and measures across many changes — the
    // reviewed 13th kind (design D1's process). Plain line comment, NOT
    // a doc comment: a per-variant doc comment makes schemars split the
    // exported `RecordKind` schema into a `oneOf` (one arm per
    // documented variant) instead of the flat `enum` canon-policy's
    // schema walker resolves into a CEL enum domain.
    Subject,
    // One code-review finding (s43): the durable home for what used to
    // live only in an agent transcript, so a release narrative's
    // "N issues, M of them fix-of-fix" is DERIVED from records rather
    // than hand-counted into a git tag. The reviewed 14th kind. Plain
    // line comment, NOT a doc comment — see the `Subject` note above.
    Finding,
    // One human decision about a change (0.42): defer, drop or reopen it. The
    // reviewed 15th kind. Plain line comment, NOT a doc comment — see the
    // `Subject` note above.
    ChangeState,
    // One step of a change's progress through a workflow (0.58): done, skipped,
    // judged or verified. The reviewed 16th kind. Plain line comment, NOT a doc
    // comment — see the `Subject` note above.
    WorkflowEvent,
    // One PREMIS 3.0 preservation event (0.58b F6): policy assignment, digital signature
    // validation, migration, or fixity check. Plain line comment, NOT a doc comment — see `Subject`.
    PreservationEvent,
    // One human decision retiring or superseding a scenario (0.58): committed lifecycle state
    // keeping append-only history out of dangling references. Plain line comment, NOT a doc comment.
    ScenarioState,
    // One decision settling a finding's references to a source that is gone (0.62): the finding stays as
    // recorded. Plain line comment, NOT a doc comment — see `Subject`.
    FindingSettlement,
    // One line about an item of a design (0.68): where it went, that it is put off, that its meaning changed:
    // `crate::item_event`. Plain line comment, NOT a doc comment — see `Subject`.
    ItemEvent,
    // One line about a directive from outside (0.68): settled into items, answered, nothing to do, open again:
    // `crate::directive_event`. Plain line comment, NOT a doc comment — see `Subject`.
    DirectiveEvent,
    // One complete CI test run recorded against a commit (0.74): `crate::records::CiRunRecord`.
    // Plain line comment, NOT a doc comment — see `Subject`.
    CiRun,
    // One event about a roadmap milestone (0.76): target set, target slipped, target pulled in, or health declared:
    // `crate::milestone_event`. Plain line comment, NOT a doc comment — see `Subject`.
    MilestoneEvent,
}

impl RecordKind {
    /// All twelve kinds, in the same order the proposal/design docs
    /// list them — the one iteration point schema export (task 3.2) and
    /// the fixture round-trip test (task 6.2) both walk, so "twelve
    /// kinds" is asserted structurally (`RecordKind::ALL.len() == 12`)
    /// rather than by a comment that can drift from the enum.
    pub const ALL: [RecordKind; 21] = [
        RecordKind::Change,
        RecordKind::Task,
        RecordKind::Scenario,
        RecordKind::Run,
        RecordKind::WorkEvent,
        RecordKind::Review,
        RecordKind::Divergence,
        RecordKind::Trajectory,
        RecordKind::StrategyItem,
        RecordKind::Evidence,
        RecordKind::Subject,
        RecordKind::Finding,
        RecordKind::ChangeState,
        RecordKind::WorkflowEvent,
        RecordKind::PreservationEvent,
        RecordKind::ScenarioState,
        RecordKind::FindingSettlement,
        RecordKind::ItemEvent,
        RecordKind::DirectiveEvent,
        RecordKind::CiRun,
        RecordKind::MilestoneEvent,
    ];

    /// The wire string this kind serializes to (the `kind` field's
    /// value) — stable, snake_case, matches
    /// `#[serde(rename_all = "snake_case")]` exactly (asserted by a
    /// test, so the two can never silently disagree).
    pub fn as_str(self) -> &'static str {
        match self {
            RecordKind::Change => "change",
            RecordKind::Task => "task",
            RecordKind::Scenario => "scenario",
            RecordKind::Run => "run",
            RecordKind::WorkEvent => "work_event",
            RecordKind::Review => "review",
            RecordKind::Divergence => "divergence",
            RecordKind::Trajectory => "trajectory",
            RecordKind::StrategyItem => "strategy_item",
            RecordKind::Evidence => "evidence",
            RecordKind::Subject => "subject",
            RecordKind::Finding => "finding",
            RecordKind::ChangeState => "change_state",
            RecordKind::WorkflowEvent => "workflow_event",
            RecordKind::PreservationEvent => "preservation_event",
            RecordKind::ScenarioState => "scenario_state",
            RecordKind::FindingSettlement => "finding_settlement",
            RecordKind::ItemEvent => "item_event",
            RecordKind::DirectiveEvent => "directive_event",
            RecordKind::CiRun => "ci_run",
            RecordKind::MilestoneEvent => "milestone_event",
        }
    }

    /// This kind's CURRENT [`Envelope::schema`] format generation — the
    /// ONE value every writer of this kind stamps, and the
    /// `s38-evidence-bearing-memory` supersession discriminator
    /// `canon_store::fold::fold_latest_by_key` compares on an equal
    /// `at`. Before this registry the version lived as a hand-written
    /// `SCHEMA_VERSION` const inside each writer (`canon-ingest`'s
    /// normalizer, EACH plan adapter, `canon-cli`'s dispatch and gate
    /// paths), which could not even EXPRESS a per-kind bump — one
    /// adapter's single const stamped both its `Change` and its `Task`
    /// — and which `canon-cli::dispatch`'s own doc already flagged as a
    /// must-agree-by-hand drift hazard. `canon-model` owns the record
    /// formats, so it owns their generations; `canon context`'s
    /// per-kind `schema_version` reads this same function, so the
    /// authoring surface can never advertise a generation nothing
    /// writes.
    ///
    /// # When to bump
    /// Bump a kind IFF two generations of ONE of its records can carry
    /// an IDENTICAL `Envelope.at`, because that is exactly when the
    /// fold needs a generation signal to order them. The rule is NOT
    /// "bump on every field addition":
    /// - **`Task` is `2`** — it gained `depends_on`
    ///   (`s37-execution-graph-topology`) and its `at` is
    ///   `file_modified_at(<source plan doc>)` (s20 D7, byte-stable so
    ///   an unchanged plan re-imports idempotently). A canon PARSER
    ///   change does not move that mtime, so the pre-change and
    ///   post-change record for one `task_id` tie on `at` exactly, and
    ///   without this bump the fold resolved that tie by lexicographic
    ///   digest — arbitrarily, per row.
    /// - **`Change` is `2`** (0.18 D4) — its single `subject_id` became
    ///   the list `subject_ids`, and a plan-imported change's `at` is the
    ///   same byte-stable source mtime, so a pre-0.18 and a 0.18 record
    ///   of one `change_id` can tie on `at` the same way.
    /// - **`Run` stayed `1`** even though it ALSO gained
    ///   fields on the same branch (`Run.parent_run_id`,
    ///   `Run.injected_guidance`). Its `at`
    ///   is stamped at DERIVATION time (`Utc::now()` at the dispatch
    ///   boundary, or the ingested transcript's own instant), so a
    ///   re-derivation always advances `at` and the two generations can
    ///   never tie. No tie, no discriminator needed, no bump owed.
    /// - **`Review` and `Finding` are `2`** (0.30 `record-links`) — a review
    ///   gained its `review_id`, and a finding gained `review_id` and
    ///   `introduced_unknown`. Bumped by decision, not by a tie: it marks the
    ///   generation that can carry them.
    ///
    /// A field addition that is additive on the wire (`#[serde(default,
    /// skip_serializing_if)]`) still leaves the pre-change corpus
    /// byte-identical and digest-stable — that is what makes this a
    /// generation MARKER for the fold, not a migration trigger.
    pub const fn schema_version(self) -> u32 {
        match self {
            RecordKind::Task
            | RecordKind::Change
            | RecordKind::Review
            | RecordKind::Finding
            | RecordKind::ChangeState
            | RecordKind::Evidence
            | RecordKind::StrategyItem => 3,
            RecordKind::Scenario
            | RecordKind::Run
            | RecordKind::Divergence
            | RecordKind::Trajectory
            | RecordKind::Subject
            | RecordKind::WorkflowEvent => 2,
            RecordKind::PreservationEvent
            | RecordKind::ScenarioState
            | RecordKind::FindingSettlement
            | RecordKind::WorkEvent
            | RecordKind::ItemEvent
            | RecordKind::DirectiveEvent
            | RecordKind::CiRun
            | RecordKind::MilestoneEvent => 1,
        }
    }

    /// Every format generation canon has ever written for this kind (0.58a F1 / 0.58b F2).
    /// Any generation outside this slice is `UNKNOWN_GENERATION`.
    pub const fn valid_generations(self) -> &'static [u32] {
        match self {
            RecordKind::Task
            | RecordKind::Change
            | RecordKind::Review
            | RecordKind::Finding
            | RecordKind::ChangeState
            | RecordKind::Evidence
            | RecordKind::StrategyItem => &[1, 2, 3],
            RecordKind::Scenario
            | RecordKind::Run
            | RecordKind::Divergence
            | RecordKind::Trajectory
            | RecordKind::Subject
            | RecordKind::WorkflowEvent => &[1, 2],
            RecordKind::PreservationEvent
            | RecordKind::ScenarioState
            | RecordKind::FindingSettlement
            | RecordKind::WorkEvent
            | RecordKind::ItemEvent
            | RecordKind::DirectiveEvent
            | RecordKind::CiRun
            | RecordKind::MilestoneEvent => &[1],
        }
    }

    /// Whether records of this kind carry an `activity` on the newest generation (0.58a F1).
    pub const fn is_work_record(self) -> bool {
        matches!(
            self,
            RecordKind::Review
                | RecordKind::Evidence
                | RecordKind::Finding
                | RecordKind::ChangeState
        )
    }

    /// The name template this kind's files follow in every store (0.30,
    /// `crate::layout`): `kind=<kind>/<components>_<digest8>.json`. Pure
    /// text for `canon context`; the components are
    /// [`crate::layout::components`].
    pub fn partition_template(self) -> String {
        crate::layout::template(self)
    }
}

/// PROV-DM `prov:Activity` type on work-record kinds at the 0.58a generation (F1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RecordActivity {
    PlanReview,
    ChangeReview,
    ScenarioReview,
    Verification,
    Validation,
    Audit,
    FindingRaised,
    FindingClosed,
    Deferral,
    Drop,
    Reopening,
    Approval,
}

impl RecordActivity {
    pub const ALL: [RecordActivity; 12] = [
        RecordActivity::PlanReview,
        RecordActivity::ChangeReview,
        RecordActivity::ScenarioReview,
        RecordActivity::Verification,
        RecordActivity::Validation,
        RecordActivity::Audit,
        RecordActivity::FindingRaised,
        RecordActivity::FindingClosed,
        RecordActivity::Deferral,
        RecordActivity::Drop,
        RecordActivity::Reopening,
        RecordActivity::Approval,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            RecordActivity::PlanReview => "plan-review",
            RecordActivity::ChangeReview => "change-review",
            RecordActivity::ScenarioReview => "scenario-review",
            RecordActivity::Verification => "verification",
            RecordActivity::Validation => "validation",
            RecordActivity::Audit => "audit",
            RecordActivity::FindingRaised => "finding-raised",
            RecordActivity::FindingClosed => "finding-closed",
            RecordActivity::Deferral => "deferral",
            RecordActivity::Drop => "drop",
            RecordActivity::Reopening => "reopening",
            RecordActivity::Approval => "approval",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }

    /// Whether `self` is permitted on `kind` per the 0.58a F1 activity table.
    pub const fn valid_for(self, kind: RecordKind) -> bool {
        matches!(
            (kind, self),
            (
                RecordKind::Review,
                RecordActivity::PlanReview
                    | RecordActivity::ChangeReview
                    | RecordActivity::ScenarioReview,
            ) | (
                RecordKind::Evidence,
                RecordActivity::Verification | RecordActivity::Validation | RecordActivity::Audit,
            ) | (
                RecordKind::Finding,
                RecordActivity::FindingRaised | RecordActivity::FindingClosed,
            ) | (
                RecordKind::ChangeState,
                RecordActivity::Deferral
                    | RecordActivity::Drop
                    | RecordActivity::Reopening
                    | RecordActivity::Approval,
            )
        )
    }
}

/// How canon knew the session id of a record (0.69, #379/#454). It says where the id was read, not that it is
/// authentic: a caller who sets a harness's variable itself reads as `harness`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionOrigin {
    // Plain line comments, so the schema stays one flat `enum` (see `RecordKind::Subject`).
    // Read from a harness's session variable, or given by the caller and equal to it.
    Harness,
    // Given by the caller alone (`--session`, `CANON_SESSION`).
    Declared,
}

impl SessionOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Harness => "harness",
            Self::Declared => "declared",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Harness, Self::Declared]
            .into_iter()
            .find(|origin| origin.as_str() == s)
    }
}

/// Who/what produced a record — structured, never a bare `by: String`
/// (design D2, the donor audit's biggest cross-family gap).
///
/// `role` is `Option` (S11 design D5, "actor backfill is best-effort
/// from adjacent fields; absent stays absent"): a migrated legacy
/// record whose only source field is a bare `by: "legacy-ci-machine"`
/// string carries no role information at all — `canon migrate` maps
/// that string to `agent_id` and leaves `role: null` rather than
/// guessing, so the field must be able to express "unknown", not just
/// "known". Every record canon itself originates still supplies a role
/// via [`Actor::new`]; only backfilled/migrated records use
/// [`Actor::new_unattributed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Actor {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RoleId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How `session_id` was known; absent is unknown: the record has no session, was written before 0.69, or by
    /// a command that does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_origin: Option<SessionOrigin>,
}

impl Actor {
    pub fn new(agent_id: impl Into<String>, role: RoleId) -> Self {
        Self {
            agent_id: agent_id.into(),
            role: Some(role),
            session_id: None,
            model: None,
            session_origin: None,
        }
    }

    /// A best-effort-backfilled actor whose source data carried no role
    /// (S11 design D5) — e.g. a ledger `run` record's bare
    /// `by: "legacy-ci-machine"` string, which names only an
    /// `agent_id`. Never used for a record canon itself originates.
    pub fn new_unattributed(agent_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            role: None,
            session_id: None,
            model: None,
            session_origin: None,
        }
    }

    pub fn with_session(mut self, session_id: SessionId) -> Self {
        self.session_id = Some(session_id);
        self
    }

    /// Says how [`Self::session_id`] was known.
    pub fn with_session_origin(mut self, origin: Option<SessionOrigin>) -> Self {
        self.session_origin = origin;
        self
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }
}

/// The note a record carries when advisory mode let its write through (0.62): what a missing process step would have
/// refused. Additive on the wire, so an older canon reads the record as a normal one and keeps the note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AdvisoryMark {
    /// The last day of the mode the record was written under (`YYYY-MM-DD`, UTC).
    pub until: String,
    /// The digest of the approved policy that declared the mode (`sha256:<hex>`).
    pub policy: String,
    /// Each refusal the mode let the write past.
    pub passed: Vec<PassedRefusal>,
}

/// One refusal advisory mode turned into a warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PassedRefusal {
    /// The code of the refusal, which is also the warning's.
    pub code: String,
    /// The reason the refusal named, for a code that has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What the refusal was about: a scenario, a step, a round, a finding.
    pub subject: String,
}

/// The envelope every canon-model record carries (design D2):
/// `{schema, kind, at, actor}`. Composed via `#[serde(flatten)]` into
/// every record struct, never duplicated per type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Envelope {
    /// Per-kind FORMAT GENERATION — the value
    /// [`RecordKind::schema_version`] defines and every writer stamps
    /// via [`Envelope::current`] (design D2; `canon format`/`canon
    /// migrate`, S11, key off it; `canon_store::fold::fold_latest_by_key`
    /// orders an equal-`at` supersession tie by it,
    /// `s38-evidence-bearing-memory`). See
    /// [`RecordKind::schema_version`] for the bump rule — it is "bump
    /// when two generations of one record can tie on `at`", not "bump on
    /// every field addition".
    pub schema: u32,
    pub kind: RecordKind,
    pub at: DateTime<Utc>,
    pub actor: Actor,
    /// Self-describing RFC 8785 (JCS) SHA-256 content digest (`sha256:<64-lower-hex>`),
    /// computed over the record without this field (0.58a F1). Required on the newest
    /// generation; absent on older generations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Authority under which the record was written (0.58a F1): `decision:<source>`,
    /// `delegation:sha256:<hex>#<role>`, `policy:sha256:<hex>`, or `unapproved-policy`.
    /// Required on the newest generation; absent on older generations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority: Option<String>,
    /// PROV activity type on work-record kinds (`review`, `evidence`, `finding`, `change_state`)
    /// at the newest generation (0.58a F1). Absent on non-work kinds and older generations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<RecordActivity>,
    /// What advisory mode let this write past (0.62). Absent unless something was let through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advisory: Option<AdvisoryMark>,
}

impl Envelope {
    /// Construct an envelope at an EXPLICIT generation — for a test or
    /// compat fixture that deliberately models an OLDER generation of a
    /// kind. Production writers use [`Envelope::current`] instead, so no
    /// writer can stamp a generation [`RecordKind::schema_version`] does
    /// not define.
    pub fn new(schema: u32, kind: RecordKind, at: DateTime<Utc>, actor: Actor) -> Self {
        Self {
            schema,
            kind,
            at,
            actor,
            digest: None,
            authority: None,
            activity: None,
            advisory: None,
        }
    }

    /// Construct an envelope at `kind`'s CURRENT generation
    /// ([`RecordKind::schema_version`]) — the one constructor every
    /// production writer uses. Defaults `authority` to `unapproved-policy`
    /// until the caller attaches a resolved policy/delegation/decision
    /// authority; `digest` is stamped at store write time by `seal_record`.
    pub fn current(kind: RecordKind, at: DateTime<Utc>, actor: Actor) -> Self {
        Self {
            schema: kind.schema_version(),
            kind,
            at,
            actor,
            digest: None,
            authority: Some(UNAPPROVED_POLICY_AUTHORITY.to_string()),
            activity: None,
            advisory: None,
        }
    }

    pub fn with_digest(mut self, digest: impl Into<String>) -> Self {
        self.digest = Some(digest.into());
        self
    }

    pub fn with_authority(mut self, authority: impl Into<String>) -> Self {
        self.authority = Some(authority.into());
        self
    }

    pub fn with_activity(mut self, activity: RecordActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    /// The envelope with the note of what advisory mode let through; unchanged for `None`.
    pub fn with_advisory(mut self, advisory: Option<AdvisoryMark>) -> Self {
        self.advisory = advisory;
        self
    }
}

/// Implemented by every one of the twelve closed record kinds — the one
/// dispatch point schema export, the fixture loader, and the round-trip
/// tests use instead of re-deriving a kind ↔ type mapping per caller.
pub trait CanonRecord: Serialize + for<'de> Deserialize<'de> + JsonSchema {
    /// This type's fixed [`RecordKind`]. Every constructor sets
    /// `envelope().kind` to this value; the round-trip tests assert the
    /// two never disagree.
    const KIND: RecordKind;

    fn envelope(&self) -> &Envelope;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_nineteen_kinds_present_exactly_once() {
        assert_eq!(RecordKind::ALL.len(), 21);
        let mut seen = std::collections::HashSet::new();
        for kind in RecordKind::ALL {
            assert!(
                seen.insert(kind),
                "{kind:?} listed twice in RecordKind::ALL"
            );
        }
    }

    /// The `s38-evidence-bearing-memory` bump, asserted structurally so
    /// a future field addition cannot quietly bump a kind whose `at` is
    /// derivation-time (and therefore cannot tie) — see
    /// [`RecordKind::schema_version`]'s bump rule.
    #[test]
    fn only_the_bumped_kinds_carry_a_bumped_schema_generation() {
        assert_eq!(
            RecordKind::Task.schema_version(),
            3,
            "Task gained `depends_on` (gen 2) and 0.58a envelope fields (gen 3)"
        );
        assert_eq!(
            RecordKind::Change.schema_version(),
            3,
            "Change's `subject_id` became `subject_ids` (gen 2) and 0.58a envelope fields (gen 3)"
        );
        assert_eq!(
            RecordKind::Review.schema_version(),
            3,
            "Review gained `review_id` (gen 2) and 0.58a envelope fields (gen 3)"
        );
        assert_eq!(
            RecordKind::Finding.schema_version(),
            3,
            "Finding gained `review_id` and `introduced_unknown` (gen 2) and 0.58a envelope fields (gen 3)"
        );
        assert_eq!(
            RecordKind::Run.schema_version(),
            2,
            "Run gained 0.58a envelope fields (gen 2)"
        );
        for kind in RecordKind::ALL {
            if matches!(
                kind,
                RecordKind::Task
                    | RecordKind::Change
                    | RecordKind::Review
                    | RecordKind::Finding
                    | RecordKind::ChangeState
                    | RecordKind::Evidence
                    | RecordKind::StrategyItem
            ) {
                assert_eq!(
                    kind.schema_version(),
                    3,
                    "{kind:?} is at generation 3 in 0.58b"
                );
                continue;
            }
            if matches!(
                kind,
                RecordKind::PreservationEvent
                    | RecordKind::ScenarioState
                    | RecordKind::FindingSettlement
                    | RecordKind::WorkEvent
                    | RecordKind::ItemEvent
                    | RecordKind::DirectiveEvent
                    | RecordKind::CiRun
                    | RecordKind::MilestoneEvent
            ) {
                assert_eq!(kind.schema_version(), 1, "{kind:?} enters at generation 1");
                continue;
            }
            assert_eq!(
                kind.schema_version(),
                2,
                "{kind:?} is at generation 2 in 0.58b"
            );
        }
    }

    #[test]
    fn envelope_current_stamps_the_kinds_own_generation() {
        for kind in RecordKind::ALL {
            let envelope =
                Envelope::current(kind, DateTime::UNIX_EPOCH, Actor::new_unattributed("test"));
            assert_eq!(envelope.schema, kind.schema_version());
            assert_eq!(envelope.kind, kind);
        }
    }

    #[test]
    fn as_str_matches_serde_rename_all_snake_case() {
        for kind in RecordKind::ALL {
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(
                json,
                format!("\"{}\"", kind.as_str()),
                "{kind:?} as_str() disagrees with its own serde encoding"
            );
        }
    }

    #[test]
    fn actor_never_has_a_bare_by_field() {
        let actor = Actor::new("codex-cli", RoleId::parse("implementer").unwrap());
        let json = serde_json::to_value(&actor).unwrap();
        assert!(json.get("by").is_none());
        assert!(json.get("agent_id").is_some());
        assert!(json.get("role").is_some());
    }

    /// S11 design D5: a migration-backfilled actor whose source data
    /// named only an agent (never a role) omits `role` from the wire
    /// form entirely — `skip_serializing_if` on `None`, not a literal
    /// `"role": null`, so an old reader that only checks
    /// `actor.get("role").is_some()` sees an honestly-absent field.
    #[test]
    fn unattributed_actor_omits_role() {
        let actor = Actor::new_unattributed("legacy-ci-machine");
        let json = serde_json::to_value(&actor).unwrap();
        assert_eq!(
            json.get("agent_id").and_then(|v| v.as_str()),
            Some("legacy-ci-machine")
        );
        assert!(json.get("role").is_none());
        let round_tripped: Actor = serde_json::from_value(json).unwrap();
        assert_eq!(round_tripped, actor);
    }
}
