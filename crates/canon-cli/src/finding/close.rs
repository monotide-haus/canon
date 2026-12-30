//! `canon findings close`: who may close, and the disposition transition it stages.

#[cfg(doc)]
use super::add::{run_add, FindingArgs};
#[cfg(doc)]
use super::arguments::CLOSE_DISPOSITION_VALUES;
use super::{check_tag_of, closing_actor, committed_findings, highest_seq, severity_slug};
use crate::advisory::Tolerance;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::evidence_staging_dir;
use crate::record_scope::Scope;
use canon_gate::history::archived_findings;
use canon_gate::lint::{Level, LintPolicy, Options, RuleId};
use canon_gate::review_gate::{closed_after_reading, session_attested};
use canon_gate::{GateContext, GateCtx};
use canon_ingest::task_rows::first_row_line_break;
use canon_model::{
    Actor, ChangeId, Envelope, Finding, FindingDisposition, FindingSeverity, FirstFixed, RawRecord,
    RecordKind, RoleId, SessionId,
};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::partition::content_digest;
use canon_store::snapshot::Snapshot;
use canon_store::tier::{RawWrite, Tier, TierQuery};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use std::cell::LazyCell;
use std::path::Path;

/// `canon findings close`: the transition staged or committed, or a no-op.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingCloseReport<'a> {
    /// Where the transition landed; absent on a no-op, which writes nothing.
    #[serde(flatten)]
    pub landing: Option<crate::retry::Landing>,
    pub change_id: &'a str,
    pub round: u32,
    pub seq: u32,
    /// The disposition it moved from; absent when unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<&'static str>,
    pub disposition: &'static str,
}

impl crate::reports::Report for FindingCloseReport<'_> {}

/// `canon findings close`'s inputs — the natural key of an
/// already-committed finding, plus the disposition to move it to.
///
/// Deliberately NOT [`FindingArgs`] with an extra flag. Every content
/// field is READ from the committed record rather than re-typed, so a
/// close structurally cannot alter the severity, the reviewer, the
/// summary, or either sourced sha: the only thing this command can
/// change is the one thing it is for. Re-typing them would turn a typo
/// into `canon_gate::promote`'s "two records under one identity"
/// refusal — the correct refusal for the wrong reason.
#[derive(Debug, Clone)]
pub struct FindingCloseArgs {
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
    /// Where the finding lands: `fixed`, `rejected` or `deferred` ([`CLOSE_DISPOSITION_VALUES`]). A finding is not reopened: a defect that
    /// came back is a new finding, and the parser refuses `open`.
    pub disposition: FindingDisposition,
    /// `--resolution-rev`; `None` means `HEAD` when the disposition is `fixed`.
    pub resolution_rev: Option<String>,
    /// Why it was closed (0.25, #98): required for `rejected` and
    /// `deferred`, optional otherwise, always one line.
    pub reason: Option<String>,
    pub actor_id: String,
    /// `--role`: the role the close is attributed to, when it was given. Never defaulted (0.38): the role recorded is the declared one
    /// (`--as` / `CANON_ROLE`), else this, else none ([`closing_role`]).
    pub role: Option<RoleId>,
    /// The session that authored the transition, recorded as
    /// `actor.session_id`.
    pub session_id: Option<SessionId>,
    /// `--workflow` and `--step` (0.58): the tag of this version of the finding.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2; [`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

/// The role a close is recorded under (0.38): the declared role (`--as`, else `CANON_ROLE`); `--role` only when it names that same role,
/// or when nothing is declared; none when neither is given. A role is never invented. `declared` is the caller's, which [`run_close`] reads
/// and a unit test gives, so no test depends on the role of whoever runs it.
fn closing_role(
    declared: Option<crate::role::Role>,
    role_flag: Option<&RoleId>,
) -> Result<Option<RoleId>, CliError> {
    match (declared, role_flag) {
        (Some(declared), Some(flag)) if flag.as_str() != declared.as_str() => Err(crate::cli_error::refused(
            "FINDING_ARGUMENT_INVALID",
            format!("--role {flag} names a different role from the declared one (`{declared}`, from --as or CANON_ROLE); the record carries the declared role"),
        ).hint(atip::Hint::text(format!("drop --role, or pass --role {declared}")))
        .field("/role")),
        (Some(declared), _) => Ok(Some(RoleId::parse(declared.as_str()).expect("a role name is a valid role id"))),
        (None, flag) => Ok(flag.cloned()),
    }
}

/// The refusal of a `rejected` or `deferred` close made under a role other than `reviewer`, or under none (0.68): overturning the
/// judgement of whoever raised the finding is the reviewer's, and the refusal writes nothing, so the finding stays open and a blocker
/// keeps blocking the gate.
fn closer_not_reviewer(args: &FindingCloseArgs, role: Option<&RoleId>) -> CliError {
    let declares = role.map_or_else(
        || "no role (--as, CANON_ROLE or --role)".to_string(),
        |role| format!("the `{role}` role"),
    );
    crate::cli_error::refused(
        "FINDING_ROLE_DENIED",
        format!("`findings close --disposition {}` is the reviewer's, and this call declares {declares}; the finding stays open", args.disposition.as_str()),
    ).hint(atip::Hint::text(format!(
        "leave the finding to a reviewer (`{}`), or, if you fixed it, close it with `{}`",
        dismissal_shape(args, ""),
        fixed_shape(args)
    )))
    .field("/disposition")
}

/// The reviewer's own close, with `more` options after it.
fn dismissal_shape(args: &FindingCloseArgs, more: &str) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition {} --reason \"<why>\" --as reviewer{more}",
        args.change_id,
        args.round,
        args.seq,
        args.disposition.as_str()
    )
}

