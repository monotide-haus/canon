//! `canon findings settle` (0.62 `canon-0-62-dangling-findings`): findings whose change or review is gone are settled
//! with a reason.
//!
//! The bare run lists each committed finding with a change or review reference no committed source holds, and a digest
//! of that list; `--commit` (of the plan the session was shown, or `--plan-digest`) records one `finding_settlement` per finding, all or none. A person decides
//! ([`crate::decision`]) unless the owner delegated `finding-settle`. No finding record changes: the settlement is what
//! [`crate::references`] reads to count the reference apart from dangling ones.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::{
    ChangeId, Envelope, Finding, FindingSettlement, RecordKind, ReviewId, SessionId,
    SettledReference, SettledTarget,
};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::partition::content_digest;
use canon_store::tier::{Tier, TierQuery};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;

use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::decision::{self, Asked, Decision, Delegate};
use crate::delegation::{self, Act};
use crate::references::{Settled, Sources};
use crate::safety::{Effect, Mode, Plan, Preview, Reads};

const COMMAND: &str = "canon findings settle";

/// What `canon findings settle` was called with.
#[derive(Debug, Clone)]
pub struct SettleCall<'a> {
    /// Narrow to these missing changes.
    pub changes: &'a [ChangeId],
    /// Narrow to these missing reviews.
    pub reviews: &'a [ReviewId],
    pub reason: Option<&'a str>,
    pub decider: decision::Request<'a>,
    pub mode: Mode,
}

/// One finding the call settles.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettlingFinding {
    /// `<change>_<round>_<seq>`.
    pub id: String,
    pub severity: &'static str,
    pub disposition: &'static str,
    pub summary: String,
    /// The references nothing committed holds.
    pub missing: Vec<SettledReference>,
}

/// A finding of the list whose missing references are settled already.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlreadySettled {
    pub id: String,
    pub settled: Vec<Settled>,
}

/// `canon findings settle`: the list, and what a commit recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingSettleReport {
    pub items: Vec<SettlingFinding>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub already_settled: Vec<AlreadySettled>,
    /// The records a commit wrote; absent in a preview.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settlements: Vec<FindingSettlement>,
    #[serde(flatten)]
    pub plan: Preview,
}

impl crate::reports::Report for FindingSettleReport {}

/// Run the leaf: exit 0 previewed or recorded, 2 refused with nothing written.
pub fn run(repo: &Path, call: &SettleCall<'_>, json: bool) -> u8 {
    match settle(&resolve_repo_root(repo), call, json) {
        Ok(()) => 0,
        Err(error) => error.emit(COMMAND, json),
    }
}

fn conflict(reason: &'static str, message: String, hint: String) -> CliError {
    crate::cli_error::refused("FINDING_CONFLICT", message)
        .reason(reason)
        .hint(atip::Hint::text(hint))
}

fn unreadable(why: impl std::fmt::Display) -> CliError {
    conflict(
        "SOURCES_UNREADABLE",
        format!(
            "canon cannot read the sources a reference may resolve in, so it calls none missing: {why}"
        ),
        "fix or remove what the message names, then run the command again".to_string(),
    )
}

/// `FINDING_REASON_REQUIRED`: the refusal of a commit with no reason, and of a blank `--reason` (`input::read` answers it in
/// place of the domain's refusal).
pub(crate) fn reason_required() -> CliError {
    crate::cli_error::refused(
        "FINDING_REASON_REQUIRED",
        "`canon findings settle --commit` records why: pass --reason, one line, not blank",
    )
    .field("/reason")
    .hint(atip::Hint::text(
        "pass --reason \"<why the source is gone and the finding can be settled>\"",
    ))
}

