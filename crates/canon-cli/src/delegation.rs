//! Approval delegation (0.46, `canon-0-46-approval-delegation`): the owner delegates the approval of a brief to an agent role in
//! `.canon/policy.yaml`, and the agent approves it with `canon briefs approve --delegated` once an independent plan review of the
//! brief is clean.
//!
//! ```yaml
//! delegation:
//!   - approver: Journey Hwang      # who delegates: the `<who>` of the delegated `Approved:` line
//!     to: orchestrator             # one canon role
//!     acts: [brief-approve]        # the one act of this release
//!     requires: clean-plan-review  # or `approver-reading` (0.61.3): the approver's own reading, with no plan review
//!     untouched: [deletion, contact, hands, money]  # optional (0.53): the brief's `touches` holds none of these
//!     kinds: [feature, chore]      # optional (0.53): the brief's kind
//!     when: {cel: '"payments" in record.subject_ids'}  # optional (0.53): over the brief's `Change` record
//!     review_holds: later-edits    # optional (0.67): a plan review counts for later edits too; `this-text` without it
//! ```
//!
//! An entry has authority only while the policy is approved ([`crate::policy_approval`]): a policy edited after its approval, or
//! never approved, gives none, as the `code_scopes` do ([`crate::code_scopes`]). An invalid entry gives none either
//! (`DELEGATION_INVALID`, the field the entry's position, from 0). `canon briefs approve` never approves a `delegation:` the human has
//! not read: it holds the policy approval back for it ([`held_keys`]).
//!
//! # The other acts (0.62)
//! An entry holds one act. `finding-settle` (`canon findings settle --delegated`) and `workflow-retire` (`canon workflows retire
//! --delegated`) take `requires: approver-reading` alone, since no plan review reads what they record; `finding-settle` takes no
//! scope key either, since a lost change has no brief. An entry that asks for more gives no authority, and `canon policy approve`
//! refuses the policy ([`refused_in`]). Each command reads its own conditions after [`act_grant`] and [`approved_digest`].
//!
//! # The condition
//! [`check`] is the one function that reads whether a brief may be approved under an entry: `canon briefs approve --delegated`, `canon
//! briefs get` and `canon status` all call it, so they cannot answer differently. It reads, in this order, and refuses with the first
//! condition that is not met: the declared role holds an entry (`NO_GRANT`), no person's own approval of the brief stands
//! (`PERSON_APPROVED`, 0.67, #416: a delegated one would take its place), the brief is inside the entry's scope (`SCOPE_KINDS`,
//! `SCOPE_UNDECLARED`, `SCOPE_UNTOUCHED`, `SCOPE_WHEN`), the policy is approved (`POLICY_UNAPPROVED`), an author record of the change
//! stands for the brief's contract and every line of `authors.jsonl` parses (0.56, `UNATTRIBUTED`: [`crate::authors`]), neither the
//! approving actor nor its session wrote the brief (`SELF_APPROVAL`: any author record of the change; it needs no review), a plan review
//! counts for the brief ([`counted`]: its contract is the one the review read, 0.62, [`crate::brief_bind`], or the entry has
//! `review_holds: later-edits`; `NO_REVIEW`), the latest one is an
//! `approve` (`REVIEW_REVISE`), its reviewer is not the approving
//! actor (`SAME_ACTOR`), its session is another than the approving one (`SAME_SESSION`, 0.63.1, also for a review that names none),
//! neither its reviewer's actor nor session wrote the brief (`SELF_REVIEW`: any author record), no plan review of the change, of
//! this text of the brief or an older one, holds an open `blocker` finding, a staged one included (`OPEN_BLOCKER`, #370; also for
//! one closed as fixed after the review where the brief changed since it), no edit since the review added a
//! risk (`EDITS_NEED_REVIEW`, below), and every asked line has an
//! answer that review read (`UNANSWERED_WORDS`, below). `SAME_ACTOR`, `SELF_APPROVAL` and a session that matches need the caller,
//! so a reader that does not know who will approve (`briefs get`, `status`) does not tell them; `SELF_REVIEW` and a review with no
//! session do not, and are shown. Recorded approvals are not judged by it.
//!
//! Before the condition an approval passes what every approval does, in this order: the brief has no blocker of `canon briefs
//! check`, the approval file of the policy reads (`POLICY_APPROVAL_*`), the policy's word list reads (`POLICY_*`), and every review,
//! finding, approval and evidence record the decision could stand on reads ([`crate::round_cap::whole_history`], `RECORD_CORRUPT`): what
//! cannot be read may be the very record that forbids it, so it is asked before any condition is judged. Of all this a person's
//! own approval meets the first alone, and of an approval file of the policy that does not read; the rest is said as a warning
//! or not at all.
//!
//! Under an entry whose `untouched` holds `deletion` or `contact`, every line of the brief that holds a word of that kind
//! ([`crate::brief_words`]) needs a `waive` entry that the review read, and an entry with `untouched` asks the same of a
//! `touches` that names paths and no kind (0.63.1, `UNANSWERED_WORDS`). The review is the latest one, an approve by
//! another: an entry that requires only `approver-reading` needs one too where a line is asked about, and `SAME_SESSION` holds
//! for it then.
//!
//! Under `requires: approver-reading` (0.61.3) the plan review is not asked for: after `SELF_APPROVAL` the condition is met, and what the
//! plan reviews of the change still hold against it (a `revise` of the brief, an open `blocker`) comes back as [`Met::concerns`], which the
//! approval says as warnings. The approver gives its own words (`--note`), since no review says what was read.
//!
//! # Later edits (0.67, #431)
//! Under `review_holds: later-edits` a plan review that approved counts until the change ends, as an approval does. The review
//! counted is still the newest that read the text as it is; with none, the one of the change recorded last, whatever its round, so
//! a later `revise` is not passed over. What changed since it read the brief comes back as [`Met::edits`]: [`evaluate`] refuses
//! with `EDITS_UNSHOWN` until the call names the digest of the text read (`--digest`), and the approval records the edits. An edit that adds a risk needs a new review
//! ([`new_risk`]): a value in `touches` the review did not read, a `touches` that is or was missing, or a passage about deleting or
//! contacting that its section did not have as it stands ([`brief_words::risk_lines`]). Spending and a person's hands have no word
//! list, so `touches` alone says them.
//! What the review read of `touches` is held as before ([`held_touches`]). A review of canon before 0.62 stored no contract and
//! counts for its own text alone.
//!
//! # The scope
//! An entry may add `kinds` (the brief's kind), `untouched` (what the brief's frontmatter `touches` must not hold; a brief with no
//! `touches` is outside) and `when` (`{cel: ...}`, canon-policy's closed dialect over the brief's latest `Change` record, of which
//! only `record.change_id` and `record.subject_ids` are read: the rest is the text of the day the change was imported). The keys are
//! AND. The brief's kind is read from its text at the call, never from the ledger. Its `touches` are what it lists then and what was
//! read of it ([`held_touches`], 0.62): a value the newest approval, or before any the newest approving plan review that stands, read
//! keeps counting after the brief drops it, and an empty declaration added since does not count, until a new one accepts the list.
//! The scope is part of `delegation:`, so editing it changes the policy's digest and needs `canon policy approve` again.
//!
//! # The line
//! `Approved: <approver> <when> — "<words>" (delegated to <role> <actor> under policy <digest> after review <id>) (code tree <id>) (brief
//! sha256:<digest>)`, with `after own reading` for `after review <id>` when the approver read the brief itself. The marker sits where the
//! relay's does ([`crate::relay`]), before the code tree and the digest and outside it, so the digest of a brief is the same whoever
//! approved it. The two markers never share a line.

use std::path::Path;

use canon_gate::history::archived_reviews;
use canon_gate::review_round_cap::{plan_review_ids, stage_of};
use canon_gate::{GateContext, GateCtx};
use canon_ingest::contract::{self, ContractChanges, Standing as BriefStanding};
use canon_model::files::brief::{BriefRead, Kind, Touch, TouchEntry, Waiver};
use canon_model::files::policy_yaml::ReviewHolds;
use canon_model::{
    paths, ChangeDecision, ChangeId, ChangeState, EditsSinceReview, Finding, FindingDisposition,
    FindingSeverity, FindingStage, PlanVerdict, RecordKind, Review,
};
use canon_policy::{BindingSet, CompiledPolicy, EvalBudget, PolicyValue};
use canon_store::git_tier::GitTier;
use canon_store::snapshot::Snapshot;
use canon_store::tier::TierQuery;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use crate::brief_bind::{self, Judge};
use crate::brief_words::{self, Asked, Words};
use crate::cli_error::CliError;
use crate::policy_approval::{self, ApprovalState};
use crate::role::Role;

/// The policy's top-level key.
pub const KEY: &str = "delegation";
/// The option that acts under a delegation.
pub const FLAG: &str = "--delegated";

/// What an entry can delegate. An entry holds one act, so a role may hold one entry per act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Approve a brief (`canon briefs approve --delegated`).
    BriefApprove,
    /// Settle findings whose source is gone (`canon findings settle --delegated`, 0.62).
    FindingSettle,
    /// Retire a workflow version a change moved off (`canon workflows retire --delegated`, 0.62).
    WorkflowRetire,
}

impl Act {
    pub const ALL: [Self; 3] = [
        Self::BriefApprove,
        Self::FindingSettle,
        Self::WorkflowRetire,
    ];

    /// The value as `acts` spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BriefApprove => "brief-approve",
            Self::FindingSettle => "finding-settle",
            Self::WorkflowRetire => "workflow-retire",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|act| act.as_str() == value)
    }
}

/// What an entry requires of a brief before its role may approve it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Requires {
    /// The latest plan review of the brief is an approve by another actor, with no open blocker.
    CleanPlanReview,
    /// The approver read the brief itself and says so in its own words; no plan review is needed (0.61.3).
    ApproverReading,
}

impl Requires {
    pub const ALL: [Self; 2] = [Self::CleanPlanReview, Self::ApproverReading];

    /// The value as the policy spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CleanPlanReview => "clean-plan-review",
            Self::ApproverReading => "approver-reading",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == value)
    }
}

/// The reasons of `DELEGATION_REQUIRED`, in the order [`check`] and then [`evaluate`] read them.
pub const REASONS: [&str; 18] = [
    "NO_GRANT",
    "PERSON_APPROVED",
    "SCOPE_KINDS",
    "SCOPE_UNDECLARED",
    "SCOPE_UNTOUCHED",
    "SCOPE_WHEN",
    "POLICY_UNAPPROVED",
    "UNATTRIBUTED",
    "SELF_APPROVAL",
    "NO_REVIEW",
    "REVIEW_REVISE",
    "SAME_ACTOR",
    "SAME_SESSION",
    "SELF_REVIEW",
    "OPEN_BLOCKER",
    "EDITS_NEED_REVIEW",
    "UNANSWERED_WORDS",
    "EDITS_UNSHOWN",
];

/// How many unanswered lines a refusal quotes; the rest are counted.
const QUOTED_LINES: usize = 20;

/// The keys every entry has.
const REQUIRED_KEYS: [&str; 4] = ["approver", "to", "acts", "requires"];
/// The keys an entry may add to limit what it takes (0.53).
const SCOPE_KEYS: [&str; 3] = ["kinds", "untouched", "when"];
/// The key that says what a plan review counts for (0.67).
const HOLDS_KEY: &str = "review_holds";

/// What an entry limits (0.53): every key it has must hold for a brief, and a key it lacks limits nothing.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    /// The kinds of brief the entry takes.
    pub kinds: Option<Vec<Kind>>,
    /// What a brief must not declare in `touches`; a brief that declares nothing is outside the entry.
    pub untouched: Option<Vec<Touch>>,
    /// The expression the brief's `Change` record must satisfy.
    pub when: Option<CompiledPolicy>,
}

impl Scope {
    /// Whether the entry limits nothing: every brief is inside it, as under 0.52.1.
    pub fn is_empty(&self) -> bool {
        self.kinds.is_none() && self.untouched.is_none() && self.when.is_none()
    }
}

