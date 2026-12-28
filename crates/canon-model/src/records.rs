//! The record kinds (task 1.2), but for `WorkEvent`, which has a module of
//! its own: [`crate::work_event`].
//!
//! Every type here composes [`Envelope`] via `#[serde(flatten)]` and
//! implements [`CanonRecord`]; every join-spine-key-shaped field uses
//! the matching newtype from [`crate::ids`], never a bare `String`.
//!
//! Field scope note: S1 owns the closed *kind set* and the join-spine
//! keys (design D1/D3) — the exact business-field shape of e.g. a
//! `Divergence` beyond its join keys and fold-ordering fields is
//! intentionally minimal here. Faithfully replicating the donor parity
//! harness's full axis-2 port-conformance system (manifest/review/
//! remediation JSONL) is real migration-mapping work that belongs to
//! S11 ("the donor parity harness is the FIRST migration target"), not
//! S1; these types carry the join keys and
//! fold-ordering fields S11 will need, without claiming to already be
//! that migration.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::approval::{DsseEnvelope, RetiredApproval};
use crate::envelope::{Actor, CanonRecord, Envelope, PassedRefusal, RecordActivity, RecordKind};
use crate::evidence::{EvidenceViolation, FailureClass};
use crate::files::brief::{BriefRead, Touch};
use crate::ids::{
    is_kebab_slug, ChangeId, PrNumber, ProjectId, RegimeKey, ReviewId, RoleId, RunId, ScenarioId,
    SessionId, Sha, SpecDigest, SubjectId, TaskId, TotalOrder, WorkflowEventId,
};
use crate::provenance::{
    is_ticket_reference, ApprovalMeaning, EvidenceJudgmentKind, QuotedFrom, RecordPointer,
    TextQuote,
};
use crate::trust::{FlaggedOverlay, TrustLifecycle};

/// A `Change`'s lifecycle state (proposal → tasks → archive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeStatus {
    Proposed,
    InProgress,
    Completed,
    Archived,
}

/// A change: the top of the join spine's `change_id` row (change ↔
/// tasks ↔ specs). `subject_ids` links an imported plan change to every
/// durable [`Subject`] it was adopted under (0.18 D4: a change may belong
/// to several subjects; per-task subjects are out of scope). It is a
/// plain `pub` field left empty by [`Change::new`] and appended to by
/// `canon-cli`'s `subjects adopt` at adoption time (a plain field set
/// outside this crate), never derived
/// here. Skipped when empty, so an unadopted change carries no key.
///
/// # Old records
/// The ledger is append-only. A change written before 0.18 carries a
/// single `subject_id` string; it reads as a one-element `subject_ids`
/// ([`one_or_many_subjects`]) and is never rewritten. Renaming the field
/// is a format generation change on a kind whose `at` can be byte-stable
/// (plan import), so [`RecordKind::Change`] is at schema `2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub title: String,
    pub summary: String,
    pub status: ChangeStatus,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        alias = "subject_id",
        deserialize_with = "one_or_many_subjects"
    )]
    pub subject_ids: Vec<SubjectId>,
}

impl Change {
    pub fn new(
        envelope: Envelope,
        change_id: ChangeId,
        title: impl Into<String>,
        summary: impl Into<String>,
        status: ChangeStatus,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Change);
        Self {
            envelope,
            change_id,
            title: title.into(),
            summary: summary.into(),
            status,
            subject_ids: Vec::new(),
        }
    }
}

/// [`Change::subject_ids`] from either wire form: the 0.18 list, or the
/// single `subject_id` string (or `null`) a pre-0.18 record carries
/// under the old key (the field's serde alias), read as a one-element
/// (or empty) list.
fn one_or_many_subjects<'de, D>(deserializer: D) -> Result<Vec<SubjectId>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(SubjectId),
        Many(Vec<SubjectId>),
    }
    Ok(match Option::<OneOrMany>::deserialize(deserializer)? {
        None => Vec::new(),
        Some(OneOrMany::One(id)) => vec![id],
        Some(OneOrMany::Many(ids)) => ids,
    })
}

impl CanonRecord for Change {
    const KIND: RecordKind = RecordKind::Change;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// A `Subject`'s lifecycle (s36 design D1): the states a product unit
/// moves through, `proposed → specced → building → verifying → shipped
/// → retired`. Transitions are policy-gated (CEL) at the CLI/gate layer
/// (s35 seam); this enum owns only the closed set and its stable
/// snake_case wire spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SubjectStatus {
    Proposed,
    Specced,
    Building,
    Verifying,
    Shipped,
    Retired,
}

/// Validate a [`Subject`]'s `domain` at parse: SHAPE only — a kebab-case
/// slug (s36 design D2). The CLOSED base domain vocabulary (`planning`,
/// `design`, `dev`, `data`, `test`) lives in the `canon/vocab` plugin
/// (S10) and is extended per-repo there; canon-model deliberately does
/// NOT encode which domains a repo activates — it validates the slug
/// shape and nothing more. A PRESENT-but-malformed domain fails this record's
/// whole `Deserialize` (→ malformed, never silently kept); an absent
/// `domain` is a missing required field, also a hard error.
fn deserialize_domain_slug<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    if !is_kebab_slug(&s) {
        return Err(serde::de::Error::custom(format!(
            "subject domain {s:?} is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"
        )));
    }
    Ok(s)
}

/// Validate an optional scenario axis slug (`Scenario.lane`,
/// `Scenario.case`) at parse: SHAPE only — a kebab-case slug.
/// Vocabulary membership stays in the CLI layer, where the repository's
/// activated enum snapshot is available.
fn deserialize_axis_slug<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    let Some(s) = value else {
        return Ok(None);
    };
    if !is_kebab_slug(&s) {
        return Err(serde::de::Error::custom(format!(
            "scenario axis value {s:?} is not a kebab-case slug (`[a-z0-9]+(-[a-z0-9]+)*`)"
        )));
    }
    Ok(Some(s))
}

/// A subject (join-spine `subject_id` row: subject ↔ change ↔ scenario)
/// — the durable product/management unit a team plans, designs, builds,
/// and measures across many changes (s36, the reviewed 13th kind). A
/// by-id kind like [`Change`]: flat Hive partition, no mandatory
/// `scenario_id`. `domain` is a validated-shape-only kebab slug (see
/// [`deserialize_domain_slug`] — the closed vocabulary lives in
/// `canon/vocab`, not here); `owner_role` names the accountable role;
/// `change_ids` accumulates as plan changes are adopted
/// (additive-empty by default, so a freshly-authored subject with no
/// links yet is still a valid, minimal record). One change may be listed
/// by several subjects (0.18 D4); the change's own
/// [`Change::subject_ids`] lists each of them, and readers join a
/// subject to its changes from both sides.
///
/// The scenario side of the join lives on [`Scenario::subject_id`], set
/// by `canon inventory sync` from each scenario's `@subject:<id>` tag —
/// the spec corpus is the one place that link is authored. A subject
/// carries no copy of it: a second, separately-written list is exactly
/// what drifted (never populated, so every reader saw zero scenarios and
/// the ship gate passed on an empty set). Records written before that
/// list was removed still deserialize; the stale key is ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Subject {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub subject_id: SubjectId,
    pub title: String,
    pub summary: String,
    #[serde(deserialize_with = "deserialize_domain_slug")]
    pub domain: String,
    pub status: SubjectStatus,
    pub owner_role: RoleId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub change_ids: Vec<ChangeId>,
    /// The accountable waiver this record's status transition was let
    /// through under, when `spec_coverage.require_review` refused it and
    /// the operator passed `canon subjects move --override-reason`.
    /// Skipped when absent, so every subject written without one stays
    /// byte-identical on the wire. Each `canon subjects move` write
    /// clears it and sets it again only when it waives something, so a
    /// waiver never outlives the status it was granted for.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub status_override: Option<StatusOverride>,
    /// Who reopened this subject from `shipped` to `verifying`, and why
    /// (0.18 D3, `canon subjects move <id> --to verifying --reason`). Set
    /// only on the record that reopens; every other `canon subjects
    /// move` write clears it, like [`Self::status_override`]. Skipped
    /// when absent, so every other subject stays byte-identical.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub reopen: Option<Reopen>,
    /// The note an operator gave the transition that wrote this record
    /// (`canon subjects move <id> --to <state> --reason`, 0.21.1), on
    /// any transition; a reopen records it here too, next to
    /// [`Self::reopen`]. Every `canon subjects move` write clears it
    /// and sets it again only when given a `--reason`. Skipped when
    /// absent, so every other subject stays byte-identical.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub status_reason: Option<StatusReason>,
    /// The briefs edited after their approval that this move went past (0.62.2): the code, the change and what changed.
    /// Every `canon subjects move` write clears it. Skipped when empty, and an older canon ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approval_carried: Vec<PassedRefusal>,
}

/// A recorded transition note (see [`Subject::status_reason`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusReason {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Who gave it.
    pub actor: Actor,
}

/// A recorded reopen of a shipped subject (see [`Subject::reopen`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Reopen {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// The approved change the follow-up work goes into: the subject's
    /// newest adopted change when it reopened. Absent when it adopted
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeId>,
    /// Who reopened it.
    pub actor: Actor,
}

/// A recorded waiver of the `spec_coverage.require_review` status guard
/// (see [`Subject::status_override`]). `canon gate check` reports a gap
/// as an advisory naming this waiver only when it matches one of
/// `waived` exactly, and only while the subject stays at `to`. A gap that
/// appears later (a new blocker, a newly tagged scenario) is not covered
/// and stays a violation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StatusOverride {
    /// The status the transition moved to under this waiver.
    pub to: SubjectStatus,
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Exactly the guard violations this waiver let through, sorted.
    pub waived: Vec<WaivedViolation>,
    /// Who waived it.
    pub actor: Actor,
}

/// One violation a [`StatusOverride`] let through: the gate failure
/// class (`unreviewed-promotion`, `open-blocker`) and the violation's
/// subject (a scenario id, or `<change_id>#<round>.<seq>` for a
/// blocker), as `canon gate check` prints them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct WaivedViolation {
    pub class: String,
    pub subject: String,
}

impl StatusOverride {
    /// Whether this waiver recorded the violation `(class, subject)`.
    pub fn covers(&self, class: &str, subject: &str) -> bool {
        self.waived
            .iter()
            .any(|w| w.class == class && w.subject == subject)
    }
}

impl Subject {
    pub fn new(
        envelope: Envelope,
        subject_id: SubjectId,
        title: impl Into<String>,
        summary: impl Into<String>,
        domain: impl Into<String>,
        status: SubjectStatus,
        owner_role: RoleId,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Subject);
        let domain = domain.into();
        debug_assert!(
            is_kebab_slug(&domain),
            "Subject.domain must be a kebab-case slug"
        );
        Self {
            envelope,
            subject_id,
            title: title.into(),
            summary: summary.into(),
            domain,
            status,
            owner_role,
            change_ids: Vec::new(),
            status_override: None,
            reopen: None,
            status_reason: None,
            approval_carried: Vec::new(),
        }
    }

    /// Builder for the adopted-change links — `Subject::new`'s own
    /// signature stays unchanged (mirrors [`Task::with_scenario_refs`]).
    pub fn with_change_ids(mut self, change_ids: Vec<ChangeId>) -> Self {
        self.change_ids = change_ids;
        self
    }
}

impl CanonRecord for Subject {
    const KIND: RecordKind = RecordKind::Subject;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// A `tasks.md` checkbox's canonical state — `Open` is the unchecked
/// `- [ ]`, `Done` the checked `- [x]`. `evidence_note` carries the
/// same "one-line evidence note" discipline this very change's own
/// tasks.md is held to — a `Done` task without one is a checkbox
/// overclaim, not evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Open,
    Done,
}

