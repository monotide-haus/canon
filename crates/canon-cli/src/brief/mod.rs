//! Whether a subject's brief is approved (0.16 D1, 0.17 D3): the one
//! decision `canon status` reports, the `verifying → shipped` guard of
//! `canon subjects move` enforces, and `canon evidence add` refuses on
//! (0.16 M7). All call [`brief_of`], so status never says `ship` for a
//! subject the guard would refuse on its brief, never suggests an
//! attestation `evidence add` would refuse, and the guards never refuse
//! a subjects move reads as needing no brief.
//!
//! One human answer approves a change's brief, and with the first one the
//! policy; a policy changed since its approval needs its own. The human
//! records it, from that answer only, as an `Approved:` line in canon's own
//! file for the change, `.canon/changes/<change>/brief.md` (no record kind),
//! read outside HTML comments and code fences
//! ([`canon_ingest::markdown::field`]); `canon briefs approve` takes several
//! ids and records one answer for all (0.31). Fixes stay in the approved
//! change.
//!
//! # The changes a subject answers for (0.31)
//! A subject answers for every adopted change that is **tagged** (a
//! scenario it owns is tagged `@flow:<change>.*`), has an **approved** line
//! (edited since or not), or is a **chore** ([`governing`], [`Reason`]).
//! Reopen, ship and `canon status` judge each of them, whatever the order of
//! adoption and of approval. A never-approved, untagged feature change is a
//! pending draft and blocks nothing. With no such change the subject keeps
//! the older rule: its newest adopted change awaits its first approval.
//! Evidence follows the scenario ([`attested_briefs`]): a tagged scenario
//! answers to the changes it tags, an untagged one to every change with an
//! approved line; an unapproved chore never blocks evidence.
//!
//! # The approval is bound to the brief's contract (0.19 D3 #46, 0.62)
//! `canon briefs approve` records the line as
//! `Approved: <who> <when> — "<words>" (brief sha256:<digest>)`, the
//! digest of the brief's contract ([`canon_ingest::contract`]), and keeps
//! what it read beside it in the `change_state` record. [`approval_in`]
//! judges that record. A contract that differs does not take the approval
//! back (0.62.2, [`Approval::Carried`]): the readers go on, say
//! [`CARRIED_CODE`] as a warning with the sections of
//! [`BriefStatus::changed_contract`], and the record written names them.
//! Two edits are asked again ([`Approval::Changed`],
//! [`BriefStatus::changed`]), until the text is restored or `canon briefs
//! approve` runs again on a new answer: one of the scope a person's own
//! answer covers ([`ContractChanges::scope`]), and a risk marked in
//! `touches` after a delegated approval whose delegation keeps it for a
//! person (`delegation::kept_for_a_person`). A record of 0.61
//! holds a digest of the whole file, matched against the brief and then
//! its committed versions ([`crate::brief_bind`]). A line with no digest
//! (written before 0.19) stays approved
//! ([`BriefStatus::legacy_approval`]); status advises re-approving it.
//!
//! # A relayed approval (0.32)
//! An agent may record the human's answer for them ([`crate::relay`]); the
//! line then carries `(relayed by <role> <actor> via <tool>)` before the
//! digest, outside it, and [`BriefStatus::relay`] reads it back. A line
//! without the marker is the human's own.
//!
//! # The code tree of an approval (0.37)
//! `canon briefs approve` also records the code tree of the work tree at that
//! moment ([`crate::git_rev::code_tree`], the tree an evidence record binds):
//! `(code tree <git tree id>)` before the digest and after the relay marker,
//! outside the digest. A chore whose recorded tree is the current tree asks
//! for no evidence ([`crate::reverify`]). No marker (a line from before 0.37,
//! or an approval with no git commit) reads as it always did.
//!
//! # A reopened change (0.42)
//! A change a human deferred and then reopened (`canon changes reopen`) comes back unapproved: an `Approved:` line
//! written no later than the second of the reopening is not an approval ([`approval_in`],
//! [`crate::change_state::approval_predates`]). [`brief_of`] reads the brief that way, so `status`, the ship and
//! reopen guards and `evidence add` all see the change as awaiting a new approval ([`BriefStatus::reopened`]), and
//! `canon briefs approve` writes a new line even for the same name, answer and code tree.
//!
//! # Canon never writes into an external plan (0.17 D3)
//! The approval is read only from that canon `brief.md`. A change
//! `canon changes create` wrote has its brief there already. A change
//! imported from an external plan (a `superpowers` plan) gets its brief as
//! a canon file too: a `brief.md` whose `Source: <path>` line
//! ([`contract::source_of`]) points at the external document and which, once
//! the human answers, holds the `Approved:` line. Canon never edits the
//! external document; an `Approved:` line in it is not read.
//!
//! # Enforced only where a brief exists
//! The approval is enforced ([`BriefStatus::enforced`]) only when there
//! is a brief a human can answer for the change: its canon `brief.md`.
//! Without an `Approved:` line in it,
//! status lists the human step as the subject's only step, `canon
//! evidence add` refuses the subject's scenarios and tasks, and the ship
//! guard refuses; each names the canon file and the approval to record.
//! With no adopted change or no `brief.md`, there is nothing to answer: status
//! still shows the brief as not approved, the ship guard prints it as an
//! advisory, and nothing blocks.
//!
//! # The approval is never assumed (0.16 M7)
//! An agent that writes the brief stops there and reports it; nothing is
//! built or attested for the subject until the human answers. The ship
//! guard and the evidence refusal are backstops for that stop:
//! [`attested_briefs`] names the briefs an attestation would build
//! under, through the scenario's `@subject` owner and through every
//! subject adopting a task's change.
//!
//! # A `proposed` subject
//! A `proposed` subject's brief is read too, but only once there is one
//! to read (dogfood eval 3 H3): its newest adopted change has a canon
//! `brief.md`. That is the moment the human
//! is needed, so status shows the brief line and, when it is not
//! approved, the human step instead of the steps that start the work. A
//! `proposed` subject with no adopted change or no brief has no brief
//! yet, as before. A `specced` subject's brief is not read. The ship
//! guard reads the brief on `verifying → shipped` only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use canon_gate::GateContext;
use canon_gate::spec_coverage::{latest_subjects, subject_change_ids};
use canon_ingest::contract::{self, ContractChanges};
use canon_model::{ChangeId, PassedRefusal, Subject, SubjectStatus, paths};
use schemars::JsonSchema;
use serde::Serialize;

