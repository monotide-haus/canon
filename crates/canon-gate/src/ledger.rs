//! The dynamic verdict-ledger check (design decision 1/D3b): given a
//! cell that exists (`crate::coverage`'s concern), did the LATEST
//! matching evidence pass, and by whom. Generalizes `tools/parity.py`'s
//! `_review_index`/`_conformance_index`/`_clear_index` fold-to-latest
//! index builders (the donor parity-harness audit's ledger-reader notes
//! §"Index builders": "each takes the flat
//! `list[dict]` `_load_ledger` returns and folds it into a
//! `dict[scenario_id, record]` ..., with explicit last-wins-by-`at`
//! semantics") over this crate's single homogeneous `EvidenceRecord`
//! corpus — an evidence record's own [`canon_model::envelope::Actor::role`]
//! stands in for parity.py's per-KIND ledger directory (`review` vs
//! `code-review` vs `clear`), since canon-gate reads one record family,
//! not several kind-partitioned ones.
//!
//! # Two outputs, on purpose (design decision 1)
//! "'A test exists' and 'a test passed' are different facts with
//! different staleness windows" (design decision 1) — this module
//! produces BOTH, through two DIFFERENT surfaces:
//! - [`latest_verdicts`]: the fold-to-latest-per-cell READ MODEL (pass/
//!   fail/by-whom, spec.md "Covered cell with a failing verdict is not
//!   green" — "the failure is visible as its own fact"). This is
//!   informational, not a [`crate::GateCheck`] — [`FAILURE_CLASSES`]
//!   (design decision 9) is a CLOSED set with no member
//!   named for "the latest verdict was `Divergent`"; a failing verdict
//!   is a REPORTED fact for `canon gate check`/`report` (task 1.9,
//!   `canon gate promote`'s re-validation, task 2.2) to render, never a
//!   gate-blocking violation this closed vocabulary was never given a
//!   string for. Inventing a ninth string here would violate design
//!   decision 9's own frozen-contract discipline mid-wave-2, outside
//!   any foundation-review migration.
//! - [`LedgerCheck`]: the ACTUAL [`crate::GateCheck`] this module
//!   contributes — `malformed-evidence` for every already-collected
//!   [`canon_model::EvidenceViolation`] on [`crate::GateContext`]. §7's
//!   "malformed evidence is no evidence" content/layout validation
//!   already happened one layer down (`canon_model::validate_evidence_batch`
//!   inside `canon-store`'s `GitTier::read`, per `context.rs`'s own
//!   `GateContext::load` — ledger-reader.md §3.2's soft-skip-reader /
//!   fail-loud-twin split: `GateContext.evidence` IS the soft-skip
//!   half, `GateContext.violations` IS the fail-loud twin's collected
//!   output); this check's entire job is surfacing that ALREADY-fail-
//!   loud collection as this crate's own `Violation` type, never
//!   re-validating content itself.
//!
//! [`FAILURE_CLASSES`]: crate::FAILURE_CLASSES

use std::collections::BTreeMap;

use canon_model::layout::shown_kind;
use canon_model::{EvidenceVerdict, EvidenceViolation, RecordKind};
use canon_store::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use chrono::{DateTime, Utc};

use crate::context::{GateCheck, GateContext};
use crate::coverage::CellSubject;
use crate::failure_class::{FailureClass, Violation};

/// One (subject, role) cell's key in the fold — `subject` is
/// [`CellSubject::as_str`]'s output (a `task_id`/`scenario_id`
/// string); `role` is the authoring actor's role, `None` for a
/// legacy/unattributed record (S11 design D5's own "absence stays
/// absent" discipline, `envelope.rs`'s `Actor::role` doc).
pub type CellKey = (String, Option<String>);

/// The LATEST evidence record for one (subject, role) cell —
/// "pass/fail + by-whom" (this crate's own wave-2 acceptance
/// language), parity.py's index-builder shape generalized (module
/// doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerEntry {
    pub subject: String,
    pub role: Option<String>,
    pub verdict: EvidenceVerdict,
    /// "by whom" — the authoring actor's `agent_id`.
    pub agent_id: String,
    pub at: DateTime<Utc>,
}

