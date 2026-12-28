//! `canon gate` (S5 wave-2-part2): the trust-spine gate's CLI surface over
//! `canon-gate`'s library — `check` (the DISPATCHER, task 1.9, assembling
//! `canon_gate::check_set` over a repo's `GateContext`), `run_task`
//! (the evidence-gated checkbox flip behind `canon tasks done`),
//! `promote` (O13 staging→committed, task 2.2's `promote` wiring),
//! `install-hooks` (task 4.1's CLI wiring over `install_hooks` +
//! `PRE_COMMIT_SCRIPT`). Every subcommand that takes `--repo`
//! resolves it through [`crate::context::resolve_repo_root`] — the SAME
//! nearest-ancestor `canon.yaml` walk `canon context`/`canon format` use
//! (design D7) — so a gate subcommand run from a subdirectory reads the
//! repo ROOT's `<repo>/canon.yaml`/`<repo>/.canon/policy.yaml`, never a
//! subdirectory's absence of one; `canon_gate::GateCtx::from_repo`'s own
//! doc is explicit that it takes `repo` AS GIVEN, no walk — the walk
//! lives here, exactly once, mirroring `run_context`'s identical split.
//!
//! # `canon tasks done` is dialect-agnostic (s35 `gate-plan-dialect-seam`)
//! [`run_task`] no longer hardcodes one plan dialect's directory layout.
//! It resolves the task's plan document from canon's own `.canon/changes/`
//! and `canon.yaml`'s `plans.sources`
//! ([`crate::plans::load_plan_sources_from_config`]; an absent `plans:`
//! key names no external plan, as for every other command, #178). Each
//! source's dialect is looked up in
//! `canon_ingest::plan_registry`; the FIRST source whose
//! `PlanWriteBack::locate_task` finds the task's document wins, and the
//! flip (and the typed-atoms-file resolution) is delegated to THAT
//! dialect. No source locating it at all is a loud usage failure naming
//! the sources consulted. The pure evidence DECISION
//! (`canon_gate::gate_task`) and the document MUTATION
//! (`PlanWriteBack::flip_task`) are cleanly split: canon-gate never
//! reads/writes a plan document, and this module never encodes a
//! dialect's on-disk shape.
//!
//! # `canon tasks done`'s typed-evidence path (S10 part2, design.md D4)
//! [`run_task`] additionally consults the winning dialect's typed-atoms
//! file (`PlanWriteBack::typed_atoms_path`, e.g. canon's own
//! `.canon/changes/<change_id>/tasks.vocab.yaml`) — carrying
//! `{id, tag: "task", attrs}` typed atoms (`canon_vocab::atom::
//! AtomRecord`, S10 design.md D2) for whichever task_ids the change has
//! opted into the typed vocabulary. When `task_id` names such an atom,
//! the gate compiles it against a FRESH `canon_vocab::resolve_snapshot`
//! (never the authoring-time snapshot — design.md Risks: "policy is the
//! live source of truth ... at gate time, not authoring time"), reads
//! its validated `evidence: {kind, ref}`, and narrows the evidence slice
//! `canon_gate::gate_task` is handed to exactly the ledger records
//! carrying a matching `evidence: {kind, ref}` companion (this module's
//! own convention, mirroring `canon_gate::markers::evidence_note_of`/
//! `trust_ladder`/`evidence_sha`'s established "re-read the raw ledger
//! JSON for a companion key `EvidenceRecord`'s own strict `Deserialize`
//! silently drops" pattern) — and its `EvidenceNote` companions are
//! narrowed to that SAME matched set too ([`typed_path_evidence`]/
//! [`notes_of`], S10 part2 fix: a stale/wrong-kind record sharing
//! `task_id` can supply neither evidence nor a note to the typed flip).
//! No matching atom (the dialect has no typed-atoms convention, no such
//! file, or `task_id` absent from it) falls straight through to the
//! untyped free path — every non-`Divergent` `EvidenceRecord` for
//! `task_id`, kind-agnostic — additive, never a migration.
//!
//! # Exit-code contract (design decision 9's own two-way half + usage)
//! `0` clean, `1` gate-red (any violation/refusal/mismatch found), `2`
//! usage-or-infra failure (bad `--repo`, unreadable `tasks.md`, a
//! `canon-store`/`canon-gate` load error) — the third state
//! `crate::fmt`/`report.rs`'s own module docs name but never themselves
//! need to return, since a CLI subcommand is the first layer that can
//! actually distinguish "the gate ran and found problems" from "the gate
//! could not run at all". A typed atom that fails vocabulary validation,
//! or resolves evidence outside the policy-derived kind domain, is a
//! gate-red `1` (the same class of "the gate ran and found the task
//! isn't ready" outcome the free path's `unevidenced-flip` already is) —
//! never a usage failure, since the repo/CLI invocation itself is fine.
//!
//! # s42 (`close-the-open-loops`): the authoring half exists now
//! Until s42 the ONLY production writer of an `EvidenceRecord` was
//! `crate::demo`, so [`run_task`]'s `unevidenced-flip` refusal was
//! unsatisfiable outside the demo: this repo's plan corpus carried
//! hundreds of checked task boxes against exactly ONE committed
//! `EvidenceRecord`. [`crate::evidence`] is the
//! missing seam — it stages a record into [`evidence_staging_dir`],
//! [`run_promote`] commits it, and [`run_task`] then flips on it with
//! no `--force` anywhere in the path. Three pieces of THIS module are
//! shared with it rather than copied, so the author and the gate cannot
//! drift: [`evidence_staging_dir`] (one path literal), [`locate_task`]
//! (one plan-source resolution), and
//! [`typed_evidence_contract_for_task`] (one reading of a task's typed
//! `{kind, ref}` contract). The authoring command grades a refusal with
//! the SAME exit code this module's contract above assigns the same
//! condition — see [`TypedContractError`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_gate::staleness::Unresolvable;
use canon_gate::{
    evidence_note_of, gate_task, install_hooks, policy::TestTargetsMode, promote as gate_promote,
    promote_staged, EvidenceNote, FailureClass, GateContext, GateCtx, GateReport, HookEntry,
    InstallOutcome, PromoteReport, Promoted, TaskFlipDecision, FAILURE_CLASSES, PRE_COMMIT_SCRIPT,
    STAGED_KINDS,
};
use canon_ingest::{PlanWriteBack, WriteBackError};
use canon_model::paths;
use canon_model::{
    validate_evidence_batch, Actor, ChangeId, Envelope, RawRecord, RecordKind, TaskId,
};
use canon_policy::SchemaRegistry;
use canon_store::code_commit;
use canon_store::git_tier::GitTier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::pull_request::{PullRequest, Scope, Verdict};

/// One violation of `canon gate check`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateViolation<'a> {
    pub class: &'a str,
    pub subject: &'a str,
    pub message: &'a str,
    /// The grep-stable wire line: `<class> <subject> — <message>`.
    pub line: String,
    /// The name of the violation's reason, for a class that has several: a reader counts on it and never reads it back
    /// out of `message`. `ship_unproven` is an `open-blocker` an older brief approval would settle, had the history
    /// proven the ship.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'a str>,
}

/// A condition `canon gate check` reports without failing on it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAdvisory {
    /// `spec_coverage_off`, `policy_approval`, `chore_code_scopes`, `code_scopes`, `staleness_unresolvable`, `stale_evidence`, `missing_tests`, `untold_tests`, `evidence_binding`, `review_waivers`, `accepted_divergence`, `unmigrated_review`, `unjudged_workflows`, `approval_carried`, `brief_overrides`, `unstored_attachments`, `advisory_off`, `advisory_records`, `record-unreadable`, `concurrent_events`, `items_compared`, `items_not_compared`, `milestone_items`, `item_text_lost`, `unknown_scenarios` or `roadmap_missing`.
    pub kind: String,
    pub message: String,
    pub items: Vec<String>,
}

/// ALCOA+ `Original` evidence provenance grouping (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaOriginal {
    pub report_bound: usize,
    pub artifact_only: usize,
    pub no_bound_source: usize,
    pub no_digest: usize,
}

/// ALCOA+ `Complete` scenario verification completeness summary (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaComplete {
    pub total_scenarios: usize,
    pub unverified_scenarios: usize,
    pub spec_coverage_configured: bool,
}

/// ALCOA+ summary reported by `canon gate check` (0.58a F3).
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAlcoaSummary {
    pub original: GateAlcoaOriginal,
    pub complete: GateAlcoaComplete,
    pub inconsistent: usize,
}

/// The advisories of the tests behind passing evidence (0.68): `missing_tests`, the named tests that are gone while
/// `test_targets.mode` is `warn` (under `require` they are violations), and `untold_tests`, the records canon cannot
/// look up a test of, which never fail and are never counted as found.
fn test_target_advisories(
    gate_context: &GateContext,
    json: bool,
    ours: &dyn Fn(&str) -> bool,
) -> Vec<GateAdvisory> {
    const LISTED: usize = 20;
    let targets = canon_gate::scenario_lifecycle::test_targets(gate_context);
    let mut advisories = Vec::new();
    let missing: Vec<String> = targets
        .missing
        .iter()
        .filter(|(subject, _)| {
            ours(subject) && gate_context.policy.test_targets == TestTargetsMode::Warn
        })
        .map(|(subject, tests)| {
            let tests: Vec<&str> = tests.iter().map(String::as_str).collect();
            format!("{subject} — {}", tests.join("; "))
        })
        .collect();
    if !missing.is_empty() {
        let message = format!(
            "{} scenario(s) or task(s) rest on a test that is nowhere in the tree (test_targets.mode: warn) — not failing the gate",
            missing.len()
        );
        let mut lines: String = missing
            .iter()
            .take(LISTED)
            .map(|item| format!("  {item}\n"))
            .collect();
        if missing.len() > LISTED {
            lines.push_str(&format!(
                "  … and {} more (`canon gate check --json` lists all)\n",
                missing.len() - LISTED
            ));
        }
        crate::say_raw!(json, "\nadvisory: {message}:\n{lines}");
        advisories.push(GateAdvisory {
            kind: "missing_tests".to_string(),
            message,
            items: missing,
        });
    }
    let untold: Vec<String> = targets
        .untold
        .iter()
        .filter(|subject| ours(subject))
        .cloned()
        .collect();
    if !untold.is_empty() {
        let message = format!(
            "canon could not look up a test of {} scenario(s) or task(s): a report that names no file and is not cargo's, or a test the text of the tree does not settle — not counted as found, not failing the gate",
            untold.len()
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(GateAdvisory {
            kind: "untold_tests".to_string(),
            message,
            items: untold,
        });
    }
    advisories
}

/// `canon gate check`: violations and advisories. On exit 1 the report stays in `data`.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateCheckReport<'a> {
    /// Whether nothing fails the check; `true` too when no change is linked to the pull request.
    pub clean: bool,
    /// Present (`true`) when nothing was examined, so a vacuous pass does not read as clean, and when what the check asks
    /// about could not be read (`reasons`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unverifiable: Option<bool>,
    /// What a check of a pull request or of a named commit came to (0.63); absent from any other check.
    #[serde(flatten)]
    pub asked: Option<GateAsked>,
    /// What fails the check.
    pub violations: Vec<GateViolation<'a>>,
    /// The process problems advisory mode lets pass (0.62), shaped like violations; absent while the mode is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<GateViolation<'a>>>,
    /// Advisory mode, while it is on (0.62).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advisory_mode: Option<GateAdvisoryMode>,
    /// The waivers among the answers to the requirements a `--diff` check met (0.62.3): a waiver speaks for the other
    /// changes of the pull request.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waived_requirements: Vec<GateWaivedRequirement>,
    pub advisories: Vec<GateAdvisory>,
    /// ALCOA+ evidence provenance, completeness, and consistency summary (0.58a F3).
    pub alcoa: GateAlcoaSummary,
    /// The writes answered as done that are missing since the git host of a server's records was put back (0.63);
    /// absent when none is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records_missing: Option<crate::missing::RecordsMissing>,
    /// Of each scenario whose evidence the code moved under, the changed paths (0.70); absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stale_evidence: Vec<crate::stale_list::StaleEvidence>,
}

/// The part of the report of a check of a pull request or of a named commit (0.63).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAsked {
    pub verdict: Verdict,
    /// The commit that was judged, by its full id; absent when the working tree was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Why the verdict is `unverifiable`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reasons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<GatePullRequest>,
}

/// The pull request a check judged.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GatePullRequest {
    pub number: u64,
    /// `<owner>/<name>`; absent when the check was asked about a bare number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    /// The changes linked to it, which are the ones judged.
    pub changes: Vec<String>,
    /// The changes that were linked to it and are not any more.
    pub unlinked: Vec<String>,
    /// The links with this number in another repository; their changes are not judged.
    pub not_counted: Vec<crate::links::NotCounted>,
    /// The settings, texts and links written after the approval of these changes, and of the unlinked ones their
    /// unlinking.
    pub moved_since_approval: Vec<crate::pull_request::Moved>,
}

impl GateAsked {
    /// `None` when the check names neither a pull request nor a commit: the answer is then the one of 0.62.
    fn of(
        pull_request: Option<&PullRequest>,
        verdict: Verdict,
        reasons: Vec<String>,
    ) -> Option<Self> {
        let commit = code_commit::named().map(str::to_string);
        (pull_request.is_some() || commit.is_some()).then(|| Self {
            verdict,
            commit,
            reasons,
            pull_request: pull_request.map(|asked| {
                let names = |changes: &[ChangeId]| {
                    changes
                        .iter()
                        .map(|change| change.as_str().to_string())
                        .collect()
                };
                GatePullRequest {
                    number: asked.asked.number,
                    repository: asked.asked.repository.clone(),
                    changes: names(&asked.changes),
                    unlinked: names(&asked.unlinked),
                    not_counted: asked.not_counted.clone(),
                    moved_since_approval: asked.moved.clone(),
                }
            }),
        })
    }
}

impl crate::reports::Report for GateCheckReport<'_> {
    /// 1.1 (0.62): the optional `warnings` and `advisoryMode`. 1.2 (0.62.3): the optional `waivedRequirements`. What 0.63
    /// adds is in the answers to the new arguments and environment only, so every other answer keeps its bytes. 1.3
    /// (0.70): the optional `waivedRequirements[].reason` and `staleEvidence`.
    const SCHEMA_VERSION: &'static str = "1.3";
}

/// A requirement a waiver is among the answers to: whose waiver, and why.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateWaivedRequirement {
    /// The trigger id.
    pub trigger: String,
    /// The change the waiver is recorded on.
    pub change: String,
    /// The workflow role that waived.
    pub role: String,
    /// The `waive_reasons` entry the waiver stands on, when it names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub rationale: String,
}

/// Advisory mode as `canon gate check` ran under it (0.62).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateAdvisoryMode {
    /// The last day of the mode (`YYYY-MM-DD`, UTC).
    pub until: String,
    /// The policy's reason.
    pub reason: String,
    /// How many entries `warnings` has.
    pub warned: usize,
    /// In the last days of the mode: what blocks from the day after it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<crate::advisory::Ending>,
}