/// A task within a change (join-spine `task_id` row: task ↔ evidence ↔
/// trajectory). `change_id` is never a separate field — `task_id`
/// already embeds it; use [`TaskId::change_id`] to decompose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Task {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub task_id: TaskId,
    pub title: String,
    pub status: TaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_note: Option<String>,
    /// Optional, declaratively-authored scenario-coverage references
    /// (design s20 Decision 1) — which `Scenario`(s) this task is
    /// meant to satisfy, populated ONLY from an explicit `[covers:
    /// …]` `tasks.md` segment, never inferred from prose. Empty by
    /// default, mirroring `EvidenceRecord.surface_ref`'s own
    /// additive-field shape; a `Task` with no declared refs is
    /// byte-identical to a pre-s20 `Task` on the wire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenario_refs: Vec<ScenarioId>,
    /// Optional, declaratively-authored DEPENDENCY references (s37
    /// `execution-graph-topology`, subject `flywheel-execution-graph`)
    /// — which sibling `Task`(s) in the SAME change this task's own
    /// plan text declares it comes after. Populated ONLY from a
    /// dependency expression the dialect's corpus demonstrably uses
    /// (canon's own change dirs' in-row `depends on <n>`/`after <n>`
    /// marker prose; the superpowers dialect's `- Consumes: … from
    /// Task <n>` interface line), never from a syntax invented for
    /// canon's convenience and never from dotted-numbering nesting —
    /// `<change>#6.2` does NOT implicitly depend on `<change>#6`. A
    /// reference that fails to resolve to a real sibling row is
    /// DROPPED with a named import diagnostic, never an import
    /// failure, because prose is ambiguous and "malformed evidence is
    /// no evidence".
    ///
    /// DECLARED INTENT ONLY: canon never schedules, orders, blocks, or
    /// executes anything from this field. It is the PLAN-side half of
    /// the execution graph — the half s37's plan-vs-actual diff reads
    /// against `Run.parent_run_id`'s OBSERVED dispatch lineage, which
    /// is what makes a declared-but-never-honored ordering visible to
    /// the reward flywheel at all.
    ///
    /// Empty by default, mirroring [`Task::scenario_refs`]'s own
    /// additive-field shape (and, like it, `skip_serializing_if` so an
    /// empty vec never introduces a spurious key — every pre-s37
    /// `Task` stays byte-identical on the wire, and its content digest
    /// with it).
    ///
    /// This field IS nonetheless what bumped `Task` to
    /// [`RecordKind::schema_version`] `2`
    /// (`s38-evidence-bearing-memory`), and NOT because the wire form
    /// broke — it did not. A `Task`'s `Envelope.at` is
    /// `file_modified_at(<source plan doc>)` (s20 D7), byte-stable so an
    /// unchanged plan re-imports idempotently; adding this field changed
    /// the PARSER, not the source document's mtime, so the stale and
    /// fresh record for one `task_id` carry an IDENTICAL `at` and
    /// `canon_store::fold::fold_latest_by_key` needs a generation signal
    /// to order them. Without the bump it fell through to the
    /// lexicographic digest tie-break and surfaced this field on an
    /// arbitrary SUBSET of one file's rows. See
    /// [`RecordKind::schema_version`] for why `Run` gained
    /// fields on the same branch and correctly stayed at `1`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TaskId>,
}

impl Task {
    pub fn new(
        envelope: Envelope,
        task_id: TaskId,
        title: impl Into<String>,
        status: TaskStatus,
        evidence_note: Option<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Task);
        Self {
            envelope,
            task_id,
            title: title.into(),
            status,
            evidence_note,
            scenario_refs: Vec::new(),
            depends_on: Vec::new(),
        }
    }

    /// Builder for [`Task::scenario_refs`] — mirrors
    /// `EvidenceRecord::with_surface_ref`'s additive-field pattern;
    /// `Task::new`'s own signature stays unchanged.
    pub fn with_scenario_refs(mut self, scenario_refs: Vec<ScenarioId>) -> Self {
        self.scenario_refs = scenario_refs;
        self
    }

    /// Builder for [`Task::depends_on`] — mirrors
    /// [`Task::with_scenario_refs`]'s additive-field pattern; `Task::
    /// new`'s own signature stays unchanged. A plan adapter calls this
    /// only AFTER it has read the change's complete row set, since a
    /// declared reference is resolved against that set (a reference to
    /// a row that does not exist is dropped, not carried).
    pub fn with_depends_on(mut self, depends_on: Vec<TaskId>) -> Self {
        self.depends_on = depends_on;
        self
    }
}

impl CanonRecord for Task {
    const KIND: RecordKind = RecordKind::Task;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// A scenario (join-spine `scenario_id` row: spec ↔ test ↔ ledger ↔
/// divergence). A ledger INDEX record (design D2) — `project_id` +
/// `scenario_id` are the composite identity (design D6: `project_id`
/// is REQUIRED, clean-cutover, no legacy `Option` branch); `title`/
/// `description` are a denormalized nicety kept for free. The GENERAL
/// index is `envelope + project_id + scenario_id + title + description +
/// source_digest` ONLY (s15 P3a/task 3.3) — rich facts (steps,
/// provenance, `covered_by`) stay in the S11-validated family
/// documents; `canon inventory sync` derives this index from the
/// `.feature` corpus ALONE, never a second source of truth for those
/// documents. `covered`/`surface_ref` are deliberately NOT core fields
/// (P1 shipped them, P3a removed them). Coverage stays `canon-gate`'s
/// own `uncovered-cell` authority. Any donor-inventory-derived
/// enrichment (for example a donor `covered_by` join) stays
/// plugin-extensible: a future s16 porting plugin owns it as a
/// foreign-namespace overlay record, never as a field that core
/// re-materializes here, because a plugin cannot safely own a field
/// that core clobbers on every sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Scenario {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// sha256-hex over the source `.feature` file's bytes (design D4) —
    /// the freshness signal `sync`'s logical-idempotence check compares
    /// against, NOT `ids::Sha` (a 40-hex git commit sha).
    pub source_digest: SpecDigest,
    /// sha256-hex over this one scenario's meaning (0.15 D1): its own
    /// block and tags plus the context it inherits — the Feature's tags,
    /// the Feature Background, and an enclosing Rule with its tags and
    /// Background — normalized so comments, blank lines and indentation
    /// do not count, and other scenarios never do
    /// (`canon_fmt::gherkin::scenario_digests` defines it exactly). A
    /// review pins this instead of the file-wide `source_digest`, so
    /// adding or editing a sibling scenario leaves the review current.
    /// Additive: records written before 0.15 lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_digest: Option<SpecDigest>,
    /// The optional classification axis for the scenario (s49), retained
    /// as a shape-validated kebab slug. Vocabulary membership is checked
    /// by `canon inventory sync` against the repository's activated
    /// `lane` enum; `Scenario::new` leaves it absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_axis_slug"
    )]
    pub lane: Option<String>,
    /// Which path of the behavior the scenario specifies — `happy`,
    /// `failure`, `edge` in the base vocabulary, from its `@case:<slug>`
    /// tag. Shape-validated here; membership is checked by `canon
    /// inventory sync` against the repository's activated `case` enum.
    /// `spec_coverage.require_cases` reads it to refuse a feature
    /// surface whose spec covers only its golden path. Additive and
    /// skipped when absent, so an untagged `Scenario` is byte-identical
    /// on the wire (its `at` is derivation time, so no schema bump).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_axis_slug"
    )]
    pub case: Option<String>,
    /// Where the scenario must be proven (0.56), from its `@proof:<level>` tag: `package`,
    /// `stack` or `live`. Absent means `package` ([`ProofLevel::DEFAULT`]). Additive and skipped
    /// when absent, so an untagged `Scenario` is byte-identical on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ProofLevel>,
    /// The raw value of a `@proof:<value>` tag outside `package|stack|live` (0.56), kept so the gate can
    /// refuse it (`proof_tag_invalid`) instead of reading the scenario as `package`. Absent when the tag
    /// is valid or missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof_invalid: Option<String>,
    /// The durable [`Subject`] this scenario is specced against (s36,
    /// additive — `#[serde(default, skip_serializing_if =
    /// "Option::is_none")]`, so a pre-s36 `Scenario` is byte-identical
    /// on the wire), mapped from a `.feature` scenario's
    /// `@subject:<subject-id>` Gherkin tag by `canon inventory sync`
    /// (mirrors `Change.subject_ids`, which `subjects adopt` appends to). A
    /// plain `pub` field left `None` by [`Scenario::new`] and populated
    /// outside this crate; a malformed or absent tag simply leaves it
    /// `None` (fail-soft), never a hard parse error here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    /// `true` on the generation `canon inventory sync` appends when this
    /// scenario's id is no longer in any `.feature` file of its spec root
    /// (0.16): a tombstone. Every reader folds to the latest generation
    /// per `(project_id, scenario_id)` and treats a removed one as absent,
    /// so a deleted scenario stops being graded, counted or reviewable;
    /// re-adding the scenario appends a live generation that supersedes
    /// it. Additive and skipped when `false`, so every live record is
    /// byte-identical on the wire (its `at` is derivation time, so no
    /// schema bump).
    #[serde(default, skip_serializing_if = "is_false")]
    pub removed: bool,
    /// The scenario's steps in source order (0.30 `record-links`), as the
    /// `.feature` file reads them, read by `canon inventory sync` with the
    /// `gherkin` crate. A step inherited from a `Background:` comes first and
    /// says which one ([`ScenarioStep::inherited`]). Part of the index's
    /// "unchanged" check, so a record written before 0.30 (no `steps`) is
    /// rewritten by the next sync. Additive and skipped when empty; the
    /// scenario digest never covers it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<ScenarioStep>,
    /// What a test of the scenario runs (0.68): the steps of the inherited Backgrounds and of the scenario, with their
    /// tables, doc strings and `Examples:`, and no title, description or tag (`canon_fmt::gherkin::FeatureDigests::steps`
    /// defines it exactly). Evidence records it ([`EvidenceRecord::steps_digest`]). Part of the index's "unchanged" check,
    /// so a record written before 0.68 is rewritten by the next sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps_digest: Option<SpecDigest>,
}

/// One step of a [`Scenario`] (0.30 `record-links`): the keyword as written
/// (`Given`, `When`, `Then`, `And`, `But`, or `*`) and the sentence after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioStep {
    pub keyword: String,
    pub text: String,
    /// Where an inherited step comes from; absent on the scenario's own steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherited: Option<StepOrigin>,
}

/// The block a [`ScenarioStep`] was inherited from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepOrigin {
    /// The Feature's `Background:`.
    Background,
    /// The enclosing `Rule:`'s `Background:`.
    Rule,
}

impl Scenario {
    pub fn new(
        envelope: Envelope,
        project_id: ProjectId,
        scenario_id: ScenarioId,
        title: impl Into<String>,
        description: impl Into<String>,
        source_digest: SpecDigest,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Scenario);
        Self {
            envelope,
            project_id,
            scenario_id,
            title: title.into(),
            description: description.into(),
            source_digest,
            scenario_digest: None,
            lane: None,
            case: None,
            proof: None,
            proof_invalid: None,
            subject_id: None,
            removed: false,
            steps: Vec::new(),
            steps_digest: None,
        }
    }
}

impl CanonRecord for Scenario {
    const KIND: RecordKind = RecordKind::Scenario;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// A run's lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Aborted,
}

/// A full content SNAPSHOT of one retrieved strategy (S8 design D2),
/// never a live pointer: `strategy_id` names its source
/// `canon-learn::StrategyItem` for provenance only — `title`/`content`
/// are copied by value at the moment they were shown to an agent, so a
/// later edit or demotion of the source strategy can never retroactively
/// change what a [`Run`]'s [`Run::injected_guidance`] already recorded
/// (the "replay reproduces byte-identical run inputs" guarantee this
/// type exists to make possible). Deliberately NOT a `CanonRecord`
/// itself — it only ever lives nested inside [`Run::injected_guidance`],
/// mirroring how [`crate::envelope::Actor`] composes into [`Envelope`]
/// without being one of the twelve closed record kinds itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyRef {
    pub strategy_id: String,
    pub title: String,
    pub content: String,
}

impl StrategyRef {
    pub fn new(
        strategy_id: impl Into<String>,
        title: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            strategy_id: strategy_id.into(),
            title: title.into(),
            content: content.into(),
        }
    }
}

/// A snapshot of the skill that contributed to a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkillSnapshot {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// A snapshot of the context used to derive a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ContextSnapshot {
    pub digest: String,
    pub capability_version: u32,
    /// Content-addressed full ContextPack manifest. The digest-only
    /// capability surface above remains for backwards compatibility; this
    /// optional identity points replay to the immutable selected-input
    /// snapshot when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<String>,
}

/// A snapshot of the policy used to derive a run. This is nested
/// provenance metadata, not a `CanonRecord` or a new join-spine key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PolicySnapshot {
    pub digest: String,
}

/// Additive provenance metadata captured for a [`Run`]. Every nested
/// snapshot is copied by value so replay can identify the exact provider,
/// model, skill, context, and policy inputs used for dispatch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RunLineage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<SkillSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<PolicySnapshot>,
}

