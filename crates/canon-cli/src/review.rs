//! `canon reviews scenario` / `canon reviews change` (s15 P3b, native-verdict-lifecycle spec): the
//! ONLY producer of `canon_model::Review` records — without it, S1's
//! `Review`/`Divergence` kinds have no way to exist on the ledger at
//! all and `canon-gate`'s review index (`crate::trust::review_index`)
//! reads an eternally-empty set (every reviewed cell
//! `unreviewed-promotion` forever, design D10). Writes ONE `Review`,
//! attributed to the invoking actor via the envelope, directly
//! through the committed `GitTier` — no staging/promote step, unlike
//! `EvidenceRecord`/`Divergence`: a `Review` is a simple attestation,
//! never subject to `run_seq` assignment.
//!
//! # `provenance_ref` is ENFORCED, never synthesized
//! `canon_model::ProvenanceRef` is `UpstreamRef(String) |
//! OriginalSpecRef(String)` — exactly one of `--upstream-ref`/
//! `--original-spec-ref` is REQUIRED (spec.md "a review lacking a
//! resolvable provenance ref SHALL be refused, never written with an
//! empty or synthesized ref"). [`run_add`] refuses (exit `2`, nothing
//! written) on neither-given OR both-given — this validation happens
//! HERE, in the library function itself (not a clap `ArgGroup`), so
//! the refusal path is directly unit-testable without spawning the
//! binary.
//!
//! # What the review saw is pinned, never typed (0.15 D1, 0.23 D5)
//! [`run_add`] reads the corpus the gate reads and records, on the
//! review, the scenario's current digest and what its latest evidence per
//! role says: the verdict and the identity of the checks it bound
//! ([`canon_gate::freshness::current_pins`]). The gate counts the review
//! only while both still match, so recording the suite again with the same
//! verdicts from the same checks leaves it current. A scenario with no record is
//! refused (exit `2`, nothing written): there is nothing to pin. A
//! scenario with no evidence pins an empty list.
//!
//! # One review id per run (0.30 `record-links`)
//! Each invocation makes one ULID ([`canon_model::ReviewId`]) and stores it in
//! the body of every review it writes, so the reviews of one run share an id
//! that no file name carries and no rewrite changes. The output names it for
//! every scenario. A review the run skips because it repeats the latest one
//! ([`crate::retry`], which leaves the id out of the comparison as it leaves
//! out the time) shows the id of the stored review instead, so a run that
//! mixes written and skipped reviews shows several. `canon findings create
//! --review` takes one of them.
//!
//! # A chore is reviewed as a change (0.23 D5)
//! `--change <slug>` writes one review of a chore change instead of one
//! per scenario: the reviewer signs the chore's invariants and checks
//! against the diff. It pins the brief's contract ([`PinnedSpec::Brief`],
//! the `SpecDigest` of [`canon_ingest::contract::canonical`], 0.62), so an
//! edit to a contract section stales it, and it is what `--to shipped` asks
//! of a chore ([`canon_gate::review_gate::change_review_gap`]).
//!
//! # The reviewer's run can fail visibly (0.15 D4)
//! `--review-outcome` records `signed` (default), `indeterminate` or
//! `unavailable`; only `signed` is an approval. `--reviewer-provider`,
//! `--reviewer-model` and `--reviewer-harness` record the runtime that
//! produced the review, as the caller reports it.
//!
//! # What the reviewer looked at is stored (0.16 D5)
//! `--artifact <path>` (repeatable) binds a file the reviewer looked at —
//! a screenshot, a recording — through the same binding as `canon
//! evidence add --artifact` ([`crate::evidence_attach::bind_artifacts`]):
//! inside the repository, within `--max-artifact-mib`, its bytes copied
//! into `.canon/artifacts/sha256/<hex>` after every refusal has passed
//! and before the review is written. The review records each file's
//! `{path, sha256}`; `canon gate check` re-checks the files of every
//! current in-effect review by the evidence rule
//! (`canon_gate::artifact_store`). Canon never compares images.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_gate::freshness::current_pins;
use canon_gate::review_gate::{fixes_read, FixedBlocker};
use canon_gate::{GateContext, GateCtx};
use canon_ingest::contract::{self, Standing};
use canon_model::ids::JoinKeyError;
use canon_model::{
    Actor, ChangeId, Envelope, FixSeen, PinnedSpec, ProjectId, ProvenanceRef, RecordKind, Review,
    ReviewArtifact, ReviewId, ReviewOutcome, ReviewPins, RoleId, ScenarioId, SessionId, SpecDigest,
    SubjectId, SurfaceFidelity, SurfaceReview, SurfaceVerdict,
};
use canon_policy::SchemaRegistry;
use canon_store::git::GitCall;
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::brief_bind::Judge;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;

/// `--project`'s `clap` value parser.
pub fn parse_project_id(s: &str) -> Result<ProjectId, JoinKeyError> {
    ProjectId::parse(s)
}

/// `--scenario`'s `clap` value parser.
pub fn parse_scenario_id(s: &str) -> Result<ScenarioId, JoinKeyError> {
    ScenarioId::parse(s)
}

/// `--session`'s `clap` value parser, shared by every command that
/// records an actor (`evidence add`, `reviews scenario`, `findings create|close`).
/// The grammar is [`SessionId`]'s: one non-empty opaque token, no
/// surrounding whitespace, no control characters.
pub fn parse_session_id(s: &str) -> Result<SessionId, JoinKeyError> {
    SessionId::parse(s)
}

/// `--review-outcome`'s `clap` value parser: one of the three outcomes, so the spec lists them as `possibleValues`.
pub fn outcome_parser() -> impl clap::builder::TypedValueParser<Value = ReviewOutcome> {
    crate::cli_error::closed_set(
        ReviewOutcome::ALL
            .iter()
            .map(|o| o.as_str())
            .collect::<Vec<_>>(),
        ReviewOutcome::parse,
    )
}

/// `--reviewer-provider|model|harness` was not a clean label.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeLabelError {
    #[error("`{0}` is not a runtime label: it must be non-empty, without surrounding whitespace or control characters")]
    Malformed(String),
}

/// `--reviewer-provider|model|harness`'s `clap` value parser: one
/// non-empty label, no surrounding whitespace, no control characters.
pub fn parse_runtime_label(s: &str) -> Result<String, RuntimeLabelError> {
    if s.is_empty() || s.trim() != s || s.chars().any(char::is_control) {
        return Err(RuntimeLabelError::Malformed(s.to_string()));
    }
    Ok(s.to_string())
}

/// The code of a refused artifact binding: the file is not usable (`INVALID`), is not there (`NOT_FOUND`), may not be bound (`DENIED`) or
/// could not be read right now (`UNAVAILABLE`).
fn artifact_code(kind: crate::evidence_attach::BindKind) -> &'static str {
    use crate::evidence_attach::BindKind;
    match kind {
        BindKind::Invalid => "REVIEW_ARTIFACT_INVALID",
        BindKind::NotFound => "REVIEW_ARTIFACT_NOT_FOUND",
        BindKind::Denied => "REVIEW_ARTIFACT_DENIED",
        BindKind::Unavailable => "REVIEW_ARTIFACT_UNAVAILABLE",
    }
}

/// `canon reviews scenario` / `canon reviews change`'s arguments (one library
/// path, two leaves: a change review sets `change`). `upstream_ref` /
/// `original_spec_ref` are the raw `--upstream-ref` / `--original-spec-ref`
/// values — exactly one MUST be `Some`.
#[derive(Debug)]
pub struct ReviewAddArgs {
    pub project_id: ProjectId,
    /// The scenarios of `reviews scenario <SCENARIO_ID>...`: one review per scenario.
    pub scenario_ids: Vec<ScenarioId>,
    /// The change of `reviews change <CHANGE_ID>`: a change-level review of a
    /// chore (module doc); `scenario_ids` is then empty.
    pub change: Option<ChangeId>,
    pub reviewer: String,
    /// `--rev`: the commit the review is about, recorded as its `pin` with the
    /// code tree it saw (0.28 D7b).
    pub rev: String,
    pub upstream_ref: Option<String>,
    pub original_spec_ref: Option<String>,
    pub actor_id: String,
    pub role: RoleId,
    pub session_id: Option<SessionId>,
    pub outcome: ReviewOutcome,
    pub reviewer_provider: Option<String>,
    pub reviewer_model: Option<String>,
    pub reviewer_harness: Option<String>,
    /// Files the reviewer looked at (module doc), as given on the CLI.
    pub artifacts: Vec<PathBuf>,
    /// The artifact store's per-file size limit, in MiB.
    pub max_artifact_mib: u64,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    /// `--workflow` and `--step` (0.58): the tag every review of the run carries.
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub json: bool,
}

impl ReviewAddArgs {
    /// The leaf this invocation is, for `meta.command` and next steps.
    fn command(&self) -> &'static str {
        if self.change.is_some() {
            "reviews change"
        } else {
            "reviews scenario"
        }
    }

    /// [`Self::command`] as the human lines name it.
    fn full(&self) -> String {
        format!("canon {}", self.command())
    }
}

/// Whether the reviewed commit lacks the fix commit of `fixed` (0.68): the reviewer may have read the code from before the fix.
/// Said, never refused, since a squash merge leaves the fix commit behind.
fn fix_absent(repo: &Path, review: &Review, fixed: &FixedBlocker<'_>) -> bool {
    fixed.finding.resolution_sha().is_some_and(|fix| {
        GitCall::new(repo)
            .args([
                "merge-base",
                "--is-ancestor",
                fix.as_str(),
                review.pin.as_str(),
            ])
            .run()
            .is_err_and(|error| error.is_exit())
    })
}

/// Collects all non-empty session ids from the latest evidence of `target_scenarios`
/// and (when `change` is `Some`) from `change`'s `authors.jsonl`, scenarios bound via
/// `@flow:<change>.*`, and latest task evidence for `change`.
fn collect_authoring_sessions(
    repo: &Path,
    ctx: &GateContext,
    change: Option<&ChangeId>,
    target_scenarios: &[&canon_model::Scenario],
    indexed: &[&canon_model::Scenario],
) -> std::collections::BTreeSet<String> {
    let mut sessions = std::collections::BTreeSet::new();
    let insert_latest_for_scenario =
        |sessions: &mut std::collections::BTreeSet<String>, scenario: &canon_model::Scenario| {
            let mut latest_by_slot: std::collections::BTreeMap<
                (Option<&str>, bool),
                &canon_model::EvidenceRecord,
            > = std::collections::BTreeMap::new();
            for ev in canon_gate::freshness::scenario_evidence(ctx, scenario) {
                let slot = (
                    ev.envelope.actor.role.as_ref().map(RoleId::as_str),
                    ev.validation_verdict().is_some(),
                );
                let replace = latest_by_slot.get(&slot).is_none_or(|cur| {
                    (ev.envelope.at, ev.run_seq) >= (cur.envelope.at, cur.run_seq)
                });
                if replace {
                    latest_by_slot.insert(slot, ev);
                }
            }
            for ev in latest_by_slot.into_values() {
                if let Some(session) = &ev.envelope.actor.session_id {
                    if !session.as_str().is_empty() {
                        sessions.insert(session.as_str().to_string());
                    }
                }
            }
        };
    for scenario in target_scenarios {
        insert_latest_for_scenario(&mut sessions, scenario);
    }
    if let Some(change) = change {
        for author in crate::authors::read(repo, change).list {
            if !author.session.trim().is_empty() {
                sessions.insert(author.session);
            }
        }
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        for scenario in indexed {
            if flows
                .changes_of(repo, &scenario.project_id, &scenario.scenario_id)
                .iter()
                .any(|c| c == change)
            {
                insert_latest_for_scenario(&mut sessions, scenario);
            }
        }
        let mut latest_by_task_slot: std::collections::BTreeMap<
            (String, Option<&str>, bool),
            &canon_model::EvidenceRecord,
        > = std::collections::BTreeMap::new();
        for ev in &ctx.evidence {
            let Some(task_id) = &ev.task_id else {
                continue;
            };
            if task_id.change_id() != *change {
                continue;
            }
            let slot = (
                task_id.to_string(),
                ev.envelope.actor.role.as_ref().map(RoleId::as_str),
                ev.validation_verdict().is_some(),
            );
            let replace = latest_by_task_slot
                .get(&slot)
                .is_none_or(|cur| (ev.envelope.at, ev.run_seq) >= (cur.envelope.at, cur.run_seq));
            if replace {
                latest_by_task_slot.insert(slot, ev);
            }
        }
        for ev in latest_by_task_slot.into_values() {
            if let Some(session) = &ev.envelope.actor.session_id {
                if !session.as_str().is_empty() {
                    sessions.insert(session.as_str().to_string());
                }
            }
        }
    }
    sessions
}