impl LedgerEntry {
    /// Whether this cell's latest verdict is passing — [`crate::staleness`]
    /// reads this before deciding whether a green cell has since
    /// degraded stale (staleness only ever demotes an ALREADY-green
    /// verdict, spec.md "Staleness detection": "degrade a PASSING
    /// evidence record to stale").
    pub fn is_green(&self) -> bool {
        matches!(self.verdict, EvidenceVerdict::Faithful)
    }
}

/// Fold `ctx.evidence` to the latest matching record per (subject,
/// role) cell (module doc) — a thin caller of the hoisted
/// [`canon_store::fold_latest_by_key`] (design D11/s21 D3,
/// `s38-evidence-bearing-memory`): winner per cell is the greatest
/// `(envelope.at, envelope.schema, content_digest)` triple — a total,
/// machine-independent order, never corpus/iteration order.
/// A record carrying both a `task_id` and a `scenario_id` answers BOTH
/// cells ([`CellSubject::all_of`], 0.14): it is one attestation for two
/// joins, so the scenario cell must not read as unevidenced because the
/// task key happened to be present. Records with neither key carry no
/// cell identity and are excluded, mirroring
/// [`crate::coverage::CoverageCheck`]'s identical interface-gap
/// treatment (one shared `CellSubject`, module doc).
///
/// The fold runs once per context ([`crate::derived`]); every caller
/// borrows the same map. Per-subject questions go through [`verdicts_of`],
/// never a scan of the map.
pub fn latest_verdicts(ctx: &GateContext) -> &BTreeMap<CellKey, LedgerEntry> {
    ctx.derived
        .verdicts
        .get_or_init(|| fold_judgments(ctx, canon_model::EvidenceJudgmentKind::Verification))
}

/// Fold `ctx.evidence` to the latest VALIDATION record per `(subject, role)` cell (0.58a F3).
pub fn latest_validations(ctx: &GateContext) -> &BTreeMap<CellKey, LedgerEntry> {
    ctx.derived
        .validations
        .get_or_init(|| fold_judgments(ctx, canon_model::EvidenceJudgmentKind::Validation))
}

/// The cells of one `subject` in `verdicts` (or `validations`), in role order (`None` first):
/// a key-range lookup, never a scan of the whole ledger.
pub fn verdicts_of<'a>(
    verdicts: &'a BTreeMap<CellKey, LedgerEntry>,
    subject: &'a str,
) -> impl Iterator<Item = (&'a CellKey, &'a LedgerEntry)> + 'a {
    // `None` sorts before every `Some`, so this key is the first possible cell of `subject`.
    let first: CellKey = (subject.to_string(), None);
    verdicts
        .range(first..)
        .take_while(move |((cell_subject, _), _)| cell_subject == subject)
}

/// Alias of [`verdicts_of`] for clarity when reading [`latest_validations`].
pub fn validations_of<'a>(
    validations: &'a BTreeMap<CellKey, LedgerEntry>,
    subject: &'a str,
) -> impl Iterator<Item = (&'a CellKey, &'a LedgerEntry)> + 'a {
    verdicts_of(validations, subject)
}

