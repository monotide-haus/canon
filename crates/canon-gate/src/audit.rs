//! Audited outcomes (0.15 D3, TestJack): an external evaluator's
//! re-audit of a scenario's declared success, recorded with `canon
//! evidence add --kind audit`. Canon never generates or runs the audit;
//! it records which evaluator ran and what it concluded, and judges the
//! record.
//!
//! # Two folds, never one
//! An audit record carries `audit` ([`canon_model::EvidenceAudit`]) and
//! is split out of [`GateContext::evidence`] into
//! [`GateContext::audits`] at load, so the DECLARED fold
//! ([`crate::latest_verdicts`] and every check reading `ctx.evidence`)
//! never sees one: an audit sits beside the declared test-run record and
//! never replaces it. This module folds audits on their own, latest per
//! `(project_id, scenario_id)` ([`latest_audits`]).
//!
//! # `false-success`, always on
//! A scenario whose latest audit is `refuted` is [`FailureClass::FalseSuccess`]
//! ([`AuditCheck`]), whatever its declared verdict says and whether or not
//! `audit-missing` sampled it: a refutation is a recorded
//! fact, and hiding it because the policy did not ask would be the silent
//! false success this class exists to surface. Only a newer audit clears it.
//!
//! # `audit-missing`: a deterministic sample
//! Under the lint rule `audit-missing` (`rate`, `seed`, `scope`), every
//! in-scope scenario [`AuditSample::draws`] selects needs
//! a latest audit that is not `indeterminate`; a missing or indeterminate
//! one is `uncovered-cell` with an audit detail ([`obligation_violation`]).
//! The scope is a list of subject statuses (default `[verifying, shipped]`)
//! or `all`, and `lint.exclude_lanes` removes scenarios first.

use std::collections::BTreeMap;

use canon_model::{
    AuditResult, EvidenceRecord, ProjectId, Scenario, ScenarioId, Subject, SubjectStatus,
};

use crate::asked::{asks, at_target, missing_since, status_of, statuses};
use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
use crate::lint::options::AuditRate;
use crate::lint::{At, Level, Options, RuleId, Settings};
use crate::spec_coverage::{latest_by_scenario, latest_scenarios, subject_scenarios};

/// The latest audit record per `(project_id, scenario_id)`. An audit
/// without both keys joins no scenario and is skipped (the CLI never
/// writes one).
pub fn latest_audits(ctx: &GateContext) -> BTreeMap<(ProjectId, ScenarioId), &EvidenceRecord> {
    latest_by_scenario(&ctx.audits)
}

/// The always-on audit check: `false-success` for every scenario whose
/// latest audit is `refuted` (module doc).
#[derive(Debug)]
pub struct AuditCheck;

impl GateCheck for AuditCheck {
    fn name(&self) -> &'static str {
        "audit"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        latest_audits(ctx)
            .into_iter()
            .filter_map(|((_, scenario_id), record)| false_success(scenario_id.as_str(), record))
            .collect()
    }
}

/// `Some(false-success)` when `record` (a scenario's latest audit) is
/// `refuted`. When the refutation bound counterexamples, the detail names
/// them; a newer audit replaces the refutation and binds what it names.
pub fn false_success(scenario_id: &str, record: &EvidenceRecord) -> Option<Violation> {
    let audit = record
        .audit
        .as_ref()
        .filter(|a| a.result == AuditResult::Refuted)?;
    let counterexamples = counterexample_paths(record);
    let listed = if counterexamples.is_empty() {
        String::new()
    } else {
        format!(", counterexamples: {}", counterexamples.join(", "))
    };
    Some(Violation::new(
        FailureClass::FalseSuccess,
        scenario_id,
        format!(
            "latest audit refuted this scenario's declared success (evaluator `{}` {}, sha256 {}{listed}); a declared faithful verdict does not override it — fix the behavior, re-attest, and record the evaluator's new audit with `canon evidence audit <SCENARIO_ID>`",
            audit.evaluator_id, audit.evaluator_version, audit.evaluator_digest
        ),
    ))
}

