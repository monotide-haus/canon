//! `canon policy approve --approver <who> [--note <text>] [--repo <dir>]`
//! (0.15 D5): who approved the policy, and which bytes they approved.
//!
//! `.canon/policy.yaml` is what the gate grades the work against, and the
//! skill makes approving it a human stop point. Until 0.15 that approval
//! was recorded nowhere, so nobody could say who approved the policy in
//! force, or whether it changed after they did (dogfood eval 2, G12).
//!
//! # The record
//! `.canon/policy.approval.json`, pretty JSON, git-tracked:
//! `policy_digest` (`sha256:<hex>` over the policy file's exact bytes),
//! `approved_by`, `approved_at` (RFC3339 UTC), `note` (`null` when
//! none) and, once the policy has a `lint` section, `history`: what the
//! approved policies asked over time ([`canon_gate::lint::history`]), so
//! that a record is judged by what was approved when it was written.
//! It is a file in the working tree rather than a ledger record:
//! one approval is in force at a time, git keeps its history, and the
//! command writes it directly, with nothing to promote.
//!
//! # What reads it
//! `canon gate check` and `canon status` print one advisory line when a
//! policy exists but has no approval, or when its bytes no longer match
//! the approved digest, or when the approval file cannot be read. The
//! advisory never changes an exit code: canon cannot tell a human from an
//! agent running this command, so the record is attribution, not proof,
//! and a gate that failed on it would only teach agents to run it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;
use crate::file_schema::{self, File};
use canon_gate::lint::{Before, LintProblem, next_history};
use canon_model::files::approval::PolicyApproval;
use canon_model::{
    Actor, ApprovalRelay, Envelope, PreservationEvent, PreservationEventType, PreservationObject,
    PreservationOutcome, RecordKind, RoleId, paths,
};
use chrono::{SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::Serialize;

/// What the approval file says about the policy in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalState {
    /// No `.canon/policy.yaml` (or it cannot be read): nothing to approve.
    NoPolicy,
    /// The approved digest matches the policy's current bytes.
    Approved(PolicyApproval),
    /// A policy exists and no approval file does.
    Unapproved,
    /// The policy's bytes changed after the recorded approval.
    Changed {
        approval: PolicyApproval,
        /// `None` where the approved policy is gone or does not read.
        current_digest: Option<String>,
    },
    /// The approval file exists but is not a readable approval record.
    Unreadable { detail: String },
}

pub use canon_gate::lint::policy_digest;

/// `Err(POLICY_INVALID)` when `.canon/policy.yaml` under `repo` breaks `policy-yaml.schema.json` (0.57): every path that
/// approves the policy (`canon policy approve`, and `canon briefs approve` when it approves the policy with the brief)
/// asks this before it writes anything, so a human never approves a policy that breaks the schema. A policy that is
/// absent or unreadable is left to the refusals those paths already give; one that is no YAML is approved with the
/// warning `POLICY_UNREADABLE`.
///
/// `Err(CONFIG_INVALID)`, reason `POLICY`, when a `delegation:` entry for `finding-settle` or `workflow-retire` asks for
/// keys or a condition its act does not take (0.62, [`crate::delegation::refused_in`]), when `advisory:` is malformed or
/// asks for a date the mode could not last to ([`crate::advisory::unapprovable`]), and when an entry of `lint:` is wrong
/// or a key it replaced is left (0.73). `lint:` is asked before the schema, which knows neither the rules nor their options.
pub fn require_valid_policy(repo: &Path) -> Result<(), crate::cli_error::CliError> {
    let Ok(text) = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)) else {
        return Ok(());
    };
    require_valid_text(&text)
}

/// [`require_valid_policy`] of the policy `text`, which need not be on disk yet.
pub(crate) fn require_valid_text(text: &str) -> Result<(), crate::cli_error::CliError> {
    require_sound_lint(text)?;
    let violations = file_schema::yaml_violations(File::PolicyYaml, text);
    // No document at all has nothing to hold against the schema: it is approved as before (#398), and said.
    if violations.is_none() {
        crate::json_out::warn(
            "POLICY_UNREADABLE",
            format!(
                "warning: {} is no valid YAML document: it is approved as it is, advisory mode stays off and `canon gate check` reports the file — fix it, then approve it again",
                crate::served::place(paths::POLICY_FILE, paths::POLICY_FILE)
            ),
        );
    }
    match violations {
        Some(violations) if !violations.is_empty() => return Err(crate::cli_error::refused(
            "POLICY_INVALID",
            format!(
                "{} breaks {}, so it cannot be approved: {}",
                paths::POLICY_FILE,
                File::PolicyYaml.schema(),
                file_schema::describe(&violations)
            ),
        )
        .hint(atip::Hint::text(format!(
            "fix {} where the message points (the schema is crates/canon-model/schemas/{}), then approve it again",
            paths::POLICY_FILE,
            File::PolicyYaml.schema()
        )))),
        _ => {}
    }
    if let Some(problem) = crate::advisory::unapprovable(text, Utc::now().date_naive()) {
        return Err(crate::cli_error::refused(
            "CONFIG_INVALID",
            format!(
                "`{}` in {} cannot be approved: {problem}",
                crate::advisory::KEY,
                paths::POLICY_FILE
            ),
        )
        .reason("POLICY")
        .hint(atip::Hint::text(format!(
            "write `{}: {{ until: <YYYY-MM-DD, at most {} days ahead>, reason: <one line> }}` or remove the key{}, then approve the policy again",
            crate::advisory::KEY,
            crate::advisory::MAX_DAYS,
            crate::served::within(paths::POLICY_FILE)
        ))));
    }
    let refused = crate::delegation::refused_in(text);
    if refused.is_empty() {
        return Ok(());
    }
    let problems = refused
        .iter()
        .map(|problem| problem.message.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    Err(crate::cli_error::refused(
        "CONFIG_INVALID",
        format!(
            "`{}` in {} cannot be approved: {problems}",
            crate::delegation::KEY,
            paths::POLICY_FILE
        ),
    )
    .reason("POLICY")
    .hint(atip::Hint::text(
        format!("drop what the message names from the entry{} (or, for another act than `brief-approve`, set `requires: approver-reading`), then approve the policy again", crate::served::within(canon_model::paths::POLICY_FILE)),
    )))
}

/// What is wrong with the `lint` section, one entry after another.
pub(crate) fn problems_text(problems: &[LintProblem]) -> String {
    let said: Vec<String> = problems.iter().map(problem_text).collect();
    said.join("; ")
}

fn problem_text(problem: &LintProblem) -> String {
    crate::served::gate_said(problem.to_string())
}

/// Refuses a policy with a wrong entry under `lint`, or with a key it replaced. A repeated approval asks this too: an
/// approval written by hand, or by a canon that did not know the section, does not make the entry right.
fn require_sound_lint(policy: &str) -> Result<(), crate::cli_error::CliError> {
    // A key written twice anywhere leaves a text that is YAML and reads as no value: every rule in it would be gone
    // without a word.
    if let Err(error) = serde_yaml::from_str::<serde_yaml::Value>(policy)
        && serde_yaml::from_str::<serde::de::IgnoredAny>(policy).is_ok()
    {
        return Err(crate::cli_error::refused(
            "CONFIG_INVALID",
            format!(
                "{} cannot be approved: it does not read: {error}",
                paths::POLICY_FILE
            ),
        )
        .reason("POLICY")
        .hint(atip::Hint::text(format!(
            "fix what the message names{}, then approve the policy again",
            crate::served::within(paths::POLICY_FILE)
        ))));
    }
    let problems = canon_gate::lint::problems_in(policy);
    if problems.is_empty() {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        "CONFIG_INVALID",
        format!(
            "the lint rules of {} cannot be approved: {}",
            paths::POLICY_FILE,
            problems_text(&problems)
        ),
    )
    .reason("POLICY")
    .hint(if problems.iter().any(LintProblem::is_old_key) {
        crate::advisory::migrate_hint("which approves the moved policy with it")
    } else {
        atip::Hint::text(format!(
            "fix or remove each entry the message names{}, then approve the policy again",
            crate::served::within(paths::POLICY_FILE)
        ))
    }))
}

