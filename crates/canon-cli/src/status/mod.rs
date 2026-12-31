//! `canon status [--repo <dir>] [--json]`: where this repo stands and
//! what to do next.
//!
//! `canon context` answers what CAN be authored; this answers what HAS
//! been: the policy's level (0.16 D3, [`crate::policy_level`]), each
//! subject's scenario, evidence and review counts, its open
//! blockers and missing required cases, the scenarios no subject owns,
//! the audit obligations `audit-missing` sampled and every refuted
//! audit (0.15 D3), and a short `next:` list of concrete commands.
//!
//! # One set of joins
//! Every count is read through the joins the gate itself uses, over a
//! [`GateContext`] loaded exactly as `canon gate check` loads it:
//! [`subject_scenarios`] for ownership, [`latest_verdicts`] for evidence
//! (the `verifying → shipped` gate's verdict fold), [`case_gaps`] for
//! required cases, [`review_gap`] for review (the `review-missing` rule)
//! and [`open_blockers`] for findings. `lint.exclude_lanes`
//! removes scenarios from the counts as it does from the gate. Nothing is
//! re-derived here, so status and the gate cannot disagree about a gap.
//!
//! # A read
//! Status always exits `0` and writes nothing. A problem reading the
//! repo is reported as a warning with the command that fixes it.
//!
//! # `next:`
//! Deterministic rules over the counts, at most [`NEXT_LIMIT`] entries
//! (the rest are counted, never listed). Subjects are visited closest to
//! done first: verifying, building, specced, proposed, then shipped.
//!
//! # Roles and the write commands (0.21 D2, D3)
//! Every step carries the `role` that takes it (`null` for the `human`
//! step). With a declared role ([`crate::role::Role::current`]) `next`
//! keeps that role's steps (the orchestrator's also include the human
//! step) and `waitingOn` counts the rest per role, `human` included;
//! unset, nothing is filtered. A successful write command does not call
//! this module's renderer: [`crate::next`] reads [`StatusReport::all_next`]
//! (the steps before the limit and the role filter) and keeps the ones
//! about the subject it touched, so a write and `canon status` share one
//! set of rules.
//!
//! # The brief (0.16 D1, M7; 0.17 D3)
//! One human answer approves a subject's scope: its brief and the
//! policy. [`crate::brief::brief_of`] decides whether a subject's brief
//! is approved, and the `verifying → shipped` guard of `canon subjects
//! move` and `canon evidence add` refuse on the same call, so status
//! and the guards cannot disagree. A subject whose newest change has a
//! brief to answer (its `.canon/changes/<change>/brief.md`)
//! and no `Approved:` line in the canon `brief.md` (the brief is
//! enforced) gets the one `human` step status ever emits once `canon briefs
//! check` has no blocker left for it (0.22 D4); while it has some, the
//! subject's step is the planner's `canon briefs check <slug>`,
//! `N blocker(s): write the brief`. With no blocker but advisories left
//! (0.26 D4), a planner step to polish the brief
//! (`canon skills get brief-polish`) and re-run `canon briefs check` comes
//! first, naming the count and the top rule ids; the human step stays after
//! it (advisories never refuse an approval). Those steps are the
//! subject's only ones, whatever its status: the agent stops and reports
//! the brief, and nothing is built or attested for the subject (no
//! `features create`, `scenarios create`, `evidence add`, review or status
//! advance) before the human answers. The step names the canon file to
//! write, with its `Source:` pointer for an external plan. With no brief
//! to answer, the `brief:` line still says not approved, as an advisory,
//! and nothing is withheld. A `proposed` subject shows its brief once its
//! newest change has one. Evidence attested under a brief
//! override is listed as a warning ([`crate::brief::override_lines`]).
//! Every other step is the agent's.
//!
//! # The move to shipped is named only when it would be made (0.68)
//! A `verifying` subject no gap rule has a step for is asked what `canon
//! subjects move <id> --to shipped` would refuse it on
//! ([`crate::subject::ship_refusals`], the move's own checks): the first
//! reason and its command are the step, the rest a count. A subject with
//! another step pays for none of it.
//!
//! # A shipped subject whose gate went red (0.18 D3)
//! Evidence, specs and reviews keep moving after a subject ships. A
//! `shipped` subject that the `verifying → shipped` guard would now
//! refuse ([`crate::subject::shipped_gate_gaps`], the guard's own checks:
//! ownership, verdicts, required cases, audits, and the review guard,
//! open blockers only under `open-blocker`, where its scope
//! covers `shipped`) is flagged red ([`SubjectSummary::red`]), and its
//! only step is the reopen, `canon subjects move <id> --to verifying
//! --reason …`: the follow-up goes into its approved change as tasks,
//! then scenario, evidence and review, and it ships again through every
//! guard. A subject's changes are joined from both sides
//! ([`subject_change_ids`]), so a change shared by two subjects counts
//! its blockers against both.
//!
//! # No bookkeeping steps (0.16 M6)
//! A stale scenario index is read as a refresh would leave it, in memory
//! ([`crate::inventory::overlay_stale_index`]; `status` is a read command and
//! writes nothing), so no step says "then `canon inventory sync`": the sync
//! step appears only when the refresh would be refused (a format violation or a duplicate id), and
//! `canon inventory sync` names why (see Failing closed). The evidence step names
//! `canon gate promote` only when `canon.yaml` keeps writes staged
//! (`write.promote: manual`, the default without a `write:` key).
//!
//! # Failing closed
//! Status never suggests progress the gate would refuse. A spec root
//! whose changed `.feature` files the index refresh could not take
//! ([`crate::inventory::unrefreshable_roots`], the decision `canon gate
//! check` and the ship guard also fail on) makes `canon inventory sync`
//! the only step, since every count would describe the old specs. A corpus kind
//! routed away from the rung status reads (`scenario`, `subject`,
//! `review`, `finding`) would read as empty, so status then lists only
//! the routing repair, like the ship gate and the gate's corpus checks refuse
//! rather than judge an empty corpus. A wrong `lint` section, or a key it
//! replaced, is a blocking gap: the policy repair comes first and no
//! subject is suggested to move on until `canon gate check` can run.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::lint::LintProblem;
use canon_gate::{PolicyDiagnostic, PolicyResolution};
use canon_model::SubjectStatus;

