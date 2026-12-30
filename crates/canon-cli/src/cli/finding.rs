//! `canon findings` — the clap tree of the group.

use super::PromoteArgs;
use canon_model::{ChangeId, ReviewId, RoleId, ScenarioId};
use clap::{Args, Subcommand};

#[derive(Debug, Subcommand)]
pub enum FindingCommand {
    /// Record one code-review finding (promoted in the same run under `write: { promote: auto }` or with --promote; under `write.promote: manual`, commit it with `canon gate promote`)
    #[command(
        after_help = "RECORDED OBSERVATION, NOT PROOF. canon does not verify that the defect\nexisted, that it was real, that it was fixed, or that --introduced-rev names\nthe commit that actually caused it. This records that a named reviewer, at a\nstamped time, RAISED this finding against this change.\n\nAn agent that can run this command can record its own review round, with its\nown severities: the author of a finding and its beneficiary are the same\nparty, with no signature and no second party — the same gap `canon evidence\nadd` states about attestations.\n\nWhat canon does NOT check:\n  - --summary, against the diff, the code, or the review transcript. The\n    record is identical whether the defect was real, misdiagnosed, or invented\n  - --resolution-rev: resolved to a full commit sha, existence only; the\n    commit's message and diff are never read. `--disposition fixed` records\n    that someone SAID this commit closed it, not that it did\n  - --introduced-rev: never verified, and never guessed (below)\n  - --rev: optional, because most rounds review an uncommitted\n    working tree. When absent, canon does not infer one\n  - whether a finding is right. canon gates on one all the same: a blocker\n    that is still `open`, or `fixed` with no fresh evidence after the fix, is\n    an `open-blocker` violation of `canon gate check` and the ship guard\n\nWhat the record IS good for:\n  - attribution: an append-only row naming who raised what, in which round,\n    against which change, at which severity and disposition. Before this\n    command, a review round left nothing at all once its transcript was gone\n  - a DERIVED count that stops being typed from memory. v0.4.0's release note\n    hand-typed its issue counts into a published tag and got them wrong; that\n    is why this command exists. No count is quoted here and none is asserted\n    in its place -- read them off the 'Review rounds' panel in\n    .canon/REPORT.md or the dashboard, which derive them from these records\n\n--introduced-rev must be SOURCED:\n  Set it only when the introducing commit was actually established — someone\n  read the diff, or the fixing commit names it. Never from timing, commit\n  adjacency, or `git blame`. A new blocker or should-fix must name the commit with --introduced-rev or\n  say it is not known with --introduced-unknown (a note needs neither); with\n  neither it is refused, and both together are refused. --introduced-unknown\n  is the correct record when the commit was not established, not an\n  incomplete one. Not naming a commit means UNSOURCED, never 'no cause'; a\n  guessed value would inflate the exact number this command exists to make\n  trustworthy.\n\nWhat a derived fix-of-fix count MEANS, stated here word for word as every\nother surface states it (canon_report::render::FIX_OF_FIX_MEANING) rather\nthan paraphrased, because paraphrase is how the previous wording went wrong\non seven surfaces at once:\n\n  `fix_of_fix` bounds NOTHING — not from below, not from above: it\n  UNDER-counts, because an unsourced finding is never counted and a fix in\n  one change that breaks something first found while reviewing a DIFFERENT\n  change is not counted at all; it OVER-counts, because a `resolution_sha`\n  commit may carry work BEYOND the fix and every finding recording that\n  commit is counted regardless; and for any individual match the data cannot\n  say whether the fix or the other work in that commit introduced the\n  defect.\n\nFix-of-fix is DERIVED, never recorded: a finding is one when its\nintroduced_by equals an EARLIER finding's resolution_sha (lower round/seq in\nthe same change). There is no flag for it and there will not be one — a flag\nwould relocate the hand-typing from the release notes into the record.\n\n--seq is REQUIRED, never auto-assigned: two concurrent adds would read the\nsame highest seq and both pick the next one, landing two records under one\nfinding's identity and inflating the count. An already-occupied\n(--change, --round, --seq) is refused, naming it.\n\nRefused before anything is staged:\n  - a blocker or should-fix with neither --introduced-rev nor\n    --introduced-unknown, and --introduced-rev together with --introduced-unknown\n  - a --review that no review in the ledger or the archive carries\n  - --disposition fixed with no --resolution-rev, and --resolution-rev with\n    any other disposition\n  - a line separator in --summary, --file-ref or --actor: a\n    finding is rendered as ONE row, so a separator appends a second row that\n    no record backs\n\nThe loop:\n  canon findings create ...     Record a Finding (promoted in the same run under\n                            `write: { promote: auto }`, which `canon init` writes)\nUnder `write.promote: manual` (no `write:` key), run `canon gate promote` to\ncommit it."
    )]
    #[command(name = "create")]
    Add(Box<FindingAddArgs>),
    /// Move an already-committed finding's disposition (promoted in the same run under `write: { promote: auto }` or with --promote; under `write.promote: manual`, commit it with `canon gate promote`)
    #[command(
        after_help = "A finding is raised `open` and later closed. This is the ONLY way to record\nthat second state: `canon findings create` refuses an occupied natural key,\nbecause two DIFFERENT findings under one (change, round, seq) are two\nreviewers' work collapsed into one identity.\n\nWhat it changes: the disposition, `resolution_sha` with it, and the closing\n--reason (required for rejected and deferred). NOTHING else.\nSeverity, reviewer, summary, --rev, --introduced-rev and --file-ref\nare READ from the committed record and copied byte-identically — this command\ncannot edit them, and no command can. A finding recorded wrongly stays\nwrongly recorded; that is the append-only ledger working, not a gap.\n\nThe committed record STAYS. This appends a second version at the same\nnatural key, and the pair IS the history: `open` at one instant, `fixed` at\nanother, each with its own author and timestamp. Every reader folds by\nnatural key to the latest version, so the finding is still counted once.\n\n`canon gate promote` re-derives the transition rule itself before committing\nthe second version, so a hand-written body must clear the same bar.\n\nExamples:\n  canon findings close s44-spec-derived-worklist_1_1 \\\n      --disposition fixed --resolution-rev $(git rev-parse HEAD)\n  canon findings close s44-spec-derived-worklist_1_9 \\\n      --disposition rejected --reason \"not a defect\""
    )]
    Close(FindingCloseArgs),
    /// List a change's committed findings at their latest version: round, seq, severity, disposition, reviewer and summary
    List(FindingListArgs),
    /// Settle committed findings whose change or review is gone: the bare run lists each one with its missing source and a digest; --commit records one finding_settlement per finding, all or none. No finding record changes
    Settle(FindingSettleArgs),
}

