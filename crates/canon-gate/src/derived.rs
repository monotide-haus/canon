//! What a [`GateContext`] derives from its corpus, computed once per command
//! (0.29 D2).
//!
//! [`GateContext::load`] reads each record kind once. Everything a rule
//! derives from a WHOLE kind (the latest generation of each scenario, review,
//! subject, change and finding; the indexes by subject, scenario and change;
//! the verdict ledger; the archive of superseded evidence; the staleness
//! result) lives here instead, behind a [`OnceLock`], and a per-item question
//! is a lookup into it. Before, each of those was refolded (every record
//! converted to JSON and hashed with SHA-256) once per subject or scenario that
//! asked.
//!
//! # Scale
//! With S subjects, Sc scenarios, C changes, R reviews, E evidence records and
//! A archived records, every fold below is built once: O(Sc + R + E + A) hashes
//! and a few hash maps, held for the command. A per-scenario question reads
//! only that scenario's own rows (about E/Sc evidence records, R/Sc reviews).
//!
//! # Indexes, not references
//! Each structure stores positions in the context's own vectors and the
//! accessors hand out `&'ctx T` borrowed from them, so nothing here is
//! self-referential and nothing is cloned.
//!
//! # Mutating a context
//! The corpus vectors on [`GateContext`] are `pub`. Code that changes one
//! after a derived value was read (a command that grades "the corpus with
//! this record added") MUST call [`GateContext::invalidate_derived`] after the
//! change, or later reads answer for the old corpus. The records as the disk
//! holds them ([`GateContext::records`]) derive from no corpus vector and
//! outlive that call: a context shows one state of the disk, and code that has
//! to see a later write loads another context.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use canon_model::{
    ChangeId, DivergenceStatus, EvidenceJudgmentKind, EvidenceRecord, EvidenceViolation, ProjectId,
    RecordKind, ScenarioId, SubjectId,
};
use canon_store::fold::fold_latest_by_key;
use canon_store::snapshot::Snapshot;
use chrono::{DateTime, Utc};

use crate::context::GateContext;
use crate::failure_class::Violation;
use crate::ledger::{CellKey, LedgerEntry};
use crate::review_gate::BriefReview;

/// The three values the store's supersession rule orders a record by: its
/// `at`, its envelope `schema`, and the digest of its JSON body (module doc of
/// [`canon_store::fold`]).
#[derive(Debug)]
pub(crate) struct Stamp {
    at: DateTime<Utc>,
    schema: u32,
    pub(crate) digest: String,
}

thread_local! {
    static STAMPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many records this thread has turned to JSON and hashed to order them ([`Stamp`]). It is most of what deriving from
/// a whole kind costs, so the tests that hold a command to deriving once read it here instead of a clock.
pub fn records_stamped() -> usize {
    STAMPED.get()
}

impl Stamp {
    /// `None` for a record that does not serialize to an object carrying a
    /// parseable `at`: such a record joins no fold, as before.
    pub(crate) fn of<T: serde::Serialize>(record: &T) -> Option<Self> {
        STAMPED.set(STAMPED.get() + 1);
        let body = serde_json::to_value(record).ok()?;
        let at = body.get("at")?.as_str()?.parse::<DateTime<Utc>>().ok()?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "schema is a u32 on every well-formed record; wrapping keeps the prior behaviour for malformed ones"
        )]
        let schema = body
            .get("schema")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1) as u32;
        let digest = canon_store::partition::content_digest(&body);
        Some(Self { at, schema, digest })
    }
}

/// [`Stamp::of`] for every record, positionally.
pub(crate) fn stamps_of<T: serde::Serialize>(records: &[T]) -> Vec<Option<Stamp>> {
    records.iter().map(Stamp::of).collect()
}

/// The positions, among `candidates`, of the latest record per `key`, in key
/// order: the one fold ([`fold_latest_by_key`]) over precomputed `stamps`.
pub(crate) fn latest_of<K: Ord>(
    stamps: &[Option<Stamp>],
    candidates: impl IntoIterator<Item = usize>,
    key: impl Fn(usize) -> K,
) -> Vec<usize> {
    let rows = candidates
        .into_iter()
        .filter_map(|i| stamps.get(i)?.as_ref().map(|stamp| (i, stamp)));
    fold_latest_by_key(
        rows,
        |&(i, _)| key(i),
        |&(_, stamp)| stamp.at,
        |&(_, stamp)| stamp.schema,
        |&(_, stamp)| stamp.digest.as_str(),
    )
    .into_values()
    .map(|(i, _)| i)
    .collect()
}

