//! The gate's step completion of a change, and what shipping it still requires.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::lint::{At, Level, RuleId};
use canon_gate::{GateContext, Violation};
use canon_model::files::workflow::EvidenceSpec;
use canon_model::{ChangeId, WorkflowEvent};

use super::define::Step;
use super::gate::released_versions;
use super::progress::StepStatus;
use super::record::{Context, Workflows};
use super::status::change_tags;
use super::tags::{brief_touched_paths, brief_workflow_tag, followed_workflows};
use super::violations::{definition_and_lock_violations, event_violations};
use super::waivers::{counted, reason_words, released_by_waiver, valid_waived_triggers};

/// `violations` as the policy judges what was written at `at`: each of a lint rule at the level of the rule, or not at all.
pub(crate) fn leveled(
    gate_ctx: &GateContext,
    at: At,
    violations: Vec<Violation>,
) -> Vec<Violation> {
    violations
        .into_iter()
        .filter_map(|violation| {
            let Some(rule) = violation.rule() else {
                return Some(violation);
            };
            let level = gate_ctx.lint(rule, || at, &violation.subject, |_| true)?;
            Some(violation.lint(rule, level))
        })
        .collect()
}

/// Completion checks for one active `change`, whatever the policy says of the rules they are of ([`leveled`] asks it): when `require_unconditional` is true (a `verifying → shipped` move),
/// `workflows.required: true` enforces scale judgement and at least one completed workflow even when the change has
/// zero workflow events or tags; when false (retrospective `canon gate check` / `canon status` on already-shipped
/// subjects), historical changes that carry no workflow event, tag or brief frontmatter stay valid while every change
/// that entered a workflow must have every selected step settled.
pub(crate) fn change_completion_violations(
    repo: &Path,
    ctx: &Context<'_>,
    change: &ChangeId,
    prefix: &str,
    require_unconditional: bool,
    extra_forced_all: &BTreeSet<String>,
) -> Vec<canon_gate::Violation> {
    if !ctx.defs.configured {
        return Vec::new();
    }
    let events = ctx.change_events(change);
    let tags = change_tags(ctx, change);
    let brief_wf = brief_workflow_tag(repo, change);
    let mut out = Vec::new();
    let mut forced_all: BTreeSet<String> = extra_forced_all.clone();
    // Why a workflow is still asked although nothing a reader sees asks for it any more, by workflow.
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let waived = valid_waived_triggers(&ctx.defs, &events);
    if !ctx.defs.config.triggers.is_empty() {
        let (touched, released) = brief_touched_paths(repo, ctx, change).unwrap_or_else(|error| {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}the `touches` of change `{}`'s brief cannot be read: {}",
                    change.as_str(),
                    error.message()
                ),
            ));
            (Vec::new(), Vec::new())
        });
        if !touched.is_empty() {
            for (trigger, hits) in
                super::define::matching_triggers(&ctx.defs.config.triggers, &touched)
            {
                if waived.contains(&trigger.id) {
                    continue;
                }
                let only_released = hits.iter().all(|hit| released.contains(hit));
                for wf in &trigger.require_workflows {
                    forced_all.insert(wf.0.clone());
                    if only_released {
                        notes.entry(wf.0.clone()).or_insert_with(|| {
                            format!(
                                "; trigger `{}` still requires it for `{}`, which the brief's approval or approving review read and `touches` no longer lists: only a new approval accepts a changed list",
                                trigger.id,
                                hits.join("`, `")
                            )
                        });
                    }
                }
            }
        }
    }
    let has_activity = counted(&events).next().is_some()
        || !tags.is_empty()
        || brief_wf.is_some()
        || !forced_all.is_empty();
    if !require_unconditional && !has_activity {
        return out;
    }
    let closures = super::progress::closures(&events);
    let judge = super::progress::latest_judge(&events, None);
    let missing_scale =
        ctx.defs.config.required && ctx.defs.config.scale.is_some() && judge.is_none();
    let level = match ctx.level(change) {
        Ok(level) => level,
        Err(error) => {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}scale judgement for change `{}` cannot be resolved: {}",
                    change.as_str(),
                    error.message()
                ),
            ));
            None
        }
    };
    let released = released_by_waiver(
        &ctx.defs,
        &waived,
        level.as_ref(),
        brief_wf.as_deref(),
        &forced_all,
    );
    // What is followed without the triggers: its steps are asked for whatever the paths are.
    let own = if forced_all.is_empty() {
        Vec::new()
    } else {
        let none = BTreeSet::new();
        followed_workflows(
            ctx,
            change,
            &events,
            level.as_ref(),
            &none,
            brief_wf.clone(),
        )
    };
    let followed = followed_workflows(ctx, change, &events, level.as_ref(), &forced_all, brief_wf);
    let all_closed = !require_unconditional && followed.is_empty() && !closures.is_empty();
    if missing_scale && !all_closed {
        let command = format!(
            "canon workflows judge {} --level <id> --answer <criterion>=<value>",
            change.as_str()
        );
        out.push(
            canon_gate::Violation::new(
                canon_gate::FailureClass::UncoveredCell,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}change `{}` has no scale judgement (WORKFLOW_SCALE_REQUIRED) — run `{command}`",
                    change.as_str()
                ),
            )
            .with_command(command)
            .lint(RuleId::WORKFLOW_SCALE, Level::Error),
        );
    }
    for (workflow, trigger) in released {
        notes.entry(workflow.to_string()).or_insert_with(|| {
            format!("; trigger `{trigger}` is waived for this change, and `{workflow}` stays asked because the change has records of it: a waiver discards no record")
        });
    }
    if ctx.defs.config.required && followed.is_empty() && !missing_scale && !all_closed {
        let command = format!(
            "canon workflows done {} --workflow <id>@<version> --step <step-id>",
            change.as_str()
        );
        out.push(
            canon_gate::Violation::new(
                canon_gate::FailureClass::UncoveredCell,
                format!("workflow {}", change.as_str()),
                format!(
                    "{prefix}change `{}` has no workflow progress while `workflows.required: true` (WORKFLOW_REQUIRED) — run `{command}`",
                    change.as_str()
                ),
            )
            .with_command(command)
            .lint(RuleId::WORKFLOW_STEP, Level::Error),
        );
    }
    let mut resolved_progress = Vec::new();
    for workflow in &followed {
        let Some(effective) = ctx.defs.effective.get(workflow) else {
            out.push(canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                format!("workflow {workflow}"),
                format!(
                    "{prefix}change `{}` follows `{workflow}`, which has no valid effective definition",
                    change.as_str()
                ),
            ));
            continue;
        };
        let forced = forced_all.contains(workflow);
        let progress = if forced {
            let all_steps = super::progress::selected(effective, None);
            super::progress::covered(
                repo,
                &ctx.defs,
                effective,
                &events,
                level.as_ref(),
                &all_steps,
            )
        } else {
            match ctx.progress(change, effective) {
                Ok(progress) => progress,
                Err(error) => {
                    out.push(canon_gate::Violation::new(
                        canon_gate::FailureClass::MalformedEvidence,
                        format!("workflow {}:{workflow}", change.as_str()),
                        format!(
                            "{prefix}workflow progress for `{}` in `{workflow}` cannot be computed: {}",
                            change.as_str(),
                            error.message()
                        ),
                    ));
                    continue;
                }
            }
        };
        resolved_progress.push((workflow.as_str(), effective, forced, progress));
    }
    let completed_newer: Vec<(&str, &super::progress::WorkflowProgress)> = resolved_progress
        .iter()
        .filter(|(_, effective, forced, progress)| {
            let any_settled = progress
                .steps
                .iter()
                .any(|s| matches!(s.status, StepStatus::Done | StepStatus::Skipped));
            let all_satisfied = progress.steps.iter().all(|s| {
                if *forced
                    && s.status == StepStatus::Skipped
                    && effective.step(&s.step).is_some_and(|d| !d.skippable)
                {
                    return false;
                }
                s.status.satisfies()
            });
            any_settled && all_satisfied
        })
        .map(|(workflow, _, _, progress)| (*workflow, progress))
        .collect();
    for (workflow, effective, forced, progress) in &resolved_progress {
        let workflow = *workflow;
        let effective = *effective;
        let forced = *forced;
        // A step only a trigger asks for is the trigger's.
        let selection = (forced && own.iter().any(|w| w == workflow))
            .then(|| super::progress::selected(effective, level.as_ref()));
        let rule_of = |step: &String| {
            if !forced || selection.as_ref().is_some_and(|steps| steps.contains(step)) {
                RuleId::WORKFLOW_STEP
            } else {
                RuleId::WORKFLOW_TRIGGER
            }
        };
        for step in &progress.steps {
            if forced
                && step.status == StepStatus::Skipped
                && let Some(def_step) = effective.step(&step.step)
                && !def_step.skippable
            {
                out.push(
                            canon_gate::Violation::new(
                                canon_gate::FailureClass::MalformedEvidence,
                                format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                                format!(
                                    "{prefix}change `{}` skipped non-skippable step `{}` in triggered workflow `{workflow}` (WORKFLOW_STEP_NOT_SKIPPABLE)",
                                    change.as_str(),
                                    step.step
                                ),
                            )
                            .lint(rule_of(&step.step), Level::Error),
                        );
                continue;
            }
            if step.status.satisfies() {
                continue;
            }
            // A completed newer version of the same workflow ID satisfies an older version's incomplete step
            // only when that newer version actually settled the exact same step ID.
            let covered_by_newer = completed_newer.iter().any(|(newer_wf, newer_prog)| {
                super::progress::is_newer(workflow, newer_wf)
                    && newer_prog.status(&step.step).is_some_and(|newer_step| {
                        newer_step.status == StepStatus::Done
                            || newer_step.status == StepStatus::NotNeeded
                            || (newer_step.status == StepStatus::Skipped
                                && effective.step(&step.step).is_none_or(|d| d.skippable))
                    })
            });
            if covered_by_newer {
                continue;
            }
            let or_cover = if super::progress::touched(&events, workflow, &step.step) {
                None
            } else {
                super::progress::could_cover(
                    &ctx.defs,
                    effective,
                    &step.step,
                    followed.iter().map(String::as_str),
                )
            }
            .map_or_default(|c| format!("; or record it under {c}"));
            let of_step = |verb: &str| {
                format!(
                    "canon workflows {verb} {} --workflow {workflow} --step {}",
                    change.as_str(),
                    step.step
                )
            };
            // The refusal names the step; the next step of `canon status` also names what the definition asks of whoever takes it.
            let asked = |verb: &str, roles: &[String], evidence: Option<&EvidenceSpec>| {
                let mut command = of_step(verb);
                if verb == "verify" {
                    command.push_str(" --result <pass|fail>");
                }
                if let Some(evidence) = evidence.filter(|evidence| evidence.required) {
                    command.push_str(&format!(" --evidence <{}>", evidence.kind.as_str()));
                }
                match roles {
                    [] => {}
                    [role] => command.push_str(&format!(" --workflow-role {role}")),
                    roles => command.push_str(&format!(" --workflow-role <{}>", roles.join("|"))),
                }
                command + " --actor <unit> --session <session>"
            };
            let defined = effective.step(&step.step);
            // A workflow names roles of its own; one that is canon's too says whose step it is.
            let canons = |roles: &[String]| {
                roles
                    .iter()
                    .find(|role| crate::role::Role::parse(role).is_some())
                    .cloned()
            };
            let (detail, command, role) = match step.status {
                StepStatus::AwaitingVerification => {
                    let pending_note = if step.pending_roles.is_empty() {
                        String::new()
                    } else {
                        format!("; pending roles: {}", step.pending_roles.join(", "))
                    };
                    let listed = defined.map_or_else(Vec::new, Step::verify_roles);
                    let roles = if step.pending_roles.is_empty() {
                        &listed
                    } else {
                        &step.pending_roles
                    };
                    let evidence = defined
                        .and_then(|step| step.verify.as_ref())
                        .and_then(|verify| verify.evidence.as_ref());
                    (
                        format!(
                            "{prefix}change `{}` has unverified workflow step `{}` in `{workflow}` (awaiting verification{pending_note}) — verify it from another session with `{} --result pass`{or_cover}",
                            change.as_str(),
                            step.step,
                            of_step("verify")
                        ),
                        asked("verify", roles, evidence),
                        canons(roles),
                    )
                }
                status => {
                    let roles = defined.map_or(&[][..], |step| step.role.as_slice());
                    let (state, verb) = if status == StepStatus::Reopened {
                        ("reopened", "settle it again")
                    } else {
                        ("incomplete", "complete it")
                    };
                    (
                        format!(
                            "{prefix}change `{}` has {state} workflow step `{}` in `{workflow}` ({}) — {verb} with `{}`{or_cover}",
                            change.as_str(),
                            step.step,
                            status.as_str(),
                            of_step("done")
                        ),
                        asked("done", roles, defined.map(|step| &step.evidence)),
                        canons(roles),
                    )
                }
            };
            out.push(
                canon_gate::Violation::new(
                    canon_gate::FailureClass::UncoveredCell,
                    format!("workflow {}:{workflow}:{}", change.as_str(), step.step),
                    format!("{detail}{}", notes.get(workflow).map_or("", String::as_str)),
                )
                .with_step(command, role)
                .lint(rule_of(&step.step), Level::Error),
            );
        }
    }
    out
}

