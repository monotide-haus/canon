//! `spec_coverage.require_proof` (0.56): the newest declared evidence of a scenario must prove at
//! least the level the scenario's `@proof` tag names.
//!
//! # What is judged
//! The levels are the closed, ordered set [`ProofLevel`] (`package < stack < live`); a scenario
//! with no `@proof` tag is `package`, and a record with no `proof` is `package`. For every
//! in-scope scenario ([`RequireProof::scope`], then `exclude_lanes`) that has declared evidence,
//! its newest declared record (the one with the latest `at`; an audit is a separate fold and never
//! the newest) is read, and the scenario's one violation is:
//!
//! | reason | the scenario is | the newest record ... | class |
//! |---|---|---|---|
//! | `live_proof_missing` | `@proof:live` | is not `live`, or names no environment | `uncovered-cell` |
//! | `stack_proof_missing` | `@proof:stack` | is `package` | `uncovered-cell` |
//!
//! A scenario whose `@proof:` tag is outside the set is `proof_tag_invalid` (`uncovered-cell`, no evidence needed).
//!
//! `live` evidence also satisfies `stack`. A `package` scenario is never judged here. A scenario
//! with no declared evidence at all is not judged either: `require_evidence` says it. A newer
//! `package` record after a `live` one reopens the scenario, as a newer person's record reopens
//! `require_ci_run`.
//!
//! # One function, three readers
//! [`scenario_violation`] is the only place a scenario is judged. `canon gate check`
//! ([`evaluate`] under `mode: require`, [`advisories`] under `mode: warn`), the `verifying →
//! shipped` guard and `canon status`' red flag ([`subject_violations`]) all call it, so they
//! cannot disagree. `--override-reason` does not waive it.

use canon_model::{EvidenceRecord, ProofLevel, Scenario, SubjectId, SubjectStatus};

use crate::context::GateContext;
use crate::failure_class::{FailureClass, Violation};
use crate::freshness::{latest_evidence, scenario_evidence};
use crate::policy::{ProofMode, RequireProof, SpecCoverage};
use crate::spec_coverage::{
    latest_scenarios, latest_subjects, scope_decision, subject_scenarios, ScopeDecision,
};

/// The reason a scenario's newest evidence proves less than its `@proof` tag asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// A `@proof:live` scenario whose newest evidence is not live evidence naming its environment.
    LiveProofMissing,
    /// A `@proof:stack` scenario whose newest evidence is `package`.
    StackProofMissing,
}

impl Gap {
    /// The reason's name, as the violation's detail spells it.
    pub fn reason(self) -> &'static str {
        match self {
            Gap::LiveProofMissing => "live_proof_missing",
            Gap::StackProofMissing => "stack_proof_missing",
        }
    }
}

/// The `require_proof` settings and the `exclude_lanes` they apply with, or `None` when the
/// policy asks nothing of where the code under test ran.
pub fn active_require_proof(ctx: &GateContext) -> Option<(&RequireProof, &[String])> {
    match &ctx.policy.spec_coverage {
        Some(SpecCoverage::Active {
            require_proof: Some(require_proof),
            exclude_lanes,
            ..
        }) => Some((&**require_proof, exclude_lanes.as_slice())),
        _ => None,
    }
}

/// The reason name (`live_proof_missing`, …) a violation `detail` of [`scenario_violation`] starts
/// with, `None` for any other violation.
pub fn reason_of(detail: &str) -> Option<&str> {
    detail
        .strip_prefix("spec_coverage.require_proof: ")?
        .split(' ')
        .next()
}

/// What `record` proves: its `proof`, except that a `live` record naming no environment proves only
/// `package` (a hand-written record; `canon evidence add` refuses one).
pub fn proved_level(record: &EvidenceRecord) -> ProofLevel {
    match record.proof_level() {
        ProofLevel::Live
            if record
                .environment
                .as_deref()
                .is_none_or(|e| e.trim().is_empty()) =>
        {
            ProofLevel::Package
        }
        level => level,
    }
}

/// What is wrong with `record`, a scenario's newest declared evidence, for a scenario tagged
/// `wanted`.
pub fn gap_of(record: &EvidenceRecord, wanted: ProofLevel) -> Option<Gap> {
    if proved_level(record) >= wanted {
        return None;
    }
    match wanted {
        ProofLevel::Live => Some(Gap::LiveProofMissing),
        ProofLevel::Stack => Some(Gap::StackProofMissing),
        ProofLevel::Package => None,
    }
}