/// A run (join-spine `run_id` row: run ↔ events ↔ manifest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub run_id: RunId,
    /// The run that DISPATCHED this run — a subagent run's parent,
    /// `None` for a root run. canon's ONLY representation of agent
    /// execution topology: without it a session's runs are a flat bag
    /// and a dispatch tree (main agent -> N subagents -> their own
    /// subagents) is unrecoverable after ingest, which is exactly what
    /// the plan-vs-actual graph diff needs to compare a declared
    /// [`Task::depends_on`] plan against what actually ran.
    ///
    /// A pointer along the SAME join-spine `run_id` key this record is
    /// already keyed by — deliberately not a new join key, so
    /// `run <-> events <-> manifest` stays the one run-scoped spine.
    /// `#[serde(default, skip_serializing_if = "Option::is_none")]`
    /// carries the same backward/forward-compat discipline
    /// [`Run::injected_guidance`] establishes: a pre-existing manifest
    /// with no `parent_run_id` key deserializes to `None`, AND a root
    /// run reserializes WITHOUT the key at all — so adding execution
    /// lineage never perturbs the on-disk shape of the (still
    /// overwhelmingly common) single-agent, no-parent case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_run_id: Option<RunId>,
    /// Provider/model and input snapshots captured at dispatch time.
    /// Like the other additive run metadata, absent lineage is omitted
    /// from serialization so pre-lineage run bytes remain unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<RunLineage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    pub status: RunStatus,
    pub started_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    /// Strategy guidance injected at dispatch time (S8 design D2), a
    /// verbatim snapshot of what `retrieve_guidance` returned then —
    /// see [`StrategyRef`]. `#[serde(default, skip_serializing_if =
    /// "Vec::is_empty")]` is load-bearing, the same backward/forward-
    /// compat discipline `canon_learn::StrategyItem::demotion` already
    /// establishes: a pre-S8 manifest with no `injected_guidance` key
    /// deserializes to an empty `Vec`, AND a `Run` with empty guidance
    /// reserializes WITHOUT the key at all — an S8 build never
    /// perturbs an S7-era manifest's on-disk shape for the (still
    /// overwhelmingly common) no-guidance case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub injected_guidance: Vec<StrategyRef>,
}

impl Run {
    /// Constructs a ROOT run: `parent_run_id` starts `None` (and
    /// `injected_guidance` empty), mirroring the same
    /// "additive field no early caller needs to set" precedent
    /// [`EvidenceRecord::new`] cites. Use [`Run::with_parent_run_id`]
    /// to make it a dispatched child.
    pub fn new(
        envelope: Envelope,
        run_id: RunId,
        session_id: Option<SessionId>,
        task_id: Option<TaskId>,
        status: RunStatus,
        started_at: DateTime<Utc>,
        ended_at: Option<DateTime<Utc>>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Run);
        Self {
            envelope,
            run_id,
            parent_run_id: None,
            lineage: None,
            session_id,
            task_id,
            status,
            started_at,
            ended_at,
            injected_guidance: Vec::new(),
        }
    }

    /// Records S8's retrieved guidance into this run's manifest (design
    /// decision 2) — meant to be called exactly ONCE, at dispatch time,
    /// mirroring the donor tuning project's sweep-manifest injected-guidance write.
    /// Never merges with any prior value; a second call simply replaces
    /// it, since a `Run` is only ever dispatched once (S1's own
    /// `RunStatus` lifecycle has no "re-dispatch" transition).
    pub fn with_injected_guidance(mut self, injected_guidance: Vec<StrategyRef>) -> Self {
        self.injected_guidance = injected_guidance;
        self
    }

    /// Records the run that DISPATCHED this one — see
    /// [`Run::parent_run_id`]. Meant to be called exactly ONCE, at the
    /// moment the dispatch edge is known (dispatch time for a live run,
    /// normalization time for an ingested transcript), for the same
    /// reason [`Run::with_injected_guidance`] is: a `Run` is only ever
    /// dispatched once, so a second call simply replaces the value
    /// rather than merging.
    pub fn with_parent_run_id(mut self, parent_run_id: RunId) -> Self {
        self.parent_run_id = Some(parent_run_id);
        self
    }

    /// Records the provider/model and input snapshots used to derive this
    /// run. A second call replaces the snapshot, matching the other
    /// dispatch-time `Run` builders.
    pub fn with_lineage(mut self, lineage: RunLineage) -> Self {
        self.lineage = Some(lineage);
        self
    }
}

impl CanonRecord for Run {
    const KIND: RecordKind = RecordKind::Run;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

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
    /// policy's `reviews.max_rounds`, and absent on every other review, so those reserialize byte-identically.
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
        }
    }

    /// What this review is of, as a label: its scenario id, or the change
    /// id of a change-level review.
    pub fn target(&self) -> &str {
        match (&self.scenario_id, &self.change_id) {
            (Some(scenario_id), _) => scenario_id.as_str(),
            (None, Some(change_id)) => change_id.as_str(),
            (None, None) => "",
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
        }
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

/// A divergence's fold-relevant state (design D8). `Open`/`Resolved`
/// are the pre-s15 pair (still bare `"open"`/`"resolved"` on the wire —
/// unaffected by the two additive variants below); `StillDivergent` is
/// a re-review that found the divergence persists; `Deferred` postpones
/// review until `expiry` (honored by [`crate::fold::fold_to_current_state`]'s
/// `as_of` parameter). `ResolvedInvalid` deliberately does NOT exist
/// here — it is a fold-time-DERIVED [`crate::fold::FoldedState`]
/// output, never a persisted status (design D8/D9: the on-disk record
/// is never rewritten to reflect a stale binding).
///
/// `Accepted` (0.22) is a reviewer's disposition of a known gap: the
/// scenario's latest evidence is `divergent`, and the gap is tracked
/// elsewhere (`tracking`). It is bound to the evidence it saw
/// (`evidence`, the same pins a [`Review`] carries), so new evidence
/// ends it, and it lapses at `expiry` when one is set. The ship guard
/// and `canon gate check` read it ([`crate::fold`] only reports it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::large_enum_variant,
    reason = "Accepted carries provenance fields and keeps flat serde wire shape"
)]
pub enum DivergenceStatus {
    Open,
    Resolved,
    StillDivergent,
    Deferred {
        reason: String,
        expiry: DateTime<Utc>,
    },
    Accepted {
        reason: String,
        /// Where the gap is tracked: an issue URL or reference.
        tracking: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expiry: Option<DateTime<Utc>>,
        /// Role whose divergent judgment this acceptance covers (0.58a F3). Absent on pre-0.58a acceptances
        /// (which cover every role's verification).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<RoleId>,
        /// Which judgment kind this acceptance covers (`verification` or `validation`, 0.58a F3).
        /// Absent on pre-0.58a acceptances (which cover `verification`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        judgment_kind: Option<EvidenceJudgmentKind>,
        /// The scenario's latest evidence at acceptance (0.23): verdict and
        /// checks per role, the pin a review carries.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checks: Option<Vec<CheckPin>>,
        /// The latest evidence record files at acceptance (0.22). Read
        /// only by `canon migrate`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        evidence: Vec<EvidencePin>,
        /// Set when an agent recorded the acceptance for a human (0.32).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relay: Option<ApprovalRelay>,
        /// Human principal on whose behalf an agent relayed this acceptance (0.58a F2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_behalf_of: Option<String>,
        /// Source and verbatim quote for a relayed acceptance (0.58a F2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quoted_from: Option<QuotedFrom>,
    },
}

/// A tracked divergence (join-spine `scenario_id` row). `run_seq`/
/// `round` are the fold-ordering fields the design doc's Risk section
/// calls out for `Divergence`/`EvidenceRecord` — mirrors
/// `divergence-log.md`'s "serialized-integrator monotonic `run_seq`
/// (primary), `round` (tiebreak-only)" fold rule; the fold algorithm
/// itself lives in [`crate::fold`]. `project_id` is REQUIRED (design
/// D6, clean cutover) and, together with `scenario_id`, is the fold's
/// grouping key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Divergence {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub sha: Sha,
    pub status: DivergenceStatus,
    /// The SOLE primary fold-ordering key within a `(project_id,
    /// scenario_id)` group — `round` below is a tiebreak ONLY among
    /// equal `run_seq` values, never an independent ordering axis.
    pub run_seq: TotalOrder,
    pub round: u32,
    pub reviewer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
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
}

/// Fields of a new [`Divergence`]; [`Divergence::new`] leaves the code-tree stamp unset.
#[derive(Debug, Clone)]
pub struct DivergenceFields {
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub sha: Sha,
    pub status: DivergenceStatus,
    pub run_seq: TotalOrder,
    pub round: u32,
    pub reviewer: String,
    pub detail: String,
}

impl Divergence {
    /// Record the code this divergence was recorded against (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    pub fn new(fields: DivergenceFields) -> Self {
        let DivergenceFields {
            envelope,
            project_id,
            scenario_id,
            sha,
            status,
            run_seq,
            round,
            reviewer,
            detail,
        } = fields;
        debug_assert_eq!(envelope.kind, RecordKind::Divergence);
        Self {
            envelope,
            project_id,
            scenario_id,
            sha,
            status,
            run_seq,
            round,
            reviewer,
            detail,
            code_tree: None,
            worktree_dirty: None,
        }
    }
}

impl CanonRecord for Divergence {
    const KIND: RecordKind = RecordKind::Divergence;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// A reward-eligible trajectory (join-spine rows: `sha`/`pr` — reward
/// signals ↔ trajectory; `run_id` — run ↔ trajectory; `task_id` via `run_id` — task ↔ evidence ↔ trajectory).
/// `reward` is a bare numeric signal here; S7 (`reward-statistical-
/// promotion`) owns how it is computed and aggregated.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trajectory {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub run_id: RunId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<SessionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<PrNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward: Option<f64>,
}

impl Trajectory {
    pub fn new(
        envelope: Envelope,
        run_id: RunId,
        task_id: Option<TaskId>,
        session_id: Option<SessionId>,
        sha: Option<Sha>,
        pr: Option<PrNumber>,
        reward: Option<f64>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Trajectory);
        Self {
            envelope,
            run_id,
            task_id,
            session_id,
            sha,
            pr,
            reward,
        }
    }
}

impl CanonRecord for Trajectory {
    const KIND: RecordKind = RecordKind::Trajectory;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// Durable Ed25519 DSSE promotion approval stored on [`StrategyItem`] (0.58b F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyPromotionApproval {
    pub approver: String,
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// Durable Ed25519 DSSE rollback approval stored on [`StrategyItem`] (0.58b F5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyRollbackApproval {
    pub actor: String,
    pub at: DateTime<Utc>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// A written strategy insight (join-spine `regime_key` row: strategy
/// write ↔ retrieval, identical at both ends). S6
/// (`role-strategy-memory`) owns retrieval/promotion policy; this type
/// only carries the join key + content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyItem {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub regime_key: RegimeKey,
    pub role: RoleId,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_task_id: Option<TaskId>,
    /// Strategy identifier when this record carries durable promotion or rollback approval (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy_id: Option<String>,
    /// Durable DSSE promotion approval envelope (or retired SSH metadata) (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promotion_approval: Option<StrategyPromotionApproval>,
    /// Durable DSSE rollback approval envelope (or retired SSH metadata) (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<StrategyRollbackApproval>,
}

impl StrategyItem {
    pub fn new(
        envelope: Envelope,
        regime_key: RegimeKey,
        role: RoleId,
        content: impl Into<String>,
        source_task_id: Option<TaskId>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::StrategyItem);
        Self {
            envelope,
            regime_key,
            role,
            content: content.into(),
            source_task_id,
            strategy_id: None,
            promotion_approval: None,
            rollback: None,
        }
    }
}

impl CanonRecord for StrategyItem {
    const KIND: RecordKind = RecordKind::StrategyItem;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// The three-way verdict an evidence record carries. `Divergent` is an
/// explicit third value rather than "no record exists" — the donor
/// parity harness represents non-faithful as *absence* of a
/// design-review/code-review record, which works for a directory-scanned
/// ledger but not for a single, standalone canon record whose own
/// `Deserialize` must always succeed or fail on its own — so canon makes
/// the state explicit instead of leaning on record-absence.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceVerdict {
    Faithful,
    NotApplicable,
    Divergent,
}

/// Deserialize a PRESENT field's value into `Some(T)`, rejecting an
/// explicit JSON `null`. Serde invokes a `deserialize_with` ONLY for a
/// key that is actually present; a MISSING key is handled by the field's
/// `#[serde(default)]` (→ `None`). So pairing this with `default` gives
/// the three-way read (design D9 / R3, `gate-native-record-fields` spec):
/// absent key → `None` (safe default), present well-formed → `Some(T)`,
/// present `null` (or any malformed value) → this whole record's
/// `Deserialize` fails, so it lands as `malformed-evidence` rather than
/// silently collapsing to the absent default (which would let a
/// `"flagged": null` dodge the human-only flag ratchet).
fn present_value<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// An approval attestation attached to an [`EvidenceRecord`].
///
/// `verified` is retained only as a non-authoritative display field for wire
/// compatibility. Gate decisions MUST reverify `signature` over the canonical
/// artifact-bound payload and MUST ignore this bit and process environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceApproval {
    pub approver: String,
    pub role: RoleId,
    pub at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub verified: bool,
    /// Legacy armored SSH signature (retired in 0.58b; deserialized only for migration and refused by gate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<String>,
    /// Durable Ed25519 DSSE 1.0.2 envelope verified offline by `canon gate check` (0.58b F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<DsseEnvelope>,
    /// Retired pre-0.58b SSH signature metadata written by `canon migrate` (zero credit, 0.58b F2/F5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<RetiredApproval>,
    /// Operation ULID linking this signed approval to its `digital signature validation` preservation event (0.58b F6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// Subject and artifact binding covered by the signature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_sha: Option<Sha>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<RunId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
}

