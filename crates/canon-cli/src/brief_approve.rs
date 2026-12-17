//! `canon briefs approve <slug> --approver <human> --note "<words>"`
//! (0.19 D3, #46): the one call that records a human's answer to a brief.
//!
//! It writes `Approved: <who> <when> — "<words>" (brief sha256:<digest>)`
//! into the change's `brief.md` and records the policy approval in the
//! same call ([`crate::policy_approval`]; skipped when the repo has no
//! policy file). `<when>` is the UTC time to the second, RFC 3339: the
//! chore re-verification rule (0.22 D2) reads it. The digest covers the brief with every `Approved:` line
//! removed ([`crate::brief::brief_digest`]), so any later edit to the
//! brief makes every reader say `BRIEF_APPROVAL_STALE`.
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
//! (the first refused id's code, with `details` for each). Existing
//! `Approved:` lines are replaced, so re-approving leaves exactly one.
//! Canon cannot tell a human from an agent running this command: the
//! skill makes it a human stop, and `--note` carries their words.

use std::collections::BTreeMap;
use std::path::Path;

use canon_gate::GateContext;
use canon_model::{ApprovalRelay, ChangeId};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::brief::brief_digest;
use crate::brief_check::{check, Severity};
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::delegation::ApprovalDelegation;
use crate::json_out::Report;
use crate::policy_approval::ApprovalState;
use crate::role::Role;
use canon_ingest::markdown::{field, without_field};

/// A brief that cannot carry an `Approved:` line.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApprovedTextError {
    /// The brief ends inside an open code fence or HTML comment.
    #[error("the brief ends inside an open code fence or HTML comment, so an `Approved:` line appended there would not be read; close it first")]
    UnreadableLine,
}

/// `text` approved: its `Approved:` lines replaced by one that binds the
/// result's remaining text. A `relay` (0.32) or a `delegation` (0.46, never both) puts its marker before the
/// digest, outside it; a `tree` (0.37, the code tree of the work tree at the
/// approval) puts `(code tree <id>)` after the marker, before the digest
/// and outside it, so it never changes what the approval binds. `Err` when the
/// line would not be read back (the brief ends inside an open code fence or HTML comment).
pub fn approved_text(
    text: &str,
    by: &str,
    when: &str,
    note: &str,
    relay: Option<&ApprovalRelay>,
    delegation: Option<&ApprovalDelegation>,
    tree: Option<&str>,
) -> Result<String, ApprovedTextError> {
    let body = format!("{}\n\n", without_field(text, "Approved:").trim_end());
    let value = format!(
        "{by} {when} (approval) — \"{note}\"{}{} (brief {})",
        mark_part(relay, delegation),
        tree_part(tree),
        brief_digest(&body)
    );
    let approved = format!("{body}Approved: {value}\n");
    if field(&approved, "Approved:") != Some(value.as_str())
        || brief_digest(&approved) != brief_digest(&body)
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

/// The digest `briefs approve` records for the brief `text`: what `canon briefs
/// get --body` prints and a relayed approval names. It is the digest of the
/// text without its `Approved:` lines, normalised the way the approval writes
/// it (one blank line at the end), so trailing whitespace does not change it.
pub fn approval_digest(text: &str) -> String {
    brief_digest(&format!(
        "{}\n\n",
        without_field(text, "Approved:").trim_end()
    ))
}

/// What one approval recorded: the `briefs approve --json` data of one id.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Approved {
    pub change: String,
    pub brief: String,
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

impl Report for Approved {}

/// What happened to one id of a call with several ([`ApprovedMany`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The brief and the policy now carry the approval.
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
    /// The digest the approval binds; omitted for a `failed` or `skipped` id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Why a `failed` id failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Set when this id was approved under the policy's delegation (0.46): the plan review it rests on is `reviewId`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<ApprovalDelegation>,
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

impl Report for ApprovedMany {}

/// The next step for each code [`approve`] refuses with.
fn hint_for(code: &str) -> &'static str {
    match code {
        "APPROVAL_INVALID" => "pass --approver <name> and --note <the human's answer>, each one non-empty line",
        "BRIEF_INVALID" => "fix the brief as the message says (`canon briefs check` re-reads it), then run `canon briefs approve` again",
        "BRIEF_DENIED" => "make brief.md readable by this user, then run `canon briefs approve` again",
        "BRIEF_UNAVAILABLE" => "the system failed the read of brief.md in a way a repeat can pass: wait a moment, then run `canon briefs approve` again",
        "BRIEF_NOT_FOUND" => "check that the change has a brief.md, then run `canon briefs approve` again",
        "RELAY_DIGEST_STALE" => "run `canon briefs get <change> --body` again, put the brief and its digest in front of the human, ask again, and relay the digest of what they saw",
        "POLICY_APPROVAL_FAILED" => "check that .canon/policy.yaml is readable and writable, then run `canon briefs approve` again",
        _ => "check that the change's brief.md is writable, then run `canon briefs approve` again",
    }
}