/// The gate context of the repo at `repo`, after `canon.yaml`'s `storage:` setting has been checked: a removed placement key or an
/// unusable setting refuses the command (`CONFIG_INVALID`/`STORAGE`) before it reads anything. A repo with no `canon.yaml` is the default.
pub(crate) fn checked_ctx(repo: &Path) -> Result<GateCtx, CliError> {
    let canon_yaml = repo.join("canon.yaml");
    if canon_yaml.exists() {
        crate::stores::read_storage(&canon_yaml)
            .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    }
    Ok(GateCtx::from_repo(repo))
}

/// Opt-in policy gate (`spec_coverage.disallow_dangling_references: true`, 0.60 F3):
/// fails closed on any non-retired unresolved committed ledger reference using `crate::references`.
/// With a `scope`, only the references of the records that belong to it.
fn dangling_reference_violations(
    repo: &Path,
    ctx: &GateContext,
    scope: Option<&Scope>,
) -> Vec<canon_gate::Violation> {
    let enabled = matches!(
        &ctx.policy.spec_coverage,
        Some(canon_gate::SpecCoverage::Active {
            disallow_dangling_references: true,
            ..
        })
    );
    if !enabled {
        return Vec::new();
    }
    let sources = match crate::references::Sources::load(repo) {
        Ok(sources) => sources,
        Err(error) => {
            return vec![canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                "dangling_references",
                format!(
                    "cannot load committed reference sources while `spec_coverage.disallow_dangling_references` is enabled: {error}"
                ),
            )];
        }
    };
    let mut summary = crate::references::DanglingSummary::default();
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Finding,
        ctx.findings
            .iter()
            .filter(|finding| scope.is_none_or(|scope| scope.holds_change(&finding.change_id))),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Evidence,
        ctx.evidence.iter().chain(&ctx.audits).filter(|record| {
            let scenario = record.scenario_id.as_ref();
            let task = record.task_id.as_ref();
            scope.is_none_or(|scope| {
                scenario.is_some_and(|id| scope.holds(id.as_str()))
                    || task.is_some_and(|id| scope.holds_change(&id.change_id()))
            })
        }),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::Subject,
        canon_gate::spec_coverage::latest_subjects(ctx)
            .into_iter()
            .filter(|subject| scope.is_none_or(|scope| scope.holds(subject.subject_id.as_str()))),
        &mut summary,
    );
    crate::references::summarize(
        &sources,
        canon_model::RecordKind::ScenarioState,
        ctx.scenario_states
            .iter()
            .filter(|state| scope.is_none_or(|scope| scope.holds(state.scenario_id.as_str()))),
        &mut summary,
    );
    if summary.count == 0 {
        return Vec::new();
    }
    summary
        .by_reference
        .into_iter()
        .map(|(key, count)| {
            canon_gate::Violation::new(
                canon_gate::FailureClass::MalformedEvidence,
                key.clone(),
                format!(
                    "{count} unresolved committed ledger reference(s) for `{key}`; `spec_coverage.disallow_dangling_references` forbids dangling references"
                ),
            )
            .process()
        })
        .collect()
}

/// What a caller asks [`collect_violations`] beyond the checks that always run.
#[derive(Debug, Default)]
pub(crate) struct Asked<'a> {
    pub release: bool,
    pub diff: Option<&'a crate::gate_diff::Diff>,
    /// The changes whose workflows are held to completion.
    pub changes: &'a [ChangeId],
    /// Keep only what belongs to a pull request.
    pub scope: Option<&'a Scope>,
    /// Report the records that do not read, and read every archived record they are judged from.
    pub judge_records: bool,
}

/// Every violation the gate finds in the repository at `repo`, before advisory mode is asked: what `canon gate check` fails
/// on, or warns of, and what `canon status` counts in the last days of the mode. With it, the waived requirements and the
/// chore gaps behind the violations that ask for evidence.
pub(crate) fn collect_violations(
    repo: &Path,
    gate_context: &GateContext,
    code_tree: &crate::reverify::CodeTreeMemo,
    asked: &Asked<'_>,
) -> (
    Vec<canon_gate::Violation>,
    Vec<crate::workflow::commands::WaivedRequirement>,
    Vec<crate::reverify::Gap>,
) {
    let &Asked {
        release,
        diff,
        changes,
        scope,
        judge_records,
    } = asked;
    // A release check also judges the original text of the archived evidence: it is read, and so held, before a rule
    // makes its typed form of it, so no file is opened twice. What cannot be read is reported with the other damage.
    if release {
        let _ = gate_context.records().archive(RecordKind::Evidence);
    }
    let checks = canon_gate::check_set(release);
    // An index the `.feature` edits are not in grades specs that no longer
    // exist (0.16 M6): fail closed, one violation per unrefreshable root.
    let unrefreshable = crate::inventory::unrefreshable_roots(repo, gate_context.records())
        .into_iter()
        .map(|root| root.violation(""));
    // A chore approved on a subject asks for the suite again (0.22 D2): a
    // subject past `building` with evidenced scenarios and none newer.
    let mut reverify = Vec::new();
    let mut chore_gaps = Vec::new();
    for subject in canon_gate::spec_coverage::latest_subjects(gate_context)
        .into_iter()
        .filter(|s| {
            matches!(
                s.status,
                canon_model::SubjectStatus::Verifying | canon_model::SubjectStatus::Shipped
            )
        })
    {
        let ours = |chore: &Option<ChangeId>| {
            scope.is_none_or(|scope| chore.as_ref().is_none_or(|chore| scope.holds_change(chore)))
        };
        let (violations, gaps) =
            crate::reverify::violations_by_chore(repo, gate_context, code_tree, subject);
        reverify.extend(
            violations
                .into_iter()
                .filter(|(chore, _)| ours(chore))
                .map(|(_, violation)| violation),
        );
        // as the violations of these gaps are judged below
        if scope.is_none_or(|scope| scope.holds(subject.subject_id.as_str())) {
            chore_gaps.extend(gaps.into_iter().filter(|gap| ours(&gap.chore)));
        }
    }
    // `review-round-cap` judges open changes only (0.61): the ones that shipped are taken out here, because whether a
    // change shipped is read from history canon-gate does not read.
    let checked = crate::round_cap::without_shipped(
        repo,
        gate_context,
        checks
            .iter()
            .filter(|check| judge_records || check.name() != "ledger")
            .flat_map(|check| check.run(gate_context))
            .collect(),
    );
    let (workflows, waived) =
        crate::workflow::commands::gate_violations_with_scope(repo, gate_context, diff, changes);
    // An approval that no longer holds fails closed (0.22 D3); a policy never approved is only an advisory below.
    let mut found: Vec<canon_gate::Violation> = checked
        .into_iter()
        .chain(unrefreshable)
        .chain(reverify)
        .chain(crate::policy_approval::violation(repo))
        .chain(workflows)
        // The roadmap is of the whole repository, and of no change.
        .chain(
            scope
                .is_none()
                .then(|| crate::roadmap::gate_violations(repo, gate_context))
                .into_iter()
                .flatten(),
        )
        .chain(dangling_reference_violations(repo, gate_context, scope))
        .collect();
    // A subject shipped under advisory mode is held to the ship guard as long as it stands shipped by that move.
    let held = crate::subject::shipped_under_advisory(repo, gate_context, code_tree, &found);
    found.extend(held);
    if let Some(scope) = scope {
        found.retain(|violation| scope.judges(violation));
    }
    crate::served::violations(&mut found);
    (found, waived, chore_gaps)
}

/// The first lines of a check under advisory mode: until when, why and how many warnings; in the mode's last days what blocks
/// after it; then each warning.
fn format_advisory_mode(mode: &GateAdvisoryMode, warned: &[canon_gate::Violation]) -> String {
    let mut out = format!(
        "canon gate check: advisory mode is on until {} (UTC) — {}: {} warning(s)\n",
        mode.until, mode.reason, mode.warned
    );
    if let Some(ending) = &mode.ending {
        out.push_str(&format!("{}\n", ending.line()));
    }
    for violation in warned {
        out.push_str(&format!("  warning: {}\n", violation.line()));
    }
    out
}

/// How many committed records carry the note of advisory mode. Each kind is asked of the snapshot the check already read.
fn advisory_records(gate_context: &GateContext) -> usize {
    [
        RecordKind::Evidence,
        RecordKind::Review,
        RecordKind::Finding,
        RecordKind::WorkflowEvent,
        RecordKind::ScenarioState,
        RecordKind::Subject,
    ]
    .into_iter()
    .filter_map(|kind| gate_context.records().ledger(kind).ok())
    .flat_map(|read| &read.records)
    .filter(|raw| raw.0.get(crate::advisory::KEY).is_some())
    .count()
}