/// Whether `.canon/ledger/kind=preservation_event` already holds a successful `policy assignment`
/// record, meaning `.canon/policy.approval.json` existed before and is now missing. Fails closed
/// (`Err`) when the preservation-event ledger exists but cannot be read cleanly.
fn has_prior_policy_approval(repo: &Path) -> Result<bool, String> {
    let ledger = repo.join(canon_store::storage::LEDGER_ROOT);
    let pe_dir = ledger.join("kind=preservation_event");
    if !pe_dir.exists() {
        return Ok(false);
    }
    let tier = canon_store::git_tier::GitTier::new(&ledger);
    let mut found = false;
    let mut read_error: Option<String> = None;
    tier.preservation_events(|res| match res {
        Ok(event) => {
            if event.event_type == PreservationEventType::PolicyAssignment
                && event.outcome == PreservationOutcome::Success
            {
                found = true;
            }
        }
        Err(err) => {
            if read_error.is_none() {
                read_error = Some(err.to_string());
            }
        }
    })
    .map_err(|err| err.to_string())?;
    if found {
        return Ok(true);
    }
    if let Some(err) = read_error {
        return Err(format!("could not read preservation_event ledger: {err}"));
    }
    Ok(false)
}

/// Read the policy and its approval under an already-resolved repo root.
pub fn approval_state(repo: &Path) -> ApprovalState {
    let policy = canon_store::git_tier::read_counted(&repo.join(paths::POLICY_FILE)).ok();
    let text = match canon_store::eio::read_to_string(repo.join(paths::POLICY_APPROVAL_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return if policy.is_some() {
                match has_prior_policy_approval(repo) {
                    Ok(true) => ApprovalState::Unreadable {
                        detail: format!(
                            "{} is missing after an earlier policy approval recorded in the ledger",
                            paths::POLICY_APPROVAL_FILE
                        ),
                    },
                    Ok(false) => ApprovalState::Unapproved,
                    Err(err) => ApprovalState::Unreadable {
                        detail: format!(
                            "{} is missing and prior policy approval history could not be verified: {err}",
                            paths::POLICY_APPROVAL_FILE
                        ),
                    },
                }
            } else {
                ApprovalState::NoPolicy
            };
        }
        Err(e) => {
            return ApprovalState::Unreadable {
                detail: e.to_string(),
            };
        }
    };
    // The record is read against `policy-approval.schema.json` (0.57) before it is parsed: a digest of the wrong shape or
    // a time that is not RFC 3339 is unreadable, never a policy that "changed".
    let value: serde_json::Value = match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(e) => {
            return ApprovalState::Unreadable {
                detail: e.to_string(),
            };
        }
    };
    let violations = file_schema::violations(File::PolicyApproval, &value);
    if !violations.is_empty() {
        return ApprovalState::Unreadable {
            detail: format!(
                "it breaks {}: {}",
                File::PolicyApproval.schema(),
                file_schema::describe(&violations)
            ),
        };
    }
    let approval: PolicyApproval = match serde_json::from_value(value) {
        Ok(approval) => approval,
        Err(e) => {
            return ApprovalState::Unreadable {
                detail: e.to_string(),
            };
        }
    };
    // 0.58a F2: format-2 file with `on_behalf_of` must carry well-formed `quoted_from`.
    if approval.on_behalf_of.is_some()
        && !approval
            .quoted_from
            .as_ref()
            .is_some_and(canon_model::QuotedFrom::is_well_formed)
    {
        return ApprovalState::Unreadable {
            detail: "QUOTE_MISSING: policy approval with `on_behalf_of` must carry well-formed `quoted_from`".to_string(),
        };
    }
    if approval.format.is_some_and(|f| f != 2) {
        return ApprovalState::Unreadable {
            detail: format!(
                "unsupported policy approval format `{}`",
                approval.format.unwrap_or(0)
            ),
        };
    }
    // Never read as an approval without a history: that would judge earlier records by the defaults and say nothing.
    if let Err(detail) = canon_gate::lint::check_history(&approval) {
        return ApprovalState::Unreadable { detail };
    }
    let current_digest = policy.as_deref().map(policy_digest);
    if current_digest.as_ref() == Some(&approval.policy_digest) {
        ApprovalState::Approved(approval)
    } else {
        ApprovalState::Changed {
            approval,
            current_digest,
        }
    }
}

