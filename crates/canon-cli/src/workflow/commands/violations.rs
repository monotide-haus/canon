//! The gate's violations of the definitions, the lock, the recorded events and the tagged records.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_gate::GateContext;
use canon_gate::lint::{At, RuleId};
use canon_model::files::workflow::{EvidenceSpec, VerifyMode};
use canon_model::{WorkflowEvent, WorkflowEventId, WorkflowEventKind};

use super::artifact::ArtifactGateError;
use super::define::{Definitions, LOCK_FILE, LockState};
use super::progress::Settling;
use super::waivers::{waived_trigger, withdrawn_waivers};

/// Definition and `.canon/workflows.lock` integrity violations: broken definitions, unlocked or mutated version files,
/// and versions named in records that are missing from the tree or lock.
pub(crate) fn definition_and_lock_violations(
    defs: &Definitions,
    named: &BTreeSet<String>,
    scales: &BTreeSet<String>,
    prefix: &str,
) -> Vec<canon_gate::Violation> {
    let class = canon_gate::FailureClass::MalformedEvidence;
    let mut out = Vec::new();
    for problem in &defs.problems {
        out.push(canon_gate::Violation::new(
            class,
            format!("workflow {}", problem.file),
            format!("{prefix}{} (WORKFLOW_CHECK_FAILED)", problem.line()),
        ));
    }
    let mut checked: BTreeSet<String> = BTreeSet::new();
    for (key, file, digest, state) in defs.lock_states() {
        checked.insert(key.clone());
        match state {
            LockState::Locked => {}
            LockState::Unlocked => out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}`{key}` ({file}) is missing from {LOCK_FILE} (WORKFLOW_UNLOCKED)"),
            )),
            LockState::Changed { locked } => out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}{file} changed after it was locked: digest {digest}, locked {locked} (WORKFLOW_CHANGED)"),
            )),
        }
    }
    for key in named {
        if checked.contains(key) {
            continue;
        }
        if !defs.versions.contains_key(key) {
            out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!(
                    "{prefix}a record names `{key}`, which is missing from the tree (no {}/{} file)",
                    defs.config.root.as_deref().unwrap_or("<workflows.root>"),
                    key.replacen('@', "/", 1) + ".yaml"
                ),
            ));
        }
    }
    for version in scales {
        let key = format!("{}{version}", super::define::SCALE_KEY_PREFIX);
        if checked.contains(&key) {
            continue;
        }
        if !defs.lock.entries.contains_key(&key) {
            out.push(canon_gate::Violation::new(
                class,
                format!("workflow {key}"),
                format!("{prefix}a judgement names scale version {version}, which is missing from {LOCK_FILE} and from the tree"),
            ));
        }
    }
    out
}

/// The reason a `skip` against its definition, and a missing evidence, are let past with.
const NOT_SKIPPABLE: &str = "WORKFLOW_STEP_NOT_SKIPPABLE";
const NO_EVIDENCE: &str = "WORKFLOW_EVIDENCE_PATTERN";

/// Whether advisory mode (0.62) let `event` past the refusal with this `reason`. A mark for another refusal excuses nothing.
fn let_through(event: &WorkflowEvent, reason: &str) -> bool {
    event.envelope.advisory.as_ref().is_some_and(|mark| {
        mark.passed
            .iter()
            .any(|passed| passed.reason.as_deref() == Some(reason))
    })
}

fn lacks_evidence(event: &WorkflowEvent) -> bool {
    event
        .evidence
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
}

/// The detail of an event that settles `step` with no evidence where its definition requires one.
fn without_evidence(
    prefix: &str,
    event: &WorkflowEvent,
    workflow: &str,
    step: &str,
    does: &str,
    as_what: &str,
) -> String {
    format!(
        "{prefix}workflow_event {} {does} `{step}` of `{workflow}` {as_what}without required evidence (WORKFLOW_EVIDENCE_INVALID)",
        event.event_id
    )
}

