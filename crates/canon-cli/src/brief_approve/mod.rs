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
//! ([`crate::brief_bind::bind`], 0.62), so a later edit of a contract section makes every reader name the section, with
//! the warning `BRIEF_APPROVAL_CARRIED` while the approval holds and `BRIEF_APPROVAL_STALE` when it is void
//! ([`crate::brief`]); the `change_state` record keeps what it read beside the digest.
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
//! person alone: a delegated one over it is refused (`PERSON_APPROVED`, 0.68, #416). An approval that
//! still stands, with the same answer over the same code, writes nothing.
//! Canon cannot tell a human from an agent running this command: the
//! skill makes it a human stop, and `--note` carries their words.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::GateContext;
use canon_ingest::contract;
use canon_model::{ApprovalRelay, ChangeId, ReferenceWaiver};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief::approval_value;
use crate::brief_check::Finding;
use crate::cli_error::CliError;
use crate::delegation::ApprovalDelegation;
use crate::json_out::Report;
use crate::role::Role;

mod approve;
mod check;
mod command;
mod policy;
mod write;

pub use approve::{Many, approve, approve_all, approve_all_with};
pub use check::approval_blockers;
pub(crate) use check::split_blockers;
pub(crate) use command::{check_approve, shown_digests};
pub use command::{denied_call, run_approve};

/// A brief that cannot carry an `Approved:` line.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApprovedTextError {
    /// The brief ends inside an open code fence or HTML comment.
    #[error(
        "the brief ends inside an open code fence or HTML comment, so an `Approved:` line appended there would not be read; close it first"
    )]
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
    /// The findings at `warn` the brief was approved with (0.73); omitted when the call wrote nothing or found none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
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
    /// 1.3: `findings` (0.73); 1.2: `delegation.editsSinceReview` (0.68); 1.1: `title` (0.62.3).
    const SCHEMA_VERSION: &'static str = "1.3";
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
    /// The findings at `warn` the brief was approved with (0.73); omitted when the call wrote nothing or found none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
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
    /// 1.3: `findings` of each approval (0.73); 1.2: `delegation.editsSinceReview` of each approval (0.68); 1.1: `title` of
    /// each approval (0.62.3).
    const SCHEMA_VERSION: &'static str = "1.3";
}

/// The next step for each code [`approve`] refuses with.
fn hint_for(code: &str) -> Cow<'static, str> {
    if code == "BRIEF_INVALID" {
        return format!("fix the brief{} as the message says (`canon briefs check` re-reads it), then run `canon briefs approve` again", crate::served::within(canon_model::paths::CHANGES_DIR)).into();
    }
    Cow::Borrowed(match code {
        "APPROVAL_INVALID" => {
            "pass --approver <name> and --note <the human's answer>, each one non-empty line"
        }
        "BRIEF_DENIED" => crate::served::or(
            "make brief.md readable by this user, then run `canon briefs approve` again",
            "whoever runs the server makes the brief readable to it, then approve again",
        ),
        "BRIEF_UNAVAILABLE" => crate::served::or(
            "the system failed the read of brief.md in a way a repeat can pass: wait a moment, then run `canon briefs approve` again",
            "the server failed to read the brief in a way a repeat can pass: wait a moment, then approve again",
        ),
        "BRIEF_NOT_FOUND" => crate::served::or(
            "check that the change has a brief.md, then run `canon briefs approve` again",
            "check that the change has a brief (`canon texts list` names them), then approve again",
        ),
        "RELAY_DIGEST_STALE" => {
            "run `canon briefs get <change> --body` again, put the brief in front of the human, ask again, and run the approval again: it takes the text just shown (a `--digest` given names the one just printed)"
        }
        "POLICY_APPROVAL_FAILED" => crate::served::or(
            "check that .canon/policy.yaml is readable and writable, then run `canon briefs approve` again",
            "the server keeps the policy approval: whoever runs the server repairs it, then approve again",
        ),
        _ => crate::served::or(
            "check that the change's brief.md is writable, then run `canon briefs approve` again",
            "whoever runs the server makes the brief writable, then approve again",
        ),
    })
}

fn refuse(code: &'static str, message: &str) -> CliError {
    crate::cli_error::failed(code, message).hint(atip::Hint::text(hint_for(code)))
}

/// `sha256` of `bytes` as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    canon_model::sha256_hex(bytes)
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