use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use crate::json_out::Warning;
use crate::role::Role;

#[cfg(doc)]
use canon_gate::{
    GateContext, latest_verdicts,
    review_gate::{open_blockers, review_gap},
    spec_coverage::{case_gaps, subject_change_ids, subject_scenarios},
};

mod assemble;
mod render;
mod report;
mod resolve;
mod steps;
mod subjects;
mod totals;

pub use render::render;
pub use report::{
    ApprovalRelayStatus, AuditEntry, AuditSummary, EvidenceTotals, FlowScenarioState, FlowStep,
    MissingCase, NextStep, PolicyStatus, ReplacedChange, SetAsideChange, SetAsideScenario,
    StatusInputs, StatusReport, StatusStorage, StepActor, SubjectApproval, SubjectSummary,
};
pub(crate) use resolve::resolve_for_status;
pub use resolve::{resolve, resolve_for_next};
pub(crate) use steps::reopen_command;

/// `canon status --json`'s shape version. Bumped when a field changes
/// meaning or is removed; an added field does not bump it. `2` (0.16):
/// a `next` entry's `command` is a canon command line only when its
/// `actor` is `agent`. `3` (0.17): `brief.proposal` is removed; the canon
/// `brief.md` is `brief.brief`, with `briefExists` and `source`. `4` (0.31):
/// a subject's `brief` is replaced by `briefs`, one entry per change the
/// subject answers for (tagged, approved or chore), each with its `status`
/// and `reason`; `pendingDrafts` holds only drafts, and `flow` the steps of
/// every tagged change. `5` (0.58a): subjects gain `validated` (verification +
/// faithful validation with no divergent validation), and `divergent`/`accepted`
/// follow the 0.58a F3 verification+validation decision table. `6` (0.73): `policy.lint` takes the place of the coverage
/// section in `policy`.
const STATUS_VERSION: u32 = 6;

/// The most `next:` entries status prints.
pub const NEXT_LIMIT: usize = 5;

/// Lifecycle order: how subjects are grouped in the report.
const DISPLAY_ORDER: [SubjectStatus; 8] = [
    SubjectStatus::Proposed,
    SubjectStatus::Specced,
    SubjectStatus::Building,
    SubjectStatus::Verifying,
    SubjectStatus::Shipped,
    SubjectStatus::Adopted,
    SubjectStatus::Hotfixed,
    SubjectStatus::Retired,
];