/// Every scenario id the invocation names, in order and each once.
fn requested_scenarios(args: &ReviewAddArgs) -> Vec<ScenarioId> {
    let mut unique: Vec<ScenarioId> = Vec::with_capacity(args.scenario_ids.len());
    for id in &args.scenario_ids {
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    unique
}

/// One review `canon reviews scenario` or `canon reviews change` wrote, or found already written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewEntry {
    /// The ledger path of the review record.
    pub location: Option<String>,
    /// Whether an identical record was already stored (a write).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deduped: Option<bool>,
    /// The scenario (or, for `reviews change`, the change) the review is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario_id: Option<String>,
    /// The review id the record carries (0.30): this run's for a review it wrote, the stored
    /// review's for one it skipped; absent only for a stored review written before 0.30.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    /// `true` when an identical review already existed and nothing was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchanged: Option<bool>,
}

/// `canon reviews scenario` and `canon reviews change`: the reviews written.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewReport {
    pub outcome: &'static str,
    pub reviews: Vec<ReviewEntry>,
    /// Attached files stored in the artifact store.
    pub blobs_stored: usize,
}

impl crate::reports::Report for ReviewReport {}

/// `canon reviews scenario` and `canon reviews change` (module doc). Both
/// provenance refs `None` or both `Some`, and any scenario without a record,
/// are refused before any write is attempted. With several scenarios (0.18
/// D1) it writes one review per scenario with the same reviewer, pin and
/// artifacts, each pinning its own scenario, all or nothing. Returns the
/// process exit code: `0` on a successful write, `2` on a
/// refused/malformed invocation.
pub fn run_add(repo: &Path, args: &ReviewAddArgs) -> u8 {
    // What it asks of the records before the write is asked again by the next steps (#374).
    let _one_command = crate::record_scope::hold();
    let cmd = args.full();
    let provenance_ref = match (&args.upstream_ref, &args.original_spec_ref) {
        (Some(r), None) => ProvenanceRef::UpstreamRef(r.clone()),
        (None, Some(r)) => ProvenanceRef::OriginalSpecRef(r.clone()),
        (None, None) => {
            return crate::cli_error::refused("REVIEW_ARGUMENT_INVALID", "neither --upstream-ref nor --original-spec-ref given; a review must carry a resolvable provenance ref").hint(atip::Hint::text("pass exactly one of --upstream-ref <ref> or --original-spec-ref <ref>")).emit(&args.full(), args.json);
        }
        (Some(_), Some(_)) => {
            return crate::cli_error::refused("REVIEW_ARGUMENT_INVALID", "--upstream-ref and --original-spec-ref are mutually exclusive; exactly one provenance ref is required").hint(atip::Hint::text("pass exactly one of --upstream-ref <ref> or --original-spec-ref <ref>")).emit(&args.full(), args.json);
        }
    };
    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(&cmd, args.json),
    };
    let scenario_ids = if args.change.is_some() {
        Vec::new()
    } else {
        requested_scenarios(args)
    };

    let repo = resolve_repo_root(repo);
    let attachments = match crate::artifacts::storage_of(&repo) {
        Ok(storage) => storage.attachments,
        Err(error) => return error.emit(&args.full(), args.json),
    };
    let commit = match crate::git_rev::bind(&repo, &args.rev) {
        Ok(commit) => commit,
        Err(error) => return error.emit(&args.full(), args.json),
    };
    if let Err(error) = crate::inventory::require_spec_root(&repo, &args.project_id) {
        return error.emit(&args.full(), args.json);
    }
    // The records the reviewed scenarios or change turn on; every record when those cannot be told apart (#374).
    let ctx = GateCtx::from_repo(&repo);
    let scope = match &args.change {
        Some(change) => crate::record_scope::Scope::of_subjects(&repo, &ctx.ledger_root, change),
        None => crate::record_scope::Scope::of_scenarios(&repo, &ctx.ledger_root, &scenario_ids),
    };
    let records = match &scope {
        Some(scope) => scope.records.clone(),
        None => canon_store::snapshot::Snapshot::new(&ctx.ledger_root),
    };
    let gate_context =
        match GateContext::load_over(ctx, records, &SchemaRegistry::load(), Utc::now()) {
            Ok(mut ctx) => {
                // The index a refresh would write, in memory: a refusal below must leave the files as they were (spec 8.2).
                // Records are picked only over a current index, so there is then nothing to lay over it.
                if scope.is_some() {
                    crate::set_aside::attach(&mut ctx);
                } else {
                    crate::inventory::overlay_stale_index(&mut ctx);
                }
                ctx
            }
            Err(e) => {
                return crate::read_cause::repo_error(e.to_string()).emit(&args.full(), args.json);
            }
        };
    if let Some(error) = args
        .change
        .as_ref()
        .and_then(|change| crate::old_briefs::refusal_among(&repo, std::slice::from_ref(change)))
    {
        return error.emit(&cmd, args.json);
    }
    // The chore's brief as the review reads it: what the pin is over (0.62).
    let chore_read = match &args.change {
        Some(change) => {
            let text = match chore_brief_text(&repo, change) {
                Ok(text) => text,
                Err(message) => {
                    return crate::cli_error::refused("REVIEW_ARGUMENT_INVALID", message).field("CHANGE_ID").hint(atip::Hint::text("a change-level review is for a chore change whose brief is in the repository; review feature scenarios with `canon reviews scenario <SCENARIO_ID>...`")).emit(&cmd, args.json);
                }
            };
            match crate::brief_bind::bind(&repo, &text) {
                Ok((_, read)) => Some(read),
                Err(error) => return error.emit(&cmd, args.json),
            }
        }
        None => None,
    };
    let indexed = canon_gate::spec_coverage::all_scenarios(&gate_context);
    let (found, missing): (Vec<_>, Vec<_>) = scenario_ids
        .iter()
        .map(|id| {
            (
                id,
                indexed
                    .iter()
                    .find(|s| s.project_id == args.project_id && &s.scenario_id == id),
            )
        })
        .partition(|(_, s)| s.is_some());
    if !missing.is_empty() {
        let ids = missing
            .iter()
            .map(|(id, _)| format!("`{}`", id.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let nothing = if scenario_ids.len() > 1 {
            " (nothing is written for any of the scenarios)"
        } else {
            ""
        };
        return crate::cli_error::refused("SCENARIO_INDEX_REQUIRED", format!("no scenario record for {ids} in spec root `{}`; a review pins the scenario it saw, so index it first (`canon inventory sync`){nothing}",
            args.project_id.as_str()
        )).hint(atip::Hint::text(format!("run `canon inventory sync`, then run `{cmd}` again"))).emit(&cmd, args.json);
    }
    let bound = match crate::evidence_attach::bind_artifacts(
        &repo,
        &args.artifacts,
        args.max_artifact_mib
            .saturating_mul(canon_gate::artifact_store::MIB),
    ) {
        Ok(bound) => bound,
        Err(e) => {
            let refusal =
                crate::cli_error::refused(artifact_code(e.kind()), e.message().to_string())
                    .hint(atip::Hint::text(
                    "`canon schema reviews.scenario` lists the artifact options and their limits",
                ));
            let refusal = match e.hint() {
                Some(hint) => refusal.hint(atip::Hint::text(hint)),
                None => refusal,
            };
            let refusal = match e.field() {
                Some(flag) => refusal.field(flag),
                None => refusal,
            };
            return refusal.emit(&args.full(), args.json);
        }
    };
    let mut artifacts: Vec<ReviewArtifact> = Vec::new();
    let mut files: Vec<crate::evidence_attach::BoundFile> = Vec::new();
    for (path, file) in bound {
        if !artifacts
            .iter()
            .any(|a| a.path == path && a.sha256 == file.sha256)
        {
            artifacts.push(ReviewArtifact {
                path,
                sha256: file.sha256.clone(),
            });
        }
        if !files.iter().any(|f| f.sha256 == file.sha256) {
            files.push(file);
        }
    }
    let mut tolerance = Tolerance::of(&repo);
    // 0.58: the workflow tag, checked in the reviewed change (or each change the scenarios' flows name).
    let tag = {
        let flows = crate::brief_check::FlowChangesIndex::lazy();
        let mut changes: Vec<ChangeId> = args.change.iter().cloned().collect();
        for id in &scenario_ids {
            for change in flows.changes_of(&repo, &args.project_id, id) {
                if !changes.contains(change) {
                    changes.push(change.clone());
                }
            }
        }
        match crate::workflow::commands::check_tag(
            &repo,
            args.workflow.as_deref(),
            args.step.as_deref(),
            &changes,
            &mut tolerance,
        ) {
            Ok(tag) => tag,
            Err(error) => return error.emit(&cmd, args.json),
        }
    };
    if args.outcome.is_signed() {
        let Some(reviewer_session) = &resolved_session else {
            return crate::cli_error::refused(
                "REVIEW_DENIED",
                format!(
                    "a signed review requires a reviewer session: pass --session <your session id>, set {}, or run under a harness that sets {}",
                    crate::authors::SESSION_ENV,
                    crate::authors::HARNESS_SESSION_ENV.join(", ")
                ),
            )
            .reason("SESSION_REQUIRED")
            .hint(atip::Hint::text(format!(
                "run `{cmd}` from an independent session with --session <your session id> (or set {} / its harness session variable); clear inherited parent harness variables (`env -u {} -u {}`) if starting a separate session",
                crate::authors::SESSION_ENV,
                crate::authors::HARNESS_SESSION_ENV.join(" -u "),
                crate::authors::SESSION_ENV
            )))
            .emit(&cmd, args.json);
        };
        let target_scenarios: Vec<&canon_model::Scenario> =
            found.iter().filter_map(|(_, s)| s.copied()).collect();
        let blocked_sessions = collect_authoring_sessions(
            &repo,
            &gate_context,
            args.change.as_ref(),
            &target_scenarios,
            &indexed,
        );
        if blocked_sessions.contains(reviewer_session.id.as_str()) {
            return crate::cli_error::refused(
                "REVIEW_DENIED",
                format!(
                    "session `{}` attested evidence or authored the brief for this review target; a signed review must come from an independent session",
                    reviewer_session.id.as_str()
                ),
            )
            .reason("SELF_REVIEW")
            .hint(atip::Hint::text(format!(
                "have an independent reviewer in a separate session run `{cmd}`; clear inherited parent harness variables (`env -u {} -u {}`) if starting a separate session",
                crate::authors::HARNESS_SESSION_ENV.join(" -u "),
                crate::authors::SESSION_ENV
            )))
            .emit(&cmd, args.json);
        }
    }
    let mut actor = Actor::new(&args.actor_id, args.role.clone());
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    let at = Utc::now();
    let authority = crate::authority::for_policy(&repo);
    let review_id = ReviewId::new();
    let mut reviews: Vec<(Review, String)> = Vec::new();
    if let (Some(change), Some(read)) = (&args.change, chore_read) {
        let digest = SpecDigest::of(contract::canonical(&read.contract).as_bytes());
        let mut review = Review::for_change(
            Envelope::current(RecordKind::Review, at, actor.clone())
                .with_authority(authority.clone())
                .with_activity(canon_model::envelope::RecordActivity::ChangeReview),
            args.project_id.clone(),
            change.clone(),
            &args.reviewer,
            commit.sha.as_str(),
            provenance_ref.clone(),
        )
        .with_code(&commit.code_tree, commit.worktree_dirty)
        .with_review_id(review_id);
        review.outcome = args.outcome;
        review.reviewer_provider.clone_from(&args.reviewer_provider);
        review.reviewer_model.clone_from(&args.reviewer_model);
        review.reviewer_harness.clone_from(&args.reviewer_harness);
        review.artifacts.clone_from(&artifacts);
        if let Some((workflow, step)) = &tag {
            review = review.with_workflow_tag(workflow, step);
        }
        let pinned = format!("{cmd}: pinned change {} at brief digest {}; the review counts only while the brief's contract is unchanged", change.as_str(), digest.as_str());
        review.pins = Some(ReviewPins {
            scenario_digest: digest,
            scenario_digest_scope: PinnedSpec::Brief,
            checks: Some(Vec::new()),
            evidence: Vec::new(),
        });
        review.brief_read = Some(read);
        reviews.push((review, pinned));
    }
    reviews.extend(found.into_iter().filter_map(|(_, scenario)| scenario.copied()).map(|scenario| {
        if canon_gate::freshness::evidence_of_other_steps(&gate_context, scenario).is_some() {
            crate::warn_err!("EVIDENCE_STALE", "{cmd}: the newest evidence of {} is older than its text: it is of other steps than the scenario has now, so it is stale until evidence of these steps is recorded", scenario.scenario_id.as_str());
        }
        let pins = current_pins(&gate_context, scenario);
        let mut review = Review::new(
            Envelope::current(RecordKind::Review, at, actor.clone())
                .with_authority(authority.clone())
                .with_activity(canon_model::envelope::RecordActivity::ScenarioReview),
            args.project_id.clone(),
            scenario.scenario_id.clone(),
            &args.reviewer,
            commit.sha.as_str(),
            provenance_ref.clone(),
        )
        .with_code(&commit.code_tree, commit.worktree_dirty)
        .with_review_id(review_id);
        review.outcome = args.outcome;
        review.reviewer_provider.clone_from(&args.reviewer_provider);
        review.reviewer_model.clone_from(&args.reviewer_model);
        review.reviewer_harness.clone_from(&args.reviewer_harness);
        review.artifacts.clone_from(&artifacts);
        if let Some((workflow, step)) = &tag {
            review = review.with_workflow_tag(workflow, step);
        }
        let pinned = format!(
            "{cmd}: pinned {} at {} {} and the verdict and checks of its {} role(s) of evidence; the review counts only while they are unchanged",
            scenario.scenario_id.as_str(),
            match pins.scenario_digest_scope {
                PinnedSpec::Scenario => "scenario digest",
                PinnedSpec::File => "source digest",
                PinnedSpec::Brief => "brief digest",
            },
            pins.scenario_digest.as_str(),
            pins.checks.as_ref().map_or(0, Vec::len)
        );
        review.pins = Some(pins);
        (review, pinned)
    }));

    if let Some(mark) = tolerance.mark() {
        for (review, _) in &mut reviews {
            review.envelope.advisory = Some(mark.clone());
        }
    }

    // The fixes each review is the one look at (0.68), decided from what is on record now.
    let staged = match crate::evidence::staged(&gate_context.ctx.ledger_root) {
        Ok(staged) => staged,
        Err(e) => return e.emit(&cmd, args.json),
    };
    let mut unseen = Vec::new();
    for (review, _) in &mut reviews {
        for fixed in fixes_read(&gate_context, &staged, review) {
            if fix_absent(&repo, review, &fixed) {
                let fix = fixed
                    .finding
                    .resolution_sha()
                    .map_or("", |sha| sha.as_str());
                let named = format!("{} ({fix})", fixed.id());
                if !unseen.contains(&named) {
                    unseen.push(named);
                }
            }
            if let Some(first) = &fixed.finding.first_fixed {
                review.fixes_seen.push(FixSeen {
                    finding: fixed.id(),
                    first_fixed: first.at,
                });
            }
        }
    }

    // A review that repeats its scenario's latest one by this reviewer is not
    // written again (`crate::retry`); the others are.
    let ledger_root = &gate_context.ctx.ledger_root;
    let repeats: Vec<Option<crate::retry::Existing>> = reviews
        .iter()
        .map(|(review, _)| {
            // One that is the look at a fix says what no review before it did.
            if !review.fixes_seen.is_empty() {
                return None;
            }
            let body = serde_json::to_value(review).expect("a Review always serializes");
            let same = |stored: &serde_json::Value| {
                ["project_id", "scenario_id", "change_id", "reviewer"]
                    .iter()
                    .all(|key| stored.get(key) == body.get(key))
                    && same_review_kind(stored, &body)
            };
            match scope.as_ref().and_then(|scope| scope.reviews.as_deref()) {
                Some(files) => crate::retry::repeats_latest_in(
                    files,
                    ledger_root,
                    None,
                    RecordKind::Review,
                    &body,
                    same,
                ),
                None => crate::retry::repeats_latest(
                    ledger_root,
                    None,
                    RecordKind::Review,
                    &body,
                    same,
                    None,
                ),
            }
        })
        .collect();
    // The id a skipped review keeps is the stored review's (module doc).
    let unchanged: Vec<(String, Option<String>, crate::retry::Existing)> = reviews
        .iter()
        .zip(&repeats)
        .filter_map(|((review, _), repeat)| {
            repeat.clone().map(|existing| {
                (
                    review.target().to_string(),
                    stored_review_id(ledger_root, &existing),
                    existing,
                )
            })
        })
        .collect();
    for (scenario, stored_id, existing) in &unchanged {
        let id = stored_id
            .as_deref()
            .map_or_else(String::new, |id| format!(" (review id {id})"));
        crate::say!(args.json, "{cmd}: unchanged — an identical review of {scenario} is already {}{id}; nothing written", existing.describe());
    }
    let reviews: Vec<(Review, String)> = reviews
        .into_iter()
        .zip(&repeats)
        .filter(|(_, repeat)| repeat.is_none())
        .map(|(review, _)| review)
        .collect();
    if reviews.is_empty() {
        if args.json {
            let wrote: Vec<ReviewEntry> = unchanged
                .iter()
                .map(|(scenario, stored_id, existing)| ReviewEntry {
                    location: existing.committed.clone(),
                    deduped: None,
                    scenario_id: Some(scenario.clone()),
                    review_id: stored_id.clone(),
                    unchanged: Some(true),
                })
                .collect();
            crate::json_out::mark_unchanged();
            crate::json_out::data(
                args.command(),
                &ReviewReport {
                    outcome: args.outcome.as_str(),
                    reviews: wrote,
                    blobs_stored: 0,
                },
            );
        }
        return 0;
    }

    // Store the bytes before any review is written (module doc): every
    // refusal is behind us, and a review must never name a blob the
    // store lacks. All or nothing (0.18 D1): a failed write removes what
    // this call wrote and stored.
    let only_reviews: Vec<Review> = reviews.iter().map(|(review, _)| review.clone()).collect();
    // The index refresh this writer owes happens with the first review, and none is owed where the records could be picked:
    // that needs an index that lags no `.feature` file.
    let mut owed = scope.is_none();
    let (stored, written) = match write_reviews(
        &repo,
        &gate_context.ctx.ledger_root,
        crate::evidence_attach::Attached {
            files: &files,
            attachments,
        },
        &only_reviews,
        &mut |tier, review| {
            if std::mem::take(&mut owed) {
                crate::inventory::refresh_stale_index(&repo, &cmd);
            }
            tier.write(review)
        },
    ) {
        Ok(landed) => landed,
        Err(error) => {
            let error = if reviews.len() > 1 && error.code() == "WRITE_FAILED" {
                error.hint(atip::Hint::text("no review is written: every review and blob this run wrote or stored was removed"))
            } else {
                error
            };
            return error.emit(&args.full(), args.json);
        }
    };
    crate::record_scope::wrote(&gate_context.ctx.ledger_root, RecordKind::Review);
    tolerance.say(&cmd);
    if !unseen.is_empty() {
        crate::warn_err!(
            "REVIEW_FIX_ABSENT",
            "{cmd}: the reviewed commit {} does not contain the fix of {}: the review is recorded and counts as the look at it; when the fix was not in what was read, review the commit that has it",
            commit.sha.as_str(),
            unseen.join(", ")
        );
    }
    for (_, pinned) in &reviews {
        crate::say!(args.json, "{pinned}");
    }
    if !files.is_empty() {
        crate::say!(
            args.json,
            "{}",
            crate::evidence_attach::stored_line(&args.full(), files.len(), stored)
        );
    }
    if !args.outcome.is_signed() {
        crate::say!(
            args.json,
            "{cmd}: outcome `{}` is recorded as a review gap, never as an approval",
            args.outcome.as_str()
        );
    }
    for ((location, deduped), (review, _)) in written.iter().zip(&reviews) {
        crate::say!(
            args.json,
            "{cmd}: {} ({}) — {}; review id {review_id} of {}",
            crate::served::wrote(location),
            if *deduped { "deduped" } else { "new" },
            crate::write_mode::DIRECT,
            review.target()
        );
    }
    let mut wrote: Vec<ReviewEntry> = written
        .iter()
        .zip(&reviews)
        .map(|((location, deduped), (review, _))| ReviewEntry {
            location: Some(location.clone()),
            deduped: Some(*deduped),
            scenario_id: Some(review.target().to_string()),
            review_id: Some(review_id.to_string()),
            unchanged: None,
        })
        .collect();
    wrote.extend(
        unchanged
            .iter()
            .map(|(scenario, stored_id, existing)| ReviewEntry {
                location: existing.committed.clone(),
                deduped: None,
                scenario_id: Some(scenario.clone()),
                review_id: stored_id.clone(),
                unchanged: Some(true),
            }),
    );
    let scope = match &args.change {
        Some(change) => crate::next::Scope::ChangeAlone(change.as_str().to_string()),
        None => crate::next::Scope::Scenarios(
            scenario_ids
                .iter()
                .map(|id| id.as_str().to_string())
                .collect(),
        ),
    };
    crate::next::finish(
        &repo,
        args.command(),
        &scope,
        false,
        args.json,
        &ReviewReport {
            outcome: args.outcome.as_str(),
            reviews: wrote,
            blobs_stored: stored,
        },
    );
    0
}

/// The `review_id` of the stored review `existing` names, when it has one.
fn stored_review_id(ledger_root: &Path, existing: &crate::retry::Existing) -> Option<String> {
    let bytes = std::fs::read(ledger_root.join(existing.committed.as_deref()?)).ok()?;
    let body: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    body.get("review_id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// `--verdict`'s `clap` value parser on `reviews brief`: one of the two plan verdicts, so the spec lists them as `possibleValues`.
pub fn plan_verdict_parser(
) -> impl clap::builder::TypedValueParser<Value = canon_model::PlanVerdict> {
    crate::cli_error::closed_set(
        canon_model::PlanVerdict::ALL
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        canon_model::PlanVerdict::parse,
    )
}

/// Surface slug error for `canon reviews surface <NAME>`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SurfaceSlugError {
    #[error("`{0}` is not a surface slug: use lowercase letters, digits, and single hyphens (e.g. `onboarding`, `checkout-sheet`)")]
    Malformed(String),
}

/// `canon reviews surface <NAME>`'s value parser: kebab-case slug (`^[a-z0-9]+(-[a-z0-9]+)*$`).
pub fn parse_surface_slug(s: &str) -> Result<String, SurfaceSlugError> {
    if !s.is_empty()
        && s.split('-').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    {
        Ok(s.to_string())
    } else {
        Err(SurfaceSlugError::Malformed(s.to_string()))
    }
}

/// `--verdict`'s `clap` value parser on `reviews surface`.
pub fn surface_verdict_parser() -> impl clap::builder::TypedValueParser<Value = SurfaceVerdict> {
    crate::cli_error::closed_set(
        SurfaceVerdict::ALL
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        SurfaceVerdict::parse,
    )
}

/// `--fidelity`'s `clap` value parser on `reviews surface`.
pub fn surface_fidelity_parser() -> impl clap::builder::TypedValueParser<Value = SurfaceFidelity> {
    crate::cli_error::closed_set(
        SurfaceFidelity::ALL
            .iter()
            .map(|v| v.as_str())
            .collect::<Vec<_>>(),
        SurfaceFidelity::parse,
    )
}

/// Whether a stored review record is the kind `body` is: plan (`plan`), surface (`surface`), or scenario/change.
/// Different review kinds never supersede each other in repeat detection.
fn same_review_kind(stored: &serde_json::Value, body: &serde_json::Value) -> bool {
    (
        stored.get("plan").is_some(),
        stored.get("surface").is_some(),
    ) == (body.get("plan").is_some(), body.get("surface").is_some())
}

/// The ledger's review directory can be written: made if absent, and not read-only. Refused with nothing written otherwise.
fn ensure_review_dir(ledger_root: &Path) -> Result<(), CliError> {
    let unwritable = |code: &'static str, message: String| {
        crate::cli_error::refused(code, message).hint(atip::Hint::text(crate::served::operators(
            "make the review directory writable, then run the command again; nothing was written",
        )))
    };
    let dir = ledger_root.join(format!("kind={}", RecordKind::Review.as_str()));
    match std::fs::create_dir_all(&dir).and_then(|()| std::fs::metadata(&dir)) {
        Ok(meta) if meta.permissions().readonly() => Err(unwritable(
            "WRITE_DENIED",
            format!("{} is read-only", dir.display()),
        )),
        Ok(_) => Ok(()),
        Err(e) => Err(unwritable(
            crate::read_cause::write_code_of_text(&e.to_string()),
            format!("cannot prepare {}: {e}", dir.display()),
        )),
    }
}

/// `canon reviews brief`'s arguments: one library path, the leaf's flags.
#[derive(Debug)]
pub struct PlanArgs {
    pub project_id: Option<ProjectId>,
    pub change: ChangeId,
    pub actor_id: String,
    pub round: u32,
    pub verdict: canon_model::PlanVerdict,
    /// `--digest`, as given: `<change>=sha256:<hex>`; absent, the noted text stands (0.62.3).
    pub digest: Option<String>,
    /// `--rev`: the commit the review pins.
    pub rev: String,
    /// `--escalation` (0.61): the human's decision an over-cap round rests on, stored only when it lifts the round.
    pub escalation: Option<String>,
    pub session_id: Option<SessionId>,
    pub reviewer_provider: Option<String>,
    pub reviewer_model: Option<String>,
    pub reviewer_harness: Option<String>,
    /// `--workflow` and `--step` (0.58): the tag the plan review carries.
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub json: bool,
}

/// `canon reviews brief` data: [`ReviewReport`] of the one review, with the review's id, round, verdict and the digest it binds.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewBriefReport {
    #[serde(flatten)]
    pub report: ReviewReport,
    /// The id the review carries: this run's for a review it wrote, the stored review's for an identical one it found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    pub round: u32,
    /// `approve` or `revise`.
    pub verdict: &'static str,
    /// The brief digest the review binds (`sha256:<hex>`).
    pub digest: String,
    /// The brief's title (its `# ` heading), named beside that digest (0.62.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl crate::reports::Report for ReviewBriefReport {
    /// 1.1: `title` (0.62.3). 1.2: `asked` (0.63.1, removed in 0.77.0).
    const SCHEMA_VERSION: &'static str = "1.2";
}

