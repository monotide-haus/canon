//! One rule for "pinned to what, stale when" (0.23 D6).
//!
//! Three things in canon are pinned to what a scenario's evidence said, and
//! they used to compute that three ways:
//!
//! - a **review** ([`crate::review_gate`]) pins the scenario's spec digest
//!   and, per role, the verdict and checks of its latest evidence;
//! - an **accepted divergence** ([`crate::acceptance`]) pins the same
//!   evidence state, so it ends when the gap it accepted changes;
//! - **re-verification** ([`crate::review_gate::fixed_blockers`], and the
//!   chore trigger in `canon-cli`) waits for evidence newer than a moment
//!   ([`scenarios_without_evidence_after`]).
//!
//! Evidence itself is pinned to the text it is of (0.68): a record holds the digest of the steps its scenario had,
//! and [`text_violations`] calls the newest one stale once the steps are others. The gate, the ship guard, `status`,
//! `subjects get` and the items built by scenarios all read that one rule.
//!
//! # What evidence says
//! Not which record it is. Evidence is pinned by its **verdict** and the
//! **identity of its checks** ([`CheckPin`]): for a record bound to a test
//! report, the report format plus the name of each matched case; for a
//! record bound to artifacts only, the digest of each file. Recording the
//! suite again therefore leaves a review current when the verdict and the
//! cases are the same, and stales it when a verdict flips, a case appears
//! or disappears, or the scenario's own text changes. Evidence is read as
//! the latest record per role, the fold every other rule uses.
//!
//! # Stale when
//! [`drift`] compares what was pinned with what is true now and names what
//! moved: the spec (`spec`, and which kind of digest), the evidence
//! (`evidence`), or the pin itself being of the pre-0.23 kind
//! (`unmigrated`): a review pinned to evidence record ids says nothing the
//! gate can compare, so it does not count until `canon migrate` rewrites it,
//! which it does only for one it can show is still current.

use std::collections::BTreeSet;

use canon_model::{
    CheckPin, EvidenceRecord, PinnedSpec, ReviewPins, Scenario, SpecDigest, SubjectId,
};
use chrono::SecondsFormat;
use chrono::{DateTime, Utc};

use crate::asked::scenario_at;
use crate::context::GateContext;
use crate::derived::latest_of;
use crate::failure_class::{FailureClass, Violation};
use crate::lint::{At, Level, RuleId, Settings};
use crate::spec_coverage::subject_scenarios;

/// Every evidence record for the scenario's id whose `project_id`
/// matches or is absent. Counting a project-less record is the stricter
/// reading: it can only make a review not count, never let one count.
pub fn scenario_evidence<'a>(ctx: &'a GateContext, scenario: &Scenario) -> Vec<&'a EvidenceRecord> {
    scenario_evidence_at(ctx, scenario)
        .into_iter()
        .map(|i| &ctx.evidence[i])
        .collect()
}

/// [`scenario_evidence`]'s positions in `ctx.evidence`, in ledger order: a
/// lookup in the per-scenario index, not a scan of the ledger.
fn scenario_evidence_at(ctx: &GateContext, scenario: &Scenario) -> Vec<usize> {
    let rows = ctx
        .evidence_index()
        .by_scenario
        .get(scenario.scenario_id.as_str())
        .into_iter()
        .flatten()
        .copied();
    rows.filter(|&i| {
        ctx.evidence[i]
            .project_id
            .as_ref()
            .is_none_or(|p| *p == scenario.project_id)
    })
    .collect()
}

/// The `reason` of the `stale-evidence` violation of [`text_violations`].
pub const STEPS_CHANGED: &str = "steps_changed";

