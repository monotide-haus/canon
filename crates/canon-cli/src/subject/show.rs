//! `canon subjects get`: the subject with what its review guard says.

use super::find_subject;
use super::report::SubjectReport;
use super::status::status_str;
use crate::cli_error::CliErrorExt as _;
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use canon_gate::{GateContext, GateCtx, PolicyResolution, RequireReview, SpecCoverage};
use canon_model::{SubjectId, SubjectStatus};
use canon_policy::SchemaRegistry;
use chrono::Utc;
use std::path::Path;

/// `canon subjects get <id>` (0.21 D1): show the subject and write
/// nothing. `--override-reason` and `--reason` belong to `canon subjects move`.
pub fn run_show(repo: &Path, subject_id: &SubjectId, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let canon_yaml_path = resolve_canon_yaml(&repo);
    let registry = match crate::stores::open_store(&canon_yaml_path) {
        Ok(r) => r,
        Err(e) => return crate::read_cause::store_cli_error(&e).emit("canon subjects get", json),
    };
    let subject = match find_subject(&registry, subject_id) {
        Ok(Some(s)) => s,
        Ok(None) => return crate::cli_error::refused("SUBJECT_NOT_FOUND", format!("subject `{}` does not exist", subject_id.as_str())).hint(atip::Hint::text("`canon subjects create --id <id> --domain <domain> --title <title>` creates it; check the id against the subjects `canon status` lists")).emit("canon subjects get", json),
        Err(e) => return crate::read_cause::repo_error(e).emit("canon subjects get", json),
    };
    // The cache effect `effectNote` declares, after every refusal: a subject that does not exist leaves the index as it was (spec 12.2).
    crate::inventory::refresh_stale_index(&repo, "canon subjects get");
    let schemas = SchemaRegistry::load();
    let ctx = match GateContext::load(GateCtx::from_repo(&repo), &schemas, Utc::now()) {
        Ok(ctx) => ctx,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string()).emit("canon subjects get", json)
        }
    };
    let live_proof_waiting = canon_gate::proof::live_waiting(&ctx, &subject.subject_id).len();
    let flow_changes = crate::brief_check::FlowChangesIndex::lazy();
    let shared = crate::workflow::record::Workflows::lazy(&repo, ctx.records(), &flow_changes);
    let workflows: Vec<crate::workflow::commands::WorkflowSummary> = subject
        .change_ids
        .iter()
        .filter_map(|change| crate::workflow::commands::summary(&shared, change))
        .collect();
    if json {
        let mut report = SubjectReport::of(&subject);
        report.live_proof_waiting = Some(live_proof_waiting).filter(|n| *n > 0);
        report.workflows = workflows;
        crate::json_out::data("subjects get", &report);
    } else {
        println!(
            "canon subjects get: {} ({}, {}) — {}",
            subject.subject_id.as_str(),
            subject.domain,
            status_str(subject.status),
            subject.title
        );
        if !subject.summary.is_empty() {
            println!("  summary: {}", subject.summary);
        }
        println!("  owner: {}", subject.owner_role.as_str());
        if !subject.change_ids.is_empty() {
            println!(
                "  changes: {}",
                subject
                    .change_ids
                    .iter()
                    .map(canon_model::ChangeId::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if let Some(reopen) = &subject.reopen {
            println!("  reopened: {}", reopen.reason);
        }
        if let Some(note) = &subject.status_reason {
            println!("  reason: {}", note.reason);
        }
        if live_proof_waiting > 0 {
            println!("  @proof:live waiting for live evidence: {live_proof_waiting}");
        }
        for summary in &workflows {
            for line in summary.lines() {
                println!("  workflow [{}]: {line}", summary.change);
            }
        }
    }
    0
}

/// Print, on stderr, which review checks this transition runs and which
/// it skips. Silent when `policy.yaml` has no `require_review`, so a repo
/// that never opted in sees exactly the pre-0.12 output.
pub(crate) fn report_review_guard(
    policy: &PolicyResolution,
    from: SubjectStatus,
    to: SubjectStatus,
    changes: usize,
) {
    let rr: &RequireReview = match &policy.spec_coverage {
        Some(SpecCoverage::Active {
            require_review: Some(rr),
            ..
        }) => rr,
        Some(SpecCoverage::Invalid { .. }) => {
            crate::warn_err!("POLICY_SPEC_COVERAGE_INVALID", "canon subjects move: review guard skipped — policy.yaml's `spec_coverage` section{} is invalid, so whether review is required cannot be read; `canon gate check` reports why", crate::served::within(canon_model::paths::POLICY_FILE));
            return;
        }
        _ => return,
    };
    let scope = if rr.scope.is_empty() {
        "every status".to_string()
    } else {
        rr.scope
            .iter()
            .map(|s| status_str(*s))
            .collect::<Vec<_>>()
            .join(", ")
    };
    crate::human_err!("canon subjects move: review guard for {} → {} (spec_coverage.require_review, scope: {scope})", status_str(from), status_str(to));
    if from == SubjectStatus::Shipped && to == SubjectStatus::Verifying {
        crate::human_err!("canon subjects move:   skipped unreviewed-promotion — a reopen moves the subject back to fix its gaps; shipping again runs it");
        crate::human_err!("canon subjects move:   skipped open-blocker — a reopen moves the subject back to fix its gaps; shipping again runs it");
        return;
    }
    if !rr.covers(to) {
        crate::human_err!("canon subjects move:   skipped unreviewed-promotion — `{}` is not in require_review.scope", status_str(to));
        crate::human_err!(
            "canon subjects move:   skipped open-blocker — `{}` is not in require_review.scope",
            status_str(to)
        );
        return;
    }
    let rule = if rr.distinct_actor {
        "a signed review, current with the spec and evidence it pinned, by an actor, and from a session, other than its evidence's"
    } else {
        "a signed review, current with the spec and evidence it pinned"
    };
    crate::human_err!(
        "canon subjects move:   ran unreviewed-promotion — every owned scenario needs {rule}"
    );
    if rr.block_on_findings {
        crate::human_err!("canon subjects move:   ran open-blocker — {changes} adopted change(s) checked for open blocker findings");
    } else {
        crate::human_err!("canon subjects move:   skipped open-blocker — require_review.block_on_findings is false");
    }
}