/// The digest `--digest` names for `change`: `<change>=sha256:<digest>`, the change the operand's. Whether the digest is the brief's now is the next check's
/// (`RELAY_DIGEST_STALE`), as for a relayed approval.
pub(crate) fn plan_digest_of(change: &ChangeId, given: &str) -> Result<String, CliError> {
    let digest = given
        .split_once('=')
        .filter(|(named, digest)| *named == change.as_str() && crate::short::is_digest(digest))
        .map(|(_, digest)| digest.to_string());
    digest.ok_or_else(|| {
        crate::cli_error::refused(
            "INPUT_INVALID",
            "--digest takes `<change>=sha256:<digest>`, the change being the one reviewed",
        )
        .reason("INVALID_VALUE")
        .field("/digest")
        .hint(atip::Hint::text(
            "copy the `digest:` line `canon briefs get <change> --body` printed, after `<change>=`",
        ))
    })
}

/// The digest a plan review that names none binds (0.62.3): the text `briefs get --body` showed the reviewing session.
/// What another session was shown is not the reviewer's reading, so without one the call asks for `--digest`, as it
/// always did.
fn noted_digest(
    repo: &Path,
    change: &ChangeId,
    session: Option<&SessionId>,
) -> Result<String, CliError> {
    crate::shown::own_brief(repo, change.as_str(), session.map(SessionId::as_str)).ok_or_else(|| {
        crate::cli_error::refused(
            "INPUT_INVALID",
            "digest is required: canon noted no text of this brief as shown to the reviewing session",
        )
        .reason("MISSING_ARGUMENT")
        .field("/digest")
        .hint(atip::Hint::text(
            "run `canon briefs get <change> --body` in the reviewing session and read it (with CANON_SESSION=<its session> when you pass --session), or pass --digest <change>=<the digest it printed>",
        ))
    })
}

