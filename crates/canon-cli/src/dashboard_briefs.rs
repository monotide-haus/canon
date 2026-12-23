//! The briefs page's two endpoints (0.25 D3, #103): the list of briefs
//! that await the human, and the approval that records the human's answer.
//!
//! `GET /api/briefs` ([`list`]) lists every live change
//! (`.canon/changes/<id>/brief.md`, never the archive) whose brief is not
//! approved: no `Approved:` line, one the brief changed after, or one older
//! than the change's reopening (`canon changes reopen`). A deferred or dropped
//! change is not listed: it needs no approval (0.42). Each
//! entry carries the brief's raw text, the hex of the contract digest of that
//! text (`sha256`), the sections and the findings read from that same text
//! by `canon briefs check`'s own parser ([`crate::brief_check`]), and
//! whether the brief can be approved.
//!
//! `POST /api/briefs/approve` ([`approve`]) calls
//! [`crate::brief_approve::approve`], the function `canon briefs approve`
//! calls, with the digest the page rendered, so the page records exactly
//! what the CLI records and only for the contract the human read: an edit
//! outside it between the load and the answer refuses nothing. The HTTP
//! guards (method, content type, `Host`, `Origin`, body size) sit in
//! [`crate::dashboard`] and run before any of this reads the brief.
//! Approvals are serialized by the caller.

use std::collections::BTreeMap;
use std::path::Path;

use canon_model::{paths, ChangeId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::brief::approval_in;
use crate::brief_approve::split_blockers;
use crate::brief_check::{check_text, parse_sections};
use crate::cli_error::{CliError, CliErrorExt as _};

/// The code for an approval whose brief differs from the page's copy.
pub const CHANGED_SINCE_PAGE_LOAD: &str = "BRIEF_PAGE_STALE";

/// The refusal [`crate::brief_approve::approve`] raises when the brief's
/// contract is not the one the caller showed the human.
pub fn changed_since_page_load(brief: &str) -> CliError {
    crate::cli_error::refused(CHANGED_SINCE_PAGE_LOAD, format!("{brief} changed after this page loaded it, so the answer given here is not about the brief as it is now; nothing was recorded")).hint(atip::Hint::text("reload the page, read the brief as it is now, then approve it again"))
        .field("sha256")
}

/// An HTTP status and the JSON document that answers with it.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Value,
}

impl Reply {
    fn ok(body: Value) -> Self {
        Reply { status: 200, body }
    }

    pub fn error(status: u16, error: &CliError) -> Self {
        Reply {
            status,
            body: error.envelope("briefs"),
        }
    }
}

/// A request the server cannot make sense of: a 400.
pub fn bad_request(message: impl Into<String>) -> Reply {
    Reply::error(400, &crate::cli_error::refused("DASHBOARD_REQUEST_INVALID", message).hint(atip::Hint::text("send a JSON body `{\"changeId\", \"by\", \"note\", \"sha256\"}` (or `briefs` for several) with `Content-Type: application/json`, as the briefs page does")))
}

/// The HTTP status of a refusal from the approval core.
fn status_of(code: &str) -> u16 {
    match code {
        "APPROVAL_INVALID" => 400,
        "BRIEF_NOT_FOUND" => 404,
        "BRIEF_INVALID" | CHANGED_SINCE_PAGE_LOAD | "CHANGE_CONFLICT" => 409,
        // A policy approval file that does not read refuses the approval (0.61): the page cannot repair it.
        "POLICY_APPROVAL_CORRUPT" => 409,
        "POLICY_APPROVAL_DENIED" => 403,
        "POLICY_APPROVAL_UNAVAILABLE" => 503,
        // Another canon process holds the repository write lock: the page may ask again.
        "REPO_LOCK_UNAVAILABLE" => 503,
        _ => 500,
    }
}