fn fold_judgments(
    ctx: &GateContext,
    want_kind: canon_model::EvidenceJudgmentKind,
) -> BTreeMap<CellKey, LedgerEntry> {
    struct Candidate {
        entry: LedgerEntry,
        schema: u32,
        digest: String,
    }
    let stamps = &ctx.evidence_index().stamps;
    let candidates = ctx.evidence.iter().enumerate().flat_map(|(i, record)| {
        let verdict = match want_kind {
            canon_model::EvidenceJudgmentKind::Verification => record.verification_verdict(),
            canon_model::EvidenceJudgmentKind::Validation => record.validation_verdict(),
        };
        let Some(verdict) = verdict else {
            return Vec::new();
        };
        let role = record
            .envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string());
        let digest = match &stamps[i] {
            Some(stamp) => stamp.digest.clone(),
            None => canon_store::partition::content_digest(
                &serde_json::to_value(record).unwrap_or_default(),
            ),
        };
        CellSubject::all_of(record)
            .map(move |subject| {
                let entry = LedgerEntry {
                    subject: subject.as_str().to_string(),
                    role: role.clone(),
                    verdict,
                    agent_id: record.envelope.actor.agent_id.clone(),
                    at: record.envelope.at,
                };
                Candidate {
                    entry,
                    schema: record.envelope.schema,
                    digest: digest.clone(),
                }
            })
            .collect::<Vec<_>>()
    });
    fold_latest_by_key(
        candidates,
        |c| (c.entry.subject.clone(), c.entry.role.clone()),
        |c| c.entry.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_iter()
    .map(|(key, c)| (key, c.entry))
    .collect()
}

/// The kinds a verdict rests on. A record file of one of them that does not read fails the gate; one of any other kind is
/// an advisory.
const JUDGED: [RecordKind; 10] = [
    RecordKind::Evidence,
    RecordKind::Review,
    RecordKind::Finding,
    RecordKind::Subject,
    RecordKind::Change,
    RecordKind::ChangeState,
    RecordKind::ScenarioState,
    RecordKind::Scenario,
    RecordKind::Divergence,
    RecordKind::WorkflowEvent,
];

/// The kinds whose read problems [`GateContext::load`] does not put in `corpus_violations`.
const BESIDE_THE_CORPUS: [RecordKind; 8] = [
    RecordKind::Task,
    RecordKind::Run,
    RecordKind::WorkEvent,
    RecordKind::ItemEvent,
    RecordKind::DirectiveEvent,
    RecordKind::Trajectory,
    RecordKind::WorkflowEvent,
    RecordKind::FindingSettlement,
];

/// A record file that does not parse or is not named as its content computes.
#[derive(Debug)]
pub(crate) struct UnreadFile {
    /// Its path below the ledger, or from the repository's root when the archive holds it.
    pub(crate) subject: String,
    pub(crate) detail: String,
    /// Whether a verdict rests on its kind.
    pub(crate) judged: bool,
}

