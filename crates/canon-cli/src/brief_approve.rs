//! `canon briefs approve <slug> --approver <human> --note "<words>"`
//! (0.19 D3, #46): the one call that records a human's answer to a brief.
//!
//! It writes `Approved: <who> <when> — "<words>" (brief sha256:<digest>)`
//! into the change's `brief.md` and, when the policy was never approved,
//! records the policy approval in the same call ([`crate::policy_approval`];
//! skipped when the repo has no policy file). A policy that changed since its
//! approval is approved by `canon policy approve` alone, and the call says so.
//! An approval of the policy's current digest is kept byte for byte, whoever
//! approves the brief (0.61, #324), and an approval file that does not read
//! refuses the call (`POLICY_APPROVAL_CORRUPT`, `_DENIED`, `_UNAVAILABLE`, the
//! message naming the file, which is no input of the call and so no `field`)
//! before anything is written. `<when>` is the UTC time to the second, RFC 3339: the
//! chore re-verification rule (0.22 D2) reads it. The digest is of the brief's contract
//! ([`crate::brief_bind::bind`], 0.62), so a later edit of a contract section makes every reader say
//! `BRIEF_APPROVAL_STALE` and name the section; the `change_state` record keeps what it read beside the digest.
//!
//! The line also records the code tree of the work tree at that moment (0.37,
//! `(code tree <id>)` before the digest, outside it, [`crate::brief::approval_tree`]):
//! the tree an evidence record binds, uncommitted code included. Outside a git
//! work tree, or with no commit, the line is written without it. Re-approving
//! records the tree of that moment; a repeat of the same approval over the same
//! code writes nothing.
//!
//! A deferred or dropped change (`canon changes defer|drop`) takes no approval: with one or several ids, one closed id
//! refuses the call (`CHANGE_CONFLICT`, reason `CLOSED`) and nothing is written. A change brought back with
//! `canon changes reopen` has no approval until the human answers again: an `Approved:` line written no later than
//! the reopening is replaced even when name, answer and code tree repeat it, and the new line is never dated
//! before the reopening ([`crate::change_state::approval_time`]).
//!
//! Refused (exit 2) while `canon briefs check` has blocker findings, and
//! for an empty `--approver`/`--note`; exit 1 for an operational error. It takes
//! one or more change ids (0.31): one name and answer for all, every id checked
//! before any is written ([`approve_all`]), and one refused id refuses the call
//! (the first refused id's code, with `details` for each). canon's approval
//! line is replaced, so re-approving leaves exactly one; a person's own approval that still stands is replaced by a
//! person alone: a delegated one over it is refused (`PERSON_APPROVED`, 0.67, #416). An approval that
//! still stands, with the same answer over the same code, writes nothing.
//! Canon cannot tell a human from an agent running this command: the
//! skill makes it a human stop, and `--note` carries their words.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::GateContext;
use canon_ingest::contract::{self, Standing};
use canon_model::files::brief::BriefRead;
use canon_model::{ApprovalRelay, ChangeId, ReferenceWaiver};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::brief::approval_value;
use crate::brief_check::{check_to_read, Severity, Waiver};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::delegation::ApprovalDelegation;
use crate::json_out::Report;
use crate::policy_approval::ApprovalState;
use crate::role::Role;

/// A brief that cannot carry an `Approved:` line.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApprovedTextError {
    /// The brief ends inside an open code fence or HTML comment.
    #[error("the brief ends inside an open code fence or HTML comment, so an `Approved:` line appended there would not be read; close it first")]
    UnreadableLine,
}

/// `text` approved: canon's approval line replaced by one that binds `digest`, the brief's contract digest. A `relay`
/// (0.32) or a `delegation` (0.46, never both) puts its marker before the digest, outside it; a `tree` (0.37, the code
/// tree of the work tree at the approval) puts `(code tree <id>)` after the marker, before the digest and outside it.
/// `required` are the sections the repository requires. `Err` when the line would not be read back (the brief ends
/// inside an open code fence or HTML comment).
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of one `Approved:` line"
)]
pub fn approved_text(
    text: &str,
    by: &str,
    when: &str,
    note: &str,
    relay: Option<&ApprovalRelay>,
    delegation: Option<&ApprovalDelegation>,
    tree: Option<&str>,
    digest: &str,
    required: &[String],
) -> Result<String, ApprovedTextError> {
    let previous = contract::approval_line(text);
    let kept: String = text
        .split_inclusive('\n')
        .enumerate()
        .filter(|(index, _)| Some(*index) != previous)
        .map(|(_, line)| line)
        .collect();
    let body = format!("{}\n\n", kept.trim_end());
    let value = format!(
        "{by} {when} (approval) — \"{note}\"{}{} (brief {digest})",
        mark_part(relay, delegation),
        tree_part(tree),
    );
    let approved = format!("{body}Approved: {value}\n");
    if approval_value(&approved) != Some(value.as_str())
        || contract::contract(&approved, required) != contract::contract(text, required)
    {
        return Err(ApprovedTextError::UnreadableLine);
    }
    Ok(approved)
}

/// ` (relayed by …)` for a relayed approval, ` (delegated to …)` for a delegated one, nothing for the human's own.
fn mark_part(relay: Option<&ApprovalRelay>, delegation: Option<&ApprovalDelegation>) -> String {
    match (relay, delegation) {
        (_, Some(delegation)) => format!(" {}", crate::delegation::marker(delegation)),
        (Some(relay), None) => format!(" {}", crate::relay::marker(relay)),
        (None, None) => String::new(),
    }
}

/// ` (code tree <id>)` when the approval recorded the code tree, nothing otherwise.
fn tree_part(tree: Option<&str>) -> String {
    tree.map_or_default(|tree| format!(" {}", crate::brief::tree_marker(tree)))
}

/// What one approval recorded: the `briefs approve --json` data of one id.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Approved {
    pub change: String,
    pub brief: String,
    /// The brief's title (its `# ` heading), named beside the digest the approval recorded (0.62.3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub digest: String,
    pub approved_by: String,
    pub policy_approved: bool,
    /// The policy keys that differ from the last approved policy (0.38 `code_scopes` keys, 0.46 `delegation`): the policy approval was not recorded, so it stays stale until a human runs `canon policy approve`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_held: Option<Vec<String>>,
    /// Set when an agent recorded the approval for the human (0.32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<RelayAnswer>,
    /// Set when the approval was given under the policy's delegation (0.46, `--delegated`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ApprovalDelegation>,
    /// The design reference waivers in force, listed when a design `pin` is on for the brief (0.62).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reference_waivers: Vec<ReferenceWaiver>,
}

/// The relay of an answer: what [`ApprovalRelay`] holds, and, since 0.50, the `ref` the call gave (`--relay-ref`), which the
/// `Approved:` line does not carry (it is in `approval-relay.json`, [`crate::approval_relay`]).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelayAnswer {
    #[serde(flatten)]
    pub relay: ApprovalRelay,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

impl RelayAnswer {
    fn new(relay: &ApprovalRelay, reference: Option<&str>) -> Self {
        Self {
            relay: relay.clone(),
            reference: reference.map(str::to_string),
        }
    }
}

impl Report for Approved {
    /// 1.2: `delegation.editsSinceReview` (0.67); 1.1: `title` (0.62.3).
    const SCHEMA_VERSION: &'static str = "1.2";
}

/// How a human line names the title beside a digest.
pub(crate) fn titled(title: Option<&str>) -> String {
    title.map_or_default(|title| format!(", titled \"{title}\""))
}

/// The title of the brief `text`: its first `# ` heading below the frontmatter.
pub(crate) fn brief_title(text: &str) -> Option<String> {
    let mut lines = text.lines();
    let body = match lines.next() {
        Some(first) if first.trim_end() == "---" => {
            lines.by_ref().any(|line| line.trim_end() == "---")
        }
        _ => {
            lines = text.lines();
            true
        }
    };
    let title = lines.find_map(|line| line.strip_prefix("# "))?.trim();
    (body && !title.is_empty()).then(|| title.to_string())
}

/// What happened to one id of a call with several ([`ApprovedMany`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The brief, and the policy where this call approves it, now carry the approval.
    Written,
    /// They already carried this very approval: nothing was written.
    Unchanged,
    /// Writing this id failed (a disk error after the checks passed).
    Failed,
    /// An earlier id failed to write, so this one was not tried.
    Skipped,
}

/// One id of an [`ApprovedMany`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalEntry {
    pub change: String,
    pub outcome: Outcome,
    /// The brief file; omitted for a `skipped` id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// The brief's title (see [`Approved::title`]); omitted where no digest was recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The digest the approval binds; omitted for a `failed` or `skipped` id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Why a `failed` id failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Set when this id was approved under the policy's delegation (0.46): the plan review it rests on is `reviewId`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ApprovalDelegation>,
    /// The design reference waivers in force (see [`Approved::reference_waivers`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reference_waivers: Vec<ReferenceWaiver>,
}

/// `briefs approve --json` data for several ids: one answer, one entry per id.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedMany {
    pub approved_by: String,
    pub policy_approved: bool,
    /// The `code_scopes` keys held back from the policy approval (see [`Approved::policy_held`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_held: Option<Vec<String>>,
    /// Set when an agent recorded the approvals for the human (0.32).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<RelayAnswer>,
    pub approvals: Vec<ApprovalEntry>,
}

