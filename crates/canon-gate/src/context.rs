//! The gate-context seam (design decisions 1/9). [`GateCtx`] names every
//! rebindable root a check reads — the direct Rust port of
//! `tools/parity.py`'s `GateCtx` frozen dataclass
//! (the donor parity-harness audit's fixtures-selftest notes §3.1:
//! "the direct architectural ancestor of canon's own testing
//! requirement ... every `canon-gate`/`canon-check` crate needs an
//! equivalent typed 'roots' struct with a real-repo constructor and a
//! fixture-dir constructor"). [`GateContext`] is the LOADED bundle
//! (resolved policy + evidence corpus) every S5 wave-2 [`GateCheck`]
//! consumes — the shared input coverage/verdict-ledger/staleness/
//! trust-ladder/checkbox-grammar checks build against.
//!
//! This module implements ONLY the loading seam (task 1.1's "Scaffold
//! `crates/canon-gate` consuming canon-model's ... types and
//! canon-store's git-tier adapter"). No [`GateCheck`] implementation
//! lives here — the static coverage check (task 1.2), the dynamic
//! verdict-ledger check (task 1.3), staleness (task 1.7), and `canon
//! gate check`'s dispatcher (task 1.9) are S5 wave-2.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use canon_model::{
    validate_evidence_batch, Change, Divergence, EvidenceRecord, EvidenceViolation, Finding,
    ProjectId, RecordKind, Review, Scenario, ScenarioId, Subject,
};
use canon_policy::SchemaRegistry;
use canon_store::snapshot::Snapshot;
use canon_store::storage::LEDGER_ROOT;
use canon_store::tier::StoreError;
use chrono::{DateTime, Utc};

use crate::derived::Derived;
use crate::lint::{At, Level, Outcome, RuleId, Settings};
use crate::policy::PolicyResolution;
use crate::review_gate::JudgeBriefReview;
use crate::Violation;

/// Rebindable roots every S5 wave-2 check reads through — the direct
/// Rust port of `tools/parity.py`'s `GateCtx` (module doc). Two
/// constructors, [`GateCtx::from_repo`]/[`GateCtx::from_fixture`], so
/// a production `canon gate check` run and a fixture-corpus `canon
/// gate selftest` run (S5 wave-2) share every downstream line — no
/// check function branches on which one built its `ctx`
/// (fixtures-selftest.md §3.1's own stated discipline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateCtx {
    /// The repo root `policy.yaml` resolves against
    /// ([`PolicyResolution::resolve`]).
    pub repo: PathBuf,
    /// The [`canon_store::git_tier::GitTier`] root evidence records are read from.
    pub ledger_root: PathBuf,
}

impl GateCtx {
    /// Production binding: `repo` itself, with the ledger at the fixed
    /// [`LEDGER_ROOT`] under it. Nothing in `canon.yaml` moves it.
    pub fn from_repo(repo: impl Into<PathBuf>) -> Self {
        let repo = repo.into();
        let ledger_root = repo.join(LEDGER_ROOT);
        Self { repo, ledger_root }
    }

    /// Fixture binding: every root under one fixture directory
    /// (fixtures-selftest.md §3.1's `fixture_ctx(fx)` — "binds EVERY
    /// `GateCtx` field into one fixture directory"), the identical
    /// layout [`GateCtx::from_repo`] uses.
    pub fn from_fixture(fixture_dir: impl Into<PathBuf>) -> Self {
        Self::from_repo(fixture_dir)
    }
}

/// When the scenarios of a repository were written.
pub type ScenarioTimes = BTreeMap<(ProjectId, ScenarioId), DateTime<Utc>>;

/// Reads [`ScenarioTimes`] ([`GateContext::scenario_written`]); a scenario whose file does not say is not in it.
pub type ScenarioWritten = fn(&GateContext) -> ScenarioTimes;