/// Whether `violation` is structurally waived by an active `adopted` subject linked to `change`
/// (`status_override.to == Adopted` and `status_override.covers(class, subject)`). Used in retrospective
/// `shipped_judged` and `canon status` checks when an older shared `shipped` subject pulls in a change that
/// already moved to an `adopted` subject carrying an explicit `status_override.waived`.
pub(crate) fn waived_in_adopted_subject(
    gate_ctx: &GateContext,
    change: &ChangeId,
    violation: &Violation,
) -> bool {
    canon_gate::spec_coverage::latest_subjects(gate_ctx)
        .into_iter()
        .filter(|subject| subject.status == canon_model::SubjectStatus::Adopted)
        .filter(|subject| {
            subject.subject_id.as_str() == change.as_str()
                || canon_gate::spec_coverage::subject_change_ids(gate_ctx, subject).contains(change)
        })
        .filter_map(|subject| {
            subject
                .status_override
                .as_ref()
                .filter(|ov| ov.to == canon_model::SubjectStatus::Adopted)
        })
        .any(|ov| ov.covers(violation.class.as_str(), &violation.subject))
}

/// Workflow guard for `verifying → shipped` (`require_unconditional = true`, unwaivable) and for `canon status`
/// red flags on already-shipped subjects (`require_unconditional = false`). `at` is the time a step that is missing is asked about.
pub fn ship_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    workflows: &Workflows<'_>,
    judged: &[ChangeId],
    prefix: &str,
    require_unconditional: bool,
    at: At,
) -> Vec<canon_gate::Violation> {
    let config = match workflows.config() {
        Ok(config) => config,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "workflows",
                format!(
                    "{prefix}the workflow configuration cannot be read: {}",
                    error.message()
                ),
            )];
        }
    };
    if config.root.is_none() {
        return Vec::new();
    }
    let wf_ctx = match workflows.context() {
        Ok(ctx) => ctx,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "workflows",
                format!(
                    "{prefix}the workflow definitions or events cannot be read: {}",
                    error.message()
                ),
            )];
        }
    };
    let mut out =
        definition_and_lock_violations(&wf_ctx.defs, &BTreeSet::new(), &BTreeSet::new(), prefix);
    let judged_events: Vec<WorkflowEvent> = wf_ctx
        .events
        .iter()
        .filter(|e| judged.contains(&e.change_id) && !gate_ctx.set_aside.is_closed(&e.change_id))
        .cloned()
        .collect();
    let released = released_versions(wf_ctx, &BTreeMap::new());
    out.extend(event_violations(
        repo,
        gate_ctx,
        &wf_ctx.defs,
        &judged_events,
        prefix,
        &released,
    ));
    out.extend(super::roles::violations(
        wf_ctx,
        |change| judged.contains(change) && !gate_ctx.set_aside.is_closed(change),
        prefix,
        &released,
    ));
    let empty_forced = BTreeSet::new();
    for change in judged {
        if gate_ctx.set_aside.is_closed(change) {
            continue;
        }
        let mut found = change_completion_violations(
            repo,
            wf_ctx,
            change,
            prefix,
            require_unconditional,
            &empty_forced,
        );
        if !require_unconditional {
            found.retain(|v| !waived_in_adopted_subject(gate_ctx, change, v));
        }
        out.extend(leveled(gate_ctx, at, found));
    }
    out
}