/// The newest verification evidence of `scenario`, when it was recorded for other steps than the scenario has now
/// ([`EvidenceRecord::steps_digest`]). A record with no digest (written before 0.68) is not judged, nor is a scenario a
/// person retired or superseded.
pub fn evidence_of_other_steps<'a>(
    ctx: &'a GateContext,
    scenario: &Scenario,
) -> Option<&'a EvidenceRecord> {
    let now = scenario.steps_digest.as_ref()?;
    let verifications = scenario_evidence_at(ctx, scenario)
        .into_iter()
        .filter(|&i| ctx.evidence[i].verification_verdict().is_some());
    let newest = latest_of(&ctx.evidence_index().stamps, verifications, |_| ());
    let record = &ctx.evidence[*newest.first()?];
    let held = record.steps_digest.as_ref()?;
    (held != now && !ctx.is_scenario_closed(&scenario.project_id, &scenario.scenario_id))
        .then_some(record)
}

/// One `stale-evidence` violation of `evidence-steps`, reason [`STEPS_CHANGED`], for each of `scenarios` whose newest evidence
/// is of other steps ([`evidence_of_other_steps`]); `prefix` leads each detail. `asked` is whether given settings ask about
/// the scenario; the later of the scenario and the evidence says which. No setting of `evidence-stale` turns it off: this is
/// not about commits.
pub fn text_violations<'a>(
    ctx: &GateContext,
    scenarios: impl IntoIterator<Item = &'a Scenario>,
    prefix: &str,
    asked: impl Fn(&Settings, &Scenario) -> bool,
) -> Vec<Violation> {
    let rule = RuleId::EVIDENCE_STEPS;
    let now = ctx.policy.lint.settings_at(At::Now);
    if now.rule(rule).level == Level::Off {
        return Vec::new();
    }
    scenarios
        .into_iter()
        .filter(|scenario| asked(now, scenario))
        .filter_map(|scenario| {
            let record = evidence_of_other_steps(ctx, scenario)?;
            let (id, project) = (scenario.scenario_id.as_str(), scenario.project_id.as_str());
            let newest = || record.envelope.at.max(scenario_at(ctx, scenario));
            let level = ctx.lint(rule, || At::Record(newest()), id, |settings| {
                asked(settings, scenario)
            })?;
            let at = record.envelope.at.to_rfc3339_opts(SecondsFormat::Secs, true);
            let command = format!(
                "canon evidence add --scenario {id} --project {project} --class test-run --role implementer --actor <unit> --session <session> --verification faithful --ref \"<test command>\""
            );
            let detail = format!(
                "{prefix}the newest evidence of scenario `{id}` of spec root `{project}`, recorded {at}, is of other steps than the scenario has now; test these steps and record that: `{command}`"
            );
            Some(
                Violation::new(FailureClass::StaleEvidence, id, detail)
                    .with_reason(STEPS_CHANGED)
                    .with_command(command)
                    .lint(rule, level),
            )
        })
        .collect()
}

/// The identity of the checks `record` bound: `<format>:<case>` for each
/// matched report case, or, when it is bound to no report, `sha256:<hex>`
/// for each artifact. Sorted, each once; empty for a record that bound
/// nothing.
pub fn check_identity(record: &EvidenceRecord) -> Vec<String> {
    let mut cases: BTreeSet<String> = BTreeSet::new();
    let mut artifacts: BTreeSet<String> = BTreeSet::new();
    for attachment in &record.attachments {
        match &attachment.format {
            Some(format) => {
                let format = serde_json::to_value(format)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                cases.insert(format!(
                    "{format}:{}",
                    attachment.case.as_deref().unwrap_or_default()
                ));
            }
            None => {
                artifacts.insert(format!("sha256:{}", attachment.sha256));
            }
        }
    }
    if cases.is_empty() {
        artifacts.into_iter().collect()
    } else {
        cases.into_iter().collect()
    }
}

/// What `scenario`'s verification evidence says now: per role, the latest verification record's
/// verdict and check identity, in normalized pin order.
pub fn current_checks(ctx: &GateContext, scenario: &Scenario) -> Vec<CheckPin> {
    current_checks_for(
        ctx,
        scenario,
        None,
        canon_model::EvidenceJudgmentKind::Verification,
    )
}