/// The latest generation of every scenario, and how to find one.
#[derive(Debug)]
pub(crate) struct ScenarioFold {
    /// Positions in `ctx.scenarios` of the scenarios still required, ordered by `(project_id, scenario_id)`:
    /// the latest generation of each, without the ones a closed change set aside (0.42).
    pub(crate) latest: Vec<usize>,
    /// Every latest generation, set aside or not.
    pub(crate) all: Vec<usize>,
    /// The required positions grouped by the subject the latest generation names,
    /// each group in `latest` order.
    pub(crate) by_subject: HashMap<SubjectId, Vec<usize>>,
    /// Every latest generation by key, set aside or not.
    pub(crate) by_key: HashMap<(ProjectId, ScenarioId), usize>,
}

impl ScenarioFold {
    fn build(ctx: &GateContext) -> Self {
        let stamps = stamps_of(&ctx.scenarios);
        let all = latest_of(&stamps, 0..ctx.scenarios.len(), |i| {
            (
                ctx.scenarios[i].project_id.clone(),
                ctx.scenarios[i].scenario_id.clone(),
            )
        });
        let mut latest = Vec::with_capacity(all.len());
        let mut by_subject: HashMap<SubjectId, Vec<usize>> = HashMap::new();
        let mut by_key = HashMap::with_capacity(all.len());
        for &i in &all {
            let scenario = &ctx.scenarios[i];
            by_key.insert(
                (scenario.project_id.clone(), scenario.scenario_id.clone()),
                i,
            );
            if ctx
                .set_aside
                .is_set_aside(&scenario.project_id, &scenario.scenario_id)
                || ctx.is_scenario_closed(&scenario.project_id, &scenario.scenario_id)
            {
                continue;
            }
            latest.push(i);
            if let Some(subject_id) = &scenario.subject_id {
                by_subject.entry(subject_id.clone()).or_default().push(i);
            }
        }
        Self {
            latest,
            all,
            by_subject,
            by_key,
        }
    }
}

/// The latest generation of every change, and the changes that name a subject.
#[derive(Debug)]
pub(crate) struct ChangeFold {
    /// Positions in `ctx.changes`, ordered by `change_id`.
    pub(crate) latest: Vec<usize>,
    /// For each subject, the latest changes whose `subject_ids` name it, in
    /// `latest` order.
    pub(crate) naming: HashMap<SubjectId, Vec<usize>>,
}

impl ChangeFold {
    fn build(ctx: &GateContext) -> Self {
        let stamps = stamps_of(&ctx.changes);
        let latest = latest_of(&stamps, 0..ctx.changes.len(), |i| {
            ctx.changes[i].change_id.as_str().to_string()
        });
        let mut naming: HashMap<SubjectId, Vec<usize>> = HashMap::new();
        for &i in &latest {
            for subject_id in &ctx.changes[i].subject_ids {
                let named = naming.entry(subject_id.clone()).or_default();
                if named.last() != Some(&i) {
                    named.push(i);
                }
            }
        }
        Self { latest, naming }
    }
}

/// The latest review per reviewer of each scenario, and the corpus-wide
/// in-effect set.
#[derive(Debug)]
pub(crate) struct ReviewFold {
    /// Per `(project_id, scenario_id)`: positions in `ctx.reviews` of the
    /// latest review of each reviewer, in reviewer order.
    pub(crate) by_scenario: HashMap<(ProjectId, ScenarioId), Vec<usize>>,
    /// The latest review per `(project_id, scenario_id, change_id, plan or not, reviewer)`,
    /// in key order. A plan review (0.46) and a chore's change-level review of the same reviewer are two keys.
    pub(crate) in_effect: Vec<usize>,
}