/// One valid entry of `delegation:`.
#[derive(Debug, Clone)]
pub struct Grant {
    /// The entry's position in the list, from 0.
    pub index: usize,
    /// Who delegates.
    pub approver: String,
    /// The role that may act.
    pub to: Role,
    /// What the role may do.
    pub act: Act,
    /// What a brief needs before the role may approve it; `approver-reading` for every other act.
    pub requires: Requires,
    /// What the entry limits.
    pub scope: Scope,
    /// What an approving plan review counts for (0.67).
    pub review_holds: ReviewHolds,
}

/// One thing wrong with the key: the entry's position (`field`), or the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub field: String,
    pub message: String,
    /// `canon policy approve` refuses the policy (0.62): the entry asks for keys or a condition its act does not take.
    pub refuses_approval: bool,
}

/// What `delegation:` of a policy text declares.
#[derive(Debug, Default, Clone)]
pub struct Declared {
    /// The key's value, as written; `None` without the key.
    pub value: Option<serde_yaml::Value>,
    /// The entries that give authority (while the policy is approved).
    pub grants: Vec<Grant>,
    /// The entries, or the key, that give none.
    pub problems: Vec<Problem>,
}

impl Declared {
    /// Whether the policy declares anything: an entry, valid or not, or a key that is not a list. An empty list declares nothing.
    pub fn declares(&self) -> bool {
        !self.grants.is_empty() || !self.problems.is_empty()
    }
}

/// The `delegation:` of policy text.
pub fn declared_in(raw: &str) -> Declared {
    let Ok(serde_yaml::Value::Mapping(top)) = serde_yaml::from_str::<serde_yaml::Value>(raw) else {
        return Declared::default();
    };
    let Some(value) = top.get(KEY) else {
        return Declared::default();
    };
    let (grants, problems) = parse(value);
    Declared {
        value: Some(value.clone()),
        grants,
        problems,
    }
}

/// Why an entry gives no authority.
struct Rejected {
    message: String,
    refuses_approval: bool,
}

impl From<String> for Rejected {
    fn from(message: String) -> Self {
        Self {
            message,
            refuses_approval: false,
        }
    }
}

impl From<&str> for Rejected {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

/// One entry as read, or why it gives no authority.
type ParsedEntry = Result<Grant, Rejected>;

fn parse(value: &serde_yaml::Value) -> (Vec<Grant>, Vec<Problem>) {
    let serde_yaml::Value::Sequence(list) = value else {
        return (
            Vec::new(),
            vec![Problem {
                field: KEY.to_string(),
                message: format!("`{KEY}` is not a list of entries"),
                refuses_approval: false,
            }],
        );
    };
    let mut parsed: Vec<(usize, ParsedEntry)> = list
        .iter()
        .enumerate()
        .map(|(index, entry)| (index, entry_of(index, entry)))
        .collect();
    // Two entries that give one role the same act are both invalid: which one the owner meant is not for canon to guess.
    let held: Vec<(Role, Act)> = parsed
        .iter()
        .filter_map(|(_, entry)| entry.as_ref().ok().map(|grant| (grant.to, grant.act)))
        .collect();
    for (_, entry) in &mut parsed {
        let Ok(Grant { to, act, .. }) = entry else {
            continue;
        };
        let (to, act) = (*to, *act);
        if held.iter().filter(|pair| **pair == (to, act)).count() > 1 {
            *entry = Err(format!(
                "another entry gives `{to}` the same act `{}`; keep one",
                act.as_str()
            )
            .into());
        }
    }
    let mut grants = Vec::new();
    let mut problems = Vec::new();
    for (index, entry) in parsed {
        match entry {
            Ok(grant) => grants.push(grant),
            Err(rejected) => problems.push(Problem {
                field: index.to_string(),
                message: format!("entry {index}: {}", rejected.message),
                refuses_approval: rejected.refuses_approval,
            }),
        }
    }
    (grants, problems)
}

/// The entries of the policy text `raw` that `canon policy approve` refuses (0.62, [`Problem::refuses_approval`]).
pub fn refused_in(raw: &str) -> Vec<Problem> {
    let mut problems = declared_in(raw).problems;
    problems.retain(|problem| problem.refuses_approval);
    problems
}

/// The entry at `index`, or what is wrong with it.
fn entry_of(index: usize, entry: &serde_yaml::Value) -> ParsedEntry {
    let serde_yaml::Value::Mapping(map) = entry else {
        return Err("not a mapping of `approver`, `to`, `acts` and `requires`, and optionally `kinds`, `untouched`, `when` and `review_holds`".into());
    };
    for key in map.keys() {
        match key.as_str() {
            Some(name)
                if REQUIRED_KEYS.contains(&name)
                    || SCOPE_KEYS.contains(&name)
                    || name == HOLDS_KEY => {}
            Some(name) => {
                return Err(format!(
                    "unknown key `{name}` (the keys are {}, and optionally {}, {HOLDS_KEY})",
                    REQUIRED_KEYS.join(", "),
                    SCOPE_KEYS.join(", ")
                )
                .into())
            }
            None => return Err("a key is not a string".into()),
        }
    }
    let get = |name: &str| {
        map.get(name).ok_or_else(|| {
            format!(
                "`{name}` is missing; all of {} are required",
                REQUIRED_KEYS.join(", ")
            )
        })
    };
    let approver = get("approver")?
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains(['\n', '\r']) && !name.contains(" — "))
        .ok_or("`approver` is not one non-blank line of text")?;
    let to = get("to")?
        .as_str()
        .and_then(|name| {
            crate::role::ALL
                .iter()
                .copied()
                .find(|role| role.as_str() == name)
        })
        .ok_or("`to` is not one canon role (planner, implementer, reviewer, orchestrator)")?;
    let acts = match get("acts")? {
        serde_yaml::Value::Sequence(acts) if !acts.is_empty() => acts,
        _ => return Err("`acts` is not a non-empty list".into()),
    };
    let [act] = acts.as_slice() else {
        return Err(
            "`acts` holds more than one act: an entry holds one, so a role holds one entry per act"
                .into(),
        );
    };
    let act = act.as_str().and_then(Act::parse).ok_or_else(|| {
        format!(
            "`acts` holds an act this release does not know (the values are {})",
            Act::ALL.map(|act| format!("`{}`", act.as_str())).join(", ")
        )
    })?;
    let requires = get("requires")?
        .as_str()
        .and_then(Requires::parse)
        .ok_or_else(|| {
            format!(
                "`requires` is not a condition this release knows ({})",
                Requires::ALL
                    .map(|one| format!("`{}`", one.as_str()))
                    .join(", ")
            )
        })?;
    let review_holds = map
        .get(HOLDS_KEY)
        .map(|value| {
            value.as_str().and_then(ReviewHolds::parse).ok_or_else(|| {
                format!(
                    "`{HOLDS_KEY}` is not one of {}",
                    ReviewHolds::ALL.map(ReviewHolds::as_str).join(", ")
                )
            })
        })
        .transpose()?;
    // No plan review reads a settlement or a retirement, and the scope keys limit briefs, which a lost change lacks.
    let not_taken = if act != Act::BriefApprove && requires == Requires::CleanPlanReview {
        Some(format!(
            "`{}` takes `requires: {}` alone",
            act.as_str(),
            Requires::ApproverReading.as_str()
        ))
    } else if act == Act::FindingSettle && SCOPE_KEYS.iter().any(|key| map.contains_key(*key)) {
        Some(format!(
            "`{}` takes none of {}: they limit briefs, and a lost change has none",
            act.as_str(),
            SCOPE_KEYS.join(", ")
        ))
    } else if requires == Requires::ApproverReading && review_holds.is_some() {
        Some(format!(
            "`{HOLDS_KEY}` says what a plan review counts for, and `requires: {}` asks for none",
            requires.as_str()
        ))
    } else {
        None
    };
    if let Some(message) = not_taken {
        return Err(Rejected {
            message,
            refuses_approval: true,
        });
    }
    Ok(Grant {
        index,
        approver: approver.to_string(),
        to,
        act,
        requires,
        scope: scope_of(map)?,
        review_holds: review_holds.unwrap_or_default(),
    })
}

/// The scope keys of an entry (0.53): each optional, each checked on its own.
fn scope_of(map: &serde_yaml::Mapping) -> Result<Scope, String> {
    let kinds = map
        .get("kinds")
        .map(|value| closed_list(value, "kinds", Kind::parse, &["feature", "chore"]))
        .transpose()?;
    let untouched = map
        .get("untouched")
        .map(|value| {
            closed_list(
                value,
                "untouched",
                Touch::parse,
                &Touch::ALL.map(Touch::as_str),
            )
        })
        .transpose()?;
    let when = map.get("when").map(when_of).transpose()?;
    Ok(Scope {
        kinds,
        untouched,
        when,
    })
}

/// A non-empty list of the closed values `parse` reads.
fn closed_list<T>(
    value: &serde_yaml::Value,
    key: &str,
    parse: fn(&str) -> Option<T>,
    values: &[&str],
) -> Result<Vec<T>, String> {
    let serde_yaml::Value::Sequence(items) = value else {
        return Err(format!("`{key}` is not a non-empty list"));
    };
    if items.is_empty() {
        return Err(format!("`{key}` is not a non-empty list"));
    }
    items
        .iter()
        .map(|item| item.as_str().and_then(parse))
        .collect::<Option<Vec<T>>>()
        .ok_or_else(|| {
            format!(
                "`{key}` holds a value that is not one of {}",
                values.join(", ")
            )
        })
}

/// `when`: a mapping with the one key `cel`, an expression that compiles against a `Change` record.
fn when_of(value: &serde_yaml::Value) -> Result<CompiledPolicy, String> {
    let shape = "`when` is not a mapping with the one key `cel` holding an expression";
    let serde_yaml::Value::Mapping(map) = value else {
        return Err(shape.to_string());
    };
    let (1, Some(source)) = (
        map.len(),
        map.get("cel").and_then(serde_yaml::Value::as_str),
    ) else {
        return Err(shape.to_string());
    };
    static BINDINGS: std::sync::LazyLock<BindingSet> = std::sync::LazyLock::new(|| {
        canon_policy::bindings_for(RecordKind::Change, &canon_policy::SchemaRegistry::load())
    });
    let bindings = &*BINDINGS;
    canon_policy::compile(source, bindings).map_err(|diagnostics| {
        format!(
            "`when` does not compile against a `Change` record: {}",
            diagnostics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        )
    })
}

/// The ledger the conditions of [`check`] are read from, loaded as `canon gate check` loads it.
pub fn load_context(repo: &Path) -> Result<GateContext, CliError> {
    let ctx = crate::gate::checked_ctx(repo)?;
    let records = Snapshot::new(&ctx.ledger_root);
    load_over(ctx, records)
}

/// [`load_context`] over `records` of the repository's ledger, for who holds those its questions turn on (#374).
pub(crate) fn load_context_over(repo: &Path, records: Snapshot) -> Result<GateContext, CliError> {
    load_over(crate::gate::checked_ctx(repo)?, records)
}

fn load_over(ctx: GateCtx, records: Snapshot) -> Result<GateContext, CliError> {
    GateContext::load_over(
        ctx,
        records,
        &canon_policy::SchemaRegistry::load(),
        chrono::Utc::now(),
    )
    .map_err(|e| crate::read_cause::config_error(e.to_string()))
}