/// Every such file of the ledger and the archive that no other check names, for [`GateContext::unread_files`]: the gate
/// answers for each record it could not read, once. The spec corpus and what stands on it (scenarios, divergences,
/// subjects, changes and their states) are judged, and their files named, under a `spec_coverage` section alone: without
/// one nothing is said of them.
pub(crate) fn read_unread_files(ctx: &GateContext) -> Vec<UnreadFile> {
    let records = ctx.records();
    let archive = records.archive_tier().map(GitTier::root).map(|root| {
        root.strip_prefix(&ctx.ctx.repo)
            .unwrap_or(root)
            .display()
            .to_string()
    });
    let archived = match ctx.archive_unreadable() {
        Ok(files) => files.as_slice(),
        // `deferred_violations` says why the archive cannot be scanned
        Err(_) => &[],
    };
    let others = BESIDE_THE_CORPUS
        .into_iter()
        // [`GateContext::load_to_judge`] alone opens the events of works and the lines about items and directives
        .filter(|kind| {
            !matches!(
                kind,
                RecordKind::WorkEvent | RecordKind::ItemEvent | RecordKind::DirectiveEvent
            ) || ctx.judges_every_record()
        })
        .filter_map(|kind| records.ledger_unreadable(kind).ok())
        .flatten();
    let held = ctx
        .corpus_violations
        .iter()
        .map(|(_, violation)| violation)
        .chain(others)
        .map(|violation| (violation, None));
    let beside = archived
        .iter()
        .map(|violation| (violation, archive.as_deref()));
    let caps_rounds = ctx.policy.lint.is_written(crate::RuleId::REVIEW_ROUNDS);
    let cap = crate::review_round_cap::cap(&ctx.policy).ok().flatten();
    let judges_corpus = crate::spec_coverage::judges_corpus(ctx);
    held.chain(beside)
        .filter(|(violation, _)| violation.class == canon_model::FailureClass::Malformed)
        .filter_map(|(violation, below)| {
            let directory = shown_kind(&violation.subject);
            let kind = RecordKind::ALL
                .into_iter()
                .find(|kind| Some(kind.as_str()) == directory)?;
            let of_the_corpus = matches!(
                kind,
                RecordKind::Scenario
                    | RecordKind::ScenarioState
                    | RecordKind::Divergence
                    | RecordKind::Subject
                    | RecordKind::Change
                    | RecordKind::ChangeState
            );
            // a round cap, at `off` too, names the reviews and findings it cannot read, the archive's findings under a
            // start time only
            let capped = caps_rounds
                && match kind {
                    RecordKind::Review => true,
                    RecordKind::Finding => {
                        below.is_none() || cap.as_ref().is_some_and(|cap| cap.since.is_some())
                    }
                    _ => false,
                };
            // the checks that name a file read the corpus alone
            let named_elsewhere = capped
                || below.is_none()
                    && !BESIDE_THE_CORPUS.contains(&kind)
                    && crate::spec_coverage::names_read_problem(ctx, kind, violation);
            if named_elsewhere || of_the_corpus && !judges_corpus {
                return None;
            }
            Some(UnreadFile {
                subject: below.map_or_else(
                    || violation.subject.clone(),
                    |below| format!("{below}/{}", violation.subject),
                ),
                detail: format!(
                    "{} ({}); restore the file from the history of the records, and a file the history never held is for a person to mend",
                    violation.detail,
                    violation.class.as_str()
                ),
                judged: JUDGED.contains(&kind),
            })
        })
        .collect()
}

/// A read problem as [`LedgerCheck`] reports it.
fn reported(violation: &EvidenceViolation) -> Violation {
    match violation.class {
        // A file named by the 0.29 rule: its own code, its detail already carries the `canon migrate` hint.
        canon_model::FailureClass::OldLayout => Violation::new(
            FailureClass::OldLayout,
            violation.subject.clone(),
            violation.detail.clone(),
        ),
        canon_model::FailureClass::RecordDigestMismatch => Violation::new(
            FailureClass::RecordDigestMismatch,
            violation.subject.clone(),
            violation.detail.clone(),
        ),
        canon_model::FailureClass::RecordMalformed => Violation::new(
            FailureClass::RecordMalformed,
            violation.subject.clone(),
            violation.detail.clone(),
        ),
        _ => Violation::new(
            FailureClass::MalformedEvidence,
            violation.subject.clone(),
            format!("{} ({})", violation.detail, violation.class.as_str()),
        ),
    }
}

/// What [`LedgerCheck`] reports of the ledger's evidence, for a command that acts on a verdict: while a line does not read,
/// nobody can tell that the verdict in force is the newest one.
pub fn unread_evidence(ctx: &GateContext) -> impl Iterator<Item = Violation> + '_ {
    ctx.violations
        .iter()
        // `violations` holds blocking problems of other kinds too
        .filter(|violation| {
            shown_kind(&violation.subject).is_none_or(|kind| kind == RecordKind::Evidence.as_str())
        })
        .map(reported)
}

/// The dynamic verdict-ledger [`crate::GateCheck`] (D3b) — surfaces
/// every already-collected [`canon_model::EvidenceViolation`] as
/// `malformed-evidence` (module doc). Never re-derives pass/fail —
/// [`latest_verdicts`] is the separate, non-`GateCheck` surface for
/// that (module doc).
#[derive(Debug)]
pub struct LedgerCheck;