/// What is said in place of the digest of a policy that is approved and cannot be read.
const GONE: &str = "gone or does not read";

/// [`advisory`] of a policy that changed since its approval, which the approval of a brief leaves as it is.
pub(crate) fn changed_since_approval_warning(repo: &Path) -> Option<crate::json_out::Warning> {
    matches!(approval_state(repo), ApprovalState::Changed { .. })
        .then(|| advisory(repo))
        .flatten()
}

/// The one advisory `canon gate check` and `canon status` print, or
/// `None` when there is nothing to say (no policy, or an approval that
/// still matches). Each line names the command that resolves it; the
/// code says which of the three situations it is.
pub fn advisory(repo: &Path) -> Option<crate::json_out::Warning> {
    const FIX: &str = "a human reviews it and runs `canon policy approve --approver <who>`";
    let warning = |code: &str, message: String| Some(crate::json_out::Warning::new(code, message));
    match approval_state(repo) {
        ApprovalState::NoPolicy | ApprovalState::Approved(_) => None,
        ApprovalState::Unapproved => {
            let record = if crate::served::served() {
                String::new()
            } else {
                format!(" ({})", paths::POLICY_APPROVAL_FILE)
            };
            warning(
                "POLICY_NOT_APPROVED",
                format!(
                    "policy not approved: {} has no approval record{record}; {FIX}",
                    crate::served::or(paths::POLICY_FILE, "the policy")
                ),
            )
        }
        ApprovalState::Changed {
            approval,
            current_digest,
        } => warning(
            "POLICY_CHANGED_SINCE_APPROVAL",
            format!(
                "policy changed since approval: {} is {}, but `{}` approved {} at {}; {FIX}",
                crate::served::or(paths::POLICY_FILE, "the policy"),
                current_digest.as_deref().unwrap_or(GONE),
                approval.approved_by,
                approval.policy_digest,
                approval.approved_at
            ),
        ),
        ApprovalState::Unreadable { detail } => warning(
            "POLICY_APPROVAL_UNREADABLE",
            format!(
                "policy approval unreadable: {} ({detail}); {}",
                crate::served::or(paths::POLICY_APPROVAL_FILE, "the approval record"),
                unreadable_hint(&detail, "canon status")
            ),
        ),
    }
}

/// Why an approval fails closed (module doc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// The policy's bytes differ from the approved digest.
    Changed,
    /// The approval file cannot be read.
    Unreadable,
}

impl Closed {
    /// The words the gate's violation line starts with.
    pub fn label(self) -> &'static str {
        match self {
            Closed::Changed => "policy changed since approval",
            Closed::Unreadable => "policy approval unreadable",
        }
    }
}

/// The fail-closed reading of the approval (module doc): why, and a
/// one-line message, for a policy that changed since its approval or whose
/// approval cannot be read; `None` for no policy, an approved policy, and a
/// never-approved one (advisory only).
pub fn closed_failure(repo: &Path) -> Option<(Closed, String)> {
    match approval_state(repo) {
        ApprovalState::Changed {
            approval,
            current_digest,
        } => Some((
            Closed::Changed,
            format!(
                "{} is {}, but `{}` approved {} at {}; the gate grades the work against the policy in force, so a policy that is not the approved one fails closed (--override-reason does not waive it)",
                paths::POLICY_FILE,
                current_digest.as_deref().unwrap_or(GONE),
                approval.approved_by,
                approval.policy_digest,
                approval.approved_at
            ),
        )),
        ApprovalState::Unreadable { detail } => Some((
            Closed::Unreadable,
            format!(
                "{} cannot be read ({detail}), so the policy in force cannot be checked against its approval; the gate fails closed (--override-reason does not waive it)",
                paths::POLICY_APPROVAL_FILE
            ),
        )),
        ApprovalState::NoPolicy | ApprovalState::Approved(_) | ApprovalState::Unapproved => None,
    }
}

/// What resolves [`closed_failure`]: the human re-approves, or the approved
/// bytes come back.
pub fn reapprove_hint() -> String {
    format!(
        "the human re-approves the policy in force with `canon policy approve --approver <human> --note \"<words>\"`, or restore the approved {}{}",
        crate::served::or(
            ".canon/policy.yaml (and .canon/policy.approval.json) from git",
            "policy"
        ),
        crate::served::within(canon_model::paths::POLICY_FILE)
    )
}

/// What resolves an approval file that does not read, by why it does not, naming the command to run again. A file the
/// system refuses or fails to read may still hold a human's approval, so only a corrupt one is worth approving again.
pub(crate) fn unreadable_hint(detail: &str, command: &str) -> String {
    if crate::served::served() {
        return format!(
            "whoever runs the server repairs the approval record, or a person approves the policy again with `canon policy approve --approver <human> --note \"<words>\"`, then run `{command}` again"
        );
    }
    let file = paths::POLICY_APPROVAL_FILE;
    match crate::read_cause::policy_approval_code_of_text(detail) {
        "POLICY_APPROVAL_DENIED" => {
            format!("give this user read permission on {file} again, then run `{command}` again")
        }
        "POLICY_APPROVAL_UNAVAILABLE" => format!(
            "the system failed the read of {file} in a way a repeat can pass: wait a moment, then run `{command}` again"
        ),
        _ => format!(
            "restore {file} from git, or have a person run `canon policy approve --approver <human> --note \"<words>\"`, then run `{command}` again"
        ),
    }
}

/// The refusal of `command` on an approval file that does not read, the same for every command that writes on the strength of
/// the approval: the code by cause, a message naming the file, and no `field`, because the file is no part of the call's
/// input (ATIP-0002 1.1).
pub(crate) fn unreadable_refusal(detail: &str, command: &str) -> crate::cli_error::CliError {
    crate::cli_error::failed(
        crate::read_cause::policy_approval_code_of_text(detail),
        format!(
            "{} does not read, so `{command}` cannot tell whether it covers the policy in force and writes nothing: {detail}",
            paths::POLICY_APPROVAL_FILE
        ),
    )
    .hint(atip::Hint::text(unreadable_hint(detail, command)))
}