impl Report for ApprovedMany {
    /// 1.2: `delegation.editsSinceReview` of each approval (0.67); 1.1: `title` of each approval (0.62.3).
    const SCHEMA_VERSION: &'static str = "1.2";
}

/// The next step for each code [`approve`] refuses with.
fn hint_for(code: &str) -> Cow<'static, str> {
    if code == "BRIEF_INVALID" {
        return format!("fix the brief{} as the message says (`canon briefs check` re-reads it), then run `canon briefs approve` again", crate::served::within(canon_model::paths::CHANGES_DIR)).into();
    }
    Cow::Borrowed(match code {
        "APPROVAL_INVALID" => "pass --approver <name> and --note <the human's answer>, each one non-empty line",
        "BRIEF_DENIED" => crate::served::or("make brief.md readable by this user, then run `canon briefs approve` again", "whoever runs the server makes the brief readable to it, then approve again"),
        "BRIEF_UNAVAILABLE" => crate::served::or("the system failed the read of brief.md in a way a repeat can pass: wait a moment, then run `canon briefs approve` again", "the server failed to read the brief in a way a repeat can pass: wait a moment, then approve again"),
        "BRIEF_NOT_FOUND" => crate::served::or("check that the change has a brief.md, then run `canon briefs approve` again", "check that the change has a brief (`canon texts list` names them), then approve again"),
        "RELAY_DIGEST_STALE" => "run `canon briefs get <change> --body` again, put the brief in front of the human, ask again, and run the approval again: it takes the text just shown (a `--digest` given names the one just printed)",
        "POLICY_APPROVAL_FAILED" => crate::served::or("check that .canon/policy.yaml is readable and writable, then run `canon briefs approve` again", "the server keeps the policy approval: whoever runs the server repairs it, then approve again"),
        _ => crate::served::or("check that the change's brief.md is writable, then run `canon briefs approve` again", "whoever runs the server makes the brief writable, then approve again"),
    })
}

fn refuse(code: &'static str, message: &str) -> CliError {
    crate::cli_error::failed(code, message).hint(atip::Hint::text(hint_for(code)))
}

/// `sha256` of `bytes` as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// How a call records its approval beyond the human's own: the relay (0.32)
/// and, for a relay, the digest of each brief the human was shown; or the delegation (0.46).
#[derive(Debug, Clone, Copy, Default)]
pub struct Opts<'a> {
    pub relay: Option<&'a ApprovalRelay>,
    pub relay_ref: Option<&'a str>,
    /// `change id -> shown digest`; required for every id of a relayed call, and of any other call that gives one.
    pub shown: Option<&'a BTreeMap<String, String>>,
    /// A call under the policy's delegation (`--delegated`): the name and the marker are canon's, per id, and so are the words unless the
    /// entry takes the approver's own reading.
    pub delegated: Option<&'a DelegatedCall>,
    /// Optional idempotency key for the co-approved `policy assignment` preservation event (0.58b F6).
    pub idempotency_key: Option<&'a str>,
}
/// What `canon briefs approve --delegated` is called as: the declared role, the actor and its session, with the policy and the ledger the conditions
/// ([`crate::delegation::check`]) are read from, loaded once for every id of the call.
#[derive(Debug)]
pub struct DelegatedCall {
    role: Role,
    actor: String,
    session: String,
    standing: crate::delegation::Standing,
    ctx: GateContext,
    /// The approver's own words (`--note`), for an entry that takes its own reading of the brief (0.61.3).
    note: Option<String>,
}

impl DelegatedCall {
    /// The call as `role`, `actor` and `session` with the approver's `note`, reading the policy and the ledger under `repo` (a resolved
    /// repo root).
    pub fn load(
        repo: &Path,
        role: Role,
        actor: &str,
        session: &str,
        note: Option<&str>,
    ) -> Result<Self, CliError> {
        let ctx = crate::delegation::load_context(repo)?;
        Ok(Self {
            role,
            actor: actor.to_string(),
            session: session.to_string(),
            standing: crate::delegation::Standing::read(repo),
            ctx,
            note: note.map(str::to_string),
        })
    }
}

/// One id of a call, and the hex of the contract digest of the brief the caller showed the
/// human, when it did (the dashboard's briefs page).
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    pub change: Option<&'a ChangeId>,
    pub expected_sha256: Option<&'a str>,
}

/// What a call does about the policy approval, decided once from [`crate::policy_approval::approval_state`] (0.61 #324): an approval of
/// the current policy digest is kept as it is, a policy with no approval or one of another digest is approved with the brief, and an
/// approval file that does not read refuses every id of a direct or relayed call. The same plan drives the write pre-check
/// ([`check_one`]) and the journal targets ([`write_one`]).
#[derive(Debug, Clone, Default)]
struct PolicyPlan {
    /// The policy is approved after the call, kept or written (`policyApproved`).
    approved: bool,
    /// The call writes the policy approval with the brief's: the policy was never approved.
    co_approve: bool,
    /// The policy changed since its approval, so it needs its own.
    changed: bool,
    /// The policy keys that keep the call from approving the policy ([`held_note`]).
    held: Option<Vec<String>>,
    /// The refusal of an approval file that does not read ([`crate::policy_approval::unreadable_refusal`]).
    unreadable: Option<CliError>,
}

/// A brief that passed every check and waits to be written.
struct Checked {
    change: ChangeId,
    brief: String,
    path: std::path::PathBuf,
    text: String,
    /// The brief and the policy already carry this very approval.
    unchanged: bool,
    /// The code tree the approval records (0.37), when there is one.
    tree: Option<String>,
    /// The name the line carries: the human's, or the policy entry's `approver` of a delegated approval.
    by: String,
    /// The words the line carries: the human's, canon's of an approval that rests on a plan review, or the delegated approver's own.
    note: String,
    /// The delegation of a delegated approval (0.46).
    delegation: Option<ApprovalDelegation>,
    /// The risks the entry of a delegated approval keeps for a person (0.62.2).
    untouched: Option<Vec<canon_model::files::brief::Touch>>,
    /// What a plan review still holds against a brief approved on the approver's own reading, said as warnings (0.61.3).
    concerns: Vec<String>,
    /// The digest the approval binds: the brief's contract digest, or the one the standing approval already holds.
    digest: String,
    /// What the approval reads of the brief now (0.62).
    read: BriefRead,
    /// The design reference waivers in force; empty when no pin is on for the brief.
    waivers: Vec<ReferenceWaiver>,
    /// The ref the call gave (`--relay-ref`).
    want_ref: Option<String>,
    /// Constructed format-2 `QuotedFrom` when relayed (0.58a F2).
    quoted_from: Option<canon_model::QuotedFrom>,
    /// Unpaired format-2 entry's `approved_at` reused during entry-first crash recovery (0.58a F2).
    reuse_approved_at: Option<String>,
    /// The lines of `Decisions this replaces` that name no record or no answer: the approver is shown them.
    unrecorded: Vec<String>,
    /// The code names the approval passes over because a standing approving review read them (0.62.3), said as a warning.
    passed: Option<String>,
    /// True when the `change_state` approved head already matches this brief and only the
    /// `Approved:` display line (and/or policy co-approval) needs repair without appending a
    /// duplicate `change_state` record (0.58b F4).
    repair_line_only: bool,
    /// The `Approved:` line (and the policy approval with it) is written.
    write_line: bool,
}

/// What a person's own approval of `change` is warned of: the records that do not read, over which a delegated one is refused.
fn unread_concerns(repo: &Path, change: &ChangeId) -> Vec<String> {
    match crate::round_cap::unread_records(repo, &[change.as_str()]) {
        Ok(records) => records
            .into_iter()
            .map(|(path, detail)| {
                format!("`{path}` does not read, so what it holds was not weighed: {detail}")
            })
            .collect(),
        Err(unread) => vec![unread.message().to_string()],
    }
}