/// Closest to done first: the order the `next:` rules visit subjects.
const NEXT_ORDER: [SubjectStatus; 7] = [
    SubjectStatus::Verifying,
    SubjectStatus::Building,
    SubjectStatus::Specced,
    SubjectStatus::Proposed,
    SubjectStatus::Shipped,
    SubjectStatus::Hotfixed,
    SubjectStatus::Adopted,
];

/// The policy warning `canon status` and `canon context`'s header print:
/// `Some` when no `lint` section is in force — the policy file
/// is absent or unreadable or has none (the gate requires
/// nothing), or its rules cannot be told (the gate refuses) — saying which.
/// `None` when a well-formed section is in force.
pub fn policy_warning(policy: &PolicyResolution) -> Option<String> {
    policy_diagnosis(policy).map(|warning| warning.message)
}

/// [`policy_warning`] with the code of the situation it names.
fn policy_diagnosis(policy: &PolicyResolution) -> Option<Warning> {
    const NOTHING: &str = "`canon gate check` requires no evidence, failure cases or review here";
    for diagnostic in &policy.diagnostics {
        match diagnostic {
            PolicyDiagnostic::Missing { .. } => {
                return Some(Warning::new(
                    "POLICY_MISSING",
                    format!(
                        "no policy: {} not found, so {NOTHING}",
                        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                    ),
                ));
            }
            PolicyDiagnostic::Malformed { detail, .. } => {
                return Some(Warning::new(
                    "POLICY_UNREADABLE",
                    format!(
                        "policy unreadable: {} ({detail}) falls back to defaults, so {NOTHING}",
                        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
                    ),
                ));
            }
            _ => {}
        }
    }
    let lint = &policy.lint;
    if !lint.problems().is_empty() {
        let detail = crate::policy_approval::problems_text(lint.problems());
        return Some(Warning::new(
            "POLICY_SPEC_COVERAGE_INVALID",
            format!(
                "what the policy asks of the lint rules cannot be told ({detail}); `canon gate check` refuses until it can"
            ),
        ));
    }
    // A `lint` section says what the gate asks, whether or not it asks about scenarios.
    (!lint.is_section()).then(|| {
        Warning::new(
            "POLICY_SPEC_COVERAGE_ABSENT",
            format!("policy has no `lint` section, so {NOTHING}"),
        )
    })
}

/// The step that repairs a policy whose lint rules cannot be told.
fn policy_step(policy: &PolicyResolution) -> NextStep {
    let problems = policy.lint.problems();
    let detail = crate::policy_approval::problems_text(problems);
    if problems.iter().any(LintProblem::is_old_key) {
        // The move is approved by a person wherever it runs; on a server whoever runs it commits their answer.
        let command = crate::served::or(
            "canon migrate",
            "canon-server migrate --repository <owner/name> --approver <their name> --note \"<their own words>\" --relayed-via <the question tool> --relay-ref <source>",
        );
        return NextStep {
            actor: StepActor::Human,
            role: None,
            command: command.into(),
            why: format!(
                "{detail}; until then the gate refuses, so no subject is suggested to move on"
            ),
        };
    }
    NextStep {
        actor: StepActor::Agent,
        role: Some(Role::Orchestrator),
        command: "canon gate check".into(),
        why: format!(
            "fix `lint` in {} ({detail}); the gate refuses until it reads, so no subject is suggested to move on",
            crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
        ),
    }
}