/// The arguments of `canon briefs approve --delegated` that need no state: an agent role is declared (`--as` or `CANON_ROLE`), the actor
/// (`--actor`, else `CANON_ACTOR`) is named and one word, since both sit in the `Approved:` line's marker, and the approving session
/// (`--session`, else `CANON_SESSION`, else the harness's own, 0.56: [`crate::authors::resolve_session`]) is named, since it is compared with the author records.
pub(crate) fn check_arguments(
    actor: Option<&str>,
    session: Option<&canon_model::SessionId>,
) -> Result<(), CliError> {
    if Role::current(None).is_none() {
        // `CANON_ROLE` holds something that is no role: that is the refusal, as for every other command.
        if let Some(unknown) = crate::role::unknown_env_role() {
            return Err(unknown);
        }
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} approves as the role the policy's delegation names, and no role is declared")).reason("VALIDATOR")
            .field("/delegated").hint(atip::Hint::text("declare the role you act as (`--as <role>` or CANON_ROLE), the `to` of a `delegation:` entry")));
    }
    let actor = actor.unwrap_or_default().trim();
    if actor.is_empty() {
        return Err(crate::cli_error::refused("INPUT_INVALID", format!("{FLAG} names the agent that records the approval: pass --actor <your actor id> (or set {})", crate::relay::ACTOR_ENV)).reason("VALIDATOR").field("/delegated").hint(atip::Hint::text("give the actor id of your unit, as on every record you write")));
    }
    if !crate::relay::is_token(actor) {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!("--actor must be one word under {FLAG}"),
        )
        .reason("VALIDATOR")
        .field("/actor")
        .hint(atip::Hint::text(
            "use your unit's actor id, without spaces, parentheses or quotes",
        )));
    }
    crate::authors::resolve_session(session, crate::authors::SessionUse::Approval)?;
    Ok(())
}

/// The `delegation:` of `<repo>/.canon/policy.yaml`: nothing declared when the file is absent or unreadable.
pub fn read(repo: &Path) -> Declared {
    std::fs::read_to_string(repo.join(paths::POLICY_FILE))
        .map_or_else(|_| Declared::default(), |raw| declared_in(&raw))
}

/// Whether a valid entry of the policy at `repo`, approved or not, has `review_holds: later-edits`: a plan review then records
/// which lines about deleting or contacting it read.
pub(crate) fn reviews_may_hold(repo: &Path) -> bool {
    read(repo)
        .grants
        .iter()
        .any(|grant| grant.review_holds == ReviewHolds::LaterEdits)
}

/// Whether a plan review counts for later edits under an entry in force: [`reviews_may_hold`] of the approved policy.
fn reviews_hold(repo: &Path) -> bool {
    reviews_may_hold(repo)
        && matches!(
            policy_approval::approval_state(repo),
            ApprovalState::Approved(_)
        )
}

/// What the policy delegates and whether it stands.
#[derive(Debug, Clone)]
pub struct Standing {
    pub declared: Declared,
    /// The digest of the approved policy, `Some` only while the policy stands approved.
    pub policy_digest: Option<String>,
}

impl Standing {
    pub fn read(repo: &Path) -> Self {
        let declared = read(repo);
        let policy_digest = match policy_approval::approval_state(repo) {
            ApprovalState::Approved(approval) => Some(approval.policy_digest),
            _ => None,
        };
        Self {
            declared,
            policy_digest,
        }
    }

    /// The valid entry that gives `role` the `act`, whether or not the policy is approved.
    pub fn grant_for(&self, role: Role, act: Act) -> Option<&Grant> {
        self.declared
            .grants
            .iter()
            .find(|grant| grant.to == role && grant.act == act)
    }

    /// The valid entries that delegate the approval of a brief.
    fn brief_grants(&self) -> impl Iterator<Item = &Grant> {
        self.declared
            .grants
            .iter()
            .filter(|grant| grant.act == Act::BriefApprove)
    }

    /// Whether any entry has authority now: a valid entry under an approved policy.
    pub fn in_force(&self) -> bool {
        self.policy_digest.is_some() && !self.declared.grants.is_empty()
    }
}

/// `DELEGATION_REQUIRED` with `reason`, for the acts that are not a brief's approval (0.62): nothing is written.
pub fn act_refusal(
    reason: &'static str,
    field: Option<&'static str>,
    message: String,
    hint: String,
) -> CliError {
    let error = crate::cli_error::refused("DELEGATION_REQUIRED", message)
        .reason(reason)
        .hint(atip::Hint::text(hint));
    match field {
        Some(field) => error.field(field),
        None => error,
    }
}

/// The entry `role` holds for `act` (`NO_GRANT` without one): `canon workflows retire` and `canon findings settle` (0.62).
pub fn act_grant(standing: &Standing, role: Role, act: Act) -> Result<&Grant, CliError> {
    standing.grant_for(role, act).ok_or_else(|| {
        act_refusal(
            "NO_GRANT",
            Some("/as"),
            format!(
                "the declared role holds no valid `{}` entry in `{KEY}:` of {}",
                act.as_str(),
                paths::POLICY_FILE
            ),
            format!(
                "the owner writes an entry{} for your role with `acts: [{}]` and `requires: approver-reading` and approves the policy (`canon policy approve`); until then a person decides (--approver <name>), or you relay their answer; `canon status` names invalid entries (DELEGATION_INVALID)",
                crate::served::within(paths::POLICY_FILE),
                act.as_str()
            ),
        )
    })
}

/// The digest of the approved policy (`POLICY_UNAPPROVED` when it does not stand approved).
pub fn approved_digest(standing: &Standing) -> Result<String, CliError> {
    standing.policy_digest.clone().ok_or_else(|| {
        act_refusal(
            "POLICY_UNAPPROVED",
            None,
            format!("{} is not the approved policy (it was never approved, or changed since), so its `{KEY}:` gives no authority", paths::POLICY_FILE),
            "a human reads `delegation:` and runs `canon policy approve --approver <human>`; an entry has no authority while the policy is not the approved one".to_string(),
        )
    })
}

/// The keys of the policy that `canon briefs approve` must not approve with a brief (0.46): `["delegation"]` when the policy declares
/// a `delegation:` (an entry, valid or not, or a key that is not a list) that the last approved policy did not declare, or that is not
/// approved at all. A first approval, an approved policy, and a policy without the key are `None`: only the human's
/// `canon policy approve`, having read the entries, gives them effect.
pub fn held_keys(repo: &Path) -> Option<Vec<String>> {
    let now = read(repo);
    if !now.declares() {
        return None;
    }
    match policy_approval::approval_state(repo) {
        ApprovalState::NoPolicy | ApprovalState::Approved(_) => None,
        ApprovalState::Unapproved | ApprovalState::Unreadable { .. } => Some(vec![KEY.to_string()]),
        ApprovalState::Changed { approval, .. } => {
            let before = crate::code_scopes::approved_bytes(repo, &approval.policy_digest)
                .map(|raw| declared_in(&raw).value);
            (before.as_ref() != Some(&now.value)).then(|| vec![KEY.to_string()])
        }
    }
}

/// `delegated to <role> <actor> under policy <digest> after review <id>` (or `after own reading`), what an `Approved:` line records of a
/// delegation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalDelegation {
    /// The policy entry's `approver`: the owner who delegated.
    pub approver: String,
    /// The role the approval was given as.
    pub role: String,
    /// The agent that recorded it.
    pub actor: String,
    /// The session that approves, for the `change_state` record; `None` when read back from an `Approved:` line, which does
    /// not carry it.
    #[serde(skip)]
    pub session: Option<String>,
    /// The digest of the approved policy the entry stood in (`sha256:<hex>`).
    pub policy_digest: String,
    /// What the approval rests on: a clean plan review, or the approver's own reading of the brief (0.61.3).
    pub requires: Requires,
    /// The plan review the approval rests on; absent when it rests on the approver's own reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    /// What changed in the brief between that review and the approval (0.67); absent when the review read the text approved, and
    /// when read back from an `Approved:` line, whose words name the sections.
    #[serde(rename = "editsSinceReview", skip_serializing_if = "Option::is_none")]
    pub edits: Option<EditsSinceReview>,
}

/// The marker of an `Approved:` line.
pub fn marker(delegation: &ApprovalDelegation) -> String {
    format!(
        "(delegated to {} {} under policy {} after {})",
        delegation.role,
        delegation.actor,
        delegation.policy_digest,
        delegation
            .review_id
            .as_ref()
            .map_or_else(|| "own reading".to_string(), |id| format!("review {id}")),
    )
}

/// The delegation an `Approved:` line's value records, `None` for a human's own or relayed line (and for every line written before
/// 0.46). The pair of [`crate::relay::parse_marker`]; the two markers never share a line.
pub fn parse_marker(line: &str) -> Option<ApprovalDelegation> {
    let line = line.trim_end();
    let without_digest = match line.rsplit_once("(brief ") {
        Some((head, digest)) if digest.ends_with(')') => head.trim_end(),
        _ => line,
    };
    let without_digest =
        crate::brief::split_tree_marker(without_digest).map_or(without_digest, |(head, _)| head);
    let inner = without_digest.strip_suffix(')')?;
    let (head, delegated) = inner.rsplit_once("(delegated to ")?;
    let mut words = delegated.split(' ');
    let (role, actor, under, policy, digest, after, what, id) = (
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
        words.next()?,
    );
    let (requires, review_id) = match (what, id) {
        ("review", id) => (Requires::CleanPlanReview, Some(id.to_string())),
        ("own", "reading") => (Requires::ApproverReading, None),
        _ => return None,
    };
    if (under, policy, after) != ("under", "policy", "after")
        || words.next().is_some()
        || ![role, actor, digest, id]
            .into_iter()
            .all(crate::relay::is_token)
        || Role::parse(role).is_none()
        || !digest.starts_with("sha256:")
    {
        return None;
    }
    let (names, _) = head.split_once(" — ")?;
    // `<approver> <when> (approval)` since 0.58, `<approver> <when>` before.
    let names = names.strip_suffix(" (approval)").unwrap_or(names);
    let (approver, _) = names.rsplit_once(' ')?;
    Some(ApprovalDelegation {
        approver: approver.trim().to_string(),
        role: role.to_string(),
        actor: actor.to_string(),
        session: None,
        policy_digest: digest.to_string(),
        requires,
        review_id,
        edits: None,
    })
}

/// The text of the delegation for a human reading a status line.
pub fn describe(delegation: &ApprovalDelegation) -> String {
    let edited = delegation
        .edits
        .as_ref()
        .map_or_default(|edits| format!(", edited since: {edits}"));
    format!(
        "delegated by {} to {} `{}` after {}{edited}",
        delegation.approver,
        delegation.role,
        delegation.actor,
        delegation.review_id.as_ref().map_or_else(
            || "its own reading of the brief".to_string(),
            |id| format!("plan review {id}")
        ),
    )
}

/// The condition [`check`] found not met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unmet {
    /// One of [`REASONS`].
    pub reason: &'static str,
    /// The input argument, when the condition concerns one.
    field: Option<&'static str>,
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
    fn new(reason: &'static str, field: Option<&'static str>, message: impl Into<String>) -> Self {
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
            "UNANSWERED_WORDS" => format!("answer each line in the brief's frontmatter{}: a `waive` entry (`rule`: `brief.deletion-word`, `brief.contact-word` or `brief.no-kind`; `section`; `match`, a text of the line; `reason`), or the kind in `touches` when the change does that, which leaves the brief to a person; then another session records a new plan review (`canon reviews brief {id}`) and the call runs again. `canon briefs check {id}` lists the lines. Or a person approves (`canon briefs approve {id} --approver <name> --note <words>`)", crate::served::in_brief(id)),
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
    /// What changed in the brief since that review read it (0.67); `None` when it read the text as it is.
    pub edits: Option<EditsSinceReview>,
}

/// The plan reviews of `change` among `reviews`, newest last: by round, then by the time they were recorded. Which of
/// them still stand for the brief is [`review_standing`]'s answer.
pub(crate) fn plan_reviews<'a>(
    reviews: impl IntoIterator<Item = &'a Review>,
    change: &ChangeId,
) -> Vec<&'a Review> {
    let mut reviews: Vec<&Review> = reviews
        .into_iter()
        .filter(|review| review.change_id.as_ref() == Some(change) && review.is_plan())
        .collect();
    reviews.sort_by_key(|review| plan_order(review));
    reviews
}

/// Whether the plan review `review` still stands for the brief `text` (0.62), and when not, what moved: what decides
/// that it counts for a delegated approval, holds a round and settles a blocker of a brief review.
pub(crate) fn review_standing(judge: &Judge, review: &Review, text: &str) -> BriefStanding {
    review
        .plan
        .as_ref()
        .map_or(BriefStanding::Unrecoverable, |plan| {
            judge.standing(&plan.digest, review.brief_read.as_ref(), text)
        })
}