/// What resolves a failed-closed approval, for `command`.
pub(crate) fn closed_hint(repo: &Path, closed: Closed, command: &str) -> String {
    match (closed, approval_state(repo)) {
        (Closed::Unreadable, ApprovalState::Unreadable { detail }) => {
            unreadable_hint(&detail, command)
        }
        _ => reapprove_hint(),
    }
}

/// [`closed_failure`] as the violation `canon gate check` reports.
pub fn violation(repo: &Path) -> Option<canon_gate::Violation> {
    let (closed, detail) = closed_failure(repo)?;
    Some(canon_gate::Violation::new(
        canon_gate::FailureClass::UnreviewedPromotion,
        "policy",
        format!(
            "{}: {detail}; {}",
            closed.label(),
            closed_hint(repo, closed, "canon gate check")
        ),
    ))
}

/// `canon policy get`: the policy's digest, what its approval says, and every lint rule.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyShowReport<'a> {
    pub policy: &'a str,
    /// Digest of the policy file's current bytes; `null` without a readable policy.
    pub policy_digest: Option<&'a str>,
    pub approval: &'a str,
    /// `none`, `approved`, `unapproved`, `changed` or `unreadable`.
    pub state: &'a str,
    pub approved_by: Option<&'a str>,
    pub approved_at: Option<&'a str>,
    /// The digest the approval covers; differs from `policyDigest` when `state` is `changed`.
    pub approved_digest: Option<&'a str>,
    pub note: Option<&'a str>,
    /// Set when an agent recorded the approval for the human.
    pub relay: Option<&'a ApprovalRelay>,
    /// Why the approval is unreadable.
    pub detail: Option<&'a str>,
    /// Every lint rule with its level and options, those the policy does not write included, and since when it is so.
    pub rules: Vec<crate::lint_view::RuleLine>,
    /// What is wrong with the `lint` section. The rule of a wrong entry is in `rules` at its default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lint_problems: Vec<String>,
}

impl crate::reports::Report for PolicyShowReport<'_> {}

/// `canon policy approve`: the approval just recorded.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyApproveReport<'a> {
    pub policy: &'a str,
    pub policy_digest: &'a str,
    pub approved_by: &'a str,
    pub approved_at: &'a str,
    pub approval: &'a str,
    /// Set when an agent recorded the approval for the human.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<&'a ApprovalRelay>,
    /// The policy approved before could not be found, so its lint rules count as turned on by this approval: they judge no
    /// record written before it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub history_lost: bool,
}

impl crate::reports::Report for PolicyApproveReport<'_> {}

/// `canon policy get [--json]`: the read-back for `canon policy approve`.
/// Exits `0` whatever the state is: it reports, the gate decides.
pub fn run_show(repo: &Path, json: bool) -> u8 {
    let repo = resolve_repo_root(repo);
    let state = approval_state(&repo);
    let current = fs::read(repo.join(paths::POLICY_FILE))
        .ok()
        .map(|bytes| policy_digest(&bytes));
    let (name, approval, detail) = match &state {
        ApprovalState::NoPolicy => ("none", None, None),
        ApprovalState::Approved(a) => ("approved", Some(a), None),
        ApprovalState::Unapproved => ("unapproved", None, None),
        ApprovalState::Changed { approval, .. } => ("changed", Some(approval), None),
        ApprovalState::Unreadable { detail } => ("unreadable", None, Some(detail.as_str())),
    };
    let lint =
        canon_gate::PolicyResolution::resolve(&repo, &canon_policy::SchemaRegistry::load()).lint;
    let rules = crate::lint_view::rules(&lint);
    let lint_problems: Vec<String> = lint.problems().iter().map(problem_text).collect();
    if json {
        let data = PolicyShowReport {
            policy: paths::POLICY_FILE,
            policy_digest: current.as_deref(),
            approval: paths::POLICY_APPROVAL_FILE,
            state: name,
            approved_by: approval.map(|a| a.approved_by.as_str()),
            approved_at: approval.map(|a| a.approved_at.as_str()),
            approved_digest: approval.map(|a| a.policy_digest.as_str()),
            note: approval.and_then(|a| a.note.as_deref()),
            relay: approval.and_then(|a| a.relay.as_ref()),
            detail,
            rules,
            lint_problems,
        };
        crate::json_out::data("policy get", &data);
        return 0;
    }
    println!("policy: {}", paths::POLICY_FILE);
    println!("digest: {}", current.as_deref().unwrap_or("-"));
    println!(
        "approval: {name}{}",
        detail.map_or_default(|d| format!(" ({d})"))
    );
    if let Some(a) = approval {
        println!("approved by: {}", a.approved_by);
        println!("approved at: {}", a.approved_at);
        println!("approved digest: {}", a.policy_digest);
        if let Some(note) = &a.note {
            println!("note: {note}");
        }
        if let Some(relay) = &a.relay {
            println!("{}", crate::relay::describe(relay));
        }
    }
    if let Some((closed, _)) = closed_failure(&repo) {
        println!(
            "gate: fails closed ({}); {}",
            closed.label(),
            closed_hint(&repo, closed, "canon policy get")
        );
    }
    for problem in &lint_problems {
        println!("gate: fails on the entry {problem}");
    }
    print!("{}", crate::lint_view::text(&rules));
    0
}

/// The recorded approval when it already covers the policy's current bytes
/// and says what a repeat of `by` with `note` and `quoted_from` would record, up to its time.
pub fn matching_approval(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
) -> Option<PolicyApproval> {
    matching_approval_with_quote(repo, by, note, relay, None)
}

pub fn matching_approval_with_quote(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
) -> Option<PolicyApproval> {
    let on_behalf_of = relay.map(|_| by.to_string());
    match approval_state(repo) {
        ApprovalState::Approved(approval)
            if approval.approved_by == by
                && approval.note.as_deref() == note
                && approval.relay.as_ref() == relay
                && approval.on_behalf_of == on_behalf_of
                && approval.quoted_from.as_ref() == quoted_from =>
        {
            Some(approval)
        }
        _ => None,
    }
}

