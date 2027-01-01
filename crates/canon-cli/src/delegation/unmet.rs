//! What a delegated approval still lacks, and the sentence and next call for each.

#[cfg(doc)]
use super::REASONS;
#[cfg(doc)]
use super::check::check;
use crate::cli_error::CliError;
use canon_model::{ChangeId, EditsSinceReview};

/// The condition [`check`] found not met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmet {
    /// One of [`REASONS`].
    pub reason: &'static str,
    /// The input argument, when the condition concerns one.
    pub(crate) field: Option<&'static str>,
    pub message: String,
    /// The plan review the condition read, when it got that far.
    pub review_id: Option<String>,
    /// For `OPEN_BLOCKER`: each open finding as `(<change>_<round>_<seq>, summary)`.
    pub findings: Box<[(String, String)]>,
    /// For `UNATTRIBUTED`: `authors.jsonl` is unreadable or has a corrupt line, which `canon briefs attribute` cannot repair.
    pub corrupt_authors: Option<CorruptAuthors>,
    /// For `UNANSWERED_WORDS`: the brief answers every line, and no plan review has read the answers. For `EDITS_NEED_REVIEW`:
    /// the brief declares its `touches`, so a new plan review is all it waits for. For `OPEN_BLOCKER`: each finding is closed as
    /// fixed, and no plan review has read the fix. For `PERSON_APPROVED`: the approval did not read the `workflow` tag as it is.
    pub unread: bool,
}

/// Why `authors.jsonl` cannot be repaired by `canon briefs attribute`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorruptAuthors {
    /// The 1-based line number that failed to parse.
    BadLine(usize),
    /// Non-NotFound read error (e.g. invalid UTF-8 or directory).
    Unreadable,
}

