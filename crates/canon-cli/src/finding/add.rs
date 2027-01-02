//! `canon findings create`: the argument checks, the reads of the store and git, and the record it stages.

use super::citations::{resolve_file_quote, resolve_record_pointer};
use super::close::first_fixed;
use super::{
    check_tag_of, closing_actor, committed_findings, finding_id, highest_seq, severity_slug,
};
use crate::advisory::Tolerance;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::evidence_staging_dir;
use crate::record_scope::Scope;
use canon_gate::GateCtx;
use canon_ingest::task_rows::first_row_line_break;
use canon_model::{
    Actor, ChangeId, Envelope, Finding, FindingDisposition, FindingSeverity, FindingStage,
    RawRecord, RecordKind, ReviewId, RoleId, ScenarioId, SessionId, Sha,
};
use canon_store::git_tier::GitTier;
use canon_store::partition::resolve_partition;
use canon_store::snapshot::Snapshot;
use canon_store::tier::{RawWrite, Tier, TierQuery};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use std::cell::LazyCell;
use std::path::Path;

/// One `canon findings create` invocation's already-parsed flags.
///
/// A named struct rather than a positional parameter list, for
/// `crate::evidence::EvidenceArgs`'s reason and more acutely: thirteen
/// arguments, of which three are revisions and four are plain
/// strings — `rev`/`resolution_rev`/`introduced_rev` mean three
/// completely different things and would all compile if transposed,
/// and transposing them would silently produce a WRONG fix-of-fix
/// derivation rather than an error.
#[derive(Debug)]
pub struct FindingArgs {
    /// The change under review — the finding's scope and the first
    /// component of its natural key.
    pub change_id: ChangeId,
    /// `--rev`: the commit whose state this round reviewed, any git
    /// revision. The default `HEAD` is the working tree as it stands, so a
    /// round that reviewed uncommitted code is recorded with its code tree
    /// and `worktree_dirty`, never refused. Recorded as `reviewed_sha`.
    pub rev: String,
    /// Which review round on this change raised it (1-based).
    pub round: u32,
    /// This finding's index within `round` (1-based). REQUIRED and
    /// collision-checked — see the module doc for why it is not
    /// auto-assigned.
    pub seq: u32,
    pub severity: FindingSeverity,
    /// The disposition to record. Only `fixed` may carry
    /// `resolution_sha`, and it MUST (module doc's coherence section).
    pub disposition: FindingDisposition,
    /// Who raised it — free text, since a reviewer may be a human name
    /// no canon [`RoleId`] models. Refused when it carries a line
    /// separator (module doc).
    pub reviewer: String,
    /// One line of what the finding IS, in the reviewer's own words.
    /// Never checked against anything (module doc's observation
    /// section). Refused when it carries a line separator.
    pub summary: String,
    /// `--resolution-rev`: the commit that closed it. Permitted only with
    /// `disposition == Fixed`, where `None` means `HEAD`.
    pub resolution_rev: Option<String>,
    /// The SOURCED introducing commit, or `None`. `None` means
    /// UNSOURCED — never "no cause" — and is one of the two reasons a
    /// derived fix-of-fix count UNDER-counts. See the module doc's
    /// canonical sentence before setting this.
    pub introduced_rev: Option<String>,
    /// `--introduced-unknown` (0.30): the introducing commit is not known.
    /// Exclusive with `introduced_rev`; a new blocker or should-fix needs
    /// one of the two (module doc).
    pub introduced_unknown: bool,
    /// `--review` (0.30): the review this finding came out of, checked
    /// against the ledger and the archive.
    pub review_id: Option<ReviewId>,
    /// `--escalation` (0.61): the human's decision an over-cap round rests on, stored only when it lifts the round.
    pub escalation: Option<String>,
    /// Where in the tree, as `path/to/file.rs` or ranged `path/to/file.rs:120-134`. Refused when it
    /// carries a line separator; ranged citations resolve against `--rev` to populate `file_quote` (0.58a F3).
    pub file_ref: Option<String>,
    /// RFC 6901 JSON Pointer into a committed newest-generation record (`<record-path>#<json-pointer>`, 0.58a F5).
    pub pointer: Option<String>,
    /// Command that reproduces the defect (0.78.0, `--repro-cmd`).
    pub repro_cmd: Option<String>,
    /// What the reviewer observed when reproducing the defect (0.78.0, `--observed`).
    pub observed: Option<String>,
    /// What the reviewer expected instead (0.78.0, `--expected-outcome`).
    pub expected_outcome: Option<String>,
    /// The scenarios this finding is about (`--scenario`, repeatable;
    /// [`Finding::scenario_ids`]). Each must exist in the scenario index;
    /// empty names none, and the whole subject re-verifies a `fixed` fix.
    pub scenario_ids: Vec<ScenarioId>,
    /// The authoring actor's id — the ATTRIBUTION half of what this
    /// command buys. Refused when it carries a line separator.
    pub actor_id: String,
    /// The role the record is attributed to.
    ///
    /// Defaulted, unlike `canon evidence add`'s REQUIRED `--role`, and
    /// the difference is not stylistic: promotion derives an
    /// `EvidenceRecord`'s `run_seq` partition from `actor.role`, so a
    /// defaulted role there would silently mis-partition a sequence. A
    /// `Finding` has no `run_seq` and no partition derived from role,
    /// so this is attribution only and a wrong default costs nothing
    /// but an inaccurate author label.
    ///
    /// `None` is recorded as `reviewer`, and is no declaration: a finding born `fixed` is then not read by its reviewer (0.68).
    pub role: Option<RoleId>,
    /// The authoring session, recorded as `actor.session_id`.
    pub session_id: Option<SessionId>,
    /// `--workflow` and `--step` (0.58): the tag of this version of the finding.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2; [`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

/// The envelope actor for a record this module stages: the id, the role,
/// and the session when one was given.
fn authoring_actor(actor_id: &str, role: &RoleId, session_id: Option<&SessionId>) -> Actor {
    let actor = Actor::new(actor_id, role.clone());
    match session_id {
        Some(session_id) => actor.with_session(session_id.clone()),
        None => actor,
    }
}

/// `canon findings create`: the finding staged or committed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingAddReport<'a> {
    /// The created item's id: `<change>_<round>_<seq>`.
    pub id: String,
    #[serde(flatten)]
    pub landing: crate::retry::Landing,
    pub change_id: &'a str,
    pub round: u32,
    pub seq: u32,
    pub severity: &'static str,
    pub disposition: &'static str,
    /// No `--introduced-rev` was given: the finding names no commit that introduced it.
    pub unsourced: bool,
    /// `--introduced-unknown` was given: the finding says the introducing commit is not known (0.30).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub introduced_unknown: bool,
    /// The review the finding points at (0.30).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
}