/// The checks of one approval, none of which writes: the answer is one line,
/// the brief exists and reads, `canon briefs check` has no blocker, the page's
/// copy (when there is one) is the file, and an `Approved:` line can be
/// appended where it will be read.
fn check_one(
    repo: &Path,
    item: Item<'_>,
    by: &str,
    note: &str,
    policy: &PolicyPlan,
    opts: Opts<'_>,
    tree: Option<&str>,
) -> Result<Checked, CliError> {
    let checked = check_to_read(repo, item.change)?;
    // A deferred or dropped change takes no approval (0.42 `canon changes defer|drop`): refused with nothing written.
    let states = crate::change_state::local_states(repo);
    if let Some(error) = crate::change_state::closed_refusal(&states, &checked.change) {
        return Err(error);
    }
    let path = repo.join(&checked.brief);
    if let Some(shown) = opts.shown {
        verify_shown(
            repo,
            &checked.change,
            &checked.brief,
            &path,
            shown,
            match (opts.delegated, opts.relay) {
                (Some(_), _) => Reader::Delegate,
                (None, Some(_)) => Reader::Relayed,
                (None, None) => Reader::Person,
            },
        )?;
    }
    if let Some(expected) = item.expected_sha256 {
        let now = match std::fs::read_to_string(&path) {
            Ok(text) => Some(crate::brief_bind::bind(repo, &text)?.0),
            Err(_) => None,
        };
        verify_page(&checked.brief, now.as_deref(), expected)?;
    }
    // Said once per configured path, whatever the number of briefs of the call.
    for found in &checked.evaluation.findings {
        if found.rule == crate::brief_refs::DESIGN_PATH_RULE {
            crate::json_out::warn("BRIEF_DESIGN_PATH_UNMATCHED", found.hint.clone());
        }
    }
    let text = canon_store::eio::read_to_string(&path).map_err(|e| {
        crate::read_cause::brief_unreadable(refuse(
            crate::read_cause::brief_code(&e),
            &format!("cannot read `{}`: {e}", checked.brief),
        ))
    })?;
    // Coverage rules (a flow step with no scenario or no failure case) gate
    // shipping, not approval: the human approves the scope before its
    // scenarios exist, and re-approves a changed scope mid-build (0.19 D3).
    let (blockers, passed) = split_blockers(
        repo,
        &checked.change,
        &checked.evaluation.findings,
        &text,
        checked.ledger.as_ref(),
    );
    if !blockers.is_empty() {
        return Err(refuse(
            "BRIEF_INVALID",
            &format!("{} has {} blocker finding(s): {}; `canon briefs check` shows them, and the human approves a brief only once they are cleared", checked.brief, blockers.len(), lines_of(&blockers)),
        )
        .reason("BLOCKERS").hint(atip::Hint::text(format!("run `canon briefs check`, clear the blockers it lists{}, then ask the human to approve", crate::served::in_brief(checked.change.as_str())))));
    }
    let passed = (!passed.is_empty()).then(|| lines_of(&passed));
    let unrecorded = crate::brief_parts::unrecorded(&text, &checked.language);
    let excerpts: Vec<(usize, String)> = unrecorded
        .iter()
        .map(|entry| (entry.line, crate::brief_check::excerpt(&entry.text)))
        .collect();
    crate::brief_parts::warn_unrecorded(
        &checked.brief,
        excerpts.iter().map(|(line, text)| (*line, text.as_str())),
    );
    let (bound, read) = crate::brief_bind::bind(repo, &text)?;
    if let Some(expected) = item.expected_sha256 {
        verify_page(&checked.brief, Some(&bound), expected)?;
    }
    // A delegated approval cannot tell an approval file that does not read from a policy nobody approved, so it is refused by
    // that cause before its conditions are judged (0.61.6, #353).
    if let (Some(_), Some(refusal)) = (opts.delegated, &policy.unreadable) {
        return Err(refusal.clone());
    }
    // Under a delegation (0.46) the name, the words and the marker are read per id from the entry and what the approval rests on; the
    // conditions are checked here, after the refusals every approval makes, so an unmet one writes nothing.
    let granted = match opts.delegated {
        Some(call) => Some(crate::delegation::evaluate(
            &call.ctx,
            &call.standing,
            &checked.change,
            &crate::delegation::BriefFacts::read(&call.ctx, &checked.change, &text)?,
            call.role,
            crate::delegation::Who {
                actor: &call.actor,
                session: &call.session,
            },
            call.note.as_deref(),
            // `verify_shown` read the digest above: the one given is of the text as it is now.
            opts.shown
                .is_some_and(|shown| shown.contains_key(checked.change.as_str())),
        )?),
        None => None,
    };
    let (by, note) = match &granted {
        Some(granted) => (granted.approver.as_str(), granted.note.as_str()),
        None => (by, note),
    };
    let delegation = granted.as_ref().map(|granted| &granted.delegation);
    let want_ref = opts.relay_ref.map(|r| r.trim().to_string());
    let want_quote = opts.relay.and_then(|r| {
        want_ref.as_ref().map(|src| canon_model::QuotedFrom {
            source: src.clone(),
            via: r.tool.clone(),
            exact: note.to_string(),
            prefix: None,
            suffix: None,
        })
    });

    // 0.58b F4: authority for brief approval is the unique head `change_state` record (never `Approved:` line alone).
    let current_head = crate::change_state::current_state_checked(&states, &checked.change)
        .map_err(|violation| {
            crate::read_cause::repo_error(format!(
                "change `{}` has a forked change_state chain: {}",
                checked.change.as_str(),
                violation.detail
            ))
            .hint(atip::Hint::text(crate::served::or(
                "inspect `.canon/ledger/kind=change_state/` and resolve the fork before approving",
                "the server keeps those records: whoever runs the server resolves the fork",
            )))
        })?;
    let head_approved =
        current_head.filter(|head| head.state == canon_model::ChangeDecision::Approved);
    // The head approval covers the brief when its contract stands and it read the `touches` and the `workflow` the brief
    // lists now; a changed list or tag takes a new approval.
    let judge =
        crate::brief_bind::Judge::with_required(repo, &checked.change, read.required.clone());
    let standing_digest = head_approved.as_ref().and_then(|head| {
        let recorded = head.brief_digest.as_deref()?;
        match judge.standing(recorded, head.brief_read.as_ref(), &text) {
            Standing::Stands { touches }
                if touches == read.touches
                    && judge.workflow_read(recorded, head.brief_read.as_ref(), &text)
                        == Some(read.workflow.clone()) =>
            {
                Some(recorded)
            }
            _ => None,
        }
    });
    let read_pins = checked.evaluation.pins;
    let waivers = if read_pins.is_some() {
        reference_waivers(&checked.evaluation.waivers)
    } else {
        Vec::new()
    };
    // With a pin on, the head approval also has to have read these pins and recorded these waivers.
    let head_same = head_approved.as_ref().is_some_and(|head| {
        standing_digest.is_some()
            && head.approver == by
            && head.words.as_deref().unwrap_or(&head.reason) == note
            && head.code_tree.as_deref() == tree
            && head.relay.as_ref() == opts.relay
            && same_delegation(
                crate::brief::delegation_from_record(head, None).as_ref(),
                delegation,
            )
            && read_pins.as_ref().is_none_or(|now| {
                head.brief_read
                    .as_ref()
                    .and_then(|read| read.pins.as_ref())
                    .map_or(now.is_empty(), |then| then == now)
                    && head.reference_waivers == waivers
            })
    });
    // A new approval of an approved brief, where a failing citation is no blocker, is refused over one as a first
    // approval is.
    if !head_same && checked.evaluation.approved && read_pins.is_some() {
        let failing = crate::brief_check::failing_pins(repo, &path, &text)?;
        if !failing.is_empty() {
            let listed = failing
                .iter()
                .map(|f| format!("{} line {}: {}", f.rule, f.line, f.hint))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(refuse(
                "BRIEF_INVALID",
                &format!("{} has {} pinned citation(s) that fail, and no new approval is recorded over one: {listed}", checked.brief, failing.len()),
            )
            .reason("BLOCKERS")
            .hint(atip::Hint::text("fix or waive the citations the message names, then ask the human to approve")));
        }
    }
    if head_same {
        if let (Some(head), Some(q)) = (head_approved.as_ref(), want_quote.as_ref()) {
            if let Some(existing_q) = head.quoted_from.as_ref() {
                let same_provenance = head.on_behalf_of.as_deref() == Some(by)
                    && existing_q.source == q.source
                    && existing_q.via == q.via
                    && existing_q.exact == q.exact;
                if !same_provenance {
                    return Err(crate::cli_error::refused(
                        "INPUT_INVALID",
                        format!(
                            "{} already carries a relayed approval whose provenance (`{}`) differs from the supplied `--relay-ref` (`{}`)",
                            checked.brief, existing_q.source, q.source
                        ),
                    )
                    .reason("APPROVAL_PROVENANCE_CONFLICT")
                    .field("/relayRef")
                    .hint(atip::Hint::text(
                        format!("do not overwrite existing approval provenance; reopen or edit the brief{} before recording a new human decision", crate::served::in_brief(checked.change.as_str())),
                    )));
                }
            }
        }
    }
    // A repair of the display line keeps the digest the record holds.
    let digest = match standing_digest {
        Some(recorded) if head_same => recorded.to_string(),
        _ => bound,
    };
    let line_same =
        head_same && already_approved_so(&text, &digest, by, note, opts.relay, delegation, tree);
    // An approval file that does not read is never replaced by a brief approval: every direct or relayed id refuses, a repeat included.
    if let Some(refusal) = &policy.unreadable {
        return Err(refusal.clone());
    }

    let unchanged = head_same && line_same && !policy.co_approve;
    let repair_line_only = head_same && !unchanged;
    let write_line = !unchanged;

    if write_line {
        approved_text(
            &text,
            by,
            "1970-01-01T00:00:00Z",
            note,
            opts.relay,
            delegation,
            tree,
            &digest,
            &read.required,
        )
        .map_err(|e| {
            refuse("BRIEF_INVALID", &format!("{}: {e}", checked.brief)).reason("UNAPPROVABLE")
        })?;
    }
    let approval_file = repo.join(canon_model::paths::POLICY_APPROVAL_FILE);
    let mut targets: Vec<&Path> = Vec::new();
    if write_line {
        // A kept approval is no target: a read-only approval file of the current digest does not refuse the brief's approval.
        if policy.co_approve {
            crate::policy_approval::require_valid_policy(repo)?;
            targets.push(approval_file.as_path());
        }
        targets.push(path.as_path());
    }
    for target in targets {
        crate::write_mode::check_writable(target)
            .map_err(|e| crate::write_mode::unwritable(target, &e))?;
    }
    let (by, note, delegation) = (by.to_string(), note.to_string(), delegation.cloned());
    let (concerns, untouched) = granted.map_or_else(
        || (unread_concerns(repo, &checked.change), None),
        |granted| (granted.concerns, Some(granted.untouched)),
    );
    // The approval's `change_state` record is a target too; a repair of the line alone writes none.
    if write_line && !repair_line_only {
        crate::write_mode::check_kinds_writable(
            &repo.join("canon.yaml"),
            &[canon_model::RecordKind::ChangeState],
        )?;
    }
    Ok(Checked {
        change: checked.change,
        brief: checked.brief,
        path,
        text,
        unchanged,
        tree: tree.map(str::to_string),
        by,
        note,
        delegation,
        untouched,
        concerns,
        digest,
        waivers,
        read: BriefRead {
            pins: read_pins,
            ..read
        },
        want_ref,
        quoted_from: want_quote,
        reuse_approved_at: None,
        repair_line_only,
        unrecorded: unrecorded.into_iter().map(|entry| entry.text).collect(),
        passed,
        write_line,
    })
}