/// Why a policy approval could not be recorded.
#[derive(Debug, thiserror::Error)]
pub enum PolicyApprovalError {
    /// `--approver` is blank.
    #[error("--approver must name who approved the policy")]
    BlankApprover,
    /// The repo has no policy file.
    #[error("{} does not exist, so there is no policy to approve; {}", path.display(), crate::served::place("`canon init` writes a starter policy", canon_model::paths::POLICY_FILE))]
    NoPolicy { path: PathBuf },
    /// The policy file exists but cannot be read.
    #[error("cannot read {}: {source}", path.display())]
    ReadPolicy {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The `lint` section has a wrong entry, or a key it replaced is left.
    #[error("the lint rules of {} cannot be approved: {}", paths::POLICY_FILE, problems_text(.0))]
    Lint(Vec<LintProblem>),
    /// The approval record cannot be written.
    #[error("cannot write {}: {source}", path.display())]
    WriteApproval {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Writes the policy approval record for `by` under an already-resolved
/// repo root. `Err` carries the refusal (no policy to approve, an
/// empty `by`, or a read/write failure). Shared by `canon policy approve`
/// and `canon briefs approve`, which records both in one call.
pub fn record(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
) -> Result<PolicyApproval, PolicyApprovalError> {
    record_with_quote(repo, by, note, relay, None)
}

pub fn record_with_quote(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
) -> Result<PolicyApproval, PolicyApprovalError> {
    record_at_with_quote(
        repo,
        by,
        note,
        &Utc::now().to_rfc3339_opts(SecondsFormat::AutoSi, true),
        relay,
        quoted_from,
    )
}

/// [`record`] at `approved_at` (an RFC 3339 time): `canon briefs
/// approve` writes the brief and the policy approval with one time.
pub fn record_at(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    approved_at: &str,
    relay: Option<&ApprovalRelay>,
) -> Result<PolicyApproval, PolicyApprovalError> {
    record_at_with_quote(repo, by, note, approved_at, relay, None)
}

/// What an approval says beside the policy it covers: who gave it, in which words, and the operation that writes it.
#[derive(Debug, Clone, Copy)]
pub struct ApprovalCall<'a> {
    pub by: &'a str,
    pub note: Option<&'a str>,
    /// RFC 3339.
    pub approved_at: &'a str,
    pub relay: Option<&'a ApprovalRelay>,
    pub quoted_from: Option<&'a canon_model::QuotedFrom>,
    pub operation_id: &'a str,
    pub idempotency_key: Option<&'a str>,
}

/// What the rules of the approved policy are compared with, to tell since when each one holds.
#[derive(Debug, Clone, Copy)]
pub enum Start<'a> {
    /// The policy approved last: a rule that differs from it holds from this approval on.
    LastApproval,
    /// The policy text `from`, of which the approved one is the migration. A rule that was in it held from the beginning,
    /// approved or not; where a policy was approved and edited since, a rule the edit changed holds from this approval on.
    Migration { from: &'a str },
}

/// An approval of the policy that is ready to be written.
#[derive(Debug)]
pub struct PlannedApproval {
    pub approval: PolicyApproval,
    pub target: crate::op_journal::OpTarget,
    pub event: PreservationEvent,
    /// See [`PolicyApproveReport::history_lost`].
    pub history_lost: bool,
}

/// [`plan_approval_of`] the policy file under `repo` against the policy approved last (shared by `policy approve` and
/// `briefs approve` co-approval on the unified `op_journal`, 0.58b F4/F6).
pub fn plan_policy_approval_target(
    repo: &Path,
    call: &ApprovalCall<'_>,
) -> Result<PlannedApproval, PolicyApprovalError> {
    // Before the policy is read: a blank approver is the caller's to fix, whatever the policy is.
    if call.by.trim().is_empty() {
        return Err(PolicyApprovalError::BlankApprover);
    }
    let policy_path = repo.join(paths::POLICY_FILE);
    let policy = match canon_store::eio::read(&policy_path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(PolicyApprovalError::NoPolicy { path: policy_path });
        }
        Err(source) => {
            return Err(PolicyApprovalError::ReadPolicy {
                path: policy_path,
                source,
            });
        }
    };
    plan_approval_of(repo, &policy, Start::LastApproval, call)
}

/// Build the `PolicyApproval` record of the policy `policy`, its durable `OpTarget::File` and the `policy assignment`
/// `PreservationEvent`, without writing anything. The policy need not be on disk yet, so a migration can write it and its
/// approval in one operation.
pub fn plan_approval_of(
    repo: &Path,
    policy: &[u8],
    start: Start<'_>,
    call: &ApprovalCall<'_>,
) -> Result<PlannedApproval, PolicyApprovalError> {
    let &ApprovalCall {
        by,
        note,
        approved_at,
        relay,
        quoted_from,
        operation_id,
        idempotency_key,
    } = call;
    if by.trim().is_empty() {
        return Err(PolicyApprovalError::BlankApprover);
    }
    let at_dt = chrono::DateTime::parse_from_rfc3339(approved_at)
        .map_or_else(|_| Utc::now(), |dt| dt.with_timezone(&Utc));
    let next = history_after(repo, policy, start, at_dt)?;
    let digest = policy_digest(policy);
    let on_behalf_of = relay.map(|_| by.to_string());
    let approval = PolicyApproval {
        format: Some(2),
        policy_digest: digest.clone(),
        approved_by: by.to_string(),
        approved_at: approved_at.to_string(),
        meaning: Some(canon_model::ApprovalMeaning::Approval),
        note: note.map(str::to_string),
        relay: relay.cloned(),
        on_behalf_of: on_behalf_of.clone(),
        quoted_from: quoted_from.cloned(),
        operation_id: Some(operation_id.to_string()),
        history: next.steps,
    };
    let mut body =
        serde_json::to_string_pretty(&approval).expect("a PolicyApproval always serializes");
    body.push('\n');
    let target =
        crate::op_journal::OpTarget::file(repo, paths::POLICY_APPROVAL_FILE, body.as_bytes())
            .map_err(|source| PolicyApprovalError::WriteApproval {
                path: repo.join(paths::POLICY_APPROVAL_FILE),
                source,
            })?;
    let actor = match relay {
        Some(r) => RoleId::parse(r.role.clone()).map_or_else(
            |_| Actor::new_unattributed(&r.actor),
            |role| Actor::new(&r.actor, role),
        ),
        None => Actor::new(by, RoleId::parse("human").expect("human role")),
    };
    let relay_source = quoted_from.map(|q| q.source.as_str());
    let authority = crate::authority::for_decision(relay_source);
    let mut ev_env = Envelope::current(RecordKind::PreservationEvent, at_dt, actor);
    ev_env.authority = Some(authority);
    let mut event = PreservationEvent::new(
        ev_env,
        PreservationEventType::PolicyAssignment,
        PreservationOutcome::Success,
        format!(
            "approved policy `{}` ({digest}) by `{by}`",
            paths::POLICY_FILE
        ),
        vec![PreservationObject {
            r#ref: paths::POLICY_FILE.to_string(),
            digest,
        }],
        operation_id.to_string(),
    );
    event.idempotency_key = idempotency_key.map(str::to_string);
    event.on_behalf_of = on_behalf_of;
    event.quoted_from = quoted_from.cloned();
    Ok(PlannedApproval {
        approval,
        target,
        event,
        history_lost: next.lost,
    })
}

/// The history the approval of `policy` at `at` keeps.
fn history_after(
    repo: &Path,
    policy: &[u8],
    start: Start<'_>,
    at: chrono::DateTime<Utc>,
) -> Result<canon_gate::lint::NextHistory, PolicyApprovalError> {
    let state = approval_state(repo);
    let approved_text = |digest: &str| crate::code_scopes::approved_bytes(repo, digest);
    // The text the last approval covers: on disk while the policy did not change since, else in git.
    let text = match (&state, start) {
        (ApprovalState::Approved(_), Start::LastApproval) => {
            canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE)).ok()
        }
        (ApprovalState::Changed { approval, .. }, _) if approval.history.is_none() => {
            approved_text(&approval.policy_digest)
        }
        _ => None,
    };
    let before = match (&state, start) {
        (
            ApprovalState::Approved(PolicyApproval {
                history: Some(steps),
                ..
            })
            | ApprovalState::Changed {
                approval:
                    PolicyApproval {
                        history: Some(steps),
                        ..
                    },
                ..
            },
            _,
        ) => Before::History(steps),
        // The policy on disk was edited since its approval and the approved text is nowhere: the edit is not taken for
        // what was approved.
        (ApprovalState::Changed { .. }, Start::Migration { .. }) if text.is_none() => Before::Lost,
        (_, Start::Migration { from }) => Before::Text(text.as_deref().unwrap_or(from)),
        (ApprovalState::NoPolicy | ApprovalState::Unapproved, Start::LastApproval) => Before::Never,
        (_, Start::LastApproval) => text.as_deref().map_or(Before::Lost, Before::Text),
    };
    next_history(&String::from_utf8_lossy(policy), before, at).map_err(PolicyApprovalError::Lint)
}