/// `reviews brief --escalation`'s shape (0.61), a validator: one line in one of the three shapes. Whether it lifts
/// anything reads the policy, so [`run_brief`] judges that after the state checks.
pub(crate) fn check_escalation(escalation: Option<&str>) -> Result<(), CliError> {
    crate::round_cap::check_shape(escalation, "REVIEW_ARGUMENT_INVALID")
}

/// `canon reviews brief` (module doc, 0.46): one plan review of `change`'s brief, bound to the contract digest the reviewer read. The brief must exist and be
/// open (`BRIEF_NOT_FOUND`, `CHANGE_CONFLICT`), the digest must be the brief's now (`RELAY_DIGEST_STALE`); every refusal writes nothing. The review's
/// provenance is the brief's own path (the thing reviewed), its `pin` the commit of `--rev`, and it records what it read of the brief (`brief_read`, 0.62), no pins, code tree or dirty flag.
/// A repeat of the latest plan review by this reviewer is `unchanged`. Returns the process exit code.
pub fn run_brief(repo: &Path, args: &PlanArgs) -> u8 {
    const COMMAND: &str = "canon reviews brief";
    let given = args.digest.as_deref();
    let given = match given
        .map(|given| plan_digest_of(&args.change, given))
        .transpose()
    {
        Ok(given) => given,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    // The session is the reviewer's own (0.57): `--session`, else `CANON_SESSION`, else the harness's, so a delegated approval can compare it
    // with the sessions that wrote the brief (`SELF_REVIEW`). `validators::check` refused a call with none before this ran.
    let session = match crate::authors::resolve_session(
        args.session_id.as_ref(),
        crate::authors::SessionUse::PlanReview,
    ) {
        Ok(session) => session,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let repo = resolve_repo_root(repo);
    let digest =
        match given.map_or_else(|| noted_digest(&repo, &args.change, Some(&session.id)), Ok) {
            Ok(digest) => digest,
            Err(error) => return error.emit(COMMAND, args.json),
        };
    // The review round cap (0.61): read before any state, and refused when it cannot be read. An escalation the cap does
    // not call for is refused here, from the policy and the arguments alone, so a repeat never hides it.
    let cap = match crate::round_cap::read_cap(&repo).and_then(|cap| {
        crate::round_cap::check_escalation_needed(
            cap,
            args.round,
            args.escalation.as_deref(),
            "REVIEW_ARGUMENT_INVALID",
        )
        .map(|()| cap)
    }) {
        Ok(cap) => cap,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    if let Err(error) = crate::artifacts::storage_of(&repo) {
        return error.emit(COMMAND, args.json);
    }
    let mut tolerance = Tolerance::of(&repo);
    // judged on the records the change turns on (#374)
    let (checked, scope_of_change) =
        match crate::brief_check::check_change_for(&repo, &args.change, &mut tolerance) {
            Ok(checked) => checked,
            Err(error) => return error.emit(COMMAND, args.json),
        };
    let records = &scope_of_change.records;
    let states = crate::change_state::states_in(records);
    if let Some(error) = crate::change_state::closed_refusal(&states, &checked.change) {
        return error.emit(COMMAND, args.json);
    }
    let path = repo.join(&checked.brief);
    let text = match canon_store::eio::read_to_string(&path) {
        Ok(text) => text,
        Err(e) => {
            return crate::read_cause::brief_unreadable(crate::cli_error::failed(
                crate::read_cause::brief_code(&e),
                format!("cannot read `{}`: {e}", checked.brief),
            ))
            .emit(COMMAND, args.json)
        }
    };
    let (now, read) = match crate::brief_bind::bind(&repo, &text) {
        Ok(bound) => bound,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let named = match crate::shown::named(&repo, args.change.as_str(), &path, &digest, &now) {
        Ok(named) => named,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    if !named.eq_ignore_ascii_case(&now) {
        return crate::cli_error::refused("RELAY_DIGEST_STALE", format!("{} is {now} now, but the reviewer read {digest}; a plan review binds to the brief as it was read, so nothing was recorded", checked.brief))
            .field("/digest").hint(atip::Hint::text(format!("run `canon briefs get {0} --body` again, read the brief as it is, and record the review again", args.change.as_str())))
            .emit(COMMAND, args.json);
    }
    // What is stored, reported and compared later is the digest as the brief hashes now, never the caller's spelling of it.
    let digest = now;
    let judge = Judge::with_required(&repo, &checked.change, read.required.clone());
    if let Some(issue) = crate::authors::check_attribution(&repo, &checked.change, &judge, &text) {
        return crate::cli_error::refused("BRIEF_INVALID", issue.message(&checked.change, &digest))
            .reason("UNATTRIBUTED")
            .hint(atip::Hint::text(issue.hint(&checked.change)))
            .emit(COMMAND, args.json);
    }
    let gate_ctx = GateCtx::from_repo(&repo);
    let project_id = match crate::inventory::resolve_project_id(
        &repo,
        args.project_id.as_ref(),
        "REVIEW_ARGUMENT_INVALID",
        COMMAND,
        args.json,
    ) {
        Ok(id) => id,
        Err(code) => return code,
    };
    let pin = match crate::git_rev::resolve_rev(&repo, &args.rev).and_then(|sha| {
        canon_model::Sha::parse(&sha).map_err(|e| {
            crate::cli_error::refused(
                "COMMIT_REQUIRED",
                format!(
                    "`{}` resolves to `{sha}`, which is not a 40-digit sha: {e}",
                    args.rev
                ),
            )
        })
    }) {
        Ok(sha) => sha,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let tag = match crate::workflow::commands::check_tag_over(
        &repo,
        records,
        args.workflow.as_deref(),
        args.step.as_deref(),
        std::slice::from_ref(&checked.change),
        &mut tolerance,
    ) {
        Ok(tag) => tag,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let reviewer_role = RoleId::parse("reviewer").expect("`reviewer` is a role id");
    let actor = session.attribute(crate::role::attributed(
        &args.actor_id,
        Some(&reviewer_role),
        None,
    ));
    let plan_authority = crate::authority::for_policy(&repo);
    let ask = crate::round_cap::Ask {
        change: &checked.change,
        stage: canon_model::FindingStage::Plan,
        round: args.round,
        cap,
        escalation: args.escalation.as_deref(),
        digest: Some(&digest),
    };
    let escalation = match crate::round_cap::escalation_to_store(
        &ask,
        &args.actor_id,
        "REVIEW_ARGUMENT_INVALID",
        |cap| {
            let ledger_root = &gate_ctx.ledger_root;
            crate::round_cap::RoundState::read(ledger_root, records, &checked.change, cap, false)
        },
    ) {
        Ok(escalation) => escalation,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let mut review = Review::for_plan(
        Envelope::current(RecordKind::Review, Utc::now(), actor)
            .with_authority(plan_authority)
            .with_activity(canon_model::envelope::RecordActivity::PlanReview),
        project_id,
        checked.change.clone(),
        &args.actor_id,
        pin.as_str(),
        ProvenanceRef::OriginalSpecRef(checked.brief.clone()),
        canon_model::PlanReview {
            round: args.round,
            verdict: args.verdict,
            digest: digest.clone(),
            escalation,
        },
    )
    .with_review_id(ReviewId::new());
    review.commit_defaulted = crate::served::filled_commit(&args.rev);
    // An approving review records the pinned citations and the structural `brief.no-kind` answers it read.
    let approving = args.verdict == canon_model::PlanVerdict::Approve;
    let pins = checked.evaluation.pins.filter(|_| approving);
    if let Err(error) = crate::brief_words::Words::read(&repo) {
        return error.emit(COMMAND, args.json);
    }
    let unix = text.replace("\r\n", "\n").replace('\r', "\n");
    let parsed = canon_ingest::brief::parse(&unix);
    let answers = Some(crate::brief_words::answers(&parsed))
        .filter(|answers| approving && !answers.is_empty());
    review.brief_read = Some(canon_model::files::brief::BriefRead {
        pins,
        answers,
        risk_lines: None,
        ..read
    });
    review.reviewer_provider.clone_from(&args.reviewer_provider);
    review.reviewer_model.clone_from(&args.reviewer_model);
    review.reviewer_harness.clone_from(&args.reviewer_harness);
    if let Some((workflow, step)) = &tag {
        review = review.with_workflow_tag(workflow, step);
    }

    let ledger_root = &gate_ctx.ledger_root;
    let body = serde_json::to_value(&review).expect("a Review always serializes");
    let same_subject = |stored: &serde_json::Value| {
        ["project_id", "scenario_id", "change_id", "reviewer"]
            .iter()
            .all(|key| stored.get(key) == body.get(key))
            && same_review_kind(stored, &body)
    };
    let kind = RecordKind::Review;
    let repeat = match &scope_of_change.reviews {
        Some(files) => {
            crate::retry::repeats_latest_in(files, ledger_root, None, kind, &body, same_subject)
        }
        None => crate::retry::repeats_latest(ledger_root, None, kind, &body, same_subject, None),
    };
    let scope = crate::next::Scope::ChangeAlone(checked.change.as_str().to_string());
    let title = crate::brief_approve::brief_title(&text);
    let report = |entry: ReviewEntry, review_id: Option<String>| ReviewBriefReport {
        report: ReviewReport {
            outcome: "signed",
            reviews: vec![entry],
            blobs_stored: 0,
        },
        review_id,
        round: args.round,
        verdict: args.verdict.as_str(),
        digest: digest.clone(),
        title: title.clone(),
    };
    // An approving review lets the approval of its text by the names in it (0.62.3), so a new one is recorded over none.
    // One already recorded stands: a repeat of it writes nothing and is not refused.
    if repeat.is_none() && args.verdict == canon_model::PlanVerdict::Approve {
        let named = checked
            .evaluation
            .findings
            .iter()
            .filter(|finding| crate::brief_check::names_code(finding))
            .map(|finding| format!("{} line {}", finding.rule, finding.line))
            .collect::<Vec<_>>();
        if !named.is_empty() {
            return crate::cli_error::refused("BRIEF_INVALID", format!("{} names code, so no approving review of it is recorded: {}; take each name out of the text or list it on the `User names:` line of a contract section, and remove a `waive` of `prose.code-citation`; a review with `--verdict revise` is recorded as the brief stands", checked.brief, named.join(", ")))
                .reason("BLOCKERS")
                .hint(atip::Hint::text("run `canon briefs check` to read the findings; the author edits the brief and runs `canon briefs attribute`, or the reviewer records `--verdict revise`"))
                .emit(COMMAND, args.json);
        }
    }
    if let Some(existing) = repeat {
        let stored_id = stored_review_id(ledger_root, &existing);
        crate::say!(
            args.json,
            "{COMMAND}: unchanged — an identical plan review of {} is already {}; nothing written",
            checked.change.as_str(),
            existing.describe()
        );
        let entry = ReviewEntry {
            location: existing.committed,
            deduped: None,
            scenario_id: Some(checked.change.as_str().to_string()),
            review_id: stored_id.clone(),
            unchanged: Some(true),
        };
        crate::json_out::mark_unchanged();
        crate::next::finish(
            &repo,
            "reviews brief",
            &scope,
            false,
            args.json,
            &report(entry, stored_id),
        );
        return 0;
    }
    // The cap and the backward rule (0.61), after the identical repeat; the rounds are read only under a cap. The plan
    // stage is the plan reviews and the plan-stage findings together.
    let state = match cap {
        // No finding promote follows a plan review, so a staged finding that does not read refuses it.
        Some(cap) => {
            match crate::round_cap::RoundState::read(ledger_root, records, ask.change, cap, false) {
                Ok(state) => Some(state),
                Err(error) => return error.emit(COMMAND, args.json),
            }
        }
        None => None,
    };
    // The backward rule compares the digests as recorded. A review at this round that still stands for the brief holds it
    // under another spelling (0.61's whole-file digest), so its round may be repeated (0.62).
    let held = state.as_ref().and_then(|state| {
        state
            .plan_reviews_at(&checked.change, args.round)
            .find(|review| {
                matches!(
                    crate::delegation::review_standing(&judge, review, &text),
                    Standing::Stands { .. }
                )
            })
            .and_then(|review| review.plan.as_ref())
    });
    let ask = crate::round_cap::Ask {
        digest: Some(held.map_or(digest.as_str(), |plan| plan.digest.as_str())),
        ..ask
    };
    if let Err(error) = crate::round_cap::check(&ask, state.as_ref(), &mut tolerance) {
        return error.emit(COMMAND, args.json);
    }
    review.envelope.advisory = tolerance.mark();
    if let Err(error) = ensure_review_dir(ledger_root) {
        return error.emit(COMMAND, args.json);
    }
    let receipt = match GitTier::new(ledger_root).write(&review) {
        Ok(receipt) => receipt,
        Err(e) => return crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit(COMMAND, args.json),
    };
    tolerance.say(COMMAND);
    let review_id = review.review_id.map(|id| id.to_string());
    crate::say!(
        args.json,
        "{COMMAND}: {} ({}) — {}; plan review round {} {} of {} at {digest}; review id {}{}",
        crate::served::wrote(&receipt.location),
        if receipt.deduped { "deduped" } else { "new" },
        crate::write_mode::DIRECT,
        args.round,
        args.verdict.as_str(),
        checked.change.as_str(),
        review_id.as_deref().unwrap_or_default(),
        crate::brief_approve::titled(title.as_deref())
    );
    let entry = ReviewEntry {
        location: Some(receipt.location),
        deduped: Some(receipt.deduped),
        scenario_id: Some(checked.change.as_str().to_string()),
        review_id: review_id.clone(),
        unchanged: None,
    };
    crate::next::finish(
        &repo,
        "reviews brief",
        &scope,
        false,
        args.json,
        &report(entry, review_id),
    );
    0
}

/// `canon reviews surface`'s arguments.
#[derive(Debug)]
pub struct SurfaceArgs {
    pub surface: String,
    pub subjects: Vec<SubjectId>,
    pub verdict: SurfaceVerdict,
    pub fidelity: SurfaceFidelity,
    pub exceptions: Vec<String>,
    pub code_scopes: Vec<String>,
    pub note: Option<String>,
    pub project_id: Option<ProjectId>,
    pub actor_id: String,
    pub rev: String,
    pub session_id: Option<SessionId>,
    pub reviewer_provider: Option<String>,
    pub reviewer_model: Option<String>,
    pub reviewer_harness: Option<String>,
    pub workflow: Option<String>,
    pub step: Option<String>,
    pub json: bool,
}

/// `canon reviews surface` data.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSurfaceReport {
    #[serde(flatten)]
    pub report: ReviewReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    pub surface: String,
    pub subjects: Vec<String>,
    pub verdict: &'static str,
    pub fidelity: &'static str,
    pub meaning_digest: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub code_scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub subject_verdicts: BTreeMap<String, &'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl crate::reports::Report for ReviewSurfaceReport {}

fn parse_surface_exceptions(
    subjects: &[SubjectId],
    exceptions: &[String],
) -> Result<BTreeMap<SubjectId, SurfaceVerdict>, CliError> {
    let mut out = BTreeMap::new();
    for entry in exceptions {
        let Some((raw_subject, raw_verdict)) = entry.split_once('=') else {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` must be `<subject-id>=<pass|reject>`"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
            .hint(atip::Hint::text(
                "write `--except <subject-id>=pass` or `--except <subject-id>=reject` for a subject listed in `--subjects`",
            )));
        };
        let subject_id = SubjectId::parse(raw_subject).map_err(|e| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` has invalid subject id `{raw_subject}`: {e}"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
        })?;
        let verdict = SurfaceVerdict::parse(raw_verdict).map_err(|e| {
            crate::cli_error::refused(
                "INPUT_INVALID",
                format!("`--except {entry}` has invalid verdict `{raw_verdict}`: {e}"),
            )
            .reason("INVALID_VALUE")
            .field("/except")
        })?;
        if !subjects.contains(&subject_id) {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "`--except {entry}` names subject `{}`, which is not in `--subjects`",
                    subject_id.as_str()
                ),
            )
            .reason("INVALID_VALUE")
            .field("/except")
            .hint(atip::Hint::text(
                "include the subject in `--subjects` or remove it from `--except`",
            )));
        }
        if out.insert(subject_id.clone(), verdict).is_some() {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "duplicate `--except` override for subject `{}`",
                    subject_id.as_str()
                ),
            )
            .reason("INVALID_VALUE")
            .field("/except"));
        }
    }
    Ok(out)
}

fn validate_surface_inputs(
    subjects: &[SubjectId],
    verdict: SurfaceVerdict,
    fidelity: SurfaceFidelity,
    exceptions: &[String],
    note: Option<&str>,
) -> Result<(BTreeMap<SubjectId, SurfaceVerdict>, Option<String>), CliError> {
    let overrides = parse_surface_exceptions(subjects, exceptions)?;
    let any_pass =
        verdict == SurfaceVerdict::Pass || overrides.values().any(|v| *v == SurfaceVerdict::Pass);
    if any_pass && fidelity == SurfaceFidelity::NotShown {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--verdict pass` (or `--except <subject>=pass`) cannot be paired with `--fidelity not-shown`: a surface that was not shown cannot pass review",
        )
        .reason("INVALID_VALUE")
        .field("/fidelity")
        .hint(atip::Hint::text(
            "use `--fidelity shown` (or `--fidelity partly` with `--note`) for a pass, or `--verdict reject` when the surface could not be shown",
        )));
    }
    let clean_note = match note {
        Some(raw) => {
            if raw.contains(['\n', '\r']) || raw.trim().is_empty() {
                return Err(crate::cli_error::refused(
                    "INPUT_INVALID",
                    "`--note` must be one non-blank line",
                )
                .reason("INVALID_VALUE")
                .field("/note"));
            }
            Some(raw.trim().to_string())
        }
        None => None,
    };
    if (verdict == SurfaceVerdict::Reject || fidelity != SurfaceFidelity::Shown)
        && clean_note.is_none()
    {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            "`--note` is required when `--verdict` is `reject` or `--fidelity` is not `shown`",
        )
        .reason("MISSING_ARGUMENT")
        .field("/note")
        .hint(atip::Hint::text(
            "add `--note \"<what was observed or missing>\"`",
        )));
    }
    Ok((overrides, clean_note))
}