/// The waive entries that can clear a design reference finding: the ones an approval with a pin on lists.
fn reference_waivers(waivers: &[Waiver]) -> Vec<ReferenceWaiver> {
    waivers
        .iter()
        .filter(|w| {
            ["brief.design-ref", "brief.conditional-ref"].contains(&w.rule.as_str())
                && w.section == "brief"
        })
        .map(|w| ReferenceWaiver {
            rule: w.rule.clone(),
            reason: w.reason.clone(),
            match_text: w.match_text.clone(),
        })
        .collect()
}

/// Whether the approval on record and the one now asked for rest on the same thing: neither on a delegation, both on the same plan
/// review, or both on the same actor's own reading.
fn same_delegation(
    recorded: Option<&ApprovalDelegation>,
    now: Option<&ApprovalDelegation>,
) -> bool {
    match (recorded, now) {
        (None, None) => true,
        (Some(recorded), Some(now)) => {
            recorded.review_id == now.review_id
                && (now.review_id.is_some() || recorded.actor == now.actor)
        }
        _ => false,
    }
}

/// Whose reading a shown digest is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    /// The person who approves in their own name (their shell, or a page that shows them the brief).
    Person,
    /// The person whose answer an agent relays.
    Relayed,
    /// The agent that approves under the policy's delegation.
    Delegate,
}

/// `Err` unless the digest that was read for `change` (`shown`) is the
/// contract digest of the brief now: an approval is of what was read.
fn verify_shown(
    repo: &Path,
    change: &ChangeId,
    brief: &str,
    path: &Path,
    shown: &BTreeMap<String, String>,
    reader: Reader,
) -> Result<(), CliError> {
    let delegated = reader == Reader::Delegate;
    // A relayed approval that names no digest takes the text `briefs get --body` showed (0.62.3).
    let noted = match shown.get(change.as_str()) {
        None if reader == Reader::Relayed => crate::shown::relayed_brief(repo, change.as_str()),
        _ => None,
    };
    let Some(digest) = shown.get(change.as_str()).or(noted.as_ref()) else {
        let message = match reader {
            Reader::Delegate => DELEGATED_NEEDS_DIGEST,
            Reader::Relayed => RELAYED_NEEDS_DIGEST,
            Reader::Person => DIRECT_NEEDS_DIGEST,
        };
        return Err(crate::cli_error::refused("INPUT_INVALID", message)
            .reason("VALIDATOR")
            .field("/digest")
            .hint(atip::Hint::text(stale_hint(delegated))));
    };
    let text = canon_store::eio::read_to_string(path).map_err(|e| {
        crate::read_cause::brief_unreadable(refuse(
            crate::read_cause::brief_code(&e),
            &format!("cannot read `{brief}`: {e}"),
        ))
    })?;
    let now = crate::brief_bind::bind(repo, &text)?.0;
    if crate::shown::named(repo, change.as_str(), path, digest, &now)?.eq_ignore_ascii_case(&now) {
        return Ok(());
    }
    if reader == Reader::Person {
        return Err(crate::cli_error::refused(
            crate::dashboard_briefs::CHANGED_SINCE_PAGE_LOAD,
            format!("{brief} is {now} now, but the approval names {digest}, the text that was read; nothing was recorded"),
        )
        .field("/digest")
        .hint(atip::Hint::text("read the brief as it is now (reload the page), then approve it again")));
    }
    let message = if delegated {
        format!("{brief} is {now} now, but the approver read {digest}; a delegated approval binds to the brief as it was read, so nothing was recorded")
    } else {
        format!("{brief} is {now} now, but the human was shown {digest}; the human must answer for the brief as it is, so nothing was recorded")
    };
    Err(crate::cli_error::refused("RELAY_DIGEST_STALE", message)
        .field("/digest")
        .hint(atip::Hint::text(stale_hint(delegated))))
}

const RELAYED_NEEDS_DIGEST: &str = "a relayed approval needs, for each change it approves, the text the human was shown, and canon noted none for this session: show it with `canon briefs get <change> --body` in this session, or pass --digest <change>=<the digest it printed>";
const DIRECT_NEEDS_DIGEST: &str = "an approval that gives --digest needs, for each change it approves, the digest of the text read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none";
const DELEGATED_NEEDS_DIGEST: &str = "a delegated approval that gives --digest needs, for each change it approves, the digest the approver read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none";

/// What recovers from a `--digest` that does not match: the human is asked again for a relayed approval; a delegated approver just reads the brief again.
fn stale_hint(delegated: bool) -> Cow<'static, str> {
    if delegated {
        "run `canon briefs get <change> --body` again, read the brief as it is, and run the delegated approval again with the digest it prints; no human is asked again".into()
    } else {
        hint_for("RELAY_DIGEST_STALE")
    }
}

/// The answer's own two lines, trimmed: refused up front, for every id alike.
fn answer(by: &str, note: &str) -> Result<(String, String), CliError> {
    Ok((
        answer_line("--approver", "/approver", by)?,
        answer_line("--note", "/note", note)?,
    ))
}

/// One line of an answer, trimmed: neither blank nor longer than a line.
fn answer_line(flag: &str, field: &'static str, value: &str) -> Result<String, CliError> {
    let value = value.trim();
    let problem = if value.is_empty() {
        "must carry the approver's answer, not be empty"
    } else if value.contains(['\n', '\r']) {
        "must be one line"
    } else {
        return Ok(value.to_string());
    };
    Err(refuse("APPROVAL_INVALID", &format!("{flag} {problem}")).field(field))
}