fn fixed_shape(args: &FindingCloseArgs) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition fixed",
        args.change_id, args.round, args.seq
    )
}

/// The gate's view of what a finding of `change` is judged by. The records of the change's subjects are enough, and all of them
/// where those cannot be told apart (#374).
fn subjects_context(repo: &Path, change: &ChangeId) -> Result<GateContext, CliError> {
    let ledger = GateCtx::from_repo(repo).ledger_root;
    let picked = Scope::of_subjects(repo, &ledger, change);
    let whole = picked.is_none();
    let records = picked.map_or_else(|| Snapshot::new(&ledger), |scope| scope.records);
    let mut ctx = crate::delegation::load_context_over(repo, records)?;
    if whole {
        crate::inventory::overlay_stale_index(&mut ctx);
    } else {
        crate::set_aside::attach(&mut ctx);
    }
    Ok(ctx)
}

/// The mark of a `fixed` close of `finding` by `closer` (0.68), who has the role the call declared. Only a blocker's is asked whether
/// it is the look at the fix, and only of a closer that can have taken it.
pub(crate) fn first_fixed(
    repo: &Path,
    finding: &Finding,
    at: chrono::DateTime<Utc>,
    closer: &Actor,
) -> Result<FirstFixed, CliError> {
    let mark = finding.first_fixed.clone().unwrap_or_else(|| FirstFixed {
        at,
        by: closer.clone(),
        looked: false,
    });
    if mark.looked
        || finding.severity != FindingSeverity::Blocker
        || closer.session_id.is_none()
        || closer
            .role
            .as_ref()
            .is_none_or(|role| role.as_str() != "reviewer")
    {
        return Ok(mark);
    }
    let ctx = subjects_context(repo, &finding.change_id)?;
    let staged = crate::evidence::staged(&ctx.ctx.ledger_root)?;
    Ok(FirstFixed {
        looked: closed_after_reading(&ctx, &staged, finding, closer),
        ..mark
    })
}

/// The refusal of a `rejected` or `deferred` close of another's blocker by the session that recorded evidence of what the blocker is
/// about (0.68, #440), whatever role it declares: it would drop the objection to its own work. `None` when the close may go on: below
/// `blocker`, with no session to compare, for a blocker of one's own, and where the policy asks for no reviewer apart from the author
/// (`distinct_actor` of `review-missing` and `blocker-unverified`).
fn dismisses_own_blocker(
    repo: &Path,
    args: &FindingCloseArgs,
    existing: &Finding,
    session: Option<&SessionId>,
) -> Option<CliError> {
    let session = session?;
    if existing.severity != FindingSeverity::Blocker {
        return None;
    }
    let read = subjects_context(repo, &args.change_id).and_then(|ctx| {
        let staged = crate::evidence::staged(&ctx.ctx.ledger_root)?;
        Ok((ctx, staged))
    });
    let (ctx, staged) = match read {
        Ok(read) => read,
        Err(e) => return Some(e),
    };
    if !asks_distinct_actor(&ctx.policy.lint)
        || !session_attested(&ctx, &staged, existing, session)
        || raised_by(&ctx, existing, session, &args.actor_id)
    {
        return None;
    }
    Some(
        crate::cli_error::refused(
            "FINDING_ROLE_DENIED",
            format!("session `{session}` recorded evidence of what this blocker is about, and another session raised it: the author of a fix does not close the objection to it as `{}`; the finding stays open", args.disposition.as_str()),
        )
        .reason("SELF_REVIEW")
        .hint(atip::Hint::text(format!(
            "an independent reviewer closes it from its own session (`{}`): one started from this session inherits its session variables and names its own with --session; if you fixed it, close it with `{}`",
            dismissal_shape(args, " --session <the reviewer's session>"),
            fixed_shape(args)
        )))
        .field("/session"),
    )
}

/// Whether a review rule the policy asks, at whatever level, wants a reviewer apart from the author.
fn asks_distinct_actor(lint: &LintPolicy) -> bool {
    [RuleId::REVIEW_MISSING, RuleId::BLOCKER_UNVERIFIED]
        .map(|rule| lint.now(rule))
        .into_iter()
        .any(|setting| {
            setting.level != Level::Off
                && matches!(
                    setting.options,
                    Options::ReviewMissing {
                        distinct_actor: true,
                        ..
                    } | Options::BlockerUnverified {
                        distinct_actor: true,
                        ..
                    }
                )
        })
}

/// Whether `session` raised `finding`, by the record that raised it: a close carries the session of whoever closed. A record with no
/// session, or none on record, is one's own only under the name that raised it.
fn raised_by(ctx: &GateContext, finding: &Finding, session: &SessionId, actor_id: &str) -> bool {
    let identity = finding.identity_key();
    let raised = ctx
        .findings
        .iter()
        .chain(archived_findings(ctx))
        .find(|version| {
            (&version.change_id, version.round, version.seq)
                == (&finding.change_id, finding.round, finding.seq)
                && (version.disposition() == FindingDisposition::Open
                    || version.envelope.activity
                        == Some(canon_model::envelope::RecordActivity::FindingRaised))
                && version.identity_key() == identity
        });
    match raised.and_then(|raised| raised.envelope.actor.session_id.as_ref()) {
        Some(raiser) => raiser == session,
        None => {
            raised.map_or(finding.reviewer.as_str(), |raised| {
                raised.envelope.actor.agent_id.as_str()
            }) == actor_id
        }
    }
}