/// The files an audit record binds, in binding order, consecutive repeats
/// folded.
fn counterexample_paths(record: &EvidenceRecord) -> Vec<&str> {
    let mut paths: Vec<&str> = record.attachments.iter().map(|a| a.path.as_str()).collect();
    paths.dedup();
    paths
}

/// `value` as one POSIX shell word: bare when it is made only of
/// characters no shell treats specially, else single-quoted with each
/// `'` written as `'\''`.
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./:=@%+,".contains(&b))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// Where a sampled scenario's audit stands.
#[derive(Debug, Clone, Copy)]
pub enum AuditState<'a> {
    Missing,
    Indeterminate(&'a EvidenceRecord),
    Confirmed(&'a EvidenceRecord),
    Refuted(&'a EvidenceRecord),
}

impl AuditState<'_> {
    /// Whether the sample still owes an audit (missing or indeterminate).
    pub fn is_owed(&self) -> bool {
        matches!(self, AuditState::Missing | AuditState::Indeterminate(_))
    }

    /// `missing`, `indeterminate`, `confirmed`, or `refuted`.
    pub fn as_str(&self) -> &'static str {
        match self {
            AuditState::Missing => "missing",
            AuditState::Indeterminate(_) => "indeterminate",
            AuditState::Confirmed(_) => "confirmed",
            AuditState::Refuted(_) => "refuted",
        }
    }
}

/// One in-scope scenario the `audit-missing` sample selected.
#[derive(Debug, Clone, Copy)]
pub struct AuditObligation<'a> {
    pub scenario: &'a Scenario,
    pub state: AuditState<'a>,
}

/// What `audit-missing` asks under one policy.
#[derive(Debug, Clone)]
pub struct AuditSample {
    rate: AuditRate,
    /// Mixed into the sampling hash, so a repository can draw its sample again on purpose.
    seed: String,
}

impl AuditSample {
    /// The sample `settings` draw; `None` where the rule is off.
    pub fn of(settings: &Settings) -> Option<Self> {
        let setting = settings.rule(RuleId::AUDIT_MISSING);
        match &setting.options {
            Options::Audit {
                rate: Some(rate),
                seed,
                ..
            } if setting.level != Level::Off => Some(Self {
                rate: *rate,
                seed: seed.clone(),
            }),
            _ => None,
        }
    }

    pub fn rate(&self) -> f64 {
        self.rate.get()
    }

    pub fn seed(&self) -> &str {
        &self.seed
    }

    /// Whether `scenario` is drawn, whatever its subject and lane.
    pub fn draws(&self, scenario: &Scenario) -> bool {
        self.samples(scenario.project_id.as_str(), scenario.scenario_id.as_str())
    }

    /// The scenario is drawn iff the first 8 bytes of
    /// `sha256(seed || 0x00 || project_id || 0x00 || scenario_id)`,
    /// read as a big-endian u64, are less than `rate * 2^64` (computed
    /// exactly: `rate * 2^64` is exact in binary floating point, and an
    /// integer `v` is below it iff `v < ceil(rate * 2^64)`). A rate of 0
    /// draws nothing; a rate of 1 draws everything.
    fn samples(&self, project_id: &str, scenario_id: &str) -> bool {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(self.seed.as_bytes());
        hasher.update([0u8]);
        hasher.update(project_id.as_bytes());
        hasher.update([0u8]);
        hasher.update(scenario_id.as_bytes());
        let digest = hasher.finalize();
        let mut head = [0u8; 8];
        head.copy_from_slice(&digest[..8]);
        let value = u128::from(u64::from_be_bytes(head));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "rate is in (0, 1], so the scaled, ceiled value is in (0, 2^64] and fits u128"
        )]
        let threshold = (self.rate.get() * 18_446_744_073_709_551_616.0).ceil() as u128;
        value < threshold
    }
}

/// Whether `settings` want an audit of `scenario`, whose subject is at `status`.
fn wants_audit(settings: &Settings, scenario: &Scenario, status: Option<SubjectStatus>) -> bool {
    asks(settings, RuleId::AUDIT_MISSING, scenario, status)
        && AuditSample::of(settings).is_some_and(|sample| sample.draws(scenario))
}