/// `canon gate check [--repo] [--release]` (task 1.9, the dispatcher):
/// assembles `canon_gate::check_set(release)` (coverage/ledger/staleness/
/// trust-ladder, plus the release-scoped `ReleaseTrustCheck` when
/// `--release` is given — `canon_gate::dispatch`'s own module doc: the
/// dispatcher never drops `TrustLadderCheck` when a release profile is
/// engaged) and runs it over the resolved repo's `GateContext`.
///
/// With `pull_request` only the changes linked to it and the policy are judged ([`crate::pull_request`]). With `rev`, or
/// where the environment names a commit, the code is that commit's ([`canon_store::code_commit`]), and one that is not in
/// the repository is `unverifiable`.
pub fn run_check(
    repo: &Path,
    release: bool,
    pull_request: Option<&crate::links::PullRequestRef>,
    rev: Option<&str>,
    diff: Option<&str>,
    change: Option<&ChangeId>,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    if let Err(refusal) = crate::change_read::name_commit(rev) {
        return refusal.emit("canon gate check", json);
    }
    let _one_answer = crate::one_answer::hold();
    crate::legacy::announce(&repo);
    // Records that are missing since a server's git host was put back: read first, for a link among them names the change
    // a pull request belongs to.
    let missing = match crate::missing::read(&repo) {
        Ok(missing) => missing,
        Err(error) => {
            let unread = pull_request.map(PullRequest::unread);
            return unverifiable_check(unread.as_ref(), vec![error.message().to_string()], json);
        }
    };
    let missing_links = missing
        .as_ref()
        .map_or(&[][..], |missing| missing.links.as_slice());
    let asked_for = match pull_request {
        None => None,
        Some(asked) => match PullRequest::read(&repo, asked, missing_links) {
            Ok(read) => Some(read),
            // The number names no one pull request: the caller's to say which.
            Err(error) if error.field_pointer().is_some() => {
                return error.emit("canon gate check", json);
            }
            Err(error) => {
                let why = format!(
                    "the links of the changes cannot be read: {}",
                    error.message()
                );
                return unverifiable_check(Some(&PullRequest::unread(asked)), vec![why], json);
            }
        },
    };
    if let Some(asked) = &asked_for {
        crate::say_raw!(json, "canon gate check: {}", asked.text());
    }
    if let Some(missing) = &missing {
        let judged = match &asked_for {
            Some(asked) => Some(asked.changes.as_slice()),
            None => change.map(std::slice::from_ref),
        };
        if missing.stops(judged) {
            return stopped_by_missing(asked_for.as_ref(), missing, judged, json);
        }
    }
    if let Some(asked) = &asked_for {
        if asked.changes.is_empty() {
            let data = GateCheckReport {
                clean: true,
                asked: GateAsked::of(Some(asked), Verdict::None, Vec::new()),
                records_missing: missing.map(|missing| missing.told),
                ..GateCheckReport::default()
            };
            if json {
                crate::json_out::data("gate check", &data);
            }
            return 0;
        }
    }
    let mut unread: Vec<String> = code_commit::named()
        .and_then(|_| crate::git_rev::resolve_rev(&repo, crate::git_rev::DEFAULT_REV).err())
        .map(|error| error.message().to_string())
        .into_iter()
        .collect();
    let registry = SchemaRegistry::load();
    // The ONE `Utc::now()` call for this invocation (s21
    // `deterministic-gate-clock` D6, mirroring `scaffold.rs`'s
    // `run_scenario_new`/`run_feature_new` dispatch-boundary idiom) —
    // every check this run engages reads `gate_context.now`, never its
    // own wall-clock read.
    let now = Utc::now();
    // The one load of the ledger: what of the linked changes cannot be read is asked of it too (#374).
    let load = |judged: bool| {
        let read = if judged {
            GateContext::load_to_judge
        } else {
            GateContext::load
        };
        checked_ctx(&repo).and_then(|ctx| {
            read(ctx, &registry, now).map_err(|e| crate::read_cause::repo_error(e.to_string()))
        })
    };
    let mut loaded = None;
    if let Some(asked) = &asked_for {
        let first = load(true);
        // A judgement reads more than says whether a change reads. Where that stops the load, the load without it answers
        // for the changes, and the stop is told after what comes before it.
        let plain = first.is_err().then(|| load(false));
        unread.extend(asked.unreadable(&repo, plain.as_ref().unwrap_or(&first).as_ref()));
        loaded = Some(first);
    }
    if !unread.is_empty() {
        return unverifiable_check(asked_for.as_ref(), unread, json);
    }
    let diff_read = match diff {
        Some(range) => match crate::gate_diff::read(&repo, range) {
            Ok(read) => Some(read),
            Err(e) => return e.emit("canon gate check", json),
        },
        None => None,
    };
    let mut gate_context = match loaded.unwrap_or_else(|| load(true)) {
        Ok(gc) => gc,
        Err(e) => return e.emit("canon gate check", json),
    };

    // The code as it stands (D7b): the staleness check compares each record's code tree with it, not commits.
    let code_tree = crate::reverify::CodeTreeMemo::kept();
    gate_context.code_tree = code_tree.get(&repo).map(str::to_string);

    // A stale scenario index is graded as the refresh would leave it, in memory: a read command writes nothing.
    crate::inventory::overlay_stale_index(&mut gate_context);
    crate::brief_findings::attach(&mut gate_context);
    let scope = asked_for
        .as_ref()
        .map(|asked| Scope::of(&repo, &gate_context, &asked.changes));
    // A closed change owes no workflow step.
    let changes: Vec<ChangeId> = match &asked_for {
        Some(asked) => asked
            .changes
            .iter()
            .filter(|change| !gate_context.set_aside.is_closed(change))
            .cloned()
            .collect(),
        None => change.cloned().into_iter().collect(),
    };
    let (mut found, waived_requirements, chore_gaps) = collect_violations(
        &repo,
        &gate_context,
        &code_tree,
        &Asked {
            release,
            diff: diff_read.as_ref(),
            changes: &changes,
            scope: scope.as_ref(),
            judge_records: true,
        },
    );
    // What the range takes away from the items of the design. It is of the diff, whichever changes are judged.
    let items = match diff.map(|range| crate::items::gone::judge(&repo, range)) {
        None => crate::items::gone::Judged::default(),
        Some(Ok(items)) => items,
        Some(Err(error)) => return error.emit("canon gate check", json),
    };
    found.extend(items.violations);
    // What could not be read leaves the check without a verdict; a check that names no commit and no pull request says it
    // as the violation it is.
    let mut reasons: Vec<String> = Vec::new();
    if code_commit::named().is_some() || scope.is_some() {
        reasons.extend(
            found
                .iter()
                .filter(|violation| crate::pull_request::is_unread(violation))
                .map(canon_gate::Violation::line),
        );
        if code_commit::named().is_some() && gate_context.code_tree.is_none() {
            reasons.push("the code of the commit cannot be read".to_string());
        }
    }
    // Whether what an advisory names belongs to this check: another change's is not listed.
    let ours = |subject: &str| scope.as_ref().is_none_or(|scope| scope.holds(subject));
    // Advisory mode (0.62): a process problem is a warning until the mode's date; everything else fails as ever.
    let mode = crate::advisory::mode(&repo, now);
    let (warned, failing): (Vec<_>, Vec<_>) = match &mode {
        crate::advisory::Mode::On(_) => found
            .into_iter()
            .partition(canon_gate::Violation::is_process),
        _ => (Vec::new(), found),
    };
    let report = GateReport::from_violations(failing);
    let advisory_mode = match &mode {
        crate::advisory::Mode::On(on) => Some(GateAdvisoryMode {
            until: on.until.to_string(),
            reason: on.reason.clone(),
            warned: warned.len(),
            ending: on.ending(now, warned.iter().map(canon_gate::Violation::line)),
        }),
        _ => None,
    };
    if let Some(mode) = &advisory_mode {
        crate::say_raw!(json, "{}", format_advisory_mode(mode, &warned));
    }
    let mut advisories: Vec<GateAdvisory> = Vec::new();
    let advisory = |kind: &str, message: String, items: Vec<String>| GateAdvisory {
        kind: kind.to_string(),
        message,
        items,
    };
    for notice in items.notices {
        let shown: String = notice.shown.iter().map(|l| format!("  {l}\n")).collect();
        crate::say_raw!(json, "\nadvisory: {}\n{shown}", notice.message);
        advisories.push(advisory(notice.kind, notice.message, notice.items));
    }
    let coverage = gate_coverage(&repo, &gate_context);
    let unverifiable = report.is_clean()
        && coverage.examined_nothing()
        && diff.is_none()
        && change.is_none()
        && asked_for.is_none();
    if unverifiable {
        crate::say_raw!(json, "canon gate check: unverifiable — nothing to examine (0 scenarios, 0 subjects, 0 changes, 0 evidence records)\n");
    } else {
        crate::say_raw!(json, "{}", format_gate_report(&report));
    }
    let cells = gate_context.stale_cells();
    let stale_evidence = crate::stale_list::Listing::new(&repo, &gate_context, &code_tree).groups(
        &cells,
        &chore_gaps.iter().collect::<Vec<_>>(),
        |scenario, _| ours(scenario),
    );
    if !stale_evidence.is_empty() {
        crate::say_raw!(json, "\n{}", crate::stale_list::text(&stale_evidence, ""));
    }
    let waived_lines: String = waived_requirements
        .iter()
        .map(crate::workflow::commands::WaivedRequirement::line)
        .collect();
    let waived_requirements: Vec<GateWaivedRequirement> = waived_requirements
        .into_iter()
        .map(|met| GateWaivedRequirement {
            trigger: met.trigger,
            change: met.change.as_str().to_string(),
            role: met.role,
            reason: met.reason,
            rationale: met.rationale,
        })
        .collect();
    if !waived_lines.is_empty() {
        crate::say_raw!(json, "\nrequirements met by a waiver:\n{waived_lines}");
    }
    // Of the whole repository, as the sources of items are.
    let (unlisted, unread) = match &scope {
        None => crate::works::items::unlisted_scenarios(&repo),
        Some(_) => Default::default(),
    };
    if !unlisted.is_empty() || !unread.is_empty() {
        let entries = (!unlisted.is_empty()).then(|| {
            format!(
                "{} entry(s) of `items.sources` list a scenario there is none of, and are not built",
                unlisted.len()
            )
        });
        let sources = (!unread.is_empty()).then(|| {
            format!(
                "{} source(s) of items cannot be read, so what entries list was not all checked",
                unread.len()
            )
        });
        let said: Vec<String> = entries.into_iter().chain(sources).collect();
        let message = format!("{} — not failing the gate", said.join("; "));
        let named: Vec<String> = unlisted.into_iter().chain(unread).collect();
        let lines: String = named.iter().map(|line| format!("  {line}\n")).collect();
        crate::say_raw!(json, "\nadvisory: {message}:\n{lines}");
        advisories.push(advisory("unknown_scenarios", message, named));
    }
    if let crate::advisory::Mode::Off { why } = &mode {
        let message = format!("advisory mode is off: {why}");
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("advisory_off", message, Vec::new()));
    }
    // What an advisory below counts over the whole repository is not said of a pull request.
    let marked = if scope.is_none() {
        advisory_records(&gate_context)
    } else {
        0
    };
    if marked > 0 {
        let message = format!(
            "{marked} record(s) of the ledger were written under advisory mode past a missing process step"
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("advisory_records", message, Vec::new()));
    }
    let concurrent = crate::workflow::commands::concurrent_notes(&repo, &gate_context);
    if !concurrent.is_empty() {
        let message = format!(
            "{} record(s) written by writers who did not see each other, to read over; none fails the gate",
            concurrent.len()
        );
        let lines: String = concurrent
            .iter()
            .map(|note| format!("  {note}\n"))
            .collect();
        crate::say_raw!(json, "\nadvisory: {message}\n{lines}");
        advisories.push(advisory("concurrent_events", message, concurrent));
    }
    if let Some(path) = crate::roadmap::missing_unrequired(&repo) {
        let message = format!(
            "roadmap file `{path}`, which canon.yaml names, is missing — not failing the gate; `canon roadmap check` fails on it"
        );
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory("roadmap_missing", message, vec![path]));
    }
    if let Some(count) = canon_gate::spec_coverage::coverage_off_scenarios(&gate_context) {
        crate::say_raw!(json, "{}", format_coverage_off_advisory(count));
        advisories.push(advisory(
            "spec_coverage_off",
            format!(
                "{count} scenario(s) are not checked for evidence; see {}",
                crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
            ),
            Vec::new(),
        ));
    }
    if let Some(line) = crate::policy_approval::advisory(&repo)
        .map(|warning| warning.message)
        .filter(|_| crate::policy_approval::closed_failure(&repo).is_none())
    {
        crate::say_raw!(json, "\nadvisory: {line}\n");
        advisories.push(advisory("policy_approval", line, Vec::new()));
    }
    // The policy's code scopes (0.38): what a chore is let off by them, as status says it, and what is wrong with the declarations. Neither blocks.
    let exemptions: Vec<String> = canon_gate::spec_coverage::latest_subjects(&gate_context)
        .into_iter()
        .filter(|s| matches!(s.status, canon_model::SubjectStatus::Building | canon_model::SubjectStatus::Verifying))
        .flat_map(|s| {
            crate::reverify::chore_exemptions(&repo, &gate_context, &code_tree, s).into_iter().filter(|(change, ..)| ours(change.as_str())).map(move |(change, scenarios, keys)| {
                format!("{}: chore change `{}`: {scenarios} scenario(s) need no new evidence by code scope ({}): no path in their scope changed since their evidence", s.subject_id.as_str(), change.as_str(), keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", "))
            })
        })
        .collect();
    if !exemptions.is_empty() {
        crate::say_raw!(
            json,
            "\nadvisory: {} chore scope exemption(s):\n{}\n",
            exemptions.len(),
            exemptions
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("chore_code_scopes", format!("{} chore(s) are let off evidence by the policy's code scopes — not failing the gate", exemptions.len()), exemptions));
    }
    let scope_warnings = crate::reverify::scope_warnings(&repo, &gate_context, &code_tree);
    if !scope_warnings.is_empty() {
        crate::say_raw!(
            json,
            "\nadvisory: {} code scope problem(s) in {}:\n{}\n",
            scope_warnings.len(),
            crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE),
            scope_warnings
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory(
            "code_scopes",
            format!(
                "{} code scope problem(s) in {} — not failing the gate",
                scope_warnings.len(),
                crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
            ),
            scope_warnings,
        ));
    }
    // The cells of passing evidence whose base commit git could not read (0.39): staleness could not be judged for them, and the verdicts above are what they were.
    let all = gate_context.staleness_unresolvable();
    let unresolvable = match &scope {
        None => all.named(&gate_context),
        // a server that judges a part, a pull request, says it of that part
        Some(_) if code_commit::named().is_some() => all.of(ours).named(&gate_context),
        Some(_) => Unresolvable::none(),
    };
    if !unresolvable.is_empty() {
        let message = crate::served::unresolvable(&unresolvable);
        crate::say_raw!(json, "\nadvisory: {message}\n");
        advisories.push(advisory(
            "staleness_unresolvable",
            message,
            unresolvable.items(),
        ));
    }
    // `staleness.mode: warn`: the cells the check would degrade, listed and never failing the gate.
    let would_degrade: Vec<&canon_gate::Violation> = gate_context
        .staleness_advisories()
        .iter()
        .filter(|violation| ours(&violation.subject))
        .collect();
    if !would_degrade.is_empty() {
        const LISTED: usize = 20;
        let total = would_degrade.len();
        let items: Vec<String> = would_degrade
            .iter()
            .take(LISTED)
            .map(|v| format!("{} — {}", v.subject, v.detail))
            .collect();
        let message = if total > LISTED {
            format!("{total} cell(s) are stale by commits (staleness.mode: warn), the first {LISTED} are listed — not failing the gate")
        } else {
            format!("{total} cell(s) are stale by commits (staleness.mode: warn) — not failing the gate")
        };
        crate::say_raw!(
            json,
            "\nadvisory: {message}:\n{}\n",
            items
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("stale_evidence", message, items));
    }
    advisories.extend(test_target_advisories(&gate_context, json, &ours));
    // `require_proof.mode: warn`: one advisory per scenario whose newest evidence proves less than its `@proof` tag, never failing the gate.
    for cell in canon_gate::proof::advisories(&gate_context)
        .into_iter()
        .filter(|cell| ours(&cell.subject))
    {
        let reason = cell.reason.as_deref().unwrap_or("proof_missing");
        let message = format!(
            "{} — {reason} (require_proof.mode: warn) — not failing the gate",
            cell.subject
        );
        crate::say_raw!(json, "\nadvisory: {message}:\n  {}\n", cell.detail);
        advisories.push(advisory("proof_missing", message, vec![cell.detail]));
    }
    for adv in canon_gate::risk::collect_advisories(&gate_context)
        .into_iter()
        .filter(|adv| ours(&adv.subject))
    {
        let detail = crate::served::risk_detail(adv.rule, &adv.subject, adv.detail);
        // The advisory of the policy's approval has the policy's file for its subject.
        let subject = if adv.subject == canon_model::paths::POLICY_FILE {
            crate::served::or(canon_model::paths::POLICY_FILE, "the policy")
        } else {
            &adv.subject
        };
        let message = format!("{subject} — {detail} — not failing the gate");
        crate::say_raw!(json, "\nadvisory: [{}] {message}\n", adv.rule);
        advisories.push(advisory(adv.rule, message, vec![detail]));
    }
    if let Some(summary) = canon_gate::binding_summary(&gate_context).filter(|_| scope.is_none()) {
        crate::say_raw!(json, "{}", format_binding_summary(&summary));
        let gaps = if summary.mode == canon_gate::BindingMode::Warn {
            summary
                .gaps
                .iter()
                .map(|gap| format!("{} — {}", gap.scenario_id.as_str(), gap.detail()))
                .collect()
        } else {
            Vec::new()
        };
        advisories.push(advisory(
            "evidence_binding",
            format!(
                "experimental evidence binding, requires {}",
                summary.required.as_str()
            ),
            gaps,
        ));
    }
    let closed_lines = if scope.is_none() {
        crate::set_aside::lines(&gate_context)
    } else {
        Vec::new()
    };
    if !closed_lines.is_empty() {
        crate::say_raw!(
            json,
            "\nadvisory: {} closed change line(s) — not failing the gate:\n{}\n",
            closed_lines.len(),
            closed_lines
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory(
            "closed_change",
            format!(
                "{} closed change line(s) — not failing the gate",
                closed_lines.len()
            ),
            closed_lines,
        ));
    }
    if let Some(mut review) = canon_gate::review_advisories(&gate_context) {
        review.retain(|waived| ours(&waived.violation.subject));
        crate::say_raw!(json, "{}", format_review_advisories(&review));
        if !review.is_empty() {
            advisories.push(advisory(
                "review_waivers",
                format!(
                    "{} waived review gap(s) — not failing the gate",
                    review.len()
                ),
                review
                    .iter()
                    .map(|waived| crate::served::gate_said(waived.line()))
                    .collect(),
            ));
        }
    }
    let mut accepted = canon_gate::acceptance::accepted_divergences(&gate_context);
    accepted.retain(|gap| ours(gap.scenario_id.as_str()));
    if !accepted.is_empty() {
        let lines: Vec<String> = accepted
            .iter()
            .map(canon_gate::acceptance::Acceptance::line)
            .collect();
        crate::say_raw!(json, "{}", format_accepted_divergences(&lines));
        advisories.push(advisory(
            "accepted_divergence",
            format!(
                "{} divergent scenario(s) accepted as known gaps — not failing the gate",
                lines.len()
            ),
            lines,
        ));
    }
    if let Some(note) = canon_gate::review_gate::unmigrated_review_note(&gate_context)
        .filter(|_| scope.is_none())
        .map(crate::served::gate_said)
    {
        crate::say_raw!(json, "\nadvisory: {}\n", note);
        advisories.push(advisory("unmigrated_review", note, Vec::new()));
    }
    // Only a plain check says what it left out: `--change` and `--diff` name what the caller wanted judged.
    if diff.is_none() && change.is_none() && scope.is_none() {
        let unjudged = crate::workflow::commands::unjudged_unsettled(&repo, &gate_context);
        if !unjudged.is_empty() {
            let named: Vec<String> = unjudged
                .iter()
                .take(5)
                .map(|change| change.as_str().to_string())
                .collect();
            let message = format!(
                "{} change(s) with unsettled workflow steps were not judged ({}{}); `canon gate check --change <id>` judges one",
                unjudged.len(),
                named.join(", "),
                if unjudged.len() > named.len() { ", …" } else { "" }
            );
            crate::say_raw!(json, "\nadvisory: {}\n", message);
            advisories.push(advisory("unjudged_workflows", message, named));
        }
    }
    // An approved brief edited since (0.62.2): the approval holds, and the check says what changed. A pull request hears it
    // of its own changes only.
    let mut carried = crate::brief::carried_in(&repo, &gate_context);
    carried.retain(|carried| ours(&carried.note.subject));
    if !carried.is_empty() {
        crate::brief::say_carried("canon gate check", &carried);
        advisories.push(advisory(
            "approval_carried",
            format!(
                "{} approved brief(s) edited since their approval — not failing the gate",
                carried.len()
            ),
            carried.into_iter().map(|carried| carried.line).collect(),
        ));
    }
    let overrides = if scope.is_none() {
        crate::brief::override_lines(&gate_context)
    } else {
        Vec::new()
    };
    crate::say_raw!(json, "{}", format_brief_overrides(&overrides));
    if !overrides.is_empty() {
        advisories.push(advisory("brief_overrides", format!("{} evidence record(s) attested before their brief was approved — not failing the gate", overrides.len()), overrides));
    }
    let mut unstored = canon_gate::unstored_attachments(&gate_context);
    unstored.retain(|attachment| ours(&attachment.subject));
    crate::say_raw!(json, "{}", format_unstored_attachments(&unstored));
    if !unstored.is_empty() {
        advisories.push(advisory(
            "unstored_attachments",
            format!("{} bound file(s) not in the artifact store; run `canon artifacts store` to store them", unstored.len()),
            unstored
                .iter()
                .map(|attachment| crate::served::gate_said(attachment.line()))
                .collect(),
        ));
    }
    // 0.58a F3: ALCOA+ Original, Complete, and Consistent summary.
    let mut alcoa_raw = canon_gate::alcoa::summarize(&gate_context);
    alcoa_raw.inconsistent.retain(|item| ours(&item.subject));
    crate::say_raw!(
        json,
        "\nalcoa+: original(report-bound={}, artifact-only={}, no-bound-source={}, no-digest={}) complete(verified={}/{}, unverified={})\n",
        alcoa_raw.original.report_bound,
        alcoa_raw.original.artifact_only,
        alcoa_raw.original.no_bound_source,
        alcoa_raw.original.no_digest,
        alcoa_raw
            .complete
            .total_scenarios
            .saturating_sub(alcoa_raw.complete.unverified_scenarios),
        alcoa_raw.complete.total_scenarios,
        alcoa_raw.complete.unverified_scenarios,
    );
    if !alcoa_raw.inconsistent.is_empty() {
        let items: Vec<String> = alcoa_raw
            .inconsistent
            .iter()
            .map(|item| {
                format!(
                    "evidence-inconsistent {} ({}, role={}) on code tree {}: {:?} -> {:?}",
                    item.subject,
                    item.judgment_kind.as_str(),
                    item.role.as_deref().unwrap_or("any"),
                    item.code_tree,
                    item.previous,
                    item.latest
                )
            })
            .collect();
        let message = format!(
            "{} evidence-inconsistent judgment flip(s) on the same code tree — not failing the gate",
            items.len()
        );
        crate::say_raw!(
            json,
            "\nadvisory: {message}:\n{}\n",
            items
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        advisories.push(advisory("evidence-inconsistent", message, items));
    }
    let alcoa = GateAlcoaSummary {
        original: GateAlcoaOriginal {
            report_bound: alcoa_raw.original.report_bound,
            artifact_only: alcoa_raw.original.artifact_only,
            no_bound_source: alcoa_raw.original.no_bound_source,
            no_digest: alcoa_raw.original.no_digest,
        },
        complete: GateAlcoaComplete {
            total_scenarios: alcoa_raw.complete.total_scenarios,
            unverified_scenarios: alcoa_raw.complete.unverified_scenarios,
            spec_coverage_configured: alcoa_raw.complete.spec_coverage_configured,
        },
        inconsistent: alcoa_raw.inconsistent.len(),
    };
    let clean = report.is_clean();
    let violations: Vec<GateViolation> = report.violations.iter().map(violation_row).collect();
    let count = violations.len();
    let verdict = if !reasons.is_empty() {
        Verdict::Unverifiable
    } else if clean {
        Verdict::Pass
    } else {
        Verdict::Fail
    };
    let mut data = GateCheckReport {
        clean: clean && reasons.is_empty(),
        unverifiable: (verdict == Verdict::Unverifiable).then_some(true),
        asked: GateAsked::of(asked_for.as_ref(), verdict, reasons),
        violations,
        warnings: advisory_mode
            .is_some()
            .then(|| warned.iter().map(violation_row).collect()),
        advisory_mode,
        waived_requirements,
        advisories,
        alcoa,
        records_missing: missing.map(|missing| missing.told),
        stale_evidence,
    };
    if let Some(asked) = &data.asked {
        crate::say_raw!(json, "\nverdict: {}\n", asked.verdict.as_str());
        if asked.verdict == Verdict::Unverifiable {
            return emit_unread(&asked.reasons, &data, coverage.meta(), json);
        }
    }
    if unverifiable {
        // Nothing was examined: a vacuous pass must not read as clean (D3).
        if let Some(asked) = &mut data.asked {
            asked.verdict = Verdict::Unverifiable;
        }
        data.clean = false;
        data.unverifiable = Some(true);
        return crate::coverage::unverifiable_error("canon gate check", "no scenario, subject, change or evidence record", "run `canon inventory sync` after authoring specs, or `canon context` to see what can be authored, then run `canon gate check` again")
            .emit_with_data_and_meta("canon gate check", json, &data, coverage.meta());
    }
    if clean {
        if json {
            crate::json_out::data_with_meta("gate check", &data, coverage.meta());
        }
        return 0;
    }
    crate::cli_error::failed("GATE_CHECK_FAILED", format!("{count} violation(s)"))
        .hint(atip::Hint::text(
            "fix each violation named in data.violations, then run `canon gate check` again",
        ))
        .emit_with_data_and_meta("canon gate check", json, &data, coverage.meta())
}