/// Pure argument validation for `canon reviews surface` (invoked before touching the repository).
pub(crate) fn check_surface_args(
    args: &crate::cli::review::ReviewSurfaceArgs,
) -> Result<(), CliError> {
    validate_surface_inputs(
        &args.subjects,
        args.verdict,
        args.fidelity,
        &args.exceptions,
        args.note.as_deref(),
    )
    .map(|_| ())
}

/// `canon reviews surface <NAME>`: record a surface-level review covering one or more subjects.
pub fn run_surface(repo: &Path, args: &SurfaceArgs) -> u8 {
    const COMMAND: &str = "canon reviews surface";
    let (subject_verdicts, note) = match validate_surface_inputs(
        &args.subjects,
        args.verdict,
        args.fidelity,
        &args.exceptions,
        args.note.as_deref(),
    ) {
        Ok(valid) => valid,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let resolved_session = match crate::authors::resolve_optional_session(args.session_id.as_ref())
    {
        Ok(session) => session,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let repo = resolve_repo_root(repo);
    if let Err(error) = crate::artifacts::storage_of(&repo) {
        return error.emit(COMMAND, args.json);
    }
    let project_id = match crate::inventory::resolve_project_id(
        &repo,
        args.project_id.as_ref(),
        "REVIEW_ARGUMENT_INVALID",
        COMMAND,
        args.json,
    ) {
        Ok(id) => id,
        Err(code) => return code,
    };
    let pin = match crate::git_rev::resolve_rev(&repo, &args.rev).and_then(|sha| {
        canon_model::Sha::parse(&sha).map_err(|e| {
            crate::cli_error::refused(
                "COMMIT_REQUIRED",
                format!(
                    "`{}` resolves to `{sha}`, which is not a 40-digit sha: {e}",
                    args.rev
                ),
            )
        })
    }) {
        Ok(sha) => sha,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let gate_ctx = GateCtx::from_repo(&repo);
    let gate_context = match GateContext::load(gate_ctx, &SchemaRegistry::load(), Utc::now()) {
        Ok(mut ctx) => {
            crate::inventory::overlay_stale_index(&mut ctx);
            ctx
        }
        Err(e) => return crate::read_cause::repo_error(e.to_string()).emit(COMMAND, args.json),
    };
    let mut unique_subjects: Vec<SubjectId> = Vec::with_capacity(args.subjects.len());
    for id in &args.subjects {
        if !unique_subjects.contains(id) {
            unique_subjects.push(id.clone());
        }
    }
    let latest_subjects = canon_gate::spec_coverage::latest_subjects(&gate_context);
    for id in &unique_subjects {
        if !latest_subjects.iter().any(|s| &s.subject_id == id) {
            return crate::cli_error::refused(
                "SUBJECT_NOT_FOUND",
                format!("subject `{}` does not exist", id.as_str()),
            )
            .field("/subjects")
            .hint(atip::Hint::text(
                "create the subject with `canon subjects create` or check existing ids with `canon status`",
            ))
            .emit(COMMAND, args.json);
        }
    }
    let mut changes: Vec<ChangeId> = Vec::new();
    for id in &unique_subjects {
        if let Some(subject) = latest_subjects.iter().find(|s| &s.subject_id == id) {
            for change in canon_gate::spec_coverage::subject_change_ids(&gate_context, subject) {
                if !changes.contains(&change) {
                    changes.push(change);
                }
            }
        }
    }
    let mut tolerance = Tolerance::of(&repo);
    let tag = match crate::workflow::commands::check_tag(
        &repo,
        args.workflow.as_deref(),
        args.step.as_deref(),
        &changes,
        &mut tolerance,
    ) {
        Ok(tag) => tag,
        Err(error) => return error.emit(COMMAND, args.json),
    };
    let passing_subjects: Vec<&SubjectId> = unique_subjects
        .iter()
        .filter(|id| {
            subject_verdicts.get(*id).copied().unwrap_or(args.verdict) == SurfaceVerdict::Pass
        })
        .collect();
    if !passing_subjects.is_empty() {
        if let Some(reviewer_session) = &resolved_session {
            let indexed = canon_gate::spec_coverage::all_scenarios(&gate_context);
            let mut target_scenarios = Vec::new();
            let mut passing_changes = Vec::new();
            for id in &passing_subjects {
                target_scenarios.extend(canon_gate::spec_coverage::subject_scenarios(
                    &gate_context,
                    id,
                ));
                if let Some(subject) = latest_subjects.iter().find(|s| &s.subject_id == *id) {
                    for change in
                        canon_gate::spec_coverage::subject_change_ids(&gate_context, subject)
                    {
                        if !passing_changes.contains(&change) {
                            passing_changes.push(change);
                        }
                    }
                }
            }
            let mut blocked_sessions =
                collect_authoring_sessions(&repo, &gate_context, None, &target_scenarios, &indexed);
            for change in &passing_changes {
                blocked_sessions.extend(collect_authoring_sessions(
                    &repo,
                    &gate_context,
                    Some(change),
                    &[],
                    &indexed,
                ));
            }
            if blocked_sessions.contains(reviewer_session.id.as_str()) {
                return crate::cli_error::refused(
                    "REVIEW_DENIED",
                    format!(
                        "session `{}` attested evidence or authored a brief for a subject covered by surface `{}`; a passing surface review must come from an independent session",
                        reviewer_session.id.as_str(),
                        args.surface
                    ),
                )
                .reason("SELF_REVIEW")
                .hint(atip::Hint::text(
                    "have an independent reviewer in a separate session run `canon reviews surface`",
                ))
                .emit(COMMAND, args.json);
            }
        }
    }
    let meaning_digest = canon_gate::exception_status::compute_surface_meaning_digest(
        &gate_context,
        &repo,
        &unique_subjects,
    );
    let mut code_scopes: Vec<String> = Vec::new();
    for scope in &args.code_scopes {
        let trimmed = scope.trim();
        if !trimmed.is_empty() && !code_scopes.iter().any(|s| s == trimmed) {
            code_scopes.push(trimmed.to_string());
        }
    }
    let surface_payload = SurfaceReview {
        surface: args.surface.clone(),
        subjects: unique_subjects.clone(),
        verdict: args.verdict,
        subject_verdicts: subject_verdicts.clone(),
        fidelity: args.fidelity,
        meaning_digest: meaning_digest.clone(),
        code_scopes: code_scopes.clone(),
        note: note.clone(),
    };
    let reviewer_role = RoleId::parse("reviewer").expect("`reviewer` is a role id");
    let mut actor = crate::role::attributed(&args.actor_id, Some(&reviewer_role), None);
    if let Some(session) = resolved_session {
        actor = session.attribute(actor);
    }
    let authority = crate::authority::for_policy(&repo);
    let mut review = Review::for_surface(
        Envelope::current(RecordKind::Review, Utc::now(), actor)
            .with_authority(authority)
            .with_activity(canon_model::envelope::RecordActivity::ChangeReview),
        project_id,
        &args.actor_id,
        pin.as_str(),
        ProvenanceRef::OriginalSpecRef(format!("surface:{}", args.surface)),
        surface_payload,
    )
    .with_review_id(ReviewId::new());
    review.commit_defaulted = crate::served::filled_commit(&args.rev);
    review.reviewer_provider.clone_from(&args.reviewer_provider);
    review.reviewer_model.clone_from(&args.reviewer_model);
    review.reviewer_harness.clone_from(&args.reviewer_harness);
    if let Some((workflow, step)) = &tag {
        review = review.with_workflow_tag(workflow, step);
    }

    let ledger_root = &gate_context.ctx.ledger_root;
    let body = serde_json::to_value(&review).expect("a Review always serializes");
    let same_subject = |stored: &serde_json::Value| {
        stored.get("project_id") == body.get("project_id")
            && stored.get("reviewer") == body.get("reviewer")
            && stored.get("surface").and_then(|s| s.get("surface"))
                == body.get("surface").and_then(|s| s.get("surface"))
            && same_review_kind(stored, &body)
    };
    let repeat = crate::retry::repeats_latest(
        ledger_root,
        None,
        RecordKind::Review,
        &body,
        same_subject,
        None,
    );
    let subject_strings: Vec<String> = unique_subjects
        .iter()
        .map(|id| id.as_str().to_string())
        .collect();
    let verdict_strings: BTreeMap<String, &'static str> = subject_verdicts
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.as_str()))
        .collect();
    let scope = crate::next::Scope::Repo;
    let build_report = |entry: ReviewEntry, review_id: Option<String>| ReviewSurfaceReport {
        report: ReviewReport {
            outcome: "signed",
            reviews: vec![entry],
            blobs_stored: 0,
        },
        review_id,
        surface: args.surface.clone(),
        subjects: subject_strings.clone(),
        verdict: args.verdict.as_str(),
        fidelity: args.fidelity.as_str(),
        meaning_digest: meaning_digest.clone(),
        code_scopes: code_scopes.clone(),
        subject_verdicts: verdict_strings.clone(),
        note: note.clone(),
    };
    if let Some(existing) = repeat {
        let stored_id = stored_review_id(ledger_root, &existing);
        crate::say!(
            args.json,
            "{COMMAND}: unchanged — an identical surface review of {} is already {}; nothing written",
            args.surface,
            existing.describe()
        );
        let entry = ReviewEntry {
            location: existing.committed,
            deduped: None,
            scenario_id: Some(args.surface.clone()),
            review_id: stored_id.clone(),
            unchanged: Some(true),
        };
        crate::json_out::mark_unchanged();
        crate::next::finish(
            &repo,
            "reviews surface",
            &scope,
            false,
            args.json,
            &build_report(entry, stored_id),
        );
        return 0;
    }
    review.envelope.advisory = tolerance.mark();
    if let Err(error) = ensure_review_dir(ledger_root) {
        return error.emit(COMMAND, args.json);
    }
    let receipt = match GitTier::new(ledger_root).write(&review) {
        Ok(receipt) => receipt,
        Err(e) => {
            return crate::cli_error::refused("WRITE_FAILED", e.to_string())
                .hint(atip::Hint::text(crate::served::operators(
                    "check that the path is writable and the disk has room, then run the command again",
                )))
                .emit(COMMAND, args.json);
        }
    };
    tolerance.say(COMMAND);
    let review_id = review.review_id.map(|id| id.to_string());
    crate::say!(
        args.json,
        "{COMMAND}: {} ({}) — {}; surface review of {} ({}, fidelity {}) covering [{}] at {meaning_digest}; review id {}",
        crate::served::wrote(&receipt.location),
        if receipt.deduped { "deduped" } else { "new" },
        crate::write_mode::DIRECT,
        args.surface,
        args.verdict.as_str(),
        args.fidelity.as_str(),
        subject_strings.join(", "),
        review_id.as_deref().unwrap_or_default(),
    );
    let entry = ReviewEntry {
        location: Some(receipt.location),
        deduped: Some(receipt.deduped),
        scenario_id: Some(args.surface.clone()),
        review_id: review_id.clone(),
        unchanged: None,
    };
    crate::next::finish(
        &repo,
        "reviews surface",
        &scope,
        false,
        args.json,
        &build_report(entry, review_id),
    );
    0
}

/// The brief of the chore change `change` as it is now, for a change-level
/// review to pin. A change with no brief in the repository, or a brief that
/// is not a chore's, is refused with the reason.
fn chore_brief_text(repo: &Path, change: &ChangeId) -> Result<String, String> {
    let path = crate::brief::canon_brief(repo, change).ok_or_else(|| {
        format!(
            "change `{}` has no brief in the repository",
            change.as_str()
        )
    })?;
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "cannot read the brief of change `{}` ({}): {e}",
            change.as_str(),
            path.display()
        )
    })?;
    if !crate::brief_check::is_chore(&text) {
        return Err(format!("change `{}` is not a chore: its brief does not mark it one, and a feature is reviewed per scenario", change.as_str()));
    }
    Ok(text)
}