/// What `scenario`'s evidence says now for a specific judgment kind (and optional single role):
/// `verification` or `validation`. When `filter_role` is `Some(r)`, keeps only that role's pin.
pub fn current_checks_for(
    ctx: &GateContext,
    scenario: &Scenario,
    filter_role: Option<&str>,
    want_kind: canon_model::EvidenceJudgmentKind,
) -> Vec<CheckPin> {
    let matching = scenario_evidence_at(ctx, scenario)
        .into_iter()
        .filter(|&i| {
            let rec = &ctx.evidence[i];
            let kind_ok = match want_kind {
                canon_model::EvidenceJudgmentKind::Verification => {
                    rec.verification_verdict().is_some()
                }
                canon_model::EvidenceJudgmentKind::Validation => rec.validation_verdict().is_some(),
            };
            if !kind_ok {
                return false;
            }
            match filter_role {
                Some(r) => {
                    rec.envelope
                        .actor
                        .role
                        .as_ref()
                        .map(canon_model::RoleId::as_str)
                        == Some(r)
                }
                None => true,
            }
        });
    let latest = latest_of(&ctx.evidence_index().stamps, matching, |i| {
        ctx.evidence[i]
            .envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string())
    });
    let mut pins: Vec<CheckPin> = latest
        .into_iter()
        .filter_map(|i| {
            let record = &ctx.evidence[i];
            let role = record
                .envelope
                .actor
                .role
                .as_ref()
                .map(|r| r.as_str().to_string());
            let checks = check_identity(record);
            match want_kind {
                canon_model::EvidenceJudgmentKind::Verification => record
                    .verification_verdict()
                    .map(|v| CheckPin::for_verification(role, v, checks)),
                canon_model::EvidenceJudgmentKind::Validation => record
                    .validation_verdict()
                    .map(|v| CheckPin::for_validation(role, v, checks)),
            }
        })
        .collect();
    pins.sort();
    pins
}

type NormalizedPin = (
    Option<String>,
    Option<(
        canon_model::EvidenceJudgmentKind,
        canon_model::EvidenceVerdict,
    )>,
    Vec<String>,
);

/// Normalized comparison key for [`CheckPin`] so an older-generation pin (`verdict: Some(v)`)
/// matches a 0.58a pin (`verification: Some(v)`) while never crossing `verification` and `validation`.
fn normalized_pins(pins: &[CheckPin]) -> Vec<NormalizedPin> {
    let mut out: Vec<_> = pins
        .iter()
        .map(|p| (p.role.clone(), p.judgment(), p.checks.clone()))
        .collect();
    out.sort();
    out
}

/// The spec pin `scenario` offers now: its `scenario_digest` (scope
/// `scenario`) when the record carries one, else its file-wide
/// `source_digest` (scope `file`).
pub fn spec_pin(scenario: &Scenario) -> (SpecDigest, PinnedSpec) {
    match &scenario.scenario_digest {
        Some(digest) => (digest.clone(), PinnedSpec::Scenario),
        None => (scenario.source_digest.clone(), PinnedSpec::File),
    }
}

/// What a review of `scenario` pins right now: the spec pin and the
/// evidence's verdicts and checks. `canon reviews scenario` and `canon reviews change` write this.
pub fn current_pins(ctx: &GateContext, scenario: &Scenario) -> ReviewPins {
    let (scenario_digest, scenario_digest_scope) = spec_pin(scenario);
    ReviewPins {
        scenario_digest,
        scenario_digest_scope,
        checks: Some(current_checks(ctx, scenario)),
        evidence: Vec::new(),
    }
}

/// What moved under something pinned since it was pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drift {
    /// The spec pin no longer matches, and which kind of digest it was.
    pub spec: Option<PinnedSpec>,
    /// The latest evidence's verdict or checks are not the pinned ones.
    pub evidence: bool,
    /// The pin is of the pre-0.23 kind (evidence record ids, or none at
    /// all), which the gate cannot compare: it does not count.
    pub unmigrated: bool,
}