/// The reason of a commit: one line that says why.
fn reason_of<'a>(call: &SettleCall<'a>) -> Result<&'a str, CliError> {
    call.reason
        .map(str::trim)
        .filter(|why| !why.is_empty() && !why.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
        .ok_or_else(reason_required)
}
/// Who asks to decide the commit of `given`, and why.
fn asked<'a>(
    repo: &Path,
    call: &SettleCall<'a>,
    given: &str,
) -> Result<(&'a str, Asked), CliError> {
    let reason = reason_of(call)?;
    let mut base = COMMAND.to_string();
    for change in call.changes {
        base.push_str(&format!(" --missing-change {}", change.as_str()));
    }
    for review in call.reviews {
        base.push_str(&format!(" --missing-review {review}"));
    }
    base.push_str(&format!(
        " --commit --plan-digest {given} --reason \"<why>\""
    ));
    let person_call = format!("{base} --approver <their name>");
    let relay_call = format!(
        "{person_call} --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>"
    );
    let asked = decision::ask(
        repo,
        COMMAND,
        reason,
        &person_call,
        &relay_call,
        call.decider,
    )?;
    Ok((reason, asked))
}

/// The versions of the findings the ledger rooted at `root` holds.
fn versions(root: &Path) -> Result<Vec<(Finding, String)>, CliError> {
    let read = GitTier::new(root)
        .read(&TierQuery::kind(RecordKind::Finding))
        .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
    if let Some(corrupt) = read
        .violations
        .iter()
        .find(|v| v.class == canon_model::FailureClass::RecordMalformed)
    {
        return Err(crate::cli_error::record_corrupt_from_violation(corrupt));
    }
    Ok(read
        .records
        .into_iter()
        .filter_map(|raw| {
            Finding::from_body(&raw.0)
                .ok()
                .map(|finding| (finding, content_digest(&raw.0)))
        })
        .collect())
}

/// `(change, round, seq, identity digest)`: one finding.
type Key = (String, u32, u32, String);

fn key_of(finding: &Finding) -> Key {
    (
        finding.change_id.as_str().to_string(),
        finding.round,
        finding.seq,
        finding.identity_digest(),
    )
}

/// The committed findings with a missing change or review, split into what is to settle and what is settled.
struct Listed {
    open: Vec<(Key, SettlingFinding)>,
    settled: Vec<AlreadySettled>,
}

fn list(
    sources: &Sources,
    findings: Vec<(Finding, String)>,
    named: &BTreeSet<SettledReference>,
) -> Result<Listed, CliError> {
    let current: BTreeMap<Key, (Finding, String)> = fold_latest_by_key(
        findings,
        |(finding, _)| key_of(finding),
        |(finding, _)| finding.envelope.at,
        |(finding, _)| finding.envelope.schema,
        |(_, digest)| digest.as_str(),
    );
    let mut listed = Listed {
        open: Vec::new(),
        settled: Vec::new(),
    };
    let mut referred: BTreeSet<SettledReference> = BTreeSet::new();
    for (key, (finding, _)) in current {
        let body = serde_json::to_value(&finding)
            .map_err(|e| crate::read_cause::repo_error(e.to_string()))?;
        let id = format!("{}_{}_{}", key.0, key.1, key.2);
        // A named source narrows the list to the references that name it, so a settlement covers no other.
        let change = SettledReference {
            target: SettledTarget::Change,
            id: finding.change_id.as_str().to_string(),
        };
        referred.extend(named.get(&change).cloned());
        if let Some(review) = finding.review_id {
            let review = SettledReference {
                target: SettledTarget::Review,
                id: review.to_string(),
            };
            referred.extend(named.get(&review).cloned());
        }
        let mut missing = Vec::new();
        let mut settled = Vec::new();
        for (reference, settlement) in sources.judged(RecordKind::Finding, &body) {
            let target = if reference.target == "review" {
                SettledTarget::Review
            } else {
                SettledTarget::Change
            };
            let named_as = SettledReference {
                target,
                id: reference.id.clone(),
            };
            if !named.is_empty() && !named.contains(&named_as) {
                continue;
            }
            match settlement {
                Some(settlement) => settled.push(Settled {
                    field: reference.field,
                    target: reference.target,
                    id: reference.id,
                    reason: settlement.reason.clone(),
                    approver: settlement.approver.clone(),
                }),
                None => missing.push(named_as),
            }
        }
        if !settled.is_empty() {
            listed.settled.push(AlreadySettled {
                id: id.clone(),
                settled,
            });
        }
        if !missing.is_empty() {
            listed.open.push((
                key,
                SettlingFinding {
                    id,
                    severity: crate::finding::severity_slug(finding.severity),
                    disposition: finding.disposition().as_str(),
                    summary: finding.summary,
                    missing,
                },
            ));
        }
    }
    if let Some(unreferred) = named.iter().find(|one| !referred.contains(*one)) {
        return Err(crate::cli_error::refused(
            "FINDING_NOT_FOUND",
            format!("no committed finding refers to the missing source `{}`", unreferred.id),
        )
        .hint(atip::Hint::text(
            "run `canon findings settle` without --missing-change and --missing-review to list every finding with a missing source",
        )));
    }
    Ok(listed)
}