mod approval;
mod governing;

use approval::format_record_display_line;
pub use approval::{
    Approval, approval_in, approval_of, approval_tree, approved_at, approved_at_token,
    has_approval_meaning, split_tree_marker, tree_marker,
};
pub(crate) use approval::{
    PersonsScope, approval_value, delegation_from_record, persons_scope, persons_standing,
    recorded_digest,
};
use governing::Answers;
pub use governing::{Governing, Reason, attested_briefs, governing, old_format_governing};

/// The error code readers print when a brief changed after its approval in what is asked again: the approval is void.
pub const CHANGED_CODE: &str = "BRIEF_APPROVAL_STALE";

/// The warning, and the code its records keep, for a brief that changed after its approval and whose approval holds.
pub const CARRIED_CODE: &str = crate::advisory::warning("BRIEF_APPROVAL_CARRIED");

/// The error code of an attestation refused because the brief has no `Approved:` line (or the change was reopened).
pub const REQUIRED_CODE: &str = "BRIEF_APPROVAL_REQUIRED";
/// The scenarios a chore does not ask evidence for by code scope (0.38).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScopeExempt {
    /// How many scenarios.
    pub scenarios: usize,
    /// The `code_scopes` keys they were exempt by, sorted.
    pub keys: Vec<String>,
}