/// Write `reviews` all or nothing (0.18 D1): check the committed review
/// directory can be written, store `files` under the store lock, then
/// write each review through `write` (`GitTier::write` outside tests).
/// A failed write removes every review this call wrote (a deduped one
/// already existed and stays) and every blob it newly stored, and is
/// returned as the error. `Ok` is the blobs newly stored and each
/// review's `(location, deduped)`.
fn write_reviews(
    repo: &Path,
    ledger_root: &Path,
    attached: crate::evidence_attach::Attached<'_>,
    reviews: &[Review],
    write: &mut dyn FnMut(
        &GitTier,
        &Review,
    )
        -> Result<canon_store::tier::WriteReceipt, canon_store::tier::StoreError>,
) -> Result<(usize, Vec<(String, bool)>), CliError> {
    const WRITE_HINT: &str =
        "check that the path is writable and the disk has room, then run the command again";
    let refused = |(file, e): (
        &crate::evidence_attach::BoundFile,
        canon_gate::artifact_store::ArtifactStoreError,
    )| {
        let message = format!(
            "could not store {} in the artifact store: {e} ({})",
            file.resolved.display(),
            e.hint()
        );
        store_refusal(&e, message)
    };
    crate::evidence_attach::require_store(repo, attached).map_err(refused)?;
    ensure_review_dir(ledger_root)?;
    let held = crate::evidence_attach::store_files_held(repo, attached).map_err(refused)?;
    let committed = GitTier::new(ledger_root);
    let mut written: Vec<(String, bool)> = Vec::new();
    for review in reviews {
        match write(&committed, review) {
            Ok(receipt) => written.push((receipt.location, receipt.deduped)),
            Err(e) => {
                for (location, deduped) in &written {
                    if !deduped {
                        let _ = std::fs::remove_file(ledger_root.join(location));
                    }
                }
                if !written.is_empty() {
                    crate::ledger::restore_after_rollback(ledger_root, RecordKind::Review);
                }
                held.rollback();
                if reviews.len() == 1 {
                    return Err(crate::cli_error::refused("WRITE_FAILED", e.to_string())
                        .hint(atip::Hint::text(crate::served::operators(WRITE_HINT))));
                }
                return Err(crate::cli_error::refused(
                    "WRITE_FAILED",
                    format!(
                        "writing review {} of {} failed: {e}",
                        written.len() + 1,
                        reviews.len()
                    ),
                )
                .hint(atip::Hint::text(crate::served::operators(WRITE_HINT))));
            }
        }
    }
    Ok((held.stored(), written))
}