impl ReviewFold {
    fn build(ctx: &GateContext) -> Self {
        let stamps = stamps_of(&ctx.reviews);
        let mut grouped: HashMap<(ProjectId, ScenarioId), Vec<usize>> = HashMap::new();
        for (i, review) in ctx.reviews.iter().enumerate() {
            if let Some(scenario_id) = &review.scenario_id {
                grouped
                    .entry((review.project_id.clone(), scenario_id.clone()))
                    .or_default()
                    .push(i);
            }
        }
        let by_scenario = grouped
            .into_iter()
            .map(|(key, group)| {
                (
                    key,
                    latest_of(&stamps, group, |i| ctx.reviews[i].reviewer.clone()),
                )
            })
            .collect();
        let in_effect = latest_of(&stamps, 0..ctx.reviews.len(), |i| {
            let r = &ctx.reviews[i];
            (
                r.project_id.clone(),
                r.scenario_id.clone(),
                r.change_id.clone(),
                r.is_plan(),
                r.surface.as_ref().map(|s| s.surface.clone()),
                r.reviewer.clone(),
            )
        });
        Self {
            by_scenario,
            in_effect,
        }
    }
}

/// The ledger's declared evidence, positionally stamped and grouped by the
/// scenario id it names.
#[derive(Debug)]
pub(crate) struct EvidenceIndex {
    pub(crate) stamps: Vec<Option<Stamp>>,
    /// Positions in `ctx.evidence`, in ledger order.
    pub(crate) by_scenario: HashMap<String, Vec<usize>>,
}

impl EvidenceIndex {
    fn build(ctx: &GateContext) -> Self {
        Self {
            stamps: stamps_of(&ctx.evidence),
            by_scenario: group_by_scenario(&ctx.evidence),
        }
    }
}

/// The archive's declared evidence, read once.
#[derive(Debug)]
pub(crate) struct Archive {
    pub(crate) records: Vec<EvidenceRecord>,
    pub(crate) by_scenario: HashMap<String, Vec<usize>>,
}

impl Archive {
    fn build(ctx: &GateContext) -> Self {
        let records = crate::history::read_archive(ctx);
        let by_scenario = group_by_scenario(&records);
        Self {
            records,
            by_scenario,
        }
    }
}

fn group_by_scenario(records: &[EvidenceRecord]) -> HashMap<String, Vec<usize>> {
    let mut grouped: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, record) in records.iter().enumerate() {
        if let Some(scenario_id) = &record.scenario_id {
            grouped
                .entry(scenario_id.as_str().to_string())
                .or_default()
                .push(i);
        }
    }
    grouped
}

type AcceptanceKey = (ProjectId, ScenarioId, Option<String>, EvidenceJudgmentKind);

/// Everything a [`GateContext`] derives from its corpus (module doc).
#[derive(Debug, Default)]
pub struct Derived {
    /// The store's own records, read once per kind ([`GateContext::records`]).
    records: OnceLock<Snapshot>,
    /// Loaded to judge every record ([`GateContext::load_to_judge`]).
    judges_every_record: bool,
    scenarios: OnceLock<ScenarioFold>,
    subjects: OnceLock<Vec<usize>>,
    changes: OnceLock<ChangeFold>,
    change_subjects: OnceLock<HashMap<ChangeId, Vec<usize>>>,
    reviews: OnceLock<ReviewFold>,
    pub(crate) current_reviews: OnceLock<Vec<usize>>,
    findings: OnceLock<Vec<usize>>,
    evidence: OnceLock<EvidenceIndex>,
    acceptances: OnceLock<HashMap<AcceptanceKey, usize>>,
    pub(crate) verdicts: OnceLock<BTreeMap<CellKey, LedgerEntry>>,
    pub(crate) validations: OnceLock<BTreeMap<CellKey, LedgerEntry>>,
    archive: OnceLock<Archive>,
    /// Where the archived evidence names each scenario, for a rule that asks about one ([`crate::history::archived_evidence_naming`]).
    archived_scenario_lines: OnceLock<Option<canon_store::evidence_files::ScenarioLines>>,
    archived_reviews: OnceLock<crate::history::Archived<canon_model::Review>>,
    archived_findings: OnceLock<crate::history::Archived<canon_model::Finding>>,
    archived_subjects: OnceLock<crate::history::Archived<canon_model::Subject>>,
    archived_changes: OnceLock<crate::history::Archived<canon_model::Change>>,
    scenario_times: OnceLock<crate::context::ScenarioTimes>,
    /// [`crate::asked::claimed_at`] of every subject.
    subject_claims: OnceLock<BTreeMap<canon_model::SubjectId, chrono::DateTime<chrono::Utc>>>,
    /// What [`GateContext::judge_brief_review`] said of each blocker closed `fixed` it was asked about, by the finding's
    /// position in `ctx.findings`: asked at most once per finding, and only for one that evidence has not settled.
    pub(crate) brief_reviews: Mutex<HashMap<usize, Option<BriefReview>>>,
    staleness: OnceLock<crate::staleness::Staleness>,
    /// What git has said to a read that judges records one at a time ([`GateContext::standing_alone`]); read from git, not
    /// from a corpus vector.
    pub(crate) git: OnceLock<Mutex<crate::staleness::GitMemo>>,
    /// Read from the disk, not from a corpus vector.
    deferred: OnceLock<Vec<EvidenceViolation>>,
    /// Read from the disk too: the walk of the archive for files that do not read, and why it failed.
    archive_unreadable: OnceLock<Result<Vec<EvidenceViolation>, String>>,
    unread_files: OnceLock<Vec<crate::ledger::UnreadFile>>,
    /// [`crate::scenario_lifecycle::test_targets`]: the tree is listed and read for it.
    pub(crate) test_targets: OnceLock<crate::scenario_lifecycle::TargetFindings>,
}

