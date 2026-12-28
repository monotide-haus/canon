//! The static coverage check (design decision 1/D3a): does a
//! policy-required evidence CELL exist at all, independent of whether
//! it passed. Generalizes `tools/parity.py`'s `_required_platforms`/
//! `_allowed_lanes`/`_required_lanes` → uncovered-cell pipeline
//! (the donor parity-harness audit's policy-derivation notes §3.1,
//! static-gate notes §3.2/spec.md "Required cell with no evidence fails
//! coverage") over this crate's own corpus shape.
//!
//! # Generalizing the "fact" side to an `EvidenceRecord`-only corpus
//! parity.py derives required cells from a `Scenario`'s own TAGS
//! (`design_review_risk`/`risk_platforms` intersected against a tag
//! `frozenset` — policy-derivation.md §3.1/3.4: "`(artifact, policy) ->
//! derived-set`, no I/O, no global state"). `GateContext` (this crate's
//! FROZEN corpus type, `context.rs`) carries no separate
//! tagged-artifact type — only `evidence: Vec<EvidenceRecord>` — and
//! [`PolicyResolution`]'s own CEL contract is built for exactly that
//! shape ("Every predicate's `record` variable is one
//! `canon_model::EvidenceRecord`'s own `serde_json::to_value(...)`",
//! `policy.rs` module doc). This check therefore reads
//! [`PolicyResolution::risk_routing`]'s keys as the required-cell
//! vocabulary (parity.py's `design-review`/`code-review`/`unit-test`/
//! `e2e-patrol` lane set, generalized to an open, repo-declared string
//! set — `policy.rs`'s own doc: "each key resolves to a boolean (does
//! this routing rule apply)") and evaluates each rule against the
//! artifact's OWN already-submitted evidence (never a synthetic/absent
//! record — a rule can only be proven to apply using a record that
//! actually exists) to decide whether a cell is REQUIRED; a required
//! cell is COVERED when at least one of the artifact's records was
//! authored by the matching role. A policy diff alone (adding a
//! `risk_routing` key) therefore tightens coverage for every existing
//! artifact with zero corpus edits — the literal acceptance criterion
//! (spec.md "Policy change alone tightens coverage",
//! policy-derivation.md's P4 example: "reviewing and merging one line
//! ... mechanically adds ... required cells to every scenario ... — no
//! ... file is touched, no scenario is re-tagged").
//!
//! # What this check does NOT do
//! Coverage is "a test exists", never "a test passed" (design decision
//! 1: "'A test exists' and 'a test passed' are different facts with
//! different staleness windows") — this check never inspects
//! [`canon_model::EvidenceRecord::verdict`]; a `Divergent` record still
//! satisfies coverage for its role. [`crate::ledger`] (D3b, dynamic)
//! is the SEPARATE pass that reads verdicts.
//!
//! # Interface gap: a genuinely zero-evidence artifact is undiscoverable
//! This check can only enumerate join-key artifacts that appear
//! SOMEWHERE in `ctx.evidence` (there is no external Task/Scenario
//! registry in the frozen `GateContext` shape to discover an artifact
//! with LITERALLY zero submitted evidence). A gated task that has
//! never received any evidence at all is `gated-task-completion`'s
//! territory instead (`unevidenced-flip`, task 3.2's `canon tasks done`
//! check, which resolves the task row via the join spine directly
//! rather than the ledger) — the two checks are deliberately
//! complementary, not overlapping: this module answers "given
//! something IS being evidenced, is every required role present";
//! `gated-task-completion` answers "does this specific gated task have
//! ANY evidence before its checkbox may flip".

use std::collections::BTreeMap;

use canon_model::EvidenceRecord;

use crate::context::{GateCheck, GateContext};
use crate::failure_class::{FailureClass, Violation};
use crate::lint::{At, Level, RuleId, Settings};

/// One coverage cell's join-spine identity — a `task_id` (join-spine
/// table: "task ↔ evidence ↔ trajectory") or a `scenario_id` (join-spine
/// table: "spec ↔ test ↔ ledger ↔ divergence"). A record carrying both
/// answers both cells ([`CellSubject::all_of`]); [`CellSubject::of`]
/// picks the task cell first, and only NAMES a record (the artifact
/// check's violation subject), never groups records into cells. A record with
/// neither carries no coverage subject at all and is excluded from
/// this check (module doc's interface-gap note) — it is not, itself, a
/// violation; a bare `run`/`event`-shaped evidence record with no join
/// key is out of `uncovered-cell`'s scope entirely. `pub(crate)`: the
/// SAME subject identity [`crate::ledger`]'s verdict fold and
/// [`crate::staleness`]'s per-cell staleness check reuse — one
/// definition, never three independently hand-rolled `task_id`-or-
/// `scenario_id` fallbacks drifting relative to each other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CellSubject {
    Task(String),
    Scenario(String),
}

