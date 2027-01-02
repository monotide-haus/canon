//! The review round cap at write time (0.61, the rule `review-rounds`): what `canon reviews brief` and `canon findings
//! create` check about `--round` and `--escalation`, and the shipped-change exemption of the gate's `review-round-cap`.
//!
//! The checks run in one order for both commands: the arguments (the shape of `--escalation`, a validator), the policy
//! ([`read_cap`]), whether the escalation lifts anything ([`check_escalation_needed`], `ESCALATION_UNNEEDED`: it reads the
//! policy and the arguments alone, so it comes before the identical-repeat path and a repeat never hides it), the
//! identical-repeat path of the command (`unchanged`), then the cap (`OVER_CAP`), then the backward rule (`BACKWARD`), the same text (`SAME_TEXT`) and a first code round past the cap (`FIRST_ROUND`).
//! While the rule is off no review state is read for the cap.
//!
//! Where the rule was turned on later (0.61.5) the limit of a stage depends on the rounds recorded before it
//! ([`canon_gate::review_round_cap::Limit`]). A round within `max_rounds` is within every limit, so that part of
//! `ESCALATION_UNNEEDED` stays where it was; for a later round [`escalation_to_store`] reads the rounds and judges the
//! escalation, still before the identical-repeat path.
//!
//! Rounds count per change and per stage. The plan stage is the plan reviews of the change and its plan-stage findings
//! together, one set that both commands read ([`RoundState`]), so a plan finding filed under a later round makes an
//! earlier plan review backward in the same way for both. A backward round is never lifted by an escalation.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use canon_gate::lint::{At, Outcome, RuleId};
use canon_gate::policy::PolicyResolution;
use canon_gate::review_round_cap::{
    CapUnreadable, Limit, highest_round, plan_review_ids, violation_change,
};
use canon_gate::{FailureClass, GateContext, GateCtx, ReviewCap, Violation};
use canon_model::layout::{Component, name, split_key};
use canon_model::{ChangeId, Escalation, Finding, FindingStage, RecordKind, Review, ReviewId};
use canon_store::git_tier::{GitTier, SharedRead};
use canon_store::snapshot::Snapshot;
use canon_store::tier::TierQuery;

use crate::advisory::Tolerance;
use crate::cli_error::CliError;

/// The shapes `--escalation` takes, as a hint and a help text name them. An older record's ticket spelling is accepted too
/// ([`Escalation::well_formed`]) and is not named here.
pub const ESCALATION_SHAPES: &str = "GT-<number>, MEM-<id> or https://<url>";

/// The value parser of `--escalation`: a ticket typed `gt-<number>` is recorded as `GT-<number>`; nothing is trimmed.
pub(crate) fn parse_escalation(text: &str) -> Result<String, std::convert::Infallible> {
    Ok(crate::relay::spell_ticket(text))
}

/// The refusal of an `--escalation` that is blank, more than one line, or of no shape [`Escalation::well_formed`] accepts, under `code` (the
/// command's argument code), reason `ESCALATION_SHAPE`.
pub fn check_shape(escalation: Option<&str>, code: &'static str) -> Result<(), CliError> {
    let Some(reference) = escalation else {
        return Ok(());
    };
    if Escalation::well_formed(reference) {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        code,
        format!("--escalation `{reference}` is not a reference to the human's decision: it is one line in one of the shapes {ESCALATION_SHAPES}"),
    )
    .reason("ESCALATION_SHAPE")
    .field("/escalation")
    .hint(atip::Hint::text(format!(
        "pass the decision ticket, the memory id or the URL of the human's decision as {ESCALATION_SHAPES}"
    ))))
}