pub fn record_at_with_quote(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    approved_at: &str,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
) -> Result<PolicyApproval, PolicyApprovalError> {
    record_at_with_options(repo, by, note, approved_at, relay, quoted_from, None)
        .map(|recorded| recorded.approval)
}

/// An approval that is on record.
#[derive(Debug)]
pub struct Recorded {
    pub approval: PolicyApproval,
    /// See [`PolicyApproveReport::history_lost`].
    pub history_lost: bool,
}

pub fn record_at_with_options(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    approved_at: &str,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
    idempotency_key: Option<&str>,
) -> Result<Recorded, PolicyApprovalError> {
    let on_behalf_of = relay.map(|_| by.to_string());
    // Approving what is approved already, by the same approver in the same words and provenance, writes nothing.
    if let ApprovalState::Approved(existing) = approval_state(repo)
        && existing.approved_by == by
        && existing.note.as_deref() == note
        && existing.relay.as_ref() == relay
        && existing.on_behalf_of == on_behalf_of
        && existing.quoted_from.as_ref() == quoted_from
    {
        return Ok(Recorded {
            approval: existing,
            history_lost: false,
        });
    }
    let op_id = crate::op_journal::new_operation_id();
    let planned = plan_policy_approval_target(
        repo,
        &ApprovalCall {
            by,
            note,
            approved_at,
            relay,
            quoted_from,
            operation_id: &op_id,
            idempotency_key,
        },
    )?;
    let journal = crate::op_journal::OpJournal::new(
        op_id,
        "policy approve",
        idempotency_key.map(str::to_string),
        vec![planned.target],
        Some(&planned.event),
    )
    .map_err(|err| PolicyApprovalError::WriteApproval {
        path: repo.join(paths::POLICY_APPROVAL_FILE),
        source: std::io::Error::other(err.to_string()),
    })?;
    crate::op_journal::execute_op(repo, &journal).map_err(|err| {
        PolicyApprovalError::WriteApproval {
            path: repo.join(paths::POLICY_APPROVAL_FILE),
            source: std::io::Error::other(err.to_string()),
        }
    })?;
    Ok(Recorded {
        approval: planned.approval,
        history_lost: planned.history_lost,
    })
}

/// `canon policy approve`. Returns the process exit code: `0` written,
/// `2` refused (no policy to approve, an empty `--approver`, or an approval
/// file that cannot be written), `1` when the write of the approval failed.
pub fn run_approve(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
    json: bool,
) -> u8 {
    run_approve_with_options(repo, by, note, relay, None, None, json)
}

pub fn run_approve_with_quote(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
    json: bool,
) -> u8 {
    run_approve_with_options(repo, by, note, relay, quoted_from, None, json)
}