/// Writes one approved brief (and, first, the policy approval) at `when_dt`, recording the code tree `checked` saw.
fn write_one(
    repo: &Path,
    checked: Checked,
    when_dt: chrono::DateTime<Utc>,
    policy: &PolicyPlan,
    allow_co_approve_policy: bool,
    relay: Option<&ApprovalRelay>,
    idempotency_key: Option<&str>,
) -> Result<(Approved, bool), CliError> {
    let when = when_dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let effective_when = checked.reuse_approved_at.as_deref().unwrap_or(&when);
    let answer = relay.map(|relay| RelayAnswer::new(relay, checked.want_ref.as_deref()));
    let line = if checked.write_line {
        Some(
            approved_text(
                &checked.text,
                &checked.by,
                effective_when,
                &checked.note,
                relay,
                checked.delegation.as_ref(),
                checked.tree.as_deref(),
                &checked.digest,
                &checked.read.required,
            )
            .map_err(|e| refuse("BRIEF_INVALID", &e.to_string()).reason("UNAPPROVABLE"))?,
        )
    } else {
        None
    };
    if let Some(passed) = &checked.passed {
        crate::json_out::warn("BRIEF_CITATION_REVIEWED", format!("{} names code and is approved over it, because its standing approving plan review read this text: {passed}", checked.brief));
    }
    let op_id = crate::op_journal::new_operation_id();
    let states = crate::change_state::local_states(repo);
    let prev_head = crate::change_state::current_state_checked(&states, &checked.change).map_err(
        |violation| {
            crate::read_cause::repo_error(format!(
                "change `{}` has a forked change_state chain: {}",
                checked.change.as_str(),
                violation.detail
            ))
        },
    )?;
    let mut at_dt = if checked.reuse_approved_at.is_some() {
        chrono::DateTime::parse_from_rfc3339(effective_when)
            .map_or(when_dt, |dt| dt.with_timezone(&Utc))
    } else {
        when_dt
    };
    if let Some(prev) = prev_head.as_ref() {
        if at_dt <= prev.envelope.at {
            at_dt = prev.envelope.at + chrono::Duration::milliseconds(1);
        }
    }
    if at_dt.timestamp_subsec_nanos() == 0 {
        at_dt += chrono::Duration::microseconds(1);
    }
    let actor = match (&checked.delegation, relay) {
        (Some(del), _) => {
            let mut actor = canon_model::RoleId::parse(del.role.clone()).map_or_else(
                |_| canon_model::Actor::new_unattributed(&del.actor),
                |role| canon_model::Actor::new(&del.actor, role),
            );
            actor.session_id = del
                .session
                .as_deref()
                .and_then(|session| canon_model::SessionId::parse(session).ok());
            actor
        }
        (None, Some(r)) => canon_model::RoleId::parse(r.role.clone()).map_or_else(
            |_| canon_model::Actor::new_unattributed(&r.actor),
            |role| canon_model::Actor::new(&r.actor, role),
        ),
        (None, None) => canon_model::Actor::new(
            &checked.by,
            canon_model::RoleId::parse("human").expect("human role"),
        ),
    };
    let authority = match (&checked.delegation, checked.quoted_from.as_ref()) {
        (Some(del), _) => crate::authority::for_delegation(&del.policy_digest, &del.role),
        (None, Some(q)) => crate::authority::for_decision(Some(q.source.as_str())),
        (None, None) => crate::authority::for_decision(None),
    };
    let mut cs = canon_model::ChangeState::new(
        canon_model::Envelope::current(canon_model::RecordKind::ChangeState, at_dt, actor)
            .with_authority(authority),
        checked.change.clone(),
        canon_model::ChangeDecision::Approved,
        &checked.note,
        Vec::new(),
        &checked.by,
    );
    cs.supersedes = prev_head.as_ref().and_then(|head| {
        head.envelope.digest.clone().or_else(|| {
            serde_json::to_value(head)
                .ok()
                .and_then(|v| canon_model::record_jcs_digest(&v).ok())
        })
    });
    cs.brief_digest = Some(checked.digest.clone());
    cs.brief_read = Some(checked.read);
    cs.words = Some(checked.note.clone());
    cs.meaning = Some(canon_model::ApprovalMeaning::Approval);
    cs.envelope.activity = Some(canon_model::RecordActivity::Approval);
    cs.code_tree.clone_from(&checked.tree);
    cs.review_id = checked
        .delegation
        .as_ref()
        .and_then(|d| d.review_id.as_deref())
        .and_then(|id| canon_model::ReviewId::parse(id).ok());
    cs.reference_waivers.clone_from(&checked.waivers);
    cs.replaced_unrecorded.clone_from(&checked.unrecorded);
    cs.untouched.clone_from(&checked.untouched);
    cs.edits_since_review = checked
        .delegation
        .as_ref()
        .and_then(|delegation| delegation.edits.clone());
    cs.relay = relay.cloned();
    if relay.is_some() {
        cs.on_behalf_of = Some(checked.by.clone());
        cs.quoted_from.clone_from(&checked.quoted_from);
    }
    // F4 crash-safe write order: (1) change_state approved record (skipped when `repair_line_only`
    // so display-line repair never appends a second `change_state` record or advances `supersedes`),
    // (2) conditional policy.approval.json, (3) Approved: display line in brief.md,
    // (4) promote staged policy assignment event + remove op-journal.
    let co_approve_policy = allow_co_approve_policy && checked.write_line && policy.co_approve;
    let mut targets = Vec::new();
    if !checked.repair_line_only {
        if co_approve_policy {
            cs.operation_id = Some(op_id.clone());
        }
        let mut cs_body = serde_json::to_value(&cs).expect("ChangeState always serializes");
        canon_store::seal_record(canon_model::RecordKind::ChangeState, &mut cs_body)
            .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?;
        let cs_name =
            canon_store::partition::resolve_name(canon_model::RecordKind::ChangeState, &cs_body)
                .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?;
        let cs_rel = format!(
            "{}/kind={}/{}_{}.json",
            canon_store::storage::LEDGER_ROOT,
            canon_model::RecordKind::ChangeState.as_str(),
            cs_name.key,
            cs_name.digest
        );
        let mut cs_bytes =
            serde_json::to_vec_pretty(&cs_body).expect("ChangeState body serializes");
        cs_bytes.push(b'\n');
        targets.push(
            crate::op_journal::OpTarget::file(repo, cs_rel, &cs_bytes)
                .map_err(|e| refuse("BRIEF_WRITE_FAILED", &e.to_string()))?,
        );
    }
    let mut pres_event: Option<canon_model::PreservationEvent> = None;
    if co_approve_policy {
        let (_pol, pol_target, event) = crate::policy_approval::plan_policy_approval_target(
            repo,
            &checked.by,
            Some(&checked.note),
            effective_when,
            relay,
            checked.quoted_from.as_ref(),
            &op_id,
            idempotency_key,
        )
        .map_err(|e| refuse("POLICY_APPROVAL_FAILED", &e.to_string()))?;
        targets.push(pol_target);
        pres_event = Some(event);
    }
    if let Some(approved) = &line {
        let brief_rel = checked
            .path
            .strip_prefix(repo)
            .unwrap_or(&checked.path)
            .to_string_lossy()
            .replace('\\', "/");
        targets.push(
            crate::op_journal::OpTarget::file(repo, brief_rel, approved.as_bytes()).map_err(
                |e| {
                    refuse(
                        "BRIEF_WRITE_FAILED",
                        &format!("cannot prepare `{}`: {e}", checked.brief),
                    )
                },
            )?,
        );
    }
    let journal = crate::op_journal::OpJournal::new(
        op_id,
        "briefs approve",
        idempotency_key.map(str::to_string),
        targets,
        pres_event.as_ref(),
    )
    .map_err(super::op_journal::OpJournalError::into_cli_error)?;
    crate::op_journal::execute_op(repo, &journal).map_err(|e| match e {
        crate::op_journal::OpJournalError::JournalMismatch { .. } => e.into_cli_error(),
        other => refuse("BRIEF_WRITE_FAILED", &other.to_string()),
    })?;

    Ok((
        Approved {
            change: checked.change.as_str().to_string(),
            brief: checked.brief,
            title: brief_title(&checked.text),
            digest: checked.digest,
            approved_by: checked.by,
            policy_approved: policy.approved,
            policy_held: None,
            relay: answer,
            delegation: checked.delegation,
            reference_waivers: checked.waivers,
        },
        co_approve_policy,
    ))
}

fn already(checked: Checked, policy_approved: bool, relay: Option<&ApprovalRelay>) -> Approved {
    let answer = relay.map(|relay| RelayAnswer::new(relay, checked.want_ref.as_deref()));
    Approved {
        change: checked.change.as_str().to_string(),
        brief: checked.brief,
        title: brief_title(&checked.text),
        digest: checked.digest,
        approved_by: checked.by,
        policy_approved,
        policy_held: None,
        relay: answer,
        delegation: checked.delegation,
        reference_waivers: checked.waivers,
    }
}

/// The one approval: used by `canon briefs approve` and by the dashboard's
/// briefs page, so both record exactly the same. `repo` is a resolved repo
/// root. With `expected_sha256` (the hex digest of the brief file's bytes
/// the caller showed the human), the approval is refused with
/// [`crate::dashboard_briefs::CHANGED_SINCE_PAGE_LOAD`] when the file's
/// bytes differ, and nothing is written.
pub fn approve(
    repo: &Path,
    change: Option<&ChangeId>,
    by: &str,
    note: &str,
    expected_sha256: Option<&str>,
) -> Result<Approved, CliError> {
    approve_checked(repo, change, by, note, expected_sha256).map(|(approved, _)| approved)
}

/// [`approve`], also saying whether the brief and the policy already carried
/// this very approval, in which case nothing was written.
fn approve_checked(
    repo: &Path,
    change: Option<&ChangeId>,
    by: &str,
    note: &str,
    expected_sha256: Option<&str>,
) -> Result<(Approved, bool), CliError> {
    crate::op_journal::reconcile_ops(repo)
        .map_err(super::op_journal::OpJournalError::into_cli_error)?;
    let (by, note) = answer(by, note)?;
    let policy = policy_plan(repo, false);
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let checked = check_one(
        repo,
        Item {
            change,
            expected_sha256,
        },
        &by,
        &note,
        &policy,
        Opts::default(),
        tree.as_deref(),
    )?;
    if checked.unchanged {
        return Ok((
            Approved {
                policy_held: policy.held,
                ..already(checked, policy.approved, None)
            },
            true,
        ));
    }
    let states = crate::change_state::local_states(repo);
    let when_dt = crate::change_state::approval_time(&states, &checked.change, Utc::now());
    write_one(repo, checked, when_dt, &policy, true, None, None).map(|(approved, _)| {
        (
            Approved {
                policy_held: policy.held,
                ..approved
            },
            false,
        )
    })
}

/// The error of a call with several ids when any is refused (0.31): the first refused id's own code and reason, with an
/// `error.details` entry for each refused id (spec 7.2.2); no `data`, and nothing was written. The refusal of an approval
/// file that does not read (0.61, [`crate::policy_approval::unreadable_refusal`]) keeps its own code and hint in each entry.
fn refused_many(refused: Vec<(String, CliError)>) -> CliError {
    let hint = "fix what each refused id names (`canon briefs check` lists blocker findings, a missing brief needs `canon changes create`, an unclosed fence needs closing, a deferred or dropped change takes no approval), then ask the human to approve again";
    let named = |id: &str, e: &CliError| {
        let message = format!("`{id}`: {}", e.message());
        if matches!(
            e.code(),
            "POLICY_APPROVAL_CORRUPT" | "POLICY_APPROVAL_DENIED" | "POLICY_APPROVAL_UNAVAILABLE"
        ) || matches!(
            e.reason_name(),
            Some("PERSON_APPROVED" | "EDITS_NEED_REVIEW" | "EDITS_UNSHOWN")
        ) {
            return crate::cli_error::with_message(e, message);
        }
        let error = crate::cli_error::refused(e.code(), message).hint(atip::Hint::text(hint));
        match e.reason_name() {
            Some(reason) => error.reason(reason),
            None => error,
        }
    };
    let all: Vec<CliError> = refused.iter().map(|(id, e)| named(id, e)).collect();
    let first = all[0].clone();
    first.details(all)
}