/// `None` when `pins` still describes `scenario` and `now` (its evidence
/// from [`current_checks`]); otherwise what moved. A spec pin is compared
/// like for like: a file pin against the scenario's `source_digest`, a
/// scenario pin against its `scenario_digest` (a record without one no
/// longer matches it).
pub fn drift(pins: Option<&ReviewPins>, scenario: &Scenario, now: &[CheckPin]) -> Option<Drift> {
    let Some(pinned_checks) = pins.and_then(|p| p.checks.as_ref()) else {
        return Some(Drift {
            spec: None,
            evidence: false,
            unmigrated: true,
        });
    };
    let pins = pins.expect("checks came from the pins");
    let spec_current = match pins.scenario_digest_scope {
        PinnedSpec::File => pins.scenario_digest == scenario.source_digest,
        PinnedSpec::Scenario => scenario.scenario_digest.as_ref() == Some(&pins.scenario_digest),
        PinnedSpec::Brief => false,
    };
    let spec = (!spec_current).then_some(pins.scenario_digest_scope);
    let evidence = normalized_pins(pinned_checks) != normalized_pins(now);
    (spec.is_some() || evidence).then_some(Drift {
        spec,
        evidence,
        unmigrated: false,
    })
}

/// Whether `pinned`, the evidence state an acceptance saw, is still what
/// `scenario`'s latest evidence says. `None` (an acceptance recorded
/// before 0.23) is never current.
pub fn evidence_current(pinned: Option<&[CheckPin]>, now: &[CheckPin]) -> bool {
    let Some(pinned) = pinned else { return false };
    normalized_pins(pinned) == normalized_pins(now)
}

/// Re-verification (0.22 D2): the scenarios `subject` owns that have
/// evidence but none recorded after `after`. A scenario with no evidence at
/// all is not listed; the ship guard reports it as missing evidence on its
/// own.
pub fn scenarios_without_evidence_after<'a>(
    ctx: &'a GateContext,
    subject: &SubjectId,
    after: DateTime<Utc>,
) -> Vec<&'a Scenario> {
    scenarios_without_evidence_after_on_code(ctx, subject, after, None)
}

/// [`scenarios_without_evidence_after`], except that a scenario whose latest
/// evidence was recorded on `code_tree` (the code tree of the working tree
/// now, 0.28 D7b) needs none: the code it verified is the code there is, so
/// what happened since (a docs-only chore) changes nothing it covered. `None`
/// compares nothing, and a record written before 0.28 carries no code tree,
/// so it never matches.
pub fn scenarios_without_evidence_after_on_code<'a>(
    ctx: &'a GateContext,
    subject: &SubjectId,
    after: DateTime<Utc>,
    code_tree: Option<&str>,
) -> Vec<&'a Scenario> {
    subject_scenarios(ctx, subject)
        .into_iter()
        .filter(|scenario| {
            if !no_evidence_after(ctx, scenario, after) {
                return false;
            }
            let on_current_code = code_tree.is_some_and(|tree| {
                latest_evidence(&scenario_evidence(ctx, scenario))
                    .is_some_and(|latest| latest.code_tree.as_deref() == Some(tree))
            });
            !on_current_code
        })
        .collect()
}

/// Whether `scenario` has evidence and none of it was recorded after `after`.
pub(crate) fn no_evidence_after(
    ctx: &GateContext,
    scenario: &Scenario,
    after: DateTime<Utc>,
) -> bool {
    let evidence = scenario_evidence(ctx, scenario);
    !evidence.is_empty() && evidence.iter().all(|e| e.envelope.at <= after)
}

/// The newest of `evidence` by `at`.
pub fn latest_evidence<'a>(evidence: &[&'a EvidenceRecord]) -> Option<&'a EvidenceRecord> {
    evidence.iter().copied().max_by_key(|e| e.envelope.at)
}