/// The cap `.canon/policy.yaml` sets: `None` when the file is absent or `review-rounds` is off. A file that does not parse and
/// lint rules that cannot be told are `CONFIG_INVALID` with reason `POLICY`: a round is never checked against a cap canon could
/// not read, and an unparsable file never turns the cap off. The judgement is the gate's own
/// ([`canon_gate::review_round_cap::cap`]).
pub fn read_cap(repo: &Path) -> Result<Option<ReviewCap>, CliError> {
    let policy = PolicyResolution::resolve(repo, &canon_policy::SchemaRegistry::load());
    crate::advisory::sound(&policy.lint)?;
    canon_gate::review_round_cap::cap(&policy).map_err(|unreadable| match unreadable {
        CapUnreadable::Policy(detail) | CapUnreadable::Section(detail) => {
            crate::advisory::unsound(&detail)
        }
    })
}

/// `ESCALATION_UNNEEDED` under `code` (the command's argument code) when `--escalation` is given for a round the cap does
/// not refuse: within it, or with no cap. It reads the policy and the arguments alone, so it runs before the
/// identical-repeat path: a repeat of a stored record never hides an escalation that lifts nothing. A round past the cap
/// that a start time still allows is [`escalation_to_store`]'s to refuse.
pub fn check_escalation_needed(
    cap: Option<ReviewCap>,
    round: u32,
    escalation: Option<&str>,
    code: &'static str,
) -> Result<(), CliError> {
    unneeded(
        cap.map(|cap| Limit::new(cap, None)),
        round,
        escalation,
        code,
    )
}

fn unneeded(
    limit: Option<Limit>,
    round: u32,
    escalation: Option<&str>,
    code: &'static str,
) -> Result<(), CliError> {
    if escalation.is_none() || limit.is_some_and(|limit| round > limit.round) {
        return Ok(());
    }
    let why = match limit {
        Some(limit) => format!("round {round} is within {}", limit.named("")),
        None => "the policy sets no review round cap (no `review-rounds` in .canon/policy.yaml)"
            .to_string(),
    };
    Err(crate::cli_error::refused(
        code,
        format!("--escalation lifts only a round past the cap, and {why}; an escalation is recorded only when it lifted something, so nothing was written"),
    )
    .reason("ESCALATION_UNNEEDED")
    .field("/escalation")
    .hint(atip::Hint::text("drop --escalation and run the command again")))
}

/// The escalation a write stores: the given reference with its actor. An escalation is recorded only when it lifted
/// something, so one for a round within the stage's limit is refused (`ESCALATION_UNNEEDED` under `code`). Only a cap with
/// a start time needs the rounds for that; `state` reads them then.
pub fn escalation_to_store(
    ask: &Ask<'_>,
    actor: &str,
    code: &'static str,
    state: impl FnOnce(ReviewCap) -> Result<RoundState, CliError>,
) -> Result<Option<Escalation>, CliError> {
    let (Some(cap), Some(reference)) = (ask.cap, ask.escalation) else {
        return Ok(None);
    };
    let limit = match cap.since {
        Some(_) => state(cap)?.limit(cap, ask.change, ask.stage),
        None => Limit::new(cap, None),
    };
    unneeded(Some(limit), ask.round, ask.escalation, code)?;
    Ok(Some(Escalation {
        reference: reference.to_string(),
        actor: actor.to_string(),
    }))
}

/// The refusal of a round-taking write that stands on a review or finding record that does not read (`RECORD_CORRUPT`):
/// the rounds, or the stage of a finding, cannot be told from what is left, so nothing is written.
pub fn record_corrupt(message: &str) -> CliError {
    crate::cli_error::refused("RECORD_CORRUPT", message.to_string()).hint(atip::Hint::text(
        "inspect the record named in the error and restore a well-formed one, then run the command again",
    ))
}

/// The refusal of a round-taking write whose read of a store fails: an entry the store refuses to read (a symlink, a
/// misplaced file) is a record that does not read (`RECORD_CORRUPT`, with `consequence` after its detail); a store that
/// cannot be read at all (permissions, I/O, a directory that cannot be listed) is the read error of the repository, told
/// by the system's own error.
pub fn store_unreadable(error: canon_store::tier::StoreError, consequence: &str) -> CliError {
    match error {
        canon_store::tier::StoreError::Io(ref source)
        | canon_store::tier::StoreError::Scan { ref source, .. } => {
            crate::read_cause::repo_error_of(
                crate::read_cause::of_io(source),
                format!("the ledger: {error}"),
            )
        }
        canon_store::tier::StoreError::Policy(detail) => {
            record_corrupt(&format!("the ledger: {detail}; {consequence}"))
        }
        canon_store::tier::StoreError::Layout(violation) => record_corrupt(&format!(
            "{}: {}; {consequence}",
            violation.subject, violation.detail
        )),
        other => crate::read_cause::repo_error(other.to_string()),
    }
}