impl Derived {
    /// Nothing derived yet, over records already being read.
    pub(crate) fn over(records: Snapshot, judges_every_record: bool) -> Self {
        Self {
            records: OnceLock::from(records),
            judges_every_record,
            ..Self::default()
        }
    }
}

impl GateContext {
    /// The records of the ledger and the archive this context was loaded from, each kind read at most once: what a
    /// rule reads that the corpus vectors do not hold (a raw body, a superseded version, a kind no vector carries).
    pub fn records(&self) -> &Snapshot {
        self.derived
            .records
            .get_or_init(|| Snapshot::new(&self.ctx.ledger_root))
    }

    /// Whether [`GateContext::load_to_judge`] made this context.
    pub(crate) fn judges_every_record(&self) -> bool {
        self.derived.judges_every_record
    }

    /// Forget every derived value. REQUIRED after changing a corpus vector of
    /// a context whose derived values may already have been read (module doc).
    pub fn invalidate_derived(&mut self) {
        self.derived = Derived {
            records: std::mem::take(&mut self.derived.records),
            judges_every_record: self.derived.judges_every_record,
            archive: std::mem::take(&mut self.derived.archive),
            deferred: std::mem::take(&mut self.derived.deferred),
            archive_unreadable: std::mem::take(&mut self.derived.archive_unreadable),
            git: std::mem::take(&mut self.derived.git),
            ..Derived::default()
        };
    }

    /// Forget what derives from `self.reviews` alone: for a caller that swaps
    /// the reviews many times over one large, unchanged evidence corpus and
    /// must not pay to re-derive that corpus each time.
    pub fn invalidate_reviews(&mut self) {
        self.derived.reviews = OnceLock::new();
        self.derived.current_reviews = OnceLock::new();
        self.derived.brief_reviews = Mutex::default();
    }

    /// Forget what derives from `self.evidence`, after it changed.
    pub fn invalidate_evidence(&mut self) {
        self.derived.evidence = OnceLock::new();
        self.derived.verdicts = OnceLock::new();
        self.derived.validations = OnceLock::new();
        self.derived.staleness = OnceLock::new();
        self.derived.current_reviews = OnceLock::new();
    }

    pub(crate) fn scenario_fold(&self) -> &ScenarioFold {
        self.derived
            .scenarios
            .get_or_init(|| ScenarioFold::build(self))
    }

    /// Positions in `self.subjects` of the latest record of every subject,
    /// ordered by `subject_id`.
    pub(crate) fn subject_fold(&self) -> &[usize] {
        self.derived.subjects.get_or_init(|| {
            let stamps = stamps_of(&self.subjects);
            latest_of(&stamps, 0..self.subjects.len(), |i| {
                self.subjects[i].subject_id.as_str().to_string()
            })
        })
    }

    pub(crate) fn change_fold(&self) -> &ChangeFold {
        self.derived.changes.get_or_init(|| ChangeFold::build(self))
    }

