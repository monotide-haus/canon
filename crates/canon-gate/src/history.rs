//! The gate's explicit history reads (0.23 D2).
//!
//! The ledger holds the current record of each key; superseded versions
//! live in the archive beside it ([`canon_store::archive`]). A gate rule
//! reads the ledger only, through [`crate::GateContext`], unless it
//! genuinely needs a superseded version. These are the rules that do, and
//! the only places the gate opens the archive:
//!
//! - `coverage`: a `risk_routing` rule applies to an artifact when ANY of
//!   its evidence records satisfies the rule's predicate, and a required
//!   role is covered when ANY record carries it. Superseded records
//!   count, as they always did ([`evidence_history`]).
//! - `divergences accept` ([`crate::acceptance::refusal`],
//!   [`crate::acceptance::evidence_sha`]): the accepting reviewer must be
//!   independent of EVERY actor and session that attested the scenario,
//!   superseded attestations included, and the acceptance's `sha` is the
//!   newest evidence that carries one, which an earlier record can be.
//! - `release-trust-required` ([`crate::trust::ReleaseTrustCheck`]): every
//!   class-tagged record is held to the required trust, superseded or not
//!   (it reads the raw bodies of [`crate::GateContext::records`] itself).
//! - `canon tasks done` (canon-cli): a task row counts every record bound
//!   to the task by verdict and scans every note it carries.
//! - `review-round-cap` ([`crate::review_round_cap`], 0.61): a plan review a
//!   reviewer's next one archived still holds its round, and it still makes a
//!   finding written before 0.61 that names it a plan-stage finding
//!   ([`review_history`]). Read only when the policy writes `review-rounds`. With a start time it also reads the
//!   finding versions a close superseded, since a round's time is that of its first record ([`archived_findings`]).
//! - a blocker of a brief review closed `fixed` ([`crate::review_gate::FixedBlocker::waits`]):
//!   the review it names, and the approve that settles it, can be a review its
//!   reviewer's next one archived ([`review_history`]). Read only for such a
//!   blocker that newer evidence has not settled.
//! - a lint rule about something missing ([`crate::asked`]): since when the subject is at its status with its changes is told by
//!   its superseded versions. Read only for a rule an approval changed, and only when it is broken.
//! - The integrity of the archived records themselves
//!   ([`crate::GateContext::deferred_violations`]): `gate check` fails on a
//!   record that was changed after it was written (for a pull request, one of
//!   its changes or one its range brings in), `canon status` counts
//!   them and `canon artifacts prune` refuses to plan over one. No other
//!   command asks.
//!
//! Every other rule reads fields on the latest record, or a record the
//! archive keeps in the ledger because a rule reads it unfolded (a flagged
//! overlay, a `reviewed` lifecycle tag, a brief override, an approval at
//! the current evidence generation; see [`canon_store::archive`]).

use std::borrow::Cow;

use canon_model::{
    Change, EvidenceRecord, EvidenceViolation, FailureClass, Finding, RawRecord, RecordKind,
    Review, Scenario, ScenarioId, Subject, validate_evidence_batch,
};
use canon_store::git_tier::GitTier;
use serde::Deserialize as _;

use crate::context::GateContext;

/// Every declared (non-audit) evidence record: the ledger's
/// (`ctx.evidence`) and the archive's, borrowed from the context. Order: the
/// ledger's first.
#[derive(Debug, Clone, Copy)]
pub struct EvidenceHistory<'a> {
    ledger: &'a [EvidenceRecord],
    archive: &'a [EvidenceRecord],
}

impl<'a> EvidenceHistory<'a> {
    pub fn iter(&self) -> impl Iterator<Item = &'a EvidenceRecord> + 'a {
        self.ledger.iter().chain(self.archive)
    }

    pub fn len(&self) -> usize {
        self.ledger.len() + self.archive.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// An owned copy, for a caller that must keep the records past the context.
    pub fn to_vec(&self) -> Vec<EvidenceRecord> {
        self.iter().cloned().collect()
    }
}

/// The ledger's and the archive's declared evidence, borrowed. The archive
/// is read the first time any rule asks and held by the context.
pub fn evidence_history(ctx: &GateContext) -> EvidenceHistory<'_> {
    EvidenceHistory {
        ledger: &ctx.evidence,
        archive: archived_evidence(ctx),
    }
}

/// The archive's declared evidence records alone, read once per context. A
/// repo with no archive, or an archive that cannot be read, contributes
/// none: `gate check` reports what cannot be read
/// ([`read_deferred_violations`]), and a rule that reads history must never
/// fail where the ledger read succeeded.
pub fn archived_evidence(ctx: &GateContext) -> &[EvidenceRecord] {
    &ctx.archive().records
}

