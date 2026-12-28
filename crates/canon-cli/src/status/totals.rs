//! What a status report reads off the evidence: the JUnit totals behind it and the latest approval.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::GateContext;
use canon_model::Scenario;
use chrono::Utc;

use crate::brief::BriefStatus;
use crate::status::report::{ApprovalRelayStatus, EvidenceTotals, SubjectApproval};
use crate::status::subjects::Derived;
#[cfg(doc)]
use crate::status::SubjectSummary;

/// The latest evidence of a scenario that binds a JUnit report: when it was written, and each report as `(path, sha256)`.
pub(crate) struct JunitEvidence {
    at: chrono::DateTime<Utc>,
    reports: Vec<(String, String)>,
}

/// The JUnit evidence of every scenario, by `(project, scenario)`: the latest record of the scenario, kept when it binds a JUnit report.
pub(crate) fn junit_index(ctx: &GateContext) -> BTreeMap<(String, String), JunitEvidence> {
    let mut latest: BTreeMap<(&str, &str), &canon_model::EvidenceRecord> = BTreeMap::new();
    for record in &ctx.evidence {
        let (Some(project), Some(scenario)) =
            (record.project_id.as_ref(), record.scenario_id.as_ref())
        else {
            continue;
        };
        let slot = latest
            .entry((project.as_str(), scenario.as_str()))
            .or_insert(record);
        if record.envelope.at > slot.envelope.at {
            *slot = record;
        }
    }
    latest
        .into_iter()
        .filter_map(|((project, scenario), record)| {
            let mut reports: Vec<(String, String)> = record
                .attachments
                .iter()
                .filter(|a| a.format == Some(canon_model::ReportFormat::Junit))
                .map(|a| (a.path.clone(), a.sha256.clone()))
                .collect();
            reports.sort();
            reports.dedup();
            (!reports.is_empty()).then(|| {
                (
                    (project.to_string(), scenario.to_string()),
                    JunitEvidence {
                        at: record.envelope.at,
                        reports,
                    },
                )
            })
        })
        .collect()
}

/// `(tests, failures)` of the JUnit report bound as `path` with `sha256`: from the artifact store, else the working tree, either only when
/// its bytes are the ones the record names. `None` when no copy reads, or what reads is no JUnit report.
pub(crate) fn junit_totals(repo: &Path, path: &str, sha256: &str) -> Option<(u64, u64)> {
    let stored = canon_gate::artifact_store::blob_path(repo, sha256);
    let bytes = std::iter::once(stored)
        .chain(canon_gate::artifact_store::working_tree_path(repo, path))
        .find_map(|candidate| {
            canon_store::eio::read(&candidate)
                .ok()
                .filter(|bytes| crate::brief_approve::sha256_hex(bytes) == sha256)
        })?;
    let cases = crate::evidence_attach::parse_junit(&String::from_utf8(bytes).ok()?).ok()?;
    Some((
        cases.len() as u64,
        cases
            .iter()
            .filter(|case| case.outcome == canon_model::ReportOutcome::Failed)
            .count() as u64,
    ))
}

/// [`SubjectSummary::evidence`] of the counted scenarios of a subject.
pub(crate) fn evidence_totals(
    repo: &Path,
    counted: &[&Scenario],
    derived: &Derived<'_>,
) -> Option<EvidenceTotals> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let (mut tests, mut failures, mut latest) = (0u64, 0u64, None::<chrono::DateTime<Utc>>);
    for scenario in counted {
        let Some(evidence) = derived.junit_evidence.get(&(
            scenario.project_id.as_str().to_string(),
            scenario.scenario_id.as_str().to_string(),
        )) else {
            continue;
        };
        for (path, sha256) in &evidence.reports {
            let totals = *derived
                .junit_totals
                .borrow_mut()
                .entry(sha256.clone())
                .or_insert_with(|| junit_totals(repo, path, sha256));
            let Some((report_tests, report_failures)) = totals else {
                derived.unreadable.borrow_mut().insert(path.clone());
                continue;
            };
            latest = latest.max(Some(evidence.at));
            if seen.insert(sha256.as_str()) {
                tests += report_tests;
                failures += report_failures;
            }
        }
    }
    latest.map(|at| EvidenceTotals {
        tests,
        failures,
        run_at: at.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    })
}

/// [`SubjectSummary::approval`]: the newest approved `change_state` record among the subject's approved briefs (0.58b F4).
pub(crate) fn latest_approval(
    ctx: &GateContext,
    briefs: &[BriefStatus],
) -> Option<SubjectApproval> {
    let who_when = |line: &str| {
        let (head, _) = line.split_once(" — \"")?;
        let head = head.trim_end();
        let head_no_meaning = head
            .rsplit_once(' ')
            .and_then(|(rest, last)| {
                last.strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .filter(|m| canon_model::ApprovalMeaning::parse(m).is_some())
                    .map(|_| rest.trim_end())
            })
            .unwrap_or(head);
        head_no_meaning
            .rsplit_once(' ')
            .map(|(by, when)| (by.to_string(), when.to_string()))
    };
    let (brief, head, by, when) = briefs
        .iter()
        .filter(|brief| brief.approved)
        .filter_map(|brief| {
            let head = brief
                .change
                .as_deref()
                .and_then(|c| canon_model::ChangeId::parse(c).ok())
                .and_then(|id| crate::change_state::approved_head(&ctx.change_states, &id));
            if let Some(record) = head {
                let by = record.approver.clone();
                let when = record
                    .envelope
                    .at
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                Some((brief, Some(record), by, when))
            } else {
                let (by, when) = who_when(brief.approval.as_deref()?)?;
                Some((brief, None, by, when))
            }
        })
        .max_by(|a, b| a.3.cmp(&b.3))?;
    let relay_info = match head.as_ref() {
        Some(h) => h.relay.as_ref(),
        None => brief.relay.as_ref(),
    };
    let reference = relay_info.and_then(|_| {
        head.as_ref().and_then(|h| {
            h.quoted_from
                .as_ref()
                .map(|q| q.source.clone())
                .or_else(|| h.legacy_relay_ref.clone())
        })
    });
    Some(SubjectApproval {
        approved_by: by,
        at: when,
        relay: relay_info.map(|relay| ApprovalRelayStatus {
            tool: relay.tool.clone(),
            reference,
        }),
    })
}