/// What `gate check` says of `workflow_event` records: what is wrong with one record by itself (a trigger waiver, a
/// `retire` event that retires nothing), and what is wrong with the events that settle a step now
/// ([`super::progress::settling`]): a `skip` of a `skippable: false` step, self-verification (`verify` from the same actor
/// or session as `done`), cross-role session reuse or a missing session under `verify.mode: all`
/// (`WORKFLOW_VERIFY_SESSION_COLLISION`), missing required evidence on a `done`, and artifact
/// digest/`requiredKeys`/`schema` re-verification. A version in `released` (by change, [`released_versions`](super::gate::released_versions)) has no
/// artifact to verify. A skip against the definition and a missing evidence are `workflow-step`, by when the event was
/// recorded.
pub(crate) fn event_violations(
    repo: &Path,
    gate_ctx: &GateContext,
    defs: &Definitions,
    events: &[WorkflowEvent],
    prefix: &str,
    released: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<canon_gate::Violation> {
    let mut out = Vec::new();
    let mut by_change: BTreeMap<&str, Vec<WorkflowEvent>> = BTreeMap::new();
    for event in events {
        by_change
            .entry(event.change_id.as_str())
            .or_default()
            .push(event.clone());
    }
    for (change, change_events) in by_change {
        let level = defs
            .scale
            .as_ref()
            .and_then(|s| s.def.as_ref())
            .and_then(|scale| super::progress::judged_level(&change_events, scale));
        let withdrawn = withdrawn_waivers(&change_events);
        for event in &change_events {
            // a withdrawn waiver waives nothing, so nothing is wrong with what it waives
            if !withdrawn.contains(&event.event_id) || waived_trigger(event).is_none() {
                record_violations(defs, change, event, prefix, &mut out);
            }
        }
        let released = released.get(change);
        let workflows: BTreeSet<&str> = change_events
            .iter()
            .filter_map(|e| e.workflow.as_deref())
            .collect();
        for effective in workflows
            .into_iter()
            .filter_map(|workflow| defs.effective.get(workflow))
        {
            let selection = super::progress::selected(effective, level);
            for settled in super::progress::settling(effective, &change_events) {
                let standing = Standing {
                    repo,
                    gate_ctx,
                    defs,
                    prefix,
                    released: released
                        .is_some_and(|versions| versions.contains(&effective.workflow)),
                    workflow: &effective.workflow,
                    subject: format!(
                        "workflow {change}:{}:{}",
                        effective.workflow, settled.step.id
                    ),
                };
                if settled.event.event == WorkflowEventKind::Skip {
                    if selection.contains(&settled.step.id) {
                        standing.skip(&settled, &mut out);
                    }
                } else {
                    standing.done(&settled, &mut out);
                    standing.independence(&settled, &mut out);
                    standing.pass_evidence(&settled, &mut out);
                }
            }
        }
    }
    out
}

/// What is wrong with one record whatever the other events say: a `retire` that retires nothing, a trigger waiver that
/// waives nothing it may.
fn record_violations(
    defs: &Definitions,
    change: &str,
    event: &WorkflowEvent,
    prefix: &str,
    out: &mut Vec<canon_gate::Violation>,
) {
    let mut report = |subject: String, detail: String| {
        out.push(canon_gate::Violation::new(
            canon_gate::FailureClass::MalformedEvidence,
            subject,
            format!("{prefix}workflow_event {} {detail}", event.event_id),
        ));
    };
    if event.event == WorkflowEventKind::Retire && !super::progress::well_formed_retirement(event) {
        report(
            format!("workflow {change}"),
            format!(
                "retires `{}` for `{}` without a newer version of the same workflow and a rationale; it retires nothing",
                event.workflow.as_deref().unwrap_or_default(),
                event.successor.as_deref().unwrap_or_default()
            ),
        );
        return;
    }
    if event.event == WorkflowEventKind::Close && !super::progress::well_formed_close(event) {
        report(
            format!("workflow {change}"),
            format!(
                "closes `{}` without a `<id>@<version>` workflow and a rationale; it closes nothing",
                event.workflow.as_deref().unwrap_or_default()
            ),
        );
        return;
    }
    let Some(trigger_id) = waived_trigger(event) else {
        return;
    };
    let subject = format!("workflow {change}:trigger:{trigger_id}");
    if event.event != WorkflowEventKind::Skip || event.workflow.is_some() || event.step.is_some() {
        return report(
            subject,
            format!(
                "waives trigger `{trigger_id}` with invalid event kind or non-empty workflow/step (WORKFLOW_TRIGGER_WAIVE_INVALID)"
            ),
        );
    }
    if event.waived_trigger.is_some() && event.waived_once.is_some() {
        return report(
            subject,
            "sets both `waived_trigger` and `waived_once` (WORKFLOW_TRIGGER_WAIVE_INVALID)"
                .to_string(),
        );
    }
    if event.waived_pr.is_some() && event.waived_once.is_none() {
        return report(
            subject,
            "sets `waived_pr` without `waived_once` (WORKFLOW_TRIGGER_WAIVE_INVALID)".to_string(),
        );
    }
    let Some(trigger) = defs.config.triggers.iter().find(|t| t.id == trigger_id) else {
        return report(
            subject,
            format!("waives unknown trigger `{trigger_id}` (WORKFLOW_TRIGGER_UNKNOWN)"),
        );
    };
    if trigger.waive_roles.is_empty() {
        return report(
            subject,
            format!(
                "waives unwaivable trigger `{trigger_id}` (`waive_roles` is empty) (WORKFLOW_TRIGGER_UNWAIVABLE)"
            ),
        );
    }
    let role = event.workflow_role.as_deref();
    if !role.is_some_and(|r| trigger.waive_roles.iter().any(|allowed| allowed == r)) {
        return report(
            subject,
            format!(
                "waives trigger `{trigger_id}` with unauthorized role `{}` (allowed: {}) (WORKFLOW_ROLE_MISMATCH)",
                role.unwrap_or("<none>"),
                trigger.waive_roles.join(", ")
            ),
        );
    }
    if event
        .rationale
        .as_deref()
        .map(str::trim)
        .is_none_or(str::is_empty)
    {
        report(
            subject.clone(),
            format!("waives trigger `{trigger_id}` with a blank rationale"),
        );
    }
    if trigger.require_approval_ref
        && event
            .approval_ref
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
    {
        report(
            subject,
            format!(
                "waives trigger `{trigger_id}` without required `approval_ref` (APPROVAL_INVALID)"
            ),
        );
    }
}

/// The events that settle one step now, as the gate judges them.
struct Standing<'a> {
    repo: &'a Path,
    gate_ctx: &'a GateContext,
    defs: &'a Definitions,
    prefix: &'a str,
    /// The change released the version: it asks for nothing, and takes no record that could answer.
    released: bool,
    workflow: &'a str,
    /// `workflow <change>:<workflow>:<step>`.
    subject: String,
}