/// Workflow guard for `→ adopted` (0.79.1, #528):
/// - Preserves legacy exemption when a change has zero attached workflow records (`require_unconditional = false`).
/// - Returns `(blocking, waivable)`:
///   - When an earlier version of the same workflow ID already completed all steps on the change, pending/unverified
///     step violations on a later-attached version go into `waivable` (requiring `--override-reason` and recording the
///     unfinished workflow steps structurally in `Subject.status_override.waived`).
///   - All other workflow completion / event / role violations go into `blocking` (unwaivable).
pub fn adopted_workflow_violations(
    repo: &Path,
    gate_ctx: &canon_gate::GateContext,
    workflows: &Workflows<'_>,
    judged: &[ChangeId],
    prefix: &str,
) -> (Vec<canon_gate::Violation>, Vec<canon_gate::Violation>) {
    let config = match workflows.config() {
        Ok(config) => config,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    canon_gate::FailureClass::MalformedEvidence,
                    "workflows",
                    format!(
                        "{prefix}the workflow configuration cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
            );
        }
    };
    if config.root.is_none() {
        return (Vec::new(), Vec::new());
    }
    let wf_ctx = match workflows.context() {
        Ok(ctx) => ctx,
        Err(error) => {
            return (
                vec![canon_gate::Violation::new(
                    canon_gate::FailureClass::MalformedEvidence,
                    "workflows",
                    format!(
                        "{prefix}the workflow definitions or events cannot be read: {}",
                        error.message()
                    ),
                )],
                Vec::new(),
            );
        }
    };
    let mut blocking = Vec::new();
    let mut waivable = Vec::new();
    let empty_forced = BTreeSet::new();
    let active_changes: Vec<&ChangeId> = judged
        .iter()
        .filter(|change| !gate_ctx.set_aside.is_closed(change))
        .filter(|change| {
            let events = wf_ctx.change_events(change);
            let tags = change_tags(wf_ctx, change);
            let brief_wf = brief_workflow_tag(repo, change);
            counted(&events).next().is_some() || !tags.is_empty() || brief_wf.is_some()
        })
        .collect();
    if !active_changes.is_empty() {
        let judged_events: Vec<WorkflowEvent> = wf_ctx
            .events
            .iter()
            .filter(|e| active_changes.contains(&&e.change_id))
            .cloned()
            .collect();
        let released = released_versions(wf_ctx, &BTreeMap::new());
        blocking.extend(event_violations(
            repo,
            gate_ctx,
            &wf_ctx.defs,
            &judged_events,
            prefix,
            &released,
        ));
        blocking.extend(super::roles::violations(
            wf_ctx,
            |change| active_changes.contains(&change),
            prefix,
            &released,
        ));
    }
    for change in judged {
        if gate_ctx.set_aside.is_closed(change) {
            continue;
        }
        let found = change_completion_violations(repo, wf_ctx, change, "", false, &empty_forced);
        let leveled_found = leveled(gate_ctx, At::Now, found);
        if leveled_found.is_empty() {
            continue;
        }
        let events = wf_ctx.change_events(change);
        let tags = change_tags(wf_ctx, change);
        let level = wf_ctx.level(change).ok().flatten();
        let waived = valid_waived_triggers(&wf_ctx.defs, &events);
        let mut forced_all: BTreeSet<String> = BTreeSet::new();
        if !wf_ctx.defs.config.triggers.is_empty()
            && let Ok((touched, _)) = brief_touched_paths(repo, wf_ctx, change)
        {
            for (trigger, _) in
                super::define::matching_triggers(&wf_ctx.defs.config.triggers, &touched)
            {
                if waived.contains(&trigger.id) {
                    continue;
                }
                for wf in &trigger.require_workflows {
                    forced_all.insert(wf.0.clone());
                }
            }
        }
        let mut seen_versions: BTreeSet<String> = events
            .iter()
            .filter_map(|e| e.workflow.clone())
            .chain(tags.into_iter().map(|t| t.workflow))
            .chain(brief_workflow_tag(repo, change))
            .collect();
        let completed_versions: Vec<String> = std::mem::take(&mut seen_versions)
            .into_iter()
            .filter(|wf| {
                let Some(eff) = wf_ctx.defs.effective.get(wf) else {
                    return false;
                };
                let prog = if forced_all.contains(wf) {
                    let all_steps = super::progress::selected(eff, None);
                    Some(super::progress::covered(
                        repo,
                        &wf_ctx.defs,
                        eff,
                        &events,
                        level.as_ref(),
                        &all_steps,
                    ))
                } else {
                    wf_ctx.progress(change, eff).ok()
                };
                prog.is_some_and(|prog| {
                    prog.steps
                        .iter()
                        .any(|s| matches!(s.status, StepStatus::Done | StepStatus::Skipped))
                        && prog.steps.iter().all(|s| s.status.satisfies())
                })
            })
            .collect();
        let change_created_at = gate_ctx
            .changes
            .iter()
            .filter(|c| &c.change_id == change)
            .map(|c| c.envelope.at)
            .chain(events.iter().map(|e| e.envelope.at))
            .chain(
                gate_ctx
                    .reviews
                    .iter()
                    .filter(|r| r.change_id.as_ref() == Some(change))
                    .map(|r| r.envelope.at),
            )
            .chain(
                gate_ctx
                    .findings
                    .iter()
                    .filter(|f| &f.change_id == change)
                    .map(|f| f.envelope.at),
            )
            .min();
        let pre_cutoff = config
            .works_since
            .zip(change_created_at)
            .is_some_and(|(cutoff, created_at)| created_at < cutoff);
        for mut violation in leveled_found {
            let waivable_newer = violation.class == canon_gate::FailureClass::UncoveredCell
                && violation
                    .subject
                    .strip_prefix("workflow ")
                    .and_then(|rest| rest.split_once(':'))
                    .and_then(|(ch, after_ch)| {
                        (ch == change.as_str())
                            .then(|| after_ch.split_once(':').map(|(wf, _)| wf))?
                    })
                    .is_some_and(|wf| {
                        completed_versions
                            .iter()
                            .any(|earlier| super::progress::is_newer(earlier, wf))
                    });
            let waivable_pre_cutoff =
                pre_cutoff && violation.class == canon_gate::FailureClass::UncoveredCell;
            if waivable_newer || waivable_pre_cutoff {
                waivable.push(violation);
            } else {
                violation.detail.insert_str(0, prefix);
                blocking.push(violation);
            }
        }
    }
    (blocking, waivable)
}

/// A requirement of a pull request that a waiver is among the answers to (0.62.3): a waiver speaks for the other changes
/// of the pull request, so a check that passes on it says whose it is.
#[derive(Debug, Clone)]
pub struct WaivedRequirement {
    pub trigger: String,
    pub change: ChangeId,
    pub role: String,
    /// The `waive_reasons` entry the waiver stands on, when it names one.
    pub reason: Option<String>,
    /// The trigger declares `waive_reasons`.
    pub asks_reason: bool,
    pub rationale: String,
}

impl WaivedRequirement {
    /// What `canon gate check --diff` says of it.
    pub fn line(&self) -> String {
        format!(
            "  {}: waived on `{}` by {}{} — {}\n",
            self.trigger,
            self.change.as_str(),
            self.role,
            reason_words(self.reason.as_deref(), self.asks_reason),
            self.rationale
        )
    }
}