fn violation_row(violation: &canon_gate::Violation) -> GateViolation<'_> {
    GateViolation {
        class: violation.class.as_str(),
        subject: &violation.subject,
        message: &violation.detail,
        line: violation.line(),
        reason: violation.reason.as_deref(),
    }
}

/// The clap parser of `--rev` of `gate check`: a full commit id, in lower case.
pub fn parse_commit(text: &str) -> Result<String, String> {
    code_commit::commit_id(text)
        .ok_or_else(|| "a full commit id is 40 or 64 hexadecimal digits".to_string())
}

/// The failure of a check that could not read what it was asked about, because of `reasons`, with its report.
fn emit_unread(
    reasons: &[String],
    data: &GateCheckReport<'_>,
    meta: serde_json::Value,
    json: bool,
) -> u8 {
    let message = format!(
        "`canon gate check` cannot say whether this holds: {}",
        reasons.join("; ")
    );
    crate::cli_error::failed("UNVERIFIABLE", message)
        .hint(atip::Hint::text(crate::served::or(
            "bring the commit or the record named to where canon reads it, then run `canon gate check` again; nothing was judged as passing",
            "name a commit the server has, or have whoever runs the server restore the record named, then run `canon gate check` again; nothing was judged as passing",
        )))
        .emit_with_data_and_meta("canon gate check", json, data, meta)
}

/// The answer of a check that stops before it judges, because of `reasons`.
fn unverifiable_check(asked: Option<&PullRequest>, reasons: Vec<String>, json: bool) -> u8 {
    for reason in &reasons {
        crate::say_raw!(json, "canon gate check: unverifiable — {reason}\n");
    }
    let data = GateCheckReport {
        unverifiable: Some(true),
        asked: GateAsked::of(asked, Verdict::Unverifiable, reasons.clone()),
        ..GateCheckReport::default()
    };
    emit_unread(&reasons, &data, serde_json::Value::Null, json)
}

/// The answer when records are missing since a server's git host was put back and one of them belongs to what is judged:
/// no verdict, whatever the records that are left say.
fn stopped_by_missing(
    asked: Option<&PullRequest>,
    missing: &crate::missing::Missing,
    judged: Option<&[ChangeId]>,
    json: bool,
) -> u8 {
    let reason = missing.reason(judged);
    let data = GateCheckReport {
        unverifiable: Some(true),
        asked: GateAsked::of(asked, Verdict::Unverifiable, vec![reason.clone()]),
        records_missing: Some(missing.told.clone()),
        ..GateCheckReport::default()
    };
    crate::cli_error::failed("UNVERIFIABLE", reason)
        .hint(atip::Hint::text(
            "run `canon records missing` for the list, and have the marked records written again; the gate judges again once the server's operator has ended it",
        ))
        .emit_with_data_and_meta("canon gate check", json, &data, serde_json::Value::Null)
}

/// What the gate looked at: the configured spec roots with the scenarios
/// each holds, and the subjects, changes and evidence it joined.
fn gate_coverage(repo: &Path, gate: &canon_gate::GateContext) -> crate::coverage::Coverage {
    let mut coverage = crate::coverage::Coverage::new();
    match crate::inventory::load_spec_roots(&repo.join("canon.yaml")) {
        Ok(roots) => {
            for root in roots {
                let scenarios = gate
                    .scenarios
                    .iter()
                    .filter(|s| s.project_id == root.id)
                    .count();
                coverage.root(
                    root.id.as_str(),
                    root.root
                        .strip_prefix(repo)
                        .unwrap_or(&root.root)
                        .display()
                        .to_string(),
                    scenarios,
                );
            }
        }
        Err(err) => {
            coverage.skip("specs.roots", err.to_string());
        }
    }
    coverage
        .count("scenarios", gate.scenarios.len())
        .count("subjects", gate.subjects.len())
        .count("changes", gate.changes.len())
        .count("evidence", gate.evidence.len() + gate.audits.len());
    coverage
}

/// The one-line advisory (0.14 D3) printed when the spec corpus has
/// scenarios but `policy.yaml` has no `spec_coverage` section, so none
/// of them is checked for evidence. Stdout, after the gate result, like
/// every other gate advisory; it never changes the exit code.
fn format_coverage_off_advisory(count: usize) -> String {
    format!(
        "\nadvisory: spec_coverage is off — {count} scenario(s) are not checked for evidence; see {}\n",
        crate::served::place(".canon/policy.yaml", canon_model::paths::POLICY_FILE)
    )
}

/// Bound files with no stored blob that the gate verified against the
/// working tree instead (0.14 D4's back-compat path for 0.11–0.13
/// records). Advisories, never violations; prints nothing when every
/// bound file is stored.
fn format_unstored_attachments(unstored: &[canon_gate::UnstoredAttachment]) -> String {
    if unstored.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\nevidence artifacts: {} bound file(s) not in the artifact store — not failing the gate; run `canon artifacts store` to store them{}:\n",
        unstored.len(),
        crate::served::or(" before the working tree changes", "")
    );
    for attachment in unstored {
        out.push_str(&format!(
            "  unstored {}\n",
            crate::served::gate_said(attachment.line())
        ));
    }
    out
}

/// Evidence attested under `canon evidence add --override-reason` while
/// its subject's brief was not approved (0.16 M7). Advisories, never
/// violations; prints nothing when there are none.
fn format_brief_overrides(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = format!("\nbrief overrides: {} evidence record(s) attested before their brief was approved — not failing the gate:\n", lines.len());
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}
/// `spec_coverage.require_review`'s waived gaps (issue #2): a subject
/// moved under `canon subjects move --override-reason` keeps its gaps
/// visible here, named with the waiver, without failing the gate.
/// Prints nothing when there are none, so a repo without waivers sees
/// no new output.
fn format_review_advisories(advisories: &[canon_gate::ReviewAdvisory]) -> String {
    if advisories.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\nreview waivers: {} advisory(ies) — not failing the gate:\n",
        advisories.len()
    );
    for advisory in advisories {
        out.push_str(&format!(
            "  waived {}\n",
            crate::served::gate_said(advisory.line())
        ));
    }
    out
}

/// Divergent scenarios a reviewer accepted as tracked known gaps
/// (`canon divergences accept`, 0.22 D1): advisories, never violations,
/// listed so an accepted gap is never silent. Prints nothing when empty.
fn format_accepted_divergences(lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "\naccepted divergences: {} known gap(s) — not failing the gate:\n",
        lines.len()
    );
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
    out
}

/// The experimental evidence-binding block, printed only when the policy
/// turns it on. In `warn` mode the gaps are advisories (listed here and
/// nowhere else); in `require` mode they are already violations above,
/// so only the distribution is printed.
fn format_binding_summary(summary: &canon_gate::BindingSummary) -> String {
    use canon_gate::{BindingMode, BindingStrength};
    let mode = match summary.mode {
        BindingMode::Off => "off",
        BindingMode::Warn => "warn",
        BindingMode::Require => "require",
    };
    let count = |s| summary.counts.get(&s).copied().unwrap_or(0);
    let mut out = format!(
        "\nexperimental evidence binding ({mode}, requires {}): report {}, artifact {}, attested-only {}\n",
        summary.required.as_str(),
        count(BindingStrength::Report),
        count(BindingStrength::Artifact),
        count(BindingStrength::Attested)
    );
    if summary.mode == BindingMode::Warn && !summary.gaps.is_empty() {
        out.push_str(&format!(
            "  {} advisory(ies) — not failing the gate:\n",
            summary.gaps.len()
        ));
        for gap in &summary.gaps {
            out.push_str(&format!(
                "  warn {} — {}\n",
                gap.scenario_id.as_str(),
                gap.detail()
            ));
        }
    }
    out
}