/// The level `scenario` is tagged: its `@proof`, `package` when it has none.
pub fn wanted_level(scenario: &Scenario) -> ProofLevel {
    scenario.proof.unwrap_or(ProofLevel::DEFAULT)
}

/// The violation of `scenario`, when its newest declared evidence proves less than its `@proof`
/// tag asks. `None` for a scenario with no declared evidence.
pub fn scenario_violation(ctx: &GateContext, scenario: &Scenario) -> Option<Violation> {
    if let Some(raw) = &scenario.proof_invalid {
        return Some(Violation::new(
            FailureClass::UncoveredCell,
            scenario.scenario_id.as_str(),
            format!(
                "spec_coverage.require_proof: proof_tag_invalid — the scenario carries `@proof:{raw}`, which is not one of {}; fix the tag (a typo must not read as `package`)",
                ProofLevel::allowed()
            ),
        ));
    }
    let wanted = wanted_level(scenario);
    if wanted == ProofLevel::Package {
        return None;
    }
    let evidence = scenario_evidence(ctx, scenario);
    let latest = latest_evidence(&evidence)?;
    let gap = gap_of(latest, wanted)?;
    let record = format!(
        "recorded by `{}` at {}",
        latest.envelope.actor.agent_id,
        latest
            .envelope
            .at
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );
    let proved = match (latest.proof_level(), proved_level(latest)) {
        (ProofLevel::Live, ProofLevel::Package) => {
            "`live` but names no environment, so it counts as `package`".to_string()
        }
        (level, _) => format!("`{}`", level.as_str()),
    };
    let how = match gap {
        Gap::LiveProofMissing => "run the scenario on the real server or device a person uses",
        Gap::StackProofMissing => {
            "run the scenario against a real database or service started for the test (or the live installation)"
        }
    };
    let level = match gap {
        Gap::LiveProofMissing => "live",
        Gap::StackProofMissing => "stack",
    };
    let environment = match gap {
        Gap::LiveProofMissing => " --environment \"<host or device, and the build>\"",
        Gap::StackProofMissing => "",
    };
    let detail = format!(
        "spec_coverage.require_proof: {} — the scenario is tagged `@proof:{level}` and its newest evidence ({record}) is {proved}; {how}, then record it: `canon evidence add --project {} --scenario {} --proof {level}{environment} --class test-run --ref \"<the command>\" --role implementer`",
        gap.reason(),
        scenario.project_id.as_str(),
        scenario.scenario_id.as_str(),
    );
    Some(Violation::new(
        FailureClass::UncoveredCell,
        scenario.scenario_id.as_str(),
        detail,
    ))
}

/// Every in-scope scenario's violation, whatever the mode: the cells `canon gate check` fails on
/// under `mode: require` and lists under `mode: warn`.
fn judged(ctx: &GateContext, require: &RequireProof, exclude_lanes: &[String]) -> Vec<Violation> {
    let status: std::collections::BTreeMap<&str, SubjectStatus> = latest_subjects(ctx)
        .into_iter()
        .map(|s| (s.subject_id.as_str(), s.status))
        .collect();
    latest_scenarios(ctx)
        .into_iter()
        .filter(|s| {
            matches!(
                scope_decision(&require.scope, s.subject_id.as_ref(), &status),
                ScopeDecision::InScope
            )
        })
        .filter(|s| !is_excluded(s, exclude_lanes))
        .filter_map(|scenario| scenario_violation(ctx, scenario))
        .collect()
}

/// The corpus-wide rule `canon gate check` fails on: under `mode: require`, every in-scope
/// scenario's violation; under `mode: warn`, none (see [`advisories`]).
pub(crate) fn evaluate(
    ctx: &GateContext,
    require: &RequireProof,
    exclude_lanes: &[String],
) -> Vec<Violation> {
    match require.mode {
        ProofMode::Require => judged(ctx, require, exclude_lanes),
        ProofMode::Warn => Vec::new(),
    }
}

/// What `mode: warn` lists as `proof_missing` advisories instead of violations; empty in every
/// other case.
pub fn advisories(ctx: &GateContext) -> Vec<Violation> {
    match active_require_proof(ctx) {
        Some((require, exclude_lanes)) if require.mode == ProofMode::Warn => {
            judged(ctx, require, exclude_lanes)
        }
        _ => Vec::new(),
    }
}