/// What [`approve_all`] recorded, id by id, in the order given.
#[derive(Debug)]
pub struct Many {
    pub approved_by: String,
    pub policy_approved: bool,
    pub policy_held: Option<Vec<String>>,
    /// The policy needed this call's approval: it had none, or one of another digest (0.61).
    pub policy_co_approval: bool,
    /// This call wrote the policy approval.
    pub policy_written: bool,
    /// The policy changed since its approval, and this call leaves it so.
    pub policy_changed: bool,
    pub relay: Option<RelayAnswer>,
    pub entries: Vec<(ApprovalEntry, Option<Approved>)>,
    /// The first write failure, when one stopped the call.
    pub failure: Option<CliError>,
}

/// Approves every id of `items` with one name and one answer, at one time,
/// all or nothing on refusals (0.31): every id is checked before any is
/// written, and one refused id refuses the call with the first refused id's code
/// with `details` for each refused id. Then the ids are written in the order given,
/// exactly as one id is; a write failure (exit 1) leaves the ids already
/// written approved and skips the rest. A repeated id counts once.
pub fn approve_all(
    repo: &Path,
    items: &[Item<'_>],
    by: &str,
    note: &str,
) -> Result<Many, CliError> {
    approve_all_with(repo, items, by, note, Opts::default())
}

/// [`approve_all`] with [`Opts`]: a relayed call (0.32) writes the marker and
/// refuses an id whose shown digest is missing or differs.
pub fn approve_all_with(
    repo: &Path,
    items: &[Item<'_>],
    by: &str,
    note: &str,
    opts: Opts<'_>,
) -> Result<Many, CliError> {
    crate::op_journal::reconcile_ops(repo)
        .map_err(super::op_journal::OpJournalError::into_cli_error)?;
    // A delegated call has no answer of a human's: the name and the words are read per id.
    let (by, note) = if opts.delegated.is_some() {
        (String::new(), String::new())
    } else {
        answer(by, note)?
    };
    let mut distinct: Vec<Item<'_>> = Vec::new();
    for item in items {
        if item.change.is_none() || !distinct.iter().any(|seen| seen.change == item.change) {
            distinct.push(*item);
        }
    }
    let policy = policy_plan(repo, opts.delegated.is_some());
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let mut checked: Vec<Checked> = Vec::new();
    let mut refused: Vec<(String, CliError)> = Vec::new();
    for item in &distinct {
        match check_one(repo, *item, &by, &note, &policy, opts, tree.as_deref()) {
            Ok(one) => checked.push(one),
            Err(e) => refused.push((
                item.change.map_or_else(
                    || "<the only live change>".to_string(),
                    |c| c.as_str().to_string(),
                ),
                e,
            )),
        }
    }
    if distinct.len() == 1 {
        if let Some((_, e)) = refused.pop() {
            return Err(e);
        }
    } else if !refused.is_empty() {
        return Err(refused_many(refused));
    }
    let states = crate::change_state::local_states(repo);
    let now = Utc::now();
    let when_dt = checked
        .iter()
        .map(|one| crate::change_state::approval_time(&states, &one.change, now))
        .max()
        .unwrap_or(now);
    let approved_by = checked
        .first()
        .map_or_else(|| by.clone(), |one| one.by.clone());
    let prior_idempotent_event = opts
        .idempotency_key
        .and_then(|key| crate::op_journal::find_by_idempotency_key(repo, key));
    let mut entries: Vec<(ApprovalEntry, Option<Approved>)> = Vec::new();
    let mut failure: Option<CliError> = None;
    let mut policy_co_approved_in_batch = false;
    for mut one in checked {
        let change = one.change.as_str().to_string();
        if failure.is_some() {
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Skipped,
                    brief: None,
                    title: None,
                    digest: None,
                    error: None,
                    delegation: None,
                    reference_waivers: Vec::new(),
                },
                None,
            ));
            continue;
        }
        let idempotency_hit = prior_idempotent_event.as_ref().is_some_and(|ev| {
            ev.objects.iter().any(|o| {
                o.r#ref.contains(&format!("/{change}_")) || o.r#ref.contains(&format!("/{change}/"))
            })
        });
        let concerns = std::mem::take(&mut one.concerns);
        if one.unchanged || idempotency_hit {
            let done = Approved {
                policy_held: policy.held.clone(),
                ..already(one, policy.approved, opts.relay)
            };
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Unchanged,
                    brief: Some(done.brief.clone()),
                    title: done.title.clone(),
                    digest: Some(done.digest.clone()),
                    error: None,
                    delegation: done.delegation.clone(),
                    reference_waivers: done.reference_waivers.clone(),
                },
                Some(done),
            ));
            continue;
        }
        let brief = one.brief.clone();
        match write_one(
            repo,
            one,
            when_dt,
            &policy,
            !policy_co_approved_in_batch,
            opts.relay,
            opts.idempotency_key,
        ) {
            Ok((done, co_approved)) => {
                if co_approved {
                    policy_co_approved_in_batch = true;
                }
                for concern in concerns {
                    crate::json_out::warn("BRIEF_APPROVED_OVER_REVIEW", concern);
                }
                let done = Approved {
                    policy_held: policy.held.clone(),
                    ..done
                };
                entries.push((
                    ApprovalEntry {
                        change,
                        outcome: Outcome::Written,
                        brief: Some(done.brief.clone()),
                        title: done.title.clone(),
                        digest: Some(done.digest.clone()),
                        error: None,
                        delegation: done.delegation.clone(),
                        reference_waivers: done.reference_waivers.clone(),
                    },
                    Some(done),
                ));
            }
            Err(e) => {
                entries.push((
                    ApprovalEntry {
                        change,
                        outcome: Outcome::Failed,
                        brief: Some(brief),
                        title: None,
                        digest: None,
                        error: Some(e.message().to_string()),
                        delegation: None,
                        reference_waivers: Vec::new(),
                    },
                    None,
                ));
                failure = Some(e);
            }
        }
    }
    Ok(Many {
        approved_by,
        policy_approved: policy.approved,
        policy_held: policy.held,
        policy_co_approval: policy.co_approve,
        policy_written: policy_co_approved_in_batch,
        policy_changed: policy.changed,
        relay: opts
            .relay
            .map(|relay| RelayAnswer::new(relay, opts.relay_ref)),
        entries,
        failure,
    })
}

/// What the call does about the policy approval ([`PolicyPlan`]). An approval file that does not read refuses every call, delegated or
/// not (0.61.6). Otherwise a delegated call records none (0.46): its delegation check refuses an unapproved or changed policy. For the
/// rest: an approval of the current digest is kept; a policy that changed since its approval is never approved by the approval of a brief,
/// because the person answered for the brief and the gate grades by the policy; a policy that was never approved is approved with the brief,
/// unless its `code_scopes` (0.38), `delegation` (0.46) or `advisory` (0.62) keys hold that back, so that an agent cannot widen the scopes,
/// write itself a delegation or turn the checks into warnings with its first brief approval, or unless the call is a click on the server's
/// web page, which shows the brief and no policy.
fn policy_plan(repo: &Path, delegated: bool) -> PolicyPlan {
    let state = crate::policy_approval::approval_state(repo);
    if delegated && !matches!(state, ApprovalState::Unreadable { .. }) {
        return PolicyPlan::default();
    }
    let changed = matches!(state, ApprovalState::Changed { .. });
    let co_approve = match state {
        ApprovalState::Unreadable { detail } => {
            return PolicyPlan {
                unreadable: Some(crate::policy_approval::unreadable_refusal(
                    &detail,
                    "canon briefs approve",
                )),
                ..PolicyPlan::default()
            }
        }
        ApprovalState::NoPolicy | ApprovalState::Changed { .. } => None,
        ApprovalState::Approved(_) => Some(false),
        ApprovalState::Unapproved => Some(true),
    };
    if co_approve == Some(true) && crate::served::by_click() {
        return PolicyPlan::default();
    }
    let mut held: Vec<String> =
        crate::code_scopes::changed_since_approval(repo).unwrap_or_default();
    held.extend(crate::delegation::held_keys(repo).unwrap_or_default());
    held.extend(crate::advisory::held_key(repo).map(str::to_string));
    if !held.is_empty() {
        held.sort();
        held.dedup();
        return PolicyPlan {
            held: Some(held),
            changed,
            ..PolicyPlan::default()
        };
    }
    PolicyPlan {
        approved: co_approve.is_some(),
        co_approve: co_approve == Some(true),
        changed,
        ..PolicyPlan::default()
    }
}

/// The command that approves the policy, in the form whoever reads the answer can run: an agent that relays a human's answer
/// records that answer, a person approves in their own name.
fn policy_command(relayed: bool) -> &'static str {
    if relayed {
        "canon policy approve --approver <human> --note \"<their words>\" --relayed-via <tool> --relay-ref <source> --actor <your actor id>"
    } else {
        "canon policy approve --approver <human> --note \"<words>\""
    }
}