fn format_gate_report(report: &GateReport) -> String {
    if report.is_clean() {
        return "canon gate check: clean (0 violations)\n".to_string();
    }
    let mut out = format!(
        "canon gate check: {} violation(s)\n",
        report.violations.len()
    );
    for class_str in FAILURE_CLASSES {
        let class = FailureClass::from_str_exact(class_str)
            .expect("FAILURE_CLASSES round-trips to FailureClass");
        let lines: Vec<String> = report
            .by_class(class)
            .map(canon_gate::Violation::line)
            .collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{class_str} ({}):\n", lines.len()));
        for line in lines {
            out.push_str("  ");
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// The plan source that owns `task_id`'s document: the winning
/// dialect's write-back, the document itself, and THAT source's root —
/// the typed-atoms file is resolved against the same root, never a
/// neighbouring source's. `document_path` lies under `source_root`,
/// which for a named commit is a copy that ends with this value.
pub(crate) struct LocatedTask {
    pub write_back: &'static dyn PlanWriteBack,
    pub document_path: PathBuf,
    pub source_root: crate::plans::ReadRoot,
}

/// Resolve `task_id`'s plan document across the configured sources,
/// first-hit-wins (module doc). Extracted out of [`run_task`]'s body by
/// s42 (`close-the-open-loops`) so `canon evidence add`'s typed-contract
/// pre-flight ([`typed_evidence_contract_for_task`]) predicts the flip
/// against the SAME resolution the flip itself performs — a second copy
/// could pick a different source's typed-atoms file and pre-approve a
/// record this function's caller then refuses.
///
/// `Err` carries the operator-facing message ALREADY formed, including
/// the sources consulted, minus the `canon tasks done: ` prefix: every
/// location failure is a usage failure (exit `2`) for the flip, so the
/// caller needs no further discrimination between them.
fn locate_task(repo: &Path, task_id: &TaskId) -> Result<LocatedTask, LocateFailure> {
    let sources = crate::plans::load_plan_sources_from_config(&repo.join("canon.yaml"), repo)
        .map_err(|plans_err| match plans_err.cli_error() {
            Some(error) => LocateFailure::Corpus(error),
            None => LocateFailure::NotFound(plans_err.to_string()),
        })?;
    if sources.is_empty() {
        // Distinct from "consulted N sources, none held it": this repo
        // has no `.canon/changes/` and names no external plan in
        // `plans.sources` (an absent `plans:` key names none either, #178),
        // so there is no plan corpus for ANY task id to live in — the same
        // refusal `crate::dispatch::DispatchError::NoPlanSources` makes for `--task`.
        return Err(LocateFailure::NotFound(format!(
            "this repo configures no plan sources (no `{}` and no `plans.sources` entries in canon.yaml), so no plan document exists for {task_id} to live in — write the change with `canon changes create`, or list your external plans under `plans.sources`{}",
            canon_model::paths::CHANGES_DIR,
            crate::served::within("canon.yaml")
        )));
    }
    let mut consulted: Vec<String> = Vec::new();
    for src in &sources {
        consulted.push(format!("{} @ {}", src.dialect(), src.root().display()));
        let Some(entry) = src.entry() else {
            return Err(LocateFailure::NotFound(format!(
                "`{}` is not a registered plan dialect",
                src.dialect()
            )));
        };
        // A dialect that registered no write-back capability at all
        // cannot own a flip — skip it for location (a later source may
        // still hold the task); it stays in `consulted` for the loud
        // not-found message.
        let Some(write_back) = entry.write_back else {
            continue;
        };
        let Some(source_root) = src.read_root(repo) else {
            continue;
        };
        if let Some(location) = write_back.locate_task(source_root.path(), task_id) {
            return Ok(LocatedTask {
                write_back,
                document_path: location.document_path,
                source_root,
            });
        }
    }
    // On a server the sources are folders of its own.
    let consulted = if crate::served::served() {
        String::new()
    } else {
        format!(" (consulted: {})", consulted.join("; "))
    };
    Err(LocateFailure::NotFound(format!(
        "no plan source locates {task_id}{consulted}"
    )))
}

/// Why [`locate_task`] found no task: the plan corpus could not be read (canon.yaml, answered with its own refusal: `PLAN_CORPUS_UNAVAILABLE`,
/// `CONFIG_DENIED` or `CONFIG_INVALID`), or it was read and does not hold the task (`TASK_NOT_FOUND`).
enum LocateFailure {
    Corpus(CliError),
    NotFound(String),
}

/// `canon tasks done`: the task row flipped, or already done.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TaskDoneReport<'a> {
    pub task_id: &'a str,
    /// False when the row was already `[x]`.
    pub flipped: bool,
    /// The task document written; absent when nothing was flipped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
}

impl crate::reports::Report for TaskDoneReport<'_> {}

/// The clap parser of `tasks done <n> --parent <change>`: the task's number in its plan, digits with `.` between levels (`3`, `3.1`); the change is
/// `--parent`, so a `<change>#<n>` id is refused here.
pub fn parse_task_number(s: &str) -> Result<String, String> {
    if !s.is_empty()
        && s.split('.')
            .all(|level| !level.is_empty() && level.bytes().all(|b| b.is_ascii_digit()))
    {
        Ok(s.to_string())
    } else {
        Err(
            "not a task number (`3`, `3.1`): give the number as the id and the change as --parent"
                .to_string(),
        )
    }
}

/// `canon tasks done <n> --parent <change> [--repo]` (task 3.2's CLI wiring, extended
/// by S10 part2 task 4.4, made dialect-agnostic by s35 `gate-plan-
/// dialect-seam`): resolves the task's plan document via the configured
/// plan sources' [`PlanWriteBack::locate_task`] (first hit wins: canon's own
/// `.canon/changes/`, then `plans.sources` — module doc), reads
/// the evidence records bound to the task, runs the pure dialect-free
/// `canon_gate::gate_task` decision, and delegates the file mutation to
/// the winning dialect's [`PlanWriteBack::flip_task`]. The row-state
/// facts (already-`[x]`, no-such-row) come from `flip_task`, never from
/// the evidence decision — so an already-done row is a success no-op and
/// a missing row is a gate-red "no matching row" regardless of what the
/// evidence says (the pre-s35 precedence, preserved).
pub fn run_task(repo: &Path, task_id_str: &str, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let task_id = match TaskId::parse(task_id_str) {
        Ok(t) => t,
        Err(e) => {
            return crate::cli_error::refused(
                "INPUT_INVALID",
                format!("the task does not match the grammar `{}`", e.grammar),
            )
            .reason("INVALID_VALUE")
            .hint(atip::Hint::text(
                "`canon schema tasks.done` lists the accepted arguments and their forms",
            ))
            .field("/id")
            .emit("canon tasks done", json);
        }
    };

    // Resolve + locate the task's plan document across the configured
    // sources, first-hit-wins ([`locate_task`], module doc). `located`
    // carries the winning dialect's write-back, its document path, and
    // that source's root (the typed-atoms file is resolved from the
    // SAME source).
    let LocatedTask {
        write_back,
        document_path,
        source_root,
    } = match locate_task(&repo, &task_id) {
        Ok(located) => located,
        Err(LocateFailure::Corpus(error)) => return error.emit("canon tasks done", json),
        Err(LocateFailure::NotFound(e)) => {
            let hint = if crate::served::served() {
                format!("task ids look like <change_id>#<n>; `canon files get tasks.md --parent {}` reads the change's task list", task_id.change_id().as_str())
            } else {
                "task ids look like <change_id>#<n>; open the change's plan document to find the right number".to_string()
            };
            return crate::cli_error::refused("TASK_NOT_FOUND", e)
                .hint(atip::Hint::text(hint))
                .emit("canon tasks done", json);
        }
    };

    let document = match std::fs::read_to_string(&document_path) {
        Ok(d) => d,
        Err(e) => {
            let code = crate::read_cause::plan_corpus_code(&e);
            return crate::cli_error::refused(
                code,
                format!("cannot read {}: {e}", document_path.display()),
            )
            .hint(atip::Hint::text(crate::served::operators(
                "make the plan document a readable text file, then run the command again",
            )))
            .emit("canon tasks done", json);
        }
    };

    let ctx = match checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(e) => {
            return e.emit("canon tasks done", json);
        }
    };
    // The row counts every record bound to the task and scans every note it carries, so this is a history read: the
    // ledger's records and the archive's, of this task alone.
    let raw_records = match task_records(&repo, &ctx.ledger_root, &task_id) {
        Ok(records) => records,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string()).emit("canon tasks done", json);
        }
    };

    // D4 (S10 part2): the winning dialect's typed-atoms file for this
    // change, if the dialect has one AND it carries an atom for
    // `task_id`, narrows BOTH the evidence slice AND its `EvidenceNote`
    // companions to exactly the raw records whose own `evidence.kind`/
    // `ref` companion matches the compiled task's declared kind/ref
    // (`typed_path_evidence`'s own doc). No atom at all: unchanged free
    // path, every non-`Divergent` record for `task_id` regardless of
    // kind supplies BOTH the evidence and the notes.
    let typed_atoms_path = write_back.typed_atoms_path(source_root.path(), &task_id.change_id());
    let (evidence, notes) = match typed_atom_for_task(typed_atoms_path.as_deref(), &task_id) {
        Ok(Some(atom)) => match typed_path_evidence(&repo, &atom, &raw_records, &task_id) {
            Ok(pair) => pair,
            Err(e) => {
                return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
            }
        },
        Ok(None) => {
            let notes = match notes_of(raw_records.iter().map(AsRef::as_ref), &task_id) {
                Ok(n) => n,
                Err(e) => {
                    return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
                }
            };
            // an audit record is not evidence of a task
            let (mut evidence, _violations) = validate_evidence_batch(&raw_records);
            evidence.retain(|record| !record.is_audit());
            (evidence, notes)
        }
        Err(e) => {
            return crate::cli_error::refused("TYPED_ATOMS_INVALID", e).hint(atip::Hint::text("fix the typed evidence atom in the plan task (the message names it), then run the command again")).emit("canon tasks done", json);
        }
    };

    // Pure, dialect-free evidence decision (canon-gate).
    let decision = gate_task(&task_id, &evidence, &notes);
    // Advisory mode (0.62): a task with no evidence is flipped and its line says so; a fabricated note is not a missing step.
    let mut tolerance = crate::advisory::Tolerance::of(&repo);
    let decision = match decision {
        TaskFlipDecision::Blocked { violations }
            if violations.iter().all(canon_gate::Violation::is_process)
                && notes
                    .iter()
                    .all(|note| canon_gate::scan_fake_markers(note).is_empty()) =>
        {
            match tolerance.allow(task_refusal(&violations), task_id.as_str()) {
                Ok(()) => TaskFlipDecision::Approved {
                    evidence_note: format!(
                        "advisory mode until {}: no passing evidence",
                        tolerance.on().map_or_default(|on| on.until.to_string())
                    ),
                },
                Err(_) => TaskFlipDecision::Blocked { violations },
            }
        }
        other => other,
    };
    let approved_note = match &decision {
        TaskFlipDecision::Approved { evidence_note } => Some(evidence_note.clone()),
        TaskFlipDecision::Blocked { .. } => None,
    };

    // Delegate the document mutation to the winning dialect. A Blocked
    // decision passes an empty note; `flip_task` still establishes
    // row-presence/state so a missing/already-done row is reported
    // correctly regardless of the evidence verdict — its mutated
    // document is DISCARDED in the Blocked branch below, never written.
    let flip = match write_back.flip_task(
        &document,
        &task_id,
        approved_note.as_deref().unwrap_or(""),
    ) {
        Ok(o) => o,
        Err(e @ WriteBackError::RowNotFound(_)) => {
            return crate::cli_error::failed("PLAN_DOCUMENT_INVALID", e.to_string()).hint(atip::Hint::text(crate::served::or(
                "check that the task number exists in the plan document; `canon ingest-plans` re-reads the plans",
                "check that the task number exists in the plan document (`canon files get tasks.md --parent <change>` reads a change's)",
            ))).emit("canon tasks done", json);
        }
        // Gate-red, not usage (the variant's own doc): the offending
        // text came from an already-COMMITTED ledger record's approved
        // note, so it is evidence that cannot support a flip — the same
        // grade `fabricated-evidence` and `unevidenced-flip` get. s42
        // (`close-the-open-loops`) review: `canon evidence add` refuses a
        // line separator at authoring time, and this arm is why a record
        // authored some other way still cannot forge a second checked
        // row.
        Err(e @ WriteBackError::MultiLineEvidenceNote { .. }) => {
            return crate::cli_error::failed("TASK_EVIDENCE_INVALID", e.to_string()).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")).emit("canon tasks done", json);
        }
        Err(e @ WriteBackError::Unsupported { .. }) => {
            return crate::cli_error::refused("TASK_UNSUPPORTED", e.to_string()).hint(atip::Hint::text("use a form the command supports (`canon schema tasks.done` lists the arguments)")).emit("canon tasks done", json);
        }
    };

    if !flip.flipped {
        // Row already `[x]` — idempotent no-op, regardless of the
        // evidence decision (fail-open only for an ALREADY-satisfied
        // row, never a fresh flip).
        crate::say!(
            json,
            "canon tasks done: {task_id} already done (unchanged; nothing written)"
        );
        crate::json_out::mark_unchanged();
        if json {
            crate::json_out::data(
                "tasks done",
                &TaskDoneReport {
                    task_id: task_id.as_str(),
                    flipped: false,
                    document: None,
                },
            );
        }
        return 0;
    }

    match decision {
        TaskFlipDecision::Approved { .. } => {
            if let Some(code) =
                crate::write_mode::refuse_unwritable(&[&document_path], "canon tasks done", json)
            {
                return code;
            }
            if let Err(e) = std::fs::write(&document_path, &flip.document) {
                return crate::cli_error::refused("WRITE_FAILED", format!("failed to write {}: {e}", document_path.display())).hint(atip::Hint::text(crate::served::operators("check that the path is writable and the disk has room, then run the command again"))).emit("canon tasks done", json);
            }
            crate::say!(
                json,
                "canon tasks done: {task_id} flipped — {}",
                crate::write_mode::DIRECT
            );
            tolerance.say("canon tasks done");
            if let Some(warning) = canon_command_proof_warning(&task_id, &raw_records) {
                crate::warn_err!("TASK_PROOF_IS_CANON_COMMAND", "{warning}");
            }
            refresh_task_status(&repo, &task_id.change_id());
            let change = crate::next::Scope::ChangeAlone(task_id.change_id().as_str().to_string());
            crate::next::finish(
                &repo,
                "tasks done",
                &change,
                false,
                json,
                &TaskDoneReport {
                    task_id: task_id.as_str(),
                    flipped: true,
                    document: Some(document_path.display().to_string()),
                },
            );
            0
        }
        TaskFlipDecision::Blocked { violations } => {
            task_refusal(&violations).emit("canon tasks done", json)
        }
    }
}

/// The refusal of a flip the evidence does not support.
fn task_refusal(violations: &[canon_gate::Violation]) -> CliError {
    let lines = violations
        .iter()
        .map(canon_gate::Violation::line)
        .collect::<Vec<_>>()
        .join("\n");
    crate::cli_error::failed("TASK_EVIDENCE_REQUIRED", lines).hint(atip::Hint::text("record the missing evidence with `canon evidence add --task <id> ...`, then run `canon tasks done` again"))
}

/// The warning `canon tasks done` prints, without refusing, when a task
/// flips on evidence that cannot prove it (0.15 D6, dogfood eval 2
/// G13): none of the task's evidence records binds a file, and one of
/// them cites a canon command (`--ref "canon gate check"`) as its proof.
/// A canon command reports on canon's own records, so citing one makes
/// the task's evidence circular; the artifact or report that shows the
/// tasks done is what belongs bound. Read from the raw records, where
/// `evidence.ref` and `attachments` live.
fn canon_command_proof_warning(
    task_id: &TaskId,
    task_records: &[Arc<RawRecord>],
) -> Option<String> {
    let binds_a_file = task_records.iter().any(|raw| {
        raw.0
            .get("attachments")
            .and_then(|v| v.as_array())
            .is_some_and(|files| !files.is_empty())
    });
    if binds_a_file {
        return None;
    }
    let canon_ref = task_records.iter().find_map(|raw| {
        raw.0
            .get("evidence")
            .and_then(|e| e.get("ref"))
            .and_then(|r| r.as_str())
            .filter(|r| r.starts_with("canon "))
    })?;
    Some(format!(
        "canon tasks done: warning — {task_id}'s evidence binds no file, and its --ref is a canon command (`{canon_ref}`), which reports on canon's own records rather than proving the task; bind the artifact or report that proves it: canon evidence add --task {task_id} --artifact <path> (or --report <format>:<path>)"
    ))
}