/// The machine-readable test-report formats `canon evidence add
/// --report` parses (experimental evidence binding). Canon never runs a
/// test; it reads the report the team's own runner already wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReportFormat {
    /// JUnit XML — emitted or convertible from nearly every ecosystem.
    Junit,
    /// Cucumber JSON — Gherkin runners; scenario tags travel in it.
    Cucumber,
    /// Swift Testing's JSON-lines event stream (`swift test
    /// --experimental-event-stream-output <path>`): the scenario id is
    /// read from a test's display name, else its function name.
    SwiftTesting,
}

/// The outcome a parsed report records for the case an attachment names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReportOutcome {
    Passed,
    Failed,
    Skipped,
}

/// A file an [`EvidenceRecord`] is bound to (experimental evidence
/// binding). Canon reads the file when the evidence is added — it never
/// executes anything — and records what it found: the bytes' sha256, and
/// for a parsed report the case it matched and that case's outcome. The
/// digest lets a reviewer later confirm exactly which file backed the
/// claim; an attachment with no `format` is an opaque artifact (a trace,
/// screenshots, an agent QA log) bound by digest alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceAttachment {
    /// Repository-relative path, `/`-separated, as read at attestation.
    pub path: String,
    /// 64 lowercase hex characters: sha256 over the file's bytes.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<ReportFormat>,
    /// The report case this evidence was matched to (parsed reports only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<ReportOutcome>,
    /// Repository-relative `/`-separated source test file bound to this report case (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_file: Option<String>,
    /// Concrete test function, case, or scenario-id token verified verbatim in `test_file` at bind time (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test_symbol: Option<String>,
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

fn deserialize_sha256_hex<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(serde::de::Error::custom(format!(
            "attachment sha256 {s:?} is not 64 lowercase hex characters"
        )));
    }
    Ok(s)
}

/// The CI run that produced a batch of evidence (`canon evidence add-all
/// --from-ci`, 0.40): the identity the CI environment
/// variables claim, and what each bound report held. A CLAIM, not proof:
/// canon reads environment variables, and nothing signs them. `provider`
/// is a string so a later version's provider is readable here (a closed
/// enum would make a record of a newer provider unreadable). Every
/// record of one batch carries the same value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CiRun {
    /// The CI provider, today `github-actions`.
    pub provider: String,
    /// The provider's run number (`GITHUB_RUN_ID`).
    pub run: String,
    /// The attempt of that run (`GITHUB_RUN_ATTEMPT`); a re-run raises it.
    pub attempt: u64,
    /// The run's address: `<server>/<repository>/actions/runs/<run>/attempts/<attempt>`.
    pub url: String,
    /// The repository the run belongs to (`GITHUB_REPOSITORY`).
    pub repository: String,
    /// The commit the CI says it ran on (`GITHUB_SHA`), as given. It may differ from
    /// the record's `evidence_sha` (a pull request run that checks out the PR head).
    pub sha: String,
    /// `GITHUB_WORKFLOW`, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// `GITHUB_JOB`, when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// One entry per bound report file, including one no scenario matched a case of.
    pub reports: Vec<CiReport>,
}

/// Where the code under test ran (0.56): the closed, ordered set `package < stack < live`.
/// `package` is a test inside one package against fakes or memory stores, `stack` a real
/// database or service started for the test, `live` the installation a person uses. A scenario
/// tagged `@proof:<level>` and a record written with `--proof <level>` both carry one; a repo
/// cannot replace the set, because the order, the default and the `live`-only rules depend on it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ProofLevel {
    Package,
    Stack,
    Live,
}

impl ProofLevel {
    /// Every level, weakest first.
    pub const ALL: [ProofLevel; 3] = [ProofLevel::Package, ProofLevel::Stack, ProofLevel::Live];

    /// What an absent `@proof` tag or `proof` field means.
    pub const DEFAULT: ProofLevel = ProofLevel::Package;

    pub fn as_str(self) -> &'static str {
        match self {
            ProofLevel::Package => "package",
            ProofLevel::Stack => "stack",
            ProofLevel::Live => "live",
        }
    }

    /// The level named `name`, `None` outside the closed set.
    pub fn parse(name: &str) -> Option<ProofLevel> {
        ProofLevel::ALL.into_iter().find(|l| l.as_str() == name)
    }

    /// The set as `package|stack|live`, for a refusal's message.
    pub fn allowed() -> String {
        ProofLevel::ALL
            .iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("|")
    }
}

impl CiRun {
    /// How many cases ran: `passed + failed` over every report. A skipped case did not run.
    pub fn cases_run(&self) -> u64 {
        self.reports.iter().map(CiReport::ran).sum()
    }
}

/// One report file of a [`CiRun`] and the cases it held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CiReport {
    /// Repository-relative path, `/`-separated.
    pub path: String,
    /// 64 lowercase hex characters: sha256 over the report's bytes.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub sha256: String,
    pub format: ReportFormat,
    /// Cases of the report that passed (every case counts, with or without a scenario id).
    pub passed: u64,
    pub failed: u64,
    pub skipped: u64,
}

impl CiReport {
    /// `passed + failed`: the cases that ran.
    pub fn ran(&self) -> u64 {
        self.passed + self.failed
    }
}

/// What an external evaluator concluded when it re-audited a scenario's
/// declared success (0.15 D3). `Indeterminate` is a real outcome — the
/// evaluator ran and could not decide — never an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AuditResult {
    /// The evaluator re-checked the requirement and the declared success holds.
    Confirmed,
    /// The evaluator found the declared success false (a counterexample).
    Refuted,
    /// The evaluator ran but could not decide either way.
    Indeterminate,
}

impl AuditResult {
    /// This result's wire string — the value `#[serde(rename_all =
    /// "kebab-case")]` produces, exposed for diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            AuditResult::Confirmed => "confirmed",
            AuditResult::Refuted => "refuted",
            AuditResult::Indeterminate => "indeterminate",
        }
    }
}

/// An external evaluator's re-audit of a scenario (0.15 D3), carried on
/// an [`EvidenceRecord`] written by `canon evidence audit`.
/// Canon never generates or runs the audit; it records which evaluator
/// ran (id, version, and the sha256 of the evaluator itself) and what it
/// concluded. A record carrying this is an AUDITED outcome and is folded
/// apart from declared evidence: it never becomes a scenario's latest
/// declared verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceAudit {
    pub evaluator_id: String,
    pub evaluator_version: String,
    /// 64 lowercase hex characters: sha256 of the evaluator (its binary,
    /// image, or prompt bundle), as the evaluator's operator reports it.
    #[serde(deserialize_with = "deserialize_sha256_hex")]
    pub evaluator_digest: String,
    pub result: AuditResult,
}

/// The accountable waiver an attestation was let through under, when
/// `canon evidence add` refused it because a subject it attests for has
/// an enforced, unapproved brief (0.16 M7) and the operator passed
/// `--override-reason`. [`StatusOverride`]'s shape without `to`: an
/// attestation moves no status. `waived` lists the refusals it let
/// through as `(unreviewed-promotion, <subject id>)`, the pair the ship
/// guard's brief check prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BriefOverride {
    /// The operator's reason, verbatim (one line).
    pub reason: String,
    /// Exactly the brief refusals this waiver let through, sorted.
    pub waived: Vec<WaivedViolation>,
    /// Who waived it.
    pub actor: Actor,
}

/// The evidence-integrity spec's own record kind: the candidate shape
/// [`crate::evidence::validate_evidence`] validates. Carries whichever
/// join keys are relevant to what it attests (join-spine `task_id`
/// row: task ↔ evidence ↔ trajectory). `project_id` is OPTIONAL
/// (design D6: real records may exist via `canon gate promote` before
/// every producer is project-aware). The native trust/evidence fields are
/// the home for what were `canon-gate`-owned raw-JSON companions (design
/// D9), and `approval` is the explicit accountable attestation for this
/// phase. Each companion reads THREE-way: a legitimately ABSENT key
/// deserializes to `None`/empty (the documented safe default —
/// `canon-gate` still owns what that default MEANS per field, e.g.
/// absent `lifecycle` = draft), a PRESENT well-formed value deserializes
/// typed, and a PRESENT malformed value fails this whole record's
/// `Deserialize` — never silently collapsed to absent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EvidenceRecord {
    #[serde(flatten)]
    pub envelope: Envelope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_id: Option<ScenarioId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<RunId>,
    /// Legacy pre-0.58a verdict (gen 1 only; reads as `verification`). Absent on gen 2+ records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<EvidenceVerdict>,
    /// 0.58a verification judgment (gen 2+, mutually exclusive with `validation`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<EvidenceVerdict>,
    /// 0.58a validation judgment (gen 2+, mutually exclusive with `verification`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation: Option<EvidenceVerdict>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub lifecycle: Option<TrustLifecycle>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub flagged: Option<FlaggedOverlay>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub evidence_sha: Option<Sha>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub run_seq: Option<TotalOrder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surface_ref: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<EvidenceApproval>,
    /// Files this evidence is bound to (experimental evidence binding;
    /// additive and skipped when empty, so unbound records are unchanged
    /// on the wire).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<EvidenceAttachment>,
    /// Present only on an audit record (`--kind audit`, 0.15 D3): the
    /// external evaluator and its result. Additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audit: Option<EvidenceAudit>,
    /// Present only on a record attested under `--override-reason` while
    /// a subject it attests for had an enforced, unapproved brief (0.16
    /// M7). Additive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_override: Option<BriefOverride>,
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
    /// The CI run that wrote this record (`--from-ci`, 0.40); absent on every
    /// record written another way and on a record written before 0.40.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub ci: Option<CiRun>,
    /// Where the code under test ran (0.56, `--proof`). Absent on a record written before 0.56
    /// and on an audit, and read as `package` ([`ProofLevel::DEFAULT`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<ProofLevel>,
    /// The host or device and the build the run was on (0.56, `--environment`): one line of free
    /// text, required for `--proof live`. A claim: canon does not check it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The workflow version (`<id>@<version>`) the record was made in (0.58, `--workflow`): a tag that names where
    /// the record belongs and never settles the step. Absent on a record written without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// The step of `workflow` (0.58, `--step`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// The briefs edited after their approval while this was recorded (0.62.2): the code, the change and what changed.
    /// Skipped when empty, and an older canon ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approval_carried: Vec<PassedRefusal>,
    /// The digest of the steps its scenario had when this was recorded (0.68, [`Scenario::steps_digest`]): of the commit
    /// the call named, else of the files as they stood. The newest verification evidence of a scenario whose digest is not
    /// the one of the steps now is `stale-evidence`. Absent on a record of no scenario and on one written before 0.68,
    /// which are not judged; an older canon ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps_digest: Option<SpecDigest>,
}

