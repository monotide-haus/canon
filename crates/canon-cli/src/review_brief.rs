//! `canon reviews brief` (0.46): one plan review of a change's brief, bound to the contract digest the reviewer read.

use std::path::Path;

use canon_gate::GateCtx;
use canon_ingest::contract::Standing;
use canon_model::{
    ChangeId, Envelope, ProjectId, ProvenanceRef, RecordKind, Review, ReviewId, RoleId, SessionId,
};
use canon_store::git_tier::GitTier;
use canon_store::tier::Tier;
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;

use crate::advisory::Tolerance;
use crate::brief_bind::Judge;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::review::{
    ReviewEntry, ReviewReport, ensure_review_dir, same_review_kind, stored_review_id,
};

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
    pub dropped_count: Option<u32>,
    pub clean_pass: bool,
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
            .emit(COMMAND, args.json);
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
    let whole = canon_gate::exception_status::brief_text_digest(&text);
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
        text: Some(&whole),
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
        text: Some(whole.clone()),
        ..read
    });
    review.reviewer_provider.clone_from(&args.reviewer_provider);
    review.reviewer_model.clone_from(&args.reviewer_model);
    review.reviewer_harness.clone_from(&args.reviewer_harness);
    review.dropped_count = args.dropped_count;
    review.clean_pass = args.clean_pass;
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
    let over_cap_warning = match crate::round_cap::check(&ask, state.as_ref(), &mut tolerance) {
        Ok(warning) => warning,
        Err(error) => return error.emit(COMMAND, args.json),
    };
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
    if let Some(warning) = over_cap_warning {
        warning.emit();
    }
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