impl CellSubject {
    pub(crate) fn of(record: &EvidenceRecord) -> Option<Self> {
        if let Some(task_id) = &record.task_id {
            Some(CellSubject::Task(task_id.to_string()))
        } else {
            record
                .scenario_id
                .as_ref()
                .map(|scenario_id| CellSubject::Scenario(scenario_id.to_string()))
        }
    }

    /// EVERY cell a record answers (0.14): its task cell AND its scenario
    /// cell when it carries both keys. One attestation answering two
    /// joins counts for both — [`crate::ledger::latest_verdicts`] reads
    /// this, so a task+scenario record gives its scenario a verdict for
    /// `spec_coverage`, the `verifying → shipped` gate and `canon status`.
    /// Every per-cell check (coverage, staleness, risk, the ledger fold)
    /// groups by this, so the gate and the ship decision judge the same
    /// cells; a record failing in both cells is reported once per cell,
    /// each violation naming its own cell as the subject.
    pub(crate) fn all_of(record: &EvidenceRecord) -> impl Iterator<Item = Self> + '_ {
        record
            .task_id
            .iter()
            .map(|task_id| CellSubject::Task(task_id.to_string()))
            .chain(
                record
                    .scenario_id
                    .iter()
                    .map(|scenario_id| CellSubject::Scenario(scenario_id.to_string())),
            )
    }

    /// The `Violation::subject` this cell's violations cite.
    pub(crate) fn as_str(&self) -> &str {
        match self {
            CellSubject::Task(s) | CellSubject::Scenario(s) => s,
        }
    }
}

/// The static coverage check (D3a) — one [`GateCheck`] emitting
/// [`FailureClass::UncoveredCell`] for every (artifact, required-role)
/// pair `ctx.policy.risk_routing` derives as required but with no
/// matching-role evidence record (module doc).
#[derive(Debug)]
pub struct CoverageCheck;

impl GateCheck for CoverageCheck {
    fn name(&self) -> &'static str {
        "coverage"
    }

    fn run(&self, ctx: &GateContext) -> Vec<Violation> {
        // Group every well-formed record by its coverage subject
        // (module doc's `CellSubject`) — records with neither
        // `task_id` nor `scenario_id` are simply not a coverage
        // subject and never enter a group.
        // No `risk_routing` rule, no required cell: nothing to report.
        if ctx.policy.risk_routing.is_empty()
            || ctx.policy.lint.now(RuleId::EVIDENCE_ROLE).level == Level::Off
        {
            return Vec::new();
        }
        let mut groups: BTreeMap<CellSubject, Vec<&EvidenceRecord>> = BTreeMap::new();
        // A task+scenario record answers BOTH cells (`all_of`), the same
        // keying `crate::ledger::latest_verdicts` uses, so coverage and
        // the ship decision judge the same cells.
        //
        // A rule applies when ANY record of the artifact proves it, and
        // a role is covered when ANY record carries it: superseded
        // records count, so this reads the archive too (`crate::history`).
        let history = crate::history::evidence_history(ctx);
        for record in history.iter() {
            for subject in CellSubject::all_of(record) {
                groups.entry(subject).or_default().push(record);
            }
        }

        let mut violations = Vec::new();
        for (subject, records) in &groups {
            // Each record's JSON, converted once and read by every role.
            let bodies: Vec<(&EvidenceRecord, serde_json::Value)> = records
                .iter()
                .filter_map(|record| Some((*record, serde_json::to_value(record).ok()?)))
                .collect();
            for role in ctx.policy.risk_routing.keys() {
                if has_matching_role_record(role, records) {
                    continue;
                }
                // The cell is judged by the routing in force when its newest record was written.
                let newest = records.iter().map(|record| record.envelope.at).max();
                let level = ctx.lint(
                    RuleId::EVIDENCE_ROLE,
                    || newest.map_or(At::Now, At::Record),
                    &format!("{}:{role}", subject.as_str()),
                    // A routing that does not apply (or whose predicate failed to evaluate against every one of the
                    // records) declares the cell irrelevant to this artifact — not required, not a violation.
                    |settings| rule_applies_to_any(role, &bodies, settings),
                );
                violations.extend(level.map(|level| {
                    Violation::new(
                        FailureClass::UncoveredCell,
                        subject.as_str(),
                        format!(
                            "policy-required cell '{role}' has no matching-role evidence record"
                        ),
                    )
                    .lint(RuleId::EVIDENCE_ROLE, level)
                }));
            }
        }
        violations
    }
}