/// The decision of a delegate: its entry, an approved policy, and no version of a listed finding of its own.
fn delegated(
    delegate: Delegate,
    repo: &Path,
    ledger_root: &Path,
    open: &[(Key, SettlingFinding)],
) -> Result<Decision, CliError> {
    let changes: Vec<&str> = open.iter().map(|(key, _)| key.0.as_str()).collect();
    crate::round_cap::whole_history(&delegation::load_context(repo)?, &changes)?;
    let standing = delegation::Standing::read(repo);
    let grant = delegation::act_grant(&standing, delegate.role, Act::FindingSettle)?;
    let policy_digest = delegation::approved_digest(&standing)?;
    let mut all = versions(ledger_root)?;
    if let Some(archive) = canon_store::archive::archive_root_of(ledger_root) {
        all.extend(versions(&archive)?);
    }
    let listed: BTreeSet<&Key> = open.iter().map(|(key, _)| key).collect();
    let session = delegate.session.id.as_str();
    for (finding, _) in &all {
        let actor = &finding.envelope.actor;
        let mine = actor.agent_id == delegate.actor
            || finding.reviewer == delegate.actor
            || actor.session_id.as_ref().map(SessionId::as_str) == Some(session);
        if mine && listed.contains(&key_of(finding)) {
            return Err(delegation::act_refusal(
                "SELF_APPROVAL",
                Some("/actor"),
                format!(
                    "`{}_{}_{}`: this actor or session wrote a version of the finding; its writer does not settle it",
                    finding.change_id.as_str(),
                    finding.round,
                    finding.seq
                ),
                "another session holding the delegated role, with its own actor, settles it, or a person does (--approver <name>)".to_string(),
            ));
        }
    }
    Ok(delegate.decide(grant, policy_digest))
}

fn say_settled(json: bool, settled: &[AlreadySettled]) {
    for finding in settled {
        for reference in &finding.settled {
            crate::say!(
                json,
                "  {} already settled: {} `{}` — {} ({})",
                finding.id,
                reference.target,
                reference.id,
                reference.reason,
                reference.approver
            );
        }
    }
}