/// The plan review of `reviews` recorded last. A round is no order where later edits count (0.67): without a cap a reviewer
/// new to the change starts at 1.
fn recorded_last<'a>(reviews: &[&'a Review]) -> Option<&'a Review> {
    reviews
        .iter()
        .copied()
        .max_by_key(|review| review.envelope.at)
}

/// The plan review that counts for the brief `text` among `reviews` ([`plan_reviews`]: newest last), and what changed since it
/// read the brief: the newest that stands for the text, unchanged, else, with `later_edits` (0.67), the one recorded last
/// ([`recorded_last`]), whatever its verdict, when it stored the contract it read.
fn counted<'a>(
    judge: &Judge,
    reviews: &[&'a Review],
    text: &str,
    later_edits: bool,
) -> Option<(&'a Review, Option<ContractChanges>)> {
    let standing = reviews.iter().rev().copied().find(|review| {
        matches!(
            review_standing(judge, review, text),
            BriefStanding::Stands { .. }
        )
    });
    if let Some(review) = standing {
        return Some((review, None));
    }
    let newest =
        recorded_last(reviews).filter(|review| later_edits && review.brief_read.is_some())?;
    match review_standing(judge, newest, text) {
        BriefStanding::Changed(changes) => Some((newest, Some(changes))),
        _ => None,
    }
}

/// The plan review among `reviews` ([`plan_reviews`]) that settles a blocker of the brief `text` of `change`: the one an approval
/// would count. Where an entry in force that takes the brief says a review holds through later edits (0.67), one that added no
/// risk is allowed for, and one that did, a value of `touches` alone included, is not.
pub(crate) fn settling_review<'a>(
    ctx: &GateContext,
    judge: &Judge,
    reviews: &[&'a Review],
    change: &ChangeId,
    text: &str,
) -> Option<&'a Review> {
    let (review, changes) = counted(judge, reviews, text, true)?;
    let Some(read) = review
        .brief_read
        .as_ref()
        .filter(|_| holds_for(ctx, change, text))
    else {
        return changes.is_none().then_some(review);
    };
    Words::read(&ctx.ctx.repo)
        .is_ok_and(|words| new_risk(text, &words, read, changes.as_ref()).is_none())
        .then_some(review)
}

/// Whether a plan review of `change` counts for later edits of its brief `text`: an entry in force with `review_holds:
/// later-edits` takes the brief.
fn holds_for(ctx: &GateContext, change: &ChangeId, text: &str) -> bool {
    let repo = ctx.ctx.repo.as_path();
    if !reviews_hold(repo) {
        return false;
    }
    let Ok(facts) = BriefFacts::read(ctx, change, text) else {
        return false;
    };
    read(repo).grants.iter().any(|grant| {
        grant.review_holds == ReviewHolds::LaterEdits
            && out_of_scope(ctx, grant, change, Some(&facts)).is_none()
    })
}

/// What an edit added that the plan review did not read, so that a new one is needed (0.67).
struct NewRisk {
    /// The brief declares no `touches` now, which the author writes before the review.
    undeclared: bool,
    why: String,
}

/// The risk the brief `text` was given since a plan review read `read` of it; `None` when it was given none. `changes` are the
/// edits of its contract: without one only `touches`, which is outside it, can have gained a risk. What can be told is what
/// `touches` lists and, by `words`, what of a changed section speaks of deleting or contacting and was not in it as it stands.
fn new_risk(
    text: &str,
    words: &Words,
    read: &BriefRead,
    changes: Option<&ContractChanges>,
) -> Option<NewRisk> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let brief = canon_ingest::brief::parse(&text);
    let listed = contract::touches_of(&brief);
    if changes.is_none() && listed == read.touches {
        return None;
    }
    let undeclared = listed.is_none();
    let mut why = Vec::new();
    match (&read.touches, &listed) {
        (_, None) => why.push("the brief declares no `touches`".to_string()),
        (None, Some(_)) => why.push("the brief that review read declared no `touches`".to_string()),
        (Some(read), Some(listed)) => {
            let added: Vec<&str> = risks(listed.iter().filter(|entry| !read.contains(entry)))
                .into_iter()
                .map(Touch::as_str)
                .collect();
            if !added.is_empty() {
                why.push(format!(
                    "`touches` lists [{}], which that review did not read",
                    added.join(", ")
                ));
            }
        }
    }
    let mut lines: Vec<brief_words::RiskLine> =
        brief_words::risk_lines(&text, words, &read.required);
    lines.retain(|line| {
        changes.is_some_and(|changes| changes.sections.contains(&line.section))
            && read.risk_lines.as_ref().is_none_or(|known| {
                known
                    .get(&line.section)
                    .is_none_or(|digests| !digests.contains(&line.digest))
            })
    });
    if !lines.is_empty() {
        let what = if read.risk_lines.is_some() {
            "passage(s) about deleting or contacting that review did not read there as they stand"
        } else {
            "passage(s) about deleting or contacting in a changed section, and that review, recorded before the policy had `review_holds: later-edits`, does not say which it read"
        };
        let mut quoted: Vec<String> = lines
            .iter()
            .take(QUOTED_LINES)
            .map(|line| {
                format!(
                    "{} line {} ({}): {}",
                    line.section,
                    line.line,
                    line.touch.as_str(),
                    crate::brief_check::excerpt(&line.text)
                )
            })
            .collect();
        if lines.len() > QUOTED_LINES {
            quoted.push(format!("and {} more", lines.len() - QUOTED_LINES));
        }
        why.push(format!("{} {what}: {}", lines.len(), quoted.join("; ")));
    }
    (!why.is_empty()).then(|| NewRisk {
        undeclared,
        why: why.join("; "),
    })
}

/// What the standing approving review of the brief `text` read (0.62.3): `None` without one. It is the newest plan review of
/// `change` by a reviewer who wrote no version of the brief, an approve of the contract the brief has now. The answer says
/// where that contract lies in `text`: a section `canon.yaml` requires only since is not in it.
pub(crate) fn reviewed(
    ctx: &GateContext,
    change: &ChangeId,
    text: &str,
) -> Option<contract::Layout> {
    let authors = crate::authors::read(&ctx.ctx.repo, change);
    if authors.read_error.is_some() || authors.bad_line.is_some() {
        return None;
    }
    let newest = plan_reviews(&ctx.reviews, change)
        .into_iter()
        .rfind(|review| crate::authors::of_reviewer(&authors.list, review).is_none())?;
    let plan = newest
        .plan
        .as_ref()
        .filter(|plan| plan.verdict == PlanVerdict::Approve)?;
    let sections = Judge::new(&ctx.ctx.repo, change).ok()?.reviewed_sections(
        &plan.digest,
        newest.brief_read.as_ref(),
        text,
    )?;
    Some(contract::layout(text, &sections))
}

/// The order of plan reviews: by round, then by the time they were recorded.
fn plan_order(review: &Review) -> (u32, DateTime<Utc>) {
    (
        review.plan.as_ref().map_or(0, |plan| plan.round),
        review.envelope.at,
    )
}

/// The round a reviewer's next plan review of `change` is. Without `reviews:` it is as before 0.61: one after the highest plan
/// review round recorded for it, 1 for the first. Under a review round cap it is the lowest one `canon reviews brief` takes for a
/// brief no plan review bound yet (`round_cap::check`): the plan stage's rounds are its plan reviews, archived ones included, and
/// its plan-stage findings together, so it is 1 for the first, the highest plan round recorded when only plan-stage findings hold
/// it (no plan review does yet), else one after it.
pub fn next_round(ctx: &GateContext, change: &ChangeId) -> u32 {
    if ctx.policy.reviews.is_none() {
        return ctx
            .reviews
            .iter()
            .filter(|review| review.change_id.as_ref() == Some(change))
            .filter_map(|review| review.plan.as_ref().map(|plan| plan.round))
            .max()
            .map_or(1, |round| round + 1);
    }
    let reviews: Vec<&Review> = canon_gate::history::review_history(ctx).collect();
    let plan_ids = canon_gate::review_round_cap::plan_review_ids(reviews.iter().copied());
    let Some(highest) = canon_gate::review_round_cap::highest_round(
        change,
        canon_model::FindingStage::Plan,
        reviews.iter().copied(),
        &ctx.findings,
        &plan_ids,
    ) else {
        return 1;
    };
    let reviewed_at_highest = reviews.iter().any(|review| {
        review.change_id.as_ref() == Some(change)
            && review
                .plan
                .as_ref()
                .is_some_and(|plan| plan.round == highest)
    });
    if reviewed_at_highest {
        highest + 1
    } else {
        highest
    }
}

/// The limit of the plan stage of `change` under the policy's review round cap ([`canon_gate::review_round_cap::Limit`]); `None` without one.
fn plan_limit(ctx: &GateContext, change: &ChangeId) -> Option<canon_gate::review_round_cap::Limit> {
    let Some(canon_gate::ReviewsPolicy::Active(cap)) = ctx.policy.reviews else {
        return None;
    };
    let plan_ids =
        canon_gate::review_round_cap::plan_review_ids(canon_gate::history::review_history(ctx));
    Some(canon_gate::review_round_cap::limit_in(
        ctx,
        cap,
        change,
        canon_model::FindingStage::Plan,
        &plan_ids,
    ))
}

/// The round after which the open P0/P1 plan findings of `change` go to the owner: the limit of its plan stage, else the team rule's 3.
fn last_round(ctx: &GateContext, change: &ChangeId) -> u32 {
    plan_limit(ctx, change).map_or(3, |limit| limit.round)
}

/// The `--round` of the next plan review of `change` as the hints print it ([`round_call`]).
fn next_round_call(ctx: &GateContext, change: &ChangeId) -> (String, String) {
    round_call(ctx, change, next_round(ctx, change))
}

/// `--round <round>` as the hints print it, with `--escalation <ref>` when the round is past the limit of the plan stage of `change`
/// (0.61), and the sentence that says why (empty within it).
pub(crate) fn round_call(ctx: &GateContext, change: &ChangeId, round: u32) -> (String, String) {
    match plan_limit(ctx, change) {
        Some(limit) if round > limit.round => (
            format!("--round {round} --escalation <ref>"),
            format!("; round {round} is past {}: the team rule sends the open P0/P1 findings to the human after round {}, so the round needs an escalation to the human, recorded with `--escalation <ref>` ({})", limit.named(" review rounds"), limit.round, crate::round_cap::ESCALATION_SHAPES),
        ),
        _ => (format!("--round {round}"), String::new()),
    }
}

/// The blocker findings of the plan reviews of a change that can hold up a delegated approval.
struct Blockers {
    /// Neither `fixed` nor `rejected`, as `(<change>_<round>_<seq>, summary)`.
    open: Vec<(String, String)>,
    /// The ids of those of `open` that are staged alone.
    staged: Vec<String>,
    /// Closed as `fixed`, with the time.
    fixed: Vec<((String, String), DateTime<Utc>)>,
}

