//! Which adopted changes a subject answers for, and which of them each scenario's evidence answers to.

use std::cell::OnceCell;
use std::path::Path;

use canon_gate::GateContext;
use canon_gate::spec_coverage::{latest_scenario, latest_subjects, subject_change_ids};
use canon_model::{ChangeId, ProjectId, ScenarioId, Subject, TaskId};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief::{BriefStatus, brief_of, canon_brief};

/// Why a subject answers for an adopted change ([`governing`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// A scenario the subject owns is tagged `@flow:<change>.*`.
    Tagged,
    /// The change's brief carries an `Approved:` line (edited since or not),
    /// whatever tags say.
    Approved,
    /// The change is a chore: it has no scenario to tag, so it governs from
    /// the moment it is adopted.
    Chore,
    /// The change is a fix: it has no feature flow to tag, so it governs from
    /// the moment it is adopted.
    Fix,
}

/// A subject's adopted changes sorted by how the subject-level brief rules
/// read them (0.31).
#[derive(Debug, Clone, Default)]
pub struct Governing {
    /// The changes the subject answers for, in adoption order: reopen, ship
    /// and status judge each one's brief.
    pub governed: Vec<(ChangeId, Reason)>,
    /// The adopted changes no rule reads: never approved, not a chore, no
    /// scenario tagged for them. They block nothing.
    pub drafts: Vec<ChangeId>,
    /// With no governing change, the newest adopted change, whose first
    /// approval the subject waits for (the pre-0.31 rule, kept for a subject
    /// that has no approved scope yet).
    pub awaiting: Option<ChangeId>,
}

impl Governing {
    /// The changes whose brief reopen, ship and the structure check read, in
    /// adoption order.
    pub fn judged(&self) -> Vec<ChangeId> {
        self.governed
            .iter()
            .map(|(change, _)| change.clone())
            .chain(self.awaiting.clone())
            .collect()
    }

    /// The last judged change: where a reopen keeps its follow-up.
    pub fn last(&self) -> Option<ChangeId> {
        self.judged().pop()
    }

    /// The reason `change` governs, when it does.
    pub fn reason_of(&self, change: &ChangeId) -> Option<Reason> {
        self.governed
            .iter()
            .find(|(c, _)| c == change)
            .map(|(_, reason)| *reason)
    }
}

/// Sorts the subject's adopted `changes` (module doc, 0.31): a change
/// governs when a scenario the subject owns is tagged `@flow:<change>.*`
/// ([`Reason::Tagged`]), when its brief has an `Approved:` line
/// ([`Reason::Approved`]) or when it is a chore ([`Reason::Chore`]); the
/// rest are pending drafts. Independent of adoption order and approval order.
pub fn governing(
    repo: &Path,
    ctx: &GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    subject: &Subject,
    changes: &[ChangeId],
) -> Governing {
    crate::work_count::add(|work| work.governed += 1);
    let tagged: Vec<ChangeId> =
        canon_gate::spec_coverage::subject_scenarios(ctx, &subject.subject_id)
            .into_iter()
            .flat_map(|s| {
                flow_changes
                    .changes_of(repo, &s.project_id, &s.scenario_id)
                    .iter()
                    .cloned()
            })
            .collect();
    let mut out = Governing::default();
    for change in changes {
        let brief_kind = || {
            canon_brief(repo, change)
                .and_then(|path| canon_store::eio::read_to_string(path).ok())
                .map(|text| canon_ingest::brief::parse(&text).kind)
        };
        let reason = if tagged.contains(change) {
            Some(Reason::Tagged)
        } else if crate::change_state::has_any_approved(&ctx.change_states, change) {
            Some(Reason::Approved)
        } else {
            match brief_kind() {
                Some(canon_model::files::brief::Kind::Chore) => Some(Reason::Chore),
                Some(canon_model::files::brief::Kind::Fix) => Some(Reason::Fix),
                _ => None,
            }
        };
        match reason {
            Some(reason) => out.governed.push((change.clone(), reason)),
            None => out.drafts.push(change.clone()),
        }
    }
    if out.governed.is_empty() {
        out.awaiting = changes.last().cloned();
        out.drafts
            .retain(|draft| Some(draft) != out.awaiting.as_ref());
    }
    out
}