impl EvidenceRecord {
    /// Unchanged signature (s15 task 1.5: "keep existing callers
    /// working") — every field this constructor doesn't take defaults
    /// to `None`/empty, mirroring [`Run::new`]'s
    /// `injected_guidance: Vec::new()` precedent for an additive field
    /// no early caller needs to set. Use the `with_*` builders below to
    /// set them.
    /// Construct a verification evidence record. For gen 2+ envelopes stamps `verification`
    /// (and `activity: verification` when absent); for gen 1 legacy envelopes stamps `verdict`.
    pub fn new(
        mut envelope: Envelope,
        task_id: Option<TaskId>,
        scenario_id: Option<ScenarioId>,
        run_id: Option<RunId>,
        verdict: EvidenceVerdict,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Evidence);
        let is_legacy = envelope.schema < RecordKind::Evidence.schema_version();
        if !is_legacy && envelope.activity.is_none() {
            envelope.activity = Some(RecordActivity::Verification);
        }
        Self {
            envelope,
            project_id: None,
            task_id,
            scenario_id,
            run_id,
            verdict: is_legacy.then_some(verdict),
            verification: (!is_legacy).then_some(verdict),
            validation: None,
            lifecycle: None,
            flagged: None,
            evidence_sha: None,
            run_seq: None,
            surface_ref: Vec::new(),
            approval: None,
            attachments: Vec::new(),
            audit: None,
            brief_override: None,
            code_tree: None,
            worktree_dirty: None,
            ci: None,
            proof: None,
            environment: None,
            workflow: None,
            step: None,
            approval_carried: Vec::new(),
            steps_digest: None,
        }
    }

    /// Construct a 0.58a validation evidence record (`validation` + `activity: validation`).
    pub fn new_validation(
        mut envelope: Envelope,
        task_id: Option<TaskId>,
        scenario_id: Option<ScenarioId>,
        run_id: Option<RunId>,
        validation: EvidenceVerdict,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Evidence);
        envelope.activity = Some(RecordActivity::Validation);
        Self {
            envelope,
            project_id: None,
            task_id,
            scenario_id,
            run_id,
            verdict: None,
            verification: None,
            validation: Some(validation),
            lifecycle: None,
            flagged: None,
            evidence_sha: None,
            run_seq: None,
            surface_ref: Vec::new(),
            approval: None,
            attachments: Vec::new(),
            audit: None,
            brief_override: None,
            code_tree: None,
            worktree_dirty: None,
            ci: None,
            proof: None,
            environment: None,
            workflow: None,
            step: None,
            approval_carried: Vec::new(),
            steps_digest: None,
        }
    }

    /// Resolve this record's judgment kind and verdict across gen 1 (`verdict` -> Verification)
    /// and gen 2+ (`verification` or `validation`).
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

    /// Effective verdict value (verification, validation, or legacy `verdict`).
    pub fn effective_verdict(&self) -> EvidenceVerdict {
        self.judgment()
            .map_or(EvidenceVerdict::Divergent, |(_, v)| v)
    }

    /// Verification verdict (gen 2 `verification` or gen 1 `verdict`), `None` for validation records.
    pub fn verification_verdict(&self) -> Option<EvidenceVerdict> {
        if self.validation.is_some() {
            None
        } else {
            self.verification.or(self.verdict)
        }
    }

    /// Validation verdict (`None` for verification/legacy records).
    pub fn validation_verdict(&self) -> Option<EvidenceVerdict> {
        self.validation
    }
    /// The level this record proves at: its `proof`, `package` when it names none.
    pub fn proof_level(&self) -> ProofLevel {
        self.proof.unwrap_or(ProofLevel::DEFAULT)
    }

    /// Record where the code under test ran (0.56).
    pub fn with_proof(mut self, proof: ProofLevel, environment: Option<String>) -> Self {
        self.proof = Some(proof);
        self.environment = environment;
        self
    }

    /// Record the steps the scenario had ([`Self::steps_digest`]).
    pub fn with_steps_digest(mut self, digest: Option<SpecDigest>) -> Self {
        self.steps_digest = digest;
        self
    }

    /// Record the code this evidence was recorded against (0.28 D7b).
    pub fn with_code(mut self, code_tree: impl Into<String>, worktree_dirty: bool) -> Self {
        self.code_tree = Some(code_tree.into());
        self.worktree_dirty = Some(worktree_dirty);
        self
    }

    /// Record the CI run this evidence came from (0.40).
    pub fn with_ci(mut self, ci: CiRun) -> Self {
        self.ci = Some(ci);
        self
    }

    pub fn with_project_id(mut self, project_id: ProjectId) -> Self {
        self.project_id = Some(project_id);
        self
    }

    pub fn with_lifecycle(mut self, lifecycle: TrustLifecycle) -> Self {
        self.lifecycle = Some(lifecycle);
        self
    }

    pub fn with_flagged(mut self, flagged: FlaggedOverlay) -> Self {
        self.flagged = Some(flagged);
        self
    }

    pub fn with_evidence_sha(mut self, evidence_sha: Sha) -> Self {
        self.evidence_sha = Some(evidence_sha);
        self
    }

    pub fn with_run_seq(mut self, run_seq: TotalOrder) -> Self {
        self.run_seq = Some(run_seq);
        self
    }

    pub fn with_surface_ref(mut self, surface_ref: Vec<String>) -> Self {
        self.surface_ref = surface_ref;
        self
    }
    pub fn with_approval(mut self, approval: EvidenceApproval) -> Self {
        self.approval = Some(approval);
        self
    }

    pub fn with_attachments(mut self, attachments: Vec<EvidenceAttachment>) -> Self {
        self.attachments = attachments;
        self
    }

    pub fn with_audit(mut self, audit: EvidenceAudit) -> Self {
        self.audit = Some(audit);
        if self.envelope.schema >= RecordKind::Evidence.schema_version() {
            self.envelope.activity = Some(RecordActivity::Audit);
        }
        self
    }

    pub fn with_brief_override(mut self, brief_override: BriefOverride) -> Self {
        self.brief_override = Some(brief_override);
        self
    }

    /// Tag the record with the workflow version and step it was made in (0.58).
    pub fn with_workflow_tag(
        mut self,
        workflow: impl Into<String>,
        step: impl Into<String>,
    ) -> Self {
        self.workflow = Some(workflow.into());
        self.step = Some(step.into());
        self
    }

    /// Whether this is an audited outcome rather than a declared one (gen 1: `audit` payload;
    /// gen 2+: `activity == audit`).
    pub fn is_audit(&self) -> bool {
        if self.envelope.schema >= RecordKind::Evidence.schema_version() {
            self.envelope.activity == Some(RecordActivity::Audit)
        } else {
            self.audit.is_some()
        }
    }
}

impl CanonRecord for EvidenceRecord {
    const KIND: RecordKind = RecordKind::Evidence;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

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
    /// policy's `reviews.max_rounds`. A close carries it, so a closed over-cap finding never reads as unescalated.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_value"
    )]
    pub escalation: Option<Escalation>,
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

/// What a human decided about a change (0.42 `change-drop`): the three states
/// a [`ChangeState`] record carries. `Deferred` and `Dropped` close the change
/// (readers treat it as absent from its subjects' change lists and set aside
/// the scenarios only it made); `Reopened` returns a deferred change to the
/// subject. A change's current state is its latest record's; a change with no
/// record was never closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeDecision {
    Deferred,
    Dropped,
    Reopened,
    Approved,
}

impl ChangeDecision {
    /// Every state, in the order `canon query --status` lists them.
    pub const ALL: [ChangeDecision; 4] = [
        ChangeDecision::Deferred,
        ChangeDecision::Dropped,
        ChangeDecision::Reopened,
        ChangeDecision::Approved,
    ];

    /// The wire spelling (`deferred`, `dropped`, `reopened`, `approved`).
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeDecision::Deferred => "deferred",
            ChangeDecision::Dropped => "dropped",
            ChangeDecision::Reopened => "reopened",
            ChangeDecision::Approved => "approved",
        }
    }

    /// The state spelled `s`, `None` for any other text.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }

    /// Whether the change is closed in this state: deferred and dropped are, reopened and approved are not.
    pub fn is_closed(self) -> bool {
        matches!(self, ChangeDecision::Deferred | ChangeDecision::Dropped)
    }
}

/// A `waive` entry that can clear a design reference finding, as it stood when an approval was recorded (0.62, with
/// `briefs.require_refs.design.pin` on).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReferenceWaiver {
    pub rule: String,
    pub reason: String,
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    pub match_text: Option<String>,
}

/// How the brief a delegated approval covers differs from the text its plan review read (0.68, `review_holds:
/// later-edits`). The digest approved is the record's `brief_digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditsSinceReview {
    /// The digest of the text the plan review read (`sha256:<hex>`).
    pub reviewed: String,
    /// The brief went from feature to chore, or back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kind: bool,
    /// The sections edited, added or removed since, in a brief's order.
    pub sections: Vec<String>,
}

impl std::fmt::Display for EditsSinceReview {
    /// `the kind, Step detail, Acceptance`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut separator = "";
        for name in self
            .kind
            .then_some("the kind")
            .into_iter()
            .chain(self.sections.iter().map(String::as_str))
        {
            write!(f, "{separator}{name}")?;
            separator = ", ";
        }
        Ok(())
    }
}

/// One human decision about a change (0.42 `change-drop`): `canon changes
/// defer|drop|reopen` appends it. It is its own kind, not a field of
/// [`Change`]: a `Change` record is rewritten by every import of its brief
/// (its `at` is the brief file's modification time), so a decision kept there
/// would be overwritten. The natural key is the change id, so the latest
/// record is the current state and the versions it supersedes are the history
/// (the archive, `canon query --history`). The time of the decision is
/// [`Envelope::at`].
///
/// `reason` is the human's words as given; `refs` are what a reader can open
/// (a link, a commit, a file, the date of a conversation), at least one for a
/// deferral or a drop; `approver` is the human who decided. `relay` is
/// present only when an agent recorded the human's answer for them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeState {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub state: ChangeDecision,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub approver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Human principal on whose behalf an agent relayed this decision (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// Source and verbatim quote for a relayed decision (0.58a F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// JCS digest of the immediately preceding `change_state` record for this change (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// Approved brief digest (`sha256:<64-lower-hex>`) when `state == Approved` (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_digest: Option<String>,
    /// Repository code-tree SHA recorded when approved (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_tree: Option<String>,
    /// Approver's verbatim words when `state == Approved` (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// Approval meaning (`approval` for brief approvals, 21 CFR 11.50(b), 0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meaning: Option<ApprovalMeaning>,
    /// Clean plan review ULID when approved via delegation (0.58b F4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<ReviewId>,
    /// Verbatim legacy `Approved:` line folded by `canon migrate` (0.58b F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_line: Option<String>,
    /// Legacy pre-0.58a format-1 `approval-relay.json` source reference without fabricated quote (0.58b F2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_relay_ref: Option<String>,
    /// Operation ULID linking a policy-co-approving `briefs approve` to its preservation event (0.58b F6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// What an approval read of the brief (0.62), beside `brief_digest`. Absent on every other state and on a record
    /// of 0.61, so those reserialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_read: Option<BriefRead>,
    /// The design reference waivers in force at the approval of a brief a `pin` was on for (0.62).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_waivers: Vec<ReferenceWaiver>,
    /// The lines of the brief's `Decisions this replaces` that named no record or no answer then: whoever approved was shown
    /// them. They blocked nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replaced_unrecorded: Vec<String>,
    /// The risks the delegation of a delegated approval kept for a person when it was given (0.62.2): one marked in the
    /// brief later is asked about, whatever the policy says by then. Absent on any other approval and before 0.62.2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untouched: Option<Vec<Touch>>,
    /// What changed in the brief between the plan review a delegated approval rests on and the approval (0.68): the
    /// approver was shown it. Absent when the review read the text approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits_since_review: Option<EditsSinceReview>,
}

impl ChangeState {
    pub fn new(
        mut envelope: Envelope,
        change_id: ChangeId,
        state: ChangeDecision,
        reason: impl Into<String>,
        refs: Vec<String>,
        approver: impl Into<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::ChangeState);
        if envelope.schema >= RecordKind::ChangeState.schema_version()
            && envelope.activity.is_none()
        {
            envelope.activity = Some(match state {
                ChangeDecision::Deferred => RecordActivity::Deferral,
                ChangeDecision::Dropped => RecordActivity::Drop,
                ChangeDecision::Reopened => RecordActivity::Reopening,
                ChangeDecision::Approved => RecordActivity::Approval,
            });
        }
        Self {
            envelope,
            change_id,
            state,
            reason: reason.into(),
            refs,
            approver: approver.into(),
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            supersedes: None,
            brief_digest: None,
            code_tree: None,
            words: None,
            meaning: None,
            review_id: None,
            legacy_line: None,
            legacy_relay_ref: None,
            operation_id: None,
            brief_read: None,
            reference_waivers: Vec::new(),
            replaced_unrecorded: Vec::new(),
            untouched: None,
            edits_since_review: None,
        }
    }
}

impl CanonRecord for ChangeState {
    const KIND: RecordKind = RecordKind::ChangeState;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// What a [`WorkflowEvent`] records (0.58): a step done or skipped, a scale judgement, a verification, or the retirement of
/// a workflow version (0.62).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowEventKind {
    Done,
    Skip,
    Judge,
    Verify,
    Retire,
}

impl WorkflowEventKind {
    /// Every kind, in the order `canon workflows` lists its writers.
    pub const ALL: [WorkflowEventKind; 5] = [
        WorkflowEventKind::Done,
        WorkflowEventKind::Skip,
        WorkflowEventKind::Judge,
        WorkflowEventKind::Verify,
        WorkflowEventKind::Retire,
    ];

    /// The wire spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            WorkflowEventKind::Done => "done",
            WorkflowEventKind::Skip => "skip",
            WorkflowEventKind::Judge => "judge",
            WorkflowEventKind::Verify => "verify",
            WorkflowEventKind::Retire => "retire",
        }
    }
}

/// A verification's verdict (0.58): `pass` settles a step that needs verification, `fail` reopens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerifyVerdict {
    Pass,
    Fail,
}

impl VerifyVerdict {
    pub fn as_str(self) -> &'static str {
        match self {
            VerifyVerdict::Pass => "pass",
            VerifyVerdict::Fail => "fail",
        }
    }
}