/// The open blocker findings of the plan reviews of `change`, whichever text of the brief each read (#370): the latest version of each
/// finding of the plan stage that is a `blocker` and is neither `fixed` nor `rejected` (`deferred` is a problem that is still there), as
/// `(<change>_<round>_<seq>, summary)`. A verdict is the latest review's alone, but an open blocker holds until it is closed, whichever
/// reviewer recorded a review later, and two findings of two reviewers under one id are two ([`canon_model::Finding::identity_key`]).
/// One that waits in staging for `canon gate promote` counts as open too, and a close that waits there closes nothing yet.
fn blockers(ctx: &GateContext, change: &ChangeId) -> Blockers {
    let of_change = |finding: &&Finding| {
        &finding.change_id == change && finding.severity == FindingSeverity::Blocker
    };
    let is_open = |finding: &Finding| {
        matches!(
            finding.disposition(),
            FindingDisposition::Open | FindingDisposition::Deferred
        )
    };
    let latest_of = |findings: &[&Finding]| -> Vec<Finding> {
        canon_gate::spec_coverage::latest_by_key(findings, |finding| {
            (finding.round, finding.seq, finding.identity_key())
        })
        .into_iter()
        .map(|finding| (*finding).clone())
        .collect()
    };
    let mut held: Vec<&Finding> = ctx.findings.iter().filter(of_change).collect();
    let mut latest = latest_of(&held);
    let mut staged = Vec::new();
    let waiting = staged_findings(ctx);
    let committed = held.len();
    held.extend(waiting.iter().filter(of_change));
    if held.len() > committed {
        let known: Vec<String> = latest.iter().map(Finding::identity_key).collect();
        for finding in latest_of(&held) {
            let at = known.iter().position(|key| *key == finding.identity_key());
            match at {
                // Reopened in staging: the ledger's version is closed and the staged one is not.
                Some(at) if is_open(&finding) && !is_open(&latest[at]) => latest[at] = finding,
                Some(_) => {}
                None => {
                    staged.push(finding_id(&finding));
                    latest.push(finding);
                }
            }
        }
    }
    latest.retain(|finding| is_open(finding) || finding.disposition() == FindingDisposition::Fixed);
    // A finding that states no stage is of the plan stage when its review is a plan review, archived ones too. The archive is read only
    // for a review the ledger does not hold, so that `canon status` opens it for nothing else.
    let mut plan_ids = plan_review_ids(&ctx.reviews);
    let unheld = latest.iter().any(|finding| {
        finding.stage.is_none()
            && finding
                .review_id
                .is_some_and(|id| !ctx.reviews.iter().any(|r| r.review_id == Some(id)))
    });
    if unheld {
        plan_ids.extend(plan_review_ids(archived_reviews(ctx)));
    }
    let (open, fixed): (Vec<Finding>, Vec<Finding>) = latest
        .into_iter()
        .filter(|finding| stage_of(finding, &plan_ids) == FindingStage::Plan)
        .partition(is_open);
    staged.retain(|id| open.iter().any(|finding| finding_id(finding) == *id));
    let named = |finding: Finding| (finding_id(&finding), finding.summary);
    Blockers {
        open: open.into_iter().map(named).collect(),
        staged,
        fixed: fixed
            .into_iter()
            .map(|finding| {
                let at = finding.fixed_at.unwrap_or(finding.envelope.at);
                (named(finding), at)
            })
            .collect(),
    }
}

/// `<change>_<round>_<seq>`, as `canon findings close` takes it.
fn finding_id(finding: &Finding) -> String {
    format!(
        "{}_{}_{}",
        finding.change_id.as_str(),
        finding.round,
        finding.seq
    )
}

/// The findings that wait in staging. One that does not read is refused before a delegated decision
/// ([`crate::round_cap::whole_history`]).
fn staged_findings(ctx: &GateContext) -> Vec<Finding> {
    let staging = GitTier::new(crate::gate::evidence_staging_dir(&ctx.ctx.ledger_root));
    staging
        .read_shared(&TierQuery::kind(RecordKind::Finding))
        .map_or_default(|read| {
            read.records
                .iter()
                .filter_map(|raw| Finding::from_body(&raw.0).ok())
                .collect()
        })
}

/// The first scope key of `grant` that the brief of `change` (read as `brief`) is outside of, in the order `kinds`, `untouched`, `when`
/// (0.53). The text names the entry, the brief and the closed values; never the `when` expression or the `Change` record's own words.
/// `brief` is `None` for a change with none, which is outside an entry that has `kinds` or `untouched` (0.62).
pub(crate) fn out_of_scope(
    ctx: &GateContext,
    grant: &Grant,
    change: &ChangeId,
    brief: Option<&BriefFacts>,
) -> Option<Unmet> {
    let entry = grant.index;
    let id = change.as_str();
    let names = |values: Vec<&str>| values.join(", ");
    let scope = &grant.scope;
    if let (Some(kinds), None) = (&scope.kinds, brief) {
        return Some(Unmet::new(
            "SCOPE_KINDS",
            None,
            format!(
                "entry {entry} of `{KEY}:` limits `kinds` to [{}], and `{id}` has no brief",
                names(kinds.iter().map(|kind| kind.as_str()).collect())
            ),
        ));
    }
    if let (Some(_), None) = (&scope.untouched, brief) {
        return Some(Unmet::new(
            "SCOPE_UNDECLARED",
            None,
            format!("entry {entry} of `{KEY}:` has `untouched`, and `{id}` has no brief"),
        ));
    }
    if let (Some(kinds), Some(brief)) = (&scope.kinds, brief) {
        if !kinds.contains(&brief.kind) {
            return Some(Unmet::new(
                "SCOPE_KINDS",
                None,
                format!(
                    "entry {entry} of `{KEY}:` limits `kinds` to [{}], and `{id}` is a {} brief",
                    names(kinds.iter().map(|kind| kind.as_str()).collect()),
                    brief.kind.as_str()
                ),
            ));
        }
    }
    if let (Some(untouched), Some(brief)) = (&scope.untouched, brief) {
        let Some(touches) = &brief.touches else {
            let declares = if brief.declared_since {
                "was read by its approval or approving plan review with no `touches` in its frontmatter: only a new one accepts the declaration added since"
            } else {
                "declares no `touches` in its frontmatter"
            };
            return Some(Unmet::new(
                "SCOPE_UNDECLARED",
                None,
                format!("entry {entry} of `{KEY}:` has `untouched`, and `{id}` {declares}"),
            ));
        };
        let found: Vec<&str> = touches
            .iter()
            .filter(|touch| untouched.contains(touch))
            .map(|touch| touch.as_str())
            .collect();
        if !found.is_empty() {
            let released: Vec<&str> = brief
                .released
                .iter()
                .filter(|touch| untouched.contains(touch))
                .map(|touch| touch.as_str())
                .collect();
            let kept = if released.is_empty() {
                String::new()
            } else {
                format!("; [{}] was read by its approval or approving plan review and the brief no longer lists it: only a new approval, or before any a new approving plan review, accepts a changed list", names(released))
            };
            return Some(Unmet::new("SCOPE_UNTOUCHED", None, format!("entry {entry} of `{KEY}:` keeps [{}] out of the delegation, and `touches` of `{id}` holds [{}]{kept}", names(untouched.iter().map(|touch| touch.as_str()).collect()), names(found))));
        }
    }
    if let Some(when) = &scope.when {
        let record = ctx
            .changes
            .iter()
            .filter(|record| &record.change_id == change)
            .max_by_key(|record| record.envelope.at);
        let why = match record {
            None => Some("the ledger holds no `Change` record of the brief"),
            Some(record) => match serde_json::to_value(record).ok().and_then(|json| {
                canon_policy::evaluate(when, &json, ctx.now, EvalBudget::default()).ok()
            }) {
                Some(PolicyValue::Bool(true)) => None,
                Some(PolicyValue::Bool(false)) => {
                    Some("it is false for the brief's `Change` record")
                }
                Some(_) => Some("it did not give a bool"),
                None => Some("it could not be evaluated (an error, or the time limit)"),
            },
        };
        if let Some(why) = why {
            return Some(Unmet::new(
                "SCOPE_WHEN",
                None,
                format!("`when` of entry {entry} of `{KEY}:` does not hold for `{id}`: {why}"),
            ));
        }
    }
    None
}

/// Who approves, for the conditions that compare the caller (`SAME_ACTOR`, `SELF_APPROVAL`): the approving actor and its session.
#[derive(Debug, Clone, Copy)]
pub struct Who<'a> {
    pub actor: &'a str,
    pub session: &'a str,
}