/// Every piece an S5 wave-2 [`GateCheck`] needs, loaded once per gate
/// run.
/// `evidence` is every well-formed [`EvidenceRecord`]
/// [`GateCtx::ledger_root`]'s [`canon_store::git_tier::GitTier`] holds; `violations` is
/// everything the tier's own layout check or
/// [`canon_model::validate_evidence_batch`] rejected along the way —
/// §7's "malformed evidence is no evidence": skipped, counted, never a
/// crash and never silently dropped. `now` is the gate authority's
/// ONE injected clock reading (s21 `deterministic-gate-clock` D6):
/// every [`GateCheck`] that needs "the current instant" (staleness/
/// release-trust age checks, any time-bearing CEL `age_days(...)`
/// policy predicate) reads THIS field — never `Utc::now()` internally
/// — so every check in one gate run agrees on the identical instant.
#[derive(Debug)]
pub struct GateContext {
    pub ctx: GateCtx,
    pub policy: PolicyResolution,
    /// DECLARED evidence only: every well-formed record that is not an
    /// audit. Every declared fold (`crate::latest_verdicts`, coverage,
    /// staleness, risk, trust, the task flip) reads this, so an audit can
    /// never become a scenario's latest declared verdict.
    pub evidence: Vec<EvidenceRecord>,
    /// AUDITED outcomes (0.15 D3): every well-formed record carrying
    /// `audit` (`canon evidence audit`), split out of
    /// `evidence` at load. Read by `crate::audit` only.
    pub audits: Vec<EvidenceRecord>,
    /// The spec corpus `canon inventory sync` materializes — the
    /// enumeration side of a coverage question `evidence` structurally
    /// cannot answer. Grouping evidence can only ever surface artifacts
    /// that already HAVE evidence (`crate::coverage`'s own interface-gap
    /// note); a scenario nobody has attested to appears in no group, so
    /// the corpus itself has to be in the context for
    /// [`crate::spec_coverage`] to left-join against it. A scenario whose
    /// latest generation is a tombstone (`Scenario::removed`: no feature
    /// file declares it any more) is absent, every generation of it
    /// ([`without_removed`]).
    pub scenarios: Vec<Scenario>,
    /// How a blocker of a brief review closed `fixed` is judged ([`crate::review_gate::FixedBlocker::waits`]): the brief, its
    /// author records and the change's ship history are read by canon-cli, which sets this after [`GateContext::load`].
    /// `None` (a context nobody set it on) keeps the evidence rule for every blocker, the stricter one.
    pub judge_brief_review: Option<JudgeBriefReview>,
    /// When each scenario was written, by the provenance line of its `.feature` file, which canon-cli reads; set as
    /// [`Self::judge_brief_review`] is, and asked at most once. The scenario index is no answer: it is built again on every machine.
    pub scenario_written: Option<ScenarioWritten>,
    /// The `(project_id, scenario_id)` of every scenario whose latest generation is a tombstone: the keys
    /// [`without_removed`] dropped from [`GateContext::scenarios`], kept so a reader can tell "a scenario
    /// a feature file used to declare" from "nothing is known about it", including when the corpus is empty
    /// because the last `.feature` file was deleted. Filled once by [`GateContext::load`] from the same read
    /// as `scenarios`; a caller that rewrites `scenarios` must rewrite this set with it. Not a derived value
    /// (`invalidate_derived` leaves it alone).
    pub tombstoned_scenarios: BTreeSet<(canon_model::ProjectId, canon_model::ScenarioId)>,
    /// Every `change_state` record, unfolded (0.42): a human's decisions to defer, drop or reopen a change.
    pub change_states: Vec<canon_model::ChangeState>,
    /// Every `scenario_state` record, unfolded (#219/#285): a human's decisions retiring or superseding scenarios.
    pub scenario_states: Vec<canon_model::ScenarioState>,
    /// What the closed changes take out of the requirements ([`crate::set_aside`]). `closed` is filled by
    /// [`GateContext::load`]; the caller that reads the `.feature` files and git fills the scenario part
    /// and calls [`GateContext::invalidate_derived`].
    pub set_aside: crate::set_aside::SetAside,
    /// Divergence lifecycle events, unfolded. `crate::spec_coverage`
    /// folds them through `canon_model::fold` rather than reading
    /// `status` off individual rows, so the gate and
    /// `canon divergences list` cannot disagree about which scenarios
    /// are open.
    pub divergences: Vec<Divergence>,
    /// Subjects, for the scope of the rules about scenarios. Loaded
    /// HERE rather than read by the check, because this struct is the
    /// documented "loaded once per gate run" seam and a check that
    /// opened its own tier would fork that contract.
    pub subjects: Vec<Subject>,
    /// Changes, unfolded, for the change side of the subject ↔ change
    /// join (0.18 D4, [`crate::spec_coverage::subject_change_ids`]): a
    /// change lists every subject it belongs to in `subject_ids`, and
    /// each subject lists it in `change_ids`; readers take both. Read
    /// problems land in `corpus_violations`.
    pub changes: Vec<Change>,
    /// Review attestations and code-review findings, read for
    /// `review-missing` (issue #2) the same way and for the
    /// same reason as the three corpus kinds above: loaded once here,
    /// unfolded, with read problems in `corpus_violations`.
    pub reviews: Vec<Review>,
    pub findings: Vec<Finding>,
    pub strategy_items: Vec<canon_model::StrategyItem>,
    /// Complete CI test runs recorded against repository commits (0.74), unfolded.
    pub ci_runs: Vec<canon_model::CiRunRecord>,
    /// The operation id of every migration record (`preservation_event`), which is all of one that an approval is compared
    /// with: the record itself is not held. Read by [`Self::load_to_judge`] only; empty after [`Self::load`].
    pub promoted_operations: BTreeSet<String>,
    /// The read problems of the ledger's own records. The archive's and the overlays' are
    /// [`GateContext::deferred_violations`]: what reports or fails on every problem reads
    /// [`GateContext::every_violation`].
    pub violations: Vec<EvidenceViolation>,
    /// Read problems from the corpus kinds above, each tagged with the
    /// kind it was read as, kept OUT of `violations` deliberately.
    /// [`crate::ledger`]'s `LedgerCheck` maps every `violations` entry to
    /// [`crate::FailureClass::MalformedEvidence`] and is
    /// unconditionally in `crate::dispatch::check_set`, so folding
    /// these in would turn a green repo red on upgrade with no policy
    /// change — the opposite of the rules about scenarios being opt-in. Only an
    /// opted-in rule reads this: [`crate::review_gate`] blocks on the
    /// `Finding` entries when `open-blocker` is set,
    /// because a finding it cannot read might be an open blocker, and
    /// [`crate::spec_coverage::SpecCoverageCheck`] names the layout violations
    /// (a file not named by what its body computes) once a rule judges the corpus.
    pub corpus_violations: Vec<(RecordKind, EvidenceViolation)>,
    /// The blocking read problems (`old-layout`, `record-digest-mismatch`, `record-malformed`) of the committed `Review`
    /// and `Finding` records, each tagged with its kind (0.61). Every one is also in `violations`, which the full gate
    /// reports; the ship guard's `review-round-cap` judgement ([`crate::review_round_cap::change_violations`]) does not
    /// read `violations`, so it reads them here: review rounds are never judged on a tampered or misnamed history.
    pub review_record_violations: Vec<(RecordKind, EvidenceViolation)>,
    /// The git tree id of the code as it stands now (0.28 D7b, computed by
    /// the caller: `canon_cli::git_rev::code_tree`), when the caller knows
    /// it. A check that compares a record to "current code" compares this
    /// with the record's own `code_tree`, never commit shas. `None` after
    /// [`Self::load`]: the loader does not run git.
    pub code_tree: Option<String>,
    /// What this context derives from the corpus above, computed once per
    /// command ([`crate::derived`]). After changing a corpus vector, call
    /// [`GateContext::invalidate_derived`].
    pub derived: Derived,
    /// What a lint rule judged more leniently than the policy in force says, by rule and what it judged
    /// ([`GateContext::lint`]). A set: a rule asked twice about one record passed over it once.
    pub(crate) softened: Mutex<BTreeSet<(RuleId, String)>>,
    pub now: DateTime<Utc>,
}