/// When `subject` first adopted a change: the earliest of its own record
/// versions (ledger and archive) with a non-empty change list and of the
/// change versions (ledger and archive) naming it. `None` when the history
/// cannot tell.
fn first_adopted_at(ctx: &GateContext, subject: &Subject) -> Option<DateTime<Utc>> {
    use serde::Deserialize as _;
    // an outline says what the archived versions do, and none is then opened (#374)
    let adopted = ctx
        .records()
        .ledger_tier()
        .outline()
        .and_then(|outline| (*outline.adopted).as_ref());
    let archived = |kind| {
        let read = adopted
            .is_none()
            .then(|| ctx.records().archive(kind).ok().flatten())
            .flatten();
        read.into_iter().flat_map(|read| &read.records)
    };
    let subjects: Vec<Subject> = archived(canon_model::RecordKind::Subject)
        .filter_map(|raw| Subject::deserialize(&raw.0).ok())
        .collect();
    let changes: Vec<canon_model::Change> = archived(canon_model::RecordKind::Change)
        .filter_map(|raw| canon_model::Change::deserialize(&raw.0).ok())
        .collect();
    let by_subject = ctx
        .subjects
        .iter()
        .chain(&subjects)
        .filter(|s| s.subject_id == subject.subject_id && !s.change_ids.is_empty())
        .map(|s| s.envelope.at);
    let by_change = ctx
        .changes
        .iter()
        .chain(&changes)
        .filter(|c| c.subject_ids.contains(&subject.subject_id))
        .map(|c| c.envelope.at);
    let told = adopted.and_then(|adopted| adopted.get(subject.subject_id.as_str()));
    by_subject.chain(by_change).chain(told.copied()).min()
}

/// The briefs in the 0.30 format among every governing change of the subject the scenario (or task) belongs to, not
/// only the ones the evidence answers for: an old-format brief the subject is governed by makes `evidence add` refuse
/// (0.31 `brief-format`, [`crate::old_briefs`]).
pub fn old_format_governing(
    repo: &Path,
    ctx: &GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    task: Option<&TaskId>,
    scenario: Option<(&ProjectId, &ScenarioId)>,
) -> Vec<crate::old_briefs::OldBrief> {
    let owner = scenario.and_then(|(project, id)| {
        latest_scenario(ctx, project, id).and_then(|s| s.subject_id.as_ref())
    });
    let task_change = task.map(TaskId::change_id);
    let mut out: Vec<crate::old_briefs::OldBrief> = Vec::new();
    for subject in latest_subjects(ctx) {
        let changes = subject_change_ids(ctx, subject);
        let involved = owner == Some(&subject.subject_id)
            || task_change
                .as_ref()
                .is_some_and(|change| changes.contains(change));
        if !involved {
            continue;
        }
        let governed: Vec<ChangeId> = governing(repo, ctx, flow_changes, subject, &changes)
            .governed
            .into_iter()
            .map(|(change, _)| change)
            .collect();
        for old in crate::old_briefs::among(repo, &governed) {
            if !out.contains(&old) {
                out.push(old);
            }
        }
    }
    out
}

/// The changes the scenarios of one subject answer to. What is the same for every scenario of the subject is worked out
/// once, however many are asked about.
pub(crate) struct Answers<'a> {
    repo: &'a Path,
    ctx: &'a GateContext,
    flow_changes: &'a crate::brief_check::FlowChangesIndex,
    subject: &'a Subject,
    /// The subject's adopted changes ([`subject_change_ids`]).
    changes: Vec<ChangeId>,
    /// Those with an approved line, which every untagged scenario answers to.
    approved: OnceCell<Vec<ChangeId>>,
    /// The change the subject waits on for a first approval.
    waiting_on: OnceCell<Option<ChangeId>>,
    first_adopted: OnceCell<Option<DateTime<Utc>>>,
}

impl<'a> Answers<'a> {
    pub(crate) fn of(
        repo: &'a Path,
        ctx: &'a GateContext,
        flow_changes: &'a crate::brief_check::FlowChangesIndex,
        subject: &'a Subject,
    ) -> Self {
        Self {
            repo,
            ctx,
            flow_changes,
            subject,
            changes: subject_change_ids(ctx, subject),
            approved: OnceCell::new(),
            waiting_on: OnceCell::new(),
            first_adopted: OnceCell::new(),
        }
    }

    /// The changes a scenario of the subject answers to, each once: the ones its `@flow:<change>.<F-id>` tags name among
    /// those the subject adopted, else [`Self::untagged`].
    pub(crate) fn of_scenario(&self, project: &ProjectId, id: &ScenarioId) -> Vec<ChangeId> {
        let mut counted: Vec<ChangeId> = Vec::new();
        for change in self.flow_changes.changes_of(self.repo, project, id) {
            // A tag counts only for a change this subject adopted.
            if self.changes.contains(change) && !counted.contains(change) {
                counted.push(change.clone());
            }
        }
        if counted.is_empty() {
            self.untagged(project, id)
        } else {
            counted
        }
    }