/// Whether the brief of `change` (read as `brief`) may be approved under `grant` (module doc): `Ok` names the plan review
/// the approval rests on, or none when the entry takes the approver's own reading, `Err` the first condition that is not met. `who` is
/// the approver; without it (a reader that does not know who will approve) neither the reviewer nor the authors are compared.
pub fn check(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
    grant: Option<&Grant>,
    who: Option<Who<'_>>,
) -> Result<Met, Unmet> {
    let Some(grant) = grant else {
        return Err(Unmet::new(
            "NO_GRANT",
            Some("/as"),
            format!(
                "the declared role holds no valid `{}` entry in `{KEY}:` of {}",
                Act::BriefApprove.as_str(),
                paths::POLICY_FILE
            ),
        ));
    };
    if let Some(person) =
        crate::brief::persons_standing(&ctx.ctx.repo, &ctx.change_states, change, &brief.text)
    {
        let when = person
            .envelope
            .at
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let relayed = person
            .relay
            .as_ref()
            .map_or_default(|relay| format!(", {}", crate::relay::describe(relay)));
        let tag =
            |tag: Option<&str>| tag.map_or_else(|| "none".to_string(), |tag| format!("`{tag}`"));
        let read = match approved_workflow(&ctx.change_states, &brief.judge, change, &brief.text) {
            ApprovedWorkflow::Read(read) if read != brief.workflow => Some(read),
            _ => None,
        };
        let retagged = read.as_ref().map_or_default(|read| {
            format!(
                ". The `workflow` of the brief is {} now and was {} then: the tag counts as it was until a person approves the brief again",
                tag(brief.workflow.as_deref()),
                tag(read.as_deref())
            )
        });
        return Err(Unmet {
            unread: read.is_some(),
            ..Unmet::new("PERSON_APPROVED", None, format!("`{}` approved the brief at {when}{relayed}, and that approval holds: no new approval of the text is needed, and a delegated one does not take its place{retagged}", person.approver))
        });
    }
    // The scope is read from the policy file as it is now, before the policy's approval: a brief outside it stays outside whatever the
    // owner approves, so it is told first.
    if let Some(unmet) = out_of_scope(ctx, grant, change, Some(brief)) {
        return Err(unmet);
    }
    // A risk marked after a delegated approval that kept it for a person is a person's to answer, also once the policy
    // delegates it: the approval that would clear it cannot be another delegated one.
    let marked = crate::change_state::approved_head(&ctx.change_states, change)
        .and_then(|head| {
            let delegation = crate::brief::delegation_from_record(&head, None)?;
            Some(kept_for_a_person(
                &ctx.ctx.repo,
                &brief.judge,
                &head,
                &delegation,
                &brief.text,
            ))
        })
        .unwrap_or_default();
    if !marked.is_empty() {
        let marked: Vec<&str> = marked.iter().map(|touch| touch.as_str()).collect();
        return Err(Unmet::new("SCOPE_UNTOUCHED", None, format!("`touches` of `{change}` was marked [{}] after a delegated approval that kept it for a person: a person answers the brief", marked.join(", "))));
    }
    let states: Vec<&ChangeState> = ctx
        .change_states
        .iter()
        .filter(|state| &state.change_id == change)
        .collect();
    let differs = match crate::brief::persons_scope(&ctx.ctx.repo, change, &states, &brief.text) {
        crate::brief::PersonsScope::Kept => None,
        crate::brief::PersonsScope::Changed(since) => Some(format!("changed ({since})")),
        crate::brief::PersonsScope::Unread => {
            Some("cannot be compared, because git or canon.yaml could not be read".to_string())
        }
    };
    if let Some(differs) = differs {
        return Err(Unmet::new("SCOPE_UNTOUCHED", None, format!("the scope of `{change}` that a person approved {differs}: a person answers the brief, or the approved text is restored")));
    }
    if !standing.in_force() {
        return Err(Unmet::new("POLICY_UNAPPROVED", None, format!("{} is not the approved policy (it was never approved, or changed since), so its `{KEY}:` gives no authority", paths::POLICY_FILE)));
    }
    let digest = brief.digest.as_str();
    let authors = crate::authors::read(&ctx.ctx.repo, change);
    if let Some(err) = authors.read_error {
        return Err(Unmet {
            corrupt_authors: Some(CorruptAuthors::Unreadable),
            ..Unmet::new(
                "UNATTRIBUTED",
                None,
                crate::authors::AttributionIssue::ReadError(err).message(change, digest),
            )
        });
    }
    if let Some(line) = authors.bad_line {
        return Err(Unmet {
            corrupt_authors: Some(CorruptAuthors::BadLine(line)),
            ..Unmet::new(
                "UNATTRIBUTED",
                None,
                crate::authors::AttributionIssue::BadLine(line).message(change, digest),
            )
        });
    }
    let authors = authors.list;
    if !crate::authors::stands(&authors, &brief.judge, &brief.text) {
        return Err(Unmet::new(
            "UNATTRIBUTED",
            None,
            crate::authors::AttributionIssue::Missing.message(change, digest),
        ));
    }
    if let Some((who, record)) = who.and_then(|who| {
        crate::authors::matching(&authors, &[who.actor], &[who.session]).map(|record| (who, record))
    }) {
        let (field, by) = if record.actor == who.actor {
            ("/actor", format!("actor `{}`", who.actor))
        } else {
            ("/session", format!("session `{}`", who.session))
        };
        return Err(Unmet::new("SELF_APPROVAL", Some(field), format!("the approving {by} wrote the brief: {}; the author is a third party to the approval", record.describe())));
    }
    let recorded = plan_reviews(&ctx.reviews, change);
    if grant.requires == Requires::ApproverReading {
        let reviews: Vec<&Review> = recorded
            .iter()
            .copied()
            .filter(|review| matches!(brief.standing_of(review), BriefStanding::Stands { .. }))
            .collect();
        let approving = reviews.last().copied().filter(|latest| {
            latest
                .plan
                .as_ref()
                .is_some_and(|plan| plan.verdict == PlanVerdict::Approve)
        });
        // Where a line is asked about, the approval rests on that review for the answer, so its session counts.
        if unanswered(brief, change, grant, None).is_some() {
            if let Some(unmet) = approving.and_then(|review| same_session(review, who)) {
                return Err(unmet);
            }
        }
        // The answers to the asked lines still take a review: an approve by another, with no open blocker.
        let clean = approving.filter(|latest| {
            !who.is_some_and(|who| {
                who.actor == latest.reviewer || who.actor == latest.envelope.actor.agent_id
            }) && crate::authors::of_reviewer(&authors, latest).is_none()
                && blockers(ctx, change).open.is_empty()
        });
        if let Some(unmet) = unanswered(brief, change, grant, clean) {
            return Err(unmet);
        }
        return Ok(Met {
            review: None,
            edits: None,
            concerns: concerns(ctx, change, &reviews),
        });
    }
    let later_edits = grant.review_holds == ReviewHolds::LaterEdits;
    let Some((latest, changes)) = counted(&brief.judge, &recorded, &brief.text, later_edits) else {
        let newest = if later_edits {
            recorded_last(&recorded)
        } else {
            recorded.last().copied()
        };
        let since = newest.map_or_default(|newest| brief.moved_on(newest));
        return Err(Unmet::new("NO_REVIEW", None, format!("no plan review is bound to the brief as it is now ({digest}); a review of an older text does not count{since}")));
    };
    let plan = latest
        .plan
        .as_ref()
        .expect("plan_reviews keeps plan reviews");
    let review_id = latest.review_id.map(|id| id.to_string());
    let unmet = |reason, field, message: String| Unmet {
        review_id: review_id.clone(),
        ..Unmet::new(reason, field, message)
    };
    if plan.verdict != PlanVerdict::Approve {
        return Err(unmet(
            "REVIEW_REVISE",
            None,
            format!(
                "the latest plan review of the brief, round {} by `{}`, says revise",
                plan.round, latest.reviewer
            ),
        ));
    }
    if let Some(actor) = who
        .map(|who| who.actor)
        .filter(|actor| *actor == latest.reviewer || *actor == latest.envelope.actor.agent_id)
    {
        return Err(unmet("SAME_ACTOR", Some("/actor"), format!("the plan review, round {} by `{}`, is by the actor approving (`{actor}`); the reviewer must be another actor", plan.round, latest.reviewer)));
    }
    if let Some(unmet) = same_session(latest, who) {
        return Err(unmet);
    }
    if let Some(record) = crate::authors::of_reviewer(&authors, latest) {
        return Err(unmet("SELF_REVIEW", None, format!("the plan review {}, round {} by `{}`, is by an author of the brief: {}; an author does not review their own brief", review_id.as_deref().unwrap_or("(unrecorded)"), plan.round, latest.reviewer, record.describe())));
    }
    let quoted = |findings: &[(String, String)]| {
        findings
            .iter()
            .map(|(finding, _)| format!("`{finding}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let Blockers {
        open,
        staged,
        fixed,
    } = blockers(ctx, change);
    if !open.is_empty() {
        let named = quoted(&open);
        let waiting = if staged.is_empty() {
            String::new()
        } else {
            format!(
                "; staged and in no ledger yet, so commit it with `canon gate promote` before you close it: {}",
                staged.join(", ")
            )
        };
        return Err(Unmet {
            findings: open.into(),
            ..unmet(
                "OPEN_BLOCKER",
                None,
                format!(
                    "plan reviews of the change have open blocker finding(s), of this text of the brief or an older one: {named} (the latest review, round {} by `{}`, approves){waiting}",
                    plan.round, latest.reviewer
                ),
            )
        });
    }
    // An edit made after the review may be the fix of a blocker, which then nobody but its author has read.
    if changes.is_some() {
        let unread: Vec<(String, String)> = fixed
            .into_iter()
            .filter(|(_, closed)| *closed >= latest.envelope.at)
            .map(|(finding, _)| finding)
            .collect();
        if !unread.is_empty() {
            let named = quoted(&unread);
            return Err(Unmet {
                findings: unread.into(),
                unread: true,
                ..unmet(
                    "OPEN_BLOCKER",
                    None,
                    format!(
                        "blocker finding(s) of plan reviews were closed as fixed after the latest plan review, round {} by `{}`, and the brief changed since it, so no reviewer has read the fix: {named}",
                        plan.round, latest.reviewer
                    ),
                )
            });
        }
    }
    let mut edits = None;
    if let (true, Some(read)) = (later_edits, &latest.brief_read) {
        if let Some(risk) = new_risk(&brief.text, &brief.words, read, changes.as_ref()) {
            let what = changes
                .as_ref()
                .map_or_else(|| "`touches`".to_string(), ToString::to_string);
            return Err(Unmet {
                unread: !risk.undeclared,
                ..unmet(
                    "EDITS_NEED_REVIEW",
                    None,
                    format!(
                        "the brief changed since the latest plan review, round {} by `{}` ({what}), and the edits need a new one: {}",
                        plan.round, latest.reviewer, risk.why
                    ),
                )
            });
        }
        edits = changes.map(|changes| EditsSinceReview {
            reviewed: plan.digest.clone(),
            kind: changes.kind,
            sections: changes.sections,
        });
    }
    if let Some(unmet) = unanswered(brief, change, grant, Some(latest)) {
        return Err(unmet);
    }
    Ok(Met {
        review: Some(PlanReview {
            review_id: review_id.unwrap_or_default(),
            round: plan.round,
            reviewer: latest.reviewer.clone(),
        }),
        edits,
        concerns: Vec::new(),
    })
}

/// The refusal when `review`, the one an approval would rest on, is not told apart from the caller by its session (0.63.1):
/// it names none, whoever asks, or it names the caller's.
fn same_session(review: &Review, who: Option<Who<'_>>) -> Option<Unmet> {
    let plan = review.plan.as_ref()?;
    let (field, why) = match &review.envelope.actor.session_id {
        None => (
            None,
            "names no session, so it cannot be told from the approving one".to_string(),
        ),
        Some(session) if who.is_some_and(|who| who.session == session.as_str()) => (
            Some("/session"),
            format!("was recorded in the approving session `{session}`, whatever the actor names"),
        ),
        Some(_) => return None,
    };
    Some(Unmet {
        review_id: review.review_id.map(|id| id.to_string()),
        ..Unmet::new(
            "SAME_SESSION",
            field,
            format!(
                "the plan review, round {} by `{}`, {why}",
                plan.round, review.reviewer
            ),
        )
    })
}

/// What the brief of `change` leaves unanswered under `grant` (0.63.1): each line of a kind its `untouched` holds, and a
/// `touches` that names paths and no kind, with no `waive` entry that `review`, the clean review there is, has read.
fn unanswered(
    brief: &BriefFacts,
    change: &ChangeId,
    grant: &Grant,
    review: Option<&Review>,
) -> Option<Unmet> {
    let untouched = grant.scope.untouched.as_deref()?;
    let read = review
        .and_then(|review| review.brief_read.as_ref())
        .and_then(|read| read.answers.as_deref())
        .unwrap_or_default();
    // `None` when a written answer was read, else whether one is written at all.
    let open_answer = |covers: &dyn Fn(&Waiver) -> bool| {
        let mut written = brief
            .answers
            .iter()
            .filter(|answer| covers(answer))
            .peekable();
        let any = written.peek().is_some();
        (!written.any(|answer| read.contains(answer))).then_some(any)
    };
    let mut open = Vec::new();
    let mut unread = true;
    for line in brief
        .asked
        .iter()
        .filter(|line| untouched.contains(&line.touch))
    {
        if let Some(written) = open_answer(&|answer| brief_words::covers(answer, line)) {
            unread &= written;
            open.push(format!(
                "{} line {} ({}): {}",
                line.section,
                line.line,
                line.touch.as_str(),
                crate::brief_check::excerpt(&line.text)
            ));
        }
    }
    if brief.no_kind {
        if let Some(written) = open_answer(&|answer| {
            answer.rule == brief_words::NO_KIND_RULE && answer.section == brief_words::WHOLE_BRIEF
        }) {
            unread &= written;
            open.push("`touches` names paths and no kind".to_string());
        }
    }
    if open.is_empty() {
        return None;
    }
    let rest = open.len().saturating_sub(QUOTED_LINES);
    let rest = if rest == 0 {
        String::new()
    } else {
        format!("; and {rest} more")
    };
    let quoted = open[..open.len().min(QUOTED_LINES)].join("; ");
    let kept: Vec<&str> = untouched.iter().map(|touch| touch.as_str()).collect();
    Some(Unmet {
        unread,
        review_id: review
            .and_then(|review| review.review_id)
            .map(|id| id.to_string()),
        ..Unmet::new(
            "UNANSWERED_WORDS",
            None,
            format!(
                "entry {} of `{KEY}:` keeps [{}] for a person, and {} line(s) of the brief of `{change}` have no answer a plan review read: {quoted}{rest}",
                grant.index,
                kept.join(", "),
                open.len()
            ),
        )
    })
}

/// What the plan reviews of the change still hold against the brief: the `revise` of the latest of `reviews` (those that stand for the
/// brief, newest last), and every blocker finding of any plan review of the change that is not closed.
fn concerns(ctx: &GateContext, change: &ChangeId, reviews: &[&Review]) -> Vec<String> {
    let revise = reviews.last().and_then(|latest| {
        let plan = latest.plan.as_ref()?;
        (plan.verdict != canon_model::PlanVerdict::Approve).then(|| {
            format!(
                "`{change}`: the latest plan review of the brief, round {} by `{}`, says revise",
                plan.round, latest.reviewer
            )
        })
    });
    revise
        .into_iter()
        .chain(
            blockers(ctx, change)
                .open
                .into_iter()
                .map(|(finding, summary)| {
                    format!("`{change}`: blocker finding `{finding}` is open: {summary}")
                }),
        )
        .collect()
}

/// What an approval under a delegation writes for one brief: the owner's name, the words (canon's, or the approver's own under
/// `requires: approver-reading`) and the marker.
#[derive(Debug, Clone)]
pub struct Granted {
    pub approver: String,
    pub note: String,
    pub delegation: ApprovalDelegation,
    /// [`Met::concerns`], said as warnings once the approval stands.
    pub concerns: Vec<String>,
    /// The risks the entry keeps for a person: what a later mark in the brief is held to (0.62.2).
    pub untouched: Vec<Touch>,
}

/// [`check`] for `canon briefs approve --delegated` as `role` and `who`, with the `note` the call gave: what the `Approved:` line
/// records, or the refusal. `named` says the call gave the digest of the text it approves: without it a brief edited since its plan
/// review is refused (`EDITS_UNSHOWN`), the edits named. The note is the approver's under `requires: approver-reading` and refused
/// under `clean-plan-review`, whose words are canon's.
#[expect(clippy::too_many_arguments, reason = "the parts of one delegated call")]
pub fn evaluate(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
    role: Role,
    who: Who<'_>,
    note: Option<&str>,
    named: bool,
) -> Result<Granted, CliError> {
    crate::round_cap::whole_history(ctx, &[change.as_str()])?;
    let grant = standing.grant_for(role, Act::BriefApprove);
    let met = check(ctx, standing, change, brief, grant, Some(who))
        .map_err(|unmet| unmet.error(change))?;
    let grant = grant.expect("`check` refuses a missing entry");
    if let (Some(edits), Some(review), false) = (&met.edits, &met.review, named) {
        return Err(Unmet::new("EDITS_UNSHOWN", Some("/digest"), format!("the brief changed since the plan review the approval rests on (review {}, round {} by `{}`, of the text {}): {edits}; nothing was written. To approve the text as it is now, pass `--digest {change}={}`", review.review_id, review.round, review.reviewer, edits.reviewed, brief.digest)).error(change));
    }
    let edited = met
        .edits
        .as_ref()
        .map_or_default(|edits| format!("; edited since that review: {edits}"));
    let note = match (&met.review, note) {
        (Some(review), None) => format!(
            "clean plan review: round {} approve, no open blocker (review {}){edited}",
            review.round, review.review_id
        ),
        (Some(_), Some(_)) => {
            return Err(crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "the entry requires `{}`, so the words of the approval are canon's and {FLAG} takes no --note",
                    grant.requires.as_str()
                ),
            )
            .reason("VALIDATOR")
            .field("/note")
            .hint(atip::Hint::text("drop --note")))
        }
        (None, Some(note)) => note.to_string(),
        (None, None) => {
            return Err(crate::cli_error::refused(
                "APPROVAL_INVALID",
                format!(
                    "the entry requires `{}`: --note says what the approver read and decided",
                    grant.requires.as_str()
                ),
            )
            .field("/note")
            .hint(atip::Hint::text(format!(
                "read `canon briefs get {change} --body`, then run the call again with --note \"<your words>\""
            ))))
        }
    };
    Ok(Granted {
        approver: grant.approver.clone(),
        note,
        delegation: ApprovalDelegation {
            approver: grant.approver.clone(),
            role: role.as_str().to_string(),
            actor: who.actor.to_string(),
            session: Some(who.session.to_string()),
            policy_digest: standing.policy_digest.clone().unwrap_or_default(),
            requires: grant.requires,
            review_id: met.review.map(|review| review.review_id),
            edits: met.edits,
        },
        concerns: met.concerns,
        untouched: grant.scope.untouched.clone().unwrap_or_default(),
    })
}

