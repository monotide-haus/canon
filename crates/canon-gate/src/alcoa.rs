//! ALCOA+ evidence summary (`Original`, `Complete`, `Consistent`) for `canon gate check` (0.58a F3).

use std::collections::{BTreeMap, BTreeSet};

use canon_model::{EvidenceJudgmentKind, EvidenceRecord, EvidenceVerdict};
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::context::GateContext;
use crate::coverage::CellSubject;
use crate::spec_coverage::latest_scenarios;

/// Counts of committed evidence records by provenance binding group (ALCOA+ Original).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginalSummary {
    /// Bound to at least one test report attachment.
    pub report_bound: usize,
    /// Bound to artifact attachment(s) only (no report).
    pub artifact_only: usize,
    /// Unbound newest-generation record (verified by JCS `digest`).
    pub no_bound_source: usize,
    /// Unbound older-generation record (no JCS `digest`; verified by filename digest).
    pub no_digest: usize,
}

/// Informational scenario verification completeness summary (ALCOA+ Complete).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteSummary {
    pub total_scenarios: usize,
    pub unverified_scenarios: usize,
    pub spec_coverage_configured: bool,
}

/// A latest judgment that disagrees with the immediately superseded judgment for the
/// same `(subject, role, judgment_kind, code_tree)` (ALCOA+ Consistent advisory `evidence-inconsistent`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InconsistentEvidence {
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub judgment_kind: EvidenceJudgmentKind,
    pub code_tree: String,
    pub previous: EvidenceVerdict,
    pub latest: EvidenceVerdict,
}

/// Complete ALCOA+ summary reported by `canon gate check`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlcoaSummary {
    pub original: OriginalSummary,
    pub complete: CompleteSummary,
    pub inconsistent: Vec<InconsistentEvidence>,
}

/// Compute ALCOA+ `Original`, `Complete`, and `Consistent` summaries over what of `ctx` a check judged: the evidence `evidence`
/// takes, and the scenarios and tasks `subject` takes.
pub fn summarize(
    ctx: &GateContext,
    evidence: impl Fn(&EvidenceRecord) -> bool,
    subject: impl Fn(&str) -> bool,
) -> AlcoaSummary {
    let original = summarize_original(ctx, evidence);
    let complete = summarize_complete(ctx, &subject);
    let mut inconsistent = find_inconsistent(ctx);
    inconsistent.retain(|item| subject(&item.subject));
    AlcoaSummary {
        original,
        complete,
        inconsistent,
    }
}

fn summarize_original(
    ctx: &GateContext,
    judged: impl Fn(&EvidenceRecord) -> bool,
) -> OriginalSummary {
    let mut out = OriginalSummary::default();
    for record in crate::history::evidence_history(ctx)
        .iter()
        .chain(ctx.audits.iter())
        .filter(|record| judged(record))
    {
        if record.attachments.iter().any(|a| a.format.is_some()) {
            out.report_bound += 1;
        } else if !record.attachments.is_empty() {
            out.artifact_only += 1;
        } else if record.envelope.digest.is_some() {
            out.no_bound_source += 1;
        } else {
            out.no_digest += 1;
        }
    }
    out
}

fn summarize_complete(ctx: &GateContext, judged: impl Fn(&str) -> bool) -> CompleteSummary {
    let verified: BTreeSet<(Option<String>, String)> = ctx
        .evidence
        .iter()
        .filter(|r| r.verification_verdict().is_some())
        .filter_map(|r| {
            r.scenario_id.as_ref().map(|sid| {
                (
                    r.project_id.as_ref().map(|p| p.as_str().to_string()),
                    sid.as_str().to_string(),
                )
            })
        })
        .collect();
    let verified_projectless: BTreeSet<String> = verified
        .iter()
        .filter(|(proj, _)| proj.is_none())
        .map(|(_, s)| s.clone())
        .collect();

    let scenarios = latest_scenarios(ctx);
    let exclude_lanes: BTreeSet<&str> = match ctx.policy.spec_coverage.as_ref() {
        Some(crate::policy::SpecCoverage::Active { exclude_lanes, .. }) => {
            exclude_lanes.iter().map(String::as_str).collect()
        }
        _ => BTreeSet::new(),
    };

    let mut total = 0;
    let mut unverified = 0;
    for scenario in scenarios {
        if !judged(scenario.scenario_id.as_str())
            || scenario
                .lane
                .as_ref()
                .is_some_and(|l| exclude_lanes.contains(l.as_str()))
        {
            continue;
        }
        total += 1;
        let has_ver = verified.contains(&(
            Some(scenario.project_id.as_str().to_string()),
            scenario.scenario_id.as_str().to_string(),
        )) || verified_projectless.contains(scenario.scenario_id.as_str());
        if !has_ver {
            unverified += 1;
        }
    }
    CompleteSummary {
        total_scenarios: total,
        unverified_scenarios: unverified,
        spec_coverage_configured: ctx.policy.spec_coverage.is_some(),
    }
}