/// Re-import the change that owns a just-flipped row (0.14 D5, dogfood
/// F14), so the record store's `Task` status agrees with the checkbox
/// and `canon query --kind task` matches the plan document. Only that
/// change is read ([`crate::plans::refresh_change`]), never the whole
/// plan source: a source rooted at a JS repository root used to cost
/// ~10 s per flip (0.14 acceptance rerun G1). The new `Task` version
/// carries the document's fresh mtime, so it supersedes the open one in
/// every folded read, and the change keeps its adopted subject. A repo
/// that routes no tier for tasks has nothing to disagree with, so an
/// unwritten task is silent. The flip itself already succeeded; a
/// failure here is reported, never turned into a failed flip.
fn refresh_task_status(repo: &Path, change_id: &ChangeId) {
    match crate::plans::refresh_change(repo, change_id) {
        Ok(refresh) if refresh.changes_parsed > 0 && refresh.malformed == 0 => {}
        Ok(_) => crate::warn_err!("TASK_REIMPORT_INCOMPLETE", "canon tasks done: WARN the change `{}` did not re-import cleanly; {}", change_id.as_str(), crate::served::or("run `canon ingest-plans` to see why", "whoever runs the server reads why")),
        Err(e) => crate::warn_err!("TASK_STATUS_NOT_REFRESHED", "canon tasks done: WARN the task status record was not refreshed ({e}); {} so `canon query --kind task` matches the plan", crate::served::or("run `canon ingest-plans`", "whoever runs the server re-imports the change")),
    }
}

/// Build the [`EvidenceNote`] companions carried by `records` (S10 part2
/// fix, `ReviewS10Part2` finding): a note and the evidence it may pair
/// with inside `canon_gate::gate_task` MUST be derived from the exact
/// SAME raw-record set a caller already narrowed to — the free path's
/// every-record-sharing-`task_id` set, or [`typed_path_evidence`]'s own
/// kind/ref-narrowed set — so a record a caller's filter already
/// excluded (stale, wrong kind, whatever the filter was) can never
/// still slip its `evidence_note` companion into the notes `gate_task`
/// pairs against the narrowed evidence slice.
///
/// Returned oldest first by each record's own `at` (0.14 D5): `gate_task`
/// reads the LAST note as the task's latest summary, and a tier read is
/// in path order, not time order.
fn notes_of<'a>(
    records: impl IntoIterator<Item = &'a RawRecord>,
    task_id: &TaskId,
) -> Result<Vec<EvidenceNote>, String> {
    let mut notes = Vec::new();
    for raw in records {
        match evidence_note_of(&raw.0, task_id) {
            Some(Ok(note)) => {
                let at = raw
                    .0
                    .get("at")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<chrono::DateTime<Utc>>().ok());
                notes.push((at, note));
            }
            Some(Err(e)) => {
                return Err(format!("{task_id}'s `evidence_note` companion is present but unparseable ({e}) — never silently treated as absent"));
            }
            None => {}
        }
    }
    notes.sort_by_key(|(at, _)| *at);
    Ok(notes.into_iter().map(|(_, note)| note).collect())
}

/// The evidence records bound to `task_id`, the ledger's and then the archive's: the only ones its row counts. Of the
/// ledger the records its change turns on are read, of the archive only a line that names the task is parsed (#374).
fn task_records(
    repo: &Path,
    ledger: &Path,
    task_id: &TaskId,
) -> Result<Vec<Arc<RawRecord>>, canon_store::tier::StoreError> {
    let bound = |raw: &Arc<RawRecord>| {
        raw.0.get("task_id").and_then(|v| v.as_str()) == Some(task_id.as_str())
    };
    let scope = crate::record_scope::Scope::of(repo, ledger, &task_id.change_id());
    let mut found: Vec<Arc<RawRecord>> = scope
        .records
        .ledger(RecordKind::Evidence)?
        .records
        .iter()
        .filter(|raw| bound(raw))
        .cloned()
        .collect();
    let named = canon_store::evidence_files::FieldText::new("task_id");
    let (archived, _violations) = GitTier::new(ledger)
        .evidence_with(&|line| named.values(line).any(|id| id == task_id.as_str()))?;
    found.extend(archived.into_iter().map(|(_, raw)| raw).filter(bound));
    Ok(found)
}

/// Look up `task_id` in the typed-atoms file the winning dialect
/// resolved (`PlanWriteBack::typed_atoms_path`, s35), if any. `path`
/// `None` = the dialect has no typed-vocabulary convention at all;
/// `Ok(None)` additionally covers "no such file" (this change has not
/// opted into the typed vocabulary) and "file exists but no atom carries
/// this `id`" — all three fall through to the untyped free path
/// identically (module doc). `Err` is reserved for a PRESENT file that
/// fails to PARSE — a real authoring mistake, reported as a usage/infra
/// failure (exit `2`), never silently treated as "no typed atom".
fn typed_atom_for_task(
    path: Option<&Path>,
    task_id: &TaskId,
) -> Result<Option<canon_vocab::AtomRecord>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(None);
    };
    let atoms = canon_vocab::atom::parse_atoms_file(&text)
        .map_err(|e| format!("{} is not a valid typed-atoms file: {e}", path.display()))?;
    Ok(atoms.into_iter().find(|a| a.id == task_id.as_str()))
}

/// The `{kind, ref}` pair a task's TYPED atom declares its evidence must
/// carry — the gate's narrowing key on the typed path
/// ([`typed_path_evidence`]) and, since s42 (`close-the-open-loops`),
/// the contract `canon evidence add` checks `--kind`/`--ref` against
/// before it stages anything. Named fields, not the `(String, String)`
/// tuple this used to be threaded around as: both halves are strings,
/// so a swap would compile and silently narrow the evidence slice to
/// nothing.
pub(crate) struct TypedEvidenceContract {
    pub kind: String,
    pub evidence_ref: String,
}

/// Why [`typed_evidence_contract_for_task`] could not decide, split by
/// the exit code [`run_task`] itself grades the SAME condition with
/// (module doc's exit-code contract) — so `canon evidence add` reports
/// the identical verdict two commands earlier instead of inventing its
/// own grading for a condition the gate already classifies.
#[derive(Debug, thiserror::Error)]
pub(crate) enum TypedContractError {
    /// A PRESENT typed-atoms file that fails to PARSE: an authoring
    /// mistake in the plan corpus, not in the record being staged —
    /// usage/infra, exit `2`, exactly as [`typed_atom_for_task`]'s own
    /// doc specifies.
    #[error("{0}")]
    Corpus(String),
    /// The atom parsed but fails vocabulary validation (e.g. an
    /// `evidence.kind` outside the policy-derived domain), or compiled
    /// with no `evidence` to gate against at all: gate-red `1`, the
    /// same grade [`run_task`] gives a `typed_path_evidence` failure.
    #[error("{0}")]
    Invalid(String),
}

impl TypedContractError {
    /// The shared error contract for this failure (0.20 D3): a corpus
    /// problem is a fixable invocation fault (exit `2`), a vocabulary
    /// failure is gate-red (exit `1`) — the grades [`run_task`] gives the
    /// same two conditions.
    pub(crate) fn to_cli_error(&self) -> CliError {
        match self {
            Self::Corpus(message) => crate::cli_error::refused("TYPED_ATOMS_INVALID", message.as_str()).hint(atip::Hint::text("fix the typed evidence atom in the plan task (the message names it), then run the command again")),
            Self::Invalid(message) => crate::cli_error::failed("TASK_EVIDENCE_INVALID", message.as_str()).hint(atip::Hint::text("fix the evidence row under the task in its plan document (the message names it), or re-record it with `canon evidence add`")),
        }
    }
}

/// Compile `atom` against a FRESH vocabulary snapshot (module doc —
/// never the authoring-time snapshot) and read the `{kind, ref}` it
/// declares. Split out of [`typed_path_evidence`] by s42
/// (`close-the-open-loops`) so `canon evidence add` reads the contract
/// through the same compile, never a second raw read of the atom's
/// `attrs`: the compile is what VALIDATES the declared kind against the
/// policy-derived domain, so a reader that skipped it would happily
/// pre-approve a record against an atom the gate itself rejects.
fn typed_evidence_contract(
    repo: &Path,
    atom: &canon_vocab::AtomRecord,
) -> Result<TypedEvidenceContract, String> {
    let (snapshot, _resolve_diags) = canon_vocab::resolve_snapshot(repo, None);
    // A record canon itself originates on the fly, purely to extract the
    // atom's own validated `evidence.kind`/`ref` — never an agent-authored
    // record, so `Actor::new_unattributed` (never a `RoleId` needing an
    // infallible-by-construction parse). This `Utc::now()` stamps only the
    // throwaway envelope's `at`; it is NOT the gate clock (that is the single
    // dispatch-boundary `now` threaded on `GateContext`) and never enters a
    // verdict — `compile_task` reads the atom's evidence, not this `at`.
    let envelope = Envelope::current(
        RecordKind::Task,
        Utc::now(),
        Actor::new_unattributed("canon-gate"),
    );
    let task = canon_vocab::compile_task(atom, &snapshot, envelope).map_err(|diags| {
        let rendered = diags
            .iter()
            .map(|d| format!("{}: {} ({})", d.code, d.message, d.subject))
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "typed task atom `{}` failed vocabulary validation: {rendered}",
            atom.id
        )
    })?;

    let Some((kind, evidence_ref)) = task_evidence_kind_ref(&task) else {
        return Err(format!(
            "typed task atom `{}` compiled with no `evidence.kind`/`ref` to gate against",
            atom.id
        ));
    };
    Ok(TypedEvidenceContract { kind, evidence_ref })
}

/// Whatever typed evidence contract binds `task_id`, resolved exactly as
/// [`run_task`] will resolve it at flip time — s42
/// (`close-the-open-loops`) task 4.2's half of the loop: a record that
/// stages cleanly but that the gate then refuses is a worse outcome than
/// no authoring command at all, and a `--kind`/`--ref` disagreeing with
/// the task's atom is the ONE way an authored record can be narrowed
/// out of [`typed_path_evidence`]'s matched set and reported back as a
/// bare `unevidenced-flip` with no hint of why.
///
/// `Ok(None)` is the free path — the gate accepts any non-`Divergent`
/// record for `task_id` regardless of kind, so there is no contract to
/// enforce. It covers all four fall-through cases [`run_task`] itself
/// treats identically (the winning dialect has no typed-vocabulary
/// convention, the change never opted in, the file carries no atom for
/// this id) plus one more: no source LOCATES the task under the gate's
/// resolution. That last collapses into `None` rather than an error
/// because `canon evidence add` reaches here only after
/// `crate::dispatch::validate_task_binding` has already proved the
/// configured corpus both parses and carries the task — what remains is
/// a dialect whose write-back cannot locate a document, and such a
/// dialect has no typed-atoms file to declare a contract in either.
pub(crate) fn typed_evidence_contract_for_task(
    repo: &Path,
    task_id: &TaskId,
) -> Result<Option<TypedEvidenceContract>, TypedContractError> {
    let Ok(located) = locate_task(repo, task_id) else {
        return Ok(None);
    };
    let atoms_path = located
        .write_back
        .typed_atoms_path(located.source_root.path(), &task_id.change_id());
    let Some(atom) =
        typed_atom_for_task(atoms_path.as_deref(), task_id).map_err(TypedContractError::Corpus)?
    else {
        return Ok(None);
    };
    typed_evidence_contract(repo, &atom)
        .map(Some)
        .map_err(TypedContractError::Invalid)
}

/// D4's typed-evidence path proper: read the atom's declared
/// `{kind, ref}` contract ([`typed_evidence_contract`] — an atom that
/// fails vocabulary validation, e.g. an `evidence.kind` outside the
/// policy-derived domain, yields `Err` there, never a contract), then
/// narrow `raw_records` to exactly the ones whose own
/// `evidence: {kind, ref}` companion ([`raw_evidence_kind_ref`]) matches
/// it — and build BOTH the returned `EvidenceRecord`s AND their
/// `EvidenceNote` companions from that SAME matched set ([`notes_of`]),
/// never from every raw record sharing `task_id` (S10 part2 fix,
/// `ReviewS10Part2` finding: the old shape let a stale/wrong-kind
/// record's note pair with a narrowed evidence slice it never matched
/// into, or block a valid typed flip).
fn typed_path_evidence(
    repo: &Path,
    atom: &canon_vocab::AtomRecord,
    task_records: &[Arc<RawRecord>],
    task_id: &TaskId,
) -> Result<(Vec<canon_model::EvidenceRecord>, Vec<EvidenceNote>), String> {
    let contract = typed_evidence_contract(repo, atom)?;
    // Built ONCE, outside the filter: the pair is the same for every
    // candidate, so cloning it per raw record would allocate twice per
    // ledger row to answer one equality.
    let expected = (contract.kind, contract.evidence_ref);

    let matching: Vec<&RawRecord> = task_records
        .iter()
        .map(AsRef::as_ref)
        .filter(|raw| raw_evidence_kind_ref(&raw.0).as_ref() == Some(&expected))
        .collect();

    let (records, _violations) = validate_evidence_batch(&matching);
    let notes = notes_of(matching.iter().copied(), task_id)?;
    Ok((records, notes))
}

/// Extract `{kind, ref}` off a `compile_task`-produced [`canon_model::Task`]'s
/// `evidence_note` — `compile_task` canonically JSON-encodes the atom's
/// FULL, checker-validated `attrs` map there (`canon_vocab::compile`
/// module doc), so this is a plain JSON navigation, never a second
/// vocabulary parse.
fn task_evidence_kind_ref(task: &canon_model::Task) -> Option<(String, String)> {
    let attrs: serde_json::Value = serde_json::from_str(task.evidence_note.as_deref()?).ok()?;
    let evidence = attrs.get("evidence")?;
    Some((
        evidence.get("kind")?.as_str()?.to_string(),
        evidence.get("ref")?.as_str()?.to_string(),
    ))
}

/// D4's companion convention: an `EvidenceRecord` authored for the typed
/// path carries an extra top-level `evidence: {kind, ref}` key in its raw
/// ledger JSON, mirroring the atom's own `evidence` attr shape 1:1 —
/// silently dropped by [`canon_model::EvidenceRecord`]'s own strict
/// `Deserialize` (no `deny_unknown_fields`), exactly the established
/// "re-read the raw ledger JSON for a companion key" pattern `canon_gate::
/// markers::evidence_note_of`/`trust_ladder`/`evidence_sha` already use
/// (module doc).
fn raw_evidence_kind_ref(raw: &serde_json::Value) -> Option<(String, String)> {
    let evidence = raw.get("evidence")?;
    Some((
        evidence.get("kind")?.as_str()?.to_string(),
        evidence.get("ref")?.as_str()?.to_string(),
    ))
}