    /// For each change, the positions in `self.subjects` of the latest
    /// subjects whose [`crate::spec_coverage::subject_change_ids`] hold it, in
    /// subject order.
    pub(crate) fn change_subject_fold(&self) -> &HashMap<ChangeId, Vec<usize>> {
        self.derived.change_subjects.get_or_init(|| {
            let mut holders: HashMap<ChangeId, Vec<usize>> = HashMap::new();
            for &i in self.subject_fold() {
                for change_id in crate::spec_coverage::subject_change_ids(self, &self.subjects[i]) {
                    let held = holders.entry(change_id).or_default();
                    if held.last() != Some(&i) {
                        held.push(i);
                    }
                }
            }
            holders
        })
    }

    pub(crate) fn review_fold(&self) -> &ReviewFold {
        self.derived.reviews.get_or_init(|| ReviewFold::build(self))
    }

    /// Positions in `self.findings` of the latest version of each finding,
    /// in `(change_id, round, seq, identity)` order. A finding is a key and
    /// its [`canon_model::Finding::identity_key`]: an open record and its
    /// own close are one finding, two reviewers' findings under one id are
    /// two, and the latest version of each is kept.
    pub(crate) fn finding_fold(&self) -> &[usize] {
        self.derived.findings.get_or_init(|| {
            let stamps = stamps_of(&self.findings);
            latest_of(&stamps, 0..self.findings.len(), |i| {
                (
                    self.findings[i].change_id.as_str().to_string(),
                    self.findings[i].round,
                    self.findings[i].seq,
                    self.findings[i].identity_key(),
                )
            })
        })
    }

    pub(crate) fn evidence_index(&self) -> &EvidenceIndex {
        self.derived
            .evidence
            .get_or_init(|| EvidenceIndex::build(self))
    }

    /// The position in `self.divergences` of each `(project, scenario, role, judgment_kind)`
    /// latest acceptance, by record time then `(run_seq, round)`; the last of equals wins.
    /// Older-generation acceptances (absent `role` and `judgment_kind`) key as `(project,
    /// scenario, None, Verification)` covering every role's verification.
    pub(crate) fn acceptance_fold(
        &self,
    ) -> &HashMap<(ProjectId, ScenarioId, Option<String>, EvidenceJudgmentKind), usize> {
        self.derived.acceptances.get_or_init(|| {
            let mut latest: HashMap<
                (ProjectId, ScenarioId, Option<String>, EvidenceJudgmentKind),
                usize,
            > = HashMap::new();
            for (i, d) in self.divergences.iter().enumerate() {
                let DivergenceStatus::Accepted {
                    role,
                    judgment_kind,
                    ..
                } = &d.status
                else {
                    continue;
                };
                let key = (
                    d.project_id.clone(),
                    d.scenario_id.clone(),
                    role.as_ref().map(|r| r.as_str().to_string()),
                    judgment_kind.unwrap_or(EvidenceJudgmentKind::Verification),
                );
                let order = |d: &canon_model::Divergence| (d.envelope.at, d.run_seq, d.round);
                let slot = latest.entry(key).or_insert(i);
                if order(d) >= order(&self.divergences[*slot]) {
                    *slot = i;
                }
            }
            latest
        })
    }

    pub(crate) fn archive(&self) -> &Archive {
        self.derived.archive.get_or_init(|| Archive::build(self))
    }

    /// [`Self::archive`] when a rule has read it already.
    pub(crate) fn built_archive(&self) -> Option<&Archive> {
        self.derived.archive.get()
    }

    /// Where the archived evidence names each scenario, looked up once; `None` without an archive or one that cannot be read.
    pub(crate) fn archived_scenario_lines(
        &self,
    ) -> Option<&canon_store::evidence_files::ScenarioLines> {
        self.derived
            .archived_scenario_lines
            .get_or_init(|| self.records().archived_scenario_lines().ok().flatten())
            .as_ref()
    }

    /// The namespaced overlays whose digest does not hold: the ledger's part of [`Self::deferred_violations`], which
    /// `canon status` counts without opening the archive.
    pub fn overlay_violations(&self) -> Vec<EvidenceViolation> {
        self.records()
            .ledger_tier()
            .verify_overlay_digests()
            .unwrap_or_default()
    }

    /// The read problems [`GateContext::load`] leaves unread: the archive's records and the namespaced overlays. The archive
    /// keeps every superseded version, so it is most of a repository's record files, and a command that asks about one change
    /// needs none of them. Read the first time something asks, then held.
    pub fn deferred_violations(&self) -> &[EvidenceViolation] {
        self.derived
            .deferred
            .get_or_init(|| crate::history::read_deferred_violations(self))
    }