/// The subjects that adopt each change, by change id.
fn adopting_subjects(ctx: &canon_gate::GateContext) -> BTreeMap<String, Vec<String>> {
    use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
    let mut by_change: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for subject in latest_subjects(ctx) {
        for change in subject_change_ids(ctx, subject) {
            by_change
                .entry(change.as_str().to_string())
                .or_default()
                .push(subject.subject_id.as_str().to_string());
        }
    }
    by_change
}

/// `GET /api/briefs`.
pub fn list(repo: &Path) -> Reply {
    // The server outlives a fetch or a commit, which may bring the text a record of 0.61 read.
    crate::brief_history::forget_histories();
    let registry = canon_policy::SchemaRegistry::load();
    let ledger = canon_gate::GateContext::load(
        canon_gate::GateCtx::from_repo(repo),
        &registry,
        chrono::Utc::now(),
    )
    .ok();
    let subjects = ledger.as_ref().map_or_default(adopting_subjects);
    let mut live: Vec<(ChangeId, std::path::PathBuf)> =
        std::fs::read_dir(repo.join(paths::CHANGES_DIR))
            .map_or_default(|entries| entries.filter_map(Result::ok).collect::<Vec<_>>())
            .into_iter()
            .filter(|e| e.file_name() != "archive" && e.path().join("brief.md").is_file())
            .filter_map(|e| {
                Some((
                    ChangeId::parse(e.file_name().to_str()?).ok()?,
                    e.path().join("brief.md"),
                ))
            })
            .collect();
    live.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));

    let states = crate::change_state::local_states(repo);
    let mut briefs = Vec::new();
    let mut relayed = Vec::new();
    let mut delegated = Vec::new();
    let mut unreadable = Vec::new();
    for (change, path) in live {
        // A closed change needs no approval, and the page would be offering one the approval core refuses.
        if crate::change_state::closed_refusal(&states, &change).is_some() {
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                unreadable.push(UnreadableBrief {
                    change_id: change.as_str().to_string(),
                    message: format!("cannot read the brief: {e}"),
                });
                continue;
            }
        };
        let Ok(text) = String::from_utf8(bytes) else {
            unreadable.push(UnreadableBrief {
                change_id: change.as_str().to_string(),
                message: "the brief is not UTF-8 text".to_string(),
            });
            continue;
        };
        let approval = approval_in(repo, &states, &change, &text);
        let line = match &approval {
            crate::brief::Approval::Bound { line }
            | crate::brief::Approval::Unbound { line }
            | crate::brief::Approval::Carried { line, .. }
            | crate::brief::Approval::Changed { line, .. }
            | crate::brief::Approval::Reopened { line, .. } => Some(line.as_str()),
            crate::brief::Approval::Missing => None,
        };
        let head = crate::change_state::approved_head(&states, &change);
        let relay = match head.as_ref() {
            Some(h) => h.relay.clone(),
            None => line.and_then(crate::relay::parse_marker),
        };
        let delegation = match head.as_ref() {
            Some(h) => crate::brief::delegation_from_record(h, line),
            None => line.and_then(crate::delegation::parse_marker),
        };
        // An approval that holds past an edit waits for nobody, so the page does not ask about it.
        if approval.approved() {
            let brief_path = path
                .strip_prefix(repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            match (relay, delegation, line) {
                (Some(relay), _, Some(line)) => relayed.push(RelayedBrief {
                    change_id: change.as_str().to_string(),
                    brief: brief_path,
                    approval: line.to_string(),
                    relay,
                }),
                (None, Some(delegation), Some(line)) => delegated.push(DelegatedBrief {
                    change_id: change.as_str().to_string(),
                    brief: brief_path,
                    approval: line.to_string(),
                    delegation,
                }),
                _ => {}
            }
            continue;
        }
        let checked = match check_text(repo, change.clone(), &path, &text, ledger.as_ref()) {
            Ok(checked) => checked,
            Err(e) => return Reply::error(500, &e),
        };
        let counts = checked.evaluation.counts();
        let (blocking, _) = split_blockers(
            repo,
            &change,
            &checked.evaluation.findings,
            &text,
            ledger.as_ref(),
        );
        let findings: Vec<BriefFinding> = checked
            .evaluation
            .findings
            .iter()
            .map(|f| BriefFinding {
                severity: f.severity,
                rule: f.rule.clone(),
                line: f.line,
                message: f.excerpt.clone(),
                hint: f.hint.clone(),
                section: f.section.clone(),
                blocks_approval: blocking.iter().any(|b| std::ptr::eq(*b, f)),
            })
            .collect();
        let sections = parse_sections(&text);
        let digest = match crate::brief_bind::bind(repo, &text) {
            Ok((digest, _)) => digest,
            Err(e) => return Reply::error(500, &e),
        };
        briefs.push(PendingBrief {
            change_id: change.as_str().to_string(),
            subjects: subjects.get(change.as_str()).cloned().unwrap_or_default(),
            brief: checked.brief,
            sha256: digest
                .strip_prefix("sha256:")
                .unwrap_or(&digest)
                .to_string(),
            language: checked.language.tag,
            language_source: checked.language_source.as_str(),
            language_note: checked.language_note,
            changed_since_approval: matches!(approval, crate::brief::Approval::Changed { .. }),
            previous_relay: relay,
            legacy: checked.evaluation.legacy,
            sections,
            findings,
            counts,
            approvable: blocking.is_empty(),
            text,
        });
    }
    Reply::ok(crate::json_out::envelope(
        "briefs",
        &DashboardBriefsReport {
            briefs,
            relayed,
            delegated,
            unreadable,
        },
    ))
}