/// Whether the record named `key` can be a review, a finding or a decision (`change_state`) of one of `changes`: one of theirs,
/// or a name that tells no change.
pub(crate) fn may_be_of(kind: RecordKind, key: &str, changes: &[&str]) -> bool {
    match (kind, split_key(key)) {
        // `<project>_change_<id>` and `<project>_scenario_<id>`
        (RecordKind::Review, Some((_, rest))) => match split_key(rest) {
            Some(("change", id)) => changes.contains(&id),
            Some(("scenario", _)) => false,
            _ => true,
        },
        // `<change>`
        (RecordKind::ChangeState, _) => {
            canon_model::layout::unescape(key).is_none_or(|id| changes.contains(&id.as_str()))
        }
        // `<change>_<round>_<seq>`
        (_, Some((id, rest)))
            if rest.split('_').count() == 2
                && rest.split('_').all(|number| number.parse::<u32>().is_ok()) =>
        {
            changes.contains(&id)
        }
        _ => true,
    }
}

/// The review, finding and `change_state` records of `repo` that do not read and can be of one of `changes`: each file's path from the
/// repository's root, and why.
pub(crate) fn unread_records(
    repo: &Path,
    changes: &[&str],
) -> Result<Vec<(String, String)>, CliError> {
    let ledger_root = GateCtx::from_repo(repo).ledger_root;
    let unreadable = |error: canon_store::tier::StoreError| {
        store_unreadable(error, "nothing was decided on part of the records")
    };
    let ledger = GitTier::new(&ledger_root);
    let staging_root = crate::gate::evidence_staging_dir(&ledger_root);
    let staging = GitTier::new(&staging_root);
    let archive_root = canon_store::archive::archive_root_of(&ledger_root);
    let mut found = Vec::new();
    for kind in [
        RecordKind::Review,
        RecordKind::Finding,
        RecordKind::ChangeState,
    ] {
        let query = TierQuery::kind(kind);
        let archived = ledger
            .archive_names(kind)
            .map_err(unreadable)?
            .read(|key| may_be_of(kind, key, changes))
            .map_err(unreadable)?;
        let reads = [
            (
                Some(&ledger_root),
                ledger.read_shared(&query).map_err(unreadable)?,
            ),
            (
                Some(&staging_root),
                staging.read_shared(&query).map_err(unreadable)?,
            ),
            (archive_root.as_ref(), archived),
        ];
        for (root, read) in reads {
            for violation in read.violations {
                let stem = Path::new(&violation.subject)
                    .file_stem()
                    .and_then(std::ffi::OsStr::to_str);
                let key = stem.and_then(canon_model::layout::split_stem);
                // a file not named as its content computes says nothing of its change by its name
                let elsewhere = !violation.detail.starts_with("layout: ")
                    && key.is_some_and(|(key, _)| !may_be_of(kind, key, changes));
                if elsewhere {
                    continue;
                }
                let path = root.map_or_else(
                    || PathBuf::from(&violation.subject),
                    |root| root.join(&violation.subject),
                );
                let path = path.strip_prefix(repo).unwrap_or(&path);
                found.push((path.display().to_string(), violation.detail));
            }
        }
    }
    Ok(found)
}

/// `RECORD_CORRUPT` while [`unread_records`] has a file, which it names, while [`whole_evidence`] refuses, or while records are
/// missing that stop the gate of one of `changes` too: a delegated decision is judged on every record of the change, or not made.
pub(crate) fn whole_history(ctx: &GateContext, changes: &[&str]) -> Result<(), CliError> {
    let repo = ctx.ctx.repo.as_path();
    let Some((path, detail)) = unread_records(repo, changes)?.into_iter().next() else {
        whole_evidence(ctx)?;
        return none_missing(repo, changes);
    };
    Err(unread(
        &path,
        &path,
        &detail,
        "a delegated decision is judged on every review, finding and approval record of the change",
    ))
}