/// The staging [`GitTier`] root `canon evidence add` writes to and
/// [`run_promote`] drains: `<ledger_root>/_staging`, a SIBLING of the
/// committed `kind=<k>/` tree — a committed read walks
/// `<ledger_root>/kind=evidence/`, so a staged record is
/// invisible to `canon tasks done`/`canon gate check` until promotion
/// (the same sibling-directory arrangement `canon_gate::
/// divergence_staging_dir`'s `_staging_divergence` already uses).
///
/// One function since s42 (`close-the-open-loops`) gave the directory
/// its first writer: the author and the promoter disagreeing by one
/// path literal would strand every staged record silently, with both
/// commands reporting success.
pub(crate) fn evidence_staging_dir(ledger_root: &Path) -> PathBuf {
    ledger_root.join("_staging")
}

/// One staged record `canon gate promote` committed or recovered.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromotedEntry {
    pub kind: &'static str,
    pub label: String,
    /// The ledger path it landed at.
    pub target: String,
}

/// One staged record `canon gate promote` refused.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefusedEntry {
    pub class: &'static str,
    pub subject: String,
    pub message: String,
}

/// `canon gate promote`: what left staging. A refusal (`PROMOTION_INVALID`, exit 2) carries no `data`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GatePromoteReport {
    pub dry_run: bool,
    pub promoted: Vec<PromotedEntry>,
    pub recovered: Vec<PromotedEntry>,
    pub refused: Vec<RefusedEntry>,
}

impl crate::reports::Report for GatePromoteReport {}

/// Whether `dir` holds a file at any depth (an absent directory holds none).
fn holds_a_file(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            if entry.path().is_dir() {
                holds_a_file(&entry.path())
            } else {
                true
            }
        })
    })
}

/// `canon gate promote [--repo] [--dry-run]` (task 2.2/2.3's CLI wiring;
/// s43 extends it to every kind in `canon_gate::STAGED_KINDS`):
/// `_staging/` → committed, with a monotonic per-(role, surface)
/// `run_seq` for the one kind that needs one.
///
/// Safe to retry after an interrupted run: `canon_gate::promote` is
/// idempotent per staged candidate (its own recovery section), so a
/// re-run drains a candidate whose record already landed instead of
/// committing it twice, and still exits `0`.
pub fn run_promote(repo: &Path, kind: Option<RecordKind>, dry_run: bool, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    if !dry_run {
        match crate::op_journal::reconcile_ops(&repo) {
            Ok(summary) => {
                for warning in summary.warnings {
                    crate::human_err!("canon gate promote: warning: {warning}");
                }
            }
            Err(err) => {
                return err.into_cli_error().emit("canon gate promote", json);
            }
        }
    }
    let ctx = match checked_ctx(&repo) {
        Ok(ctx) => ctx,
        Err(e) => {
            return e.emit("canon gate promote", json);
        }
    };
    let staging_dir = evidence_staging_dir(&ctx.ledger_root);
    if !dry_run && holds_a_file(&staging_dir) {
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[staging_dir.as_path(), ctx.ledger_root.as_path()],
            "canon gate promote",
            json,
        ) {
            return code;
        }
    }
    let staging = GitTier::new(evidence_staging_dir(&ctx.ledger_root));
    let committed = GitTier::new(ctx.ledger_root);
    let drain = |dry_run: bool| match kind {
        Some(kind) => canon_gate::promote_only(kind, &staging, &committed, dry_run),
        None => gate_promote(&staging, &committed, dry_run),
    };
    // The gate judges every staged record before the first is promoted: one refused makes the whole run a refusal that wrote nothing
    // (spec 8.3, 11.2), and the records stay staged.
    if !dry_run {
        if let Ok(preview) = drain(true) {
            if !preview.refused.is_empty() {
                crate::say_raw!(json, "{}", format_candidate_lines(&preview, true));
                return refused_promotion(&preview.refused).emit("canon gate promote", json);
            }
        }
    }
    let promoted = drain(dry_run);
    match promoted {
        Ok(report) => {
            crate::say_raw!(json, "{}", format_promote_report(&report, dry_run));
            let data = promote_report(&report, dry_run);
            if report.is_clean() && report.promoted.is_empty() && report.recovered.is_empty() {
                crate::json_out::mark_unchanged();
            }
            if report.is_clean() {
                if dry_run {
                    if json {
                        crate::json_out::data("gate promote", &data);
                    }
                } else {
                    crate::next::finish(&repo, "gate promote", &crate::next::Scope::Repo, false, json, &data);
                }
                0
            } else {
                refused_promotion(&report.refused).emit("canon gate promote", json)
            }
        }
        Err(e) => {
            crate::cli_error::refused("PROMOTION_FAILED", e.to_string()).hint(atip::Hint::text("the records stay staged; fix the cause the message names, then run `canon gate promote`")).emit("canon gate promote", json)
        }
    }
}

/// The refusal of a promotion the gate refused: exit 2, the first record's code, and an entry of `error.details` for each record when
/// there are several (`atip.codeexit.03`). No `data`: the refusals are the answer.
pub(crate) fn refused_promotion(refused: &[canon_gate::promote::Refused]) -> CliError {
    let mut causes: Vec<crate::gate_refusal::Cause> = refused
        .iter()
        .map(|r| {
            let msg = format!("{}: {}", r.violation.subject, r.violation.detail);
            let corrupt_reason = crate::cli_error::record_corrupt_reason(&r.violation.detail);
            if r.violation.class == canon_gate::FailureClass::RecordMalformed
                || corrupt_reason.is_some()
            {
                crate::gate_refusal::Cause {
                    code: "RECORD_CORRUPT",
                    reason: corrupt_reason,
                    message: msg,
                }
            } else {
                crate::gate_refusal::Cause::new(crate::gate_refusal::PROMOTION_CODE, msg)
            }
        })
        .collect();
    if causes.is_empty() {
        causes.push(crate::gate_refusal::Cause::new(
            "PROMOTION_INVALID",
            "promotion landed nothing".to_string(),
        ));
    }
    crate::gate_refusal::refusal(causes, "the records stay staged: fix each one the error names (or re-add it), then run `canon gate promote` again")
}

/// The `--json` data for one [`PromoteReport`].
pub(crate) fn promote_report(report: &PromoteReport, dry_run: bool) -> GatePromoteReport {
    let landed = |list: &[Promoted]| -> Vec<PromotedEntry> {
        list.iter()
            .map(|p| PromotedEntry {
                kind: p.kind.as_str(),
                label: p.label(),
                target: p.target.display().to_string(),
            })
            .collect()
    };
    GatePromoteReport {
        dry_run,
        promoted: landed(&report.promoted),
        recovered: landed(&report.recovered),
        refused: report
            .refused
            .iter()
            .map(|r| RefusedEntry {
                class: r.violation.class.as_str(),
                subject: r.violation.subject.clone(),
                message: r.violation.detail.clone(),
            })
            .collect(),
    }
}

/// Where a staged write ended up once its command decided whether to
/// promote ([`crate::write_mode::should_promote`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StagedOutcome {
    /// Not asked to promote: the record waits in staging.
    Staged,
    /// Promoted in this run: the record left staging for the ledger, at
    /// `target` (relative to the ledger root, like the staged location).
    Promoted { target: String },
    /// Promotion ran and refused this record (or failed): it is still
    /// staged, and the printed report says why.
    Refused,
}

impl StagedOutcome {
    /// The success-line suffix ([`crate::write_mode`]).
    pub(crate) fn suffix(&self) -> &'static str {
        match self {
            Self::Promoted { .. } => crate::write_mode::PROMOTED,
            Self::Staged | Self::Refused => crate::write_mode::STAGED_FOR_GATE_PROMOTE,
        }
    }

    /// What the success line says landed where: the committed record
    /// once promoted, otherwise the staged one at `staged`. One path
    /// either way, so the line never names a staged file that promotion
    /// already moved (dogfood eval 3 H2).
    pub(crate) fn landed(&self, staged: &str) -> String {
        match self {
            Self::Promoted { target } => crate::served::wrote(target),
            Self::Staged | Self::Refused if crate::served::served() => {
                "staged the record".to_string()
            }
            Self::Staged | Self::Refused => format!("staged {staged}"),
        }
    }

    /// The `--json` record of where the write landed: `staged` is the staged
    /// location, `committed` the ledger path once promoted (`null` otherwise).
    pub(crate) fn landing(&self, staged: &str) -> crate::retry::Landing {
        let committed = match self {
            Self::Promoted { target } => Some(target.clone()),
            Self::Staged | Self::Refused => None,
        };
        crate::retry::Landing {
            staged: Some(staged.to_string()),
            committed,
        }
    }

    /// The exit code: a refused promotion is refused-by-policy.
    pub(crate) fn exit_code(&self) -> u8 {
        match self {
            Self::Refused => 1,
            Self::Staged | Self::Promoted { .. } => 0,
        }
    }
}

/// A staged write's own promotion (`--promote` / `write: { promote:
/// auto }`): `canon_gate::promote_staged` over exactly the record this
/// command staged at `location` (tier-relative under
/// [`evidence_staging_dir`]) — the same validation and assignment
/// `canon gate promote` applies, but never another author's staged
/// record. Reads the outcome off the report, which carries only that
/// record: committed (or recovered) means promoted, and the caller's
/// one success line names the committed path; refused means it is
/// still staged, and the refusal lines are printed here. A refusal after the staging is `incomplete` (the `<SUBJECT>_INCOMPLETE`
/// code of the record's subject) with the gate's code as its reason.
pub(crate) fn promote_after_stage(
    command: &str,
    incomplete: &'static str,
    ledger_root: &Path,
    location: &str,
    promote: bool,
    json: bool,
) -> StagedOutcome {
    promote_after_stage_into(
        GitTier::new(ledger_root),
        command,
        incomplete,
        ledger_root,
        location,
        promote,
        json,
    )
}

/// [`promote_after_stage`] into `committed`, the tier over `ledger_root`.
pub(crate) fn promote_after_stage_into(
    committed: GitTier,
    command: &str,
    incomplete: &'static str,
    ledger_root: &Path,
    location: &str,
    promote: bool,
    json: bool,
) -> StagedOutcome {
    if !promote {
        return StagedOutcome::Staged;
    }
    // `promote-staged-corrupt` (a debug build's test seam, `incomplete::injected_stop`): another process damages the staged file between the staging and
    // the promotion, so the gate refuses the record it was just given and the record stays staged.
    if let Some(stop) = crate::incomplete::injected_stop("promote-staged-corrupt") {
        let _ = std::fs::write(
            evidence_staging_dir(ledger_root).join(location),
            format!("{{ {stop}"),
        );
    }
    match try_promote_into(&committed, ledger_root, location) {
        Ok(target) => StagedOutcome::Promoted { target },
        Err(refusal) => {
            crate::say_raw!(json, "{}", refusal.lines);
            // The record was staged before the gate refused it, so it stays staged: the command stopped after an effect (spec 8.3.2),
            // and the refusal is the reason. A promotion that failed for another cause (`PROMOTION_FAILED`) keeps its own code.
            let error = if refusal.data.is_some() {
                crate::incomplete::read_first(
                    "canon gate promote --dry-run --json",
                    "read what is staged and why the gate refuses it before running anything again",
                );
                // The causes the gate named stay: each is an entry of `details` with its own code, the first being the error itself.
                let details = refusal.error.detail_errors().to_vec();
                let stopped = crate::cli_error::failed(incomplete, format!("the record is staged, but promotion refused it, so it stays staged: {}", refusal.error.message()))
                    .reason(refusal.error.code()).hint(atip::Hint::text("fix the record the message names and run `canon gate promote` (the refused record is still staged); do not add it again"));
                if details.len() > 1 {
                    stopped.details(details)
                } else {
                    stopped
                }
            } else {
                refusal.error
            };
            error.emit(command, json);
            StagedOutcome::Refused
        }
    }
}

/// Why [`try_promote`] did not land a record: the per-candidate lines the
/// promotion printed (empty when promotion itself failed), the error, and the
/// refusal detail for `--json`.
pub(crate) struct PromoteRefusal {
    pub(crate) lines: String,
    pub(crate) error: CliError,
    pub(crate) data: Option<GatePromoteReport>,
}

/// [`promote_after_stage`]'s promotion, without its reporting: the committed
/// path (relative to the ledger root), or why not.
pub(crate) fn try_promote(
    ledger_root: &Path,
    location: &str,
) -> Result<String, Box<PromoteRefusal>> {
    try_promote_into(&GitTier::new(ledger_root), ledger_root, location)
}

pub(crate) fn try_promote_into(
    committed: &GitTier,
    ledger_root: &Path,
    location: &str,
) -> Result<String, Box<PromoteRefusal>> {
    let promoted = promote_staged(
        &GitTier::new(evidence_staging_dir(ledger_root)),
        committed,
        Path::new(location),
    );
    match promoted {
        // The report carries exactly the records of this one file: committed or
        // recovered in one ledger file, or refused.
        Ok(report) => match report.promoted.iter().chain(&report.recovered).next().filter(|_| report.is_clean()) {
            Some(landed) => Ok(landed.target.display().to_string()),
            None => Err(Box::new(PromoteRefusal {
                lines: format_candidate_lines(&report, false),
                error: refused_promotion(&report.refused),
                data: Some(promote_report(&report, false)),
            })),
        },
        Err(e) => Err(Box::new(PromoteRefusal { lines: String::new(), error: crate::cli_error::failed("PROMOTION_FAILED", format!("staged, but promoting it failed: {e}")).hint(atip::Hint::text("the records stay staged; fix the cause the message names, then run `canon gate promote`")), data: None })),
    }
}

/// One [`PromoteReport`] as an operator reads it: a line per candidate,
/// then a PER-KIND tally.
///
/// The tally is not decoration. `canon gate promote` drains several
/// kinds in one call, and a batch that silently drained none of the
/// kind you cared about is the failure mode this command has: a bare
/// "promoted 7" cannot be checked against a ledger, where "promoted
/// evidence=1, finding=6" can. Every registered kind appears
/// with its count INCLUDING zero, so the output also answers "which
/// kinds can be promoted at all" — the question an author whose
/// records went nowhere is actually asking.
fn format_promote_report(report: &PromoteReport, dry_run: bool) -> String {
    let verb = if dry_run { "would promote" } else { "promoted" };
    let drain_verb = if dry_run { "would drain" } else { "drained" };
    let mut out = format_candidate_lines(report, dry_run);

    if report.promoted.is_empty() && report.recovered.is_empty() && report.refused.is_empty() {
        // Named explicitly rather than left as silence: an author whose
        // `add` command printed "run `canon gate promote`" and then saw
        // a clean exit with no output has no way to tell success from a
        // record that went nowhere.
        out.push_str(&format!("canon gate promote: nothing staged — no records under `_staging/` for any promotable kind ({})\n", promotable_kinds()));
        return out;
    }

    out.push_str(&format!(
        "canon gate promote: {verb} {}",
        kind_tally(&report.promoted)
    ));
    if !report.recovered.is_empty() {
        out.push_str(&format!("; {drain_verb} {}", kind_tally(&report.recovered)));
    }
    if !report.refused.is_empty() {
        out.push_str(&format!("; refused {}", report.refused.len()));
    }
    out.push('\n');
    out
}