/// A brief the page could not read.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnreadableBrief {
    pub change_id: String,
    pub message: String,
}

/// One finding of a pending brief, as the page shows it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefFinding {
    pub severity: crate::brief_check::Severity,
    pub rule: String,
    pub line: usize,
    /// The excerpt the finding points at.
    pub message: String,
    pub hint: String,
    pub section: Option<String>,
    /// Whether this finding stops an approval.
    pub blocks_approval: bool,
}

/// An approved brief whose approval an agent recorded for the human (0.32).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RelayedBrief {
    pub change_id: String,
    /// The brief file, relative to the repo root.
    pub brief: String,
    /// The `Approved:` line's text.
    pub approval: String,
    pub relay: canon_model::ApprovalRelay,
}

/// An approved brief whose approval was given under the policy's delegation (0.46): kept apart from the relayed ones, which carry a human's answer.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DelegatedBrief {
    pub change_id: String,
    /// The brief file, relative to the repo root.
    pub brief: String,
    /// The `Approved:` line's text.
    pub approval: String,
    /// Who delegated, the role and actor that approved, the policy and the plan review.
    pub delegation: crate::delegation::ApprovalDelegation,
}

/// One brief still waiting for the human's answer.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PendingBrief {
    pub change_id: String,
    /// The subjects that adopted the change.
    pub subjects: Vec<String>,
    /// The brief file, relative to the repo root.
    pub brief: String,
    pub text: String,
    /// The hex of the contract digest of `text`, which the approval sends back.
    pub sha256: String,
    pub language: String,
    pub language_source: &'static str,
    pub language_note: Option<String>,
    pub changed_since_approval: bool,
    /// The relay of the approval this brief was edited after (0.32), when an agent recorded it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_relay: Option<canon_model::ApprovalRelay>,
    pub legacy: bool,
    pub sections: Vec<crate::brief_check::BriefSection>,
    pub findings: Vec<BriefFinding>,
    pub counts: crate::brief_check::Counts,
    pub approvable: bool,
}