    /// The changes whose briefs a scenario without a `@flow:` tag answers to
    /// (0.25 D1, 0.31), among the subject's adopted `changes`:
    /// 1. every one whose canon `brief.md` carries an `Approved:` line (approved
    ///    now, or edited since: [`BriefState::Changed`](crate::brief::BriefState::Changed) still refuses; a chore
    ///    with one included), so a change adopted later does not freeze
    ///    scenarios an approved scope already covers, and an unapproved chore
    ///    never blocks evidence;
    /// 2. otherwise, when the scenario already has an evidence record, recorded
    ///    before the subject first adopted a change and carrying no brief
    ///    override ([`Self::evidenced`]), none: it is existing
    ///    behavior, attested before any approved scope, so a subject built
    ///    before briefs existed keeps re-verifying (a waiver never becomes a
    ///    standing exemption);
    /// 3. otherwise the change the subject waits on for a first approval: its
    ///    newest tagged change, or, with no governing change at all, its newest
    ///    adopted change ([`Governing::awaiting`]). A chore or a pending draft
    ///    is never it, so neither blocks evidence.
    fn untagged(&self, project: &ProjectId, id: &ScenarioId) -> Vec<ChangeId> {
        let approved = self.approved.get_or_init(|| {
            let states = &self.ctx.change_states;
            let mut approved = self.changes.clone();
            approved.retain(|change| crate::change_state::has_any_approved(states, change));
            approved
        });
        if !approved.is_empty() {
            return approved.clone();
        }
        if self.evidenced(project, id) {
            return Vec::new();
        }
        self.waiting_on
            .get_or_init(|| {
                let governing = governing(
                    self.repo,
                    self.ctx,
                    self.flow_changes,
                    self.subject,
                    &self.changes,
                );
                governing
                    .governed
                    .into_iter()
                    .rev()
                    .find(|(_, reason)| *reason == Reason::Tagged)
                    .map(|(change, _)| change)
                    .or(governing.awaiting)
            })
            .iter()
            .cloned()
            .collect()
    }

    /// Whether the scenario was attested, with no brief override, before the subject first adopted a change.
    fn evidenced(&self, project: &ProjectId, id: &ScenarioId) -> bool {
        // The adoption first: a subject that never adopted a change has nothing a record could be older
        // than, and the archived evidence is not opened for it (#374).
        let first = self
            .first_adopted
            .get_or_init(|| first_adopted_at(self.ctx, self.subject));
        first.is_some_and(|first| {
            let attested_before = |r: &canon_model::EvidenceRecord| {
                r.brief_override.is_none()
                    && r.project_id.as_ref() == Some(project)
                    && r.scenario_id.as_ref() == Some(id)
                    && r.envelope.at < first
            };
            let told = || {
                let outline = self.ctx.records().ledger_tier().outline()?;
                outline.attested_before(project.as_str(), id.as_str(), first)
            };
            self.ctx
                .evidence
                .iter()
                .chain(&self.ctx.audits)
                .any(attested_before)
                || told().unwrap_or_else(|| {
                    canon_gate::history::archived_evidence_naming(self.ctx, id)
                        .iter()
                        .any(attested_before)
                })
        })
    }
}

/// Every subject an attestation for `task` and/or `scenario` builds
/// under, with the brief of the change it answers to (module doc, 0.16
/// M7; scoped by 0.25 D1), sorted by subject id:
///
/// - a scenario, through its `@subject` owner, answers to the change of
///   each `@flow:<change>.<F-id>` tag it carries; with no such tag, to the
///   owner's [`Answers::untagged`] (which may be none);
/// - a task answers to its own change only, under every subject that
///   adopted it (joined from both sides, [`subject_change_ids`]).
///
/// Read through the gate's own folds over `ctx`. A scenario the index does
/// not hold, or one with no `@subject` tag, names no subject; a change
/// with no brief to answer, or a subject that needs no brief yet, is left
/// out.
pub fn attested_briefs<'a>(
    repo: &Path,
    ctx: &'a GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    task: Option<&TaskId>,
    scenario: Option<(&ProjectId, &ScenarioId)>,
) -> Vec<(&'a Subject, BriefStatus)> {
    let owner = scenario.and_then(|(project, id)| {
        latest_scenario(ctx, project, id).and_then(|s| s.subject_id.as_ref())
    });
    let task_change = task.map(TaskId::change_id);
    let mut subjects = latest_subjects(ctx);
    subjects.sort_by(|a, b| a.subject_id.as_str().cmp(b.subject_id.as_str()));
    let mut out: Vec<(&Subject, BriefStatus)> = Vec::new();
    for subject in subjects {
        let scenario = scenario.filter(|_| owner == Some(&subject.subject_id));
        if scenario.is_none() && task_change.is_none() {
            continue;
        }
        let scope = Answers::of(repo, ctx, flow_changes, subject);
        let mut answers: Vec<ChangeId> =
            scenario.map_or_default(|(project, id)| scope.of_scenario(project, id));
        if let Some(change) = task_change
            .as_ref()
            .filter(|change| scope.changes.contains(change) && !answers.contains(change))
        {
            answers.push(change.clone());
        }
        for change in answers {
            if let Some(brief) = brief_of(
                repo,
                &ctx.change_states,
                subject,
                std::slice::from_ref(&change),
            ) {
                out.push((subject, brief));
            }
        }
    }
    out
}