/// One entry's readiness for one brief, as `briefs get --json` says it (`data.delegation[]`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The role the entry gives the act to.
    pub to: String,
    /// What the entry requires: a clean plan review, or the approver's own reading (0.61.3).
    pub requires: Requires,
    /// Whether the brief may be approved under the entry now.
    pub ready: bool,
    /// The reason `canon briefs approve --delegated` would refuse with; `null` when ready.
    pub unmet: Option<String>,
    /// The plan review the condition read, `null` before one exists and when the entry takes the approver's own reading.
    pub review_id: Option<String>,
    /// What changed in the brief since that review read it (0.67), when the entry is ready all the same (`review_holds:
    /// later-edits`): the approval names the digest of the text read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edits_since_review: Option<EditsSinceReview>,
}

/// Every valid entry of the policy against the brief of `change` (read as `brief`): [`check`] for each, on its own scope.
pub fn entries(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &BriefFacts,
) -> Vec<Entry> {
    standing
        .brief_grants()
        .map(
            |grant| match check(ctx, standing, change, brief, Some(grant), None) {
                Ok(met) => Entry {
                    to: grant.to.as_str().to_string(),
                    requires: grant.requires,
                    ready: true,
                    unmet: None,
                    review_id: met.review.map(|review| review.review_id),
                    edits_since_review: met.edits,
                },
                Err(unmet) => Entry {
                    to: grant.to.as_str().to_string(),
                    requires: grant.requires,
                    ready: false,
                    unmet: Some(unmet.reason.to_string()),
                    review_id: unmet.review_id,
                    edits_since_review: None,
                },
            },
        )
        .collect()
}

/// What `canon briefs get --body` says to the approver of `change`, whose brief reads `text` (0.67): the sections changed since the
/// plan review a delegated approval would rest on. `None` when no entry in force takes the brief with edits, and once an approval is
/// of the text as it is.
pub(crate) fn edits_note(repo: &Path, change: &ChangeId, text: &str) -> Option<String> {
    if !reviews_hold(repo) {
        return None;
    }
    let ctx = load_context(repo).ok()?;
    if crate::brief::approval_in(repo, &ctx.change_states, change, text).covers_text() {
        return None;
    }
    let facts = BriefFacts::read(&ctx, change, text).ok()?;
    let standing = Standing::read(repo);
    let mut grants = standing.brief_grants();
    grants.find_map(|grant| {
        let met = check(&ctx, &standing, change, &facts, Some(grant), None).ok()?;
        let (review, edits) = (met.review?, met.edits?);
        Some(format!("the brief of `{change}` changed since its plan review (review {}, round {} by `{}`, of the text {}): {edits}; a delegated approval of it names the digest of this text (`--digest {change}={}`)", review.review_id, review.round, review.reviewer, edits.reviewed, facts.digest))
    })
}

/// What the approval judgement reads of a brief (0.53): the digest of its contract and its kind now, and the `touches` it is held
/// to, which are what it lists and what was read of it (0.62). Never from the ledger's `Change` record, which holds the text of the
/// day the change was imported.
#[derive(Debug)]
pub struct BriefFacts {
    pub digest: String,
    pub kind: Kind,
    /// The risk values the scope is judged on; `None` when nothing declares `touches`.
    pub touches: Option<Vec<Touch>>,
    /// The risk values read of the brief that it no longer lists.
    released: Vec<Touch>,
    /// The brief declares an empty `touches` where what was read of it had none.
    declared_since: bool,
    /// The lines that speak of deleting or contacting, the brief's own answers to them, and whether its `touches` names
    /// paths and no kind (0.63.1).
    asked: Vec<Asked>,
    answers: Vec<Waiver>,
    no_kind: bool,
    /// The frontmatter's `workflow`.
    workflow: Option<String>,
    words: Words,
    text: String,
    judge: Judge,
}

impl BriefFacts {
    /// The facts of the brief `text` of `change` in the repository `ctx` was loaded from.
    pub fn read(ctx: &GateContext, change: &ChangeId, text: &str) -> Result<Self, CliError> {
        let repo = ctx.ctx.repo.as_path();
        let (digest, now) = brief_bind::bind(repo, text)?;
        let kind = now.contract.kind;
        let judge = Judge::with_required(repo, change, now.required);
        let held = held_touches(&ctx.change_states, &ctx.reviews, &judge, change, text);
        let (entries, released, declared_since) = match held {
            Held::Nothing => (now.touches, Vec::new(), false),
            Held::Read(held) => {
                let kept = contract::kept_touches(held.as_deref(), now.touches.as_deref());
                let released = risks(contract::released_touches(
                    held.as_deref(),
                    now.touches.as_deref(),
                ));
                // Declaring that nothing is touched is accepted by whoever reads the brief, never by the edit itself.
                let declared_since = held.is_none() && kept.as_ref().is_some_and(Vec::is_empty);
                (kept.filter(|_| !declared_since), released, declared_since)
            }
        };
        let words = Words::read(repo)?;
        let unix = text.replace("\r\n", "\n").replace('\r', "\n");
        let parsed = canon_ingest::brief::parse(&unix);
        Ok(Self {
            digest,
            kind,
            touches: entries.map(|entries| risks(&entries)),
            released,
            declared_since,
            asked: brief_words::asked(&unix, &parsed, &words),
            answers: brief_words::answers(&parsed),
            no_kind: brief_words::names_no_kind(&parsed),
            workflow: now.workflow,
            words,
            text: text.to_string(),
            judge,
        })
    }

    /// Whether the plan review `review` still stands for the brief, and when not, what moved.
    fn standing_of(&self, review: &Review) -> BriefStanding {
        review_standing(&self.judge, review, &self.text)
    }

    /// What a `NO_REVIEW` adds about the newest plan review: the sections changed since it read the brief.
    fn moved_on(&self, newest: &Review) -> String {
        let round = newest.plan.as_ref().map_or(0, |plan| plan.round);
        let why = match self.standing_of(newest) {
            BriefStanding::Changed(changes) => {
                format!("changed since it read the brief: {changes}")
            }
            BriefStanding::Unrecoverable => {
                brief_bind::unrecoverable(self.judge.shallow()).to_string()
            }
            BriefStanding::Stands { .. } => return String::new(),
        };
        format!(
            "; the newest, round {round} by `{}`: {why}",
            newest.reviewer
        )
    }
}

/// The four risk values among `entries`; paths are the workflow triggers' matter.
fn risks<'a>(entries: impl IntoIterator<Item = &'a TouchEntry>) -> Vec<Touch> {
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            TouchEntry::Risk(touch) => Some(*touch),
            TouchEntry::Path(_) => None,
        })
        .collect()
}

/// The risks the brief `text` marks in `touches` that its delegated approval `head` did not read and that its delegation
/// kept for a person when it was given (0.62.2). A later edit of the policy takes none away: the approval records them, and
/// for one that does not (canon before 0.62.2) they are those of the policy it was given under, or every risk once that
/// policy is no longer the one in the repository. A `touches` that does not parse counts as marking every risk.
pub(crate) fn kept_for_a_person(
    repo: &Path,
    judge: &Judge,
    head: &ChangeState,
    delegation: &ApprovalDelegation,
    text: &str,
) -> Vec<Touch> {
    let brief = canon_ingest::brief::parse(text);
    let mut marked = if canon_ingest::brief::touches_unread(&brief, text) {
        Touch::ALL.to_vec()
    } else {
        risks(&contract::touches_of(&brief).unwrap_or_default())
    };
    if marked.is_empty() {
        return marked;
    }
    let approved = head
        .brief_digest
        .as_deref()
        .and_then(|recorded| judge.touches_read(recorded, head.brief_read.as_ref(), text))
        .flatten()
        .unwrap_or_default();
    marked.retain(|touch| !approved.contains(&TouchEntry::Risk(*touch)));
    if marked.is_empty() {
        return marked;
    }
    let kept = head.untouched.clone().unwrap_or_else(|| {
        std::fs::read(repo.join(paths::POLICY_FILE))
            .ok()
            .filter(|bytes| policy_approval::policy_digest(bytes) == delegation.policy_digest)
            .and_then(|_| {
                let grant = read(repo).grants.into_iter().find(|grant| {
                    grant.act == Act::BriefApprove && grant.to.as_str() == delegation.role
                })?;
                Some(grant.scope.untouched.unwrap_or_default())
            })
            .unwrap_or_else(|| Touch::ALL.to_vec())
    });
    marked.retain(|touch| kept.contains(touch));
    marked
}

/// Why the brief of `change` at `brief`, approved under `delegation` and edited since, is outside that role's entry now;
/// `None` while it is inside.
pub(crate) fn outside(
    ctx: &GateContext,
    delegation: &ApprovalDelegation,
    change: &ChangeId,
    brief: &str,
) -> Option<String> {
    let declared = read(&ctx.ctx.repo);
    let grant = declared
        .grants
        .iter()
        .find(|grant| grant.act == Act::BriefApprove && grant.to.as_str() == delegation.role)?;
    let facts = facts_of(ctx, change, brief)?;
    out_of_scope(ctx, grant, change, Some(&facts)).map(|unmet| unmet.message)
}

/// What was read of a brief that holds its `touches` ([`held_touches`]).
#[derive(Debug)]
pub(crate) enum Held {
    /// Nothing holds a list: no approval and no approving plan review that stands, or the text an approval read cannot be had.
    Nothing,
    /// What was read of the brief; `None` when it had no `touches`.
    Read(Option<Vec<TouchEntry>>),
}

/// The `workflow` frontmatter key the approval of a brief read ([`approved_workflow`]).
#[derive(Debug)]
pub(crate) enum ApprovedWorkflow {
    /// No approval stands recorded.
    Unapproved,
    /// What the newest approval read; `None` when it named no workflow.
    Read(Option<String>),
    /// An approval of 0.61 whose text is gone.
    Unrecoverable,
}