impl crate::reports::Report for FindingAddReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon findings create`: the checks of the arguments alone, in the order the handler ran them.
pub(crate) fn check_add(args: &crate::cli::finding::FindingAddArgs) -> Result<(), CliError> {
    if args.round == 0 || args.seq == 0 {
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", format!("--round and --seq are 1-based (got --round {} --seq {}); a 0 would sort ahead of the first real finding in a key whose whole job is ordering rounds",
            args.round, args.seq
        )).hint(atip::Hint::text("--round and --seq start at 1; pass --round 1 --seq 1 for the first finding")).field(if args.round == 0 { "/round" } else { "/seq" }));
    }
    for (flag, ptr, value) in [
        ("--actor", "/actor", args.actor_id.as_str()),
        ("--summary", "/summary", args.summary.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(crate::cli_error::refused(
                "FINDING_ARGUMENT_INVALID",
                format!(
                    "{flag} must be non-empty; a finding with no {} is a row that records nothing",
                    &flag[2..]
                ),
            )
            .hint(atip::Hint::text(
                "`canon schema findings.create` lists the accepted arguments and their forms",
            ))
            .field(ptr));
        }
    }
    // The free-text fields: a line separator would append a second row to the one the finding is rendered as. Checked through the row grammar's OWN separator set.
    for (flag, ptr, value) in [
        ("--summary", "/summary", Some(args.summary.as_str())),
        ("--actor", "/actor", Some(args.actor_id.as_str())),
        ("--file-ref", "/fileRef", args.file_ref.as_deref()),
        ("--repro-cmd", "/reproCmd", args.repro_cmd.as_deref()),
        ("--observed", "/observed", args.observed.as_deref()),
        (
            "--expected-outcome",
            "/expectedOutcome",
            args.expected_outcome.as_deref(),
        ),
    ] {
        let Some((offset, separator)) = value.and_then(first_row_line_break) else {
            continue;
        };
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", format!("{flag} carries the line separator {separator:?} at byte offset {offset}; a finding is rendered as ONE row, so a separator there appends a second row that no finding record backs")).hint(atip::Hint::text("`canon schema findings.create` lists the accepted arguments and their forms")).field(ptr));
    }
    // The coherence pair: `fixed` takes `--resolution-rev` or its default `HEAD`, so only the other direction can be wrong.
    if let (disposition, Some(rev)) = (args.disposition, &args.resolution_rev)
        && disposition != FindingDisposition::Fixed
    {
        return Err(crate::cli_error::refused("FINDING_RESOLUTION_REV_CONFLICT", format!("--resolution-rev {rev} was given with --disposition {}; only a `fixed` finding was closed by a commit, so drop the revision or set --disposition fixed",
                disposition.as_str()
            )).hint(atip::Hint::text("drop --resolution-rev, or set --disposition fixed")).field("/resolutionRev"));
    }
    // The 0.30 rule: a commit or an explicit "not known", never both, and a defect finding owes one of them.
    if args.introduced_rev.is_some() && args.introduced_unknown {
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", "--introduced-rev and --introduced-unknown are exclusive: a finding names the commit that introduced the defect or says it is not known, never both").hint(atip::Hint::text("drop --introduced-rev, or drop --introduced-unknown"))
            .field("/introducedRev"));
    }
    if args.introduced_rev.is_none()
        && !args.introduced_unknown
        && matches!(
            args.severity,
            FindingSeverity::Blocker | FindingSeverity::ShouldFix
        )
    {
        return Err(crate::cli_error::refused("FINDING_INTRODUCED_REQUIRED", format!("a new {} finding needs --introduced-rev <rev> (the commit that introduced the defect) or --introduced-unknown (it is not known); a note needs neither", severity_slug(args.severity))).hint(atip::Hint::text("pass --introduced-rev <rev> when the introducing commit was established, else --introduced-unknown; never guess a commit"))
            .field("/severity"));
    }
    // 0.61: the shape of `--escalation`; whether it lifts anything reads the policy, after the state checks.
    crate::round_cap::check_shape(args.escalation.as_deref(), "FINDING_ARGUMENT_INVALID")
}

/// `canon findings create` (module doc). Returns the process exit code.
///
/// Order matters and is not incidental: every refusal below happens
/// BEFORE the single `staging.write` at the end, so a refused
/// invocation leaves the staging directory byte-identical — the same
/// "a refused add writes nothing" property `crate::evidence::run_add`
/// and `crate::review::run_add` hold.
///
/// Idempotent in the way that matters, and unlike `canon evidence add`:
/// a second add at an already-occupied `(change_id, round, seq)` is
/// REFUSED rather than staged as a second record. Two attestations at
/// two times are two pieces of evidence, but two records claiming to be
/// the same numbered finding are a corrupted count.
pub fn run_add(repo: &Path, args: &FindingArgs) -> u8 {
    let repo = resolve_repo_root(repo);
    let promote = match crate::write_mode::should_promote(&repo, args.promote) {
        Ok(promote) => promote,
        Err(error) => {
            return crate::read_cause::config_error(error.to_string())
                .emit("canon findings create", args.json);
        }
    };
    // The review round cap (0.61): read before any ledger state, and refused when it cannot be read. An escalation the
    // cap does not call for is refused here, from the policy and the arguments alone, so a repeat never hides it.
    let cap = match crate::round_cap::read_cap(&repo).and_then(|cap| {
        crate::round_cap::check_escalation_needed(
            cap,
            args.round,
            args.escalation.as_deref(),
            "FINDING_ARGUMENT_INVALID",
        )
        .map(|()| cap)
    }) {
        Ok(cap) => cap,
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    };

    // The arguments alone were checked by `crate::validators::check` before this ran (`canon findings create`).

    // Every commit option is resolved by git to the full sha the record
    // stores (module doc); the code tree each saw is recorded with it.
    // Placed after the pure-string refusals and before anything is
    // constructed, so a refused add still writes nothing.
    let commits = match resolve_commits(&repo, args) {
        Ok(commits) => commits,
        Err(refusal) => {
            return refusal.emit("canon findings create", args.json);
        }
    };
    let mut tolerance = Tolerance::of(&repo);
    // what the change turns on (#374), picked when first asked for: a call refused before leaves no index
    let under = GateCtx::from_repo(&repo).ledger_root;
    let scope = LazyCell::new(|| Scope::of(&repo, &under, &args.change_id));
    let tag = match check_tag_of(
        &repo,
        &scope,
        args.workflow.as_deref(),
        args.step.as_deref(),
        &args.change_id,
        &mut tolerance,
    ) {
        Ok(tag) => tag,
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    };

    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings create", args.json),
    };
    let resolved_file_quote = match args.file_ref.as_deref() {
        Some(raw) => match resolve_file_quote(&repo, raw, &args.rev, &commits.reviewed.sha) {
            Ok(quote) => quote,
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
        None => None,
    };
    let resolved_pointer = match args.pointer.as_deref() {
        Some(raw) => match resolve_record_pointer(&repo, &ledger_root, raw) {
            Ok(ptr) => Some(ptr),
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
        None => None,
    };
    let authority = crate::authority::for_policy(&repo);
    // Constructed through the builder that makes the pair above
    // unconstructible: `fixed_by` is the ONLY path to `Fixed` and takes
    // the sha by value, `rejected`/`deferred` clear it.
    let reviewer = RoleId::parse("reviewer").expect("a role name is a valid role id");
    let raised = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        authoring_actor(
            &args.actor_id,
            args.role.as_ref().unwrap_or(&reviewer),
            args.session_id.as_ref(),
        ),
    );
    let mut finding = Finding::new(
        raised
            .with_authority(authority)
            .with_activity(canon_model::envelope::RecordActivity::FindingRaised),
        args.change_id.clone(),
        args.round,
        args.seq,
        args.severity,
        args.reviewer.as_str(),
        args.summary.as_str(),
    );
    finding = match (args.disposition, commits.resolution) {
        (FindingDisposition::Fixed, Some(resolution)) => finding
            .fixed_by(resolution.sha)
            .with_resolution_code(&resolution.code_tree, resolution.worktree_dirty),
        (FindingDisposition::Rejected, _) => finding.rejected(),
        (FindingDisposition::Deferred, _) => finding.deferred(),
        // `Open` is what `Finding::new` already produced.
        (FindingDisposition::Open, _) => finding,
        // Unreachable: `resolve_commits` binds `HEAD` for a `fixed` finding
        // with no `--resolution-rev`. Handled rather than assumed away.
        (FindingDisposition::Fixed, None) => {
            unreachable!("a fixed finding always resolves a commit")
        }
    };
    finding = finding
        .reviewing_sha(commits.reviewed.sha)
        .with_code(&commits.reviewed.code_tree, commits.reviewed.worktree_dirty);
    finding.commit_defaulted = crate::served::filled_commit(&args.rev);
    if let Some(sha) = commits.introduced {
        finding = finding.with_introduced_by(sha);
    }
    if args.introduced_unknown {
        finding = finding.introduced_unknown();
    }
    if let Some(review_id) = args.review_id {
        finding = finding.raised_in_review(review_id);
    }
    if let Some(file_ref) = &args.file_ref {
        finding = finding.with_file_ref(file_ref.as_str());
    }
    if let Some(quote) = resolved_file_quote {
        finding = finding.with_file_quote(quote);
    }
    if let Some(pointer) = resolved_pointer {
        finding = finding.with_pointer(pointer);
    }
    if let Some(repro_cmd) = &args.repro_cmd {
        finding = finding.with_repro_cmd(repro_cmd.trim());
    }
    if let Some(observed) = &args.observed {
        finding = finding.with_observed(observed.trim());
    }
    if let Some(expected_outcome) = &args.expected_outcome {
        finding = finding.with_expected_outcome(expected_outcome.trim());
    }
    if !args.scenario_ids.is_empty() {
        if let Err(refusal) = check_scenarios_exist(&repo, &scope, &args.scenario_ids) {
            return refusal.emit("canon findings create", args.json);
        }
        finding = finding.with_scenario_ids(args.scenario_ids.iter().cloned());
    }
    if let Some((workflow, step)) = &tag {
        finding = finding.with_workflow_tag(workflow, step);
    }
    // The stage (0.61), decided once: `plan` when --review names a plan review, active or archived, `code` otherwise.
    // The same read refuses a review id no review carries (0.30).
    let stage = match args.review_id {
        None => FindingStage::Code,
        Some(review_id) => match review_is_plan(&ledger_root, &scope.records, review_id) {
            Ok(Some(true)) => FindingStage::Plan,
            Ok(Some(false)) => FindingStage::Code,
            Ok(None) => {
                return crate::cli_error::refused("FINDING_REVIEW_NOT_FOUND", format!("no review in the ledger or the archive carries review id `{review_id}`; a finding points only at a review that exists")).hint(atip::Hint::text("pass the review id `canon reviews scenario` or `canon reviews change` printed (`canon query --kind review --json` shows the ids), or leave --review out"))
                    .field("/review")
                    .emit("canon findings create", args.json);
            }
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
    };
    finding = finding.in_stage(stage);
    let ask = crate::round_cap::Ask {
        change: &args.change_id,
        stage,
        round: args.round,
        cap,
        escalation: args.escalation.as_deref(),
        digest: None,
        text: None,
    };
    match crate::round_cap::escalation_to_store(
        &ask,
        &args.actor_id,
        "FINDING_ARGUMENT_INVALID",
        |cap| {
            let change = &args.change_id;
            crate::round_cap::RoundState::read(&ledger_root, &scope.records, change, cap, promote)
        },
    ) {
        Ok(Some(escalation)) => finding = finding.escalated(escalation),
        Ok(None) => {}
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    }

    if args.disposition == FindingDisposition::Fixed {
        // The role the call declared: the record says `reviewer` for a call that declared none too, and that one has not looked (0.68).
        let declared = crate::role::declared()
            .map(|role| RoleId::parse(role.as_str()).expect("a role name is a valid role id"));
        let closer = closing_actor(
            &args.actor_id,
            declared.as_ref().or(args.role.as_ref()),
            args.session_id.as_ref(),
        );
        let at = finding.envelope.at;
        match first_fixed(&repo, &finding, at, &closer) {
            Ok(mark) => finding = finding.with_first_fixed(mark),
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        }
    }

    let mut body = serde_json::to_value(&finding).expect("a Finding always serializes");
    let natural_key = match resolve_partition(RecordKind::Finding, &body) {
        Ok(key) => key.natural_key,
        Err(violation) => {
            return crate::cli_error::refused("FINDING_ARGUMENT_INVALID", violation.detail)
                .hint(atip::Hint::text(
                    "`canon schema findings.create` lists the accepted arguments and their forms",
                ))
                .emit("canon findings create", args.json);
        }
    };

    let staging = GitTier::new(evidence_staging_dir(&ledger_root));
    // An identical add repeated (same key, same content, whoever the clock
    // says) is a repeat: nothing is staged and the existing record is reported.
    let same_finding = |stored: &serde_json::Value| {
        resolve_partition(RecordKind::Finding, stored)
            .is_ok_and(|key| key.natural_key == natural_key)
    };
    let staged = evidence_staging_dir(&ledger_root);
    let kind = RecordKind::Finding;
    let repeat = match &scope.findings {
        Some(files) => crate::retry::repeats_latest_in(
            files,
            &ledger_root,
            Some(&staged),
            kind,
            &body,
            same_finding,
        ),
        None => crate::retry::repeats_latest(
            &ledger_root,
            Some(&staged),
            kind,
            &body,
            same_finding,
            None,
        ),
    };
    if let Some(existing) = repeat {
        crate::say!(
            args.json,
            "canon findings create: unchanged — an identical finding (`{}`, round {}, seq {}) is already {}; nothing written",
            args.change_id,
            args.round,
            args.seq,
            existing.describe()
        );
        crate::json_out::mark_unchanged();
        let record = FindingAddReport {
            id: finding_id(args.change_id.as_str(), args.round, args.seq),
            landing: existing.landing(),
            change_id: args.change_id.as_str(),
            round: args.round,
            seq: args.seq,
            severity: severity_slug(args.severity),
            disposition: args.disposition.as_str(),
            unsourced: args.introduced_rev.is_none(),
            introduced_unknown: args.introduced_unknown,
            review_id: args.review_id.map(|id| id.to_string()),
        };
        crate::next::finish(
            &repo,
            "findings create",
            &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
            false,
            args.json,
            &record,
        );
        return 0;
    }
    let held = || committed_findings(&scope.records);
    let occupied = held().and_then(|held| occupied_by(&natural_key, &staging, &held));
    match occupied {
        Ok(Some(occupant)) => {
            let highest =
                held().and_then(|held| highest_seq(&args.change_id, args.round, &staging, &held));
            let next = match highest {
                Ok(highest) => highest.saturating_add(1),
                Err(e) => {
                    return crate::read_cause::repo_error(e.to_string())
                        .emit("canon findings create", args.json);
                }
            };
            return crate::cli_error::refused("FINDING_EXISTS", format!("{} is already occupied by a {occupant} finding (`{}`, round {}, seq {}); the next free seq of `{}` round {} is {next}: pick `--seq {next}` rather than authoring a second record under one finding's identity. To move THAT finding's disposition instead, use `canon findings close`.",
                natural_key, args.change_id, args.round, args.seq, args.change_id, args.round
            )).hint(atip::Hint::text(format!("run it again with `--seq {next}` (the next free seq of `{}` round {}), or move the existing finding with `canon findings close`", args.change_id, args.round))).emit("canon findings create", args.json);
        }
        Ok(None) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings create", args.json);
        }
    }
    // The cap and the backward rule (0.61), after the repeat and the occupied seq; the rounds are read only under a cap.
    // Staged findings count, so a batch is judged in its order.
    let state = match cap {
        Some(cap) => {
            let change = &args.change_id;
            match crate::round_cap::RoundState::read(
                &ledger_root,
                &scope.records,
                change,
                cap,
                promote,
            ) {
                Ok(state) => Some(state),
                Err(refusal) => return refusal.emit("canon findings create", args.json),
            }
        }
        None => None,
    };
    let over_cap_warning = match crate::round_cap::check(&ask, state.as_ref(), &mut tolerance) {
        Ok(warning) => warning,
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    };
    if let Some(mark) = tolerance.mark() {
        finding.envelope.advisory = Some(mark);
        body = serde_json::to_value(&finding).expect("a Finding always serializes");
    }

    let (staging_dir, ledger_dir) = (evidence_staging_dir(&ledger_root), ledger_root.as_path());
    let targets: Vec<&Path> = if promote {
        vec![staging_dir.as_path(), ledger_dir]
    } else {
        vec![staging_dir.as_path()]
    };
    if let Some(code) =
        crate::write_mode::refuse_unwritable(&targets, "canon findings create", args.json)
    {
        return code;
    }
    match staging.write(&RawWrite(RawRecord(body))) {
        Ok(receipt) => {
            let settled = crate::gate::promote_after_stage(
                "canon findings create",
                "FINDING_INCOMPLETE",
                &ledger_root,
                &receipt.location,
                promote,
                args.json,
            );
            crate::record_scope::wrote(&ledger_root, RecordKind::Finding);
            tolerance.say("canon findings create");
            if let Some(warning) = over_cap_warning {
                warning.emit();
            }
            crate::say!(
                args.json,
                "canon findings create: {} — {} round {} seq {} ({}, {}) — {}",
                settled.landed(&receipt.location),
                args.change_id,
                args.round,
                args.seq,
                severity_slug(args.severity),
                args.disposition.as_str(),
                settled.suffix()
            );
            if args.introduced_unknown {
                crate::say!(
                    args.json,
                    "canon findings create: note — --introduced-unknown: the introducing commit is recorded as NOT KNOWN, so this finding is UNSOURCED for fix-of-fix derivation, as the correct record when it was not established; never guess one."
                );
            } else if args.introduced_rev.is_none() {
                // Said on the success path, not only in `--help`: this
                // is the moment the author still remembers whether the
                // introducing commit was sourced, and an unsourced
                // record is one of the two reasons the derived count
                // UNDER-counts (module doc's canonical sentence).
                crate::say!(
                    args.json,
                    "canon findings create: note — no --introduced-rev, so this finding is UNSOURCED for fix-of-fix derivation. That is the correct record when the introducing commit was not established; never guess one."
                );
            }
            if settled.exit_code() == 0 {
                let record = FindingAddReport {
                    id: finding_id(args.change_id.as_str(), args.round, args.seq),
                    landing: settled.landing(&receipt.location),
                    change_id: args.change_id.as_str(),
                    round: args.round,
                    seq: args.seq,
                    severity: severity_slug(args.severity),
                    disposition: args.disposition.as_str(),
                    unsourced: args.introduced_rev.is_none(),
                    introduced_unknown: args.introduced_unknown,
                    review_id: args.review_id.map(|id| id.to_string()),
                };
                crate::next::finish(
                    &repo,
                    "findings create",
                    &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
                    matches!(settled, crate::gate::StagedOutcome::Staged),
                    args.json,
                    &record,
                );
            }
            settled.exit_code()
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon findings create", args.json),
    }
}

/// Whether a review in the ledger or the archive carries `review_id` in its
/// body (0.30), and if so whether it is a plan review (0.61, a finding's
/// stage): `None` when none carries it. The one place `--review` is checked.
/// The archive is read, when no ledger review carries the id, because the next review of the same scenario (or
/// plan) by the same reviewer moves the earlier one there, and its id still
/// names the review a finding came out of. Whether it is a plan review is the
/// gate's judgement ([`canon_gate::review_round_cap::plan_review_ids`],
/// `Review::is_plan`), so a `"plan": null` body is a code-stage review here as
/// there. A review record that does not read (the tiers report it, so its body
/// cannot be searched for the id) may be the one named: when no readable record
/// carries the id and one does not read, the stage cannot be told, so the write
/// refuses (`RECORD_CORRUPT`) rather than guessing `code` or calling the review
/// missing. A store entry the store refuses to read (a symlink, a misplaced
/// file) is such a record too (`RECORD_CORRUPT`, as [`crate::round_cap`] judges
/// it); a store that cannot be read at all is the repository's read error.
fn review_is_plan(
    ledger_root: &Path,
    records: &Snapshot,
    review_id: ReviewId,
) -> Result<Option<bool>, CliError> {
    let wanted = review_id.to_string();
    let unreadable = |e| {
        crate::round_cap::store_unreadable(
            e,
            "whether the finding belongs to the plan stage cannot be told, so nothing was written",
        )
    };
    let carries = |raw: &RawRecord| {
        raw.0.get("review_id").and_then(serde_json::Value::as_str) == Some(wanted.as_str())
    };
    let ledger = GitTier::new(ledger_root);
    // `records` holds the reviews the change turns on; a review it does not hold is looked for in all of them
    let mut history = records
        .ledger(RecordKind::Review)
        .map_err(unreadable)?
        .clone();
    if !history.records.iter().any(|raw| carries(raw)) {
        history = ledger
            .read_shared(&TierQuery::kind(RecordKind::Review))
            .map_err(unreadable)?;
    }
    // One run writes one kind of review under its id, so the ledger's carriers answer alone. No name holds a review id:
    // an id none of them carries is looked for in the whole archive.
    if !history.records.iter().any(|raw| carries(raw)) {
        let archived = ledger
            .archive_names(RecordKind::Review)
            .and_then(|names| names.read(|_| true))
            .map_err(unreadable)?;
        history.records.extend(archived.records);
        history.violations.extend(archived.violations);
    }
    let carrying: Vec<&RawRecord> = history
        .records
        .iter()
        .map(|raw| &**raw)
        .filter(|raw| carries(raw))
        .collect();
    if carrying.is_empty() {
        return match history.violations.first() {
            Some(violation) => Err(crate::round_cap::record_corrupt(&format!(
                "{}: {}; no readable review carries review id `{review_id}` and this review record does not read, so whether it is the one named and whether the finding belongs to the plan stage cannot be told; nothing was written",
                violation.subject, violation.detail
            ))),
            None => Ok(None),
        };
    }
    let mut reviews: Vec<canon_model::Review> = Vec::with_capacity(carrying.len());
    for raw in carrying {
        match serde_json::from_value(raw.0.clone()) {
            Ok(review) => reviews.push(review),
            Err(e) => {
                return Err(crate::round_cap::record_corrupt(&format!(
                    "the review carrying review id `{review_id}` does not read as a review ({e}); whether the finding belongs to the plan stage cannot be told, so nothing was written"
                )));
            }
        }
    }
    Ok(Some(
        canon_gate::review_round_cap::plan_review_ids(&reviews).contains(&review_id),
    ))
}

/// Which tier, if either, already carries a readable finding at
/// `natural_key` — the DIAGNOSTIC half of the `--seq` collision story
/// (module doc), never the enforcement half.
///
/// It cannot be the enforcement half and the module doc says why: this
/// scan and [`run_add`]'s later `staging.write` are separate steps, so a
/// concurrent add can slip between them. `canon_gate::promote`'s
/// `NaturalKeyRule::Unique` is where "one key, one record" is actually
/// made to hold.
///
/// Scoped honestly: it scans the records each tier can READ. A record
/// so malformed that the tier reports it as a violation instead is not
/// matched here — it carries no body to derive a key from, it is
/// invisible to every consumer of the corpus, and `canon gate promote`
/// refuses it on its own. The key is derived with
/// `canon_store::partition::resolve_partition`, the same function the
/// layout itself uses, never a second `format!` of the composite.
fn occupied_by(
    natural_key: &str,
    staging: &GitTier,
    committed: &[RawRecord],
) -> Result<Option<&'static str>, canon_store::tier::StoreError> {
    let holds = |raw: &RawRecord| {
        resolve_partition(RecordKind::Finding, &raw.0)
            .is_ok_and(|key| key.natural_key == natural_key)
    };
    let staged = staging.read(&TierQuery::kind(RecordKind::Finding))?.records;
    Ok(if staged.iter().any(holds) {
        Some("staged")
    } else {
        committed.iter().any(holds).then_some("committed")
    })
}

/// Refuse a `--scenario` the scenario index does not know, naming it,
/// so a finding never scopes a re-verification to a scenario that cannot
/// be evidenced. Matched by id across spec roots, as the finding keys it.
fn check_scenarios_exist(repo: &Path, scope: &Scope, ids: &[ScenarioId]) -> Result<(), CliError> {
    let unreadable = |e: String| crate::read_cause::config_error(e);
    let unknown = |known: &dyn Fn(&ScenarioId) -> bool| -> Vec<String> {
        ids.iter()
            .filter(|id| !known(id))
            .map(|id| format!("`{}`", id.as_str()))
            .collect()
    };
    // the scope names every scenario on record (#374); without that, every record is asked
    let missing = if let Some(on_record) = &scope.on_record {
        unknown(&|id| on_record.iter().any(|s| &s.scenario == id))
    } else {
        let ctx = crate::gate::checked_ctx(repo)?;
        let registry = canon_policy::SchemaRegistry::load();
        let context = canon_gate::GateContext::load(ctx, &registry, Utc::now())
            .map_err(|e| unreadable(e.to_string()))?;
        let indexed = canon_gate::spec_coverage::all_scenarios(&context);
        unknown(&|id| indexed.iter().any(|s| &s.scenario_id == id))
    };
    if missing.is_empty() {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        "SCENARIO_NOT_FOUND",
        format!("no scenario record for {}; a finding names scenarios the index knows, so fresh evidence for them can re-verify its fix", missing.join(", ")),
    )
    .field("/scenario").hint(atip::Hint::text("run `canon inventory sync`, or name an id from `canon query --kind scenario`, then run `canon findings create` again")))
}

/// The commit options of one `canon findings create`, each resolved to the full
/// sha its record stores.
struct ResolvedCommits {
    /// `--rev`, with the code tree it saw.
    reviewed: crate::git_rev::Bound,
    /// `--resolution-rev`, or `HEAD` for a `fixed` finding; `None` for any other disposition.
    resolution: Option<crate::git_rev::Bound>,
    /// `--introduced-rev`; `None` when it was not sourced.
    introduced: Option<Sha>,
}

/// Resolve every commit option through [`crate::git_rev`], or the refusal
/// (`COMMIT_REQUIRED`) of the first that does not resolve (module doc).
fn resolve_commits(repo: &Path, args: &FindingArgs) -> Result<ResolvedCommits, CliError> {
    let reviewed = crate::git_rev::bind(repo, &args.rev)?;
    let resolution = match (args.disposition, args.resolution_rev.as_deref()) {
        (FindingDisposition::Fixed, rev) => Some(crate::git_rev::bind(
            repo,
            rev.unwrap_or(crate::git_rev::DEFAULT_REV),
        )?),
        _ => None,
    };
    let introduced = match args.introduced_rev.as_deref() {
        Some(rev) => {
            let sha = crate::git_rev::resolve_rev(repo, rev)?;
            Some(Sha::parse(&sha).map_err(|e| {
                crate::git_rev::no_commit(format!(
                    "`{rev}` resolves to `{sha}`, which is not a 40-digit sha: {e}"
                ))
            })?)
        }
        None => None,
    };
    Ok(ResolvedCommits {
        reviewed,
        resolution,
        introduced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::tests::{args, files, git_repo, repo, staged_bodies};

    /// The three revision flags with the mutation that sets each one.
    /// `--resolution-rev` drags `--disposition fixed` along, or the
    /// coherence refusal fires first and the revision check never runs.
    fn rev_flags() -> [(&'static str, FlagMutation); 3] {
        [
            ("--rev", |a: &mut FindingArgs, r: &str| {
                a.rev = r.to_string();
            }),
            ("--introduced-rev", |a: &mut FindingArgs, r: &str| {
                a.introduced_rev = Some(r.to_string());
            }),
            ("--resolution-rev", |a: &mut FindingArgs, r: &str| {
                a.disposition = FindingDisposition::Fixed;
                a.resolution_rev = Some(r.to_string());
            }),
        ]
    }

    type FlagMutation = fn(&mut FindingArgs, &str);

    /// A revision that names no commit is refused on every flag, and a
    /// refused add stages nothing.
    #[test]
    fn a_revision_that_names_no_commit_is_refused_on_every_flag() {
        for revision in ["f".repeat(40), "no-such-branch".to_string()] {
            for (label, apply) in rev_flags() {
                let (dir, _head) = git_repo();
                let mut fabricating = args("s43-findings-are-records", 2, 10);
                apply(&mut fabricating, &revision);
                assert_eq!(
                    run_add(dir.path(), &fabricating),
                    2,
                    "{label} accepted `{revision}`"
                );
                assert!(
                    staged_bodies(dir.path()).is_empty(),
                    "{label}: a refused add must stage nothing"
                );
            }
        }
    }

    /// Outside a git work tree there is nothing to bind to: refused.
    #[test]
    fn outside_a_git_checkout_the_add_is_refused() {
        let dir = files();
        assert!(
            !dir.path().join(".git").exists(),
            "the premise: this fixture is not a checkout"
        );
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 2, 12)),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A revision this repository holds goes through on every flag, in
    /// any spelling git resolves, and is stored as the full sha.
    #[test]
    fn a_revision_this_repository_holds_is_accepted_and_stored_in_full() {
        let (dir, head) = git_repo();
        let mut resolvable = args("s43-findings-are-records", 2, 11);
        resolvable.rev = head.as_str()[..8].to_string();
        resolvable.introduced_rev = Some("HEAD".to_string());
        resolvable.introduced_unknown = false;
        resolvable.disposition = FindingDisposition::Fixed;
        resolvable.resolution_rev = Some("main".to_string());
        assert_eq!(run_add(dir.path(), &resolvable), 0);
        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        for field in ["reviewed_sha", "introduced_by", "resolution_sha"] {
            assert_eq!(staged[0][field].as_str(), Some(head.as_str()), "{field}");
        }
    }

    /// The round-trip contract at the authoring surface: a record this
    /// command STAGED is a record the tier's own read returns, with no
    /// violations. `staging.read()` runs the identical
    /// `canon_store::partition::validate_body` the committed read path
    /// does, so a body canon wrote and canon cannot read would surface
    /// here as a violation rather than a record.
    #[test]
    fn every_staged_record_reads_back_without_a_violation() {
        let dir = repo();

        for (seq, apply) in [
            (1, (|_: &mut FindingArgs| {}) as fn(&mut FindingArgs)),
            (2, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Fixed;
                a.resolution_rev = Some("HEAD".to_string());
            }),
            (3, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Rejected;
            }),
            (4, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Deferred;
            }),
        ] {
            let mut authored = args("s43-findings-are-records", 9, seq);
            apply(&mut authored);
            assert_eq!(run_add(dir.path(), &authored), 0, "seq {seq}");
        }

        let staging = GitTier::new(evidence_staging_dir(
            &GateCtx::from_repo(dir.path()).ledger_root,
        ));
        let read_back = staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading staging");
        assert!(
            read_back.violations.is_empty(),
            "canon wrote records canon cannot read: {:?}",
            read_back.violations
        );
        assert_eq!(read_back.records.len(), 4);
    }

    /// The whole point of `--seq` being required: the second add at an
    /// occupied key is REFUSED, not staged. Without this, two records
    /// would sit under one finding's identity and inflate the count s43
    /// exists to make trustworthy.
    #[test]
    fn a_second_add_at_an_occupied_natural_key_is_refused_naming_the_key() {
        let dir = repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 1)),
            0
        );

        let mut clashing = args("s43-findings-are-records", 1, 1);
        // A DIFFERENT body at the SAME key — the case `GitTier::write`'s
        // own duplicate-path check cannot catch, because the content
        // digest in the filename differs.
        clashing.summary = "a completely different finding".to_string();
        assert_eq!(run_add(dir.path(), &clashing), 2);

        assert_eq!(
            staged_bodies(dir.path()).len(),
            1,
            "the clashing add must stage nothing"
        );
    }

    /// A different `seq` in the same round is a different finding and
    /// must go through — the collision check must not be a blanket
    /// per-round refusal.
    #[test]
    fn a_different_seq_in_the_same_round_stages_normally() {
        let dir = repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 1)),
            0
        );
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 2)),
            0
        );
        assert_eq!(staged_bodies(dir.path()).len(), 2);
    }

    /// An add with no `--rev` binds HEAD and records the code tree.
    #[test]
    fn an_add_without_rev_records_head_and_its_code_tree() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 8, 1)),
            0
        );

        let body = &staged_bodies(dir.path())[0];
        assert_eq!(body["reviewed_sha"].as_str(), Some(head.as_str()), "{body}");
        assert!(body["code_tree"].is_string(), "{body}");
        assert!(body["worktree_dirty"].is_boolean(), "{body}");
        assert!(body.get("introduced_by").is_none(), "{body}");
        assert!(body.get("resolution_sha").is_none(), "{body}");
        assert_eq!(body["change_id"], "s43-findings-are-records");
        assert_eq!(body["round"], 8);
        assert_eq!(body["disposition"], "open");
    }

    /// The `Fixed` path builds through `fixed_by`, so the staged body
    /// carries both halves of the biconditional.
    #[test]
    fn a_fixed_finding_stages_with_its_resolution_sha() {
        let (dir, head) = git_repo();
        let mut fixed = args("s43-findings-are-records", 2, 1);
        fixed.disposition = FindingDisposition::Fixed;
        fixed.resolution_rev = Some("HEAD".to_string());
        fixed.introduced_unknown = false;
        fixed.introduced_rev = Some("HEAD".to_string());
        assert_eq!(run_add(dir.path(), &fixed), 0);

        let body = &staged_bodies(dir.path())[0];
        assert_eq!(body["disposition"], "fixed");
        assert_eq!(body["resolution_sha"].as_str(), Some(head.as_str()));
        assert_eq!(body["introduced_by"].as_str(), Some(head.as_str()));
        assert!(body["resolution_code_tree"].is_string(), "{body}");
    }

    /// `fixed` with no `--resolution-rev` resolves HEAD.
    #[test]
    fn fixed_without_a_resolution_rev_defaults_to_head() {
        let (dir, head) = git_repo();
        let mut fixed = args("s43-findings-are-records", 3, 1);
        fixed.disposition = FindingDisposition::Fixed;
        assert_eq!(run_add(dir.path(), &fixed), 0);
        assert_eq!(
            staged_bodies(dir.path())[0]["resolution_sha"].as_str(),
            Some(head.as_str())
        );
    }

    /// PR 323 AR-4: a review whose body says `"plan": null` is not a plan review (the gate's `Review::is_plan`), so a
    /// finding naming it is a code-stage finding, as the gate derives it.
    #[test]
    fn a_review_whose_plan_is_null_is_not_a_plan_review() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let mut body = serde_json::to_value(&review).unwrap();
        body["plan"] = serde_json::Value::Null;
        GitTier::new(&ledger)
            .write(&RawWrite(RawRecord(body)))
            .unwrap();
        assert_eq!(
            review_is_plan(&ledger, &Snapshot::new(&ledger), review_id).ok(),
            Some(Some(false))
        );
        assert_eq!(
            review_is_plan(&ledger, &Snapshot::new(&ledger), ReviewId::new()).ok(),
            Some(None)
        );
    }

    /// PR 323 R2-4: the review a finding names does not read as a review (the tier reports it), so whether the finding is a
    /// plan-stage one cannot be told: the write refuses (`RECORD_CORRUPT`) rather than storing it as a code-stage finding or
    /// calling the review missing.
    #[test]
    fn a_review_that_does_not_read_refuses_rather_than_defaulting_the_stage() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let mut body = serde_json::to_value(&review).unwrap();
        assert!(
            body.get("pin").is_some_and(serde_json::Value::is_string),
            "{body}"
        );
        body["pin"] = serde_json::json!(5);
        GitTier::new(&ledger)
            .write(&RawWrite(RawRecord(body)))
            .unwrap();
        let refusal = review_is_plan(&ledger, &Snapshot::new(&ledger), review_id)
            .expect_err("a review that does not read");
        assert_eq!(refusal.code(), "RECORD_CORRUPT");
    }

    /// PR 323 R3-3: a review store entry the store refuses to read (here a symlink) is judged as `RECORD_CORRUPT`, as the
    /// round checks of `crate::round_cap` judge it, not as the repository's read error.
    #[cfg(unix)]
    #[test]
    fn a_review_store_entry_the_store_refuses_is_record_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let receipt = GitTier::new(&ledger).write(&review).unwrap();
        let written = ledger.join(&receipt.location);
        let linked = written.with_file_name("linked.json");
        std::os::unix::fs::symlink(&written, &linked).unwrap();
        let refusal = review_is_plan(&ledger, &Snapshot::new(&ledger), review_id)
            .expect_err("a store entry the store refuses to read");
        assert_eq!(refusal.code(), "RECORD_CORRUPT");
    }
}