fn find_inconsistent(ctx: &GateContext) -> Vec<InconsistentEvidence> {
    // Combine live declared evidence and archived evidence so we see the immediately
    // superseded judgment per (subject, role, judgment_kind).
    type GroupKey = (String, Option<String>, EvidenceJudgmentKind);
    let mut groups: BTreeMap<GroupKey, Vec<&EvidenceRecord>> = BTreeMap::new();

    for record in ctx.evidence.iter().chain(ctx.archive().records.iter()) {
        if record.is_audit() {
            continue;
        }
        let Some((kind, _)) = record.judgment() else {
            continue;
        };
        let role = record
            .envelope
            .actor
            .role
            .as_ref()
            .map(|r| r.as_str().to_string());
        for subject in CellSubject::all_of(record) {
            groups
                .entry((subject.as_str().to_string(), role.clone(), kind))
                .or_default()
                .push(record);
        }
    }

    let mut inconsistent = Vec::new();
    for ((subject, role, judgment_kind), mut recs) in groups {
        if recs.len() < 2 {
            continue;
        }
        in_generation_order(&mut recs);
        let latest = recs[recs.len() - 1];
        let prev = recs[recs.len() - 2];
        let (Some(tree_latest), Some(tree_prev)) = (&latest.code_tree, &prev.code_tree) else {
            continue;
        };
        if tree_latest != tree_prev {
            continue;
        }
        let (Some((_, v_latest)), Some((_, v_prev))) = (latest.judgment(), prev.judgment()) else {
            continue;
        };
        if v_latest != v_prev {
            inconsistent.push(InconsistentEvidence {
                subject,
                role,
                judgment_kind,
                code_tree: tree_latest.clone(),
                previous: v_prev,
                latest: v_latest,
            });
        }
    }
    inconsistent
}

/// Oldest first, by `(at, schema)`. Records equal in both are ordered by the digest of their content. A digest writes the
/// whole record out, so it is made for those records only, once for each, and not at every comparison.
fn in_generation_order(recs: &mut [&EvidenceRecord]) {
    fn generation(record: &EvidenceRecord) -> (DateTime<Utc>, u32) {
        (record.envelope.at, record.envelope.schema)
    }
    recs.sort_by_key(|record| generation(record));
    for tie in recs.chunk_by_mut(|a, b| generation(a) == generation(b)) {
        if tie.len() > 1 {
            tie.sort_by_cached_key(|record| tie_digest(record));
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many records this thread's [`tie_digest`] wrote out.
    static DIGESTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn tie_digest(record: &EvidenceRecord) -> String {
    #[cfg(test)]
    DIGESTED.set(DIGESTED.get() + 1);
    canon_store::partition::content_digest(&serde_json::to_value(record).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Envelope, RecordKind, RoleId};
    use chrono::TimeDelta;

    use super::*;

    fn record(at: DateTime<Utc>, agent: &str) -> EvidenceRecord {
        let envelope = Envelope::new(
            1,
            RecordKind::Evidence,
            at,
            Actor::new(agent, RoleId::parse("implementer").unwrap()),
        );
        EvidenceRecord::new(envelope, None, None, None, EvidenceVerdict::Faithful)
    }

    fn agents(recs: &[&EvidenceRecord]) -> Vec<String> {
        recs.iter()
            .map(|r| r.envelope.actor.agent_id.clone())
            .collect()
    }

    #[test]
    fn records_of_one_time_and_schema_are_ordered_by_the_digest_of_their_content() {
        let at = Utc::now();
        let tied: Vec<EvidenceRecord> = ["a", "b", "c", "d"]
            .iter()
            .map(|agent| record(at, agent))
            .collect();
        let older = record(at - TimeDelta::seconds(1), "older");
        let newer = record(at + TimeDelta::seconds(1), "newer");
        let mut by_digest: Vec<&EvidenceRecord> = tied.iter().collect();
        by_digest.sort_by_key(|r| {
            canon_store::partition::content_digest(&serde_json::to_value(r).unwrap())
        });
        let expected: Vec<String> = std::iter::once("older".to_string())
            .chain(agents(&by_digest))
            .chain(std::iter::once("newer".to_string()))
            .collect();

        let mut forward: Vec<&EvidenceRecord> =
            [&newer].into_iter().chain(&tied).chain([&older]).collect();
        let mut backward: Vec<&EvidenceRecord> = forward.iter().rev().copied().collect();
        in_generation_order(&mut forward);
        in_generation_order(&mut backward);

        assert_eq!(agents(&forward), expected);
        assert_eq!(agents(&backward), expected);
    }

    #[test]
    fn a_record_is_written_out_only_for_a_tie_and_once() {
        let at = Utc::now();
        // 37 is coprime to 64: every time differs and none is in place
        let apart: Vec<EvidenceRecord> = (0..64)
            .map(|i| record(at + TimeDelta::seconds(i * 37 % 64), "a"))
            .collect();
        let tied: Vec<EvidenceRecord> = (0..64).map(|i| record(at, &format!("a{i}"))).collect();
        for (records, written) in [(apart, 0), (tied, 64)] {
            let mut recs: Vec<&EvidenceRecord> = records.iter().collect();
            DIGESTED.set(0);
            in_generation_order(&mut recs);
            assert_eq!(DIGESTED.get(), written);
        }
    }
}