/// The archive's declared evidence records that can name `scenario`, for a write that asks about one scenario (#374): only a
/// record whose text names the scenario is parsed, and where each stands is looked up once per context; a context that already holds the whole archive, or that judges every record and so reads it
/// whole anyway, answers from it. A record naming another scenario may be among them. As [`archived_evidence`], an archive
/// that cannot be listed or read contributes none.
pub fn archived_evidence_naming<'a>(
    ctx: &'a GateContext,
    scenario: &ScenarioId,
) -> Cow<'a, [EvidenceRecord]> {
    if ctx.judges_every_record() {
        return Cow::Borrowed(archived_evidence(ctx));
    }
    if let Some(archive) = ctx.built_archive() {
        return Cow::Borrowed(&archive.records);
    }
    let read = ctx
        .archived_scenario_lines()
        .and_then(|lines| lines.read(scenario.as_str()).ok());
    Cow::Owned(read.map_or_else(Vec::new, |records| declared(&records)))
}

/// Every declared evidence record of `scenario`, ledger first then archive:
/// those naming its id whose `project_id` is its own or absent. A lookup in
/// the per-scenario index, not a scan of the history.
pub fn scenario_history<'a>(ctx: &'a GateContext, scenario: &Scenario) -> Vec<&'a EvidenceRecord> {
    let id = scenario.scenario_id.as_str();
    let archive = ctx.archive();
    let ledger_rows = ctx
        .evidence_index()
        .by_scenario
        .get(id)
        .into_iter()
        .flatten()
        .map(|&i| &ctx.evidence[i]);
    let archive_rows = archive
        .by_scenario
        .get(id)
        .into_iter()
        .flatten()
        .map(|&i| &archive.records[i]);
    ledger_rows
        .chain(archive_rows)
        .filter(|e| {
            e.project_id
                .as_ref()
                .is_none_or(|p| *p == scenario.project_id)
        })
        .collect()
}

/// What [`archived_evidence`] caches: read the archive and drop what the
/// ledger would have refused or classed as audit. A context that judges every
/// record holds what is made here and nothing else of the files; any other
/// keeps them as read, so a later question of the process opens none again.
pub(crate) fn read_archive(ctx: &GateContext) -> Vec<EvidenceRecord> {
    let records = ctx.records();
    if !ctx.judges_every_record() && records.archive(RecordKind::Evidence).is_err() {
        return Vec::new();
    }
    let mut found = Vec::new();
    match records.archive_each(RecordKind::Evidence, |raw| {
        found.extend(declared(std::slice::from_ref(raw)));
    }) {
        Ok(()) => found,
        Err(_) => Vec::new(),
    }
}

/// `records` less what the ledger would have refused or classed as audit.
fn declared<R>(records: &[R]) -> Vec<EvidenceRecord>
where
    R: std::borrow::Borrow<RawRecord>,
{
    let (records, _violations) = validate_evidence_batch(records);
    records
        .into_iter()
        .filter(|record| !record.is_audit())
        .collect()
}

/// What [`GateContext::deferred_violations`] caches: every archived record whose digest or envelope does not hold, then
/// [`GateContext::overlay_violations`]. An archive that cannot be scanned (an unreadable directory, a symlink) is a
/// problem itself, never a clean scan: its records are history some rules judge.
pub(crate) fn read_deferred_violations(ctx: &GateContext) -> Vec<EvidenceViolation> {
    let records = ctx.records();
    let mut found = Vec::new();
    if let Some(root) = records
        .archive_tier()
        .map(GitTier::root)
        .filter(|root| root.is_dir())
    {
        match ctx.archive_unreadable() {
            Ok(problems) => found.extend(
                problems
                    .iter()
                    .filter(|problem| {
                        matches!(
                            problem.class,
                            FailureClass::RecordDigestMismatch | FailureClass::RecordMalformed
                        )
                    })
                    .cloned(),
            ),
            Err(e) => found.push(EvidenceViolation::new(
                FailureClass::RecordMalformed,
                root.display().to_string(),
                format!("the archive cannot be scanned: {e}"),
            )),
        }
    }
    found.extend(ctx.overlay_violations());
    found
}

/// Every review the ledger (`ctx.reviews`) and the archive hold, ledger first. The archive is read the first time a rule
/// asks and held by the context; what of it cannot be read is [`unreadable_archived_reviews`], never silently none.
pub fn review_history(ctx: &GateContext) -> impl Iterator<Item = &Review> {
    ctx.reviews.iter().chain(archived_reviews(ctx))
}

/// The archive's reviews alone, read once per context.
pub fn archived_reviews(ctx: &GateContext) -> &[Review] {
    &ctx.archived_review_list().records
}