/// `RECORD_CORRUPT` while evidence of the ledger does not read, by the rule of `canon gate check`
/// ([`canon_gate::ledger::unread_evidence`]): the line that does not read may be the newest verdict, so nothing is decided on
/// an older one.
pub(crate) fn whole_evidence(ctx: &GateContext) -> Result<(), CliError> {
    let Some(violation) = canon_gate::ledger::unread_evidence(ctx).next() else {
        return Ok(());
    };
    let place = ctx.ctx.ledger_root.join(&violation.subject);
    let place = place.strip_prefix(&ctx.ctx.repo).unwrap_or(&place);
    let place = place.display().to_string();
    // `<file>:<line>`
    let file = match place.rsplit_once(':') {
        Some((file, line)) if line.bytes().all(|b| b.is_ascii_digit()) => file,
        _ => place.as_str(),
    };
    Err(unread(
        file,
        &place,
        &violation.detail,
        "the line may hold the newest verdict, and nothing is decided on an older one",
    ))
}

/// The refusal over the file `path`, which does not read at `place`; `rule` says why that stops the write.
fn unread(path: &str, place: &str, detail: &str, rule: &str) -> CliError {
    let here = format!(
        "restore it from git history: `git log --oneline -- {path}`, then `git checkout <commit> -- {path}`; a file git has no commit of is for a person to mend"
    );
    let there = format!(
        "whoever runs the server restores `{path}` from the history of the records, or mends it where the history holds none"
    );
    crate::cli_error::refused(
        "RECORD_CORRUPT",
        format!("`{place}` does not read: {detail}; {rule}, so nothing was written"),
    )
    .hint(atip::Hint::text(format!(
        "canon cannot mend the file; {}, then run the command again",
        crate::served::or(&here, &there)
    )))
}

/// The refusal while records are missing since a server's git host was put back and [`crate::missing::Missing::stops`] one of
/// `changes`.
fn none_missing(repo: &Path, changes: &[&str]) -> Result<(), CliError> {
    let Some(missing) = crate::missing::read(repo)? else {
        return Ok(());
    };
    // a name that is no change's is judged as the whole repository
    let judged: Option<Vec<ChangeId>> = changes
        .iter()
        .map(|change| ChangeId::parse(*change).ok())
        .collect();
    let judged = judged.as_deref();
    if !missing.stops(judged) {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        "RECORD_CORRUPT",
        format!(
            "{}; a delegated decision is judged on every record of the change, so nothing was written",
            missing.reason(judged)
        ),
    )
    .hint(atip::Hint::text(
        "run `canon records missing` for the list, and have the marked records written again; once the server's operator has ended it, run the command again",
    )))
}

/// Why a round state that is not whole refuses the write.
const CONSEQUENCE: &str =
    "the review rounds of a change are never judged on part of its history, so nothing was written";

fn corrupt(subject: &str, detail: &str) -> CliError {
    record_corrupt(&format!("{subject}: {detail}; {CONSEQUENCE}"))
}

/// The reviews of `read`; one that does not read refuses the write.
fn reviews_of(read: SharedRead) -> Result<Vec<Review>, CliError> {
    if let Some(violation) = read.violations.first() {
        return Err(corrupt(&violation.subject, &violation.detail));
    }
    read.records
        .iter()
        .map(|raw| {
            <Review as serde::Deserialize>::deserialize(&raw.0).map_err(|e| {
                corrupt(
                    "a review record",
                    &format!("does not read as a review: {e}"),
                )
            })
        })
        .collect()
}