/// `canon status`: resolve, report, exit `0`.
pub fn run(repo: &Path, json: bool, fields: Option<&str>) -> u8 {
    if let Err(e) = crate::fields::select("status", fields, None) {
        return e.emit("canon status", json);
    }
    let repo = resolve_repo_root(repo);
    crate::legacy::announce(&repo);
    // Only a `canon.yaml` key the store refuses stops the report; a file that does not parse is reported as unverifiable below.
    if let Err(error @ crate::stores::StoreCliError::Storage { .. }) =
        crate::stores::read_storage(&repo.join("canon.yaml"))
        && matches!(&error, crate::stores::StoreCliError::Storage { source, .. } if source.field().is_some())
    {
        return crate::read_cause::store_cli_error(&error).emit("canon status", json);
    }
    canon_store::eio::tap::start();
    let mut report = resolve_for_status(&repo);
    report.inputs = Some(StatusInputs::of(&repo, canon_store::eio::tap::finish()));
    report.storage = StatusStorage::of(&repo);
    report.records_missing = crate::missing::told(&repo);
    report.apply_role(Role::current(None));
    // A ledger that could not be read gave the report nothing to count (D3): `unverifiable`, never a silent pass.
    let coverage = status_coverage(&repo, &report);
    let unverifiable = coverage.examined_nothing();
    let error = unverifiable.then(|| {
        crate::coverage::unverifiable_error(
            "canon status",
            "nothing: canon.yaml or the ledger could not be read",
            format!(
                "fix what `warnings` names{}, then run `canon status` again",
                if crate::served::served() {
                    crate::served::within("canon.yaml")
                } else {
                    " (`canon init-check` reports what is wrong in canon.yaml)".into()
                }
            ),
        )
    });
    if json {
        let after = crate::next::After::of_status(&report);
        let mut meta = crate::json_out::warnings_meta(&report.coded_warnings);
        if !meta.is_object() {
            meta = serde_json::json!({});
        }
        meta["coverage"] = coverage.meta()["coverage"].clone();
        match &error {
            Some(error) => {
                return error.emit_with_data_and_meta("canon status", true, &report, meta);
            }
            None => crate::json_out::data_with_next_and_meta("status", &report, &after, meta),
        }
    } else {
        print!("{}", render(&report));
        if let Some(error) = &error {
            eprintln!("{}", error.human_text());
        }
    }
    if let Some(error) = error {
        return error.exit();
    }
    0
}

/// What the report counted: the subjects and scenarios it joined, under the
/// spec roots `canon.yaml` configures.
pub fn status_coverage(repo: &Path, report: &StatusReport) -> crate::coverage::Coverage {
    let mut coverage = crate::coverage::Coverage::new();
    let mut readable = true;
    match crate::inventory::load_spec_roots(&repo.join("canon.yaml")) {
        Ok(roots) => {
            for root in roots {
                coverage.root(
                    root.id.as_str(),
                    root.root
                        .strip_prefix(repo)
                        .unwrap_or(&root.root)
                        .display()
                        .to_string(),
                    0,
                );
            }
        }
        Err(err) => {
            readable = false;
            coverage.skip("specs.roots", err.to_string());
        }
    }
    coverage.count("subjects", report.subjects.len()).count(
        "scenarios",
        report.scenario_owner.len() + report.unowned.len(),
    );
    // A canon.yaml that does not parse leaves nothing the report can call examined: unverifiable, never a silent pass.
    coverage.count("ledgers", usize::from(report.examined && readable));
    if !report.examined || !readable {
        coverage.skip("ledger", "canon.yaml or the ledger could not be read");
    }
    coverage
}

impl StatusReport {
    /// With a declared role, `next` keeps that role's steps and
    /// `waiting_on` counts the rest per owner (0.21 D3). No role: nothing
    /// changes.
    pub fn apply_role(&mut self, role: Option<Role>) {
        let Some(role) = role else { return };
        let (mine, waiting) = split_by_role(self.all_next.clone(), role);
        self.next_omitted = mine.len().saturating_sub(NEXT_LIMIT);
        self.next = mine.into_iter().take(NEXT_LIMIT).collect();
        self.waiting_on = Some(waiting);
    }
}

/// Whether `role` carries out `step`: its own steps, and the human steps
/// (role-less) for the orchestrator, who reports them to the human.
fn owned_by(step: &NextStep, role: Role) -> bool {
    step.role
        .map_or(role == Role::Orchestrator, |owner| owner == role)
}

/// `steps` split into `role`'s steps (order kept) and a count per other
/// owner (`human` for a step only the human takes).
pub fn split_by_role(steps: Vec<NextStep>, role: Role) -> (Vec<NextStep>, BTreeMap<String, usize>) {
    let mut waiting = BTreeMap::new();
    let mut mine = Vec::new();
    for step in steps {
        if owned_by(&step, role) {
            mine.push(step);
        } else {
            *waiting
                .entry(step.role.map_or("human", Role::as_str).to_string())
                .or_insert(0) += 1;
        }
    }
    (mine, waiting)
}