/// Whether one adopted change records the human's approval of its brief: an
/// `Approved:` line in that change's canon `brief.md` (module doc). A fix
/// stays inside the approved change, so a newer adopted change is a new
/// scope, and an older change's approval does not cover it. One entry per
/// change the subject answers for ([`governing`]) is `canon status`'s
/// `briefs`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BriefStatus {
    /// `approved`, `unapproved` or `changed` (its contract was edited after its approval).
    pub status: BriefState,
    /// Why the subject answers for this change ([`Reason`]); `None` for the
    /// newest adopted change of a subject with no governing change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(skip)]
    pub approved: bool,
    /// Whether the missing approval blocks (module doc): not approved,
    /// and the change has a brief to answer. Then status
    /// asks the human and the ship guard refuses; otherwise both only
    /// report it.
    pub enforced: bool,
    /// The adopted change this entry judges, whose canon `brief.md` must carry
    /// the approval. Omitted when the subject adopts no change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// That change's canon `brief.md`, relative to the repo root: the one
    /// file the approval is read from. Omitted when the change has no
    /// canon `brief.md` to answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// Whether [`Self::brief`] exists.
    pub brief_exists: bool,
    /// What the `Source:` line of the canon `brief.md` says: where the change
    /// comes from, the plan's path for a change from an external plan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The approval line's text after `Approved:`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    /// Set when an agent recorded the approval for the human (0.32): the
    /// `(relayed by …)` marker of the approval line, read back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<canon_model::ApprovalRelay>,
    /// Set when the approval was given under the policy's delegation (0.46): the line's `(delegated to …)` marker, read back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegation: Option<crate::delegation::ApprovalDelegation>,
    /// The brief changed after its approval in what is asked again
    /// ([`Approval::Changed`]): it is not approved and `canon briefs
    /// approve` must run again.
    #[serde(skip)]
    pub changed: bool,
    /// The brief changed after its approval and the approval holds ([`Approval::Carried`], 0.62.2).
    #[serde(skip)]
    pub carried: bool,
    /// What of the brief's contract differs from what its approval read (0.62), whether the approval still holds
    /// (`status` is `approved`, 0.62.2) or not; absent when it cannot be told ([`Self::unrecoverable`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_contract: Option<ContractChanges>,
    /// Why a brief edited after its approval names no section: the text its record of 0.61 read is not in the history,
    /// and what brings it back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrecoverable: Option<&'static str>,
    /// When the change was reopened (UTC, RFC 3339) while its `Approved:` line is older: the approval is stale, not
    /// absent (`canon changes reopen` voids it), and `canon briefs approve` writes a new line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reopened: Option<String>,
    /// The approval line has no digest (pre-0.19): approved, but status
    /// advises re-approving it so it binds to the brief's contract.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub legacy_approval: bool,
    /// An approved chore whose approval recorded the code tree that is the
    /// current code tree (0.37): it asks for no evidence, only its
    /// change-level review. Set by `canon status` for a chore entry.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tree_unchanged: bool,
    /// An approved chore the code scopes of the policy let off part of its evidence (0.38):
    /// how many scenarios need nothing from it and by which `code_scopes` keys. Set by
    /// `canon status` for a chore entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_exempt: Option<ScopeExempt>,
    /// What `canon briefs check` found in the brief's text (0.19 D2):
    /// filled by `canon status` only, for a brief in the PRD format.
    /// Omitted for a pre-0.19 brief, which is read as before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub findings: Option<crate::brief_check::Counts>,
    /// The advisory rule ids of that check, most findings first (the
    /// planner step's polish hint); never serialized.
    #[serde(skip)]
    pub advisory_rules: Vec<String>,
    /// The brief is in the format canon 0.30 and earlier wrote (0.31): a
    /// command that writes and judges it is refused ([`crate::old_briefs`]).
    #[serde(skip)]
    pub old_format: Option<crate::old_briefs::OldBrief>,
    /// How many of the subject's scenarios `canon evidence add` stops for this brief (0.48): a batch skips them, a single add
    /// refuses them. Set by `canon status`; omitted when no scenario is held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_scenarios: Option<usize>,
    /// Where the change stands in its workflows (0.58): set by `canon status` when the repository configures workflows
    /// and the change has an event or a tagged record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<crate::workflow::commands::WorkflowSummary>,
}