fn is_excluded(scenario: &Scenario, exclude_lanes: &[String]) -> bool {
    scenario
        .lane
        .as_ref()
        .is_some_and(|lane| exclude_lanes.contains(lane))
}

/// The rule `canon subjects move <id> --to shipped` applies and `canon status` reads as a
/// subject's red: under `mode: require`, when `require_proof` covers `target`, every owned
/// scenario's violation. The same [`scenario_violation`] the gate uses.
pub fn subject_violations(
    ctx: &GateContext,
    subject_id: &SubjectId,
    target: SubjectStatus,
) -> Vec<Violation> {
    let Some((_, exclude_lanes)) = active_require_proof(ctx)
        .filter(|(require, _)| require.mode == ProofMode::Require && require.covers(target))
    else {
        return Vec::new();
    };
    subject_scenarios(ctx, subject_id)
        .into_iter()
        .filter(|s| !is_excluded(s, exclude_lanes))
        .filter_map(|scenario| scenario_violation(ctx, scenario))
        .collect()
}

/// The `@proof:live` scenarios of `subject_id` still waiting for live evidence: those whose newest
/// declared evidence is not live (or that have none yet). Read whatever the policy says, so a
/// subject shows what a real run still owes it before the check is switched on.
pub fn live_waiting(ctx: &GateContext, subject_id: &SubjectId) -> Vec<String> {
    let mut waiting: Vec<String> = subject_scenarios(ctx, subject_id)
        .into_iter()
        .filter(|s| wanted_level(s) == ProofLevel::Live)
        .filter(|scenario| {
            let evidence = scenario_evidence(ctx, scenario);
            latest_evidence(&evidence).is_none_or(|latest| proved_level(latest) < ProofLevel::Live)
        })
        .map(|s| s.scenario_id.as_str().to_string())
        .collect();
    waiting.sort();
    waiting
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Envelope, EvidenceVerdict, RecordKind, RoleId};
    use chrono::Utc;

    use super::*;

    fn record(proof: Option<ProofLevel>, environment: Option<&str>) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            Utc::now(),
            Actor::new("agent", RoleId::parse("implementer").unwrap()),
        );
        let mut record = EvidenceRecord::new(envelope, None, None, None, EvidenceVerdict::Faithful);
        record.proof = proof;
        record.environment = environment.map(str::to_string);
        record
    }

    #[test]
    fn a_record_with_no_proof_is_package_and_opens_a_live_and_a_stack_scenario() {
        let r = record(None, None);
        assert_eq!(gap_of(&r, ProofLevel::Live), Some(Gap::LiveProofMissing));
        assert_eq!(gap_of(&r, ProofLevel::Stack), Some(Gap::StackProofMissing));
        assert_eq!(gap_of(&r, ProofLevel::Package), None);
    }

    #[test]
    fn live_evidence_with_an_environment_satisfies_live_and_stack() {
        let r = record(
            Some(ProofLevel::Live),
            Some("gift-amd64b, serve image sha256:abc"),
        );
        assert_eq!(gap_of(&r, ProofLevel::Live), None);
        assert_eq!(gap_of(&r, ProofLevel::Stack), None);
    }

    #[test]
    fn stack_evidence_satisfies_stack_and_not_live() {
        let r = record(Some(ProofLevel::Stack), None);
        assert_eq!(gap_of(&r, ProofLevel::Stack), None);
        assert_eq!(gap_of(&r, ProofLevel::Live), Some(Gap::LiveProofMissing));
    }

    #[test]
    fn a_live_record_naming_no_environment_counts_as_package() {
        for env in [None, Some(""), Some("  ")] {
            let r = record(Some(ProofLevel::Live), env);
            assert_eq!(gap_of(&r, ProofLevel::Live), Some(Gap::LiveProofMissing));
            assert_eq!(gap_of(&r, ProofLevel::Stack), Some(Gap::StackProofMissing));
        }
    }

    #[test]
    fn the_reason_is_read_back_from_the_detail() {
        assert_eq!(
            reason_of("spec_coverage.require_proof: live_proof_missing — x"),
            Some("live_proof_missing")
        );
        assert_eq!(
            reason_of("spec_coverage.require_ci_run: no_ci_run — x"),
            None
        );
    }
}