    /// The archive's files that do not read ([`Snapshot::archive_unreadable`]), walked once for every reader.
    pub(crate) fn archive_unreadable(&self) -> &Result<Vec<EvidenceViolation>, String> {
        self.derived.archive_unreadable.get_or_init(|| {
            self.records()
                .archive_unreadable()
                .map_err(|e| e.to_string())
        })
    }

    /// [`crate::ledger::read_unread_files`], read once.
    pub(crate) fn unread_files(&self) -> &[crate::ledger::UnreadFile] {
        self.derived
            .unread_files
            .get_or_init(|| crate::ledger::read_unread_files(self))
    }

    /// Every read problem of the repository's records: `violations`, then [`Self::deferred_violations`].
    pub fn every_violation(&self) -> impl Iterator<Item = &EvidenceViolation> {
        self.violations.iter().chain(self.deferred_violations())
    }

    /// The reviews the archive holds and what of it cannot be read (0.61), read the first time a rule asks
    /// ([`crate::history::archived_reviews`], [`crate::history::unreadable_archived_reviews`]).
    pub(crate) fn archived_review_list(&self) -> &crate::history::Archived<canon_model::Review> {
        self.derived
            .archived_reviews
            .get_or_init(|| crate::history::read_archived_reviews(self))
    }

    /// [`Self::archived_review_list`] for the finding versions a close superseded (0.61.5, [`crate::history::archived_findings`]).
    pub(crate) fn archived_finding_list(&self) -> &crate::history::Archived<canon_model::Finding> {
        self.derived
            .archived_findings
            .get_or_init(|| crate::history::read_archived_findings(self))
    }

    pub(crate) fn archived_subject_list(&self) -> &crate::history::Archived<canon_model::Subject> {
        self.derived
            .archived_subjects
            .get_or_init(|| crate::history::read_archived_kind(self, RecordKind::Subject))
    }

    pub(crate) fn archived_change_list(&self) -> &crate::history::Archived<canon_model::Change> {
        self.derived
            .archived_changes
            .get_or_init(|| crate::history::read_archived_kind(self, RecordKind::Change))
    }

    /// What [`GateContext::scenario_written`] reads.
    pub(crate) fn scenario_times(&self) -> &crate::context::ScenarioTimes {
        self.derived
            .scenario_times
            .get_or_init(|| self.scenario_written.map_or_default(|read| read(self)))
    }

    pub(crate) fn subject_claims(
        &self,
    ) -> &BTreeMap<canon_model::SubjectId, chrono::DateTime<chrono::Utc>> {
        self.derived
            .subject_claims
            .get_or_init(|| crate::asked::claims(self))
    }

    /// The stale cells that block: those of `evidence-stale` at `error`, and at every level but `off` those git gave no
    /// answer about. The others are [`Self::staleness_advisories`]. At `off` nothing is read.
    pub fn staleness_violations(&self) -> &[Violation] {
        if !self.asks_about_commits() {
            return &[];
        }
        let found = self.staleness();
        &found.violations[..found.blocking]
    }

    /// The stale cells `evidence-stale` tells of at a level below `error`.
    pub fn staleness_advisories(&self) -> &[Violation] {
        if !self.asks_about_commits() {
            return &[];
        }
        let found = self.staleness();
        &found.violations[found.blocking..found.told]
    }

    /// The cells of passing evidence whose base commit git could not read, counted by reason (0.39): the same
    /// computation as [`Self::staleness_violations`], so a report of it and the violations never disagree. Under
    /// `off` nothing is read, so nothing is unread.
    pub fn staleness_unresolvable(&self) -> &crate::staleness::Unresolvable {
        static NONE: crate::staleness::Unresolvable = crate::staleness::Unresolvable::none();
        if !self.asks_about_commits() {
            return &NONE;
        }
        &self.staleness().unresolvable
    }

    /// The stale cells by commits whatever the level of `evidence-stale`, computed once. For the risk check, which judges an
    /// approval against the commits in every mode: it never reads the level-filtered
    /// [`Self::staleness_violations`].
    pub(crate) fn commit_staleness(&self) -> &[Violation] {
        &self.staleness().violations
    }

    pub(crate) fn staleness(&self) -> &crate::staleness::Staleness {
        self.derived
            .staleness
            .get_or_init(|| crate::staleness::compute(self))
    }
}