fn settle(repo: &Path, call: &SettleCall<'_>, json: bool) -> Result<(), CliError> {
    crate::safety::refuse_unshown("findings settle", &call.mode)?;
    let commit = match &call.mode {
        Mode::Commit(given) => Some(asked(repo, call, &crate::safety::digest_named(given))?),
        Mode::Preview => None,
    };
    let ledger_root = crate::gate::checked_ctx(repo)?.ledger_root;
    let sources = Sources::load(repo).map_err(unreadable)?;
    if let Some(why) = sources.unreadable() {
        return Err(unreadable(why));
    }
    let named: BTreeSet<SettledReference> = call
        .changes
        .iter()
        .map(|change| SettledReference {
            target: SettledTarget::Change,
            id: change.as_str().to_string(),
        })
        .chain(call.reviews.iter().map(|review| SettledReference {
            target: SettledTarget::Review,
            id: review.to_string(),
        }))
        .collect();
    for reference in &named {
        if sources.holds(reference.target, &reference.id) {
            let (field, kind) = match reference.target {
                SettledTarget::Change => ("/missingChange", "change"),
                SettledTarget::Review => ("/missingReview", "review"),
            };
            return Err(conflict(
                "SOURCE_PRESENT",
                format!("{kind} `{}` still exists: nothing about it is missing", reference.id),
                "settle only findings whose source is gone: `canon findings settle` without the filter lists them".to_string(),
            )
            .field(field));
        }
    }
    let listed = list(&sources, versions(&ledger_root)?, &named)?;
    let effects = listed
        .open
        .iter()
        .map(|((_, _, _, identity), finding)| {
            Effect::record("append", format!("finding_settlement of {}", finding.id))
                .detail(json!({ "finding": identity, "missing": finding.missing }))
        })
        .collect();
    let plan = Plan::new("findings settle", effects, Reads::new())?;
    let (keys, items): (Vec<Key>, Vec<SettlingFinding>) = listed.open.into_iter().unzip();
    let mut report = FindingSettleReport {
        items,
        already_settled: listed.settled,
        settlements: Vec::new(),
        plan: plan.preview(),
    };
    if report.items.is_empty() {
        // Nothing to settle: the call says what is settled already, writes nothing, and so does a repeat of it.
        crate::say!(
            json,
            "canon findings settle: no finding with a missing source is left to settle; nothing written"
        );
        say_settled(json, &report.already_settled);
        crate::json_out::mark_unchanged();
        if let Mode::Commit(_) = &call.mode {
            // nothing left to settle is what a commit of this empty plan asked for; another digest is stale
            plan.gate(&call.mode)?;
            report.plan = plan.committed();
            if json {
                crate::json_out::data("findings settle", &report);
            }
        } else if json {
            // an empty plan is a plan too: its preview leads with the commit of it
            plan.finish_decision_preview("findings settle", "--reason", json, &report);
        } else {
            plan.remember();
        }
        return Ok(());
    }
    let Some((reason, asked)) = commit else {
        if !json {
            say_settled(json, &report.already_settled);
        }
        plan.finish_decision_preview("findings settle", "--reason", json, &report);
        return Ok(());
    };
    let open: Vec<(Key, SettlingFinding)> = keys.into_iter().zip(report.items).collect();
    let decision = match asked {
        Asked::Person(decision) => *decision,
        Asked::Delegate(delegate) => delegated(delegate, repo, &ledger_root, &open)?,
    };
    plan.gate(&call.mode)?;
    let settlements = open
        .iter()
        .map(|((change, round, seq, identity), finding)| {
            Ok(FindingSettlement {
                envelope: Envelope::current(
                    RecordKind::FindingSettlement,
                    Utc::now(),
                    decision.actor.clone(),
                )
                .with_authority(decision.authority.clone()),
                change_id: ChangeId::parse(change.as_str())
                    .map_err(|e| crate::read_cause::repo_error(e.to_string()))?,
                round: *round,
                seq: *seq,
                finding_identity: identity.clone(),
                missing: finding.missing.clone(),
                reason: reason.to_string(),
                approver: decision.approver.clone(),
                relay: decision.relay.clone(),
                quoted_from: decision.quoted_from.clone(),
                delegation: decision.delegation.clone(),
            })
        })
        .collect::<Result<Vec<_>, CliError>>()?;
    let store = crate::stores::open_store(&repo.join("canon.yaml"))
        .map_err(|e| crate::read_cause::store_cli_error(&e))?;
    crate::write_mode::check_kinds_writable(
        &repo.join("canon.yaml"),
        &[RecordKind::FindingSettlement],
    )?;
    store.persist_many(&settlements).map_err(|e| {
        let message = format!("failed to record the settlements: {e}");
        crate::cli_error::refused(crate::read_cause::write_code_of_text(&message), message).hint(
            atip::Hint::text(crate::served::operators(
                "check that the ledger directory is writable, then run the command again",
            )),
        )
    })?;
    for (_, finding) in &open {
        crate::say!(
            json,
            "settled {} ({} reference(s))",
            finding.id,
            finding.missing.len()
        );
    }
    report.items = open.into_iter().map(|(_, finding)| finding).collect();
    report.settlements = settlements;
    report.plan = plan.committed();
    if json {
        crate::json_out::data("findings settle", &report);
    }
    Ok(())
}