/// `GET /api/briefs` (`DashboardBriefsReport`).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DashboardBriefsReport {
    pub briefs: Vec<PendingBrief>,
    /// The approved briefs an agent recorded the approval of for the human (0.32), with who relayed it and through which tool.
    pub relayed: Vec<RelayedBrief>,
    /// The approved briefs whose approval was given under the policy's delegation (0.46), apart from the relayed ones.
    pub delegated: Vec<DelegatedBrief>,
    pub unreadable: Vec<UnreadableBrief>,
}

impl crate::json_out::Report for DashboardBriefsReport {}

/// The `POST /api/briefs/approve` body: one name and answer, and either the
/// one brief of the single form (`changeId` + `sha256`) or the `briefs` of
/// the multi form (0.31), each with the `sha256` the list gave for it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApproveRequest {
    change_id: Option<String>,
    sha256: Option<String>,
    briefs: Option<Vec<ApproveBrief>>,
    by: String,
    note: String,
}

/// One brief of a multi-brief approval request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApproveBrief {
    change_id: String,
    sha256: String,
}

fn bad_change_id(id: &str) -> Reply {
    Reply::error(
        400,
        &crate::cli_error::refused(
            "DASHBOARD_REQUEST_INVALID",
            format!("`{id}` is not a change id"),
        )
        .field("changeId")
        .hint(atip::Hint::text("send the changeId the briefs list gave")),
    )
}