fn refuse(code: &'static str, message: &str) -> CliError {
    crate::cli_error::failed(code, message).hint(atip::Hint::text(hint_for(code)))
}

/// `sha256` of `bytes` as lowercase hex: what a page that rendered a brief
/// sends back to say which file it showed.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// How a call records its approval beyond the human's own: the relay (0.32)
/// and, for a relay, the digest of each brief the human was shown; or the delegation (0.46).
#[derive(Debug, Clone, Copy, Default)]
pub struct Opts<'a> {
    pub relay: Option<&'a ApprovalRelay>,
    /// `--relay-ref` (0.50): where the human answered; written to `approval-relay.json`, never to the line. With no ref, the entry of the digest is deleted.
    pub relay_ref: Option<&'a str>,
    /// `change id -> shown digest`; required for every id of a relayed call.
    pub shown: Option<&'a BTreeMap<String, String>>,
    /// A call under the policy's delegation (`--delegated`): the name, the words and the marker are canon's, per id.
    pub delegated: Option<&'a DelegatedCall>,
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
}

impl DelegatedCall {
    /// The call as `role`, `actor` and `session`, reading the policy and the ledger under `repo` (a resolved repo root).
    pub fn load(repo: &Path, role: Role, actor: &str, session: &str) -> Result<Self, CliError> {
        let ctx = crate::delegation::load_context(repo)?;
        Ok(Self {
            role,
            actor: actor.to_string(),
            session: session.to_string(),
            standing: crate::delegation::Standing::read(repo),
            ctx,
        })
    }
}