impl GateContext {
    /// Load everything an S5 wave-2 check needs: resolve `policy.yaml`
    /// ([`PolicyResolution::resolve`]) and read the evidence corpus
    /// plus the three spec-corpus kinds
    /// ([`GateContext::scenarios`]/[`GateContext::divergences`]/
    /// [`GateContext::subjects`]) off `ctx.ledger_root`'s [`canon_store::git_tier::GitTier`]
    /// (canon-store, S2). Fails only on a [`StoreError`] the tier
    /// itself cannot recover from (e.g. an unreadable ledger root) —
    /// per-record malformed content is never an `Err` here, it lands
    /// in `violations` (module doc). `now` is REQUIRED, never
    /// defaulted to the live clock (s21 `deterministic-gate-clock`):
    /// the CLI dispatch boundary (`canon-cli/src/gate/check.rs`) is the ONE
    /// place `Utc::now()` is ever called for a gate run, exactly once,
    /// and threads the result in here.
    ///
    /// The three corpus reads are UNCONDITIONAL — not gated on
    /// a rule about scenarios being set. That is deliberate and is the
    /// same property `risk_routing` already documents
    /// (`crate::coverage`: "A policy diff alone ... tightens coverage
    /// for every existing artifact with zero corpus edits"): adding the
    /// policy section must be sufficient by itself, with no second
    /// switch and no corpus edit. Their read problems land in
    /// [`GateContext::corpus_violations`], never `violations`, so the
    /// widened read cannot change any existing check's verdict.
    pub fn load(
        ctx: GateCtx,
        registry: &SchemaRegistry,
        now: DateTime<Utc>,
    ) -> Result<Self, GateContextError> {
        let records = Snapshot::new(&ctx.ledger_root);
        Self::load_over(ctx, records, registry, now)
    }