impl GateCheck for LedgerCheck {
    fn name(&self) -> &'static str {
        "ledger"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        // The gate's history rules read the archive too, and the walk for damage below would open again what one reads
        // after it: what they can ask for is read first. The evidence; the reviews, which a round cap or a brief review
        // asks for; the subjects and changes, which a ship's history asks for; under a cap with a start time, the
        // findings. What cannot be read of them the walk reports.
        ctx.archive();
        let since = matches!(
            crate::review_round_cap::cap(&ctx.policy),
            Ok(Some(cap)) if cap.since.is_some()
        );
        for kind in [RecordKind::Review, RecordKind::Subject, RecordKind::Change]
            .into_iter()
            .chain(since.then_some(RecordKind::Finding))
        {
            let _ = ctx.records().archive(kind);
        }
        let unread = ctx
            .unread_files()
            .iter()
            .filter(|file| file.judged)
            .map(|file| {
                Violation::new(
                    FailureClass::MalformedEvidence,
                    file.subject.clone(),
                    file.detail.clone(),
                )
            });
        ctx.every_violation().map(reported).chain(unread).collect()
    }
}

#[cfg(test)]
mod tests {
    use canon_model::evidence::FailureClass as EvidenceFailureClass;
    use canon_model::{Actor, Envelope, EvidenceRecord, RoleId, TaskId};
    use chrono::Duration;

    use super::*;
    use crate::context::GateCtx;
    use crate::policy::{PolicyField, PolicyResolution, StalenessPolicy};
    use crate::{set_aside::SetAside, Derived};
    use std::collections::BTreeSet;

