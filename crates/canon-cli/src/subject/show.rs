//! `canon subjects get`: the subject with what its review guard says.

use super::find_subject;
use super::report::SubjectReport;
use super::status::status_str;
use crate::cli_error::CliErrorExt as _;
use crate::context::{resolve_canon_yaml, resolve_repo_root};
use canon_gate::asked::covers;
use canon_gate::lint::{At, Level, RuleId};
use canon_gate::review_gate::wants_distinct_actor;
use canon_gate::{GateContext, GateCtx, PolicyResolution};
use canon_model::{StepState, Subject, SubjectId, SubjectStatus, SubjectStepStatus};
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
            return crate::read_cause::repo_error(e.to_string()).emit("canon subjects get", json);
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
    let steps = project_steps(&subject);
    if json {
        let mut report = SubjectReport::of(&subject);
        report.live_proof_waiting = Some(live_proof_waiting).filter(|n| *n > 0);
        report.workflows = workflows;
        report.steps = steps;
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
        if let Some(hotfix) = &subject.hotfix {
            let change = hotfix
                .change_id
                .as_ref()
                .map_or_default(|c| format!(", change: {}", c.as_str()));
            println!(
                "  hotfix: prior={}, pir_due={}{change}, reason={}",
                status_str(hotfix.prior_status),
                hotfix
                    .pir_due_at
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                hotfix.reason
            );
        }
        if matches!(
            subject.status,
            SubjectStatus::Adopted | SubjectStatus::Hotfixed
        ) {
            let summary: Vec<String> = steps
                .iter()
                .map(|s| format!("{}={}", s.step, step_state_str(s.state)))
                .collect();
            println!("  steps: {}", summary.join(", "));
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
/// it skips. Silent when the policy asks for no review and about no blocker, so a repo
/// that never opted in sees exactly the pre-0.12 output.
pub(crate) fn report_review_guard(
    policy: &PolicyResolution,
    from: SubjectStatus,
    to: SubjectStatus,
    changes: usize,
) {
    if !policy.lint.problems().is_empty() {
        crate::warn_err!(
            "POLICY_SPEC_COVERAGE_INVALID",
            "canon subjects move: review guard skipped — what the policy{} asks of the lint rules cannot be told; `canon gate check` reports why",
            crate::served::within(canon_model::paths::POLICY_FILE)
        );
        return;
    }
    let now = policy.lint.settings_at(At::Now);
    let is_on = |rule: RuleId| now.rule(rule).level != Level::Off;
    let review = RuleId::REVIEW_MISSING;
    let blockers = [RuleId::OPEN_BLOCKER, RuleId::BLOCKER_UNVERIFIED];
    if to == SubjectStatus::Adopted {
        crate::human_err!(
            "canon subjects move: review guard for {} → {}",
            status_str(from),
            status_str(to)
        );
        crate::human_err!(
            "canon subjects move:   ran surface-review — adopting requires a current passing surface review (`verdict: pass`, `fidelity: shown`)"
        );
        crate::human_err!(
            "canon subjects move:   ran open-blocker — {changes} adopted change(s) checked for open blocker findings"
        );
        return;
    }
    if !is_on(review) && !blockers.into_iter().any(is_on) {
        return;
    }
    crate::human_err!(
        "canon subjects move: review guard for {} → {}",
        status_str(from),
        status_str(to)
    );
    if from == SubjectStatus::Shipped && to == SubjectStatus::Verifying {
        crate::human_err!(
            "canon subjects move:   skipped unreviewed-promotion — a reopen moves the subject back to fix its gaps; shipping again runs it"
        );
        crate::human_err!(
            "canon subjects move:   skipped open-blocker — a reopen moves the subject back to fix its gaps; shipping again runs it"
        );
        return;
    }
    // Why a check does not run: every rule of it is off, or none has the status in its scope.
    let skipped = |rules: &[RuleId]| {
        let names: Vec<String> = rules.iter().map(|rule| format!("`{rule}`")).collect();
        let names = names.join(" and ");
        if !rules.iter().any(|rule| is_on(*rule)) {
            Some(format!("{names} off"))
        } else if !rules
            .iter()
            .any(|rule| is_on(*rule) && covers(now, *rule, Some(to)))
        {
            Some(format!(
                "`{}` is not in the scope of {names}",
                status_str(to)
            ))
        } else {
            None
        }
    };
    if let Some(why) = skipped(&[review]) {
        crate::human_err!("canon subjects move:   skipped unreviewed-promotion — {why}");
    } else {
        let rule = if wants_distinct_actor(now, review) {
            "a signed review, current with the spec and evidence it pinned, by an actor, and from a session, other than its evidence's"
        } else {
            "a signed review, current with the spec and evidence it pinned"
        };
        crate::human_err!(
            "canon subjects move:   ran unreviewed-promotion — every owned scenario needs {rule}"
        );
    }
    if let Some(why) = skipped(&blockers) {
        crate::human_err!("canon subjects move:   skipped open-blocker — {why}");
    } else {
        crate::human_err!(
            "canon subjects move:   ran open-blocker — {changes} adopted change(s) checked for open blocker findings"
        );
    }
}

fn step_state_str(state: StepState) -> &'static str {
    match state {
        StepState::Done => "done",
        StepState::Current => "current",
        StepState::Todo => "todo",
        StepState::Skipped => "skipped",
    }
}

/// Honest step projection for `canon subjects get`: exception states (`adopted`, `hotfixed`)
/// mark skipped standard-lifecycle steps as [`StepState::Skipped`], never [`StepState::Done`].
pub(crate) fn project_steps(subject: &Subject) -> Vec<SubjectStepStatus> {
    let step = |name: &str, state: StepState| SubjectStepStatus {
        step: name.to_string(),
        state,
    };
    match subject.status {
        SubjectStatus::Proposed => vec![
            step("proposed", StepState::Current),
            step("specced", StepState::Todo),
            step("building", StepState::Todo),
            step("verifying", StepState::Todo),
            step("shipped", StepState::Todo),
        ],
        SubjectStatus::Specced => vec![
            step("proposed", StepState::Done),
            step("specced", StepState::Current),
            step("building", StepState::Todo),
            step("verifying", StepState::Todo),
            step("shipped", StepState::Todo),
        ],
        SubjectStatus::Building => vec![
            step("proposed", StepState::Done),
            step("specced", StepState::Done),
            step("building", StepState::Current),
            step("verifying", StepState::Todo),
            step("shipped", StepState::Todo),
        ],
        SubjectStatus::Verifying => vec![
            step("proposed", StepState::Done),
            step("specced", StepState::Done),
            step("building", StepState::Done),
            step("verifying", StepState::Current),
            step("shipped", StepState::Todo),
        ],
        SubjectStatus::Shipped => vec![
            step("proposed", StepState::Done),
            step("specced", StepState::Done),
            step("building", StepState::Done),
            step("verifying", StepState::Done),
            step("shipped", StepState::Done),
        ],
        SubjectStatus::Adopted => vec![
            step("proposed", StepState::Skipped),
            step("specced", StepState::Skipped),
            step("building", StepState::Skipped),
            step("verifying", StepState::Skipped),
            step("adopted", StepState::Current),
            step("shipped", StepState::Todo),
        ],
        SubjectStatus::Hotfixed => {
            let prior = subject
                .hotfix
                .as_ref()
                .map_or(SubjectStatus::Proposed, |h| h.prior_status);
            let prior_step = |rank: u8| -> StepState {
                let prior_rank = match prior {
                    SubjectStatus::Proposed => 0,
                    SubjectStatus::Specced => 1,
                    SubjectStatus::Building => 2,
                    SubjectStatus::Verifying => 3,
                    SubjectStatus::Shipped => 4,
                    SubjectStatus::Adopted | SubjectStatus::Hotfixed | SubjectStatus::Retired => {
                        return StepState::Skipped;
                    }
                };
                if rank <= prior_rank {
                    StepState::Done
                } else {
                    StepState::Skipped
                }
            };
            vec![
                step("proposed", prior_step(0)),
                step("specced", prior_step(1)),
                step("building", prior_step(2)),
                step("verifying", prior_step(3)),
                step("hotfixed", StepState::Current),
                step("pir", StepState::Todo),
            ]
        }
        SubjectStatus::Retired => vec![step("retired", StepState::Done)],
    }
}
