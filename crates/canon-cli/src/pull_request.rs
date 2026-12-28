//! What `canon gate check --pull-request <N>` judges (0.63): the changes linked to a pull request (`canon changes link`)
//! and the rules of the repository, and nothing else, so an unfinished change elsewhere cannot turn it red.
//!
//! Every check runs as it does for the whole repository; [`Scope::judges`] then keeps the violations that belong here:
//!
//! - of a linked change: its workflow steps, its findings and review rounds, its tasks, the chore approvals it holds, and
//!   the subjects it belongs to;
//! - of a scenario a `@flow:` tag gives to a linked change, or that no tag gives to any change and whose subject a linked
//!   change belongs to;
//! - of the policy, the settings and the workflow definitions, whoever wrote them;
//! - of a record that does not read, unless its file name says it belongs to another change. Whether such a record is one
//!   of a linked change is not known, so the check is unverifiable then ([`is_unread`]).
//!
//! A pull request without a linked change has nothing of these. The range of `--diff` still asks it for the workflows its
//! files trigger, one violation a trigger: else leaving the link out would go around them.
//!
//! What names none of these is kept: a new kind of violation blocks until someone says whose it is.

use std::collections::BTreeSet;
use std::path::Path;

use canon_gate::{GateContext, Violation};
use canon_model::layout::shown_parts;
use canon_model::{ChangeId, EvidenceRecord, ScenarioId};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief_check::FlowChangesIndex;
use crate::cli_error::CliError;
use crate::links::{NotCounted, PullRequestRef};
use crate::record_scope::Elsewhere;
use crate::write_log::{Kind, Write};

/// What the check of a pull request or of a named commit came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    /// The commit and the records could be read, and nothing is held against them.
    Pass,
    /// They could be read, and something is.
    Fail,
    /// They could not be read, so nothing is said of them; the check fails.
    Unverifiable,
    /// No change is linked to the pull request, and no workflow trigger is known to be raised: nothing was judged, and
    /// nothing is blocked.
    None,
}

impl Verdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Unverifiable => "unverifiable",
            Self::None => "none",
        }
    }
}

/// A setting, a text or a link that was written after the approval of a change of the pull request.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    /// The change whose approval it is later than.
    pub approval_of: String,
    pub write: Write,
}

impl Moved {
    fn line(&self) -> String {
        let what = match self.write.kind {
            Kind::Settings => "settings",
            Kind::Text => "text",
            Kind::Link => "linked",
            Kind::Unlink => "unlinked",
        };
        format!(
            "{}: {what} {} by {} at {}",
            self.approval_of,
            self.write.target,
            self.write.actor,
            self.write
                .at
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        )
    }
}

/// A pull request as the links of the changes know it.
#[derive(Debug)]
pub struct PullRequest {
    pub asked: PullRequestRef,
    /// The changes linked to it now.
    pub changes: Vec<ChangeId>,
    /// The changes that were linked to it once.
    pub unlinked: Vec<ChangeId>,
    /// The links with its number in another repository, which are not judged: a repository that was renamed or moved keeps
    /// its old URLs, so the answer names them.
    pub not_counted: Vec<NotCounted>,
    pub moved: Vec<Moved>,
    /// Whether every change linked to it was dropped or deferred: none is then held to a workflow.
    pub all_closed: bool,
}

impl PullRequest {
    /// # Errors
    /// `INPUT_INVALID` when `asked` is a bare number that links of several repositories carry; else what the links or the
    /// log of writes refuse with when one is there and cannot be read.
    pub(crate) fn read(
        repo: &Path,
        asked: &PullRequestRef,
        missing: &[crate::missing::MissingLink],
    ) -> Result<Self, CliError> {
        let crate::links::Linked {
            changes,
            not_counted,
        } = crate::links::for_pull_request(repo, asked, missing)?;
        let unlinked = crate::links::unlinked_from(repo, asked, missing)?;
        let judged: Vec<&str> = changes
            .iter()
            .chain(&unlinked)
            .map(ChangeId::as_str)
            .collect();
        let states = crate::change_state::states_of(repo, &judged);
        let set_aside = canon_gate::set_aside::SetAside::from_states(&states);
        let mut moved = Vec::new();
        for (change, linked) in changes
            .iter()
            .map(|change| (change, true))
            .chain(unlinked.iter().map(|change| (change, false)))
        {
            moved.extend(
                crate::write_log::since_approval(repo, change, &states)?
                    .into_iter()
                    // Of a change that is not judged here only its leaving matters.
                    .filter(|write| linked || write.kind == Kind::Unlink)
                    .map(|write| Moved {
                        approval_of: change.as_str().to_string(),
                        write,
                    }),
            );
        }
        Ok(Self {
            asked: asked.clone(),
            all_closed: changes.iter().all(|change| set_aside.is_closed(change)),
            changes,
            unlinked,
            not_counted,
            moved,
        })
    }