    /// [`Self::load`] over `records`, a snapshot of `ctx.ledger_root` the caller already read from: a kind it asked for
    /// is not walked again.
    pub fn load_over(
        ctx: GateCtx,
        records: Snapshot,
        registry: &SchemaRegistry,
        now: DateTime<Utc>,
    ) -> Result<Self, GateContextError> {
        Self::read(ctx, records, registry, now, Judged::No)
    }

    /// [`Self::load`] with the migration records (`preservation_event`), the events of works (`work_event`) and the lines about
    /// items (`item_event`) too, for what judges every record of the ledger: `canon gate check` and `canon artifacts prune`. No
    /// other command's answer depends on one through this context; the first can be the largest records a repository holds and
    /// the second the most. So no other load opens one:
    /// [`GateContext::promoted_operations`] is then empty and nothing is said of a damaged one (#374). Here each is read,
    /// judged and dropped. A context so loaded also holds the archived evidence in one form, the
    /// typed records, and none of its files as read ([`crate::history`]).
    pub fn load_to_judge(
        ctx: GateCtx,
        registry: &SchemaRegistry,
        now: DateTime<Utc>,
    ) -> Result<Self, GateContextError> {
        let records = Snapshot::new(&ctx.ledger_root);
        Self::read(ctx, records, registry, now, Judged::Every)
    }

    /// [`Self::load_to_judge`] for a check of some changes: `records` is a snapshot of `ctx.ledger_root` that holds of each kind
    /// the records those turn on and every file that does not read, and `promoted` is what
    /// [`GateContext::promoted_operations`] would be read to.
    pub fn load_to_judge_over(
        ctx: GateCtx,
        records: Snapshot,
        promoted: BTreeSet<String>,
        registry: &SchemaRegistry,
        now: DateTime<Utc>,
    ) -> Result<Self, GateContextError> {
        Self::read(ctx, records, registry, now, Judged::Over(promoted))
    }