/// One id of a call, and the sha256 of the brief file the caller showed the
/// human, when it did (the dashboard's briefs page).
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    pub change: Option<&'a ChangeId>,
    pub expected_sha256: Option<&'a str>,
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
    /// The words the line carries: the human's, or canon's of a delegated approval.
    note: String,
    /// The delegation of a delegated approval (0.46).
    delegation: Option<ApprovalDelegation>,
    /// The digest the approval binds, the key of its `approval-relay.json` entry.
    digest: String,
    /// The ref the call gave (`--relay-ref`).
    want_ref: Option<String>,
    /// Constructed format-2 `QuotedFrom` when relayed (0.58a F2).
    quoted_from: Option<canon_model::QuotedFrom>,
    /// Unpaired format-2 entry's `approved_at` reused during entry-first crash recovery (0.58a F2).
    reuse_approved_at: Option<String>,
    /// Whether a new format-2 entry must be written to `approval-relay.json` before `brief.md`.
    write_relay_entry: bool,
    /// The entries `approval-relay.json` holds now, read once by the check (0.57/0.58a).
    relay_entries: Vec<canon_model::files::approval::ApprovalRelayEntry>,
    /// The `Approved:` line (and the policy approval with it) is written.
    write_line: bool,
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
    policy_approved: bool,
    opts: Opts<'_>,
    tree: Option<&str>,
) -> Result<Checked, CliError> {
    let checked = check(repo, item.change)?;
    // A deferred or dropped change takes no approval (0.42 `canon changes defer|drop`): refused with nothing written.
    if let Some(error) = crate::change_state::closed_refusal(repo, &checked.change) {
        return Err(error);
    }
    let path = repo.join(&checked.brief);
    if let Some(shown) = opts.shown {
        verify_shown(
            &checked.change,
            &checked.brief,
            &path,
            shown,
            opts.delegated.is_some(),
        )?;
    }
    if let Some(expected) = item.expected_sha256 {
        verify_bytes(
            &checked.brief,
            std::fs::read(&path).ok().as_deref(),
            expected,
        )?;
    }
    // Coverage rules (a flow step with no scenario or no failure case) gate
    // shipping, not approval: the human approves the scope before its
    // scenarios exist, and re-approves a changed scope mid-build (0.19 D3).
    let blockers = approval_blockers(&checked.evaluation.findings);
    if !blockers.is_empty() {
        let listed = blockers
            .iter()
            .map(|f| format!("{} line {}", f.rule, f.line))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(refuse(
            "BRIEF_INVALID",
            &format!("{} has {} blocker finding(s): {listed}; `canon briefs check` shows them, and the human approves a brief only once they are cleared", checked.brief, blockers.len()),
        )
        .reason("BLOCKERS").hint(atip::Hint::text("run `canon briefs check`, clear the blockers it lists, then ask the human to approve")));
    }
    let text = canon_store::eio::read_to_string(&path).map_err(|e| {
        crate::read_cause::brief_unreadable(refuse(
            crate::read_cause::brief_code(&e),
            &format!("cannot read `{}`: {e}", checked.brief),
        ))
    })?;
    if let Some(expected) = item.expected_sha256 {
        verify_bytes(&checked.brief, Some(text.as_bytes()), expected)?;
    }
    // Under a delegation (0.46) the name, the words and the marker are canon's, read per id from the plan review the approval rests on; the
    // conditions are checked here, after the refusals every approval makes, so an unmet one writes nothing.
    let granted = match opts.delegated {
        Some(call) => Some(crate::delegation::evaluate(
            &call.ctx,
            &call.standing,
            &checked.change,
            &crate::delegation::BriefFacts::of(&text),
            call.role,
            &call.actor,
            &call.session,
        )?),
        None => None,
    };
    let (by, note) = match &granted {
        Some(granted) => (granted.approver.as_str(), granted.note.as_str()),
        None => (by, note),
    };
    let delegation = granted.as_ref().map(|granted| &granted.delegation);
    // 0.58a F2: read and validate `approval-relay.json` before any decision; a broken sidecar refuses with `RECORD_CORRUPT`.
    let digest = approval_digest(&text);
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
    let relay_entries = crate::approval_relay::read(&path).map_err(|e| {
        refuse("RECORD_CORRUPT", &e.to_string()).hint(atip::Hint::text(format!(
            "restore `{}` from git, or repair it to valid `approval-relay.schema.json` entries, then run the command again",
            e.path.display()
        )))
    })?;

    let existing_line = field(&text, "Approved:");
    let reopened = crate::change_state::reopened_at(repo, &checked.change);
    let predates_reopening = existing_line.is_some_and(|line| {
        crate::change_state::reopened_since(repo, &checked.change, line).is_some()
    });
    let has_current_valid_line = existing_line.is_some_and(|_| {
        !predates_reopening
            && matches!(
                crate::brief::approval_of(&text),
                crate::brief::Approval::Bound { .. } | crate::brief::Approval::Unbound { .. }
            )
    });
    let line_same =
        has_current_valid_line && already_approved_so(&text, by, note, opts.relay, delegation, tree);
    let policy_current = !policy_approved
        || crate::policy_approval::matching_approval_with_quote(
            repo,
            by,
            Some(note),
            opts.relay,
            want_quote.as_ref(),
        )
        .is_some();

    let mut reuse_approved_at: Option<String> = None;
    let mut write_relay_entry = false;
    let mut unchanged = line_same && policy_current;
    let mut write_line = !unchanged;

    if let Some(existing) = existing_line.filter(|_| has_current_valid_line) {
        let is_058a_relayed = crate::brief::has_approval_meaning(existing)
            && crate::relay::parse_marker(existing).is_some();
        if is_058a_relayed {
            let existing_at = crate::brief::approved_at_token(existing);
            let matched_v2 = existing_at
                .and_then(|at| crate::approval_relay::find_v2(&relay_entries, &digest, at));
            let Some(v2) = matched_v2 else {
                return Err(crate::cli_error::refused(
                    "RECORD_CORRUPT",
                    format!(
                        "{} carries a 0.58a relayed Approved line with no matching format-2 entry in `approval-relay.json`",
                        checked.brief
                    ),
                )
                .reason("QUOTE_MISSING")
                .hint(atip::Hint::text(
                    "restore the matching `approval-relay.json` entry before re-running `canon briefs approve`",
                )));
            };
            if line_same {
                if let Some(q) = &want_quote {
                    let same_provenance = v2.on_behalf_of == by
                        && v2.quoted_from.source == q.source
                        && v2.quoted_from.via == q.via
                        && v2.quoted_from.exact == q.exact;
                    if !same_provenance {
                        return Err(crate::cli_error::refused(
                            "INPUT_INVALID",
                            format!(
                                "{} already carries a relayed approval whose provenance (`{}`) differs from the supplied `--relay-ref` (`{}`)",
                                checked.brief, v2.quoted_from.source, q.source
                            ),
                        )
                        .reason("APPROVAL_PROVENANCE_CONFLICT")
                        .field("/relayRef")
                        .hint(atip::Hint::text(
                            "do not overwrite existing approval provenance; reopen or edit the brief before recording a new human decision",
                        )));
                    }
                }
            } else if want_quote.is_some() {
                write_relay_entry = true;
            }
        } else if opts.relay.is_some() {
            // Current line is pre-0.58a (or direct) and caller is recording a 0.58a relayed approval.
            unchanged = false;
            write_line = true;
            write_relay_entry = true;
        }
    } else if let Some(q) = &want_quote {
        // No current valid `Approved:` line (absent, stale, or predating reopening):
        // check for an unpaired format-2 entry strictly newer than reopening and any existing `Approved:` line.
        let existing_line_at = existing_line.and_then(crate::brief::approved_at);
        let unpaired = relay_entries.iter().rev().find_map(|e| {
            let v2 = match e {
                canon_model::files::approval::ApprovalRelayEntry::V2(v2) => v2,
                canon_model::files::approval::ApprovalRelayEntry::V1(_) => return None,
            };
            if v2.digest != digest
                || v2.on_behalf_of != by
                || v2.quoted_from.source != q.source
                || v2.quoted_from.via != q.via
                || v2.quoted_from.exact != q.exact
            {
                return None;
            }
            let entry_at = chrono::DateTime::parse_from_rfc3339(&v2.approved_at)
                .ok()
                .map(|dt| dt.with_timezone(&Utc))?;
            if reopened.is_some_and(|r| entry_at.timestamp() <= r.timestamp()) {
                return None;
            }
            if existing_line_at.is_some_and(|old| entry_at.timestamp() <= old.timestamp()) {
                return None;
            }
            Some(v2.approved_at.clone())
        });
        if let Some(at) = unpaired {
            reuse_approved_at = Some(at);
            write_relay_entry = false;
        } else {
            write_relay_entry = true;
        }
        unchanged = false;
        write_line = true;
    }

    if write_line {
        approved_text(
            &text,
            by,
            "1970-01-01T00:00:00Z",
            note,
            opts.relay,
            delegation,
            tree,
        )
        .map_err(|e| {
            refuse("BRIEF_INVALID", &format!("{}: {e}", checked.brief)).reason("UNAPPROVABLE")
        })?;
    }
    // What the approval will write is checked here, with the rest, so an unwritable brief, approval or relay file refuses before any id is written.
    let approval_file = repo.join(canon_model::paths::POLICY_APPROVAL_FILE);
    let (relay_file, relay_temp) = (
        crate::approval_relay::path(&path),
        crate::approval_relay::temp_path(&path),
    );
    let mut targets: Vec<&Path> = Vec::new();
    if write_line {
        if policy_approved {
            if !matches!(
                crate::policy_approval::approval_state(repo),
                ApprovalState::Approved(_)
            ) {
                crate::policy_approval::require_valid_policy(repo)?;
            }
            targets.push(approval_file.as_path());
        }
        targets.push(path.as_path());
    }
    if write_relay_entry {
        targets.extend([relay_file.as_path(), relay_temp.as_path()]);
    }
    for target in targets {
        crate::write_mode::check_writable(target)
            .map_err(|e| crate::write_mode::unwritable(target, &e))?;
    }
    let (by, note, delegation) = (by.to_string(), note.to_string(), delegation.cloned());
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
        digest,
        want_ref,
        quoted_from: want_quote,
        reuse_approved_at,
        write_relay_entry,
        relay_entries,
        write_line,
    })
}