/// Does the `role` routing rule of `settings` apply to this artifact —
/// proven by evaluating it against ANY one of the artifact's OWN
/// already-submitted records (module doc: a rule can only be
/// evaluated against a record that exists; there is no synthetic
/// "would-be" record to test an absent cell against). A record that
/// fails to deserialize into JSON, or a rule whose CEL evaluation
/// itself errors, is treated as "does not prove the rule applies" —
/// never a check-crashing `Err` (design §7, the same fail-soft-per-record
/// discipline [`crate::context::GateCheck::run`]'s own doc mandates).
fn rule_applies_to_any(
    role: &str,
    bodies: &[(&EvidenceRecord, serde_json::Value)],
    settings: &Settings,
) -> bool {
    let Some(rule) = settings.risk_routing().get(role) else {
        return false;
    };
    bodies
        .iter()
        .any(|(record, json)| matches!(rule.resolve(json, record.envelope.at), Ok(true)))
}

/// Whether any of this artifact's records was authored by an actor
/// whose `role` string matches `role` exactly (`policy.yaml`'s
/// `risk_routing` key IS the required role name — module doc).
fn has_matching_role_record(role: &str, records: &[&EvidenceRecord]) -> bool {
    records.iter().any(|record| {
        record
            .envelope
            .actor
            .role
            .as_ref()
            .is_some_and(|actor_role| actor_role.as_str() == role)
    })
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Envelope, EvidenceVerdict, RecordKind, RoleId, TaskId};
    use chrono::Utc;

    use super::*;
    use crate::context::GateCtx;
    use crate::policy::{PolicyField, PolicyResolution, StalenessPolicy};
    use crate::{set_aside::SetAside, Derived};
    use std::collections::BTreeSet;

    fn record(task: &str, role: &str, verdict: EvidenceVerdict) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse(role).unwrap()),
        );
        EvidenceRecord::new(
            envelope,
            Some(TaskId::parse(task).unwrap()),
            None,
            None,
            verdict,
        )
    }

    fn policy_with_required_roles(roles: &[&str]) -> PolicyResolution {
        let risk_routing: BTreeMap<String, PolicyField<bool>> = roles
            .iter()
            .map(|r| (r.to_string(), PolicyField::Flat(true)))
            .collect();
        PolicyResolution {
            trust_required: BTreeMap::new(),
            trust_sample: BTreeMap::new(),
            staleness: StalenessPolicy {
                mode: crate::policy::StalenessMode::Require,
                max_commits_behind: PolicyField::Flat(50),
                surface_scoped: PolicyField::Flat(true),
            },
            lint: crate::lint::LintPolicy::always("{}").with_risk_routing(&risk_routing),
            risk_routing,
            risk_tiers: BTreeMap::new(),
            spec_coverage: None,
            evidence_binding: None,
            reviews: None,
            test_targets: crate::policy::TestTargetsMode::default(),
            diagnostics: Vec::new(),
        }
    }

    /// The three spec-corpus vectors are empty here on purpose: this
    /// module's check reads `ctx.evidence` only, and a coverage test
    /// that populated them would be asserting `crate::spec_coverage`'s
    /// behavior instead of its own.
    fn ctx_with(policy: PolicyResolution, evidence: Vec<EvidenceRecord>) -> GateContext {
        GateContext {
            ctx: GateCtx {
                repo: "/tmp/repo".into(),
                ledger_root: "/tmp/repo/.canon/ledger".into(),
            },
            policy,
            evidence,
            audits: Vec::new(),
            scenarios: Vec::new(),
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
            promoted_operations: std::collections::BTreeSet::new(),
            code_tree: None,
            derived: Derived::default(),
            now: Utc::now(),
        }
    }

    #[test]
    fn uncovered_cell_fires_when_a_required_role_has_no_matching_record() {
        let policy = policy_with_required_roles(&["reviewer"]);
        // implementer evidence exists, but policy also requires a
        // "reviewer"-role record for the same task — none exists.
        let evidence = vec![record(
            "s5-trust-spine-gate#1.2",
            "implementer",
            EvidenceVerdict::Faithful,
        )];
        let ctx = ctx_with(policy, evidence);

        let violations = CoverageCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].class, FailureClass::UncoveredCell);
        assert_eq!(violations[0].subject, "s5-trust-spine-gate#1.2");
        assert!(violations[0].detail.contains("reviewer"));
    }

    #[test]
    fn a_matching_role_record_satisfies_coverage_regardless_of_verdict() {
        let policy = policy_with_required_roles(&["implementer"]);
        // Divergent (a FAILING verdict) still satisfies COVERAGE —
        // coverage is "a test exists", never "a test passed" (module
        // doc; design decision 1).
        let evidence = vec![record(
            "s5-trust-spine-gate#1.2",
            "implementer",
            EvidenceVerdict::Divergent,
        )];
        let ctx = ctx_with(policy, evidence);

        assert!(CoverageCheck.run(&ctx).is_empty());
    }

    #[test]
    fn no_risk_routing_rules_means_zero_required_cells_fail_soft_default() {
        let policy = policy_with_required_roles(&[]);
        let evidence = vec![record(
            "s5-trust-spine-gate#1.2",
            "implementer",
            EvidenceVerdict::Faithful,
        )];
        let ctx = ctx_with(policy, evidence);

        assert!(CoverageCheck.run(&ctx).is_empty());
    }

    #[test]
    fn a_policy_diff_alone_tightens_coverage_with_no_artifact_edits() {
        // spec.md "Policy change alone tightens coverage": the SAME
        // evidence corpus, only the policy's risk_routing set grows.
        let evidence = vec![record(
            "s5-trust-spine-gate#1.2",
            "implementer",
            EvidenceVerdict::Faithful,
        )];

        let before = ctx_with(
            policy_with_required_roles(&["implementer"]),
            evidence.clone(),
        );
        assert!(
            CoverageCheck.run(&before).is_empty(),
            "implementer-only requirement is already satisfied"
        );

        let after = ctx_with(
            policy_with_required_roles(&["implementer", "reviewer"]),
            evidence,
        );
        let violations = CoverageCheck.run(&after);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].subject, "s5-trust-spine-gate#1.2");
    }

    #[test]
    fn distinct_task_ids_are_checked_independently() {
        let policy = policy_with_required_roles(&["reviewer"]);
        let evidence = vec![
            record(
                "s5-trust-spine-gate#1.2",
                "implementer",
                EvidenceVerdict::Faithful,
            ),
            record(
                "s5-trust-spine-gate#1.3",
                "reviewer",
                EvidenceVerdict::Faithful,
            ),
        ];
        let ctx = ctx_with(policy, evidence);

        let violations = CoverageCheck.run(&ctx);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].subject, "s5-trust-spine-gate#1.2");
    }

    #[test]
    fn a_record_with_no_join_key_is_excluded_from_coverage_entirely() {
        let policy = policy_with_required_roles(&["reviewer"]);
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let evidence = vec![EvidenceRecord::new(
            envelope,
            None,
            None,
            None,
            EvidenceVerdict::Faithful,
        )];
        let ctx = ctx_with(policy, evidence);

        assert!(
            CoverageCheck.run(&ctx).is_empty(),
            "a record with neither task_id nor scenario_id has no coverage subject to check"
        );
    }

    /// 0.14 review: a task+scenario record answers both cells, so a
    /// missing required role fails BOTH — each violation naming its own
    /// cell — exactly the cells the ledger fold and the ship gate credit.
    #[test]
    fn a_task_and_scenario_record_missing_a_required_role_fails_both_cells() {
        let mut both = record("cats#1", "implementer", EvidenceVerdict::Faithful);
        both.scenario_id = Some(canon_model::ScenarioId::parse("game.run.01").unwrap());
        let ctx = ctx_with(policy_with_required_roles(&["reviewer"]), vec![both]);
        let subjects: Vec<String> = CoverageCheck
            .run(&ctx)
            .into_iter()
            .map(|v| v.subject)
            .collect();
        assert_eq!(
            subjects,
            vec!["cats#1".to_string(), "game.run.01".to_string()]
        );
    }
}