    fn read(
        ctx: GateCtx,
        records: Snapshot,
        registry: &SchemaRegistry,
        now: DateTime<Utc>,
        judged: Judged,
    ) -> Result<Self, GateContextError> {
        let policy = PolicyResolution::resolve(&ctx.repo, registry);

        let read = records.ledger(RecordKind::Evidence)?;
        let (accepted, validation_violations) = validate_evidence_batch(&read.records);
        let (audits, evidence): (Vec<EvidenceRecord>, Vec<EvidenceRecord>) =
            accepted.into_iter().partition(EvidenceRecord::is_audit);

        let mut violations = read.violations.clone();
        violations.extend(validation_violations);

        let mut corpus_violations = Vec::new();
        let (scenarios, tombstoned_scenarios) = without_removed(read_corpus_kind(
            &records,
            RecordKind::Scenario,
            &mut corpus_violations,
        )?);
        let divergences =
            read_corpus_kind(&records, RecordKind::Divergence, &mut corpus_violations)?;
        let subjects = read_corpus_kind(&records, RecordKind::Subject, &mut corpus_violations)?;
        let changes = read_corpus_kind(&records, RecordKind::Change, &mut corpus_violations)?;
        let reviews = read_corpus_kind(&records, RecordKind::Review, &mut corpus_violations)?;
        let findings = read_corpus_kind(&records, RecordKind::Finding, &mut corpus_violations)?;
        let change_states: Vec<canon_model::ChangeState> =
            read_corpus_kind(&records, RecordKind::ChangeState, &mut corpus_violations)?;
        let scenario_states: Vec<canon_model::ScenarioState> =
            read_corpus_kind(&records, RecordKind::ScenarioState, &mut corpus_violations)?;
        let strategy_items: Vec<canon_model::StrategyItem> =
            read_corpus_kind(&records, RecordKind::StrategyItem, &mut corpus_violations)?;
        let ci_runs: Vec<canon_model::CiRunRecord> =
            read_corpus_kind(&records, RecordKind::CiRun, &mut corpus_violations)?;
        let judges = !matches!(judged, Judged::No);
        let promoted_operations = match judged {
            Judged::No => BTreeSet::new(),
            Judged::Every => read_promoted_operations(&records, &mut corpus_violations)?,
            Judged::Over(promoted) => {
                let kind = RecordKind::PreservationEvent;
                let unreadable = records.ledger_unreadable(kind)?;
                corpus_violations.extend(unreadable.iter().map(|v| (kind, v.clone())));
                promoted
            }
        };
        let set_aside = crate::set_aside::SetAside::from_states(&change_states);

        // A file named by the 0.29 rule or failing 0.58a strict envelope/digest checks is
        // reported whatever kind it is (F1/F2): never silently skipped.
        violations.extend(records.ledger_tier().legacy_kind_dir_violations()?);
        let (blocking_corpus, corpus_violations): (Vec<_>, Vec<_>) =
            corpus_violations.into_iter().partition(|(_, violation)| {
                matches!(
                    violation.class,
                    canon_model::FailureClass::OldLayout
                        | canon_model::FailureClass::RecordDigestMismatch
                        | canon_model::FailureClass::RecordMalformed
                )
            });
        let review_record_violations: Vec<(RecordKind, EvidenceViolation)> = blocking_corpus
            .iter()
            .filter(|(kind, _)| matches!(kind, RecordKind::Review | RecordKind::Finding))
            .cloned()
            .collect();
        violations.extend(blocking_corpus.into_iter().map(|(_, violation)| violation));

        // 0.58a F1: also verify the remaining closed-kind dirs of the ledger. The archive and the overlays wait for
        // a reader ([`GateContext::deferred_violations`]).
        let extra = [
            RecordKind::Task,
            RecordKind::Run,
            RecordKind::Trajectory,
            RecordKind::WorkflowEvent,
            RecordKind::FindingSettlement,
        ]
        .into_iter()
        .filter_map(|kind| records.ledger(kind).ok())
        .map(|read| read.violations.as_slice());
        let beside = if judges {
            vec![
                records.ledger_unreadable(RecordKind::WorkEvent)?,
                records.ledger_unreadable(RecordKind::ItemEvent)?,
                records.ledger_unreadable(RecordKind::DirectiveEvent)?,
                records.ledger_unreadable(RecordKind::MilestoneEvent)?,
            ]
        } else {
            Vec::new()
        };
        violations.extend(
            extra
                .chain(beside)
                .flatten()
                .filter(|v| {
                    matches!(
                        v.class,
                        canon_model::FailureClass::RecordDigestMismatch
                            | canon_model::FailureClass::RecordMalformed
                            | canon_model::FailureClass::OldLayout
                    )
                })
                .cloned(),
        );
        Ok(Self {
            ctx,
            policy,
            evidence,
            audits,
            scenarios,
            tombstoned_scenarios,
            change_states,
            scenario_states,
            set_aside,
            judge_brief_review: None,
            scenario_written: None,
            divergences,
            subjects,
            changes,
            reviews,
            findings,
            strategy_items,
            ci_runs,
            promoted_operations,
            violations,
            corpus_violations,
            review_record_violations,
            code_tree: None,
            derived: Derived::over(records, judges),
            softened: Mutex::default(),
            now,
        })
    }

    /// The level at which `rule` is broken for `subject`, written at `at`; `None` where it is not
    /// ([`crate::LintPolicy::judge`]). `at` is asked only where the time can matter. A subject judged more leniently because it
    /// is older than an approval is counted in [`Self::softened`].
    pub fn lint(
        &self,
        rule: RuleId,
        at: impl FnOnce() -> At,
        subject: &str,
        breaks: impl Fn(&Settings) -> bool,
    ) -> Option<Level> {
        let lint = &self.policy.lint;
        let Outcome::Broken(now) = lint.judge(rule, At::Now, &breaks) else {
            return None;
        };
        if lint.asks_every_record_alike(rule) {
            return Some(now);
        }
        // `Clear` cannot come of a rule that is broken now.
        let level = match lint.judge(rule, at(), breaks) {
            Outcome::Broken(level) => Some(level),
            Outcome::Spared | Outcome::Clear => None,
        };
        if level != Some(now) {
            self.pass_over(rule, subject);
        }
        level
    }

    /// Count `subject` in [`Self::softened`]: `rule` judged it more leniently than the policy in force says.
    pub(crate) fn pass_over(&self, rule: RuleId, subject: &str) {
        self.softened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((rule, subject.to_string()));
    }