pub fn run_approve_with_options(
    repo: &Path,
    by: &str,
    note: Option<&str>,
    relay: Option<&ApprovalRelay>,
    quoted_from: Option<&canon_model::QuotedFrom>,
    idempotency_key: Option<&str>,
    json: bool,
) -> u8 {
    let repo = resolve_repo_root(repo);
    if let Err(err) = crate::op_journal::reconcile_ops(&repo) {
        return err.into_cli_error().emit("canon policy approve", json);
    }
    if let Some(key) = idempotency_key
        && crate::op_journal::find_by_idempotency_key(&repo, key).is_some()
        && let ApprovalState::Approved(approval) = approval_state(&repo)
    {
        crate::json_out::mark_unchanged();
        crate::say!(
            json,
            "canon policy approve: {} ({}) already recorded under idempotency key `{key}` — unchanged; nothing written",
            crate::served::or(paths::POLICY_FILE, "the policy"),
            approval.policy_digest
        );
        let data = PolicyApproveReport {
            policy: paths::POLICY_FILE,
            policy_digest: &approval.policy_digest,
            approved_by: &approval.approved_by,
            approved_at: &approval.approved_at,
            approval: paths::POLICY_APPROVAL_FILE,
            relay: approval.relay.as_ref(),
            history_lost: false,
        };
        crate::next::finish(
            &repo,
            "policy approve",
            &crate::next::Scope::Repo,
            false,
            json,
            &data,
        );
        return 0;
    }
    let existing = matching_approval_with_quote(&repo, by, note, relay, quoted_from);
    let unchanged = existing.is_some();
    if unchanged
        && let Ok(text) = canon_store::eio::read_to_string(repo.join(paths::POLICY_FILE))
        && let Err(refusal) = require_sound_lint(&text)
    {
        return refusal.emit("canon policy approve", json);
    }
    if !unchanged && !by.trim().is_empty() && repo.join(paths::POLICY_FILE).is_file() {
        if let Err(refusal) = require_valid_policy(&repo) {
            return refusal.emit("canon policy approve", json);
        }
        if let Some(code) = crate::write_mode::refuse_unwritable(
            &[&repo.join(paths::POLICY_APPROVAL_FILE)],
            "canon policy approve",
            json,
        ) {
            return code;
        }
    }
    match existing.map_or_else(
        || {
            record_at_with_options(
                &repo,
                by,
                note,
                &Utc::now().to_rfc3339_opts(SecondsFormat::AutoSi, true),
                relay,
                quoted_from,
                idempotency_key,
            )
        },
        |approval| {
            Ok(Recorded {
                approval,
                history_lost: false,
            })
        },
    ) {
        Ok(Recorded {
            approval,
            history_lost,
        }) => {
            if unchanged {
                crate::json_out::mark_unchanged();
                crate::say!(
                    json,
                    "canon policy approve: {} ({}) already approved by `{}` — unchanged; nothing written",
                    crate::served::or(paths::POLICY_FILE, "the policy"),
                    approval.policy_digest,
                    approval.approved_by
                );
            } else {
                let wrote = if crate::served::served() {
                    String::new()
                } else {
                    format!(" — wrote {}", paths::POLICY_APPROVAL_FILE)
                };
                crate::say!(
                    json,
                    "canon policy approve: {} ({}) approved by `{}`{wrote} — {}",
                    crate::served::or(paths::POLICY_FILE, "the policy"),
                    approval.policy_digest,
                    approval.approved_by,
                    crate::write_mode::DIRECT
                );
            }
            if history_lost {
                crate::say!(
                    json,
                    "the policy approved before is not in git or does not read, so its lint rules count as turned on now: they judge no record written before this approval"
                );
            }
            let data = PolicyApproveReport {
                policy: paths::POLICY_FILE,
                policy_digest: &approval.policy_digest,
                approved_by: &approval.approved_by,
                approved_at: &approval.approved_at,
                approval: paths::POLICY_APPROVAL_FILE,
                relay: approval.relay.as_ref(),
                history_lost,
            };
            crate::next::finish(
                &repo,
                "policy approve",
                &crate::next::Scope::Repo,
                false,
                json,
                &data,
            );
            0
        }
        Err(e) => {
            let code = match &e {
                PolicyApprovalError::Lint(_) => "CONFIG_INVALID",
                PolicyApprovalError::WriteApproval { .. } => "POLICY_APPROVAL_FAILED",
                PolicyApprovalError::NoPolicy { .. } => "POLICY_REQUIRED",
                PolicyApprovalError::ReadPolicy { source, .. } => {
                    crate::read_cause::policy_code(source)
                }
                PolicyApprovalError::BlankApprover => "APPROVAL_INVALID",
            };
            let refusal = crate::cli_error::refused(code, e.to_string()).hint(atip::Hint::text(crate::served::or("with no policy, `canon init` writes a starter one; otherwise check that .canon/policy.yaml is readable and writable, then run `canon policy approve --approver <name>` again", "with no policy, save one with `canon texts put .canon~policy.yaml --content <text> --expected none`, then run `canon policy approve --approver <name>` again")));
            let refusal = if matches!(e, PolicyApprovalError::BlankApprover) {
                refusal.field("/approver")
            } else {
                refusal
            };
            refusal.emit("canon policy approve", json)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_approval_refusals_are_errors_and_keep_their_cause() {
        let dir = tempfile::tempdir().unwrap();
        record(dir.path(), " ", None, None).unwrap_err();
        record(dir.path(), "me", None, None).unwrap_err();
        let unreadable = tempfile::tempdir().unwrap();
        fs::create_dir_all(unreadable.path().join(paths::POLICY_FILE)).unwrap();
        let read = record(unreadable.path(), "me", None, None).unwrap_err();
        assert!(std::error::Error::source(&read).is_some());
    }

    fn repo_with_policy(policy: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(paths::CANON_DIR)).unwrap();
        fs::write(dir.path().join(paths::POLICY_FILE), policy).unwrap();
        dir
    }

    #[test]
    fn approval_tracks_the_policy_bytes() {
        let dir = repo_with_policy("lint: {}\n");
        assert_eq!(approval_state(dir.path()), ApprovalState::Unapproved);
        assert_eq!(
            run_approve(dir.path(), "alice", Some("first look"), None, false),
            0
        );
        assert!(
            matches!(&approval_state(dir.path()), ApprovalState::Approved(a) if a.approved_by == "alice" && a.note.as_deref() == Some("first look"))
        );
        assert_eq!(advisory(dir.path()), None);

        fs::write(
            dir.path().join(paths::POLICY_FILE),
            "lint: { rules: { review-missing: error } }\n",
        )
        .unwrap();
        assert!(matches!(
            approval_state(dir.path()),
            ApprovalState::Changed { .. }
        ));
        assert!(
            advisory(dir.path())
                .is_some_and(|warning| warning.code == "POLICY_CHANGED_SINCE_APPROVAL")
        );
    }

    #[test]
    fn no_policy_is_refused_and_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(run_approve(dir.path(), "alice", None, None, false), 2);
        assert!(!dir.path().join(paths::POLICY_APPROVAL_FILE).exists());
        assert_eq!(advisory(dir.path()), None);
    }

    #[test]
    fn an_unknown_key_reads_as_unreadable() {
        let dir = repo_with_policy("x: 1\n");
        fs::write(
            dir.path().join(paths::POLICY_APPROVAL_FILE),
            r#"{"policy_digest":"sha256:00","approved_by":"a","approved_at":"t","note":null,"extra":1}"#,
        )
        .unwrap();
        assert!(matches!(
            approval_state(dir.path()),
            ApprovalState::Unreadable { .. }
        ));
    }

    /// The approval of a policy that is not written yet: what the text it replaces asked holds from the beginning, and what an
    /// unapproved edit of that text changed holds from now.
    #[test]
    fn the_approval_of_a_migrated_policy_compares_with_the_text_it_replaces() {
        let new = b"lint: { rules: { review-missing: error, test-missing: error } }\n";
        let from = "spec_coverage: { require_review: { block_on_findings: false } }\ntest_targets: { mode: require }\n";
        let dir = repo_with_policy(from);
        let at = "2027-01-01T00:00:00Z";
        let call = ApprovalCall {
            by: "owner",
            note: None,
            approved_at: at,
            relay: None,
            quoted_from: None,
            operation_id: "op",
            idempotency_key: None,
        };
        let steps = |start| {
            let planned = plan_approval_of(dir.path(), new, start, &call).unwrap();
            assert_eq!(planned.approval.policy_digest, policy_digest(new));
            let steps = planned.approval.history.unwrap();
            steps
                .into_iter()
                .map(|step| (step.at, step.rules.into_keys().collect::<Vec<_>>()))
                .collect::<Vec<_>>()
        };
        let both = ["review-missing", "test-missing"]
            .map(str::to_string)
            .to_vec();
        let beginning = "1970-01-01T00:00:00Z".to_string();
        let migration = Start::Migration { from };
        assert_eq!(steps(migration), [(beginning.clone(), both.clone())]);
        assert_eq!(steps(Start::LastApproval), [(at.to_string(), both.clone())]);
        // Approved as it is, and approved in a text nobody can find any more.
        let old = serde_json::json!({"policy_digest": policy_digest(from.as_bytes()), "approved_by": "owner", "approved_at": "2026-10-09T00:00:00Z", "note": null});
        fs::write(
            dir.path().join(paths::POLICY_APPROVAL_FILE),
            old.to_string(),
        )
        .unwrap();
        assert_eq!(steps(migration), [(beginning, both.clone())]);
        fs::write(
            dir.path().join(paths::POLICY_FILE),
            format!("{from}# edited\n"),
        )
        .unwrap();
        // The text on disk was edited since and the approved one is nowhere: the edit is not taken for it.
        assert_eq!(steps(migration), [(at.to_string(), both)]);
    }

    /// format.files.06 (F3, failure path): an approval that breaks `policy-approval.schema.json` reads as unreadable,
    /// never as "changed".
    #[test]
    fn format_files_06_an_approval_breaking_its_schema_is_unreadable_not_changed() {
        let dir = repo_with_policy("lint: {}\n");
        let digest = policy_digest(b"lint: {}\n");
        let approval = |digest: &str, at: &str| {
            serde_json::json!({"policy_digest": digest, "approved_by": "alice", "approved_at": at, "note": null})
                .to_string()
        };
        let file = dir.path().join(paths::POLICY_APPROVAL_FILE);
        fs::write(&file, approval(&digest, "2026-12-16T08:00:00Z")).unwrap();
        assert!(matches!(
            approval_state(dir.path()),
            ApprovalState::Approved(_)
        ));
        for broken in [
            approval("sha256:00", "2026-12-16T08:00:00Z"),
            approval(&digest, "yesterday"),
        ] {
            fs::write(&file, broken).unwrap();
            assert!(matches!(
                approval_state(dir.path()),
                ApprovalState::Unreadable { .. }
            ));
            assert!(
                advisory(dir.path())
                    .is_some_and(|warning| warning.code == "POLICY_APPROVAL_UNREADABLE")
            );
        }
    }

    /// format.files.10 (F5, failure path): `canon policy approve` accepts every starter policy and this repository's,
    /// and refuses a policy that breaks `policy-yaml.schema.json` with `POLICY_INVALID`, writing nothing.
    #[test]
    fn format_files_10_policy_approve_validates_the_policy_against_its_schema() {
        use crate::policy_level::{PolicyLevel, starter_policy};
        let own = fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../.canon/policy.yaml"
        ))
        .unwrap();
        let own = crate::migrate_lint::tests::moved_text(&own).unwrap();
        let levels = [
            PolicyLevel::Light,
            PolicyLevel::Standard,
            PolicyLevel::Strict,
        ];
        for policy in levels.into_iter().map(starter_policy).chain([own]) {
            let dir = repo_with_policy(&policy);
            assert_eq!(run_approve(dir.path(), "alice", None, None, false), 0);
            assert!(dir.path().join(paths::POLICY_APPROVAL_FILE).is_file());
        }
        let dir = repo_with_policy("trust_required: [human]\n");
        let refusal = require_valid_policy(dir.path()).unwrap_err();
        assert_eq!(refusal.code(), "POLICY_INVALID");
        assert_eq!(run_approve(dir.path(), "alice", None, None, false), 2);
        assert!(!dir.path().join(paths::POLICY_APPROVAL_FILE).exists());
    }
}