/// `Err` unless the digest the human was shown for `change` (`shown`) is the
/// digest of the brief file now: a relayed approval is of what they read.
fn verify_shown(
    change: &ChangeId,
    brief: &str,
    path: &Path,
    shown: &BTreeMap<String, String>,
    delegated: bool,
) -> Result<(), CliError> {
    let Some(digest) = shown.get(change.as_str()) else {
        let message = if delegated {
            "a delegated approval that gives --digest needs, for each change it approves, the digest the approver read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none"
        } else {
            "a relayed approval needs, for each change it approves, the digest the human was shown: pass --digest <change>=<the digest `canon briefs get <change> --body` printed>"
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
    let now = approval_digest(&text);
    if digest.eq_ignore_ascii_case(&now) {
        return Ok(());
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

/// What recovers from a `--digest` that does not match: the human is asked again for a relayed approval; a delegated approver just reads the brief again.
fn stale_hint(delegated: bool) -> &'static str {
    if delegated {
        "run `canon briefs get <change> --body` again, read the brief as it is, and run the delegated approval again with the digest it prints; no human is asked again"
    } else {
        hint_for("RELAY_DIGEST_STALE")
    }
}

/// The answer's own two lines, trimmed: refused up front, for every id alike.
fn answer(by: &str, note: &str) -> Result<(String, String), CliError> {
    let (by, note) = (by.trim(), note.trim());
    for (flag, ptr, value) in [
        ("--approver", "/approver", by),
        ("--note", "/note", note),
    ] {
        if value.is_empty() {
            return Err(refuse(
                "APPROVAL_INVALID",
                &format!("{flag} must carry the human's answer, not be empty"),
            )
            .field(ptr));
        }
        if value.contains(['\n', '\r']) {
            return Err(
                refuse("APPROVAL_INVALID", &format!("{flag} must be one line")).field(ptr),
            );
        }
    }
    Ok((by.to_string(), note.to_string()))
}

/// Writes one approved brief (and, first, the policy approval) at `when`, recording the code tree `checked` saw.
fn write_one(
    repo: &Path,
    checked: Checked,
    when: &str,
    policy_approved: bool,
    relay: Option<&ApprovalRelay>,
) -> Result<Approved, CliError> {
    let effective_when = checked.reuse_approved_at.as_deref().unwrap_or(when);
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
            )
            .map_err(|e| refuse("BRIEF_INVALID", &e.to_string()).reason("UNAPPROVABLE"))?,
        )
    } else {
        None
    };
    // Policy first: a failed policy write leaves the brief untouched, and a
    // failed brief write leaves a policy approval that is true on its own.
    if checked.write_line && policy_approved {
        crate::policy_approval::record_at_with_quote(
            repo,
            &checked.by,
            Some(&checked.note),
            effective_when,
            relay,
            checked.quoted_from.as_ref(),
        )
        .map_err(|e| refuse("POLICY_APPROVAL_FAILED", &e.to_string()))?;
    }
    // 0.58a F2 entry-first ordering: write `approval-relay.json` atomically FIRST, then write `brief.md` atomically SECOND.
    if checked.write_relay_entry {
        if let Some(quoted) = checked.quoted_from.clone() {
            let (temp, target) = (
                crate::approval_relay::temp_path(&checked.path),
                crate::approval_relay::path(&checked.path),
            );
            let entries = crate::approval_relay::appended_v2(
                checked.relay_entries.clone(),
                &checked.digest,
                effective_when,
                &checked.by,
                quoted,
            );
            std::fs::write(&temp, crate::approval_relay::render(&entries)).map_err(|e| {
                refuse(
                    "BRIEF_WRITE_FAILED",
                    &format!("cannot write `{}`: {e}", temp.display()),
                )
            })?;
            if let Err(e) = std::fs::rename(&temp, &target) {
                let _ = std::fs::remove_file(&temp);
                return Err(refuse(
                    "BRIEF_WRITE_FAILED",
                    &format!("cannot write `{}`: {e}", target.display()),
                ));
            }
        }
    }
    if let Some(approved) = &line {
        canon_store::write_atomic(&checked.path, approved.as_bytes()).map_err(|e| {
            refuse(
                "BRIEF_WRITE_FAILED",
                &format!("cannot write `{}`: {e}", checked.brief),
            )
        })?;
    }
    let digest = brief_digest(line.as_deref().unwrap_or(&checked.text));
    Ok(Approved {
        change: checked.change.as_str().to_string(),
        brief: checked.brief,
        digest,
        approved_by: checked.by,
        policy_approved,
        policy_held: None,
        relay: answer,
        delegation: checked.delegation,
    })
}