impl BriefStatus {
    /// Where the human reads the brief: the canon `brief.md`.
    pub fn report_in(&self) -> &str {
        self.brief.as_deref().unwrap_or_default()
    }

    /// Why the brief reads as unanswered, for an enforced brief.
    pub fn unanswered(&self) -> String {
        // A server's caller has no such file: the brief is named by its change.
        let brief: std::borrow::Cow<'_, str> = if crate::served::served() {
            format!(
                "the brief of `{}`",
                self.change.as_deref().unwrap_or_default()
            )
            .into()
        } else {
            self.brief.as_deref().unwrap_or_default().into()
        };
        match () {
            () if self.reopened.is_some() => format!(
                "{brief} carries an `Approved:` line older than the reopening of change `{}` ({}): the approval is stale because the change was reopened",
                self.change.as_deref().unwrap_or_default(),
                self.reopened.as_deref().unwrap_or_default()
            ),
            () if self.changed => format!(
                "{brief} changed after its approval ({CHANGED_CODE}){}",
                self.what_changed()
            ),
            () => format!("{brief} has no `Approved:` line"),
        }
    }

    /// What a brief whose approval holds past an edit says (0.62.2).
    pub fn holds(&self) -> String {
        let brief = self.brief.as_deref().unwrap_or_default();
        let named = crate::served::named(brief, || {
            format!(
                "the brief of `{}`",
                self.change.as_deref().unwrap_or_default()
            )
        });
        format!(
            "{named} changed after its approval ({CARRIED_CODE}){}; the approval holds",
            self.what_changed()
        )
    }

    /// `: Intent, Out of scope` for a brief edited after its approval, or why that cannot be said; empty otherwise.
    pub fn what_changed(&self) -> String {
        match (&self.changed_contract, self.unrecoverable) {
            (Some(changes), _) => format!(": {changes}"),
            (None, Some(why)) => format!(": {why}"),
            (None, None) => String::new(),
        }
    }

    /// The re-approval advice for a digest-less or changed approval: the human's call, never the agent's.
    pub fn record_digest_hint(&self) -> String {
        format!(
            "show the human the brief (`canon briefs get {0} --body`), ask them, and on their explicit approval record it with `canon briefs approve {0} --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or the human approves {page}); never unset your role to run it",
            self.change.as_deref().unwrap_or("<change>"),
            page = crate::served::approval_place(),
        )
    }

    /// How the human's answer is recorded, for an enforced brief: the human runs the call.
    pub fn record(&self) -> String {
        if self.changed {
            return self.record_digest_hint();
        }
        let call = format!(
            "show the human the brief (`canon briefs get {0} --body`), ask them, and on their explicit approval record it with `canon briefs approve {0} --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or the human approves {page}); never unset your role to run it",
            self.change.as_deref().unwrap_or("<change>"),
            page = crate::served::approval_place()
        );
        format!("when they answer, {call}")
    }
}

/// `change`'s canon `brief.md` under `repo`'s `.canon/changes/`, a live
/// dir before an archived one; `None` when neither holds the file.
pub(crate) fn canon_brief(repo: &Path, change: &ChangeId) -> Option<PathBuf> {
    let changes = repo.join(paths::CHANGES_DIR);
    [
        changes.join(change.as_str()),
        changes.join("archive").join(change.as_str()),
    ]
    .into_iter()
    .map(|dir| dir.join("brief.md"))
    .find(|path| path.is_file())
}