/// One step of a change's progress through a workflow (0.58 `canon-0-58-workflow-step`): `canon workflows
/// done|skip|judge|verify` appends it. A change's progress is computed from its events; no other state is kept. `seq` is
/// assigned at write, one past the highest the writer saw, so the natural key is `{change_id}_{seq}` and two clones that
/// did not see each other may hold two events of one `seq`, under two file names; every clone reads them in one order
/// (0.63.1).
///
/// `workflow` (`<id>@<version>`) and `step` name a step of a locked definition; a `judge` event names neither and
/// carries `level`, `answers` and the `scale` version instead. A `retire` event (`canon workflows retire`, 0.62) names
/// the retired version in `workflow` and the newer one in `successor`, with the `rationale` and who decided. The
/// envelope's actor carries the actor and the session that wrote the event; `at` is when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WorkflowEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_id: WorkflowEventId,
    pub change_id: ChangeId,
    /// The event's place in its change, from 1.
    pub seq: u32,
    pub event: WorkflowEventKind,
    /// `<id>@<version>`; absent on a `judge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    /// A step of `workflow`; absent on a `judge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// `done`: the evidence value, of the step's evidence kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// `skip`, `retire`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    /// `judge`: the scale level judged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// `judge`: the version of the scale file judged against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<String>,
    /// `judge`: one answer per criterion id (`yes`, `no` or a number).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, String>,
    /// `verify`: `pass` or `fail`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<VerifyVerdict>,
    /// `verify`: the `done` its writer read (0.63.1). It counts for that `done` alone; a `verify` that names none, for the
    /// `done` current where it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verifies: Option<WorkflowEventId>,
    /// `done`, `verify`: the workflow role the writer acted as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_role: Option<String>,
    /// `done` of a step that receives a handoff: the handing step's `done` event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<WorkflowEventId>,
    /// `done`, `verify` with `evidence.kind: artifact`: `sha256:<64 lowercase hex>` digest of the artifact file at write time (0.59).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_digest: Option<String>,
    /// `skip` written by `canon workflows waive`: the `workflows.triggers[].id` waived for this change (0.59).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waived_trigger: Option<String>,
    /// `skip` written by `canon workflows waive --one-pr`: the trigger waived for the pull request that adds this event
    /// (0.63.1). A check of another pull request does not count it for the files that one changes. Such an event sets no
    /// `waived_trigger`, so an older canon counts no waiver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waived_once: Option<String>,
    /// `skip` written by `canon workflows waive` on a trigger that declares `waive_reasons`: the reason the waiver stands
    /// on (0.70).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waive_reason: Option<String>,
    /// `skip` written by `canon workflows unwaive`: the waiver events of the change it withdraws, which no check counts
    /// (0.70). Such an event names no step and no trigger, so an older canon reads it and goes on counting them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withdraws: Vec<WorkflowEventId>,
    /// `retire`: the newer version of `workflow` the change follows instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub successor: Option<String>,
    /// `retire`: the person who decided: `--approver`, or the `approver` of the delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    /// `retire`: set when an agent recorded the person's relayed answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// `retire`: where the relayed answer was given, and its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// `retire`: set when a role decided under a delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ActDelegation>,
}

impl WorkflowEvent {
    /// An event with only its identity set; the writer fills the fields of its kind.
    pub fn new(
        envelope: Envelope,
        event_id: WorkflowEventId,
        change_id: ChangeId,
        seq: u32,
        event: WorkflowEventKind,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::WorkflowEvent);
        Self {
            envelope,
            event_id,
            change_id,
            seq,
            event,
            workflow: None,
            step: None,
            evidence: None,
            rationale: None,
            level: None,
            scale: None,
            answers: BTreeMap::new(),
            verdict: None,
            workflow_role: None,
            verifies: None,
            from: None,
            evidence_digest: None,
            waived_trigger: None,
            waived_once: None,
            waive_reason: None,
            withdraws: Vec::new(),
            successor: None,
            approver: None,
            relay: None,
            quoted_from: None,
            delegation: None,
        }
    }
}

impl CanonRecord for WorkflowEvent {
    const KIND: RecordKind = RecordKind::WorkflowEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// Closed set of PREMIS 3.0 event-type labels (`id.loc.gov/vocabulary/preservation/eventType`, 0.58b F6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum PreservationEventType {
    #[serde(rename = "policy assignment")]
    PolicyAssignment,
    #[serde(rename = "digital signature validation")]
    DigitalSignatureValidation,
    #[serde(rename = "migration")]
    Migration,
    #[serde(rename = "fixity check")]
    FixityCheck,
}

impl PreservationEventType {
    pub const ALL: [PreservationEventType; 4] = [
        PreservationEventType::PolicyAssignment,
        PreservationEventType::DigitalSignatureValidation,
        PreservationEventType::Migration,
        PreservationEventType::FixityCheck,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            PreservationEventType::PolicyAssignment => "policy assignment",
            PreservationEventType::DigitalSignatureValidation => "digital signature validation",
            PreservationEventType::Migration => "migration",
            PreservationEventType::FixityCheck => "fixity check",
        }
    }

    pub const fn loc_code(self) -> &'static str {
        match self {
            PreservationEventType::PolicyAssignment => "poa",
            PreservationEventType::DigitalSignatureValidation => "dig",
            PreservationEventType::Migration => "mig",
            PreservationEventType::FixityCheck => "fix",
        }
    }
}

/// Outcome of a [`PreservationEvent`] (0.58b F6: `success`; `failure` reserved for future writers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreservationOutcome {
    Success,
    Failure,
}

/// One object touched or verified by a [`PreservationEvent`] (`{ ref, digest }`, 0.58b F6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PreservationObject {
    #[serde(rename = "ref")]
    pub r#ref: String,
    pub digest: String,
}

/// Structured migration provenance attached to a `migration` [`PreservationEvent`] (0.58b F2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MigrationEventSummary {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub input_sha256s: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_digests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_copies: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable_retirement_digests: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmatched_relay_entries: Vec<String>,
    /// Count of gitignored/local-only SSH retirements (redacted: private paths & raw hashes never emitted).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub local_only_retired_count: usize,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's `skip_serializing_if` calls the function with a reference"
)]
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Fifteenth closed record kind (`preservation_event`, generation 1, 0.58b F6):
/// records PREMIS 3.0 preservation actions (`policy assignment`,
/// `digital signature validation`, `migration`, `fixity check`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PreservationEvent {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub event_type: PreservationEventType,
    pub outcome: PreservationOutcome,
    pub detail: String,
    pub objects: Vec<PreservationObject>,
    pub operation_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_summary: Option<MigrationEventSummary>,
}

impl PreservationEvent {
    pub fn new(
        envelope: Envelope,
        event_type: PreservationEventType,
        outcome: PreservationOutcome,
        detail: impl Into<String>,
        objects: Vec<PreservationObject>,
        operation_id: impl Into<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::PreservationEvent);
        Self {
            envelope,
            event_type,
            outcome,
            detail: detail.into(),
            objects,
            operation_id: operation_id.into(),
            idempotency_key: None,
            on_behalf_of: None,
            quoted_from: None,
            migration_summary: None,
        }
    }
}

impl CanonRecord for PreservationEvent {
    const KIND: RecordKind = RecordKind::PreservationEvent;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// Terminal human lifecycle decision for a scenario (`retired` or `superseded`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioDecision {
    Retired,
    Superseded,
}

impl ScenarioDecision {
    /// Every scenario lifecycle state, in the order `canon query --status` lists them.
    pub const ALL: [ScenarioDecision; 2] =
        [ScenarioDecision::Retired, ScenarioDecision::Superseded];

    /// The wire spelling (`retired`, `superseded`).
    pub const fn as_str(self) -> &'static str {
        match self {
            ScenarioDecision::Retired => "retired",
            ScenarioDecision::Superseded => "superseded",
        }
    }

    /// The state spelled `s`, `None` for any other text.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == s)
    }
}

/// Sixteenth closed record kind (`scenario_state`, generation 1): committed human decision
/// retiring or superseding a scenario so append-only evidence stays out of dangling references
/// while preserving lineage to replacement scenarios.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioState {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub project_id: ProjectId,
    pub scenario_id: ScenarioId,
    pub state: ScenarioDecision,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    pub approver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Human principal on whose behalf an agent relayed this decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_behalf_of: Option<String>,
    /// Source and verbatim quote for a relayed decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// Validated replacement scenario ids: non-empty iff `state == Superseded`, empty iff `state == Retired`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub superseded_by: Vec<ScenarioId>,
}

impl ScenarioState {
    #[expect(
        clippy::too_many_arguments,
        reason = "explicit fields of a ScenarioState lifecycle record"
    )]
    pub fn new(
        envelope: Envelope,
        project_id: ProjectId,
        scenario_id: ScenarioId,
        state: ScenarioDecision,
        reason: impl Into<String>,
        refs: Vec<String>,
        approver: impl Into<String>,
        superseded_by: Vec<ScenarioId>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::ScenarioState);
        Self {
            envelope,
            project_id,
            scenario_id,
            state,
            reason: reason.into(),
            refs,
            approver: approver.into(),
            relay: None,
            on_behalf_of: None,
            quoted_from: None,
            superseded_by,
        }
    }
}

impl CanonRecord for ScenarioState {
    const KIND: RecordKind = RecordKind::ScenarioState;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// The kind of source a settled reference of a finding names (0.62).
// The wire values are `change` and `review`; plain comments on the variants keep schemars' flat `enum`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SettledTarget {
    Change,
    Review,
}

/// One reference of a finding that nothing committed held when it was settled.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub struct SettledReference {
    pub target: SettledTarget,
    /// The change id or the review id the finding names.
    pub id: String,
}

/// `canon findings settle` (0.62): a person, or a role the owner delegated to, settled references of one finding whose
/// source is gone. The finding stays as recorded; a settlement covers only the references it names, and has no effect
/// while one of them resolves again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FindingSettlement {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
    /// [`Finding::identity_digest`] of the finding: two reviewers' findings under one key are settled apart, and a close
    /// of the finding keeps it.
    pub finding_identity: String,
    pub missing: Vec<SettledReference>,
    /// Why, one line.
    pub reason: String,
    /// The person who decided, or the owner who delegated.
    pub approver: String,
    /// Set when an agent recorded the person's relayed answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<ApprovalRelay>,
    /// Where the relayed answer was given, and its words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted_from: Option<QuotedFrom>,
    /// Set when a role decided under a delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ActDelegation>,
}

impl CanonRecord for FindingSettlement {
    const KIND: RecordKind = RecordKind::FindingSettlement;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every round-trip fixture below builds its envelope at the kind's
    /// OWN current generation ([`RecordKind::schema_version`]) — never a
    /// hardcoded `1`, which would silently assert a generation the
    /// writers no longer stamp once a kind is bumped
    /// (`s38-evidence-bearing-memory`).
    fn envelope(kind: RecordKind) -> Envelope {
        Envelope::current(
            kind,
            Utc::now(),
            Actor::new("codex-cli", RoleId::parse("implementer").unwrap()),
        )
    }

    fn project_id() -> ProjectId {
        ProjectId::parse("root").unwrap()
    }

    macro_rules! round_trip_test {
        ($fn_name:ident, $value:expr) => {
            #[test]
            fn $fn_name() {
                let original = $value;
                let json = serde_json::to_value(&original).unwrap();
                assert!(json.get("schema").is_some());
                assert!(json.get("kind").is_some());
                assert!(json.get("at").is_some());
                let actor = json
                    .get("actor")
                    .and_then(|a| a.as_object())
                    .expect("actor object");
                assert!(actor.get("agent_id").is_some());
                assert!(actor.get("role").is_some());
                let round_tripped = serde_json::from_value(json).unwrap();
                assert_eq!(original, round_tripped);
            }
        };
    }

    round_trip_test!(
        change_round_trips,
        Change::new(
            envelope(RecordKind::Change),
            ChangeId::parse("s1-state-model-join-spine").unwrap(),
            "S1",
            "join spine",
            ChangeStatus::InProgress
        )
    );

    round_trip_test!(change_with_subject_ids_round_trips, {
        let mut c = Change::new(
            envelope(RecordKind::Change),
            ChangeId::parse("s36-subject-domain-loop").unwrap(),
            "S36",
            "subject loop",
            ChangeStatus::InProgress,
        );
        c.subject_ids = vec![
            SubjectId::parse("subject-domain-loop").unwrap(),
            SubjectId::parse("editing").unwrap(),
        ];
        c
    });

