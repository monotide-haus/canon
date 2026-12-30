//! What `canon subjects` answers: the subject as it stands, with its status waivers.

use super::status::status_str;
use canon_gate::GateContext;
use canon_model::Subject;
use chrono::Utc;
use std::path::Path;

/// Report a written subject: `human` and the `next:` line, or on `--json`
/// the full record body (the updated record) with `meta.next` for the
/// subject.
pub(crate) fn report_subject(
    repo: &Path,
    subject: &Subject,
    verb: &str,
    written: Option<bool>,
    json: bool,
    human: &str,
) {
    report_subject_warning(repo, subject, verb, written, json, human, &[]);
}

/// [`report_subject`] with `warnings`: said on stderr, and in `--json`
/// carried in `meta.warnings` ([`crate::json_out::warnings_meta`]).
pub(crate) fn report_subject_warning(
    repo: &Path,
    subject: &Subject,
    verb: &str,
    written: Option<bool>,
    json: bool,
    human: &str,
    warnings: &[crate::json_out::Warning],
) {
    // `written`: `None` for a dry run, else whether a record was written.
    let dry_run = written.is_none();
    if !json {
        println!("{human}");
    }
    let meta = crate::json_out::warnings_meta(warnings);
    for warning in warnings {
        crate::human_err!("canon subjects {verb}: warning: {}", warning.message);
    }
    let scope = crate::next::Scope::Subject(subject.subject_id.as_str().to_string());
    if dry_run {
        // A preview marks itself: the subject as it would stand, plus `dryRun`.
        crate::next::finish_with_meta(
            repo,
            &format!("subjects {verb}"),
            &scope,
            false,
            json,
            &SubjectPreviewReport {
                subject: SubjectReport::of(subject),
                dry_run: true,
            },
            meta,
        );
    } else if verb == "move" {
        let overrides = subject
            .status_override
            .iter()
            .flat_map(|waiver| {
                // One entry per distinct code of the refusals the waiver waived: the code each of them answers with.
                let codes: std::collections::BTreeSet<&'static str> = waiver
                    .waived
                    .iter()
                    .filter_map(|waived| canon_gate::FailureClass::from_str_exact(&waived.class))
                    .map(crate::gate_refusal::subject_code)
                    .collect();
                codes
                    .into_iter()
                    .map(|code| crate::reports::Override {
                        code: code.to_string(),
                        reason: waiver.reason.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        crate::next::finish_with_meta(
            repo,
            "subjects move",
            &scope,
            false,
            json,
            &SubjectMoveReport { subject, overrides },
            meta,
        );
    } else {
        crate::next::finish_with_meta(
            repo,
            &format!("subjects {verb}"),
            &scope,
            false,
            json,
            &SubjectReport::of(subject),
            meta,
        );
    }
}

/// `data` of the subject leaves: the item's `id` (the subject id, ATIP-0018 1.2) and the Subject record, embedded verbatim (it keeps the
/// ledger record's own schema and snake_case keys).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct SubjectReport<'a> {
    pub id: &'a str,
    #[serde(flatten)]
    pub subject: &'a Subject,
    /// `subjects get` only (0.56): how many of the subject's `@proof:live` scenarios still wait for live evidence. Omitted when none
    /// waits, and by every other command.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_proof_waiting: Option<usize>,
    /// `subjects get` only (0.58): where each of the subject's changes stands in its workflows; omitted when none has an
    /// event or a tagged record, and by every other command.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<crate::workflow::commands::WorkflowSummary>,
    /// `subjects get` only: honest lifecycle step projection (`done` / `current` / `todo` / `skipped`), ensuring
    /// skipped steps on `adopted` and `hotfixed` subjects are never reported as `done`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<canon_model::SubjectStepStatus>,
}

impl<'a> SubjectReport<'a> {
    pub fn of(subject: &'a Subject) -> Self {
        Self {
            id: subject.subject_id.as_str(),
            subject,
            live_proof_waiting: None,
            workflows: Vec::new(),
            steps: Vec::new(),
        }
    }
}

impl crate::json_out::Report for SubjectReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
    const STATE_IN_DATA: bool = false;
}

/// One line per subject that stands in its status under a waiver (D12):
/// who waived which refusals, when, and why. `canon status` lists them as
/// warnings for the human; they never fail anything.
pub fn override_lines(ctx: &GateContext) -> Vec<String> {
    let mut lines: Vec<(chrono::DateTime<Utc>, String)> = canon_gate::spec_coverage::latest_subjects(ctx)
        .into_iter()
        .filter_map(|subject| {
            let waiver = subject.status_override.as_ref().filter(|w| w.to == subject.status)?;
            let waived = waiver.waived.iter().map(|w| format!("{} {}", w.class, w.subject)).collect::<Vec<_>>().join(", ");
            Some((
                subject.envelope.at,
                format!(
                    "subject {} was moved to {} by `{}` at {} past {} refusal(s) ({waived}) (override: {})",
                    subject.subject_id.as_str(),
                    status_str(subject.status),
                    waiver.actor.agent_id,
                    subject.envelope.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                    waiver.waived.len(),
                    waiver.reason
                ),
            ))
        })
        .collect();
    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect()
}

/// `data` of `subjects move`: the Subject record, plus the refusals `--override-reason` waived (D12).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMoveReport<'a> {
    #[serde(flatten)]
    pub subject: &'a Subject,
    /// The refusals this move waived under `--override-reason`; empty when nothing was waived. The record's `status_override` lists each waived violation.
    pub overrides: Vec<crate::reports::Override>,
}

impl crate::json_out::Report for SubjectMoveReport<'_> {}

/// `data` of a subject leaf under `--dry-run`: the Subject as it would stand, plus `dryRun`.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectPreviewReport<'a> {
    #[serde(flatten)]
    pub subject: SubjectReport<'a>,
    /// Always true.
    pub dry_run: bool,
}

impl crate::json_out::Report for SubjectPreviewReport<'_> {}