/// Add the findings of `read` to `findings`. One that does not read refuses the write when `judged`, and is left out otherwise.
fn findings_into(
    findings: &mut Vec<Finding>,
    read: SharedRead,
    judged: bool,
) -> Result<(), CliError> {
    if let (true, Some(violation)) = (judged, read.violations.first()) {
        return Err(corrupt(&violation.subject, &violation.detail));
    }
    for raw in &read.records {
        match Finding::from_body(&raw.0) {
            Ok(finding) => findings.push(finding),
            Err(violation) if judged => return Err(corrupt(&violation.subject, &violation.detail)),
            Err(_) => {}
        }
    }
    Ok(())
}

/// What a change's rounds stand on: every review the ledger holds, the change's reviews the archive holds (its plan reviews,
/// named `change_<id>`), and the findings the staging area and the ledger hold (the set `canon findings create` reads for the
/// next free seq), staged ones included. A staged finding that does not read is left out only when the write promotes right
/// after it (`promote_follows`): it is not history, the gate's promote never commits it, and where that promote refuses the
/// staged set the write stops on its established refusal (`FINDING_INCOMPLETE`, reason `PROMOTION_INVALID`). When no promote
/// follows (`write.promote: manual`, `--no-promote`, a plan review), nothing else would judge it before the rounds are, so it
/// is refused like a committed one. Under a cap with a start time the change's finding versions a close superseded are read
/// too: a round's time is that of its first record.
///
/// No other record of the archive can count, so none is opened (#374): a round is counted from a plan review or a finding of
/// the change ([`highest_round`]), and a scenario review is neither. The one reach outside the change is the stage of a finding
/// that stores none (written before 0.61): it is `plan` when the review it names is any plan review, so where that review is
/// among neither the ledger's reviews nor the change's archived ones, the whole archive of reviews is read.
#[derive(Debug)]
pub struct RoundState {
    reviews: Vec<Review>,
    findings: Vec<Finding>,
    plan_ids: BTreeSet<ReviewId>,
}

impl RoundState {
    /// Read the state of `change` under `ledger_root`, whose reviews and findings `records` holds, or those of them the
    /// change turns on and every file that does not read. The rounds are never judged on part of the history: a record the read
    /// reports as a violation, one that does not read as a review or a finding, or a store entry the store refuses to read (a
    /// symlink, a misplaced file) refuses the write (`RECORD_CORRUPT`); a store that cannot be read at all (permissions,
    /// I/O) is the read error of the repository. A staged finding that does not read is skipped when `promote_follows`
    /// (type doc).
    pub fn read(
        ledger_root: &Path,
        records: &Snapshot,
        change: &ChangeId,
        cap: ReviewCap,
        promote_follows: bool,
    ) -> Result<Self, CliError> {
        let unreadable =
            |error: canon_store::tier::StoreError| store_unreadable(error, CONSEQUENCE);
        let ledger = GitTier::new(ledger_root);
        // The archive's records named for this change: `<project>_change_<id>` of a review, `<id>_<round>_<seq>` of a finding.
        let review_of_change = name(
            &[Component::Tag("change"), Component::Id(change.to_string())],
            "",
        )
        .key;
        let finding_of_change = name(&[Component::Id(change.to_string())], "").key;

        let read = records.ledger(RecordKind::Review).map_err(unreadable)?;
        let mut reviews = reviews_of(read.clone())?;
        let archived_reviews = ledger
            .archive_names(RecordKind::Review)
            .map_err(unreadable)?;
        let read = archived_reviews
            .read(|key| split_key(key).is_some_and(|(_, rest)| rest == review_of_change))
            .map_err(unreadable)?;
        reviews.extend(reviews_of(read)?);

        let mut findings = Vec::new();
        let staging = crate::gate::evidence_staging_dir(ledger_root);
        let staged = GitTier::new(staging)
            .read_shared(&TierQuery::kind(RecordKind::Finding))
            .map_err(unreadable)?;
        findings_into(&mut findings, staged, !promote_follows)?;
        let committed = records.ledger(RecordKind::Finding).map_err(unreadable)?;
        findings_into(&mut findings, committed.clone(), true)?;
        if cap.since.is_some() {
            let read = ledger
                .archive_names(RecordKind::Finding)
                .map_err(unreadable)?
                .read(|key| split_key(key).is_some_and(|(id, _)| id == finding_of_change))
                .map_err(unreadable)?;
            findings_into(&mut findings, read, true)?;
        }

        let named_elsewhere = findings.iter().any(|finding| {
            &finding.change_id == change
                && finding.stage.is_none()
                && finding.review_id.is_some_and(|named| {
                    !reviews.iter().any(|review| review.review_id == Some(named))
                })
        });
        if named_elsewhere {
            let read = archived_reviews
                .read(|key| split_key(key).is_none_or(|(_, rest)| rest != review_of_change))
                .map_err(unreadable)?;
            reviews.extend(reviews_of(read)?);
        }

        let plan_ids = plan_review_ids(&reviews);
        Ok(Self {
            reviews,
            findings,
            plan_ids,
        })
    }