    round_trip_test!(subject_with_reopen_round_trips, {
        let mut s = Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Verifying,
            RoleId::parse("planner").unwrap(),
        );
        s.reopen = Some(Reopen {
            reason: "follow-up: refunds round to cents".to_string(),
            change: Some(ChangeId::parse("add-refunds").unwrap()),
            actor: Actor::new_unattributed("lead"),
        });
        s
    });

    /// A change written before 0.18 carries one `subject_id` string. The
    /// ledger is append-only, so it must still read: as a one-element
    /// `subject_ids`, written back under the new key.
    #[test]
    fn a_pre_0_18_change_with_one_subject_id_reads_as_a_one_element_list() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "refactor-core",
            "title": "Refactor core",
            "summary": "",
            "status": "in_progress",
            "subject_id": "perception"
        });
        let change: Change =
            serde_json::from_value(json).expect("a pre-0.18 change must deserialize");
        assert_eq!(
            change.subject_ids,
            vec![SubjectId::parse("perception").unwrap()]
        );
        let written = serde_json::to_value(&change).unwrap();
        assert_eq!(written["subject_ids"], serde_json::json!(["perception"]));
        assert!(
            written.get("subject_id").is_none(),
            "the old key is not written back"
        );
    }

    /// A malformed old `subject_id` fails the record, as a malformed list
    /// entry does: never read as "no subject".
    #[test]
    fn a_malformed_subject_id_in_either_form_fails_the_change() {
        let base = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "refactor-core",
            "title": "Refactor core",
            "summary": "",
            "status": "in_progress"
        });
        for (key, value) in [
            ("subject_id", serde_json::json!("Not A Slug")),
            ("subject_ids", serde_json::json!(["ok", "Not A Slug"])),
        ] {
            let mut json = base.clone();
            json[key] = value;
            assert!(serde_json::from_value::<Change>(json).is_err(), "{key}");
        }
    }

    round_trip_test!(
        subject_round_trips,
        Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("subject-domain-loop").unwrap(),
            "subject-domain loop",
            "the durable product unit",
            "dev",
            SubjectStatus::Building,
            RoleId::parse("implementer").unwrap(),
        )
        .with_change_ids(vec![ChangeId::parse("s36-subject-domain-loop").unwrap()])
    );

    round_trip_test!(
        subject_without_links_round_trips,
        Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Proposed,
            RoleId::parse("planner").unwrap(),
        )
    );

    /// A subject written while `scenario_ids` was still a field reads
    /// back: consumer ledgers keep that key forever (append-only), and a
    /// read failure would drop the subject from every report and gate.
    #[test]
    fn a_subject_carrying_the_removed_scenario_ids_key_still_deserializes() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "payments",
            "title": "payments",
            "summary": "billing subject",
            "domain": "planning",
            "status": "verifying",
            "owner_role": "planner",
            "scenario_ids": ["world.subject-loop.01"]
        });
        let subject: Subject =
            serde_json::from_value(json).expect("legacy subject must still deserialize");
        assert_eq!(subject.status, SubjectStatus::Verifying);
        assert!(
            serde_json::to_value(&subject)
                .unwrap()
                .get("scenario_ids")
                .is_none(),
            "the stale key is not written back"
        );
    }

    round_trip_test!(subject_with_status_override_round_trips, {
        let mut s = Subject::new(
            envelope(RecordKind::Subject),
            SubjectId::parse("payments").unwrap(),
            "payments",
            "billing subject",
            "planning",
            SubjectStatus::Verifying,
            RoleId::parse("planner").unwrap(),
        );
        s.status_override = Some(StatusOverride {
            to: SubjectStatus::Verifying,
            reason: "reviewer out until Monday; tracked in #42".to_string(),
            waived: vec![
                WaivedViolation {
                    class: "open-blocker".to_string(),
                    subject: "c-demo#1.1".to_string(),
                },
                WaivedViolation {
                    class: "unreviewed-promotion".to_string(),
                    subject: "world.demo.01".to_string(),
                },
            ],
            actor: Actor::new_unattributed("lead"),
        });
        s
    });

    /// A waiver covers exactly the `(class, subject)` pairs it recorded:
    /// another subject of the same class, or the same subject under
    /// another class, is not covered.
    #[test]
    fn a_status_override_covers_only_its_recorded_violations() {
        let waiver = StatusOverride {
            to: SubjectStatus::Verifying,
            reason: "r".to_string(),
            waived: vec![WaivedViolation {
                class: "unreviewed-promotion".to_string(),
                subject: "world.demo.01".to_string(),
            }],
            actor: Actor::new_unattributed("lead"),
        };
        assert!(waiver.covers("unreviewed-promotion", "world.demo.01"));
        assert!(!waiver.covers("unreviewed-promotion", "world.demo.02"));
        assert!(!waiver.covers("open-blocker", "world.demo.01"));
    }

    /// A subject with no waiver carries no `status_override` key, so a
    /// record written before the field existed reads back and reserializes
    /// byte-identically (same content digest). A present `null` is
    /// malformed, never read as "no waiver".
    #[test]
    fn a_subject_without_status_override_is_byte_identical_and_a_null_one_is_refused() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "payments",
            "title": "payments",
            "summary": "billing subject",
            "domain": "planning",
            "status": "verifying",
            "owner_role": "planner",
            "change_ids": ["s36-subject-domain-loop"]
        });
        let subject: Subject =
            serde_json::from_value(json.clone()).expect("a pre-0.12 subject must deserialize");
        assert_eq!(subject.status_override, None);
        assert_eq!(
            serde_json::to_value(&subject).unwrap(),
            json,
            "no waiver must not add a key on reserialize"
        );

        let mut with_null = json;
        with_null["status_override"] = serde_json::Value::Null;
        assert!(
            serde_json::from_value::<Subject>(with_null).is_err(),
            "a present null waiver must fail, not read as absent"
        );
    }

    /// An attachment-bound record round-trips, an unbound one carries no
    /// `attachments` key at all (so every existing record's digest is
    /// unchanged), and a malformed sha256 fails the whole record rather
    /// than reading as an unbound attestation.
    #[test]
    fn evidence_attachments_round_trip_and_reject_a_malformed_digest() {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let unbound = EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse("a.b.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        assert!(serde_json::to_value(&unbound)
            .unwrap()
            .get("attachments")
            .is_none());

        let bound = unbound.with_attachments(vec![EvidenceAttachment {
            path: "reports/junit.xml".into(),
            sha256: "a".repeat(64),
            format: Some(ReportFormat::Junit),
            case: Some("cart refuses out-of-stock".into()),
            outcome: Some(ReportOutcome::Passed),
            test_file: None,
            test_symbol: None,
        }]);
        let value = serde_json::to_value(&bound).unwrap();
        assert_eq!(value["attachments"][0]["format"], "junit");
        assert_eq!(value["attachments"][0]["outcome"], "passed");
        assert_eq!(
            serde_json::from_value::<EvidenceRecord>(value.clone()).unwrap(),
            bound
        );

        let mut bad = value;
        bad["attachments"][0]["sha256"] = serde_json::json!("not-a-digest");
        serde_json::from_value::<EvidenceRecord>(bad).unwrap_err();
    }

    /// A pre-s36 `Change` (no subject key at all) still deserializes to
    /// an empty `subject_ids` and never reserializes a spurious
    /// `"subject_ids": []` — the additive-field bar this change is held
    /// to.
    #[test]
    fn change_without_subject_key_deserializes_empty_and_reserializes_without_the_key() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "change",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "change_id": "s1-state-model-join-spine",
            "title": "S1",
            "summary": "join spine",
            "status": "in_progress"
        });
        let change: Change = serde_json::from_value(json.clone()).unwrap();
        assert!(change.subject_ids.is_empty());
        assert_eq!(serde_json::to_value(&change).unwrap(), json);
    }

    /// A `Subject` whose `domain` is present but not a kebab slug fails
    /// this record's whole `Deserialize` (design D2: validated shape
    /// only, but a malformed shape is never silently kept) — the
    /// closed vocabulary itself is `canon/vocab`'s (S10) concern, not
    /// this crate's.
    #[test]
    fn subject_with_malformed_domain_fails_to_deserialize() {
        let json = serde_json::json!({
            "schema": 1,
            "kind": "subject",
            "at": "2026-07-20T12:00:00Z",
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "subject_id": "subject-domain-loop",
            "title": "t",
            "summary": "s",
            "domain": "Not A Slug",
            "status": "building",
            "owner_role": "implementer"
        });
        serde_json::from_value::<Subject>(json).unwrap_err();
    }

    round_trip_test!(
        task_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s1-state-model-join-spine#6.2").unwrap(),
            "fixtures",
            TaskStatus::Done,
            Some("evidence".into())
        )
    );

    round_trip_test!(
        task_with_scenario_refs_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s1-state-model-join-spine#6.2").unwrap(),
            "fixtures",
            TaskStatus::Done,
            Some("evidence".into())
        )
        .with_scenario_refs(vec![
            ScenarioId::parse("wall.render.01").unwrap(),
            ScenarioId::parse("wall.render.02").unwrap()
        ])
    );

    /// A `Task` from before s20 (no `scenario_refs` key at all in the
    /// JSON) still deserializes — to an empty `Vec` — and every
    /// existing field/behavior is byte-identical to before this
    /// change (task-scenario-join spec, "A Task with no declared
    /// scenario refs is unchanged"). Forward stability mirrors
    /// `Run.injected_guidance`'s own bar: an empty `scenario_refs`
    /// never reserializes a spurious `"scenario_refs": []` key.
    #[test]
    fn task_without_scenario_refs_key_deserializes_empty_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s20_json = serde_json::json!({
            "schema": 1,
            "kind": "task",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "task_id": "s1-state-model-join-spine#6.2",
            "title": "fixtures",
            "status": "done",
            "evidence_note": "evidence",
        });

        let task: Task = serde_json::from_value(pre_s20_json.clone())
            .expect("a pre-s20 Task with no scenario_refs key must still deserialize");
        assert!(task.scenario_refs.is_empty());

        let reserialized = serde_json::to_value(&task).unwrap();
        assert_eq!(
            reserialized, pre_s20_json,
            "empty scenario_refs must not introduce a spurious key on reserialize"
        );
    }

    round_trip_test!(
        task_with_depends_on_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s37-execution-graph-topology#6.3").unwrap(),
            "fixtures",
            TaskStatus::Open,
            None
        )
        .with_depends_on(vec![
            TaskId::parse("s37-execution-graph-topology#6.1").unwrap(),
            TaskId::parse("s37-execution-graph-topology#6.2").unwrap()
        ])
    );

    /// A `Task` from before s37 (no `depends_on` key at all in the
    /// JSON) still deserializes — to an empty `Vec` — and reserializes
    /// byte-identically, so the whole pre-s37 corpus keeps its content
    /// digest. The same additive-field bar `scenario_refs` above (and
    /// `Run.injected_guidance` before it) is held to: an empty
    /// `depends_on` never reserializes a spurious `"depends_on": []`
    /// key.
    ///
    /// This fixture deliberately stays at `"schema": 1`: it MODELS a
    /// pre-bump record, which is exactly the generation
    /// `s38-evidence-bearing-memory` has to keep readable — a
    /// `Task` canon writes TODAY carries `2`
    /// ([`RecordKind::schema_version`]), and the two coexisting in one
    /// corpus is the whole point of the fold's schema rung. Bumping this
    /// literal would delete the backward-compatibility case it exists to
    /// prove.
    #[test]
    fn task_without_depends_on_key_deserializes_empty_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s37_json = serde_json::json!({
            "schema": 1,
            "kind": "task",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "task_id": "s1-state-model-join-spine#6.2",
            "title": "fixtures",
            "status": "done",
            "evidence_note": "evidence",
        });

        let task: Task = serde_json::from_value(pre_s37_json.clone())
            .expect("a pre-s37 Task with no depends_on key must still deserialize");
        assert!(task.depends_on.is_empty());

        let reserialized = serde_json::to_value(&task).unwrap();
        assert_eq!(
            reserialized, pre_s37_json,
            "empty depends_on must not introduce a spurious key on reserialize"
        );
    }

    round_trip_test!(
        scenario_round_trips,
        Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        )
    );

    round_trip_test!(scenario_with_lane_round_trips, {
        let mut s = Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        s.lane = Some("behavior".to_string());
        s
    });

    round_trip_test!(scenario_with_subject_id_round_trips, {
        let mut s = Scenario::new(
            envelope(RecordKind::Scenario),
            project_id(),
            ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap(),
            "hotdeal",
            "desc",
            SpecDigest::of(b"fixture .feature bytes"),
        );
        s.subject_id = Some(SubjectId::parse("subject-domain-loop").unwrap());
        s
    });

    /// A pre-s36 `Scenario` (no `subject_id` key at all) still
    /// deserializes to `subject_id: None` and never reserializes a
    /// spurious `"subject_id": null` — the additive-field bar, mirroring
    /// `Change.subject_ids`.
    #[test]
    fn scenario_without_subject_id_key_deserializes_none_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "scenario",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "project_id": "root",
            "scenario_id": "world.firstbuy-hotdeal.26",
            "title": "hotdeal",
            "source_digest": SpecDigest::of(b"fixture .feature bytes").to_string(),
        });
        let scenario: Scenario = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(scenario.subject_id, None);
        assert_eq!(scenario.lane, None);
        assert_eq!(serde_json::to_value(&scenario).unwrap(), json);
    }

    #[test]
    fn scenario_with_malformed_lane_is_rejected_on_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "scenario",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "project_id": "root",
            "scenario_id": "world.firstbuy-hotdeal.26",
            "title": "hotdeal",
            "source_digest": SpecDigest::of(b"fixture .feature bytes").to_string(),
            "lane": "Not-a-lane",
        });
        serde_json::from_value::<Scenario>(json).unwrap_err();
    }

    round_trip_test!(
        run_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
    );

    round_trip_test!(
        run_with_injected_guidance_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_injected_guidance(vec![
            StrategyRef::new("01ARZ3NDEKTSV4RRFFQ69G5FAV", "title", "content"),
            StrategyRef::new("01ARZ3NDEKTSV4RRFFQ69G5FAW", "title2", "content2"),
        ])
    );

    round_trip_test!(
        run_with_parent_run_id_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_parent_run_id(RunId::new())
    );

    round_trip_test!(
        run_with_lineage_round_trips,
        Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            Some(Utc::now())
        )
        .with_lineage(RunLineage {
            provider: Some("omp".into()),
            model: Some("gpt-6.1-sol".into()),
            skill: Some(SkillSnapshot {
                id: "canon-subject".into(),
                digest: Some("sha256:skill".into()),
            }),
            context: Some(ContextSnapshot {
                digest: "sha256:context".into(),
                capability_version: 3,
                pack_id: None,
            }),
            policy: Some(PolicySnapshot {
                digest: "sha256:policy".into(),
            }),
        },)
    );

    /// S7-era `Run`/manifest JSON — the exact shape `Run::new` produced
    /// before this change added `injected_guidance` — has no
    /// `injected_guidance` key at all. Backward compat: it must still
    /// deserialize (to an empty `Vec`). Forward stability: a `Run` with
    /// empty guidance must reserialize to the IDENTICAL shape, never
    /// introducing a spurious `"injected_guidance": []` — so an S8
    /// build never perturbs an existing, still-overwhelmingly-common
    /// no-guidance manifest on disk.
    #[test]
    fn run_without_injected_guidance_key_deserializes_empty_and_reserializes_without_the_key() {
        // Round DateTime<Utc> values through serde's own encoding
        // (chrono's serde feature emits `Z`, not `to_rfc3339`'s
        // `+00:00`) so the hand-built JSON matches exactly what `Run`
        // itself serializes to — otherwise the byte-stability
        // assertion below would fail on timestamp formatting alone,
        // not on the `injected_guidance` key it's meant to test.
        let at = serde_json::to_value(Utc::now()).unwrap();
        let started_at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s8_json = serde_json::json!({
            "schema": 1,
            "kind": "run",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "run_id": RunId::new().to_string(),
            "status": "succeeded",
            "started_at": started_at,
        });

        let run: Run = serde_json::from_value(pre_s8_json.clone())
            .expect("a pre-S8 manifest with no injected_guidance key must still deserialize");
        assert!(run.injected_guidance.is_empty());
        assert!(run.lineage.is_none());

        let reserialized = serde_json::to_value(&run).unwrap();
        assert_eq!(
            reserialized, pre_s8_json,
            "empty injected_guidance must not introduce a spurious key on reserialize"
        );
    }

    /// s37-execution-graph-topology, the additive-field bar
    /// `injected_guidance` above already sets, applied to
    /// `parent_run_id`: a pre-s37 run record (no `parent_run_id` key)
    /// deserializes to `None`, and a ROOT run reserializes WITHOUT the
    /// key — never a spurious `"parent_run_id": null`. Load-bearing
    /// beyond cosmetics: canon's write-time idempotence keys on a
    /// content digest over these bytes, so an extra key would silently
    /// re-digest every already-persisted run in the corpus.
    #[test]
    fn run_without_parent_run_id_key_deserializes_none_and_reserializes_without_the_key() {
        // Same serde-encoded timestamp discipline the
        // injected_guidance test above explains.
        let at = serde_json::to_value(Utc::now()).unwrap();
        let started_at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s37_json = serde_json::json!({
            "schema": 1,
            "kind": "run",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "run_id": RunId::new().to_string(),
            "status": "succeeded",
            "started_at": started_at,
        });

        let run: Run = serde_json::from_value(pre_s37_json.clone())
            .expect("a pre-s37 run record with no parent_run_id key must still deserialize");
        assert_eq!(run.parent_run_id, None);

        let reserialized = serde_json::to_value(&run).unwrap();
        assert_eq!(
            reserialized, pre_s37_json,
            "a root run must not introduce a spurious parent_run_id key on reserialize"
        );
    }

    /// s37-execution-graph-topology: `with_parent_run_id` sets the
    /// dispatch edge without disturbing anything else, and — like
    /// `with_injected_guidance` — replaces rather than merges on a
    /// second call, since a run is only ever dispatched once.
    #[test]
    fn with_parent_run_id_replaces_rather_than_accumulating() {
        let first_parent = RunId::new();
        let second_parent = RunId::new();
        let run = Run::new(
            envelope(RecordKind::Run),
            RunId::new(),
            None,
            None,
            RunStatus::Succeeded,
            Utc::now(),
            None,
        )
        .with_parent_run_id(first_parent)
        .with_parent_run_id(second_parent);

        assert_eq!(run.parent_run_id, Some(second_parent));
        assert!(
            run.injected_guidance.is_empty(),
            "setting a parent must not perturb any other field"
        );
    }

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
        assert_eq!(serde_json::to_value(&review).unwrap(), legacy);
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

    round_trip_test!(
        divergence_round_trips,
        Divergence::new(DivergenceFields {
            envelope: envelope(RecordKind::Divergence),
            project_id: project_id(),
            scenario_id: ScenarioId::parse("world.place-lock.01").unwrap(),
            sha: Sha::parse("8c81f9e13e9bda0a6a5ee29ba1b6b5137e7bf552").unwrap(),
            status: DivergenceStatus::Open,
            run_seq: TotalOrder::new(3),
            round: 8,
            reviewer: "reviewer".into(),
            detail: "detail".into()
        })
    );

    #[test]
    fn pre_s15_divergence_status_open_and_resolved_still_deserialize() {
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("open")).unwrap(),
            DivergenceStatus::Open
        );
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("resolved")).unwrap(),
            DivergenceStatus::Resolved
        );
    }

    #[test]
    fn divergence_status_still_divergent_and_deferred_round_trip() {
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(serde_json::json!("still_divergent"))
                .unwrap(),
            DivergenceStatus::StillDivergent
        );
        let deferred = DivergenceStatus::Deferred {
            reason: "needs re-review".into(),
            expiry: Utc::now(),
        };
        let json = serde_json::to_value(&deferred).unwrap();
        assert_eq!(
            serde_json::from_value::<DivergenceStatus>(json).unwrap(),
            deferred
        );
    }

    round_trip_test!(
        trajectory_round_trips,
        Trajectory::new(
            envelope(RecordKind::Trajectory),
            RunId::new(),
            None,
            None,
            None,
            Some(PrNumber::parse(42).unwrap()),
            Some(0.5)
        )
    );

    round_trip_test!(
        strategy_item_round_trips,
        StrategyItem::new(
            envelope(RecordKind::StrategyItem),
            RegimeKey::parse("implementer/canon/join-spine/9c93d024b1a2").unwrap(),
            RoleId::parse("implementer").unwrap(),
            "content",
            None
        )
    );

    round_trip_test!(
        evidence_record_round_trips,
        EvidenceRecord::new(
            envelope(RecordKind::Evidence),
            None,
            None,
            None,
            EvidenceVerdict::Faithful
        )
    );
    #[test]
    fn evidence_approval_is_additive_and_malformed_attestations_are_rejected() {
        let record = EvidenceRecord::new(
            envelope(RecordKind::Evidence),
            None,
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let legacy = serde_json::to_value(&record).unwrap();
        assert!(legacy.get("approval").is_none());
        assert!(serde_json::from_value::<EvidenceRecord>(legacy.clone())
            .unwrap()
            .approval
            .is_none());
        let approval = EvidenceApproval {
            approver: "alice".to_string(),
            role: RoleId::parse("human").unwrap(),
            at: record.envelope.at,
            verified: false,
            signature: None,
            envelope: None,
            retired: None,
            operation_id: None,
            subject: None,
            project_id: None,
            artifact_sha: None,
            run_id: None,
            surface: Vec::new(),
            effects: Vec::new(),
        };
        let approved = record.with_approval(approval.clone());
        let approved_json = serde_json::to_value(&approved).unwrap();
        assert_eq!(
            serde_json::from_value::<EvidenceRecord>(approved_json)
                .unwrap()
                .approval,
            Some(approval)
        );
        for malformed in [
            serde_json::json!({"approver": "alice", "role": "human"}),
            serde_json::json!({"approver": "alice", "role": "Bad Role", "at": "2026-10-01T00:00:00Z"}),
            serde_json::json!({"approver": "alice", "role": "human", "at": "not-a-time"}),
            serde_json::json!({"approver": 7, "role": "human", "at": "2026-10-01T00:00:00Z"}),
        ] {
            let mut candidate = legacy.clone();
            candidate["approval"] = malformed;
            serde_json::from_value::<EvidenceRecord>(candidate).unwrap_err();
        }
    }

    #[test]
    fn evidence_record_with_no_native_fields_deserializes_to_defaults() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
        });
        let record: EvidenceRecord = serde_json::from_value(json).expect(
            "a pre-s15 EvidenceRecord with none of the five native fields must still deserialize",
        );
        assert!(record.project_id.is_none());
        assert!(record.lifecycle.is_none());
        assert!(record.flagged.is_none());
        assert!(record.evidence_sha.is_none());
        assert!(record.run_seq.is_none());
        assert!(record.surface_ref.is_empty());
    }

    #[test]
    fn evidence_record_with_present_but_garbage_flagged_fails_to_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
            "flagged": {"not_a_valid_flagged_shape": true},
        });
        assert!(
            serde_json::from_value::<EvidenceRecord>(json).is_err(),
            "a present-but-malformed `flagged` must fail deserialize, never silently default to absent"
        );
    }

    #[test]
    fn evidence_record_with_an_explicit_null_native_field_fails_to_deserialize() {
        // A present `null` is present-but-malformed, NOT absent: it must
        // fail the record, never silently read as the absent default —
        // otherwise `"flagged": null` would be a silent flag-clear that
        // dodges the human-only ratchet (design D9 / R3).
        let at = serde_json::to_value(Utc::now()).unwrap();
        for field in ["lifecycle", "flagged", "evidence_sha", "run_seq"] {
            let mut obj = serde_json::json!({
                "schema": 1,
                "kind": "evidence",
                "at": at,
                "actor": {"agent_id": "codex-cli", "role": "implementer"},
                "verdict": "faithful",
            });
            obj[field] = serde_json::Value::Null;
            assert!(
                serde_json::from_value::<EvidenceRecord>(obj).is_err(),
                "a present `{field}: null` must fail deserialize, never collapse to the absent default"
            );
        }
    }

    #[test]
    fn proof_levels_are_the_closed_ordered_set_package_stack_live() {
        assert!(ProofLevel::Package < ProofLevel::Stack && ProofLevel::Stack < ProofLevel::Live);
        assert_eq!(ProofLevel::DEFAULT, ProofLevel::Package);
        assert_eq!(ProofLevel::allowed(), "package|stack|live");
        for level in ProofLevel::ALL {
            assert_eq!(ProofLevel::parse(level.as_str()), Some(level));
        }
        for outside in ["bogus", "Live", "", "live "] {
            assert_eq!(ProofLevel::parse(outside), None, "{outside:?}");
        }
    }

    #[test]
    fn a_record_without_proof_reads_as_package_and_stays_byte_identical() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
        });
        let record: EvidenceRecord = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(record.proof_level(), ProofLevel::Package);
        assert_eq!(serde_json::to_value(&record).unwrap(), json);

        let live = record.with_proof(ProofLevel::Live, Some("gift-amd64b".to_string()));
        let written = serde_json::to_value(&live).unwrap();
        assert_eq!(written["proof"], "live");
        assert_eq!(written["environment"], "gift-amd64b");
        let back: EvidenceRecord = serde_json::from_value(written).unwrap();
        assert_eq!(back, live);
    }

    #[test]
    fn a_record_with_a_proof_outside_the_set_fails_to_deserialize() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let json = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "verdict": "faithful",
            "proof": "sometimes",
        });
        serde_json::from_value::<EvidenceRecord>(json).unwrap_err();
    }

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