    /// The pull request when its links cannot be read.
    pub fn unread(asked: &PullRequestRef) -> Self {
        Self {
            asked: asked.clone(),
            changes: Vec::new(),
            unlinked: Vec::new(),
            not_counted: Vec::new(),
            moved: Vec::new(),
            all_closed: false,
        }
    }

    /// The parts of the linked changes that are there and cannot be read, one line each, asked of the caller's one load.
    pub fn unreadable(&self, repo: &Path, ledger: Result<&GateContext, &CliError>) -> Vec<String> {
        crate::change_read::unreadable(repo, &self.changes, ledger)
    }

    /// What the text answer says before the verdict: the changes judged, the ones that were taken off, and what moved
    /// since the approvals. `raised` is how many workflow triggers a pull request without a linked change raises.
    pub fn text(&self, raised: usize) -> String {
        let mut out = format!("pull request {}: ", self.asked);
        if self.changes.is_empty() && raised > 0 {
            out.push_str(&format!(
                "no change is linked to it, and its files raise {raised} workflow trigger(s)\n"
            ));
        } else if self.changes.is_empty() {
            out.push_str("no change is linked to it, so nothing was judged\n");
        } else {
            out.push_str(&format!(
                "judging {} linked change(s): {}\n",
                self.changes.len(),
                named(&self.changes)
            ));
        }
        if !self.unlinked.is_empty() {
            out.push_str(&format!(
                "  linked before and not any more: {}\n",
                named(&self.unlinked)
            ));
        }
        for link in &self.not_counted {
            out.push_str(&format!(
                "  not counted, of another repository: `{}` links {}\n",
                link.change, link.url
            ));
        }
        if !self.moved.is_empty() {
            out.push_str("  changed since the approval:\n");
            for moved in &self.moved {
                out.push_str(&format!("    {}\n", moved.line()));
            }
        }
        out
    }
}