/// What of the archive's reviews could not be read (0.61): the archive's review directory when the read itself failed,
/// each record the read reports as a violation, and each record that does not read as a review. A rule that judges
/// review history fails closed on any of them ([`crate::review_round_cap`]).
pub fn unreadable_archived_reviews(ctx: &GateContext) -> &[Unreadable] {
    &ctx.archived_review_list().unreadable
}

/// Every finding version the archive holds, read once per context: the versions a close superseded. Only a review round cap
/// with a start time asks ([`crate::review_round_cap`]): a round's time is when its record was first written.
pub fn archived_findings(ctx: &GateContext) -> &[Finding] {
    &ctx.archived_finding_list().records
}

/// [`unreadable_archived_reviews`] for the archive's findings.
pub fn unreadable_archived_findings(ctx: &GateContext) -> &[Unreadable] {
    &ctx.archived_finding_list().unreadable
}

/// Every subject version the archive holds, read once per context: a rule about something missing asks since when the subject
/// is where it is ([`crate::asked::claimed_at`]). What cannot be read adds nothing here; `gate check` reports it.
pub(crate) fn archived_subjects(ctx: &GateContext) -> &[Subject] {
    &ctx.archived_subject_list().records
}

/// [`archived_subjects`] for the changes, which can name a subject from their own side.
pub(crate) fn archived_changes(ctx: &GateContext) -> &[Change] {
    &ctx.archived_change_list().records
}

/// One archived record, or the archive's directory of its kind, that could not be read: what it is and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub subject: String,
    pub detail: String,
}

/// The archive's records of one kind: the ones that read as a `T`, and every problem the read met.
#[derive(Debug)]
pub(crate) struct Archived<T> {
    records: Vec<T>,
    unreadable: Vec<Unreadable>,
}

impl<T> Default for Archived<T> {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            unreadable: Vec::new(),
        }
    }
}

pub(crate) fn read_archived_reviews(ctx: &GateContext) -> Archived<Review> {
    read_archived(ctx, RecordKind::Review, |body| {
        Review::deserialize(body).map_err(|e| {
            let id = body
                .get("review_id")
                .and_then(serde_json::Value::as_str)
                .map_or_else(|| "without a review_id".to_string(), str::to_string);
            (id, format!("does not read as a review: {e}"))
        })
    })
}

pub(crate) fn read_archived_findings(ctx: &GateContext) -> Archived<Finding> {
    read_archived(ctx, RecordKind::Finding, |body| {
        Finding::from_body(body).map_err(|violation| {
            let field = |name: &str| {
                body.get(name).map_or_else(
                    || "?".to_string(),
                    |value| {
                        value
                            .as_str()
                            .map_or_else(|| value.to_string(), str::to_string)
                    },
                )
            };
            (
                format!("{}_{}_{}", field("change_id"), field("round"), field("seq")),
                format!("does not read as a finding: {}", violation.detail),
            )
        })
    })
}

/// Read the archive's records of `kind`, one that does not read named by its kind.
pub(crate) fn read_archived_kind<T: serde::de::DeserializeOwned>(
    ctx: &GateContext,
    kind: RecordKind,
) -> Archived<T> {
    read_archived(ctx, kind, |body| {
        T::deserialize(body).map_err(|e| (kind.as_str().to_string(), e.to_string()))
    })
}

/// Read the archive's records of `kind` through `parse`, whose error is the record's own id and what is wrong with it.
fn read_archived<T>(
    ctx: &GateContext,
    kind: RecordKind,
    parse: impl Fn(&serde_json::Value) -> Result<T, (String, String)>,
) -> Archived<T> {
    let Some(root) = canon_store::archive::archive_root_of(&ctx.ctx.ledger_root) else {
        return Archived::default();
    };
    let directory = root.join(format!("kind={}", kind.as_str()));
    let read = match ctx.records().archive(kind) {
        Ok(Some(read)) => read,
        Ok(None) => return Archived::default(),
        Err(e) => {
            return Archived {
                records: Vec::new(),
                unreadable: vec![Unreadable {
                    subject: directory.display().to_string(),
                    detail: e.to_string(),
                }],
            };
        }
    };
    let mut unreadable: Vec<Unreadable> = read
        .violations
        .iter()
        .map(|violation| Unreadable {
            subject: violation.subject.clone(),
            detail: violation.detail.clone(),
        })
        .collect();
    let mut records = Vec::new();
    for raw in &read.records {
        match parse(&raw.0) {
            Ok(record) => records.push(record),
            Err((id, detail)) => unreadable.push(Unreadable {
                subject: format!("{} (archived {} {id})", directory.display(), kind.as_str()),
                detail,
            }),
        }
    }
    Archived {
        records,
        unreadable,
    }
}