    fn highest(&self, change: &ChangeId, stage: FindingStage) -> Option<u32> {
        highest_round(change, stage, &self.reviews, &self.findings, &self.plan_ids)
    }

    /// The limit of `stage` of `change` under `cap`, the gate's own rule ([`canon_gate::review_round_cap::limit`]).
    fn limit(&self, cap: ReviewCap, change: &ChangeId, stage: FindingStage) -> Limit {
        canon_gate::review_round_cap::limit(
            cap,
            change,
            stage,
            &self.reviews,
            &self.findings,
            &self.plan_ids,
        )
    }

    /// The plan reviews of `change` at `round`.
    pub fn plan_reviews_at<'s, 'c>(
        &'s self,
        change: &'c ChangeId,
        round: u32,
    ) -> impl Iterator<Item = &'s Review> + use<'s, 'c> {
        self.reviews.iter().filter(move |review| {
            review.change_id.as_ref() == Some(change)
                && review.plan.as_ref().is_some_and(|plan| plan.round == round)
        })
    }

    /// The digests the plan reviews of `change` at `round` bound.
    fn plan_digests_at(&self, change: &ChangeId, round: u32) -> BTreeSet<&str> {
        self.plan_reviews_at(change, round)
            .filter_map(|review| review.plan.as_ref())
            .map(|plan| plan.digest.as_str())
            .collect()
    }
}

/// What one write asks of the cap: the change, the stage and the round it writes, the cap, and `--escalation`.
#[derive(Debug)]
pub struct Ask<'a> {
    pub change: &'a ChangeId,
    pub stage: FindingStage,
    pub round: u32,
    pub cap: Option<ReviewCap>,
    pub escalation: Option<&'a str>,
    /// The brief digest a plan review binds; `None` for a finding.
    pub digest: Option<&'a str>,
    /// The digest of the whole brief a plan review read; `None` for a finding.
    pub text: Option<&'a str>,
}

/// Non-blocking warning produced when a review or finding is recorded past the policy's round cap
/// without `--escalation` (0.85.5): the write succeeds so evidence is never lost, while progression
/// (`canon gate check`, `canon briefs approve --delegated`, `canon subjects move --to shipped`) blocks
/// until escalated or approved by a human.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverCapWarning {
    pub message: String,
}

impl OverCapWarning {
    /// Emit the structured warning after the write succeeds.
    pub fn emit(self) {
        crate::json_out::warn_at("REVIEW_ROUND_OVER_CAP", Some("/round"), self.message);
    }
}