    /// How many earlier records among those `ours` takes each rule judged more leniently than the policy in force says, by the
    /// rules asked so far.
    pub fn softened(&self, ours: impl Fn(&str) -> bool) -> BTreeMap<RuleId, usize> {
        let mut counts = BTreeMap::new();
        for (rule, _) in self
            .softened
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(_, subject)| ours(subject))
        {
            *counts.entry(*rule).or_insert(0) += 1;
        }
        counts
    }

    /// Whether `(project, scenario)` has a committed `scenario_state` (`retired` or `superseded`).
    pub fn is_scenario_closed(
        &self,
        project: &canon_model::ProjectId,
        scenario: &canon_model::ScenarioId,
    ) -> bool {
        self.scenario_states
            .iter()
            .any(|s| &s.project_id == project && &s.scenario_id == scenario)
    }
}

/// What [`GateContext::read`] reads beside the corpus.
enum Judged {
    /// [`GateContext::load`]: nothing.
    No,
    /// [`GateContext::load_to_judge`]
    Every,
    /// [`GateContext::load_to_judge_over`], with the promoted operations.
    Over(BTreeSet<String>),
}

/// Read one spec-corpus kind off the ledger side of `records`, deserializing each row into
/// `T`. A row that fails to deserialize is recorded in
/// `corpus_violations` and SKIPPED — never an `Err`, mirroring
/// `validate_evidence_batch`'s "malformed evidence is no evidence"
/// discipline for the evidence corpus. canon-model ships no
/// `validate_<kind>_batch` analog (`validate_evidence_batch` is the only
/// one), so this is deserialization plus the tier's own layout check,
/// not a semantic validation pass.
fn read_corpus_kind<T: serde::de::DeserializeOwned>(
    records: &Snapshot,
    kind: RecordKind,
    corpus_violations: &mut Vec<(RecordKind, EvidenceViolation)>,
) -> Result<Vec<T>, GateContextError> {
    let read = records.ledger(kind)?;
    corpus_violations.extend(
        read.violations
            .iter()
            .map(|violation| (kind, violation.clone())),
    );
    let mut out = Vec::with_capacity(read.records.len());
    for raw in &read.records {
        match T::deserialize(&raw.0) {
            Ok(record) => out.push(record),
            // `RawRecord` is a bare body with no path, so the subject is
            // the kind itself. The tier's own `validate_body` already
            // deserialized this row into the same type and refused it
            // against its file, so this arm is a backstop only.
            Err(e) => corpus_violations.push((kind, not_deserialized(kind, &e))),
        }
    }
    Ok(out)
}

/// The violation of a row of `kind` that does not deserialize into its record type.
fn not_deserialized(kind: RecordKind, error: &serde_json::Error) -> EvidenceViolation {
    EvidenceViolation::new(
        canon_model::FailureClass::Malformed,
        kind.as_str(),
        format!("{} row does not deserialize: {error}", kind.as_str()),
    )
}

/// [`GateContext::promoted_operations`], its read problems recorded as [`read_corpus_kind`] records them. Each record is
/// judged and dropped, and a sound one without its body being built: they can be the largest a repository holds.
fn read_promoted_operations(
    records: &Snapshot,
    corpus_violations: &mut Vec<(RecordKind, EvidenceViolation)>,
) -> Result<BTreeSet<String>, GateContextError> {
    let kind = RecordKind::PreservationEvent;
    let mut operations = BTreeSet::new();
    let mut undeserialized = Vec::new();
    let unreadable = records
        .ledger_tier()
        .preservation_events(|event| match event {
            Ok(event) => {
                operations.insert(event.operation_id);
            }
            Err(e) => undeserialized.push(not_deserialized(kind, &e)),
        })?;
    corpus_violations.extend(
        unreadable
            .into_iter()
            .chain(undeserialized)
            .map(|violation| (kind, violation)),
    );
    Ok(operations)
}