/// The refusal of a review whose bound file could not be stored: `REVIEW_ARTIFACT_STALE` for a file that changed while it was read, the code of
/// the artifact store (exit 2) when the store could not be used before anything was written, `ARTIFACTS_STORE_FAILED` (exit 1) when a write to it failed.
fn store_refusal(e: &canon_gate::artifact_store::ArtifactStoreError, message: String) -> CliError {
    match e {
        canon_gate::artifact_store::ArtifactStoreError::Changed { .. } => {
            crate::cli_error::refused("REVIEW_ARTIFACT_STALE", message)
                .hint(atip::Hint::text(e.hint()))
        }
        _ if crate::artifacts::before_first_write(e) => crate::artifacts::store_refusal(e, message),
        _ => crate::cli_error::refused("ARTIFACTS_STORE_FAILED", message)
            .hint(atip::Hint::text(e.hint())),
    }
}

#[cfg(test)]
mod tests {
    use canon_model::{EvidenceRecord, EvidenceVerdict, Scenario};
    use canon_store::storage::Attachments;
    use canon_store::tier::TierQuery;
    use tempfile::TempDir;

    use super::*;

    /// atip.codesplit.02: a bound file that changed while it was read is `REVIEW_ARTIFACT_STALE` (exit 2, not retryable: the same bytes bind
    /// once what produced the file is run again); a store that could not be used before anything was written keeps the store's own code, and a
    /// write that failed is `ARTIFACTS_STORE_FAILED` (exit 1).
    #[test]
    fn atip_codesplit_02_a_bound_file_that_changed_is_review_artifact_stale() {
        use canon_gate::artifact_store::ArtifactStoreError;
        let changed = ArtifactStoreError::Changed {
            expected: "sha256:a".to_string(),
            actual: "sha256:b".to_string(),
        };
        let stale = store_refusal(&changed, "m".to_string());
        assert_eq!(
            (stale.code(), stale.exit(), stale.retryable()),
            ("REVIEW_ARTIFACT_STALE", 2, false)
        );
        let unsafe_dir = store_refusal(&ArtifactStoreError::UnsafeStoreDir, "m".to_string());
        assert_eq!(
            (unsafe_dir.code(), unsafe_dir.exit()),
            ("ARTIFACTS_STORE_INVALID", 2)
        );
        let failed = store_refusal(
            &ArtifactStoreError::Io(std::io::Error::from_raw_os_error(28)),
            "m".to_string(),
        );
        assert_eq!(
            (failed.code(), failed.exit()),
            ("ARTIFACTS_STORE_FAILED", 1)
        );
    }