/// What the output says when the policy approval was held back ([`policy_plan`]).
fn held_note(keys: &[String], relayed: bool) -> String {
    let named = keys
        .iter()
        .map(|k| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("; the policy needs its own approval: its `code_scopes`, `delegation` or `advisory` differs from the last approved policy ({named}), so it stays unapproved until a human reads it and `{}` records the approval", policy_command(relayed))
}

/// What the output says of a policy that changed since its approval.
fn changed_note(relayed: bool) -> String {
    format!("; the policy needs its own approval: it changed since it was approved, so the gate stays closed until a human reads it and `{}` records the approval", policy_command(relayed))
}

/// The findings that stop an approval: blockers, coverage rules and `brief.unattributed` excluded
/// (human approval requires no author record, and `--delegated` checks attribution in `delegation::evaluate`).
pub fn approval_blockers(
    findings: &[crate::brief_check::Finding],
) -> Vec<&crate::brief_check::Finding> {
    findings
        .iter()
        .filter(|f| {
            f.severity == Severity::Blocker
                && !crate::brief_check::COVERAGE_RULES.contains(&f.rule.as_ref())
                && f.rule != crate::brief_check::UNATTRIBUTED_RULE
        })
        .collect()
}

/// [`approval_blockers`] of the brief `text` of `change`, without what a standing approving review lets by (0.62.3): a code
/// name on a line that review read, and a waiver of its rule. Those come second. The ledger is read only when the brief
/// names code, and `ledger` is used when the caller holds it.
pub(crate) fn split_blockers<'a>(
    repo: &Path,
    change: &ChangeId,
    findings: &'a [crate::brief_check::Finding],
    text: &str,
    ledger: Option<&GateContext>,
) -> (
    Vec<&'a crate::brief_check::Finding>,
    Vec<&'a crate::brief_check::Finding>,
) {
    let blockers = approval_blockers(findings);
    if !blockers.iter().any(|f| crate::brief_check::names_code(f)) {
        return (blockers, Vec::new());
    }
    let loaded;
    let ctx = if let Some(ctx) = ledger {
        ctx
    } else {
        let Ok(ctx) = crate::delegation::load_context(repo) else {
            return (blockers, Vec::new());
        };
        loaded = ctx;
        &loaded
    };
    let Some(layout) = crate::delegation::reviewed(ctx, change, text) else {
        return (blockers, Vec::new());
    };
    let read = |line: usize| {
        layout
            .parts
            .iter()
            .any(|part| part.bound && part.lines.contains(&(line - 1)))
    };
    blockers.into_iter().partition(|f| {
        // a waiver is in the frontmatter, which no review binds, and it clears nothing
        !crate::brief_check::names_code(f) || (f.rule != "brief.waiver-invalid" && !read(f.line))
    })
}

/// The rule and line of each finding, as a refusal and a warning name them.
fn lines_of(findings: &[&crate::brief_check::Finding]) -> String {
    findings
        .iter()
        .map(|f| format!("{} line {}", f.rule, f.line))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `Err` unless `digest`, the contract digest of the brief as read now, is the one whose hex the page holds
/// (`expected`): an edit outside the contract is no change of what the page showed.
fn verify_page(brief: &str, digest: Option<&str>, expected: &str) -> Result<(), CliError> {
    if digest
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .is_some_and(|hex| hex.eq_ignore_ascii_case(expected))
    {
        return Ok(());
    }
    Err(crate::dashboard_briefs::changed_since_page_load(brief))
}

/// `canon briefs approve`: the `--digest` entries are `<change>=sha256:<digest>` and name a change
/// once; a relayed approval names, for every change it approves, the digest the human was shown,
/// and no digest of another change. A delegated approval (0.46) is an agent's under a role, with no answer of a human's (its `--note` is
/// the approver's own, read against the policy entry later):
/// [`crate::delegation::check_arguments`]; `--actor` belongs to a relayed or a delegated approval only. `given` is what the request gave:
/// an actor the `CANON_ACTOR` variable filled is no `--actor` of the caller's (ATIP-0023 1.1), so a human's shell that exports it still approves.
pub(crate) fn check_approve(
    args: &crate::cli::brief::BriefApproveArgs,
    given: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), CliError> {
    if args.delegated {
        crate::delegation::check_arguments(args.actor.as_deref(), args.session_id.as_ref())?;
        if let Some(note) = &args.note {
            answer_line("--note", "/note", note)?;
        }
        // `--digest` is optional here (0.57): the approver that gives it names every change it approves, as a relayed approval does.
        let shown = shown_digests(&args.digests)?;
        return if shown.is_empty() {
            Ok(())
        } else {
            check_digests_cover(args, &shown)
        };
    }
    if given.contains_key("actor") && args.relayed_via.is_none() {
        return Err(crate::cli_error::refused("INPUT_INVALID", "--actor names the agent that records a relayed or a delegated approval: pass it with --relayed-via or --delegated").reason("VALIDATOR").field("/actor").hint(atip::Hint::text("drop --actor in the human's own shell, or add --relayed-via <the question tool> (a human's answer) or --delegated (the policy's delegation)")));
    }
    let (approver, note) = (
        args.approver.as_deref().unwrap_or_default(),
        args.note.as_deref().unwrap_or_default(),
    );
    crate::relay::check_arguments(
        "canon briefs approve",
        &crate::relay::Call {
            via: args.relayed_via.as_deref(),
            actor: args.actor.as_deref(),
            approver: Some(approver),
            note: Some(note),
            relay_ref: args.relay_ref.as_deref(),
        },
    )?;
    answer(approver, note)?;
    // A person's own approval may name the text it is of, as a click on a page does: then it names every change it approves.
    let shown = shown_digests(&args.digests)?;
    if args.relayed_via.is_some() || !shown.is_empty() {
        check_digests_cover(args, &shown)?;
    }
    Ok(())
}

/// Every id of the call has a digest, and no other change is named: what a relayed approval (the human's) owes, and any other that
/// gives `--digest`. A relayed approval's digest may be the noted one (0.62.3). With no change operand the repo's only
/// live change is read later, and its digest checked then.
fn check_digests_cover(
    args: &crate::cli::brief::BriefApproveArgs,
    shown: &BTreeMap<String, String>,
) -> Result<(), CliError> {
    let missing = args.change_ids.iter().any(|c| {
        !shown.contains_key(c.as_str())
            && (args.relayed_via.is_none()
                || crate::shown::relayed_brief(&args.repo, c.as_str()).is_none())
    });
    let stray = shown.keys().any(|k| {
        !args.change_ids.is_empty() && !args.change_ids.iter().any(|c| c.as_str() == k.as_str())
    });
    let refusal = match (missing, stray) {
        (true, _) if args.delegated => Some(DELEGATED_NEEDS_DIGEST),
        (true, _) if args.relayed_via.is_some() => Some(RELAYED_NEEDS_DIGEST),
        (true, _) => Some(DIRECT_NEEDS_DIGEST),
        (_, true) => Some("--digest names a change that is not one of the changes approved"),
        _ => None,
    };
    match refusal {
        Some(message) => Err(crate::cli_error::refused("INPUT_INVALID", message)
            .reason("INVALID_VALUE")
            .field("/digest")
            .hint(atip::Hint::text(stale_hint(args.delegated)))),
        None => Ok(()),
    }
}

/// The digests a relayed `canon briefs approve` names, by change. `Err` for an entry that is not
/// `<change>=sha256:<digest>` and for a change named twice with different digests.
pub(crate) fn shown_digests(entries: &[String]) -> Result<BTreeMap<String, String>, CliError> {
    let mut shown: BTreeMap<String, String> = BTreeMap::new();
    for entry in entries {
        let Some((change, digest)) = entry
            .split_once('=')
            .filter(|(c, d)| !c.is_empty() && crate::short::is_digest(d))
        else {
            return Err(crate::cli_error::refused("INPUT_INVALID", "--digest takes `<change>=<sha256:digest>`").reason("INVALID_VALUE").field("/digest").hint(atip::Hint::text("copy the change id and the `digest:` line `canon briefs get <change> --body` printed")));
        };
        if shown
            .insert(change.to_string(), digest.to_string())
            .is_some_and(|earlier| earlier != digest)
        {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                "--digest names one change twice with different digests",
            )
            .reason("INVALID_VALUE")
            .field("/digest")
            .hint(atip::Hint::text("pass one digest per change")));
        }
    }
    Ok(shown)
}