fn already(checked: Checked, policy_approved: bool, relay: Option<&ApprovalRelay>) -> Approved {
    let answer = relay.map(|relay| RelayAnswer::new(relay, checked.want_ref.as_deref()));
    Approved {
        change: checked.change.as_str().to_string(),
        brief: checked.brief,
        digest: brief_digest(&checked.text),
        approved_by: checked.by,
        policy_approved,
        policy_held: None,
        relay: answer,
        delegation: checked.delegation,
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
    let (by, note) = answer(by, note)?;
    let (policy_approved, held) = policy_plan(repo);
    // The code tree of the work tree now (0.37), `None` without a git commit: the approval records the code it saw.
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let checked = check_one(
        repo,
        Item {
            change,
            expected_sha256,
        },
        &by,
        &note,
        policy_approved,
        Opts::default(),
        tree.as_deref(),
    )?;
    if checked.unchanged {
        return Ok((
            Approved {
                policy_held: held,
                ..already(checked, policy_approved, None)
            },
            true,
        ));
    }
    let when = crate::change_state::approval_time(repo, &checked.change, Utc::now())
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    write_one(repo, checked, &when, policy_approved, None).map(|approved| {
        (
            Approved {
                policy_held: held,
                ..approved
            },
            false,
        )
    })
}

/// The error of a call with several ids when any is refused (0.31): the first refused id's own code and reason, with an
/// `error.details` entry for each refused id (spec 7.2.2); no `data`, and nothing was written.
fn refused_many(refused: Vec<(String, CliError)>) -> CliError {
    let hint = "fix what each refused id names (`canon briefs check` lists blocker findings, a missing brief needs `canon changes create`, an unclosed fence needs closing, a deferred or dropped change takes no approval), then ask the human to approve again";
    let named = |id: &str, e: &CliError| {
        let error = crate::cli_error::refused(e.code(), format!("`{id}`: {}", e.message()))
            .hint(atip::Hint::text(hint));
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
    // A delegated call has no answer of a human's: the name and the words are the policy's and canon's, read per id.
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
    let (policy_approved, held) = if opts.delegated.is_some() {
        (false, None)
    } else {
        policy_plan(repo)
    };
    let tree = crate::git_rev::code_tree_if_committed(repo)?;
    let mut checked: Vec<Checked> = Vec::new();
    let mut refused: Vec<(String, CliError)> = Vec::new();
    for item in &distinct {
        match check_one(
            repo,
            *item,
            &by,
            &note,
            policy_approved,
            opts,
            tree.as_deref(),
        ) {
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
    let now = Utc::now();
    let when = checked
        .iter()
        .map(|one| crate::change_state::approval_time(repo, &one.change, now))
        .max()
        .unwrap_or(now)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let approved_by = checked
        .first()
        .map_or_else(|| by.clone(), |one| one.by.clone());
    let mut entries: Vec<(ApprovalEntry, Option<Approved>)> = Vec::new();
    let mut failure: Option<CliError> = None;
    for one in checked {
        let change = one.change.as_str().to_string();
        if failure.is_some() {
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Skipped,
                    brief: None,
                    digest: None,
                    error: None,
                    delegation: None,
                },
                None,
            ));
            continue;
        }
        if one.unchanged {
            let done = Approved {
                policy_held: held.clone(),
                ..already(one, policy_approved, opts.relay)
            };
            entries.push((
                ApprovalEntry {
                    change,
                    outcome: Outcome::Unchanged,
                    brief: Some(done.brief.clone()),
                    digest: Some(done.digest.clone()),
                    error: None,
                    delegation: done.delegation.clone(),
                },
                Some(done),
            ));
            continue;
        }
        let brief = one.brief.clone();
        match write_one(repo, one, &when, policy_approved, opts.relay) {
            Ok(done) => {
                let done = Approved {
                    policy_held: held.clone(),
                    ..done
                };
                entries.push((
                    ApprovalEntry {
                        change,
                        outcome: Outcome::Written,
                        brief: Some(done.brief.clone()),
                        digest: Some(done.digest.clone()),
                        error: None,
                        delegation: done.delegation.clone(),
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
                        digest: None,
                        error: Some(e.message().to_string()),
                        delegation: None,
                    },
                    None,
                ));
                failure = Some(e);
            }
        }
    }
    Ok(Many {
        approved_by,
        policy_approved,
        policy_held: held,
        relay: opts
            .relay
            .map(|relay| RelayAnswer::new(relay, opts.relay_ref)),
        entries,
        failure,
    })
}

/// Whether the call records the policy's approval, and the policy keys that keep it from doing so: the `code_scopes` keys (0.38) and `delegation`
/// (0.46). A policy whose `code_scopes` or `delegation` is not the last approved policy's is not approved by the approval of a brief: a human
/// re-approves it with `canon policy approve`, having been shown them, so an agent cannot widen the scopes or write itself a delegation with its
/// next brief approval.
fn policy_plan(repo: &Path) -> (bool, Option<Vec<String>>) {
    let mut held: Vec<String> =
        crate::code_scopes::changed_since_approval(repo).unwrap_or_default();
    held.extend(crate::delegation::held_keys(repo).unwrap_or_default());
    if !held.is_empty() {
        held.sort();
        held.dedup();
        return (false, Some(held));
    }
    (
        !matches!(
            crate::policy_approval::approval_state(repo),
            ApprovalState::NoPolicy
        ),
        None,
    )
}

/// What the output says when the policy approval was held back ([`policy_plan`]).
fn held_note(keys: &[String]) -> String {
    let named = keys
        .iter()
        .map(|k| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("; the policy approval was NOT recorded: the policy's `code_scopes` or `delegation` differs from the last approved policy ({named}), so the policy stays unapproved and the gate fails closed until a human reads it and runs `canon policy approve --approver <human> --note \"<words>\"`")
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

/// `Err` unless `bytes` (the brief as read now) hash to `expected`.
fn verify_bytes(brief: &str, bytes: Option<&[u8]>, expected: &str) -> Result<(), CliError> {
    if bytes.is_some_and(|b| sha256_hex(b).eq_ignore_ascii_case(expected)) {
        return Ok(());
    }
    Err(crate::dashboard_briefs::changed_since_page_load(brief))
}

/// `canon briefs approve`: the `--digest` entries are `<change>=sha256:<digest>` and name a change
/// once; a relayed approval names, for every change it approves, the digest the human was shown,
/// and no digest of another change. A delegated approval (0.46) is an agent's under a role, with no answer of a human's:
/// [`crate::delegation::check_arguments`]; `--actor` belongs to a relayed or a delegated approval only. `given` is what the request gave:
/// an actor the `CANON_ACTOR` variable filled is no `--actor` of the caller's (ATIP-0023 1.1), so a human's shell that exports it still approves.
pub(crate) fn check_approve(
    args: &crate::cli::brief::BriefApproveArgs,
    given: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), CliError> {
    if args.delegated {
        crate::delegation::check_arguments(args.actor.as_deref(), args.session_id.as_ref())?;
        // `--digest` is optional here (0.57): the approver that gives it names every change it approves, as a relayed approval does.
        let shown = shown_digests(&args.digests)?;
        return if shown.is_empty() {
            Ok(())
        } else {
            check_digests_cover(args, &shown)
        };
    }
    if !args.digests.is_empty() && args.relayed_via.is_none() {
        return Err(crate::cli_error::refused("INPUT_INVALID", "--digest names the digest the human was shown (--relayed-via) or the one the approver read (--delegated): a human's own approval takes none").reason("VALIDATOR").field("/digest").hint(atip::Hint::text("drop --digest in the human's own shell, or add --relayed-via <the question tool> (a human's answer) or --delegated (the policy's delegation)")));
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
    let shown = shown_digests(&args.digests)?;
    if args.relayed_via.is_some() {
        check_digests_cover(args, &shown)?;
    }
    Ok(())
}

/// Every id of the call names the digest its brief showed, and nothing else: what a relayed approval (the human's) and a delegated one that gives
/// `--digest` (the approver's) both owe. With no change operand the repo's only live change is read later, and its digest checked then.
fn check_digests_cover(
    args: &crate::cli::brief::BriefApproveArgs,
    shown: &BTreeMap<String, String>,
) -> Result<(), CliError> {
    let missing = args
        .change_ids
        .iter()
        .find(|c| !shown.contains_key(c.as_str()));
    let stray = shown.keys().find(|k| {
        !args.change_ids.is_empty() && !args.change_ids.iter().any(|c| c.as_str() == k.as_str())
    });
    let refusal = match (missing, stray) {
        (Some(_), _) if args.delegated => Some("a delegated approval that gives --digest needs, for each change it approves, the digest the approver read: pass --digest <change>=<the digest `canon briefs get <change> --body` printed> for every change, or none"),
        (Some(_), _) => Some("a relayed approval needs, for each change it approves, the digest the human was shown: pass --digest <change>=<the digest `canon briefs get <change> --body` printed>"),
        (_, Some(_)) => Some("--digest names a change that is not one of the changes approved"),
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
            .filter(|(c, d)| !c.is_empty() && d.starts_with("sha256:"))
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
    if let [(_, Some(approved))] = many.entries.as_slice() {
        let unchanged = many.entries[0].0.outcome == Outcome::Unchanged;
        if unchanged {
            crate::json_out::mark_unchanged();
        }
        if !json {
            let policy = match (&approved.policy_held, approved.policy_approved) {
                (Some(keys), _) => held_note(keys),
                (None, true) => "; policy approval recorded too".to_string(),
                (None, false) if approved.delegation.is_some() => {
                    "; a delegated approval records no policy approval".to_string()
                }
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
            println!(
                "canon briefs approve: {} {verb} by `{}`{via} ({}){policy}",
                approved.brief, approved.approved_by, approved.digest
            );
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
            (Some(keys), _, _) => held_note(keys),
            (None, true, None) => "; policy approval recorded too".to_string(),
            (None, true, Some(_)) => {
                "; the policy approval may not be recorded (see the error)".to_string()
            }
            (None, false, _)
                if report
                    .approvals
                    .iter()
                    .any(|entry| entry.delegation.is_some()) =>
            {
                "; a delegated approval records no policy approval".to_string()
            }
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
                "canon briefs approve: {} {what} by `{}`{}",
                entry.change,
                report.approved_by,
                entry.error.as_ref().map_or_default(|e| format!(" — {e}"))
            );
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

/// Whether `text` already carries an `Approved:` line by `by` with `note`
/// that binds the brief's current body and records the code tree `tree`: the
/// line a repeat of the same approval would write, up to the time it was
/// written. The same words over other code are a new approval (0.37): it
/// records the tree it saw.
fn already_approved_so(
    text: &str,
    by: &str,
    note: &str,
    relay: Option<&ApprovalRelay>,
    delegation: Option<&ApprovalDelegation>,
    tree: Option<&str>,
) -> bool {
    let body = format!("{}\n\n", without_field(text, "Approved:").trim_end());
    let tail = format!(
        " — \"{note}\"{}{} (brief {})",
        mark_part(relay, delegation),
        tree_part(tree),
        brief_digest(&body)
    );
    field(text, "Approved:")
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
        )
        .unwrap_err();
    }
}