    /// atip.codestored.11: a review artifact whose read the system failed for a repeat to pass is `REVIEW_ARTIFACT_UNAVAILABLE` (retryable).
    #[test]
    fn atip_codestored_11_a_review_artifact_the_system_fails_to_read_is_unavailable() {
        use crate::cli_error::CliErrorExt as _;
        let code = artifact_code(crate::evidence_attach::BindKind::Unavailable);
        let refused = crate::cli_error::refused(code, "x");
        assert_eq!(
            (code, refused.exit(), refused.retryable()),
            ("REVIEW_ARTIFACT_UNAVAILABLE", 2, true)
        );
    }

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_runtime_label(" x").unwrap_err();
        parse_project_id("Bad Id").unwrap_err();
        parse_scenario_id("nope").unwrap_err();
        parse_session_id("").unwrap_err();
    }

    /// A repo whose `canon.yaml` configures the spec root `app-a`, the
    /// project id these tests write under (`--project` must name one).
    fn repo_dir() -> TempDir {
        let dir = TempDir::new().unwrap();
        std::fs::write(
            dir.path().join("canon.yaml"),
            "specs:\n  roots:\n    - id: app-a\n      root: specs\n",
        )
        .unwrap();
        for git_args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "t"],
            &["config", "user.email", "t@example.com"],
            &["add", "-A"],
            &["commit", "-q", "-m", "x"],
        ] {
            canon_store::git::GitCall::new(dir.path())
                .args(git_args)
                .run()
                .unwrap_or_else(|error| panic!("{error}"));
        }
        dir
    }

    fn args() -> ReviewAddArgs {
        ReviewAddArgs {
            project_id: ProjectId::parse("app-a").unwrap(),
            scenario_ids: vec![ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap()],
            change: None,
            reviewer: "reviewer-1".into(),
            rev: "HEAD".into(),
            upstream_ref: Some("routes/world.firstbuy-hotdeal.26#onReview".into()),
            original_spec_ref: None,
            actor_id: "agent-x".into(),
            role: RoleId::parse("reviewer").unwrap(),
            session_id: Some(SessionId::parse("unit-test-reviewer-session").unwrap()),
            outcome: ReviewOutcome::Signed,
            reviewer_provider: None,
            reviewer_model: None,
            reviewer_harness: None,
            artifacts: Vec::new(),
            max_artifact_mib: canon_gate::DEFAULT_MAX_ARTIFACT_MIB,
            workflow: None,
            step: None,
            json: false,
        }
    }

    fn ledger(dir: &TempDir) -> GitTier {
        GitTier::new(GateCtx::from_repo(dir.path()).ledger_root)
    }

    /// A repo whose feature file declares `args()`'s scenario and whose index holds its record: `run_add` reads the index as a refresh
    /// would leave it (in memory), so an index record no feature file declares is not there for it.
    fn repo_with_scenario() -> TempDir {
        let dir = repo_dir();
        let provenance = r#"  # canon: {"schema":1,"at":"2026-07-10T00:00:00Z","actor":{"agent_id":"canon-fmt"}}"#;
        let feature = dir
            .path()
            .join("specs/kind=feature/area=world/firstbuy-hotdeal.feature");
        std::fs::create_dir_all(feature.parent().unwrap()).unwrap();
        std::fs::write(&feature, format!("Feature: world firstbuy-hotdeal\n{provenance}\n\n  @world.firstbuy-hotdeal.26\n  Scenario: Opening\n{provenance}\n    Given a precondition\n")).unwrap();
        let outcome = crate::inventory::run_sync(dir.path(), None).expect("the fixture indexes");
        assert!(
            outcome
                .roots
                .iter()
                .all(crate::inventory::RootSyncOutcome::is_clean),
            "the fixture's feature file is clean"
        );
        dir
    }

    /// The scenario digest the index holds for `args()`'s scenario: what a review pins.
    fn indexed_digest(dir: &TempDir) -> SpecDigest {
        let record = ledger(dir)
            .read(&TierQuery::kind(RecordKind::Scenario))
            .unwrap()
            .records
            .into_iter()
            .next()
            .expect("one scenario record");
        let scenario: Scenario = serde_json::from_value(record.0).unwrap();
        scenario.scenario_digest.unwrap_or(scenario.source_digest)
    }

    fn reviews(dir: &TempDir) -> Vec<Review> {
        ledger(dir)
            .read(&TierQuery::kind(RecordKind::Review))
            .unwrap()
            .records
            .into_iter()
            .map(|r| serde_json::from_value(r.0).unwrap())
            .collect()
    }

    #[test]
    fn writes_an_attributed_review_with_a_valid_upstream_ref() {
        let dir = repo_with_scenario();
        let session = SessionId::parse("review-session-1").unwrap();
        let code = run_add(
            dir.path(),
            &ReviewAddArgs {
                session_id: Some(session.clone()),
                ..args()
            },
        );
        assert_eq!(code, 0);

        let reviews = reviews(&dir);
        assert_eq!(reviews.len(), 1);
        let review = &reviews[0];
        assert_eq!(review.envelope.actor.agent_id, "agent-x");
        assert_eq!(
            review
                .envelope
                .actor
                .role
                .as_ref()
                .map(canon_model::RoleId::as_str),
            Some("reviewer")
        );
        assert_eq!(review.envelope.actor.session_id.as_ref(), Some(&session));
        assert_eq!(
            review.provenance_ref,
            ProvenanceRef::UpstreamRef("routes/world.firstbuy-hotdeal.26#onReview".to_string())
        );
        assert_eq!(review.outcome, ReviewOutcome::Signed);
    }

    /// review.add.20 (0.15 D1, 0.23 D5): the pins are computed from the
    /// corpus: the scenario's own digest, and an empty list of checks when it
    /// has no evidence, then per role the latest evidence's verdict and the
    /// identity of its checks once it does.
    #[test]
    fn pins_the_scenario_digest_and_what_its_latest_evidence_says() {
        let dir = repo_with_scenario();
        assert_eq!(run_add(dir.path(), &args()), 0);
        let pins = reviews(&dir)[0]
            .pins
            .clone()
            .expect("review add always pins");
        assert_eq!(pins.scenario_digest, indexed_digest(&dir));
        assert_eq!(
            pins.scenario_digest_scope,
            PinnedSpec::Scenario,
            "the record's own digest, not the file's"
        );
        assert_eq!(
            pins.checks,
            Some(Vec::new()),
            "no evidence yet: an empty list, still pinned"
        );
        assert!(
            pins.evidence.is_empty(),
            "a new review never pins evidence record ids"
        );

        let a = args();
        let attest = |role: &str, seconds: i64, verdict: EvidenceVerdict, cases: &[&str]| {
            let envelope = Envelope::new(
                1,
                RecordKind::Evidence,
                Utc::now() + chrono::Duration::seconds(seconds),
                Actor::new(role, RoleId::parse(role).unwrap()),
            );
            let mut record = EvidenceRecord::new(
                envelope,
                None,
                Some(a.scenario_ids[0].clone()),
                None,
                verdict,
            )
            .with_project_id(a.project_id.clone());
            record.attachments = cases
                .iter()
                .map(|case| canon_model::EvidenceAttachment {
                    path: "reports/junit.xml".into(),
                    sha256: "a".repeat(64),
                    format: Some(canon_model::ReportFormat::Junit),
                    case: Some((*case).to_string()),
                    outcome: Some(canon_model::ReportOutcome::Passed),
                    test_file: None,
                    test_symbol: None,
                })
                .collect();
            ledger(&dir).write(&record).unwrap();
        };
        attest("implementer", -60, EvidenceVerdict::Divergent, &["before"]);
        attest(
            "implementer",
            0,
            EvidenceVerdict::Faithful,
            &["opens", "closes"],
        );
        attest("reviewer", 0, EvidenceVerdict::Divergent, &["looked"]);
        assert_eq!(
            run_add(
                dir.path(),
                &ReviewAddArgs {
                    reviewer: "reviewer-2".into(),
                    ..args()
                }
            ),
            0
        );
        let second = reviews(&dir)
            .into_iter()
            .find(|r| r.reviewer == "reviewer-2")
            .unwrap();
        let pins = second.pins.unwrap();
        let check = |role: &str, verdict, cases: &[&str]| {
            canon_model::CheckPin::for_verification(
                Some(role.to_string()),
                verdict,
                cases.iter().map(|case| format!("junit:{case}")).collect(),
            )
        };
        assert_eq!(
            pins.checks,
            Some(vec![
                check(
                    "implementer",
                    EvidenceVerdict::Faithful,
                    &["closes", "opens"]
                ),
                check("reviewer", EvidenceVerdict::Divergent, &["looked"]),
            ])
        );
        assert!(pins.evidence.is_empty(), "no record id is pinned");
    }

    /// review.add.26 (0.15 D4): the outcome and reviewer runtime land on the record.
    #[test]
    fn records_a_non_signed_outcome_and_the_reviewer_runtime() {
        let dir = repo_with_scenario();
        let code = run_add(
            dir.path(),
            &ReviewAddArgs {
                outcome: ReviewOutcome::Indeterminate,
                reviewer_provider: Some("openai".into()),
                reviewer_model: Some("gpt-x".into()),
                reviewer_harness: Some("codex".into()),
                ..args()
            },
        );
        assert_eq!(code, 0);
        let review = &reviews(&dir)[0];
        assert_eq!(review.outcome, ReviewOutcome::Indeterminate);
        assert_eq!(
            (
                review.reviewer_provider.as_deref(),
                review.reviewer_model.as_deref(),
                review.reviewer_harness.as_deref()
            ),
            (Some("openai"), Some("gpt-x"), Some("codex"))
        );
        assert!(
            parse_runtime_label(" padded").is_err()
                && parse_runtime_label("").is_err()
                && parse_runtime_label("omp").is_ok()
        );
    }

    /// review.add.21: no scenario record, nothing to pin — refused.
    #[test]
    fn refuses_a_scenario_without_a_record_and_writes_nothing() {
        let dir = repo_dir();
        assert_eq!(run_add(dir.path(), &args()), 2);
        assert!(
            reviews(&dir).is_empty(),
            "a refused review add must write nothing"
        );
    }

    #[test]
    fn refuses_a_missing_provenance_ref_and_writes_nothing() {
        let dir = repo_with_scenario();
        assert_eq!(
            run_add(
                dir.path(),
                &ReviewAddArgs {
                    upstream_ref: None,
                    ..args()
                }
            ),
            2
        );
        assert!(
            reviews(&dir).is_empty(),
            "a refused review add must write nothing"
        );
    }

    #[test]
    fn refuses_two_provenance_refs_at_once_and_writes_nothing() {
        let dir = repo_with_scenario();
        assert_eq!(
            run_add(
                dir.path(),
                &ReviewAddArgs {
                    original_spec_ref: Some("spec/x.md".into()),
                    ..args()
                }
            ),
            2
        );
        assert!(reviews(&dir).is_empty());
    }

    /// review.add.100: a write failure on the second review of a batch
    /// removes the first and every blob the call stored; a read-only
    /// review directory is refused before anything is written.
    #[test]
    fn review_add_100_a_batch_whose_second_write_fails_leaves_nothing() {
        let dir = repo_with_scenario();
        let ledger_root = GateCtx::from_repo(dir.path()).ledger_root;
        std::fs::write(dir.path().join("shot.png"), b"png").unwrap();
        let files: Vec<crate::evidence_attach::BoundFile> = crate::evidence_attach::bind_artifacts(
            dir.path(),
            &[dir.path().join("shot.png")],
            1024,
        )
        .unwrap()
        .into_iter()
        .map(|(_, file)| file)
        .collect();
        let store = canon_gate::artifact_store::store_dir(dir.path());
        let blobs = || std::fs::read_dir(&store).map_or(0, std::iter::Iterator::count);
        let review = |scenario: &str| {
            let a = args();
            Review::new(
                Envelope::new(
                    1,
                    RecordKind::Review,
                    Utc::now(),
                    Actor::new("agent-x", RoleId::parse("reviewer").unwrap()),
                ),
                a.project_id,
                ScenarioId::parse(scenario).unwrap(),
                "reviewer-1",
                "pin",
                ProvenanceRef::UpstreamRef("r".into()),
            )
        };
        let batch = vec![review("cart.add.01"), review("cart.add.02")];

        let mut calls = 0;
        let mut failing_second = |tier: &GitTier, review: &Review| {
            calls += 1;
            if calls == 2 {
                return Err(canon_store::tier::StoreError::Io(std::io::Error::other(
                    "disk full",
                )));
            }
            tier.write(review)
        };
        let error = write_reviews(
            dir.path(),
            &ledger_root,
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            &batch,
            &mut failing_second,
        )
        .unwrap_err();
        assert_eq!(
            (error.code(), error.exit()),
            ("WRITE_FAILED", 1),
            "{}",
            error.message()
        );
        assert!(reviews(&dir).is_empty(), "the first review is removed");
        assert_eq!(blobs(), 0, "the blob this call stored is removed");

        // One scenario: the error is the write's own, as before 0.18,
        // so `run_add` prints `canon reviews scenario: <error>` unchanged.
        let disk_full = || canon_store::tier::StoreError::Io(std::io::Error::other("disk full"));
        let single = write_reviews(
            dir.path(),
            &ledger_root,
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            &batch[..1],
            &mut |_, _| Err(disk_full()),
        )
        .unwrap_err();
        assert_eq!((single.code(), single.exit()), ("WRITE_FAILED", 1));
        assert_eq!((reviews(&dir).len(), blobs()), (0, 0));

        let review_dir = ledger_root.join("kind=review");
        let original = std::fs::metadata(&review_dir).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        std::fs::set_permissions(&review_dir, readonly).unwrap();
        let refused = write_reviews(
            dir.path(),
            &ledger_root,
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            &batch,
            &mut |tier, review| tier.write(review),
        );
        std::fs::set_permissions(&review_dir, original).unwrap();
        let refused = refused.unwrap_err();
        assert_eq!((refused.code(), refused.exit()), ("WRITE_DENIED", 2));
        assert_eq!(blobs(), 0);

        let (stored, written) = write_reviews(
            dir.path(),
            &ledger_root,
            crate::evidence_attach::Attached {
                files: &files,
                attachments: Attachments::Git,
            },
            &batch,
            &mut |tier, review| tier.write(review),
        )
        .unwrap();
        assert_eq!(
            (stored, written.len(), reviews(&dir).len(), blobs()),
            (1, 2, 2, 1)
        );
    }
}