/// `scenarios` minus every generation of each scenario whose LATEST
/// generation is a tombstone — the record `canon inventory sync` appends
/// with `removed: true` once no `.feature` file declares the scenario.
/// Dropping the whole key, not only the tombstone row, matters: the
/// fold every reader runs ([`crate::spec_coverage::latest_by_key`])
/// would otherwise hand back the generation before it and grade a
/// deleted scenario as present. A re-added scenario's live generation
/// supersedes its tombstone, so it is kept again. The second value is the set of keys dropped.
fn without_removed(
    scenarios: Vec<Scenario>,
) -> (
    Vec<Scenario>,
    BTreeSet<(canon_model::ProjectId, canon_model::ScenarioId)>,
) {
    let key = |s: &Scenario| (s.project_id.clone(), s.scenario_id.clone());
    let removed: BTreeSet<_> = crate::spec_coverage::latest_by_key(&scenarios, key)
        .into_iter()
        .filter(|s| s.removed)
        .map(key)
        .collect();
    let kept = scenarios
        .into_iter()
        .filter(|s| !removed.contains(&key(s)))
        .collect();
    (kept, removed)
}

#[derive(Debug, thiserror::Error)]
pub enum GateContextError {
    #[error("canon-store: {0}")]
    Store(#[from] StoreError),
}

/// One S5 wave-2 check (static coverage/D3a, dynamic verdict-ledger/
/// D3b, staleness, trust-ladder promotion enforcement, the flag
/// ratchet, checkbox-grammar's evidence gate, …) — a pure function
/// over a loaded [`GateContext`], producing zero or more
/// [`Violation`]s. `canon gate check` (task 1.9) runs every registered
/// `GateCheck` over one production [`GateContext`] and flattens the
/// results; `canon selftest --suite trust-spine-gate` (task 5.2) runs the IDENTICAL trait
/// over a [`GateContext`] loaded from
/// [`GateCtx::from_fixture`] instead of a real repo — no separate
/// check path, matching [`GateCtx`]'s own two-constructor discipline.
///
/// Not implemented against here — S5 wave-2 supplies every concrete
/// `GateCheck` (module doc).
pub trait GateCheck: Send + Sync {
    /// A stable identity for this check (diagnostics, a future `--only
    /// <name>` filter) — distinct from any [`crate::FailureClass`]
    /// string; one check may emit several failure classes.
    fn name(&self) -> &'static str;

    /// Run this check over `ctx`, returning every violation found.
    /// Implementations MUST NOT panic on malformed/unexpected input —
    /// an unexpected shape is itself a violation to report (design
    /// §7), never a crash that takes down the whole gate run.
    fn run(&self, ctx: &GateContext) -> Vec<Violation>;
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use canon_store::git_tier::GitTier;
    use canon_store::tier::Tier as _;
    use tempfile::TempDir;

    use super::*;

    /// A named, fixed UTC constant (s21 design.md R5: never
    /// `Utc::now()` in a test call site of `GateContext::load`) — this
    /// module's tests never assert on time-bearing behavior, so any
    /// fixed instant is equally valid; what matters is that it is NOT
    /// the live clock.
    fn fixed_now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn from_repo_and_from_fixture_root_the_ledger_at_the_fixed_location() {
        let dir = TempDir::new().unwrap();
        let expected = dir.path().join(".canon").join("ledger");
        let from_repo = GateCtx::from_repo(dir.path());
        assert_eq!(from_repo.repo, dir.path());
        assert_eq!(from_repo.ledger_root, expected);
        assert_eq!(GateCtx::from_fixture(dir.path()).ledger_root, expected);
    }

    #[test]
    fn load_succeeds_over_an_empty_fixture_with_no_evidence_records() {
        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_fixture(dir.path());
        let registry = SchemaRegistry::load();

        let gate_context = GateContext::load(ctx, &registry, fixed_now())
            .expect("load over an empty fixture must succeed");
        assert!(gate_context.evidence.is_empty());
        assert!(gate_context.violations.is_empty());
        // policy.yaml is also absent from this fixture — resolve()
        // degrades to defaults + a diagnostic, never a load failure.
        assert!(!gate_context.policy.is_clean());
    }