/// `path` relative to `repo`, for output.
fn rel(repo: &Path, path: &Path) -> String {
    path.strip_prefix(repo)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The brief decision for `subject`: `None` for a subject that needs no
/// brief yet (`specced`, `retired`, and a `proposed` subject whose newest
/// adopted change has no brief to answer), otherwise whether its newest
/// adopted change (the last of `changes`, the subject's adopted changes
/// joined from both sides by
/// [`canon_gate::spec_coverage::subject_change_ids`], adoption order)
/// carries an `Approved:` line in its canon `brief.md` (module doc).
/// `states` are the ledger's `change_state` records, which decide the approval.
pub fn brief_of(
    repo: &Path,
    states: &[canon_model::ChangeState],
    subject: &Subject,
    changes: &[ChangeId],
) -> Option<BriefStatus> {
    crate::work_count::add(|work| work.briefs += 1);
    let proposed = subject.status == SubjectStatus::Proposed;
    if !proposed
        && !matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
        )
    {
        return None;
    }
    let Some(change) = changes.last() else {
        return (!proposed).then_some(BriefStatus {
            status: BriefState::Unapproved,
            reason: None,
            approved: false,
            enforced: false,
            change: None,
            brief: None,
            brief_exists: false,
            source: None,
            approval: None,
            relay: None,
            delegation: None,
            changed: false,
            carried: false,
            changed_contract: None,
            unrecoverable: None,
            reopened: None,
            legacy_approval: false,
            tree_unchanged: false,
            scope_exempt: None,
            findings: None,
            advisory_rules: Vec::new(),
            old_format: None,
            held_scenarios: None,
            workflow: None,
        });
    };
    let brief = canon_brief(repo, change);
    let status = match brief {
        Some(path) => {
            let read = canon_store::eio::read_to_string(&path);
            let unread = read.is_err();
            let text = read.unwrap_or_default();
            let verdict = approval_in(repo, states, change, &text);
            let verdict = if unread { verdict.unread() } else { verdict };
            let reopened = match &verdict {
                Approval::Reopened { reopened, .. } => {
                    Some(reopened.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                }
                _ => None,
            };
            let (changed_contract, unrecoverable) = match &verdict {
                Approval::Changed {
                    changes: Some(changes),
                    ..
                }
                | Approval::Carried {
                    changes: Some(changes),
                    ..
                } => (Some(changes.clone()), None),
                Approval::Changed { changes: None, .. }
                | Approval::Carried { changes: None, .. } => {
                    let judge = crate::brief_bind::Judge::with_required(repo, change, Vec::new());
                    (
                        None,
                        Some(crate::brief_bind::unrecoverable(judge.shallow())),
                    )
                }
                _ => (None, None),
            };
            let head_record = crate::change_state::approved_head(states, change);
            let approval = if reopened.is_none() {
                head_record.as_ref().map(|head| {
                    approval_value(&text)
                        .map_or_else(|| format_record_display_line(head), str::to_string)
                })
            } else {
                None
            };
            let old_format = canon_ingest::brief::parse(&text).old_format.map(|old| {
                crate::old_briefs::OldBrief {
                    change: change.as_str().to_string(),
                    path: rel(repo, &path),
                    what: old.describe(),
                }
            });
            BriefStatus {
                status: BriefState::of(&verdict),
                reason: None,
                approved: verdict.approved(),
                enforced: !verdict.approved(),
                change: Some(change.as_str().to_string()),
                brief: Some(rel(repo, &path)),
                brief_exists: true,
                source: contract::source_of(&text),
                relay: match head_record.as_ref() {
                    Some(h) => h.relay.clone(),
                    None => approval.as_deref().and_then(crate::relay::parse_marker),
                },
                delegation: match head_record.as_ref() {
                    Some(h) => delegation_from_record(h, approval.as_deref()),
                    None => approval
                        .as_deref()
                        .and_then(crate::delegation::parse_marker),
                },
                approval,
                changed: matches!(verdict, Approval::Changed { .. }),
                carried: matches!(verdict, Approval::Carried { .. }),
                changed_contract,
                unrecoverable,
                reopened,
                legacy_approval: matches!(verdict, Approval::Unbound { .. }),
                tree_unchanged: false,
                scope_exempt: None,
                findings: None,
                advisory_rules: Vec::new(),
                old_format,
                held_scenarios: None,
                workflow: None,
            }
        }
        None if proposed => return None,
        None => BriefStatus {
            status: BriefState::Unapproved,
            reason: None,
            approved: false,
            enforced: false,
            change: Some(change.as_str().to_string()),
            brief: None,
            brief_exists: false,
            source: None,
            approval: None,
            relay: None,
            delegation: None,
            changed: false,
            carried: false,
            changed_contract: None,
            unrecoverable: None,
            reopened: None,
            legacy_approval: false,
            tree_unchanged: false,
            scope_exempt: None,
            findings: None,
            advisory_rules: Vec::new(),
            old_format: None,
            held_scenarios: None,
            workflow: None,
        },
    };
    Some(status)
}

/// What a brief's approval reads as ([`BriefStatus::status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum BriefState {
    /// An `Approved:` line binds the brief's contract (or predates digests), or holds past an edit of it.
    Approved,
    /// No `Approved:` line, or no canon brief yet.
    Unapproved,
    /// The brief changed after its approval in what is asked again.
    Changed,
}