/// The `workflow` tag of `change`'s brief as its newest approval read it, void or not (0.62): an edit of the tag counts
/// only once the brief is approved again. `text` is the brief now.
pub(crate) fn approved_workflow(
    states: &[ChangeState],
    judge: &Judge,
    change: &ChangeId,
    text: &str,
) -> ApprovedWorkflow {
    let Some(approval) = newest_approval(states, change) else {
        return ApprovedWorkflow::Unapproved;
    };
    approval
        .brief_digest
        .as_deref()
        .and_then(|recorded| judge.workflow_read(recorded, approval.brief_read.as_ref(), text))
        .map_or(ApprovedWorkflow::Unrecoverable, ApprovedWorkflow::Read)
}

fn newest_approval<'a>(states: &'a [ChangeState], change: &ChangeId) -> Option<&'a ChangeState> {
    states
        .iter()
        .filter(|state| &state.change_id == change && state.state == ChangeDecision::Approved)
        .max_by_key(|state| state.envelope.at)
}

/// The `touches` the brief `text` of `change` is held to by what was read of it (0.62): those of its newest approval, a person's
/// or a delegate's, void or not; with none, those of the newest approving plan review that stands, or, where a review holds through
/// later edits (0.67), of the newest approving one. A plan review never replaces what an approval read. `states` and `reviews` are
/// the ledger's `change_state` and `Review` records.
pub(crate) fn held_touches(
    states: &[ChangeState],
    reviews: &[Review],
    judge: &Judge,
    change: &ChangeId,
    text: &str,
) -> Held {
    if let Some(approval) = newest_approval(states, change) {
        return approval
            .brief_digest
            .as_deref()
            .and_then(|recorded| judge.touches_read(recorded, approval.brief_read.as_ref(), text))
            .map_or(Held::Nothing, Held::Read);
    }
    let mut approving: Vec<&Review> = reviews
        .iter()
        .filter(|review| {
            review.change_id.as_ref() == Some(change)
                && review
                    .plan
                    .as_ref()
                    .is_some_and(|plan| plan.verdict == PlanVerdict::Approve)
        })
        .collect();
    approving.sort_by_key(|review| plan_order(review));
    approving
        .iter()
        .rev()
        .find_map(|review| match review_standing(judge, review, text) {
            BriefStanding::Stands { touches } => Some(touches),
            _ => None,
        })
        .or_else(|| {
            let read = recorded_last(&approving)?.brief_read.as_ref()?;
            reviews_hold(judge.repo()).then(|| read.touches.clone())
        })
        .map_or(Held::Nothing, Held::Read)
}

/// The facts of the brief of `change` at `brief` (a path relative to the repository), as `canon briefs get --body` reads it.
pub fn facts_of(ctx: &GateContext, change: &ChangeId, brief: &str) -> Option<BriefFacts> {
    let text = std::fs::read_to_string(ctx.ctx.repo.join(brief)).ok()?;
    BriefFacts::read(ctx, change, &text).ok()
}

/// The `canon status` steps a delegation gives one brief waiting for approval (`brief`, a path relative to `repo`): the step the state
/// of the plan review calls for, ahead of the human's. Each entry is judged on its own scope (0.53): an entry the brief is outside of gives
/// no step, and a brief outside every entry gets none, so the human's step stays alone. None while no entry stands (an invalid entry, an
/// unapproved policy, no entry).
pub fn steps(
    ctx: &GateContext,
    standing: &Standing,
    change: &ChangeId,
    brief: &str,
) -> Vec<crate::status::NextStep> {
    use crate::status::{NextStep, StepActor};
    if !standing.in_force() {
        return Vec::new();
    }
    let Some(facts) = facts_of(ctx, change, brief) else {
        return Vec::new();
    };
    let id = change.as_str();
    let judged: Vec<(&Grant, Result<Met, Unmet>)> = standing
        .brief_grants()
        .map(|grant| {
            (
                grant,
                check(ctx, standing, change, &facts, Some(grant), None),
            )
        })
        .collect();
    let approvals: Vec<NextStep> = judged
        .iter()
        .filter_map(|(grant, result)| {
            let met = result.as_ref().ok()?;
            let to = grant.to.as_str();
            let (command, why) = match (&met.review, &met.edits) {
                (Some(review), Some(edits)) => (
                    format!("canon briefs get {id} --body"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation), and the latest plan review (round {}, review {}) is an approve that holds through later edits; the brief changed since: {edits}. Read those sections, then record the approval with `canon briefs approve {id} --as {to} --delegated --digest {id}=<the digest it printed>` (your actor id is `--actor <id>`, or CANON_ACTOR when it is set); an edit that spends money or needs a person's hands goes to a new plan review first", grant.approver, review.round, review.review_id),
                ),
                (Some(review), None) => (
                    format!("canon briefs approve {id} --as {to} --delegated"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation), and the latest plan review of the brief (round {}, review {}) is an approve with no open blocker; one call records it, and no human answer is needed (your actor id is `--actor <id>`, or CANON_ACTOR when it is set)", grant.approver, review.round, review.review_id),
                ),
                (None, _) => (
                    format!("canon briefs get {id} --body"),
                    format!("`{id}`: the policy delegates the approval to {to} for {} (delegation) on its own reading, so no plan review and no human answer is needed: read the brief, then record it with `canon briefs approve {id} --as {to} --actor <your actor id> --delegated --note \"<your words>\"`; the actor and the session that wrote the brief are refused", grant.approver),
                ),
            };
            Some(NextStep {
                command,
                why,
                actor: StepActor::Agent,
                role: Some(grant.to),
            })
        })
        .collect();
    if !approvals.is_empty() {
        return approvals;
    }
    let Some(unmet) = judged
        .iter()
        .find_map(|(_, result)| result.as_ref().err().filter(|unmet| !unmet.is_scope()))
    else {
        return Vec::new();
    };
    if unmet.reason == "PERSON_APPROVED" {
        return Vec::new();
    }
    if unmet.reason == "SELF_REVIEW" || unmet.reason == "SAME_SESSION" {
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: format!("`{id}`: {}; an independent reviewer, whose actor and session wrote no version of the brief, reads it, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}", unmet.message),
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if let (true, Some(corrupt)) = (unmet.reason == "UNATTRIBUTED", unmet.corrupt_authors) {
        let repair = match corrupt {
            CorruptAuthors::Unreadable => crate::authors::file_repair_hint(change),
            CorruptAuthors::BadLine(line) => crate::authors::repair_hint(change, line),
        };
        return vec![NextStep {
            command: format!("canon briefs get {id}"),
            why: format!("`{id}`: {}; {repair}", unmet.message),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    if unmet.reason == "UNATTRIBUTED" {
        return vec![NextStep {
            command: format!("canon briefs attribute {id}"),
            why: format!("`{id}`: the policy delegates the approval of the brief (delegation), and no author record of the change carries the brief as it is now; the planner who wrote it records itself with `canon briefs attribute {id} --actor <planner id> --session <its session>` (your actor id is `--actor <id>`, or CANON_ACTOR when it is set; your session id `--session <id>`, or CANON_SESSION); the brief's text does not change, so a plan review bound to it stays valid"),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    if unmet.reason == "EDITS_NEED_REVIEW" {
        let (round, cap) = next_round_call(ctx, change);
        let review = format!("an independent reviewer, in another session, reads `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}");
        return vec![if unmet.unread {
            NextStep {
                command: format!("canon briefs get {id} --body"),
                why: format!("`{id}`: {}; {review}", unmet.message),
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
            }
        } else {
            NextStep {
                command: format!("canon briefs check {id}"),
                why: format!("`{id}`: {}; write `touches` in the frontmatter{} (`[]` for none of the four), then {review}", unmet.message, crate::served::in_brief(id)),
                actor: StepActor::Agent,
                role: Some(Role::Planner),
            }
        }];
    }
    if unmet.reason == "UNANSWERED_WORDS" {
        let (round, cap) = next_round_call(ctx, change);
        let review = format!("an independent reviewer, in another session, reads `canon briefs get {id} --body` and records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}");
        return vec![if unmet.unread {
            NextStep {
                command: format!("canon briefs get {id} --body"),
                why: format!("`{id}`: {}; the brief answers them, and no review has read the answers: {review}", unmet.message),
                actor: StepActor::Agent,
                role: Some(Role::Reviewer),
            }
        } else {
            NextStep {
                command: format!("canon briefs check {id}"),
                why: format!("`{id}`: {}; answer each in the brief{} (a `waive` entry with `match` and `reason`, or the kind in `touches`, which leaves the brief to a person), then {review}", unmet.message, crate::served::in_brief(id)),
                actor: StepActor::Agent,
                role: Some(Role::Planner),
            }
        }];
    }
    if unmet.reason == "NO_REVIEW" {
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: {
                let (round, cap) = next_round_call(ctx, change);
                format!("`{id}`: the policy delegates the approval of the brief (delegation) to an independent plan review, and no review is bound to the brief as it is now: a reviewer in a separate session reads it, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise` and each finding with `canon findings create --change {id} --review <review id> --severity blocker|should-fix|note` (P0 and P1 are blocker, P2 should-fix, P3 note){cap}")
            },
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if unmet.reason == "OPEN_BLOCKER" && unmet.unread {
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon briefs get {id} --body"),
            why: format!("`{id}`: {}; an independent reviewer, in another session, reads the brief, then records `canon reviews brief {id} --actor <reviewer id> --session <its session> {round} --verdict approve|revise`{cap}", unmet.message),
            actor: StepActor::Agent,
            role: Some(Role::Reviewer),
        }];
    }
    if unmet.reason == "OPEN_BLOCKER" {
        // The latest review approves, so closing what it left open is all there is to do while the contract stays.
        let (round, cap) = next_round_call(ctx, change);
        return vec![NextStep {
            command: format!("canon findings list --change {id} --open"),
            why: format!("`{id}`: the delegated approval waits for an open blocker ({}); fix what each names and close it (`canon findings close {id}_<n>_<k> --disposition fixed`), or a reviewer closes it as rejected; the approving review still counts while the contract stays as it is, and after an edit of it an independent reviewer records the next round with `canon reviews brief {id} {round}`{cap}", unmet.message),
            actor: StepActor::Agent,
            role: Some(Role::Planner),
        }];
    }
    vec![NextStep {
        command: format!("canon briefs check {id}"),
        why: {
            let (round, cap) = next_round_call(ctx, change);
            let last = last_round(ctx, change);
            // A revise still standing is one the brief's contract did not move since: its fix, if made, was outside it.
            let outside = if unmet.reason == "REVIEW_REVISE" {
                "; after a revise over text outside the contract (Materials, a waive, other frontmatter) the verdict stands through the fix, so the reviewer closes the findings and records that next round"
            } else {
                ""
            };
            format!("`{id}`: the plan review does not clear the brief for the delegated approval ({}: {}); fix the brief{} for each blocker finding (`canon findings list {id}`), close the findings, run `canon briefs check {id}`, then an independent reviewer in a new session records the next round with `canon reviews brief {id} {round}`{outside}; if P0 or P1 findings remain after round {last}, stop and report to the owner{cap}", unmet.reason, unmet.message, crate::served::in_brief(id))
        },
        actor: StepActor::Agent,
        role: Some(Role::Planner),
    }]
}

/// The warnings `canon status` and `canon init-check` say about `delegation:` of the policy at `repo`: one `DELEGATION_INVALID` per
/// entry (or for the key) that gives no authority, with the entry's position as `field`.
pub fn warnings(repo: &Path) -> Vec<crate::json_out::Warning> {
    read(repo)
        .problems
        .into_iter()
        .map(|problem| {
            let mut warning = crate::json_out::Warning::new("DELEGATION_INVALID", format!("`{KEY}` in {}: {}; it gives no authority until the key is fixed and a human approves the policy with `canon policy approve`", paths::POLICY_FILE, problem.message));
            warning.field = Some(problem.field);
            warning
        })
        .collect()
}