/// The backward rule and the cap (module doc), after the identical-repeat path so a retried write stays
/// `unchanged`. `state` is read only when `cap` is set (`None` otherwise). A backward round is always refused
/// (`BACKWARD`). A round past the cap without `--escalation` is allowed to record (returning an
/// [`OverCapWarning`], or handled by `tolerance` under advisory mode) so reviewers can always record
/// round evidence while progression checks enforce human escalation.
pub fn check(
    ask: &Ask<'_>,
    state: Option<&RoundState>,
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<OverCapWarning>, CliError> {
    let id = ask.change.as_str();
    let stage = ask.stage.as_str();
    let round = ask.round;
    if let (Some(cap), Some(state)) = (ask.cap, state) {
        let limit = state.limit(cap, ask.change, ask.stage);
        let highest = state.highest(ask.change, ask.stage);
        // The highest round recorded in the stage when `round` is below it, or repeats it where a plan review may not.
        let backward_of = highest.filter(|&highest| match ask.digest {
            // A plan review may repeat the highest round only for a digest already reviewed at it, or when no plan
            // review holds that round yet (a plan finding opened it): an edited brief is the next round.
            Some(digest) => {
                round < highest
                    || (round == highest && {
                        let digests = state.plan_digests_at(ask.change, highest);
                        !digests.is_empty() && !digests.contains(digest)
                    })
            }
            None => round < highest,
        });
        // The rounds a write of the stage may take: the highest recorded one (a plan review only for a digest
        // already reviewed at it) or the next.
        let allowed = |highest: u32| {
            let next = highest.saturating_add(1);
            if ask.digest.is_some() {
                format!("round {next} (or round {highest} for a digest already reviewed at it)")
            } else {
                format!("round {highest} or {next}")
            }
        };
        if let Some(highest) = backward_of {
            return Err(crate::cli_error::refused(
                "REVIEW_ROUND_CONFLICT",
                format!("{stage} round {round} of change `{id}` is lower than its highest {stage} round recorded, {highest}; rounds never go back, so nothing was written"),
            )
            .reason("BACKWARD")
            .field("/round")
            .hint(atip::Hint::text(format!(
                "record {}; an escalation does not lift a backward round",
                allowed(highest)
            ))));
        }
        // A round is a reading of an edited brief: a verdict corrected on the same text stays in its round. A person's
        // decision lets the next one through. A review from before 0.85.9 does not say what whole text it read.
        let same_text = highest.filter(|&highest| {
            round > highest
                && ask.escalation.is_none()
                && ask.text.is_some()
                && state
                    .plan_reviews_at(ask.change, highest)
                    .filter(|review| {
                        review.plan.as_ref().map(|plan| plan.digest.as_str()) == ask.digest
                    })
                    .filter_map(|review| review.brief_read.as_ref())
                    .any(|read| read.text.as_deref() == ask.text)
        });
        if let Some(highest) = same_text {
            return Err(crate::cli_error::refused(
                "REVIEW_ROUND_CONFLICT",
                format!("the brief of change `{id}` reads as it did at plan round {highest}, so this is no new round; nothing was written"),
            )
            .reason("SAME_TEXT")
            .field("/round")
            .hint(atip::Hint::text(format!(
                "record the verdict with `--round {highest}`, as a second reviewer of the same text or to correct one: the earlier review is kept and the newest counts; a new round follows an edit of the brief"
            ))));
        }
        let over = tolerance
            .levels()?
            .judge(RuleId::REVIEW_ROUNDS, At::Now, |_| round > limit.round);
        if matches!(over, Outcome::Broken(_)) && ask.escalation.is_none() {
            let refusal = crate::cli_error::refused(
                "REVIEW_ROUND_CONFLICT",
                format!(
                    "{stage} round {round} of change `{id}` is past {}; nothing was written",
                    limit.named(" review rounds per stage")
                ),
            )
            .reason("OVER_CAP")
            .field("/round")
            .hint(atip::Hint::text(format!(
                "the team rule stops at round {} and sends the open P0/P1 findings to the human: escalate to the human, then record round {round} with `--escalation <ref>` naming the decision ({ESCALATION_SHAPES})",
                limit.round
            )));
            match tolerance.judge(
                RuleId::REVIEW_ROUNDS,
                At::Now,
                refusal,
                &format!("{id}#{stage}.{round}"),
            ) {
                Ok(()) => return Ok(None),
                // The stages are counted apart, so a first code round past the cap mostly carries the number of the plan
                // rounds, and nothing could take it back once it is recorded. Code rounds that found nothing record none.
                Err(error)
                    if error.code() == "REVIEW_ROUND_CONFLICT"
                        && ask.stage == FindingStage::Code
                        && highest.is_none() =>
                {
                    return Err(crate::cli_error::refused(
                        "REVIEW_ROUND_CONFLICT",
                        format!("change `{id}` has no code round recorded, and round {round} is past {}; plan and code rounds are counted apart, and nothing was written", limit.named(" review rounds per stage")),
                    )
                    .reason("FIRST_ROUND")
                    .field("/round")
                    .hint(atip::Hint::text(format!(
                        "the first review of the code is `--round 1`; where earlier code rounds found nothing, record a `note` that says so with `--round {}` first, then this round",
                        limit.round
                    ))));
                }
                Err(error) if error.code() == "REVIEW_ROUND_CONFLICT" => {
                    return Ok(Some(OverCapWarning {
                        message: format!(
                            "{stage} round {round} of change `{id}` is past {}; recorded without `--escalation` — progression (`canon gate check`, `canon briefs approve --delegated`, `canon subjects move --to shipped`) will block until escalated with `--escalation <ref>` ({ESCALATION_SHAPES}) or approved by a human",
                            limit.named(" review rounds per stage")
                        ),
                    }));
                }
                Err(error) => return Err(error),
            }
        }
    }
    Ok(None)
}

/// `violations` less the `review-round-cap` violations of a change that shipped (the gate's open-change rule, which needs
/// the subjects' move history and the brief's git history canon-gate does not read). A change canon cannot tell about
/// (`Shipped::Unknown`) is judged: it keeps its violations.
pub fn without_shipped(
    repo: &Path,
    ctx: &GateContext,
    violations: Vec<Violation>,
) -> Vec<Violation> {
    let candidates: BTreeSet<ChangeId> = violations.iter().filter_map(violation_change).collect();
    if candidates.is_empty() {
        return violations;
    }
    let shipped = crate::change_state::shipped_among(repo, ctx, &candidates);
    violations
        .into_iter()
        .filter(|violation| {
            violation.class != FailureClass::ReviewRoundCap
                || violation_change(violation).is_none_or(|change| !shipped.contains(&change))
        })
        .collect()
}

/// The `review-round-cap` violations of `changes` the ship guard adds (F4): the gate's own rule for those changes, less
/// the ones of a change that shipped. Not waivable: the escalation is the way through.
pub fn ship_violations(repo: &Path, ctx: &GateContext, changes: &[ChangeId]) -> Vec<Violation> {
    without_shipped(
        repo,
        ctx,
        canon_gate::review_round_cap::change_violations(ctx, changes),
    )
}

#[cfg(test)]
mod tests {
    use super::store_unreadable;
    use canon_store::tier::StoreError;

    /// Both commands that declare `--escalation` read it through [`super::parse_escalation`].
    #[test]
    fn both_commands_with_escalation_take_a_small_gt_as_the_ticket() {
        for (given, recorded) in [("gt-1263", "GT-1263"), (" gt-1263", " gt-1263")] {
            assert_eq!(
                crate::cli::tests_support::values_of("escalation", given),
                ["findings create", "reviews brief"]
                    .map(|command| (command.to_string(), recorded.to_string())),
                "{given}"
            );
        }
    }

    fn code_of(error: StoreError) -> String {
        store_unreadable(error, "nothing was written")
            .code()
            .to_string()
    }

    #[cfg(unix)]
    fn scan(number: i32) -> StoreError {
        StoreError::Scan {
            path: ".canon/ledger/kind=review".into(),
            source: std::io::Error::from_raw_os_error(number),
        }
    }

    /// A review store scan the system refuses or fails is a repository read error, never a corrupt record.
    #[test]
    fn a_refused_or_failed_store_scan_is_a_repository_read_error() {
        #[cfg(unix)]
        assert_eq!(
            [code_of(scan(13)), code_of(scan(5))],
            ["REPO_DENIED", "REPO_UNAVAILABLE"]
        );
        assert_eq!(
            code_of(StoreError::Policy(
                "`.canon/ledger/kind=review/x.json` is a symlink; the store does not follow links"
                    .to_string()
            )),
            "RECORD_CORRUPT"
        );
    }
}