/// `canon briefs approve`. Returns the process exit code. One id (or none: the
/// only live change) prints what it always printed; several print one entry
/// each.
pub fn run_approve(
    repo: &Path,
    changes: &[ChangeId],
    by: &str,
    note: &str,
    opts: Opts<'_>,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    let items: Vec<Item<'_>> = if changes.is_empty() {
        vec![Item {
            change: None,
            expected_sha256: None,
        }]
    } else {
        changes
            .iter()
            .map(|change| Item {
                change: Some(change),
                expected_sha256: None,
            })
            .collect()
    };
    let many = match approve_all_with(&repo, &items, by, note, opts) {
        Ok(many) => many,
        Err(e) => return e.emit("canon briefs approve", json),
    };
    // text says it on the printed line; an answer in JSON carries it as the warning `status` gives
    if json && many.policy_changed {
        if let Some(warning) = crate::policy_approval::advisory(&repo) {
            let mut message = warning.message;
            if many.relay.is_some() {
                message = format!(
                    "{message}; an agent records their answer with `{}`",
                    policy_command(true)
                );
            }
            crate::json_out::warn("POLICY_CHANGED_SINCE_APPROVAL", message);
        }
    }
    if let [(_, Some(approved))] = many.entries.as_slice() {
        let unchanged = many.entries[0].0.outcome == Outcome::Unchanged;
        if unchanged {
            crate::json_out::mark_unchanged();
        }
        if !json {
            let policy = match (&approved.policy_held, approved.policy_approved) {
                (Some(keys), _) => held_note(keys, approved.relay.is_some()),
                (None, true) if many.policy_written => "; policy approval recorded too".to_string(),
                // The approval of the policy's current digest was kept as it is.
                (None, true) => String::new(),
                (None, false) if approved.delegation.is_some() => {
                    "; a delegated approval records no policy approval".to_string()
                }
                (None, false) if many.policy_changed => changed_note(approved.relay.is_some()),
                (None, false) => "; no policy file, so no policy approval".to_string(),
            };
            let verb = if unchanged {
                "already approved, unchanged"
            } else {
                "approved"
            };
            let via = mark_note(
                approved.relay.as_ref().map(|answer| &answer.relay),
                approved.delegation.as_ref(),
            );
            let named = crate::served::named(&approved.brief, || {
                format!("the brief of `{}`", approved.change)
            });
            println!(
                "canon briefs approve: {named} {verb} by `{}`{via} ({}){}{policy}",
                approved.approved_by,
                approved.digest,
                titled(approved.title.as_deref())
            );
            print_waivers(&named, &approved.reference_waivers);
        }
        crate::next::finish(
            &repo,
            "briefs approve",
            &crate::next::Scope::Change(approved.change.clone()),
            false,
            json,
            approved,
        );
        return 0;
    }
    if let (Some(e), 1) = (&many.failure, many.entries.len()) {
        return e.emit("canon briefs approve", json);
    }
    let all_unchanged = many.failure.is_none()
        && many
            .entries
            .iter()
            .all(|(entry, _)| entry.outcome == Outcome::Unchanged);
    if all_unchanged {
        crate::json_out::mark_unchanged();
    }
    let report = ApprovedMany {
        approved_by: many.approved_by.clone(),
        policy_approved: many.policy_approved,
        policy_held: many.policy_held.clone(),
        relay: many.relay.clone(),
        approvals: many.entries.into_iter().map(|(entry, _)| entry).collect(),
    };
    if !json {
        let policy = match (&report.policy_held, report.policy_approved, &many.failure) {
            (Some(keys), _, _) => held_note(keys, report.relay.is_some()),
            (None, true, _) if many.policy_written => "; policy approval recorded too".to_string(),
            (None, true, Some(_)) if many.policy_co_approval => {
                "; the policy approval may not be recorded (see the error)".to_string()
            }
            (None, true, _) => String::new(),
            (None, false, _)
                if report
                    .approvals
                    .iter()
                    .any(|entry| entry.delegation.is_some()) =>
            {
                "; a delegated approval records no policy approval".to_string()
            }
            (None, false, _) if many.policy_changed => changed_note(report.relay.is_some()),
            (None, false, _) => "; no policy file, so no policy approval".to_string(),
        };
        for entry in &report.approvals {
            let what = match entry.outcome {
                Outcome::Written => "approved",
                Outcome::Unchanged => "already approved, unchanged",
                Outcome::Failed => "failed",
                Outcome::Skipped => "skipped",
            };
            println!(
                "canon briefs approve: {} {what} by `{}`{}{}{}",
                entry.change,
                report.approved_by,
                entry.digest.as_ref().map_or_default(|d| format!(" ({d})")),
                titled(entry.title.as_deref()),
                entry.error.as_ref().map_or_default(|e| format!(" — {e}"))
            );
            print_waivers(&entry.change, &entry.reference_waivers);
        }
        let via = report
            .relay
            .as_ref()
            .map_or_default(|r| format!(" ({})", crate::relay::describe(&r.relay)));
        println!(
            "canon briefs approve: {} change(s){via}{policy}",
            report.approvals.len()
        );
    }
    if let Some(e) = many.failure {
        let named = report
            .approvals
            .iter()
            .map(|entry| {
                format!(
                    "`{}` {}",
                    entry.change,
                    match entry.outcome {
                        Outcome::Written => "written",
                        Outcome::Unchanged => "unchanged",
                        Outcome::Failed => "failed",
                        Outcome::Skipped => "skipped",
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        crate::incomplete::read_status(
            "read the current brief approvals before retrying the changes that did not finish",
        );
        let error = crate::cli_error::failed("BRIEF_APPROVAL_INCOMPLETE", format!("{}; {named}", e.message()))
            .reason(e.code()).hint(atip::Hint::text("`data.approvals` says what each change did: fix the failed one, then run the command again (the written ones report `unchanged`)"));
        return if json {
            error.emit_with_data("canon briefs approve", true, &report)
        } else {
            error.emit("canon briefs approve", false)
        };
    }
    crate::next::finish(
        &repo,
        "briefs approve",
        &crate::next::Scope::Repo,
        false,
        json,
        &report,
    );
    0
}

/// One line for each reference waiver in force, after the approval's own.
fn print_waivers(of: &str, waivers: &[ReferenceWaiver]) {
    for waiver in waivers {
        let matched = waiver
            .match_text
            .as_ref()
            .map_or_default(|m| format!(" (match `{m}`)"));
        println!(
            "canon briefs approve: {of} reference waiver in force: {}{matched}: {}",
            waiver.rule, waiver.reason
        );
    }
}

/// Whether `text` already carries an `Approved:` line by `by` with `note`
/// that binds `digest` and records the code tree `tree`: the line a repeat of
/// the same approval would write, up to the time it was written. The same
/// words over other code are a new approval (0.37): it records the tree it saw.
fn already_approved_so(
    text: &str,
    digest: &str,
    by: &str,
    note: &str,
    relay: Option<&ApprovalRelay>,
    delegation: Option<&ApprovalDelegation>,
    tree: Option<&str>,
) -> bool {
    let tail = format!(
        " — \"{note}\"{}{} (brief {digest})",
        mark_part(relay, delegation),
        tree_part(tree),
    );
    approval_value(text)
        .and_then(|value| value.strip_prefix(by))
        .and_then(|value| value.strip_prefix(' '))
        .and_then(|value| value.strip_suffix(tail.as_str()))
        .map(|mid| mid.strip_suffix(" (approval)").unwrap_or(mid))
        .is_some_and(|when| !when.is_empty() && !when.contains(char::is_whitespace))
}

/// ` (relayed by …)` or ` (delegated by …)` for a human reading the output, nothing for the human's own.
fn mark_note(relay: Option<&ApprovalRelay>, delegation: Option<&ApprovalDelegation>) -> String {
    match (relay, delegation) {
        (Some(relay), _) => format!(" ({})", crate::relay::describe(relay)),
        (None, Some(delegation)) => format!(" ({})", crate::delegation::describe(delegation)),
        (None, None) => String::new(),
    }
}

/// What `ACTOR_DENIED` of `canon briefs approve` names first when the declared `role` holds an entry under an approved policy:
/// the delegated call, and what its entry requires. `Ok(None)` when the role holds none, and when the entry's scope (0.53) leaves one of
/// `changes` to a human: the refusal then reads as before. A ledger or a brief the scope has to read and cannot is the refusal of the
/// call, never a guess.
pub fn denied_call(
    repo: &Path,
    role: Role,
    changes: &[ChangeId],
) -> Result<Option<(String, crate::delegation::Requires)>, CliError> {
    let standing = crate::delegation::Standing::read(repo);
    if !standing.in_force() {
        return Ok(None);
    }
    let Some(grant) = standing.grant_for(role, crate::delegation::Act::BriefApprove) else {
        return Ok(None);
    };
    if !grant.scope.is_empty() {
        let ctx = crate::delegation::load_context(repo)?;
        for change in changes {
            let (_, path) = crate::brief_check::resolve_change(repo, Some(change))?;
            let text = canon_store::eio::read_to_string(&path).map_err(|e| {
                crate::read_cause::brief_read_error(
                    &e,
                    format!("cannot read `{}`: {e}", path.display()),
                )
            })?;
            if crate::delegation::out_of_scope(
                &ctx,
                grant,
                change,
                Some(&crate::delegation::BriefFacts::read(&ctx, change, &text)?),
            )
            .is_some()
            {
                return Ok(None);
            }
        }
    }
    let ids = changes
        .iter()
        .map(|change| format!(" {change}"))
        .collect::<String>();
    let note = match grant.requires {
        crate::delegation::Requires::CleanPlanReview => "",
        crate::delegation::Requires::ApproverReading => " --note \"<your words>\"",
    };
    Ok(Some((
        format!(
            "canon briefs approve{ids} --as {} --actor <your actor id> --delegated{note}",
            role.as_str()
        ),
        grant.requires,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_brief_ending_inside_a_fence_is_refused_in_its_old_words() {
        approved_text(
            "# Brief\n\n```\nunclosed\n",
            "me",
            "2026-01-01T00:00:00Z",
            "ok",
            None,
            None,
            None,
            "sha256:0",
            &[],
        )
        .unwrap_err();
    }
}