    #[test]
    fn load_reads_a_real_evidence_record_written_through_git_tier() {
        use canon_model::{Actor, Envelope, EvidenceVerdict, RoleId};

        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_fixture(dir.path());
        let tier = GitTier::new(&ctx.ledger_root);

        let record = EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                chrono::Utc::now(),
                Actor::new("test-agent", RoleId::parse("implementer").unwrap()),
            ),
            None,
            Some(canon_model::ScenarioId::parse("cart.add.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        tier.write(&record)
            .expect("write one evidence record through GitTier");

        let registry = SchemaRegistry::load();
        let gate_context = GateContext::load(ctx, &registry, fixed_now())
            .expect("load over a fixture with one real record");
        assert_eq!(gate_context.evidence.len(), 1);
        assert!(gate_context.violations.is_empty());
        assert_eq!(
            gate_context.evidence[0].verification_verdict(),
            Some(EvidenceVerdict::Faithful)
        );
    }

    /// Plant `body` at the exact ledger path its own content resolves to,
    /// so only the body-schema gate can refuse it.
    fn plant(ledger_root: &Path, kind: RecordKind, body: &serde_json::Value) -> String {
        let relative = canon_store::partition::expected_relative_path(kind, body).unwrap();
        std::fs::create_dir_all(ledger_root.join(&relative).parent().unwrap()).unwrap();
        std::fs::write(
            ledger_root.join(&relative),
            serde_json::to_vec_pretty(body).unwrap(),
        )
        .unwrap();
        relative.display().to_string()
    }

    /// The read problems of the review kinds reach `corpus_violations`
    /// tagged with their kind and named by their file. A refused Finding
    /// is what `review_gate::malformed_findings` blocks on; a refused
    /// Review is simply absent, which leaves its scenario unreviewed —
    /// the review rule fails closed on it without any extra handling.
    #[test]
    fn load_tags_unreadable_review_and_finding_rows_with_kind_and_file() {
        use canon_model::{
            Actor, Envelope, ProjectId, ProvenanceRef, Review, RoleId, Scenario, ScenarioId,
            SpecDigest,
        };

        let dir = TempDir::new().unwrap();
        let ctx = GateCtx::from_fixture(dir.path());
        let finding_path = plant(
            &ctx.ledger_root,
            RecordKind::Finding,
            &serde_json::json!({
                "actor": { "agent_id": "reviewer-2", "role": "reviewer" },
                "at": "2026-10-08T17:56:58.886973Z",
                "change_id": "c-cart",
                "disposition": "fixed",
                "kind": "finding",
                "reviewer": "reviewer-2",
                "round": 1,
                "schema": 1,
                "seq": 1,
                "severity": "blocker",
                "summary": "fixed, but no commit names the fix"
            }),
        );
        let project = ProjectId::parse("root").unwrap();
        let scenario_id = ScenarioId::parse("cart.add.01").unwrap();
        let review = Review::new(
            Envelope::new(
                1,
                RecordKind::Review,
                fixed_now(),
                Actor::new("reviewer-2", RoleId::parse("reviewer").unwrap()),
            ),
            project.clone(),
            scenario_id.clone(),
            "reviewer-2",
            "pin-1",
            ProvenanceRef::OriginalSpecRef("spec".into()),
        );
        let mut review_body = serde_json::to_value(&review).unwrap();
        review_body["actor"]["role"] = serde_json::json!(7);
        let review_path = plant(&ctx.ledger_root, RecordKind::Review, &review_body);

        let mut gate_context =
            GateContext::load(ctx, &SchemaRegistry::load(), fixed_now()).unwrap();
        assert!(gate_context.findings.is_empty() && gate_context.reviews.is_empty());
        let tagged: Vec<(RecordKind, &str)> = gate_context
            .corpus_violations
            .iter()
            .map(|(kind, v)| (*kind, v.subject.as_str()))
            .collect();
        assert_eq!(
            tagged,
            vec![
                (RecordKind::Review, review_path.as_str()),
                (RecordKind::Finding, finding_path.as_str())
            ]
        );
        assert!(
            gate_context.violations.is_empty(),
            "review-corpus problems never reach the always-on ledger check"
        );

        gate_context.policy.lint =
            crate::lint::LintPolicy::always("{ rules: { open-blocker: error } }");
        let blocking = crate::review_gate::malformed_findings(&gate_context);
        assert_eq!(
            blocking
                .iter()
                .map(|v| (v.class, v.subject.as_str()))
                .collect::<Vec<_>>(),
            vec![(
                crate::FailureClass::MalformedEvidence,
                finding_path.as_str()
            )]
        );

        let scenario = Scenario::new(
            Envelope::new(
                1,
                RecordKind::Scenario,
                fixed_now(),
                Actor::new("canon", RoleId::parse("implementer").unwrap()),
            ),
            project,
            scenario_id,
            "t",
            "",
            SpecDigest::of(b"cart.add.01"),
        );
        let gap = crate::review_gate::review_gap(&gate_context, &scenario, true)
            .expect("an unreadable review is no review");
        assert_eq!(
            gap.violation.class,
            crate::FailureClass::UnreviewedPromotion
        );
        assert_eq!(gap.kind, crate::review_gate::ReviewGapKind::Missing);
    }
}