impl Standing<'_> {
    fn violation(&self, detail: String) -> canon_gate::Violation {
        canon_gate::Violation::new(
            canon_gate::FailureClass::MalformedEvidence,
            self.subject.clone(),
            detail,
        )
    }

    /// The step `event` leaves short, by the level of `workflow-step`. Of a released version it is not said where advisory
    /// mode let the event past the refusal with `reason`.
    fn step(
        &self,
        event: &WorkflowEvent,
        reason: &str,
        detail: String,
        out: &mut Vec<canon_gate::Violation>,
    ) {
        if self.released && let_through(event, reason) {
            return;
        }
        let rule = RuleId::WORKFLOW_STEP;
        let level = self.gate_ctx.lint(
            rule,
            || At::Record(event.envelope.at),
            &self.subject,
            |_| true,
        );
        out.extend(level.map(|level| self.violation(detail).lint(rule, level)));
    }

    fn skip(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let (step, event) = (settled.step, settled.event);
        // Whether a `skip` of a step with a condition settles it is progress's to say: while needed it is pending.
        if step.skippable || step.not_needed_when.is_some() {
            return;
        }
        let detail = format!(
            "{}workflow_event {} skips non-skippable step `{}` of `{}` (WORKFLOW_STEP_NOT_SKIPPABLE)",
            self.prefix, event.event_id, step.id, self.workflow
        );
        self.step(event, NOT_SKIPPABLE, detail, out);
    }

    /// The evidence of the `done`: present where required, and its artifact as it was recorded (0.59 F3).
    fn done(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let (step, event) = (settled.step, settled.event);
        let lacking = step.evidence.required && lacks_evidence(event);
        if lacking {
            let detail = without_evidence(
                self.prefix,
                event,
                self.workflow,
                &step.id,
                "marks",
                "done ",
            );
            self.step(event, NO_EVIDENCE, detail, out);
        } else if step.evidence.required || event.evidence.is_some() {
            self.artifact(event, &step.evidence, out);
        }
    }

    /// Each pass of the `done` comes from another writer than the `done` and, under `verify.mode: all`, each role's from
    /// its own session.
    fn independence(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let step = settled.step;
        if !step.verify.as_ref().is_none_or(|v| v.independent) {
            return;
        }
        let (prefix, workflow, id) = (self.prefix, self.workflow, &step.id);
        let doer = &settled.event.envelope.actor;
        let mut sessions: Vec<(&str, &str, WorkflowEventId)> = Vec::new();
        // a superseded pass still says who verified: a later one does not hide a self-verification
        for pass in &settled.every_pass {
            let writer = &pass.envelope.actor;
            let session = writer
                .session_id
                .as_ref()
                .map(canon_model::SessionId::as_str);
            let distinct_sessions = matches!(
                (&writer.session_id, &doer.session_id),
                (Some(a), Some(b)) if a != b
            );
            let same_session = session.is_some() && writer.session_id == doer.session_id;
            if same_session || (!distinct_sessions && writer.agent_id == doer.agent_id) {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` from the same actor or session that marked it done (WORKFLOW_SELF_VERIFY)", pass.event_id)));
            }
            if step.verify_mode() != VerifyMode::All {
                continue;
            }
            let Some(session) = session else {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` under `verify.mode: all` without an actor `session_id` (WORKFLOW_VERIFY_SESSION_COLLISION)", pass.event_id)));
                continue;
            };
            let role = pass.workflow_role.as_deref().unwrap_or_default();
            for (other_role, _, other) in
                sessions.iter().filter(|(other_role, other_session, _)| {
                    *other_role != role && *other_session == session
                })
            {
                out.push(self.violation(format!("{prefix}workflow_event {} verifies `{id}` of `{workflow}` for role `{role}` using the same session `{session}` as role `{other_role}` ({other}) (WORKFLOW_VERIFY_SESSION_COLLISION)", pass.event_id)));
            }
            sessions.retain(|(other_role, _, _)| *other_role != role);
            sessions.push((role, session, pass.event_id));
        }
    }

    /// The evidence of the counted passes.
    fn pass_evidence(&self, settled: &Settling<'_>, out: &mut Vec<canon_gate::Violation>) {
        let step = settled.step;
        let Some(spec) = step.verify.as_ref().and_then(|v| v.evidence.as_ref()) else {
            return;
        };
        if self.released {
            return;
        }
        for pass in &settled.passes {
            if spec.required && lacks_evidence(pass) {
                // only an artifact was ever looked for in a pass nobody marked
                if spec.kind == "artifact" || let_through(pass, NO_EVIDENCE) {
                    let detail = without_evidence(
                        self.prefix,
                        pass,
                        self.workflow,
                        &step.id,
                        "verifies",
                        "",
                    );
                    self.step(pass, NO_EVIDENCE, detail, out);
                }
            } else if spec.required || pass.evidence.is_some() {
                self.artifact(pass, spec, out);
            }
        }
    }

    fn artifact(
        &self,
        event: &WorkflowEvent,
        spec: &EvidenceSpec,
        out: &mut Vec<canon_gate::Violation>,
    ) {
        if spec.kind != "artifact" || self.released {
            return;
        }
        let Err(err) = super::artifact::verify_at_gate(
            self.repo,
            event.evidence.as_deref(),
            event.evidence_digest.as_deref(),
            &spec.required_keys,
            self.defs.evidence_schema(spec),
        ) else {
            return;
        };
        let (class, message) = match err {
            ArtifactGateError::Stale(m) => (canon_gate::FailureClass::StaleEvidence, m),
            ArtifactGateError::Malformed(m) => (canon_gate::FailureClass::MalformedEvidence, m),
        };
        out.push(canon_gate::Violation::new(
            class,
            self.subject.clone(),
            format!(
                "{}workflow_event {}: {message}",
                self.prefix, event.event_id
            ),
        ));
    }
}