/// The flags of `findings settle`.
#[derive(Debug, Args)]
pub struct FindingSettleArgs {
    /// Narrow the list to references to this missing change (repeatable)
    #[arg(long = "missing-change", value_name = "CHANGE_ID", value_parser = crate::finding::parse_change_id)]
    pub change_ids: Vec<ChangeId>,
    /// Narrow the list to references to this missing review (repeatable), or 8 or more digits of its short number
    #[arg(long = "missing-review", value_name = "REVIEW_ID", value_parser = crate::finding::parse_review_id)]
    pub review_ids: Vec<ReviewId>,
    /// Why the findings are settled (one line, one reason for every finding of the call); required with --commit
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    #[command(flatten)]
    pub decision: crate::cli::DecisionArgs,
    #[command(flatten)]
    pub safety: crate::cli::SafetyArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FindingAddArgs {
    /// The change under review (e.g. s43-findings-are-records) — first component of the natural key
    #[arg(long = "change", value_parser = crate::finding::parse_change_id, value_name = "CHANGE_ID")]
    pub change_id: ChangeId,
    /// Which review round on this change raised it (1-based)
    #[arg(long, value_name = "N")]
    pub round: u32,
    /// This finding's index within the round (1-based). Required, never auto-assigned; a collision is refused
    #[arg(long, value_name = "N")]
    pub seq: u32,
    /// blocker / should-fix / note — the reviewer's own judgement, never a score canon derives
    #[arg(long, value_parser = crate::finding::severity_parser(), value_name = "SEVERITY")]
    pub severity: canon_model::FindingSeverity,
    /// open / fixed / rejected / deferred (fixed records --resolution-rev, default HEAD, and only fixed may carry one)
    #[arg(long, default_value = "open", value_parser = crate::finding::disposition_parser(), value_name = "DISPOSITION")]
    pub disposition: canon_model::FindingDisposition,
    /// The reviewer who raised it, recorded as the finding's reviewer and author. One line of text: the white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long = "actor", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// One line of what the finding IS, in the reviewer's own words. NEVER checked against the code. The white space around it is trimmed; a control character or line break inside it is refused
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub summary: String,
    #[command(flatten)]
    pub rev: crate::cli::RevArgs,
    /// The commit that closed it, any git revision (resolved to the full sha, with the code tree it saw). Permitted only with --disposition fixed, where it defaults to HEAD. Existence only; canon never reads the commit's message or diff
    #[arg(long, value_name = "REV")]
    pub resolution_rev: Option<String>,
    /// The SOURCED introducing commit, any git revision (resolved to the full sha). Leave it unset when it is not known, never guess (see --help). Existence only; canon never reads the commit's message or diff
    #[arg(long, value_name = "REV", value_parser = crate::finding::accept_introduced_rev)]
    pub introduced_rev: Option<String>,
    /// Say the introducing commit is not known, instead of --introduced-rev. A new blocker or should-fix needs one of the two; a note needs neither. Stored in its own field, never in the commit slot
    #[arg(long)]
    pub introduced_unknown: bool,
    /// The review this finding came out of: the review id `canon reviews scenario` or `canon reviews change` printed, or 8 or more digits of its short number. Refused when no review in the ledger or the archive carries it; a close copies it
    #[arg(long = "review", value_name = "REVIEW_ID", value_parser = crate::finding::parse_review_id)]
    pub review_id: Option<ReviewId>,
    /// The human's decision that lets a round past the policy's review round cap (`review-rounds`) be written: one line, the decision ticket `GT-<number>` (`gt-` is recorded as `GT-`), `MEM-<id>` or an `https://` URL. Stored with the actor as `escalation`, and a close keeps it; refused when the round is within the cap or the policy sets no cap. A round lower than one already recorded in the finding's stage is refused with or without it
    #[arg(long, value_name = "REF", value_parser = crate::round_cap::parse_escalation)]
    pub escalation: Option<String>,
    /// Where in the tree: plain `path/to/file.rs` or ranged `path/to/file.rs:120` / `path/to/file.rs:120-134` (ranged citations are quoted against --rev; line breaks refused)
    #[arg(long, value_name = "TEXT")]
    pub file_ref: Option<String>,
    /// RFC 6901 JSON Pointer target inside a committed newest-generation record (`<record-path>#<json-pointer>`, 0.58a F5)
    #[arg(long, value_name = "POINTER")]
    pub pointer: Option<String>,
    /// Command that reproduces the defect (one line; carried over on close)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub repro_cmd: Option<String>,
    /// What was observed when reproducing the defect (one line; carried over on close)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub observed: Option<String>,
    /// What was expected instead (one line; carried over on close)
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub expected_outcome: Option<String>,
    /// A scenario this finding is about (repeatable). After a `fixed` close, fresh evidence for these scenarios alone re-verifies the fix; with none named, every evidenced scenario of the subject does. Each must be a scenario the index knows; a close inherits the list
    #[arg(long = "scenario", value_parser = crate::review::parse_scenario_id, value_name = "SCENARIO_ID")]
    pub scenario_ids: Vec<ScenarioId>,
    /// Attribution only, `reviewer` when not given — unlike `canon evidence add`, no partition key derives from it. A blocker recorded as already fixed counts as read by its reviewer only when the role is declared (here, with --as or CANON_ROLE)
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The authoring session (recorded as actor.session_id)
    #[arg(long = "session", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FindingCloseArgs {
    /// The finding, `<change>_<round>_<seq>`: the change under review, the review round that raised it and its index within the round (both 1-based), the key `findings list` and `trace` show
    #[arg(id = "id", value_name = "ID", value_parser = crate::finding::parse_finding_key)]
    pub key: crate::finding::FindingKey,
    /// Where it lands: fixed / rejected / deferred (`open` is refused: a defect that came back is a new finding). fixed records --resolution-rev, default HEAD, and only fixed may carry one
    #[arg(long, value_parser = crate::finding::close_disposition_parser(), value_name = "DISPOSITION")]
    pub disposition: canon_model::FindingDisposition,
    /// The commit that closed it, any git revision (resolved to the full sha, with the code tree it saw). Permitted only with --disposition fixed, where it defaults to HEAD. Existence only; canon never reads the commit's message or diff
    #[arg(long, value_name = "REV")]
    pub resolution_rev: Option<String>,
    /// Why it was closed, one line. Required for rejected and deferred, optional for fixed; stored on the closing version and shown by `findings list`
    #[arg(long, value_name = "TEXT", value_parser = crate::cli::trimmed)]
    pub reason: Option<String>,
    /// The actor recorded as authoring the TRANSITION — not the original finding's author, which is preserved on the record this supersedes
    #[arg(long = "actor", default_value = "canon", value_name = "ACTOR_ID", value_parser = crate::cli::trimmed)]
    pub actor_id: String,
    /// The role the close is recorded under: the declared one (--as, CANON_ROLE), and --role only when it names that role or none is declared; no role is recorded when neither is given. Only a reviewer closes as rejected or deferred: with no role, or another one, the call is refused
    #[arg(long, value_parser = crate::retrieve::parse_role, value_name = "ROLE")]
    pub role: Option<RoleId>,
    /// The session that authored the TRANSITION (recorded as actor.session_id): --session, else the CANON_SESSION environment variable, else the harness's own (PI_SESSION_ID, CLAUDE_SESSION_ID or ANTIGRAVITY_CONVERSATION_ID). A session that recorded evidence of what another session's blocker is about cannot close it as rejected or deferred; a reviewer started from the author's harness names its own
    #[arg(long = "session", env = "CANON_SESSION", value_parser = crate::review::parse_session_id, value_name = "SESSION_ID")]
    pub session_id: Option<canon_model::SessionId>,
    #[command(flatten)]
    pub workflow_tag: crate::cli::workflow::WorkflowTagArgs,
    #[command(flatten)]
    pub promote: PromoteArgs,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[arg(from_global)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FindingListArgs {
    /// The change whose findings to list
    #[arg(long = "change", value_parser = crate::finding::parse_change_id, value_name = "CHANGE_ID")]
    pub change_id: ChangeId,
    /// Only findings whose current disposition is open
    #[arg(long)]
    pub open: bool,
    #[arg(from_global)]
    pub json: bool,
    #[command(flatten)]
    pub repo: crate::cli::RepoArgs,
    #[command(flatten)]
    pub page: crate::paging::PageFlags,
    /// With --json, keep only these members of each finding (comma-separated field paths: severity, disposition, reviewer, summary, resolutionSha, fileRef, reproCmd, observed, expectedOutcome, reason, closedBy, closedRole; round and seq are always kept)
    #[arg(long, value_name = "FIELDS", value_delimiter = ',')]
    pub fields: Vec<String>,
}