    fn record_at(
        task: &str,
        role: &str,
        agent: &str,
        verdict: EvidenceVerdict,
        at: DateTime<Utc>,
    ) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            at,
            Actor::new(agent, RoleId::parse(role).unwrap()),
        );
        EvidenceRecord::new(
            envelope,
            Some(TaskId::parse(task).unwrap()),
            None,
            None,
            verdict,
        )
    }

    fn empty_policy() -> PolicyResolution {
        PolicyResolution {
            trust_required: BTreeMap::new(),
            trust_sample: BTreeMap::new(),
            staleness: StalenessPolicy {
                mode: crate::policy::StalenessMode::Require,
                max_commits_behind: PolicyField::Flat(50),
                surface_scoped: PolicyField::Flat(true),
            },
            risk_routing: BTreeMap::new(),
            risk_tiers: BTreeMap::new(),
            spec_coverage: None,
            evidence_binding: None,
            reviews: None,
            test_targets: crate::policy::TestTargetsMode::default(),
            lint: crate::lint::LintPolicy::default(),
            diagnostics: Vec::new(),
        }
    }

    /// `corpus_violations` stays empty and SEPARATE from `violations`:
    /// this check maps `violations` onto `malformed-evidence`, and the
    /// whole point of the corpus field is that it never reaches here.
    /// `corpus_violations_are_not_surfaced_by_this_check` pins that.
    fn ctx_with(evidence: Vec<EvidenceRecord>, violations: Vec<EvidenceViolation>) -> GateContext {
        GateContext {
            ctx: GateCtx {
                repo: "/tmp/repo".into(),
                ledger_root: "/tmp/repo/.canon/ledger".into(),
            },
            policy: empty_policy(),
            evidence,
            audits: Vec::new(),
            scenarios: Vec::new(),
            divergences: Vec::new(),
            subjects: Vec::new(),
            changes: Vec::new(),
            reviews: Vec::new(),
            findings: Vec::new(),
            violations,
            corpus_violations: Vec::new(),
            review_record_violations: Vec::new(),
            tombstoned_scenarios: BTreeSet::default(),
            change_states: Vec::new(),
            scenario_states: Vec::new(),
            set_aside: SetAside::default(),
            judge_brief_review: None,
            scenario_written: None,
            softened: std::sync::Mutex::default(),
            strategy_items: Vec::new(),
            promoted_operations: BTreeSet::new(),
            code_tree: None,
            derived: Derived::default(),
            now: Utc::now(),
        }
    }

    #[test]
    fn ledger_check_surfaces_every_evidence_violation_as_malformed_evidence() {
        let violations = vec![EvidenceViolation::new(
            EvidenceFailureClass::Malformed,
            "kind=evidence-record/bad.json",
            "missing field `at`",
        )];
        let ctx = ctx_with(Vec::new(), violations);

        let out = LedgerCheck.run(&ctx);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].class, FailureClass::MalformedEvidence);
        assert_eq!(out[0].subject, "kind=evidence-record/bad.json");
    }

    /// The path of a violation has the separator of the machine it was read on.
    #[test]
    fn unread_evidence_is_told_from_other_kinds_with_either_separator() {
        let violation = |subject: &str| {
            EvidenceViolation::new(
                EvidenceFailureClass::RecordDigestMismatch,
                subject,
                "changed",
            )
        };
        let evidence = [
            "kind=evidence/month=2026-12/20261224t000000000z_0a1b2c3d.jsonl:3",
            r"kind=evidence\month=2026-12\20261224t000000000z_0a1b2c3d.jsonl:3",
            "evidence",
        ];
        let others = [
            "kind=review/area=cart/x_0a1b2c3d.json",
            r"kind=review\area=cart\x_0a1b2c3d.json",
        ];
        let ctx = ctx_with(
            Vec::new(),
            evidence
                .iter()
                .chain(&others)
                .map(|s| violation(s))
                .collect(),
        );
        let unread: Vec<String> = unread_evidence(&ctx).map(|v| v.subject).collect();
        assert_eq!(unread, evidence);
    }

    /// s44: the three spec-corpus reads `GateContext::load` performs are
    /// unconditional, so a malformed `kind=scenario` row exists in every
    /// gate run whether or not `spec_coverage` is configured. It MUST
    /// NOT reach this check. If it did, widening the read would turn a
    /// green repo red on upgrade with no policy change — the precise
    /// opposite of the opt-in guarantee.
    #[test]
    fn corpus_violations_are_not_surfaced_by_this_check() {
        let mut ctx = ctx_with(Vec::new(), Vec::new());
        ctx.corpus_violations = vec![(
            RecordKind::Scenario,
            EvidenceViolation::new(
                EvidenceFailureClass::Malformed,
                "scenario",
                "scenario row does not deserialize: missing field `title`",
            ),
        )];

        assert!(
            LedgerCheck.run(&ctx).is_empty(),
            "a corpus read problem is not an evidence-ledger violation"
        );
    }

    #[test]
    fn ledger_check_is_silent_on_a_failing_verdict_alone() {
        // A Divergent verdict is a REPORTED fact via `latest_verdicts`,
        // never a `GateCheck` violation (module doc — no FAILURE_CLASSES
        // member exists for it).
        let now = Utc::now();
        let ctx = ctx_with(
            vec![record_at(
                "s5-trust-spine-gate#1.3",
                "implementer",
                "agent-a",
                EvidenceVerdict::Divergent,
                now,
            )],
            Vec::new(),
        );

        assert!(LedgerCheck.run(&ctx).is_empty());
    }

    #[test]
    fn latest_verdicts_last_wins_by_at_over_a_stale_earlier_record() {
        let earlier = Utc::now() - Duration::days(2);
        let later = Utc::now();
        let evidence = vec![
            record_at(
                "s5-trust-spine-gate#1.3",
                "implementer",
                "agent-a",
                EvidenceVerdict::Divergent,
                earlier,
            ),
            record_at(
                "s5-trust-spine-gate#1.3",
                "implementer",
                "agent-b",
                EvidenceVerdict::Faithful,
                later,
            ),
        ];
        let ctx = ctx_with(evidence, Vec::new());

        let verdicts = latest_verdicts(&ctx);
        assert_eq!(verdicts.len(), 1);
        let entry = verdicts
            .get(&(
                "s5-trust-spine-gate#1.3".to_string(),
                Some("implementer".to_string()),
            ))
            .unwrap();
        assert!(entry.is_green());
        assert_eq!(entry.agent_id, "agent-b");
        assert_eq!(entry.at, later);
    }

    #[test]
    fn latest_verdicts_tracks_distinct_roles_for_the_same_subject_independently() {
        let now = Utc::now();
        let evidence = vec![
            record_at(
                "s5-trust-spine-gate#1.3",
                "implementer",
                "agent-a",
                EvidenceVerdict::Faithful,
                now,
            ),
            record_at(
                "s5-trust-spine-gate#1.3",
                "reviewer",
                "agent-b",
                EvidenceVerdict::Divergent,
                now,
            ),
        ];
        let ctx = ctx_with(evidence, Vec::new());

        let verdicts = latest_verdicts(&ctx);
        assert_eq!(verdicts.len(), 2);
        assert!(verdicts
            .get(&(
                "s5-trust-spine-gate#1.3".to_string(),
                Some("implementer".to_string())
            ))
            .unwrap()
            .is_green());
        assert!(!verdicts
            .get(&(
                "s5-trust-spine-gate#1.3".to_string(),
                Some("reviewer".to_string())
            ))
            .unwrap()
            .is_green());
    }

    #[test]
    fn a_record_with_no_join_key_is_excluded_from_the_verdict_fold() {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent-a", RoleId::parse("implementer").unwrap()),
        );
        let evidence = vec![EvidenceRecord::new(
            envelope,
            None,
            None,
            None,
            EvidenceVerdict::Faithful,
        )];
        let ctx = ctx_with(evidence, Vec::new());

        assert!(latest_verdicts(&ctx).is_empty());
    }

    /// 0.14 (dogfood nyan-omp): a record keyed by BOTH a task and a
    /// scenario is the latest verdict of both cells — before, the task
    /// key shadowed the scenario, so `verifying → shipped` and `canon
    /// status` saw no verdict for scenarios `spec_coverage` counted.
    #[test]
    fn a_task_and_scenario_keyed_record_is_the_verdict_of_both_cells() {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent-a", RoleId::parse("implementer").unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            Some(TaskId::parse("cats#1").unwrap()),
            Some(canon_model::ScenarioId::parse("game.run.01").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        let ctx = ctx_with(vec![record], Vec::new());
        let verdicts = latest_verdicts(&ctx);
        assert_eq!(verdicts.len(), 2, "{verdicts:?}");
        for subject in ["cats#1", "game.run.01"] {
            assert!(
                verdicts
                    .get(&(subject.to_string(), Some("implementer".to_string())))
                    .is_some_and(LedgerEntry::is_green),
                "{subject}"
            );
        }
    }

    /// `verdicts_of` is a key range: every role of one subject in role
    /// order, and not a neighbour whose id merely starts the same.
    #[test]
    fn verdicts_of_reads_one_subjects_cells_and_stops_at_its_neighbours() {
        let now = Utc::now();
        let ctx = ctx_with(
            vec![
                record_at(
                    "a#1",
                    "reviewer",
                    "agent-b",
                    EvidenceVerdict::Divergent,
                    now,
                ),
                record_at(
                    "a#1",
                    "implementer",
                    "agent-a",
                    EvidenceVerdict::Faithful,
                    now,
                ),
                record_at(
                    "a#10",
                    "implementer",
                    "agent-a",
                    EvidenceVerdict::Faithful,
                    now,
                ),
                record_at(
                    "a#0",
                    "implementer",
                    "agent-a",
                    EvidenceVerdict::Faithful,
                    now,
                ),
            ],
            Vec::new(),
        );
        let verdicts = latest_verdicts(&ctx);
        let roles: Vec<Option<&str>> = verdicts_of(verdicts, "a#1")
            .map(|((_, role), _)| role.as_deref())
            .collect();
        assert_eq!(roles, vec![Some("implementer"), Some("reviewer")]);
        assert_eq!(verdicts_of(verdicts, "a#").count(), 0);
        assert_eq!(verdicts_of(verdicts, "a#10").count(), 1);
    }
}