fn no_live_brief(ids: &[&str]) -> Reply {
    let named = ids
        .iter()
        .map(|id| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Reply::error(
        404,
        &crate::cli_error::failed(
            "BRIEF_NOT_FOUND",
            format!("no live change {named} has a brief"),
        )
        .hint(atip::Hint::text(
            "reload the page: the change may have been archived or removed",
        )),
    )
}

/// `POST /api/briefs/approve` (the guards have passed): the single form's
/// answer is `canon briefs approve --json`'s document, or its error; the
/// multi form's answer is its several-id document ([`ApprovedMany`]), and a
/// refused brief refuses them all with the first refused id's code and `details` for each.
pub fn approve(repo: &Path, body: &[u8]) -> Reply {
    let request: ApproveRequest = match serde_json::from_slice(body) {
        Ok(request) => request,
        Err(e) => return bad_request(format!("the body is not the approval request: {e}")),
    };
    // The one write the dashboard makes of what a plan reads: the repository write lock, for as long as the approval is written.
    let _hold = match crate::write_lock::hold(repo) {
        Ok(hold) => hold,
        Err(error) => return refused_reply(error),
    };
    // In remote mode the approval is a records write: one commit on the changes' records branch, pushed before the page is
    // answered, and made again when a record of the same change landed first.
    let changes: Vec<ChangeId> = request
        .change_id
        .iter()
        .chain(
            request
                .briefs
                .iter()
                .flatten()
                .map(|brief| &brief.change_id),
        )
        .filter_map(|id| ChangeId::parse(id).ok())
        .collect();
    let approved = crate::remote::write::judged_at(repo, "briefs approve", &changes, || {
        crate::brief_history::forget_histories();
        let reply = match (&request.change_id, &request.sha256, &request.briefs) {
            (Some(id), Some(sha256), None) => approve_one(repo, id, sha256, &request),
            (None, None, Some(briefs)) if !briefs.is_empty() => approve_many(repo, briefs, &request),
            _ => bad_request("the body names either one brief (`changeId` and `sha256`) or `briefs`, a non-empty list of `{changeId, sha256}`"),
        };
        let sends = reply.status == 200;
        (reply, sends)
    });
    match approved {
        Ok((mut reply, landed)) => {
            if let Some(landed) = landed {
                reply.body["meta"]["x-canon"]["remote"] = landed;
            }
            reply
        }
        Err(error) => refused_reply(error),
    }
}

fn approve_one(repo: &Path, id: &str, sha256: &str, request: &ApproveRequest) -> Reply {
    let Ok(change) = ChangeId::parse(id) else {
        return bad_change_id(id);
    };
    if !repo
        .join(paths::CHANGES_DIR)
        .join(change.as_str())
        .join("brief.md")
        .is_file()
    {
        return no_live_brief(&[change.as_str()]);
    }
    match crate::brief_approve::approve(
        repo,
        Some(&change),
        &request.by,
        &request.note,
        Some(sha256),
    ) {
        Ok(approved) => {
            crate::human_err!(
                "canon dashboard: {} approved by `{}` ({})",
                approved.brief,
                approved.approved_by,
                approved.digest
            );
            let after = crate::next::after_with(
                repo,
                &crate::next::Scope::Change(approved.change.clone()),
                false,
                Vec::new(),
            );
            let body = crate::json_out::envelope_with_next(
                "briefs approve",
                &approved,
                &after,
                Value::Null,
            );
            Reply::ok(body)
        }
        Err(e) => refused_reply(e),
    }
}

fn approve_many(repo: &Path, briefs: &[ApproveBrief], request: &ApproveRequest) -> Reply {
    let mut changes: Vec<(ChangeId, &str)> = Vec::new();
    for brief in briefs {
        let Ok(change) = ChangeId::parse(&brief.change_id) else {
            return bad_change_id(&brief.change_id);
        };
        changes.push((change, &brief.sha256));
    }
    let missing: Vec<&str> = changes
        .iter()
        .filter(|(change, _)| {
            !repo
                .join(paths::CHANGES_DIR)
                .join(change.as_str())
                .join("brief.md")
                .is_file()
        })
        .map(|(change, _)| change.as_str())
        .collect();
    if !missing.is_empty() {
        return no_live_brief(&missing);
    }
    let items: Vec<crate::brief_approve::Item<'_>> = changes
        .iter()
        .map(|(change, sha256)| crate::brief_approve::Item {
            change: Some(change),
            expected_sha256: Some(sha256),
        })
        .collect();
    match crate::brief_approve::approve_all(repo, &items, &request.by, &request.note) {
        Ok(many) => {
            for (entry, _) in &many.entries {
                crate::human_err!(
                    "canon dashboard: {} {:?} by `{}`",
                    entry.change,
                    entry.outcome,
                    many.approved_by
                );
            }
            let report = crate::brief_approve::ApprovedMany {
                approved_by: many.approved_by,
                policy_approved: many.policy_approved,
                policy_held: many.policy_held,
                relay: None,
                approvals: many.entries.into_iter().map(|(entry, _)| entry).collect(),
            };
            if let Some(e) = many.failure {
                return Reply {
                    status: 500,
                    body: crate::json_out::failure_value("briefs", &e, Some(&report)),
                };
            }
            let after = crate::next::after_with(repo, &crate::next::Scope::Repo, false, Vec::new());
            Reply::ok(crate::json_out::envelope_with_next(
                "briefs approve",
                &report,
                &after,
                Value::Null,
            ))
        }
        Err(e) => refused_reply(e),
    }
}

/// The reply of a refused approval: the code's status. A call that named several ids carries one `error.details` entry each.
fn refused_reply(e: CliError) -> Reply {
    let status = status_of(e.code());
    let e = match (e.code(), e.reason_name()) {
        // An approval file that does not read keeps its own hint (restore it, or a person approves the policy): reloading the page does not help.
        ("POLICY_APPROVAL_CORRUPT" | "POLICY_APPROVAL_DENIED" | "POLICY_APPROVAL_UNAVAILABLE", _) => e,
        _ if !e.detail_errors().is_empty() => e.hint(atip::Hint::text("nothing was recorded: reload this page to read the briefs named as they are now, clear any blockers (`canon briefs check` lists them), then select and approve again")),
        ("BRIEF_INVALID", Some("BLOCKERS")) => e.hint(atip::Hint::text("nothing was recorded: reload this page to read the briefs as they are now, clear the blockers (`canon briefs check` lists them), then select and approve again")),
        _ => e,
    };
    Reply::error(status, &e)
}