/// The command shape `FINDING_REASON_REQUIRED`'s hint shows: this close,
/// with the one flag it lacks.
fn reason_shape(args: &FindingCloseArgs) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition {} --reason \"<why, one line>\"",
        args.change_id,
        args.round,
        args.seq,
        args.disposition.as_str()
    )
}

/// Stage the DISPOSITION TRANSITION of one already-committed finding
/// (`canon findings close`).
///
/// # Why this is a second verb and not a flag on `add`
/// [`run_add`] refuses an occupied natural key, and must: two different
/// findings under one `{change_id}__{round}__{seq}` are two reviewers'
/// work collapsed into one identity. But a finding's whole life is
/// `open` → `fixed`/`rejected`/`deferred`, and every reader folds by
/// natural key to the LATEST version precisely so the disposition
/// columns report the state NOW. Before this verb there was no way to
/// author that second version, so a repo that recorded its findings at
/// review time — the honest moment, while the reviewer still has them —
/// could never record that it fixed them. The disposition columns could
/// only ever report the state a finding was BORN in.
///
/// # The append, and what stays
/// This writes a NEW record; the committed one stays exactly where it
/// is. The ledger is append-only and the pair IS the history: `open` at
/// one instant, `fixed` at another, both attributable. `canon gate
/// promote` admits the second only after re-deriving
/// [`Finding::is_disposition_transition_of`] itself, so the exemption is
/// enforced at the authority and a hand-written body must clear the
/// same bar as this command's output.
pub fn run_close(repo: &Path, args: &FindingCloseArgs) -> u8 {
    run_close_as(repo, args, crate::role::Role::current(None))
}