impl Unmet {
    pub(crate) fn new(
        reason: &'static str,
        field: Option<&'static str>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            reason,
            field,
            message: message.into(),
            review_id: None,
            findings: Box::default(),
            corrupt_authors: None,
            unread: false,
        }
    }

    /// Whether the condition is one of the entry's scope keys (0.53): the brief is outside the entry, which a plan review does not change.
    pub fn is_scope(&self) -> bool {
        self.reason.starts_with("SCOPE_")
    }

    /// The refusal `canon briefs approve --delegated` makes: `DELEGATION_REQUIRED` with the reason, nothing written.
    pub fn error(&self, change: &ChangeId) -> CliError {
        let id = change.as_str();
        let hint = match self.reason {
            "NO_GRANT" => format!("the owner delegates the approval in {} (`delegation:`) and approves the policy with `canon policy approve`; until then a human approves the brief (`canon briefs approve --approver <name> --note <words>`), or you relay their answer", crate::served::place("`.canon/policy.yaml`", canon_model::paths::POLICY_FILE)),
            "PERSON_APPROVED" if self.unread => format!("the person approves again in their own name for the changed `workflow` to count (`canon briefs approve {id} --approver <name> --note <words>`), or put the approved tag back{}", crate::served::in_brief(id)),
            "OPEN_BLOCKER" if self.unread => format!("an independent reviewer reads `canon briefs get {id} --body` and records a new plan review (`canon reviews brief {id} --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`), then run the call again"),
            "PERSON_APPROVED" => format!("go on with the change: the brief is approved. The person may answer again in their own name (`canon briefs approve {id} --approver <name> --note <words>`)"),
            "EDITS_NEED_REVIEW" => format!("an independent reviewer reads `canon briefs get {id} --body` and records a new plan review (`canon reviews brief {id} --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`); a brief without `touches` declares it first{} (a list of `deletion`, `contact`, `hands`, `money`; `[]` for none of them)", crate::served::in_brief(id)),
            "EDITS_UNSHOWN" => format!("read the sections the message names (`canon briefs get {id} --body`), then run the call again with the `--digest` it names. canon does not look for spending or a person's hands in the text: when an edit adds one, or changes what the reviewer agreed to, have an independent reviewer record a new plan review (`canon reviews brief {id}`) instead"),
            "SCOPE_KINDS" => format!("a human approves the brief (`canon briefs approve --approver <name> --note <words>`), or split the change into briefs of the kinds the entry takes, or the owner edits `kinds` of the entry{} and approves the policy again (`canon policy approve`)", crate::served::within(canon_model::paths::POLICY_FILE)),
            "SCOPE_UNDECLARED" => format!("write `touches` in the brief's frontmatter{} (a list of `deletion`, `contact`, `hands`, `money`; `[]` for none of them); `touches` is outside the contract, so a plan review of the brief stands, but one that read no `touches` does not accept the declaration: an independent reviewer records a new plan review. Once the brief has been approved, only a new approval accepts it: a human approves it (`canon briefs approve --approver <name> --note <words>`)", crate::served::in_brief(id)),
            "SCOPE_UNTOUCHED" => "a human approves this brief (`canon briefs approve --approver <name> --note <words>`): it declares something the delegation leaves to a human, or changes the scope a human approved (restoring that text clears it too)".to_string(),
            "SCOPE_WHEN" => format!("a human approves the brief (`canon briefs approve --approver <name> --note <words>`), or the owner edits `when` of the entry{} and approves the policy again (`canon policy approve`)", crate::served::within(canon_model::paths::POLICY_FILE)),
            "POLICY_UNAPPROVED" => "a human reads `delegation:` and runs `canon policy approve --approver <human>`; an entry has no authority while the policy is not the approved one".to_string(),
            "NO_REVIEW" => format!("an independent reviewer reads `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`"),
            "REVIEW_REVISE" => format!("fix the brief{} for each blocker finding (`canon findings list {id}`), close the findings (`canon findings close {id}_<n>_<k> --disposition fixed`), run `canon briefs check {id}`, then an independent reviewer records the next round with `canon reviews brief {id}`; after a fix outside the contract (Materials, a waive, other frontmatter) the verdict still stands, so the reviewer closes the findings and records that round", crate::served::in_brief(id)),
            "UNATTRIBUTED" => format!("the planner who wrote the brief records itself with `canon briefs attribute {id} --actor <planner id> --session <its session>`; a brief edited without it, and a change created before 0.56, has no author record of its text, and recording one does not change the brief or a plan review bound to it"),
            "SAME_ACTOR" => "the plan review must be by another actor than the one approving: have an independent reviewer record it".to_string(),
            "SAME_SESSION" if self.field.is_some() => format!("another session holding the delegated role approves the brief, or an independent reviewer in another session records a new plan review (`canon reviews brief {id}`)"),
            "SAME_SESSION" => format!("an independent reviewer records a new plan review, which records its session: `canon reviews brief {id} --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`"),
            "SELF_APPROVAL" => "another session holding the delegated role approves the brief: the actor and the session that wrote any version of it (`authors.jsonl` of the change) are third parties to the approval, whatever actor id is used".to_string(),
            "REVIEW_ROUND_CAP" => format!("plan reviews passed the policy's round cap (`review-rounds`): have a human approve the brief (`canon briefs approve {id} --approver <name> --note <words>`), or record an escalated plan review/finding with `--escalation <GT-<number>|MEM-<id>|https://…>` naming the human's decision"),
            "UNANSWERED_WORDS" => format!("answer `brief.no-kind` in the brief's frontmatter{}: a `waive` entry (`rule: brief.no-kind`, `section: brief`, `reason`), or add the risk kind in `touches` when the change does that (which leaves the brief to a person); then another session records a new plan review (`canon reviews brief {id}`) and the call runs again. Or a person approves (`canon briefs approve {id} --approver <name> --note <words>`)", crate::served::in_brief(id)),
            "SELF_REVIEW" => format!("an independent reviewer, whose actor and session wrote no version of the brief, reads `canon briefs get {id} --body` and records a new plan review: `canon reviews brief {id} --actor <reviewer id> --session <its session> --round <n> --verdict approve|revise`; a reviewer started as a child process of the author's harness inherits the author's session variables, so its spawner clears them (`env -u {} -u {}`) and the reviewer passes its own --session", crate::authors::HARNESS_SESSION_ENV.join(" -u "), crate::authors::SESSION_ENV),
            _ => format!("fix the brief{} for each open blocker finding (`canon findings list {id}`) and close it (`canon findings close {id}_<n>_<k> --disposition fixed`, or a reviewer closes it as rejected with a reason, `--as reviewer`), then run the call again; with the brief changed, an independent reviewer records a new plan review first", crate::served::in_brief(id)),
        };
        let hint = match self.corrupt_authors {
            Some(CorruptAuthors::Unreadable) => crate::authors::file_repair_hint(change),
            Some(CorruptAuthors::BadLine(line)) => crate::authors::repair_hint(change, line),
            None => hint,
        };
        let error =
            crate::cli_error::refused("DELEGATION_REQUIRED", format!("`{id}`: {}", self.message))
                .reason(self.reason)
                .hint(atip::Hint::text(hint));
        let error = if let Some(field) = self.field {
            error.field(field)
        } else {
            error
        };
        if self.findings.is_empty() {
            return error;
        }
        let details = self
            .findings
            .iter()
            .map(|(finding, summary)| {
                crate::cli_error::refused(
                    "DELEGATION_REQUIRED",
                    if self.unread {
                        format!("blocker finding `{finding}`, closed as fixed and not read since: {summary}")
                    } else {
                        format!("open blocker finding `{finding}`: {summary}")
                    },
                )
                .reason("OPEN_BLOCKER")
            })
            .collect();
        error.details(details)
    }
}

/// The plan review a brief's delegated approval rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanReview {
    pub review_id: String,
    pub round: u32,
    pub reviewer: String,
}

/// What [`check`] found when the brief may be approved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Met {
    /// The clean plan review, `None` under `requires: approver-reading`.
    pub review: Option<PlanReview>,
    /// Under `requires: approver-reading`, what a plan review that still stands for the brief holds against it.
    pub concerns: Vec<String>,
    /// What changed in the brief since that review read it (0.68); `None` when it read the text as it is.
    pub edits: Option<EditsSinceReview>,
}