/// Every sampled, in-scope scenario (latest generation, in key order)
/// and its audit state, by the policy in force.
pub fn sampled(ctx: &GateContext) -> Vec<AuditObligation<'_>> {
    let now = ctx.policy.lint.settings_at(At::Now);
    if AuditSample::of(now).is_none() {
        return Vec::new();
    }
    let statuses = statuses(ctx);
    let audits = latest_audits(ctx);
    latest_scenarios(ctx)
        .into_iter()
        .filter(|scenario| wants_audit(now, scenario, status_of(&statuses, scenario)))
        .map(|scenario| AuditObligation {
            scenario,
            state: state_of(&audits, scenario),
        })
        .collect()
}

fn state_of<'a>(
    audits: &BTreeMap<(ProjectId, ScenarioId), &'a EvidenceRecord>,
    scenario: &Scenario,
) -> AuditState<'a> {
    let key = (scenario.project_id.clone(), scenario.scenario_id.clone());
    match audits.get(&key).copied() {
        None => AuditState::Missing,
        Some(record) => match record.audit.as_ref().map(|a| a.result) {
            Some(AuditResult::Confirmed) => AuditState::Confirmed(record),
            Some(AuditResult::Refuted) => AuditState::Refuted(record),
            Some(AuditResult::Indeterminate) | None => AuditState::Indeterminate(record),
        },
    }
}

/// The violation of `audit-missing` for `obligation`, a scenario the policy in force samples: it still owes an audit. A
/// refuted one is already `false-success` ([`AuditCheck`]); a confirmed one owes nothing. `asked` is whether given
/// settings want the audit, and `at` since when it is owed.
fn obligation_violation(
    ctx: &GateContext,
    obligation: &AuditObligation<'_>,
    at: impl FnOnce() -> At,
    asked: impl Fn(&Settings) -> bool,
) -> Option<Violation> {
    let sample = AuditSample::of(ctx.policy.lint.settings_at(At::Now))?;
    let sample = format!(
        "sampled for audit by `audit-missing` (rate {}, seed `{}`)",
        sample.rate(),
        sample.seed()
    );
    let detail = match obligation.state {
        AuditState::Missing => format!(
            "{sample} and has no audit record — an external evaluator must re-audit it; record its result with `canon evidence audit <SCENARIO_ID>`"
        ),
        AuditState::Indeterminate(record) => {
            let (id, version) = record.audit.as_ref().map_or(("?", "?"), |a| {
                (a.evaluator_id.as_str(), a.evaluator_version.as_str())
            });
            format!(
                "{sample}, but its latest audit is indeterminate (evaluator `{id}` {version}) — an undecided audit is not an audit; have the evaluator re-audit it"
            )
        }
        AuditState::Confirmed(_) | AuditState::Refuted(_) => return None,
    };
    let id = obligation.scenario.scenario_id.as_str();
    let level = ctx.lint(RuleId::AUDIT_MISSING, at, id, asked)?;
    Some(Violation::new(FailureClass::UncoveredCell, id, detail).lint(RuleId::AUDIT_MISSING, level))
}

/// The corpus-wide rule `canon gate check` applies.
pub(crate) fn evaluate(ctx: &GateContext) -> Vec<Violation> {
    let statuses = statuses(ctx);
    sampled(ctx)
        .iter()
        .filter_map(|obligation| {
            let scenario = obligation.scenario;
            obligation_violation(
                ctx,
                obligation,
                || At::Record(missing_since(ctx, scenario)),
                |settings| wants_audit(settings, scenario, status_of(&statuses, scenario)),
            )
        })
        .collect()
}