/// [`run_close`] for the caller `declared` (`--as`, else `CANON_ROLE`, else none).
fn run_close_as(repo: &Path, args: &FindingCloseArgs, declared: Option<crate::role::Role>) -> u8 {
    let repo = resolve_repo_root(repo);
    let promote = match crate::write_mode::should_promote(&repo, args.promote) {
        Ok(promote) => promote,
        Err(error) => {
            return crate::read_cause::config_error(error.to_string())
                .emit("canon findings close", args.json);
        }
    };

    if args.round == 0 || args.seq == 0 {
        return crate::cli_error::refused(
            "FINDING_ARGUMENT_INVALID",
            format!(
                "finding id `{}_{}_{}` has a zero round or sequence; both parts start at 1",
                args.change_id.as_str(),
                args.round,
                args.seq
            ),
        )
        .hint(atip::Hint::text(
            "use `<change>_<round>_<seq>`, starting both numbers at 1",
        ))
        .field("/id")
        .emit("canon findings close", args.json);
    }

    // The role the record will carry, and who may close what (0.38): refused before anything is read or written.
    let closer = match closing_role(declared, args.role.as_ref()) {
        Ok(role) => role,
        Err(refusal) => return refusal.emit("canon findings close", args.json),
    };
    let dismisses = matches!(
        args.disposition,
        FindingDisposition::Rejected | FindingDisposition::Deferred
    );
    if let Some(role) = closer.as_ref().filter(|role| role.as_str() != "reviewer") {
        if dismisses {
            return closer_not_reviewer(args, Some(role)).emit("canon findings close", args.json);
        }
    }
    // The session the record carries: the one named, else the harness's (0.68). A harness id canon does not accept stops only the close
    // that is judged by it.
    let session = match &args.session_id {
        Some(named) => Some(named.clone()),
        None => match crate::authors::resolve_optional_session(None) {
            Ok(session) => session.map(|session| session.id),
            Err(refusal) if dismisses => return refusal.emit("canon findings close", args.json),
            Err(_) => None,
        },
    };

    // The same coherence pair `add` enforces, in this command's own
    // voice. It runs BEFORE the lookup so a caller who named the wrong
    // flags is told that, rather than being told a finding they spelled
    // correctly does not exist.
    if let (disposition, Some(rev)) = (args.disposition, &args.resolution_rev) {
        if disposition != FindingDisposition::Fixed {
            return crate::cli_error::refused("FINDING_RESOLUTION_REV_CONFLICT", format!("--resolution-rev {rev} was given with --disposition {}; only a `fixed` finding was closed by a commit, so drop the revision or set --disposition fixed",
                disposition.as_str()
            )).hint(atip::Hint::text("drop --resolution-rev, or set --disposition fixed")).field("/resolutionRev").emit("canon findings close", args.json);
        }
    }

    // `--reason`, refused before any lookup or write: owed by `rejected`
    // and `deferred`, never blank, always one line.
    match args.reason.as_deref() {
        None if dismisses => {
            return crate::cli_error::refused("FINDING_REASON_REQUIRED", format!("--disposition {0} requires --reason; a {0} finding with no recorded why leaves the next reader nothing to go on", args.disposition.as_str())).hint(atip::Hint::text(format!("run `{}`", reason_shape(args)))).field("/reason").emit("canon findings close", args.json);
        }
        Some(reason) if reason.trim().is_empty() => {
            return crate::cli_error::refused(
                "FINDING_REASON_REQUIRED",
                "--reason must be non-empty text; a blank reason records no why",
            )
            .hint(atip::Hint::text(format!("run `{}`", reason_shape(args))))
            .field("/reason")
            .emit("canon findings close", args.json);
        }
        Some(reason) => {
            if let Some((offset, separator)) = first_row_line_break(reason) {
                return crate::cli_error::refused("FINDING_REASON_REQUIRED", format!("--reason carries the line separator {separator:?} at byte offset {offset}; a reason is ONE line")).hint(atip::Hint::text(format!("run `{}` with the reason on one line", reason_shape(args)))).field("/reason").emit("canon findings close", args.json);
            }
        }
        None => {}
    }
    // After the options are complete, so a call that lacks one of them is told that first.
    if dismisses && closer.is_none() {
        return closer_not_reviewer(args, None).emit("canon findings close", args.json);
    }

    let resolution = match (args.disposition, args.resolution_rev.as_deref()) {
        (FindingDisposition::Fixed, rev) => {
            match crate::git_rev::bind(&repo, rev.unwrap_or(crate::git_rev::DEFAULT_REV)) {
                Ok(bound) => Some(bound),
                Err(refusal) => return refusal.emit("canon findings close", args.json),
            }
        }
        _ => None,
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
        Err(refusal) => return refusal.emit("canon findings close", args.json),
    };

    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings close", args.json),
    };
    let staging = GitTier::new(evidence_staging_dir(&ledger_root));

    // A STAGED occupant is refused rather than transitioned. The
    // original was never committed, so there is nothing to supersede —
    // and `canon gate promote` deliberately refuses two transitions of
    // one key in a single drain, since they have no defined order
    // between them. Editing the staged copy is the honest repair.
    let staged = staging
        .read(&TierQuery::kind(RecordKind::Finding))
        .map(|read| find_findings(args, read.records));
    match staged {
        Ok(held) if !held.is_empty() => {
            return crate::cli_error::refused("FINDING_CONFLICT", format!("`{}` round {} seq {} is still STAGED, never committed, so there is no recorded disposition to move. Run `canon gate promote` first, or delete the staged copy and re-author it with `canon findings create --disposition {}`.",
                args.change_id,
                args.round,
                args.seq,
                args.disposition.as_str()
            )).reason("STAGED").hint(atip::Hint::text("run `canon gate promote` first, then close the finding")).emit("canon findings close", args.json);
        }
        Ok(_) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings close", args.json);
        }
    }

    let recorded = match committed_findings(&scope.records) {
        Ok(recorded) => recorded,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings close", args.json);
        }
    };
    let mut held = find_findings(args, recorded.clone());
    // An id that names two different findings is refused: a close of it would move one of them, and the other reviewer's open blocker
    // could read as closed. Nothing is written.
    if held.len() > 1 {
        let next = match highest_seq(&args.change_id, args.round, &staging, &recorded) {
            Ok(highest) => highest.saturating_add(1),
            Err(e) => {
                return crate::read_cause::repo_error(e.to_string())
                    .emit("canon findings close", args.json);
            }
        };
        let named = held
            .iter()
            .map(|held| {
                format!(
                    "reviewer `{}`, {}, \"{}\", record `{}`",
                    held.finding.reviewer,
                    severity_slug(held.finding.severity),
                    held.finding.summary,
                    held.file
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        return crate::cli_error::refused("FINDING_CONFLICT", format!("`{}_{}_{}` names {} different findings ({named}); closing it would move one of them, not necessarily the one meant, so nothing was recorded.",
            args.change_id, args.round, args.seq, held.len()
        )).reason("AMBIGUOUS").hint(atip::Hint::text(format!("record one of them again with `canon findings create` under `--seq {next}` (the next free seq of `{}` round {}) and remove its old record file, then run `canon findings close` for the other", args.change_id, args.round))).emit("canon findings close", args.json);
    }
    let existing = match held.pop() {
        Some(held) => held.finding,
        None => {
            return crate::cli_error::refused("FINDING_NOT_FOUND", format!("no committed finding at (`{}`, round {}, seq {}). `close` moves an EXISTING finding's disposition; authoring a new one is `canon findings create`.",
                args.change_id, args.round, args.seq
            )).hint(atip::Hint::text("`canon findings list` shows the committed findings; author a new one with `canon findings create`")).emit("canon findings close", args.json);
        }
    };

    let updating_fixed_sha = existing.disposition() == FindingDisposition::Fixed
        && args.disposition == FindingDisposition::Fixed
        && args.resolution_rev.is_some()
        && resolution
            .as_ref()
            .is_some_and(|bound| existing.resolution_sha() != Some(&bound.sha));

    if existing.disposition() == args.disposition && !updating_fixed_sha {
        // Not an error: re-running a close is how a caller recovers from
        // a half-finished batch. But it stages NOTHING — an identical
        // body at one key is not a transition, `promote` would refuse
        // it, and saying so here is cheaper than a refusal two commands
        // later.
        crate::say!(
            args.json,
            "canon findings close: no-op — (`{}`, round {}, seq {}) is already `{}`; nothing staged.",
            args.change_id,
            args.round,
            args.seq,
            args.disposition.as_str()
        );
        crate::json_out::mark_unchanged();
        let noop = FindingCloseReport {
            landing: None,
            change_id: args.change_id.as_str(),
            round: args.round,
            seq: args.seq,
            from: None,
            disposition: args.disposition.as_str(),
        };
        crate::next::finish(
            &repo,
            "findings close",
            &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
            false,
            args.json,
            &noop,
        );
        return 0;
    }

    if dismisses {
        if let Some(refusal) = dismisses_own_blocker(&repo, args, &existing, session.as_ref()) {
            return refusal.emit("canon findings close", args.json);
        }
    }

    // Rebuilt FROM the committed record, so every content field survives
    // byte-identically and only the disposition pair moves. The envelope
    // is fresh: the transition happened NOW, authored by whoever ran
    // this, and stamping the original author's `at` would lose exactly
    // the fact that makes the pair a history.
    let close_authority = crate::authority::for_policy(&repo);
    let closed = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        closing_actor(&args.actor_id, closer.as_ref(), session.as_ref()),
    );
    // The first `fixed` close stays the first, over a new commit and over a dismissal: whoever read the fix is not asked again. One an
    // older canon closed gets no mark when only its commit moves.
    let mark = if args.disposition != FindingDisposition::Fixed
        || (updating_fixed_sha && existing.first_fixed.is_none())
    {
        existing.first_fixed.clone()
    } else {
        match first_fixed(&repo, &existing, closed.at, &closed.actor) {
            Ok(mark) => Some(mark),
            Err(refusal) => return refusal.emit("canon findings close", args.json),
        }
    };
    let mut transitioned = Finding::new(
        closed
            .with_authority(close_authority)
            .with_activity(canon_model::envelope::RecordActivity::FindingClosed),
        existing.change_id.clone(),
        existing.round,
        existing.seq,
        existing.severity,
        existing.reviewer.as_str(),
        existing.summary.as_str(),
    );
    transitioned = match (args.disposition, resolution) {
        (FindingDisposition::Fixed, Some(resolution)) => {
            let mut next = transitioned
                .fixed_by(resolution.sha)
                .with_resolution_code(&resolution.code_tree, resolution.worktree_dirty);
            if updating_fixed_sha
                && existing.resolution_code_tree.as_deref() == Some(resolution.code_tree.as_str())
            {
                next = next.with_fixed_at(existing.fixed_at.unwrap_or(existing.envelope.at));
            }
            next
        }
        (FindingDisposition::Rejected, _) => transitioned.rejected(),
        (FindingDisposition::Deferred, _) => transitioned.deferred(),
        // Unreachable: the parser takes only the three dispositions that close a finding (`CLOSE_DISPOSITION_VALUES`).
        (FindingDisposition::Open, _) => {
            unreachable!("`--disposition open` is refused by the parser: a finding is not reopened")
        }
        // Unreachable: a `fixed` close always binds a commit above.
        (FindingDisposition::Fixed, None) => unreachable!("a fixed close always resolves a commit"),
    };
    transitioned.first_fixed = mark;
    if let Some(sha) = existing.reviewed_sha.clone() {
        transitioned = transitioned.reviewing_sha(sha);
    }
    transitioned.commit_defaulted = existing.commit_defaulted;
    if let (Some(tree), Some(dirty)) = (&existing.code_tree, existing.worktree_dirty) {
        transitioned = transitioned.with_code(tree, dirty);
    }
    if let Some(sha) = existing.introduced_by.clone() {
        transitioned = transitioned.with_introduced_by(sha);
    }
    if existing.introduced_unknown {
        transitioned = transitioned.introduced_unknown();
    }
    if let Some(review_id) = existing.review_id {
        transitioned = transitioned.raised_in_review(review_id);
    }
    if let Some(file_ref) = &existing.file_ref {
        transitioned = transitioned.with_file_ref(file_ref.as_str());
    }
    if let Some(file_quote) = &existing.file_quote {
        transitioned = transitioned.with_file_quote(file_quote.clone());
    }
    if let Some(pointer) = &existing.pointer {
        transitioned = transitioned.with_pointer(pointer.clone());
    }
    if let Some(repro_cmd) = &existing.repro_cmd {
        transitioned = transitioned.with_repro_cmd(repro_cmd.as_str());
    }
    if let Some(observed) = &existing.observed {
        transitioned = transitioned.with_observed(observed.as_str());
    }
    if let Some(expected_outcome) = &existing.expected_outcome {
        transitioned = transitioned.with_expected_outcome(expected_outcome.as_str());
    }
    if let Some(reason) = &args.reason {
        transitioned = transitioned.with_reason(reason.trim());
    } else if updating_fixed_sha {
        if let Some(reason) = &existing.reason {
            transitioned = transitioned.with_reason(reason.as_str());
        }
    }
    // The scenarios it is about carry over: a close takes no list of its
    // own, and dropping them would widen the re-verification to the suite.
    transitioned = transitioned.with_scenario_ids(existing.scenario_ids.iter().cloned());
    // The stage and the escalation carry over (0.61): a closed over-cap finding never reads as unescalated, and its
    // stage is the one it was written with. A finding written before 0.61 carries neither, and its close carries none.
    if let Some(stage) = existing.stage {
        transitioned = transitioned.in_stage(stage);
    }
    if let Some(escalation) = &existing.escalation {
        transitioned = transitioned.escalated(escalation.clone());
    }
    // The tag is this version's own (0.58): the step the close was made in, never the finding's.
    if let Some((workflow, step)) = &tag {
        transitioned = transitioned.with_workflow_tag(workflow, step);
    }

    // The predicate `canon gate promote` will re-derive, asserted here
    // so a divergence between this construction and the exemption fails
    // LOUDLY at authoring time rather than as a refusal the operator
    // cannot act on.
    debug_assert!(
        transitioned.is_disposition_transition_of(&existing),
        "a close must construct a body that `promote`'s exemption accepts"
    );

    transitioned.envelope.advisory = tolerance.mark();
    let body = serde_json::to_value(&transitioned).expect("a Finding always serializes");
    let (staging_dir, ledger_dir) = (evidence_staging_dir(&ledger_root), ledger_root.as_path());
    let targets: Vec<&Path> = if promote {
        vec![staging_dir.as_path(), ledger_dir]
    } else {
        vec![staging_dir.as_path()]
    };
    if let Some(code) =
        crate::write_mode::refuse_unwritable(&targets, "canon findings close", args.json)
    {
        return code;
    }
    match staging.write(&RawWrite(RawRecord(body))) {
        Ok(receipt) => {
            let settled = crate::gate::promote_after_stage(
                "canon findings close",
                "FINDING_INCOMPLETE",
                &ledger_root,
                &receipt.location,
                promote,
                args.json,
            );
            crate::record_scope::wrote(&ledger_root, RecordKind::Finding);
            tolerance.say("canon findings close");
            crate::say!(
                args.json,
                "canon findings close: {} — {} round {} seq {} ({} → {}) — {}",
                settled.landed(&receipt.location),
                args.change_id,
                args.round,
                args.seq,
                existing.disposition().as_str(),
                args.disposition.as_str(),
                settled.suffix()
            );
            if settled.exit_code() == 0 {
                let record = FindingCloseReport {
                    landing: Some(settled.landing(&receipt.location)),
                    change_id: args.change_id.as_str(),
                    round: args.round,
                    seq: args.seq,
                    from: Some(existing.disposition().as_str()),
                    disposition: args.disposition.as_str(),
                };
                crate::next::finish(
                    &repo,
                    "findings close",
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
            .emit("canon findings close", args.json),
    }
}

/// A finding `tier` holds under a natural key, at its latest version, and the record file of that version.
struct Held {
    finding: Finding,
    /// `<change>_<round>_<seq>_<hash>.json`, the name the ledger gives the record.
    file: String,
}

/// The CURRENT findings `tier` holds under `args`' natural key: one per identity
/// ([`Finding::identity_key`]), each at its latest version, never merely the first one read. An id
/// that two reviewers recorded in separate checkouts holds two.
///
/// # Why a fold and not a first match
/// A finding's key can legitimately carry more than one committed
/// record now: that is exactly what a transition appends. Reading the
/// first match would answer with whichever version the walk reached
/// first, so a second close would compare against the ORIGINAL `open`
/// body, miss the no-op, and stage a third record that says nothing new.
/// The fold is `canon_store::fold::fold_latest_by_key` — the ONE
/// supersession rule every reader of this corpus already uses, so this
/// command's idea of "the current disposition" is the same one
/// `.canon/REPORT.md` prints.
///
/// # What it matches on
/// The PARSED record's own key fields, not a re-`format!`ed composite
/// string — [`occupied_by`]'s "never a second `format!` of the
/// composite" rule turned one step further. That function must compare
/// key strings because it works from raw bodies; this one already
/// deserializes to return a `Finding` at all, so comparing the three
/// typed fields is both cheaper and immune to the key grammar changing
/// underneath it.
///
/// A record too malformed to parse as a `Finding` is invisible here for
/// [`occupied_by`]'s stated reason: it carries no readable body, every
/// consumer of the corpus already skips it, and `canon gate promote`
/// refuses it on its own.
///
/// [`occupied_by`]: super::add::occupied_by
fn find_findings(args: &FindingCloseArgs, records: Vec<RawRecord>) -> Vec<Held> {
    let versions: Vec<(Finding, String, serde_json::Value)> = records
        .into_iter()
        .filter_map(|raw| {
            let finding = Finding::from_body(&raw.0).ok()?;
            (finding.change_id == args.change_id
                && finding.round == args.round
                && finding.seq == args.seq)
                .then(|| (finding, content_digest(&raw.0), raw.0))
        })
        .collect();
    fold_latest_by_key(
        versions,
        |(f, _, _)| f.identity_key(),
        |(f, _, _)| f.envelope.at,
        |(f, _, _)| f.envelope.schema,
        |(_, digest, _)| digest.as_str(),
    )
    .into_values()
    .map(|(finding, _, body)| Held {
        file: record_file(&body),
        finding,
    })
    .collect()
}

/// The name the ledger gives the record `body`: `<change>_<round>_<seq>_<hash>.json`.
fn record_file(body: &serde_json::Value) -> String {
    canon_store::partition::expected_relative_path(RecordKind::Finding, body)
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "(unnamed)".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::add::run_add;
    use crate::finding::arguments::{close_disposition_parser, CLOSE_DISPOSITION_VALUES};
    use crate::finding::tests::{args, git_repo, staged_bodies};

    /// A close by a caller who declared the role its disposition needs (`rejected` and `deferred` are the reviewer's), else none, whoever
    /// runs the tests: the role of the environment is never read here.
    fn run_close(repo: &Path, args: &FindingCloseArgs) -> u8 {
        let dismisses = matches!(
            args.disposition,
            FindingDisposition::Rejected | FindingDisposition::Deferred
        );
        run_close_as(repo, args, dismisses.then_some(crate::role::Role::Reviewer))
    }

    fn close_args(
        change_id: &str,
        round: u32,
        seq: u32,
        disposition: FindingDisposition,
    ) -> FindingCloseArgs {
        FindingCloseArgs {
            change_id: ChangeId::parse(change_id).unwrap(),
            round,
            seq,
            disposition,
            resolution_rev: None,
            reason: matches!(
                disposition,
                FindingDisposition::Rejected | FindingDisposition::Deferred
            )
            .then(|| "by design".to_string()),
            actor_id: "canon".to_string(),
            role: Some(RoleId::parse("reviewer").unwrap()),
            session_id: None,
            workflow: None,
            step: None,
            promote: crate::write_mode::PromoteFlag::Config,
            json: false,
        }
    }

    fn committed_bodies(repo: &Path) -> Vec<serde_json::Value> {
        let committed = GitTier::new(GateCtx::from_repo(repo).ledger_root);
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading ledger")
            .records
            .into_iter()
            .map(|raw| raw.0)
            .collect()
    }

    /// Commit whatever is staged, the way `canon gate promote` would,
    /// so the close path under test sees a COMMITTED occupant. Written
    /// through the tier rather than by moving files, so the committed
    /// copy lands at its own content-derived path.
    fn promote_staged(repo: &Path) {
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        let staging = GitTier::new(evidence_staging_dir(&ledger_root));
        let committed = GitTier::new(&ledger_root);
        for raw in staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading staging")
            .records
        {
            committed
                .write(&RawWrite(raw))
                .expect("committing the staged finding");
        }
        std::fs::remove_dir_all(evidence_staging_dir(&ledger_root)).expect("draining staging");
    }

    /// The gap s46 closes. A finding raised `open` at review time — the
    /// honest moment — must be closeable, and before `close` existed the
    /// disposition columns could only ever report the state a finding
    /// was BORN in.
    #[test]
    fn close_stages_a_transition_that_preserves_every_content_field() {
        let (dir, _initial) = git_repo();
        let src = dir.path().join("crates/canon-cli/src/finding.rs");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, "line one\nline two\nline three\n").unwrap();
        canon_store::git::GitCall::new(dir.path())
            .args(["add", "crates/canon-cli/src/finding.rs"])
            .run()
            .unwrap();
        canon_store::git::GitCall::new(dir.path())
            .args(["commit", "-m", "add cited file"])
            .run()
            .unwrap();
        let head = canon_store::git::GitCall::new(dir.path())
            .args(["rev-parse", "HEAD"])
            .run()
            .unwrap()
            .stdout_trimmed();
        let mut raised = args("s44-spec-derived-worklist", 1, 1);
        raised.file_ref = Some("crates/canon-cli/src/finding.rs:1-2".to_string());
        raised.introduced_rev = Some(head.clone());
        raised.introduced_unknown = false;
        raised.rev = head.clone();
        assert_eq!(run_add(dir.path(), &raised), 0);
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.clone());
        close.actor_id = "someone-who-fixed-it".to_string();
        assert_eq!(run_close(dir.path(), &close), 0);

        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        let body = &staged[0];
        assert_eq!(body["disposition"].as_str(), Some("fixed"));
        assert_eq!(body["resolution_sha"].as_str(), Some(head.as_str()));
        for (field, expected) in [
            ("severity", "blocker"),
            ("reviewer", "reviewer-1"),
            ("summary", "the release count was typed from memory"),
            ("file_ref", "crates/canon-cli/src/finding.rs:1-2"),
        ] {
            assert_eq!(
                body[field].as_str(),
                Some(expected),
                "`{field}` is READ from the committed record, never re-typed"
            );
        }
        assert_eq!(
            body["introduced_by"].as_str(),
            Some(head.as_str()),
            "the sourced introducing commit survives the transition"
        );
        assert_eq!(body["reviewed_sha"].as_str(), Some(head.as_str()));
        assert_eq!(
            body["actor"]["agent_id"].as_str(),
            Some("someone-who-fixed-it"),
            "the TRANSITION's author is recorded, not the original finding's"
        );
    }

    /// The committed record is untouched: the ledger is append-only and
    /// the pair IS the history.
    #[test]
    fn close_never_edits_the_record_it_supersedes() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let before = committed_bodies(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        assert_eq!(
            committed_bodies(dir.path()),
            before,
            "close appends; it must never rewrite the committed corpus"
        );
    }

    /// Re-running a close is how a caller recovers from a half-finished
    /// batch, so it exits 0 — but it must stage NOTHING, because an
    /// identical disposition carries no new fact and `canon gate
    /// promote` would refuse the append.
    #[test]
    fn closing_to_the_current_disposition_is_a_no_op_that_stages_nothing() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        promote_staged(dir.path());

        assert_eq!(
            run_close(dir.path(), &close),
            0,
            "a repeated close is recovery, not an error"
        );
        assert!(
            staged_bodies(dir.path()).is_empty(),
            "the current disposition is already `fixed`, so there is nothing to append"
        );
    }

    /// The no-op is judged against the CURRENT version. Reading the
    /// first record at the key instead would compare a second close
    /// against the original `open` body and stage a third record saying
    /// nothing new.
    #[test]
    fn the_current_disposition_is_the_latest_version_not_the_first_read() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        promote_staged(dir.path());
        assert_eq!(
            committed_bodies(dir.path()).len(),
            1,
            "the ledger holds the key's current version: the fixed one"
        );
        let ledger_root = GateCtx::from_repo(dir.path()).ledger_root;
        assert_eq!(
            GitTier::new(ledger_root)
                .read_history(RecordKind::Finding)
                .unwrap()
                .records
                .len(),
            2,
            "the open version it replaced is in the archive"
        );

        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    1,
                    1,
                    FindingDisposition::Rejected
                )
            ),
            0
        );
        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0]["disposition"].as_str(), Some("rejected"));
        assert!(staged[0].get("resolution_sha").is_none(), "moving off `fixed` clears the sha rather than leaving it to contradict the disposition");
    }

    /// `close` moves an EXISTING finding. Authoring a new one is `add`,
    /// and conflating them would let a typo in `--seq` mint a finding
    /// nobody raised.
    #[test]
    fn close_refuses_a_key_no_committed_finding_holds() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    9,
                    9,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A staged-but-unpromoted finding has no recorded disposition to
    /// move, and `canon gate promote` refuses two transitions of one key
    /// in a single drain. Editing the staged copy is the honest repair,
    /// and the refusal says so.
    #[test]
    fn close_refuses_a_finding_that_was_never_committed() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 2);
        assert_eq!(
            staged_bodies(dir.path()).len(),
            1,
            "the staged original is left exactly as it was"
        );
    }

    /// `close --disposition fixed` with no `--resolution-rev` resolves
    /// HEAD; any other disposition refuses one.
    #[test]
    fn close_defaults_fixed_to_head_and_refuses_a_rev_on_other_dispositions() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut with_rev = close_args(
            "s44-spec-derived-worklist",
            1,
            1,
            FindingDisposition::Rejected,
        );
        with_rev.resolution_rev = Some(head.to_string());
        assert_eq!(
            run_close(dir.path(), &with_rev),
            2,
            "only a `fixed` finding was closed by a commit"
        );
        assert!(
            staged_bodies(dir.path()).is_empty(),
            "the refusal stages nothing"
        );

        assert_eq!(
            run_close(
                dir.path(),
                &close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed)
            ),
            0
        );
        assert_eq!(
            staged_bodies(dir.path())[0]["resolution_sha"].as_str(),
            Some(head.as_str())
        );
    }

    /// A resolution sha nobody can check out closes nothing.
    #[test]
    fn close_refuses_a_resolution_sha_this_repo_does_not_hold() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some("b".repeat(40));
        assert_eq!(run_close(dir.path(), &close), 2);
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A declared role that is not the reviewer's closes `rejected` and `deferred` nowhere, and the declared role is the caller's to give.
    #[test]
    fn a_declared_implementer_does_not_close_rejected_and_a_declared_reviewer_does() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let mut close = close_args(
            "s44-spec-derived-worklist",
            1,
            1,
            FindingDisposition::Rejected,
        );
        close.role = None;
        assert_eq!(
            run_close_as(dir.path(), &close, Some(crate::role::Role::Implementer)),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
        assert_eq!(
            run_close_as(dir.path(), &close, Some(crate::role::Role::Reviewer)),
            0
        );
    }

    /// A finding is never reopened: `findings close` takes the three dispositions that close one, and a defect that came back is a new finding.
    #[test]
    fn close_takes_the_three_closing_dispositions_and_not_open() {
        use clap::builder::TypedValueParser as _;
        let command = clap::Command::new("close");
        let parser = close_disposition_parser();
        for word in ["fixed", "rejected", "deferred"] {
            assert!(
                parser
                    .parse_ref(&command, None, std::ffi::OsStr::new(word))
                    .is_ok(),
                "{word}"
            );
        }
        assert!(
            parser
                .parse_ref(&command, None, std::ffi::OsStr::new("open"))
                .is_err(),
            "`open` closes nothing"
        );
        assert_eq!(CLOSE_DISPOSITION_VALUES, ["fixed", "rejected", "deferred"]);
    }

    /// 1-based, like `add`'s: no finding was ever authored under a 0.
    #[test]
    fn close_carries_repro_proof_fields_byte_identically() {
        let (dir, head) = git_repo();
        let mut add = args("s44-spec-derived-worklist", 1, 1);
        add.repro_cmd = Some("cargo test -p canon-cli".to_string());
        add.observed = Some("exit 101: panic in close".to_string());
        add.expected_outcome = Some("exit 0: finding closed".to_string());
        assert_eq!(run_add(dir.path(), &add), 0);
        promote_staged(dir.path());

        let mut close = close_args(
            "s44-spec-derived-worklist",
            1,
            1,
            FindingDisposition::Fixed,
        );
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);

        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        let closed = Finding::from_body(&staged[0]).expect("closed finding parses");
        assert_eq!(closed.repro_cmd.as_deref(), Some("cargo test -p canon-cli"));
        assert_eq!(
            closed.observed.as_deref(),
            Some("exit 101: panic in close")
        );
        assert_eq!(
            closed.expected_outcome.as_deref(),
            Some("exit 0: finding closed")
        );
    }

    #[test]
    fn close_refuses_a_zero_round_or_seq() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    0,
                    1,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    1,
                    0,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
    }
}