impl BriefState {
    fn of(approval: &Approval) -> Self {
        match approval {
            Approval::Bound { .. } | Approval::Unbound { .. } | Approval::Carried { .. } => {
                Self::Approved
            }
            Approval::Missing => Self::Unapproved,
            Approval::Changed { .. } => Self::Changed,
            Approval::Reopened { .. } => Self::Unapproved,
        }
    }
}

/// The one line a transition prints when `drafts` are pending drafts,
/// naming every one.
pub fn pending_draft_line(drafts: &[ChangeId]) -> String {
    let names = drafts
        .iter()
        .map(|d| format!("`{}`", d.as_str()))
        .collect::<Vec<_>>()
        .join(", ");
    let (verb, tags) = if drafts.len() == 1 {
        (
            "is a pending draft",
            format!("`@flow:{}.*`", drafts[0].as_str()),
        )
    } else {
        ("are pending drafts", "`@flow:<change>.*`".to_string())
    };
    format!(
        "{names} {verb} (never approved, not a chore, no scenario tagged {tags}): not part of this transition, which judges the subject's tagged, approved and chore changes"
    )
}

/// How the human's answer to `blockers` is recorded, for the briefs that wait
/// for it: [`BriefStatus::record`] for one, otherwise one call naming every
/// id, preceded by the canon `brief.md` an external change still needs.
pub fn record_all(blockers: &[&BriefStatus]) -> String {
    match blockers {
        [only] => only.record(),
        many => {
            let creates = many
                .iter()
                .filter(|brief| !brief.brief_exists)
                .map(|brief| {
                    let path = brief.brief.as_deref().unwrap_or_default();
                    format!(
                        "create {} holding a `Source: {}` line",
                        crate::served::place(path, path),
                        brief.source.as_deref().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>();
            let call = approve_all_call(many);
            if creates.is_empty() {
                format!("when they answer, {call}")
            } else {
                format!("{}; when they answer, {call}", creates.join("; "))
            }
        }
    }
}

/// The human's call that answers every brief in `blockers` at once, as the
/// hint of a refusal names it: one `canon briefs approve <id>…` line.
pub fn approve_all_call(blockers: &[&BriefStatus]) -> String {
    let ids = blockers
        .iter()
        .filter_map(|b| b.change.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "show the human each brief (`canon briefs get <change> --body`), ask them, and on their explicit approval record it with `canon briefs approve {ids} --approver <their name> --note \"<their words>\" --relayed-via <the question tool> --relay-ref <source> --actor <your actor id>` (or the human approves {page}); never unset your role to run it",
        page = crate::served::approval_place()
    )
}

/// Why `canon evidence add` stops an attestation that answers to `brief` (0.48), or `None` when the brief lets it through: its
/// code. A brief in the 0.30 format is [`crate::old_briefs::CODE`], approved or not; otherwise an enforced one is [`CHANGED_CODE`]
/// after an edit that followed its approval and [`REQUIRED_CODE`] before any. The batch skips a scenario for it, a single add
/// refuses, and `canon status` counts the scenarios it holds ([`held_scenarios`]).
pub fn hold_code(brief: &BriefStatus) -> Option<&'static str> {
    if brief.old_format.is_some() {
        Some(crate::old_briefs::CODE)
    } else if !brief.enforced {
        None
    } else if brief.changed {
        Some(CHANGED_CODE)
    } else {
        Some(REQUIRED_CODE)
    }
}

/// How many of `subject`'s scenarios `canon evidence add` stops for each of `briefs` (0.48): one count per entry, by the
/// same [`Answers`] and [`hold_code`] the batch skips by. Computed only when some entry is not approved or is in the
/// 0.30 format; otherwise every count is `0` and nothing is read. Each brief is read once, however many scenarios answer
/// to it.
pub fn held_scenarios(
    repo: &Path,
    ctx: &GateContext,
    flow_changes: &crate::brief_check::FlowChangesIndex,
    subject: &Subject,
    briefs: &[BriefStatus],
) -> Vec<usize> {
    let mut held = vec![0; briefs.len()];
    if briefs.iter().all(|brief| hold_code(brief).is_none()) {
        return held;
    }
    let scope = Answers::of(repo, ctx, flow_changes, subject);
    // The entry of `briefs` a change counts for; `None` for one whose brief stops nothing.
    let mut entries: BTreeMap<ChangeId, Option<usize>> = BTreeMap::new();
    for scenario in canon_gate::spec_coverage::subject_scenarios(ctx, &subject.subject_id) {
        for change in scope.of_scenario(&scenario.project_id, &scenario.scenario_id) {
            let at = *entries.entry(change).or_insert_with_key(|change| {
                let change = std::slice::from_ref(change);
                let brief = brief_of(repo, &ctx.change_states, subject, change)?;
                hold_code(&brief)?;
                briefs.iter().position(|entry| entry.change == brief.change)
            });
            if let Some(at) = at {
                held[at] += 1;
            }
        }
    }
    held
}

/// The warning an adoption owes (0.25 D1): `subject` is building,
/// verifying or shipped and the adopted `change` has a brief that is not
/// approved. The subject's existing scenarios keep accepting evidence, so
/// the line says what does wait, and how to take the adoption back. `None`
/// for a proposed or specced subject, an approved brief, or a change with
/// no brief to answer.
pub fn adoption_warning(
    repo: &Path,
    subject: &Subject,
    change: &ChangeId,
) -> Option<crate::json_out::Warning> {
    if !matches!(
        subject.status,
        SubjectStatus::Building | SubjectStatus::Verifying | SubjectStatus::Shipped
    ) {
        return None;
    }
    let states = crate::change_state::local_states(repo);
    let brief = brief_of(repo, &states, subject, std::slice::from_ref(change))
        .filter(|brief| brief.enforced)?;
    let (change, subject_id) = (change.as_str(), subject.subject_id.as_str());
    Some(crate::json_out::Warning::new(
        "BRIEF_ADOPTION_UNAPPROVED",
        format!(
            "subject `{subject_id}` is {} and change `{change}` is not approved ({}): the subject's existing scenarios keep accepting evidence, and while no scenario is tagged `@flow:{change}.*` it can still be reopened and shipped for its approved scope; once a scenario is tagged `@flow:{change}.*`, those scenarios wait for the approval and `{subject_id}` cannot ship until the brief is approved; to take the adoption back run `canon subjects unadopt {subject_id} --change {change}`",
            serde_json::to_value(subject.status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            brief.unanswered()
        ),
    ))
}

/// One line per evidence record attested under a brief override (0.16
/// M7), oldest first: what it attests, who waived the brief and when, the
/// subjects waived, and the reason. `canon status` lists them as warnings
/// and `canon gate check` as advisories; neither fails on them.
pub fn override_lines(ctx: &GateContext) -> Vec<String> {
    let mut records: Vec<_> = ctx
        .evidence
        .iter()
        .chain(&ctx.audits)
        .filter(|r| r.brief_override.is_some())
        .collect();
    records.sort_by_key(|r| r.envelope.at);
    records
        .into_iter()
        .filter_map(|r| {
            let waiver = r.brief_override.as_ref()?;
            let what = [r.scenario_id.as_ref().map(|s| s.as_str().to_string()), r.task_id.as_ref().map(ToString::to_string)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" and ");
            let subjects = waiver.waived.iter().map(|w| w.subject.as_str()).collect::<Vec<_>>().join(", ");
            Some(format!(
                "evidence for {what} was attested by `{}` at {} while the brief of {subjects} was not approved (override: {})",
                waiver.actor.agent_id,
                r.envelope.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                waiver.reason
            ))
        })
        .collect()
}

/// A brief whose approval holds past an edit (0.62.2), as a command that went on says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// What the record written keeps.
    pub note: PassedRefusal,
    /// The warning.
    pub line: String,
}

/// What `brief` gives a command to say and to record; `None` for one whose approval covers its text, or that has none.
pub fn carried(ctx: &GateContext, brief: &BriefStatus) -> Option<Carried> {
    let change = brief.change.as_deref().filter(|_| brief.carried)?;
    let outside = brief
        .delegation
        .as_ref()
        .zip(ChangeId::parse(change).ok())
        .and_then(|(delegation, change)| {
            crate::delegation::outside(ctx, delegation, &change, brief.report_in())
        })
        .map_or_default(|why| format!("; the brief is now outside its delegation: {why}"));
    let changed = brief.what_changed();
    Some(Carried {
        note: PassedRefusal {
            code: CARRIED_CODE.to_string(),
            reason: Some(changed.trim_start_matches(": ").to_string()),
            subject: change.to_string(),
        },
        line: format!(
            "{}{outside}; `canon briefs approve {change}` binds it to the text as it is now",
            brief.holds()
        ),
    })
}

/// [`carried`] for every brief an open subject (building or verifying) answers for, each once.
pub fn carried_in(repo: &Path, ctx: &GateContext) -> Vec<Carried> {
    let flows = crate::brief_check::FlowChangesIndex::lazy();
    let mut out: Vec<Carried> = Vec::new();
    for subject in latest_subjects(ctx) {
        if !matches!(
            subject.status,
            SubjectStatus::Building | SubjectStatus::Verifying
        ) {
            continue;
        }
        let changes = subject_change_ids(ctx, subject);
        for change in governing(repo, ctx, &flows, subject, &changes).judged() {
            let found = brief_of(
                repo,
                &ctx.change_states,
                subject,
                std::slice::from_ref(&change),
            )
            .and_then(|brief| carried(ctx, &brief));
            if let Some(found) = found.filter(|found| !out.contains(found)) {
                out.push(found);
            }
        }
    }
    out
}

/// Warns that `command` went on past each of `carried`, each once.
pub fn say_carried<'a>(command: &str, carried: impl IntoIterator<Item = &'a Carried>) {
    let mut said: Vec<&Carried> = Vec::new();
    for one in carried {
        if !said.contains(&one) {
            crate::json_out::warn(CARRIED_CODE, format!("{command}: {}", one.line));
            said.push(one);
        }
    }
}