fn named(changes: &[ChangeId]) -> String {
    changes
        .iter()
        .map(|change| format!("`{}`", change.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Which violations belong to a set of changes (module doc).
#[derive(Debug)]
pub struct Scope {
    changes: BTreeSet<ChangeId>,
    /// The subjects the changes belong to, closed ones among the changes included.
    subjects: BTreeSet<String>,
    scenarios: BTreeSet<String>,
    /// The `<area>.<surface>` of each of those scenarios.
    surfaces: BTreeSet<String>,
    /// Everything of the kind the repository knows: what is known and not above belongs to someone else.
    known_changes: BTreeSet<String>,
    known_subjects: BTreeSet<String>,
    /// The archive's files the judged range changed, by their path below it: one of them that does not read is told to the pull
    /// request that brings it in, whoever's it is.
    brought: BTreeSet<String>,
    /// The changes of the judged range its triggers are asked of, every linked change being closed: their workflows are
    /// judged, and nothing else of them.
    ranged: Vec<ChangeId>,
}

impl Scope {
    /// The scope of `changes`. `ctx` holds every record, or those the changes turn on with `elsewhere`, what the others say.
    pub(crate) fn of(
        repo: &Path,
        ctx: &GateContext,
        changes: &[ChangeId],
        elsewhere: Option<&Elsewhere>,
        brought: BTreeSet<String>,
        ranged: Vec<ChangeId>,
    ) -> Self {
        let changes: BTreeSet<ChangeId> = changes.iter().cloned().collect();
        let latest = canon_gate::spec_coverage::latest_subjects(ctx);
        let subjects: BTreeSet<String> = latest
            .iter()
            .filter(|subject| {
                canon_gate::spec_coverage::adopted_change_ids(ctx, subject)
                    .iter()
                    .any(|change| changes.contains(change))
            })
            .map(|subject| subject.subject_id.as_str().to_string())
            .collect();
        let flows = FlowChangesIndex::lazy();
        let mut scenarios = BTreeSet::new();
        let mut surfaces = BTreeSet::new();
        for scenario in canon_gate::spec_coverage::latest_scenarios(ctx) {
            let id = &scenario.scenario_id;
            let made_by = flows.changes_of(repo, &scenario.project_id, id);
            let ours = if made_by.is_empty() {
                scenario
                    .subject_id
                    .as_ref()
                    .is_some_and(|subject| subjects.contains(subject.as_str()))
            } else {
                made_by.iter().any(|change| changes.contains(change))
            };
            if ours {
                scenarios.insert(id.as_str().to_string());
                surfaces.insert(format!("{}.{}", id.area(), id.surface()));
            }
        }
        let known_changes = ctx
            .changes
            .iter()
            .map(|change| change.change_id.as_str().to_string())
            .chain(brief_slugs(repo))
            .chain(
                elsewhere
                    .into_iter()
                    .flat_map(|of| of.changes.iter().cloned()),
            )
            .collect();
        Self {
            changes,
            subjects,
            scenarios,
            surfaces,
            known_changes,
            known_subjects: latest
                .iter()
                .map(|subject| subject.subject_id.as_str().to_string())
                .chain(
                    elsewhere
                        .into_iter()
                        .flat_map(|of| of.subjects.iter().cloned()),
                )
                .collect(),
            brought,
            ranged,
        }
    }

    /// Whether `violation` is one of the changes judged here or of the rules every change is judged by. A review or finding
    /// file not named as its content computes says nothing of its change by its name, so every pull request judges it.
    pub fn judges(&self, violation: &Violation) -> bool {
        let misnamed = violation.detail.contains("layout: ")
            && shown_parts(&violation.subject)
                .any(|part| ["kind=review", "kind=finding"].contains(&part));
        misnamed
            || self.brings(&violation.subject)
            || self.asks(&violation.subject)
            || self.holds(&violation.subject)
    }

    /// Whether `subject` is a workflow, `workflow <change>:…`, of a change the range is asked of.
    fn asks(&self, subject: &str) -> bool {
        subject
            .strip_prefix("workflow ")
            .and_then(|named| named.split_once(':'))
            .is_some_and(|(head, _)| self.ranged.iter().any(|change| change.as_str() == head))
    }

    /// Whether `subject` is a file of the archive the judged range changed.
    fn brings(&self, subject: &str) -> bool {
        if self.brought.is_empty() || !is_record(subject) {
            return false;
        }
        let parts: Vec<&str> = shown_parts(subject).collect();
        let below = parts
            .iter()
            .position(|part| part.starts_with("kind="))
            .unwrap_or_default();
        self.brought.contains(&parts[below..].join("/"))
    }

    pub fn holds_change(&self, change: &ChangeId) -> bool {
        self.changes.contains(change)
    }

    /// Whether `record` attests a scenario judged here or a task of one of the changes.
    pub fn holds_evidence(&self, record: &EvidenceRecord) -> bool {
        let scenario = record.scenario_id.as_ref();
        let task = record.task_id.as_ref();
        scenario.is_some_and(|id| self.scenarios.contains(id.as_str()))
            || task.is_some_and(|id| self.holds_change(&id.change_id()))
    }

    /// Whether what a violation or an advisory names as its subject belongs here.
    pub fn holds(&self, subject: &str) -> bool {
        // `workflow <change>:…` and `workflow_event <change>#<seq>`; `workflow <name>@<version>` and `workflow <file>`
        // are definitions, which are rules.
        let of_workflow = ["workflow ", "workflow_event "]
            .iter()
            .find_map(|prefix| subject.strip_prefix(prefix));
        if let Some(named) = of_workflow {
            let head = named.split([':', '#']).next().unwrap_or(named);
            return !self.of_another_change(head);
        }
        if is_record(subject) {
            return !self.record_of_another(subject);
        }
        // `<change>#<round>.<seq>`, `<change>#<stage>.<round>` and the task `<change>#<n>`.
        if let Some((head, _)) = subject.split_once('#') {
            return ChangeId::parse(head).map_or(true, |change| self.changes.contains(&change));
        }
        if ScenarioId::parse(subject).is_ok() {
            return self.scenarios.contains(subject);
        }
        if self.known_subjects.contains(subject) {
            return self.subjects.contains(subject);
        }
        if self.of_another_change(subject) {
            return false;
        }
        // `<area>.<surface>`, unless it is a section of the policy (`experimental.evidence_binding`).
        match subject.split_once('.') {
            Some((area, _)) if area != "experimental" => self.surfaces.contains(subject),
            _ => true,
        }
    }

    fn of_another_change(&self, name: &str) -> bool {
        self.known_changes.contains(name)
            && !self.changes.iter().any(|change| change.as_str() == name)
    }

    fn record_of_another(&self, path: &str) -> bool {
        let ours = |part: &str| {
            self.changes.iter().any(|change| change.as_str() == part)
                || self.scenarios.contains(part)
                || self.subjects.contains(part)
        };
        let known =
            |part: &str| self.known_changes.contains(part) || self.known_subjects.contains(part);
        names_another(path, &ours, &known)
    }
}

/// Whether the name of a record's file says it is of another change, subject or scenario than `ours`, `known` being the changes
/// and subjects there are: `kind=<kind>/<key>_<digest>.json`, the parts of the key joined by `_`.
pub(crate) fn names_another(
    path: &str,
    ours: &dyn Fn(&str) -> bool,
    known: &dyn Fn(&str) -> bool,
) -> bool {
    let name = shown_parts(path).next_back().unwrap_or(path);
    let stem = name.strip_suffix(".json").unwrap_or(name);
    let mut foreign = false;
    for part in stem.split('_') {
        if ours(part) {
            return false;
        }
        foreign |= known(part) || ScenarioId::parse(part).is_ok();
    }
    foreign
}

/// The archive's files among `paths` of the repository, by their path below the archive.
pub(crate) fn brought_in(paths: &[String]) -> BTreeSet<String> {
    let ledger = Path::new(canon_model::paths::LEDGER_DIR);
    let Some(archive) = canon_store::archive::archive_root_of(ledger) else {
        return BTreeSet::new();
    };
    paths
        .iter()
        .filter_map(|path| Path::new(path).strip_prefix(&archive).ok()?.to_str())
        .map(str::to_string)
        .collect()
}

/// The names of the change directories, live and archived.
pub(crate) fn brief_slugs(repo: &Path) -> impl Iterator<Item = String> {
    let live = repo.join(canon_model::paths::CHANGES_DIR);
    let archived = live.join("archive");
    [live, archived]
        .into_iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != "archive")
}

/// Whether a violation's subject is the file of a record.
fn is_record(subject: &str) -> bool {
    subject.contains("kind=") || subject.ends_with(".json")
}

/// Whether `violation` says that something could not be read, so that the check can say neither pass nor fail: a record
/// that does not read, or a commit git gave no answer about ([`canon_gate::staleness::is_unanswered`]).
pub fn is_unread(violation: &Violation) -> bool {
    is_record(&violation.subject) || canon_gate::staleness::is_unanswered(violation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        let set = |names: &[&str]| names.iter().map(ToString::to_string).collect();
        Scope {
            changes: BTreeSet::from([ChangeId::parse("ours").unwrap()]),
            subjects: set(&["shared"]),
            scenarios: set(&["cart.add.01"]),
            surfaces: set(&["cart.add"]),
            known_changes: set(&["ours", "theirs"]),
            known_subjects: set(&["shared", "elsewhere"]),
            brought: set(&["kind=finding/theirs_2_1_0a1b2c3d.json"]),
            ranged: Vec::new(),
        }
    }

    #[test]
    fn what_a_linked_change_holds_and_the_rules_are_judged() {
        for subject in [
            "cart.add.01",
            "cart.add",
            "ours#1.2",
            "ours#code.4",
            "workflow ours:build:test",
            "workflow_event ours#3",
            "shared",
            "policy",
            "staleness",
            "experimental.evidence_binding",
            "workflow release@1.2.0",
            "workflow .canon/workflows/release.yaml",
            "workflows",
            "something new",
            "kind=evidence/cart.add.01_0a1b2c3d.json",
            "kind=review/unknown-key_0a1b2c3d.json",
            r"kind=evidence\month=2026-12\20261224t000000000z_0a1b2c3d.jsonl:3",
            r"kind=review\area=cart\cart.add.01_0a1b2c3d.json",
        ] {
            assert!(scope().holds(subject), "{subject}");
        }
    }

    #[test]
    fn what_another_change_holds_is_not_judged() {
        for subject in [
            "cart.remove.01",
            "cart.remove",
            "theirs#1.2",
            "unheard-of#1.2",
            "workflow theirs:build:test",
            "workflow_event theirs#3",
            "theirs",
            "elsewhere",
            "kind=evidence/cart.remove.01_0a1b2c3d.json",
            "kind=review/canon_change_theirs_0a1b2c3d.json",
            r"kind=finding\change=theirs\theirs_1_1_0a1b2c3d.json",
        ] {
            assert!(!scope().holds(subject), "{subject}");
        }
    }

    #[test]
    fn a_record_of_both_a_linked_and_another_change_is_judged() {
        assert!(scope().holds("kind=finding/theirs_ours_0a1b2c3d.json"));
    }

    #[test]
    fn a_review_or_finding_not_named_as_its_content_computes_is_judged() {
        let violation = |subject: &str, detail: &str| {
            Violation::new(canon_gate::FailureClass::MalformedEvidence, subject, detail)
        };
        for subject in [
            "kind=finding/theirs_1_1_0a1b2c3d.json",
            ".canon/archive/kind=review/canon_change_theirs_0a1b2c3d.json",
            r".canon\archive\kind=review\area=-\canon_change_theirs_0a1b2c3d.json",
        ] {
            assert!(
                scope().judges(&violation(subject, "layout: not where its content puts it")),
                "{subject}"
            );
            assert!(
                !scope().judges(&violation(subject, "expected value")),
                "{subject}"
            );
        }
    }
}