/// The audit rule `canon subjects move <id> --to shipped` applies: every
/// owned scenario whose latest audit is refuted (`false-success`, always),
/// and — when the scope of `audit-missing` holds `target` — every owned, sampled
/// scenario that still owes an audit. The same [`false_success`] and
/// [`obligation_violation`] the gate uses, so the two cannot disagree.
pub fn subject_audit_gaps(
    ctx: &GateContext,
    subject: &Subject,
    target: SubjectStatus,
) -> Vec<Violation> {
    let owned = subject_scenarios(ctx, &subject.subject_id);
    let audits = latest_audits(ctx);
    let mut violations: Vec<Violation> = owned
        .iter()
        .filter_map(|s| {
            audits
                .get(&(s.project_id.clone(), s.scenario_id.clone()))
                .and_then(|record| false_success(s.scenario_id.as_str(), record))
        })
        .collect();
    violations.extend(owned.into_iter().filter_map(|scenario| {
        obligation_violation(
            ctx,
            &AuditObligation {
                scenario,
                state: state_of(&audits, scenario),
            },
            || at_target(subject, target, || missing_since(ctx, scenario)),
            |settings| wants_audit(settings, scenario, Some(target)),
        )
    }));
    violations
}

#[cfg(test)]
mod tests {

    use canon_model::{
        Actor, Envelope, EvidenceAudit, EvidenceVerdict, RecordKind, RoleId, SpecDigest,
    };
    use chrono::Utc;

    use super::*;
    use crate::context::GateCtx;
    use crate::ledger::latest_verdicts;
    use crate::lint::LintPolicy;
    use crate::policy::PolicyResolution;
    use crate::{Derived, set_aside::SetAside};
    use std::collections::BTreeSet;

    fn sample(rate: f64, seed: &str) -> AuditSample {
        AuditSample {
            rate: AuditRate::new(rate).unwrap(),
            seed: seed.to_string(),
        }
    }