/// One line per candidate in `report`: what was promoted, drained, or
/// refused. [`format_promote_report`]'s body, and what a refused
/// promote on write prints for its one record.
fn format_candidate_lines(report: &PromoteReport, dry_run: bool) -> String {
    let verb = if dry_run { "would promote" } else { "promoted" };
    let drain_verb = if dry_run { "would drain" } else { "drained" };
    let mut out = String::new();
    for p in &report.promoted {
        out.push_str(&format!("{verb} {} -> {}\n", p.label(), p.target.display()));
    }
    // Reported distinctly from `promoted`, never folded into it: the
    // record already existed, this call only finished the interrupted
    // run's staging cleanup, and an operator comparing promote output
    // against the ledger has to be able to tell which happened.
    for p in &report.recovered {
        out.push_str(&format!("{drain_verb} {} -> {} (already committed by an interrupted promote; not re-committed)\n", p.label(), p.target.display()));
    }
    for r in &report.refused {
        out.push_str(&format!("refused: {}\n", r.violation.line()));
    }
    out
}

/// `kind=N` for every kind in `canon_gate::STAGED_KINDS`, in that
/// order — zeros included (see [`format_promote_report`]), and driven
/// off the registry so a newly promotable kind appears here without a
/// second list to remember to update.
fn kind_tally(landed: &[Promoted]) -> String {
    STAGED_KINDS
        .iter()
        .map(|staged| {
            format!(
                "{}={}",
                staged.kind.as_str(),
                landed.iter().filter(|p| p.kind == staged.kind).count()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn promotable_kinds() -> String {
    STAGED_KINDS
        .iter()
        .map(|staged| staged.kind.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `canon gate install-hooks`: whether the hooks changed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GateInstallHooksReport {
    /// True when `--dry-run` previewed the install without writing.
    pub dry_run: bool,
    /// True when an agent hook file (`.claude/settings.json` or `.codex/hooks.json`) changed or, under `--dry-run`, would change; it says nothing of the pre-commit script or of any git hook.
    pub installed: bool,
    /// True when the pre-commit script was written or, under `--dry-run`, would be; no git hook is installed either way.
    pub pre_commit_script_written: bool,
}

impl crate::reports::Report for GateInstallHooksReport {}

/// `canon gate install-hooks [--repo] [--event] [--matcher] [--command]
/// [--timeout]` (task 4.1's CLI wiring, design decision 8): idempotent,
/// diff-only merge of one hook-seam entry into BOTH
/// `<repo>/.claude/settings.json` and `<repo>/.codex/hooks.json` via
/// `canon_gate::install_hooks` — pure `serde_json::Value` merge logic,
/// this function only owns the file I/O around it. When neither file
/// carries ANY existing `canon gate`-invoking command (checked BEFORE
/// this call's own edit), also emits the generic
/// `canon-gate-pre-commit.sh` (`PRE_COMMIT_SCRIPT`, task 4.2) into
/// `<repo>/.canon/scripts/`, matching spec.md's "a non-donor repo gets a generic
/// pre-commit script" scenario.
pub fn run_install_hooks(
    repo: &Path,
    event: &str,
    matcher: Option<&str>,
    command: &str,
    timeout: u32,
    dry_run: bool,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    if !repo.is_dir() {
        let what = if repo.exists() {
            "is not a directory"
        } else {
            "does not exist"
        };
        return crate::cli_error::refused("HOOKS_REPO_INVALID", format!("`{}` {what}", repo.display())).hint(atip::Hint::text("pass --repo <dir> naming an existing directory (a git checkout whose hooks you want installed), then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
    }
    let entry = HookEntry::new(event, matcher.map(str::to_string), command, timeout);

    let claude_path = repo.join(".claude").join("settings.json");
    let codex_path = repo.join(".codex").join("hooks.json");

    let already_has_canon_gate_command =
        any_canon_gate_command(&read_json_or_default(&claude_path))
            || any_canon_gate_command(&read_json_or_default(&codex_path));
    let script_path = repo.join(paths::PRE_COMMIT_SCRIPT);
    let writes_script = !already_has_canon_gate_command && !script_path.exists();

    // Every target is checked before the first is written: a refusal on a later one leaves the earlier ones as they were.
    for path in [&claude_path, &codex_path] {
        match install_into(path, &entry, true) {
            Ok(InstallOutcome::Installed) => {
                if let Err(e) = crate::write_mode::check_writable(path) {
                    return crate::write_mode::unwritable(path, &e)
                        .emit("canon gate install-hooks", json);
                }
            }
            Ok(_) => {}
            Err(e) => {
                let code = crate::read_cause::hooks_file_code(&e);
                return crate::cli_error::refused(code, e.to_string()).hint(atip::Hint::text("check that the hook file under .claude / .codex is a readable JSON file and that its directory can be created, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
            }
        }
    }
    if writes_script {
        if let Err(e) = crate::write_mode::check_creatable(&script_path, true)
            .and_then(|()| crate::write_mode::check_writable(&script_path))
        {
            return crate::write_mode::unwritable(&script_path, &e)
                .emit("canon gate install-hooks", json);
        }
    }

    // One write that fails and left nothing written is the I/O category's `WRITE_FAILED`; the second file failing after the first was
    // written is the install stopping part-way, `HOOKS_INSTALL_INCOMPLETE`, and the first file stays.
    let claude_outcome = match install_into(&claude_path, &entry, dry_run) {
        Ok(o) => o,
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e.to_string()).hint(atip::Hint::text("check that this is a git checkout whose hooks directory is writable, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
        }
    };
    let codex_result = match crate::incomplete::injected_stop("hooks-second-file") {
        Some(stop) if !dry_run => Err(stop.to_string()),
        _ => install_into(&codex_path, &entry, dry_run).map_err(|e| e.to_string()),
    };
    let codex_outcome = match codex_result {
        Ok(o) => o,
        Err(e) if !dry_run && matches!(claude_outcome, InstallOutcome::Installed) => {
            crate::incomplete::read_status(&format!(
                "read what the install wrote before it stopped: {} is installed, {} is not",
                claude_path.display(),
                codex_path.display()
            ));
            return crate::cli_error::failed("HOOKS_INSTALL_INCOMPLETE", format!("installed the hook in {}, but could not write {}: {e}", claude_path.display(), codex_path.display()))
                .reason("WRITE_FAILED").hint(atip::Hint::text("the first hook file stays installed; check that the other hook file and its directory are writable, then run `canon gate install-hooks` again"))
                .emit("canon gate install-hooks", json);
        }
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e).hint(atip::Hint::text("check that this is a git checkout whose hooks directory is writable, then run `canon gate install-hooks` again")).emit("canon gate install-hooks", json);
        }
    };

    let mut script_written = false;
    if writes_script {
        if !dry_run {
            // `hooks-script` (a debug build's test seam, `incomplete::injected_stop`): the write of the pre-commit script fails.
            let written = match crate::incomplete::injected_stop("hooks-script") {
                Some(stop) => Err(stop),
                None => write_pre_commit_script(&script_path),
            };
            if let Err(e) = written {
                let message = format!("failed to write {}: {e}", script_path.display());
                // Both hook files were written (or were already there): a script that fails now stops the install part-way.
                if matches!(claude_outcome, InstallOutcome::Installed)
                    || matches!(codex_outcome, InstallOutcome::Installed)
                {
                    crate::incomplete::read_status("read what the install wrote before it stopped: the hook files are installed, the pre-commit script is not");
                    return crate::cli_error::failed("HOOKS_INSTALL_INCOMPLETE", message)
                        .reason("WRITE_FAILED").hint(atip::Hint::text("the hook files stay installed; check that the path of the script is writable and the disk has room, then run `canon gate install-hooks` again"))
                        .emit("canon gate install-hooks", json);
                }
                return crate::cli_error::refused("WRITE_FAILED", message).hint(atip::Hint::text("check that the path is writable and the disk has room, then run the command again")).emit("canon gate install-hooks", json);
            }
        }
        script_written = true;
    }

    let changed = !matches!(
        (claude_outcome, codex_outcome),
        (InstallOutcome::Unchanged, InstallOutcome::Unchanged)
    );
    let hook_files = format!("{} and {}", claude_path.display(), codex_path.display());
    if changed {
        crate::say!(
            json,
            "canon gate install-hooks: {} the agent hook in {hook_files}",
            if dry_run {
                "would install"
            } else {
                "installed"
            }
        );
    } else {
        crate::say!(
            json,
            "canon gate install-hooks: no diff, nothing written to {hook_files}"
        );
    }
    if script_written {
        crate::say!(
            json,
            "canon gate install-hooks: {} the pre-commit script {}",
            if dry_run { "would write" } else { "wrote" },
            script_path.display()
        );
    } else {
        crate::say!(json, "canon gate install-hooks: the pre-commit script {} is not written here (a canon gate hook or the script already exists)", script_path.display());
    }
    crate::say!(json, "canon gate install-hooks: no git hook was installed; copy the script to .git/hooks/pre-commit or call it from a hook runner");
    if !changed && !script_written {
        crate::json_out::mark_unchanged();
    }
    if json {
        crate::json_out::data(
            "gate install-hooks",
            &GateInstallHooksReport {
                dry_run,
                installed: changed,
                pre_commit_script_written: script_written,
            },
        );
    }
    0
}

fn read_json_or_default(path: &Path) -> serde_json::Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

fn any_canon_gate_command(settings: &serde_json::Value) -> bool {
    let Some(events) = settings.get("hooks").and_then(serde_json::Value::as_object) else {
        return false;
    };
    events
        .values()
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(|group| group.get("hooks"))
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .any(|hook| {
            hook.get("command")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|c| c.starts_with("canon gate"))
        })
}

/// The settings of an existing hook file, `{}` when there is none (or its text is not JSON, which the install replaces); a file the system will not
/// read is the error, so it is told as what it is (`HOOKS_FILE_DENIED`, `HOOKS_FILE_UNAVAILABLE`) before anything is written.
fn read_hook_settings(path: &Path) -> std::io::Result<serde_json::Value> {
    match canon_store::eio::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({}))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::json!({})),
        Err(e) => Err(e),
    }
}

fn install_into(path: &Path, entry: &HookEntry, dry_run: bool) -> std::io::Result<InstallOutcome> {
    let mut settings = read_hook_settings(path)?;
    let outcome = install_hooks(&mut settings, entry);
    if dry_run && matches!(outcome, InstallOutcome::Installed) {
        crate::write_mode::check_creatable(path, true)?;
    }
    if matches!(outcome, InstallOutcome::Installed) && !dry_run {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            path,
            format!(
                "{}\n",
                serde_json::to_string_pretty(&settings).expect("hook settings always serialize")
            ),
        )?;
    }
    Ok(outcome)
}

fn write_pre_commit_script(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, PRE_COMMIT_SCRIPT)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms)?;
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use canon_model::{EvidenceRecord, EvidenceVerdict, RoleId};
    use canon_store::tier::{RawWrite, Tier, TierQuery};

    use super::*;

    /// Stage one task-keyed evidence record by `actor`; returns its
    /// staging-relative location.
    fn stage(ledger_root: &Path, actor: Actor) -> String {
        let record = EvidenceRecord::new(
            Envelope::current(RecordKind::Evidence, Utc::now(), actor),
            Some(TaskId::parse("demo-change#1.1").unwrap()),
            None,
            None,
            EvidenceVerdict::Faithful,
        );
        let body = serde_json::to_value(&record).unwrap();
        GitTier::new(evidence_staging_dir(ledger_root))
            .write(&RawWrite(RawRecord(body)))
            .unwrap()
            .location
    }

    #[test]
    fn promote_after_stage_reads_the_records_own_outcome_off_staging() {
        let dir = tempfile::tempdir().unwrap();
        let ledger_root = dir.path().join(".canon/ledger");

        // Another author's well-formed record, staged and not promoted:
        // no promote on write may commit it.
        let bystander = stage(
            &ledger_root,
            Actor::new("other", RoleId::parse("reviewer").unwrap()),
        );

        let kept = stage(
            &ledger_root,
            Actor::new("impl", RoleId::parse("implementer").unwrap()),
        );
        assert_eq!(
            promote_after_stage(
                "t",
                "EVIDENCE_INCOMPLETE",
                &ledger_root,
                &kept,
                false,
                false
            ),
            StagedOutcome::Staged
        );
        assert!(
            evidence_staging_dir(&ledger_root).join(&kept).exists(),
            "not asked to promote: nothing moves"
        );

        let promoted =
            promote_after_stage("t", "EVIDENCE_INCOMPLETE", &ledger_root, &kept, true, false);
        let StagedOutcome::Promoted { target } = &promoted else {
            panic!("promoted: {promoted:?}")
        };
        assert!(
            ledger_root.join(target).is_file(),
            "the outcome names the committed record: {target}"
        );
        assert_ne!(
            target, &kept,
            "promotion assigns the committed record its own name"
        );
        assert_eq!(
            promoted.landed(&kept),
            format!("wrote {target}"),
            "the success line names one path, the committed one"
        );
        assert_eq!(
            StagedOutcome::Staged.landed(&kept),
            format!("staged {kept}")
        );
        assert!(!evidence_staging_dir(&ledger_root).join(&kept).exists());
        assert!(
            evidence_staging_dir(&ledger_root).join(&bystander).exists(),
            "promoting this record leaves another author's staged"
        );

        // The command's OWN record has no `actor.role`: promotion cannot
        // assign a run_seq and refuses it — while the well-formed
        // bystander beside it stays untouched rather than being promoted
        // in its place.
        let refused = stage(&ledger_root, Actor::new_unattributed("legacy-writer"));
        let outcome = promote_after_stage(
            "t",
            "EVIDENCE_INCOMPLETE",
            &ledger_root,
            &refused,
            true,
            false,
        );
        assert_eq!(
            (outcome.exit_code(), outcome.suffix()),
            (1, crate::write_mode::STAGED_FOR_GATE_PROMOTE)
        );
        assert_eq!(outcome, StagedOutcome::Refused);
        assert!(
            evidence_staging_dir(&ledger_root).join(&refused).exists(),
            "a refused record stays staged"
        );
        assert!(
            evidence_staging_dir(&ledger_root).join(&bystander).exists(),
            "a refusal promotes nothing else either"
        );
        let committed = GitTier::new(&ledger_root)
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert_eq!(
            committed.records.len(),
            1,
            "only the command's own promoted record is committed"
        );
    }
}