    fn record(
        scenario: &str,
        verdict: EvidenceVerdict,
        audit: Option<AuditResult>,
        offset: i64,
    ) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now() + chrono::Duration::seconds(offset),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let record = EvidenceRecord::new(
            envelope,
            None,
            Some(ScenarioId::parse(scenario).unwrap()),
            None,
            verdict,
        )
        .with_project_id(ProjectId::parse("root").unwrap());
        match audit {
            Some(result) => record.with_audit(EvidenceAudit {
                evaluator_id: "ev".into(),
                evaluator_version: "1".into(),
                evaluator_digest: "b".repeat(64),
                result,
            }),
            None => record,
        }
    }

    fn ctx(records: Vec<EvidenceRecord>, sample: Option<AuditSample>) -> GateContext {
        let (audits, evidence) = records.into_iter().partition(EvidenceRecord::is_audit);
        let envelope = Envelope::new(
            1,
            RecordKind::Scenario,
            Utc::now(),
            Actor::new("canon", RoleId::parse("implementer").unwrap()),
        );
        let scenario = Scenario::new(
            envelope,
            ProjectId::parse("root").unwrap(),
            ScenarioId::parse("shop.cart.02").unwrap(),
            "t",
            "d",
            SpecDigest::of(b"x"),
        );
        GateContext {
            ctx: GateCtx {
                repo: "/tmp/repo".into(),
                ledger_root: "/tmp/repo/.canon/ledger".into(),
            },
            policy: PolicyResolution {
                lint: sample.map_or_else(LintPolicy::default, |sample| {
                    LintPolicy::always(&format!(
                        "{{ rules: {{ audit-missing: {{ level: error, options: {{ rate: {}, seed: \"{}\", scope: all }} }} }} }}",
                        sample.rate(),
                        sample.seed()
                    ))
                }),
                ..PolicyResolution::default()
            },
            evidence,
            audits,
            scenarios: vec![scenario],
            divergences: Vec::new(),
            subjects: Vec::new(),
            changes: Vec::new(),
            reviews: Vec::new(),
            findings: Vec::new(),
            violations: Vec::new(),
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
            ci_runs: Vec::new(),
            promoted_operations: std::collections::BTreeSet::new(),
            code_tree: None,
            derived: Derived::default(),
            now: Utc::now(),
        }
    }

    /// The documented formula, pinned on known vectors: the first 8
    /// bytes of sha256("canon-0.15" 0x00 "root" 0x00 id), big-endian,
    /// below rate * 2^64.
    #[test]
    fn sampling_is_the_documented_hash_threshold() {
        let ra = sample(0.5, "canon-0.15");
        let sampled: Vec<&str> = [
            "shop.cart.01",
            "shop.cart.02",
            "shop.cart.03",
            "shop.cart.04",
            "shop.cart.05",
            "shop.cart.06",
        ]
        .into_iter()
        .filter(|id| ra.samples("root", id))
        .collect();
        assert_eq!(sampled, ["shop.cart.02", "shop.cart.05", "shop.cart.06"]);
        assert!(
            !sample(0.5, "s1").samples("root", "shop.cart.02"),
            "the seed re-draws the sample"
        );
        assert!(
            !sample(0.5, "canon-0.15").samples("other", "shop.cart.02"),
            "the project is part of the key"
        );
        assert!(
            (0..50).all(|n| !sample(0.0, "x").samples("root", &format!("a.b.{n:02}"))),
            "rate 0 samples nothing"
        );
        assert!(
            (0..50).all(|n| sample(1.0, "x").samples("root", &format!("a.b.{n:02}"))),
            "rate 1 samples everything"
        );
        assert!(
            AuditRate::new(1.01).is_none()
                && AuditRate::new(-0.1).is_none()
                && AuditRate::new(f64::NAN).is_none()
        );
    }

    /// An audit never displaces the declared verdict, and a refuted
    /// latest audit is `false-success` beside a faithful one.
    #[test]
    fn a_refuted_audit_sits_beside_the_declared_verdict_as_false_success() {
        let c = ctx(
            vec![
                record("shop.cart.02", EvidenceVerdict::Faithful, None, 0),
                record(
                    "shop.cart.02",
                    EvidenceVerdict::Divergent,
                    Some(AuditResult::Refuted),
                    5,
                ),
            ],
            None,
        );
        let verdicts = latest_verdicts(&c);
        assert_eq!(verdicts.len(), 1);
        assert!(
            verdicts
                .values()
                .all(|e| e.verdict == EvidenceVerdict::Faithful),
            "{verdicts:?}"
        );
        let violations = AuditCheck.run(&c);
        assert_eq!(violations.len(), 1);
        assert_eq!(
            (violations[0].class, violations[0].subject.as_str()),
            (FailureClass::FalseSuccess, "shop.cart.02")
        );
    }

    /// gate.check.65: a drop path is one shell word: bare when nothing in
    /// it is special to a shell, single-quoted otherwise.
    #[test]
    fn drop_paths_are_shell_quoted() {
        assert_eq!(shell_quote("reports/counter.xml"), "reports/counter.xml");
        assert_eq!(shell_quote("reports/a b.xml"), "'reports/a b.xml'");
        assert_eq!(shell_quote("it's;$(x).xml"), r"'it'\''s;$(x).xml'");
        assert_eq!(shell_quote(""), "''");
    }

    /// The latest audit decides: a newer confirmed audit clears a
    /// refutation, and a newer indeterminate one leaves a sampled
    /// scenario owing an audit.
    #[test]
    fn the_latest_audit_decides() {
        let refuted_then_confirmed = ctx(
            vec![
                record(
                    "shop.cart.02",
                    EvidenceVerdict::Divergent,
                    Some(AuditResult::Refuted),
                    0,
                ),
                record(
                    "shop.cart.02",
                    EvidenceVerdict::Faithful,
                    Some(AuditResult::Confirmed),
                    5,
                ),
            ],
            None,
        );
        assert!(AuditCheck.run(&refuted_then_confirmed).is_empty());

        let ra = sample(1.0, "");
        let indeterminate = ctx(
            vec![record(
                "shop.cart.02",
                EvidenceVerdict::NotApplicable,
                Some(AuditResult::Indeterminate),
                0,
            )],
            Some(ra.clone()),
        );
        let owed = evaluate(&indeterminate);
        assert_eq!(owed.len(), 1);
        assert_eq!(owed[0].class, FailureClass::UncoveredCell, "{owed:?}");

        let missing = ctx(Vec::new(), Some(ra));
        assert_eq!(evaluate(&missing).len(), 1);
    }
}
