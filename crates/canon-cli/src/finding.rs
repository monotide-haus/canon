//! `canon findings create` (s43 `findings-are-records`, task group 2): the
//! AUTHORING surface for `RecordKind::Finding`.
//!
//! # Why this command exists
//! v0.4.0 shipped after a long run of code-review rounds. Canon
//! recorded none of their findings — `canon_ingest::artifact_adapter`'s
//! `ArtifactEventKind::CodeReviewFinding` recognised them on the way to
//! a verdict and then had nowhere to put them. So the release summary's
//! issue counts were typed from memory into a git tag, and they were
//! wrong. Nothing caught it, because canon gates `EvidenceRecord`s and
//! checkboxes, and a narrative claim in a tag is ungated prose.
//!
//! No number from that tag is repeated here, and none is asserted in
//! its place. The counts live in `mart_review_rounds`, read off
//! `.canon/REPORT.md`'s "Review rounds" panel or the dashboard's — a
//! command built to stop hand-typed release metrics has no business
//! shipping one in its own help, and s43 round 2 (finding 4) found this
//! doc and the `--help` text below both doing exactly that, with a
//! number that was itself wrong.
//!
//! This command is one half of the fix. It does not lint prose. It
//! makes the number DERIVABLE, so that the next release note is written
//! by reading a generated table instead of by remembering.
//!
//! # What a record from here IS: a RECORDED OBSERVATION
//! Not proof of anything. Canon does not verify that the defect
//! existed, that it was real, that it was fixed, or that
//! `--introduced-rev` names the commit that actually caused it. State it
//! the blunt way, in the register `canon evidence add` set for
//! attestations (`crate::evidence`'s module doc), because this command
//! exists precisely because an unsupported claim shipped:
//!
//! - **`--summary` is whatever the author typed.** Canon does not read
//!   the diff, the review transcript, or the code. A finding saying
//!   "teardown races HMR" is recorded identically whether that race is
//!   real, misdiagnosed, or invented.
//! - **`--disposition fixed --resolution-rev <sha>` is not evidence the
//!   defect was fixed.** Canon never resolves the sha, never reads that
//!   commit, and never checks that it touches anything the finding
//!   mentions. It records that someone SAID this commit closed it.
//! - **`--introduced-rev` is not causation.** It is the author's sourced
//!   claim about which commit introduced the defect. Canon cannot check
//!   it, and deliberately never guesses it (below).
//! - **The author and the beneficiary are the same party**, exactly as
//!   in `canon evidence add`: an agent that can run this command can
//!   record its own review round, with its own severities.
//!
//! What the record IS good for, and it is worth having:
//! **attribution** — a permanent, append-only row naming who raised
//! what, in which round, against which change, with which disposition —
//! and a **derived count** that stops being typed from memory. Both are
//! a strict improvement on a review round's findings evaporating with
//! its transcript. Neither is verification.
//!
//! # A defect the author found in its own work
//! Record it like any other: `--actor` and `--actor` name the
//! author itself. Nothing refuses a finding whose reviewer is also the
//! change's implementer or evidence actor, and none should: hiding a
//! defect because nobody else saw it is exactly how a review round looks
//! cleaner than it was. An open `blocker` the author raised blocks under
//! `require_review.block_on_findings` like one a reviewer raised.
//! `--introduced-rev` is not where "the author found it" goes: it names
//! the commit that introduced the defect, so `--introduced-rev self` is
//! refused with a pointer to `--actor`.
//!
//! # `--introduced-rev` must be SOURCED, and unset is the CORRECT answer
//! This is the decision the CLI is where a user makes, so it is where
//! the guidance belongs. Set `--introduced-rev` only when the
//! introducing commit was actually established — someone read the diff,
//! or the fixing commit's own message names it. Do NOT set it from
//! timing, commit adjacency, `git blame` output, or "it was probably
//! the last thing that touched this file". Leaving it unset is not an
//! incomplete record; it is the accurate one, and canon-model
//! deliberately offers no "guess it" constructor.
//!
//! The consequence, which every consumer must repeat: `None` means
//! UNSOURCED, never "no cause". A guessed value would inflate exactly
//! the number this change exists to make trustworthy — which would be
//! the same failure as the one in the tag, relocated from prose into a
//! record where it would look authoritative.
//!
//! # A NEW defect finding names its commit or says it is unknown (0.30)
//! `canon findings create` refuses a new `blocker` or `should-fix` that has
//! neither `--introduced-rev` nor `--introduced-unknown` (`FINDING_INTRODUCED_REQUIRED`):
//! a recorded "not known" is information, a silent blank is not, and most
//! findings in canon's own ledger had a blank. A note needs neither.
//! `--introduced-unknown` is stored in its own field and never in the commit
//! slot, so a derived count still reads such a finding as unsourced; the two
//! options together are refused. The rule is `add`'s alone: `close` copies
//! both fields and is never blocked by their absence, so a finding written
//! by 0.29 still closes.
//!
//! # `--review` ties a finding to the review it came out of (0.30)
//! The id is the ULID `canon reviews scenario|change` printed. `add` refuses an
//! id that no review in the ledger or the archive carries
//! (`FINDING_REVIEW_NOT_FOUND`), so a finding can never point at nothing the
//! moment it is written; `close` copies it. A finding without one is valid.
//!
//! What a derived fix-of-fix count MEANS is one sentence, stated here
//! exactly as `canon_report::render::FIX_OF_FIX_MEANING` states it and
//! as every other surface repeats it — verbatim, never paraphrased,
//! because paraphrase is how the previous wording went wrong on seven
//! surfaces at once: this doc asserted a one-directional bound, and it
//! was wrong in the direction it did not name. The retired word is not
//! repeated here; `FIX_OF_FIX_MEANING`'s own doc records the history.
//!
//! `fix_of_fix` bounds NOTHING — not from below, not from above: it
//! UNDER-counts, because an unsourced finding is never counted and a
//! fix in one change that breaks something first found while reviewing
//! a DIFFERENT change is not counted at all; it OVER-counts, because a
//! `resolution_sha` commit may carry work BEYOND the fix and every
//! finding recording that commit is counted regardless; and for any
//! individual match the data cannot say whether the fix or the other
//! work in that commit introduced the defect.
//!
//! # Fix-of-fix is DERIVED here too — this command cannot record it
//! There is no `--fix-of-fix` flag and there will not be one. A finding
//! is a fix-of-fix when its `introduced_by` equals some EARLIER
//! finding's `resolution_sha` (earlier = lower `(round, seq)` within the
//! same `change_id`); the join computes it, nobody labels it. A flag
//! here would merely relocate the hand-typing from the release notes
//! into the record.
//!
//! # Staged, then promoted — but NOT for the reason evidence is
//! [`run_add`] writes to `crate::gate::evidence_staging_dir`, which
//! `canon gate promote` drains (`canon_gate::STAGED_KINDS` registers
//! `Finding` under `canon_gate::StagedAssignment::Nothing`). The loop:
//!
//! ```text
//! canon findings create --change <c> --round <n> --seq <n> ...
//! canon gate promote
//! ```
//!
//! `canon evidence add` stages because `EvidenceRecord.run_seq` does not
//! exist until promotion assigns it. That reason does NOT apply here: a
//! `Finding`'s natural key is `{change_id}__{round}__{seq}`, complete
//! the moment it is authored, and promotion commits the staged body
//! unchanged. What staging buys a finding instead is RE-VALIDATION
//! (`staging.read()` runs `canon_store::partition::validate_body`, whose
//! `Finding` arm is `Finding::from_body`) and batch atomicity for
//! an author staging a whole round before committing any of it. Stated
//! because the next reader will otherwise assume it mirrors evidence's
//! reason, and it does not.
//!
//! # `--seq` is REQUIRED, and a collision is refused HERE and enforced at PROMOTE
//! Auto-assigning `seq` from the highest existing one in
//! `(change_id, round)` would be friendlier and is the wrong trade.
//! Two concurrent adds (the normal case in this repo, which reviews in
//! parallel) both read the same maximum and both pick `N+1`. Their
//! bodies differ, so they resolve to two DIFFERENT files under the SAME
//! natural key, and the corpus then carries two distinct findings each
//! claiming to be round `r` finding `N+1` — one of which every reader
//! that folds by natural key silently drops. A race that quietly loses
//! a reviewer's finding is not a friendliness win.
//!
//! Required is also the more USEFUL option: a review artifact already
//! numbers its findings, so `--seq` is transcription rather than
//! invention, and an explicit seq means a ledger row can be matched
//! back against the artifact it came from. Under auto-assignment `seq`
//! would only record insertion order and carry no meaning at all.
//!
//! [`run_add`] also refuses a `(change_id, round, seq)` that any
//! readable staged or committed record already occupies, naming the
//! occupant — and that refusal is a DIAGNOSTIC, not the defence. s43
//! round 1 caught the earlier claim that it was: the occupancy scan
//! ([`occupied_by`]) and the `staging.write` below are two separate
//! steps with no lock between them, so two concurrent adds both observe
//! a free key, write two different bodies to two different paths (the
//! content digest is in the filename, so `GitTier::write`'s
//! duplicate-PATH check does not fire), and both succeed. No amount of
//! rescanning here closes that; a check that runs before a write it
//! does not hold a lock over can only ever narrow the window.
//!
//! Uniqueness is therefore ENFORCED where records become durable:
//! `canon_gate::promote`'s `NaturalKeyRule::Unique` reads both tiers
//! and refuses a second, DIFFERENT body at an occupied key, leaving it
//! staged and named for a human rather than committing it. What THIS
//! check buys is the fast, well-worded refusal for the ordinary
//! sequential case — the one an author hits by mis-transcribing a seq,
//! which is far more common than the race — at the moment the author
//! can still fix it, instead of two commands later.
//!
//! # A finding is raised open and CLOSED later: `canon findings close`
//! The uniqueness rule above says what a second body at an occupied key
//! must not be. It leaves open what a second body legitimately IS — and
//! there is exactly one such body: the same finding, transitioned.
//!
//! A finding's life is `open` → `fixed`/`rejected`/`deferred`, and
//! every reader folds by natural key to the LATEST version precisely so
//! the disposition columns report the state NOW. Until [`run_close`]
//! there was no way to author that second version at all, so a repo
//! that recorded its findings at review time — the honest moment, while
//! the reviewer still has them — could never record that it fixed them.
//! The disposition columns could only ever report the state each
//! finding was BORN in, and `.canon/REPORT.md`'s own prose about
//! folding an `open` finding to `fixed` described a state the CLI
//! structurally could not produce.
//!
//! [`run_close`] is a separate verb rather than a flag on [`run_add`]
//! for one structural reason: it READS the committed record and copies
//! every content field, so a close CANNOT alter the severity, the
//! reviewer, the summary, or either sourced sha. Re-typing them on
//! `add` would turn a typo into promote's "two records under one
//! identity" refusal — the correct refusal for the wrong reason. A
//! finding recorded wrongly stays wrongly recorded; that is the
//! append-only ledger working, not a gap.
//!
//! The exemption is enforced at the AUTHORITY, not here:
//! `canon_gate::promote` re-derives
//! `canon_model::Finding::is_disposition_transition_of` against the
//! CURRENT committed version before admitting the append, so a
//! hand-written body must clear the same bar as this command's output.
//!
//! # Reading them back: `canon findings list` (0.18, #34)
//! [`run_list`] prints a change's committed findings at their latest
//! version — round, seq, severity, disposition, reviewer, summary —
//! optionally only the open ones, or as JSON. Before it, a reviewer
//! looking for the next free seq or the open blockers grepped ledger
//! JSON, and one such loop read the wrong file.
//!
//! # Line breaks are refused, not escaped
//! `--summary`, `--actor`, `--file-ref` and `--actor` are the
//! free-text fields of this record — the ones with no grammar
//! constraining them — and they are what a rendered finding row is
//! built from. A row is ONE line, so a line separator in any of them
//! does not produce a longer row; it produces a SECOND row, which no
//! record backs. s42's review found this exact vector against
//! `canon evidence add --summary`, where `$'ok\n- [x] 9.9 Forged task'`
//! appended a fully checked task row.
//!
//! Refused at the authoring boundary rather than escaped at each
//! renderer: there is no escaping that makes a two-line finding summary
//! meaningful in a one-line row, silently rewriting a reviewer's words
//! is worse than refusing them, and a refusal here holds for every
//! consumer instead of being re-derived correctly by each one.
//!
//! The character set is IMPORTED —
//! `canon_ingest::task_rows::first_row_line_break` over
//! `ROW_LINE_BREAKS`, the identical predicate `canon evidence add` and
//! `canon_ingest::reject_multi_line_note` use. Never restated here: two
//! copies of a "which characters break a row" set are two copies that
//! can disagree, and the one that disagrees is the one that lets a
//! forged row through.
//!
//! # A named commit is resolved by git (0.28 D7b)
//! `--rev`, `--resolution-rev` and `--introduced-rev` take any git
//! revision (`HEAD~1`, a branch, a tag, a short sha) and are resolved
//! with [`crate::git_rev`]: `git rev-parse --verify <rev>^{commit}`, the
//! FULL sha is recorded, and a revision git cannot resolve (also: outside
//! a git work tree, or in a repo with no commit) is `COMMIT_REQUIRED`, exit 2.
//! `--rev` and `--resolution-rev` also record the code tree they saw
//! (`code_tree`, `resolution_code_tree`) and `worktree_dirty`: the
//! default `HEAD` is the working tree as it stands, so a round that
//! reviewed uncommitted code is recorded, never refused. Only
//! `--introduced-rev` has no default: it must be sourced, never guessed.
//! Canon never reads a commit's message, diff or files.
//!
//! # Coherence is enforced by the TYPE; this command adds the diagnostic
//! `FindingDisposition::Fixed` is unreachable without a closing sha on
//! every construction path canon-model has — `Finding::fixed_by` is the
//! only constructor that sets it, `rejected`/`deferred` clear
//! `resolution_sha`, the pair is PRIVATE so no clone-and-mutate reaches
//! it, and `Finding`'s hand-written `Deserialize` re-checks it. So an
//! incoherent record is unconstructible through the API [`run_add`]
//! builds with, and there is deliberately NO second coherence check
//! here that could drift from `Finding::check_coherence`. What this
//! command adds is the LOUD, early diagnostic: a `--resolution-rev`
//! alongside any disposition but `fixed` is refused by name before
//! anything is staged, rather than surfacing two commands later as a
//! `malformed` record. `fixed` takes `--resolution-rev` or its default
//! `HEAD`, so it can no longer lack a commit.
//!
//! # Exit-code contract
//! `0` staged; `2` usage-or-infra (a malformed flag combination, a line
//! separator in a free-text field, an empty required field, a sha this
//! repository does not hold, an occupied natural key, a tier write
//! failure). A malformed SHA never reaches [`run_add`] at all —
//! [`parse_commit`] is a clap `value_parser`, so clap refuses it by flag
//! name and grammar and exits `2` before this module runs.
//!
//! There is deliberately no `1`. `crate::evidence` grades `1` for "the
//! authored record would be gate-red", and no gate consumes findings:
//! grading a code nothing can produce would be a claim about a check
//! that does not exist.

use canon_gate::history::archived_findings;
use canon_gate::review_gate::{active_require_review, closed_after_reading, session_attested};
use canon_gate::{GateContext, GateCtx};
use canon_ingest::task_rows::first_row_line_break;
use canon_model::{
    Actor, ChangeId, Envelope, Finding, FindingDisposition, FindingSeverity, FindingStage,
    FirstFixed, RawRecord, RecordKind, ReviewId, RoleId, ScenarioId, SessionId, Sha,
};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::partition::{content_digest, resolve_partition};
use canon_store::snapshot::Snapshot;
use canon_store::tier::{RawWrite, Tier, TierQuery};
use chrono::Utc;
use schemars::JsonSchema;
use serde::Serialize;
use std::cell::LazyCell;
use std::path::Path;

use crate::advisory::Tolerance;
use crate::cli_error::{CliError, CliErrorExt as _};
use crate::context::resolve_repo_root;
use crate::gate::evidence_staging_dir;
use crate::record_scope::Scope;

/// `--severity`'s accepted values, in blocking order: `blocker` must be
/// resolved before the reviewed work is claimed done, `should-fix` may be
/// scheduled, `note` carries no obligation. `canon context` lists these.
pub const SEVERITY_VALUES: [&str; 3] = ["blocker", "should-fix", "note"];

/// `--disposition`'s accepted values. `canon context` lists these.
pub const DISPOSITION_VALUES: [&str; 4] = ["open", "fixed", "rejected", "deferred"];

/// `--severity` for clap, with the accepted values known to it.
pub fn severity_parser() -> impl clap::builder::TypedValueParser<Value = FindingSeverity> {
    crate::cli_error::closed_set(SEVERITY_VALUES, parse_severity)
}

/// `--disposition` for clap, with the accepted values known to it.
pub fn disposition_parser() -> impl clap::builder::TypedValueParser<Value = FindingDisposition> {
    crate::cli_error::closed_set(DISPOSITION_VALUES, parse_disposition)
}

/// `canon findings close`'s `--disposition`: the three that close a finding. A finding is not reopened; a defect that came back is a new finding.
pub const CLOSE_DISPOSITION_VALUES: [&str; 3] = ["fixed", "rejected", "deferred"];

/// `canon findings close`'s `--disposition` for clap, with the accepted values known to it.
pub fn close_disposition_parser() -> impl clap::builder::TypedValueParser<Value = FindingDisposition>
{
    crate::cli_error::closed_set(CLOSE_DISPOSITION_VALUES, parse_disposition)
}

/// A `canon findings` value that no parser accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum FindingArgError {
    /// `--severity` outside [`SEVERITY_VALUES`].
    #[error("`{0}` is not a finding severity — expected one of: {allowed}", allowed = SEVERITY_VALUES.join(", "))]
    UnknownSeverity(String),
    /// `--disposition` outside [`DISPOSITION_VALUES`].
    #[error("`{0}` is not a finding disposition — expected one of: {allowed}", allowed = DISPOSITION_VALUES.join(", "))]
    UnknownDisposition(String),
    /// `--introduced-rev self`.
    #[error("--introduced-rev names the COMMIT that introduced the defect, not who found it; to record a defect you found in your own work, set --actor to your own id, and leave --introduced-rev unset unless the introducing commit was sourced")]
    IntroducedRevIsSelf,
    /// `--introduced-rev` empty or blank.
    #[error("--introduced-rev must name a git revision")]
    IntroducedRevBlank,
}

/// `--severity`'s clap `value_parser`. Kebab-cased on the CLI, matching
/// `crate::divergence::parse_status`'s established spelling for a
/// snake_case-serialized model enum, and exhaustive over
/// [`FindingSeverity`].
pub fn parse_severity(s: &str) -> Result<FindingSeverity, FindingArgError> {
    match s {
        "blocker" => Ok(FindingSeverity::Blocker),
        "should-fix" => Ok(FindingSeverity::ShouldFix),
        "note" => Ok(FindingSeverity::Note),
        other => Err(FindingArgError::UnknownSeverity(other.to_string())),
    }
}

/// `--disposition`'s clap `value_parser`, exhaustive over
/// [`FindingDisposition`].
pub fn parse_disposition(s: &str) -> Result<FindingDisposition, FindingArgError> {
    match s {
        "open" => Ok(FindingDisposition::Open),
        "fixed" => Ok(FindingDisposition::Fixed),
        "rejected" => Ok(FindingDisposition::Rejected),
        "deferred" => Ok(FindingDisposition::Deferred),
        other => Err(FindingArgError::UnknownDisposition(other.to_string())),
    }
}

/// `--change`'s clap `value_parser` — grammar-level
/// [`ChangeId::parse`], the same shape `crate::query::parse_change_id`
/// and `crate::subject::parse_change_id` already expose.
pub fn parse_change_id(s: &str) -> Result<ChangeId, canon_model::ids::JoinKeyError> {
    ChangeId::parse(s)
}

/// A finding's key as one id, `<change>_<round>_<seq>` (the key `findings list` and `trace` show): `findings close <ID>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingKey {
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
}

/// The clap parser of a finding key: the change, then the round and the seq, each a whole number from 1, joined by `_`.
pub fn parse_finding_key(s: &str) -> Result<FindingKey, String> {
    let shape =
        || format!("`{s}` is not a finding key `<change>_<round>_<seq>` (e.g. add-login_1_2)");
    let mut parts = s.rsplitn(3, '_');
    let (Some(seq), Some(round), Some(change)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(shape());
    };
    let number = |text: &str| {
        text.parse::<u32>()
            .ok()
            .filter(|n| *n >= 1 && text.bytes().all(|b| b.is_ascii_digit()))
    };
    let (Some(round), Some(seq)) = (number(round), number(seq)) else {
        return Err(shape());
    };
    let change_id = ChangeId::parse(change).map_err(|error| format!("{}: {error}", shape()))?;
    Ok(FindingKey {
        change_id,
        round,
        seq,
    })
}

/// `--introduced-rev`'s value parser: any revision, except that `self` (the
/// spelling an author reaches for when recording its own defect) is refused
/// with a pointer to the option that records who found it.
/// The clap parser of `--introduced-rev`: it takes the text; [`parse_introduced_rev`] judges it in the stateless stage.
pub fn accept_introduced_rev(s: &str) -> Result<String, std::convert::Infallible> {
    Ok(s.to_string())
}

pub fn parse_introduced_rev(s: &str) -> Result<String, FindingArgError> {
    if s == "self" {
        return Err(FindingArgError::IntroducedRevIsSelf);
    }
    if s.trim().is_empty() {
        return Err(FindingArgError::IntroducedRevBlank);
    }
    Ok(s.to_string())
}

/// `--review`'s clap `value_parser`: the ULID a review run printed.
pub fn parse_review_id(s: &str) -> Result<ReviewId, canon_model::ids::JoinKeyError> {
    ReviewId::parse(s)
}

/// One `canon findings create` invocation's already-parsed flags.
///
/// A named struct rather than a positional parameter list, for
/// `crate::evidence::EvidenceArgs`'s reason and more acutely: thirteen
/// arguments, of which three are revisions and four are plain
/// strings — `rev`/`resolution_rev`/`introduced_rev` mean three
/// completely different things and would all compile if transposed,
/// and transposing them would silently produce a WRONG fix-of-fix
/// derivation rather than an error.
#[derive(Debug)]
pub struct FindingArgs {
    /// The change under review — the finding's scope and the first
    /// component of its natural key.
    pub change_id: ChangeId,
    /// `--rev`: the commit whose state this round reviewed, any git
    /// revision. The default `HEAD` is the working tree as it stands, so a
    /// round that reviewed uncommitted code is recorded with its code tree
    /// and `worktree_dirty`, never refused. Recorded as `reviewed_sha`.
    pub rev: String,
    /// Which review round on this change raised it (1-based).
    pub round: u32,
    /// This finding's index within `round` (1-based). REQUIRED and
    /// collision-checked — see the module doc for why it is not
    /// auto-assigned.
    pub seq: u32,
    pub severity: FindingSeverity,
    /// The disposition to record. Only `fixed` may carry
    /// `resolution_sha`, and it MUST (module doc's coherence section).
    pub disposition: FindingDisposition,
    /// Who raised it — free text, since a reviewer may be a human name
    /// no canon [`RoleId`] models. Refused when it carries a line
    /// separator (module doc).
    pub reviewer: String,
    /// One line of what the finding IS, in the reviewer's own words.
    /// Never checked against anything (module doc's observation
    /// section). Refused when it carries a line separator.
    pub summary: String,
    /// `--resolution-rev`: the commit that closed it. Permitted only with
    /// `disposition == Fixed`, where `None` means `HEAD`.
    pub resolution_rev: Option<String>,
    /// The SOURCED introducing commit, or `None`. `None` means
    /// UNSOURCED — never "no cause" — and is one of the two reasons a
    /// derived fix-of-fix count UNDER-counts. See the module doc's
    /// canonical sentence before setting this.
    pub introduced_rev: Option<String>,
    /// `--introduced-unknown` (0.30): the introducing commit is not known.
    /// Exclusive with `introduced_rev`; a new blocker or should-fix needs
    /// one of the two (module doc).
    pub introduced_unknown: bool,
    /// `--review` (0.30): the review this finding came out of, checked
    /// against the ledger and the archive.
    pub review_id: Option<ReviewId>,
    /// `--escalation` (0.61): the human's decision an over-cap round rests on, stored only when it lifts the round.
    pub escalation: Option<String>,
    /// Where in the tree, as `path/to/file.rs` or ranged `path/to/file.rs:120-134`. Refused when it
    /// carries a line separator; ranged citations resolve against `--rev` to populate `file_quote` (0.58a F3).
    pub file_ref: Option<String>,
    /// RFC 6901 JSON Pointer into a committed newest-generation record (`<record-path>#<json-pointer>`, 0.58a F5).
    pub pointer: Option<String>,
    /// The scenarios this finding is about (`--scenario`, repeatable;
    /// [`Finding::scenario_ids`]). Each must exist in the scenario index;
    /// empty names none, and the whole subject re-verifies a `fixed` fix.
    pub scenario_ids: Vec<ScenarioId>,
    /// The authoring actor's id — the ATTRIBUTION half of what this
    /// command buys. Refused when it carries a line separator.
    pub actor_id: String,
    /// The role the record is attributed to.
    ///
    /// Defaulted, unlike `canon evidence add`'s REQUIRED `--role`, and
    /// the difference is not stylistic: promotion derives an
    /// `EvidenceRecord`'s `run_seq` partition from `actor.role`, so a
    /// defaulted role there would silently mis-partition a sequence. A
    /// `Finding` has no `run_seq` and no partition derived from role,
    /// so this is attribution only and a wrong default costs nothing
    /// but an inaccurate author label.
    ///
    /// `None` is recorded as `reviewer`, and is no declaration: a finding born `fixed` is then not read by its reviewer (0.68).
    pub role: Option<RoleId>,
    /// The authoring session, recorded as `actor.session_id`.
    pub session_id: Option<SessionId>,
    /// `--workflow` and `--step` (0.58): the tag of this version of the finding.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2; [`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

/// The envelope actor for a record this module stages: the id, the role,
/// and the session when one was given.
fn authoring_actor(actor_id: &str, role: &RoleId, session_id: Option<&SessionId>) -> Actor {
    let actor = Actor::new(actor_id, role.clone());
    match session_id {
        Some(session_id) => actor.with_session(session_id.clone()),
        None => actor,
    }
}

/// The envelope actor of a close: the role when one is declared, none otherwise.
fn closing_actor(actor_id: &str, role: Option<&RoleId>, session_id: Option<&SessionId>) -> Actor {
    let actor = match role {
        Some(role) => Actor::new(actor_id, role.clone()),
        None => Actor::new_unattributed(actor_id),
    };
    match session_id {
        Some(session_id) => actor.with_session(session_id.clone()),
        None => actor,
    }
}

/// The id of a finding as an item (ATIP-0018 1.2): its natural key `<change>_<round>_<seq>`, the operand `findings close` and `trace` take.
fn finding_id(change_id: &str, round: u32, seq: u32) -> String {
    format!("{change_id}_{round}_{seq}")
}

/// `canon findings create`: the finding staged or committed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingAddReport<'a> {
    /// The created item's id: `<change>_<round>_<seq>`.
    pub id: String,
    #[serde(flatten)]
    pub landing: crate::retry::Landing,
    pub change_id: &'a str,
    pub round: u32,
    pub seq: u32,
    pub severity: &'static str,
    pub disposition: &'static str,
    /// No `--introduced-rev` was given: the finding names no commit that introduced it.
    pub unsourced: bool,
    /// `--introduced-unknown` was given: the finding says the introducing commit is not known (0.30).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub introduced_unknown: bool,
    /// The review the finding points at (0.30).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
}

impl crate::reports::Report for FindingAddReport<'_> {
    const SCHEMA_VERSION: &'static str = "1.1";
}

/// `canon findings close`: the transition staged or committed, or a no-op.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingCloseReport<'a> {
    /// Where the transition landed; absent on a no-op, which writes nothing.
    #[serde(flatten)]
    pub landing: Option<crate::retry::Landing>,
    pub change_id: &'a str,
    pub round: u32,
    pub seq: u32,
    /// The disposition it moved from; absent when unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<&'static str>,
    pub disposition: &'static str,
}

impl crate::reports::Report for FindingCloseReport<'_> {}

/// A finding's [`canon_model::RecordPointer`] resolved by `digest` across the ledger and archive (0.58a F5).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRecordPointer {
    /// Current repo-relative path where the target record lives (ledger or archive).
    pub path: String,
    /// `true` when the target record was resolved from `.canon/archive/`.
    pub archived: bool,
    /// Stringified JSON value at `pointer` inside the resolved target record.
    pub value: String,
}

/// One finding of `canon findings list`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingRow<'a> {
    /// The item's id: `<change>_<round>_<seq>`.
    pub id: String,
    pub round: u32,
    pub seq: u32,
    pub severity: &'static str,
    pub disposition: &'static str,
    pub reviewer: &'a str,
    pub summary: &'a str,
    pub resolution_sha: Option<&'a str>,
    pub file_ref: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_quote: Option<&'a canon_model::TextQuote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<&'a canon_model::RecordPointer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer_resolved: Option<ResolvedRecordPointer>,
    pub reason: Option<&'a str>,
    /// Who closed it (0.38): the actor of the closing version; absent while the finding is open.
    pub closed_by: Option<&'a str>,
    /// The role the closing version was recorded under; absent while open, and for a close that declared none.
    pub closed_role: Option<&'a str>,
    /// The missing references of the finding a settlement covers (0.62), with its reason and approver.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<crate::references::Settled>,
}
/// `canon findings list`: a change's findings, one page of `items` (ATIP-0028 1.1); paging is in `meta.page`.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingListReport<'a> {
    pub change_id: &'a str,
    pub items: Vec<FindingRow<'a>>,
}

impl crate::reports::Report for FindingListReport<'_> {
    /// 2.1 (0.62): the optional `items[].settled`.
    const SCHEMA_VERSION: &'static str = "2.1";
}

/// `canon findings create`: the checks of the arguments alone, in the order the handler ran them.
pub(crate) fn check_add(args: &crate::cli::finding::FindingAddArgs) -> Result<(), CliError> {
    if args.round == 0 || args.seq == 0 {
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", format!("--round and --seq are 1-based (got --round {} --seq {}); a 0 would sort ahead of the first real finding in a key whose whole job is ordering rounds",
            args.round, args.seq
        )).hint(atip::Hint::text("--round and --seq start at 1; pass --round 1 --seq 1 for the first finding")).field(if args.round == 0 { "/round" } else { "/seq" }));
    }
    for (flag, ptr, value) in [
        ("--actor", "/actor", args.actor_id.as_str()),
        ("--summary", "/summary", args.summary.as_str()),
    ] {
        if value.trim().is_empty() {
            return Err(crate::cli_error::refused(
                "FINDING_ARGUMENT_INVALID",
                format!(
                    "{flag} must be non-empty; a finding with no {} is a row that records nothing",
                    &flag[2..]
                ),
            )
            .hint(atip::Hint::text(
                "`canon schema findings.create` lists the accepted arguments and their forms",
            ))
            .field(ptr));
        }
    }
    // The free-text fields: a line separator would append a second row to the one the finding is rendered as. Checked through the row grammar's OWN separator set.
    for (flag, ptr, value) in [
        ("--summary", "/summary", Some(args.summary.as_str())),
        ("--actor", "/actor", Some(args.actor_id.as_str())),
        ("--file-ref", "/fileRef", args.file_ref.as_deref()),
    ] {
        let Some((offset, separator)) = value.and_then(first_row_line_break) else {
            continue;
        };
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", format!("{flag} carries the line separator {separator:?} at byte offset {offset}; a finding is rendered as ONE row, so a separator there appends a second row that no finding record backs")).hint(atip::Hint::text("`canon schema findings.create` lists the accepted arguments and their forms")).field(ptr));
    }
    // The coherence pair: `fixed` takes `--resolution-rev` or its default `HEAD`, so only the other direction can be wrong.
    if let (disposition, Some(rev)) = (args.disposition, &args.resolution_rev) {
        if disposition != FindingDisposition::Fixed {
            return Err(crate::cli_error::refused("FINDING_RESOLUTION_REV_CONFLICT", format!("--resolution-rev {rev} was given with --disposition {}; only a `fixed` finding was closed by a commit, so drop the revision or set --disposition fixed",
                disposition.as_str()
            )).hint(atip::Hint::text("drop --resolution-rev, or set --disposition fixed")).field("/resolutionRev"));
        }
    }
    // The 0.30 rule: a commit or an explicit "not known", never both, and a defect finding owes one of them.
    if args.introduced_rev.is_some() && args.introduced_unknown {
        return Err(crate::cli_error::refused("FINDING_ARGUMENT_INVALID", "--introduced-rev and --introduced-unknown are exclusive: a finding names the commit that introduced the defect or says it is not known, never both").hint(atip::Hint::text("drop --introduced-rev, or drop --introduced-unknown"))
            .field("/introducedRev"));
    }
    if args.introduced_rev.is_none()
        && !args.introduced_unknown
        && matches!(
            args.severity,
            FindingSeverity::Blocker | FindingSeverity::ShouldFix
        )
    {
        return Err(crate::cli_error::refused("FINDING_INTRODUCED_REQUIRED", format!("a new {} finding needs --introduced-rev <rev> (the commit that introduced the defect) or --introduced-unknown (it is not known); a note needs neither", severity_slug(args.severity))).hint(atip::Hint::text("pass --introduced-rev <rev> when the introducing commit was established, else --introduced-unknown; never guess a commit"))
            .field("/severity"));
    }
    // 0.61: the shape of `--escalation`; whether it lifts anything reads the policy, after the state checks.
    crate::round_cap::check_shape(args.escalation.as_deref(), "FINDING_ARGUMENT_INVALID")
}

/// `canon findings create` (module doc). Returns the process exit code.
///
/// Order matters and is not incidental: every refusal below happens
/// BEFORE the single `staging.write` at the end, so a refused
/// invocation leaves the staging directory byte-identical — the same
/// "a refused add writes nothing" property `crate::evidence::run_add`
/// and `crate::review::run_add` hold.
///
/// Idempotent in the way that matters, and unlike `canon evidence add`:
/// a second add at an already-occupied `(change_id, round, seq)` is
/// REFUSED rather than staged as a second record. Two attestations at
/// two times are two pieces of evidence, but two records claiming to be
/// the same numbered finding are a corrupted count.
pub fn run_add(repo: &Path, args: &FindingArgs) -> u8 {
    // What it asks of the records before the write is asked again by the promotion and the next steps (#374).
    let _one_command = crate::record_scope::hold();
    let repo = resolve_repo_root(repo);
    let promote = match crate::write_mode::should_promote(&repo, args.promote) {
        Ok(promote) => promote,
        Err(error) => {
            return crate::read_cause::config_error(error.to_string())
                .emit("canon findings create", args.json);
        }
    };
    // The review round cap (0.61): read before any ledger state, and refused when it cannot be read. An escalation the
    // cap does not call for is refused here, from the policy and the arguments alone, so a repeat never hides it.
    let cap = match crate::round_cap::read_cap(&repo).and_then(|cap| {
        crate::round_cap::check_escalation_needed(
            cap,
            args.round,
            args.escalation.as_deref(),
            "FINDING_ARGUMENT_INVALID",
        )
        .map(|()| cap)
    }) {
        Ok(cap) => cap,
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    };

    // The arguments alone were checked by `crate::validators::check` before this ran (`canon findings create`).

    // Every commit option is resolved by git to the full sha the record
    // stores (module doc); the code tree each saw is recorded with it.
    // Placed after the pure-string refusals and before anything is
    // constructed, so a refused add still writes nothing.
    let commits = match resolve_commits(&repo, args) {
        Ok(commits) => commits,
        Err(refusal) => {
            return refusal.emit("canon findings create", args.json);
        }
    };
    let mut tolerance = Tolerance::of(&repo);
    // what the change turns on (#374), picked when first asked for: a call refused before leaves no index
    let under = GateCtx::from_repo(&repo).ledger_root;
    let scope = LazyCell::new(|| Scope::of(&repo, &under, &args.change_id));
    let tag = match check_tag_of(
        &repo,
        &scope,
        args.workflow.as_deref(),
        args.step.as_deref(),
        &args.change_id,
        &mut tolerance,
    ) {
        Ok(tag) => tag,
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    };

    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings create", args.json),
    };
    let resolved_file_quote = match args.file_ref.as_deref() {
        Some(raw) => match resolve_file_quote(&repo, raw, &args.rev, &commits.reviewed.sha) {
            Ok(quote) => quote,
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
        None => None,
    };
    let resolved_pointer = match args.pointer.as_deref() {
        Some(raw) => match resolve_record_pointer(&repo, &ledger_root, raw) {
            Ok(ptr) => Some(ptr),
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
        None => None,
    };
    let authority = crate::authority::for_policy(&repo);
    // Constructed through the builder that makes the pair above
    // unconstructible: `fixed_by` is the ONLY path to `Fixed` and takes
    // the sha by value, `rejected`/`deferred` clear it.
    let reviewer = RoleId::parse("reviewer").expect("a role name is a valid role id");
    let raised = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        authoring_actor(
            &args.actor_id,
            args.role.as_ref().unwrap_or(&reviewer),
            args.session_id.as_ref(),
        ),
    );
    let mut finding = Finding::new(
        raised
            .with_authority(authority)
            .with_activity(canon_model::envelope::RecordActivity::FindingRaised),
        args.change_id.clone(),
        args.round,
        args.seq,
        args.severity,
        args.reviewer.as_str(),
        args.summary.as_str(),
    );
    finding = match (args.disposition, commits.resolution) {
        (FindingDisposition::Fixed, Some(resolution)) => finding
            .fixed_by(resolution.sha)
            .with_resolution_code(&resolution.code_tree, resolution.worktree_dirty),
        (FindingDisposition::Rejected, _) => finding.rejected(),
        (FindingDisposition::Deferred, _) => finding.deferred(),
        // `Open` is what `Finding::new` already produced.
        (FindingDisposition::Open, _) => finding,
        // Unreachable: `resolve_commits` binds `HEAD` for a `fixed` finding
        // with no `--resolution-rev`. Handled rather than assumed away.
        (FindingDisposition::Fixed, None) => {
            unreachable!("a fixed finding always resolves a commit")
        }
    };
    finding = finding
        .reviewing_sha(commits.reviewed.sha)
        .with_code(&commits.reviewed.code_tree, commits.reviewed.worktree_dirty);
    finding.commit_defaulted = crate::served::filled_commit(&args.rev);
    if let Some(sha) = commits.introduced {
        finding = finding.with_introduced_by(sha);
    }
    if args.introduced_unknown {
        finding = finding.introduced_unknown();
    }
    if let Some(review_id) = args.review_id {
        finding = finding.raised_in_review(review_id);
    }
    if let Some(file_ref) = &args.file_ref {
        finding = finding.with_file_ref(file_ref.as_str());
    }
    if let Some(quote) = resolved_file_quote {
        finding = finding.with_file_quote(quote);
    }
    if let Some(pointer) = resolved_pointer {
        finding = finding.with_pointer(pointer);
    }
    if !args.scenario_ids.is_empty() {
        if let Err(refusal) = check_scenarios_exist(&repo, &scope, &args.scenario_ids) {
            return refusal.emit("canon findings create", args.json);
        }
        finding = finding.with_scenario_ids(args.scenario_ids.iter().cloned());
    }
    if let Some((workflow, step)) = &tag {
        finding = finding.with_workflow_tag(workflow, step);
    }
    // The stage (0.61), decided once: `plan` when --review names a plan review, active or archived, `code` otherwise.
    // The same read refuses a review id no review carries (0.30).
    let stage = match args.review_id {
        None => FindingStage::Code,
        Some(review_id) => match review_is_plan(&ledger_root, &scope.records, review_id) {
            Ok(Some(true)) => FindingStage::Plan,
            Ok(Some(false)) => FindingStage::Code,
            Ok(None) => {
                return crate::cli_error::refused("FINDING_REVIEW_NOT_FOUND", format!("no review in the ledger or the archive carries review id `{review_id}`; a finding points only at a review that exists")).hint(atip::Hint::text("pass the review id `canon reviews scenario` or `canon reviews change` printed (`canon query --kind review --json` shows the ids), or leave --review out"))
                    .field("/review")
                    .emit("canon findings create", args.json);
            }
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        },
    };
    finding = finding.in_stage(stage);
    let ask = crate::round_cap::Ask {
        change: &args.change_id,
        stage,
        round: args.round,
        cap,
        escalation: args.escalation.as_deref(),
        digest: None,
    };
    match crate::round_cap::escalation_to_store(
        &ask,
        &args.actor_id,
        "FINDING_ARGUMENT_INVALID",
        |cap| {
            let change = &args.change_id;
            crate::round_cap::RoundState::read(&ledger_root, &scope.records, change, cap, promote)
        },
    ) {
        Ok(Some(escalation)) => finding = finding.escalated(escalation),
        Ok(None) => {}
        Err(refusal) => return refusal.emit("canon findings create", args.json),
    }

    if args.disposition == FindingDisposition::Fixed {
        // The role the call declared: the record says `reviewer` for a call that declared none too, and that one has not looked (0.68).
        let declared = crate::role::declared()
            .map(|role| RoleId::parse(role.as_str()).expect("a role name is a valid role id"));
        let closer = closing_actor(
            &args.actor_id,
            declared.as_ref().or(args.role.as_ref()),
            args.session_id.as_ref(),
        );
        let at = finding.envelope.at;
        match first_fixed(&repo, &finding, at, &closer) {
            Ok(mark) => finding = finding.with_first_fixed(mark),
            Err(refusal) => return refusal.emit("canon findings create", args.json),
        }
    }

    let mut body = serde_json::to_value(&finding).expect("a Finding always serializes");
    let natural_key = match resolve_partition(RecordKind::Finding, &body) {
        Ok(key) => key.natural_key,
        Err(violation) => {
            return crate::cli_error::refused("FINDING_ARGUMENT_INVALID", violation.detail)
                .hint(atip::Hint::text(
                    "`canon schema findings.create` lists the accepted arguments and their forms",
                ))
                .emit("canon findings create", args.json);
        }
    };

    let staging = GitTier::new(evidence_staging_dir(&ledger_root));
    // An identical add repeated (same key, same content, whoever the clock
    // says) is a repeat: nothing is staged and the existing record is reported.
    let same_finding = |stored: &serde_json::Value| {
        resolve_partition(RecordKind::Finding, stored)
            .is_ok_and(|key| key.natural_key == natural_key)
    };
    let staged = evidence_staging_dir(&ledger_root);
    let kind = RecordKind::Finding;
    let repeat = match &scope.findings {
        Some(files) => crate::retry::repeats_latest_in(
            files,
            &ledger_root,
            Some(&staged),
            kind,
            &body,
            same_finding,
        ),
        None => crate::retry::repeats_latest(
            &ledger_root,
            Some(&staged),
            kind,
            &body,
            same_finding,
            None,
        ),
    };
    if let Some(existing) = repeat {
        crate::say!(args.json, "canon findings create: unchanged — an identical finding (`{}`, round {}, seq {}) is already {}; nothing written", args.change_id, args.round, args.seq, existing.describe());
        crate::json_out::mark_unchanged();
        let record = FindingAddReport {
            id: finding_id(args.change_id.as_str(), args.round, args.seq),
            landing: existing.landing(),
            change_id: args.change_id.as_str(),
            round: args.round,
            seq: args.seq,
            severity: severity_slug(args.severity),
            disposition: args.disposition.as_str(),
            unsourced: args.introduced_rev.is_none(),
            introduced_unknown: args.introduced_unknown,
            review_id: args.review_id.map(|id| id.to_string()),
        };
        crate::next::finish(
            &repo,
            "findings create",
            &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
            false,
            args.json,
            &record,
        );
        return 0;
    }
    let held = || committed_findings(&scope.records);
    let occupied = held().and_then(|held| occupied_by(&natural_key, &staging, &held));
    match occupied {
        Ok(Some(occupant)) => {
            let highest =
                held().and_then(|held| highest_seq(&args.change_id, args.round, &staging, &held));
            let next = match highest {
                Ok(highest) => highest.saturating_add(1),
                Err(e) => {
                    return crate::read_cause::repo_error(e.to_string())
                        .emit("canon findings create", args.json);
                }
            };
            return crate::cli_error::refused("FINDING_EXISTS", format!("{} is already occupied by a {occupant} finding (`{}`, round {}, seq {}); the next free seq of `{}` round {} is {next}: pick `--seq {next}` rather than authoring a second record under one finding's identity. To move THAT finding's disposition instead, use `canon findings close`.",
                natural_key, args.change_id, args.round, args.seq, args.change_id, args.round
            )).hint(atip::Hint::text(format!("run it again with `--seq {next}` (the next free seq of `{}` round {}), or move the existing finding with `canon findings close`", args.change_id, args.round))).emit("canon findings create", args.json);
        }
        Ok(None) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings create", args.json);
        }
    }
    // The cap and the backward rule (0.61), after the repeat and the occupied seq; the rounds are read only under a cap.
    // Staged findings count, so a batch is judged in its order.
    let state = match cap {
        Some(cap) => {
            let change = &args.change_id;
            match crate::round_cap::RoundState::read(
                &ledger_root,
                &scope.records,
                change,
                cap,
                promote,
            ) {
                Ok(state) => Some(state),
                Err(refusal) => return refusal.emit("canon findings create", args.json),
            }
        }
        None => None,
    };
    if let Err(refusal) = crate::round_cap::check(&ask, state.as_ref(), &mut tolerance) {
        return refusal.emit("canon findings create", args.json);
    }
    if let Some(mark) = tolerance.mark() {
        finding.envelope.advisory = Some(mark);
        body = serde_json::to_value(&finding).expect("a Finding always serializes");
    }

    let (staging_dir, ledger_dir) = (evidence_staging_dir(&ledger_root), ledger_root.as_path());
    let targets: Vec<&Path> = if promote {
        vec![staging_dir.as_path(), ledger_dir]
    } else {
        vec![staging_dir.as_path()]
    };
    if let Some(code) =
        crate::write_mode::refuse_unwritable(&targets, "canon findings create", args.json)
    {
        return code;
    }
    match staging.write(&RawWrite(RawRecord(body))) {
        Ok(receipt) => {
            let settled = crate::gate::promote_after_stage(
                "canon findings create",
                "FINDING_INCOMPLETE",
                &ledger_root,
                &receipt.location,
                promote,
                args.json,
            );
            crate::record_scope::wrote(&ledger_root, RecordKind::Finding);
            tolerance.say("canon findings create");
            crate::say!(
                args.json,
                "canon findings create: {} — {} round {} seq {} ({}, {}) — {}",
                settled.landed(&receipt.location),
                args.change_id,
                args.round,
                args.seq,
                severity_slug(args.severity),
                args.disposition.as_str(),
                settled.suffix()
            );
            if args.introduced_unknown {
                crate::say!(
                    args.json,
                    "canon findings create: note — --introduced-unknown: the introducing commit is recorded as NOT KNOWN, so this finding is UNSOURCED for fix-of-fix derivation, as the correct record when it was not established; never guess one."
                );
            } else if args.introduced_rev.is_none() {
                // Said on the success path, not only in `--help`: this
                // is the moment the author still remembers whether the
                // introducing commit was sourced, and an unsourced
                // record is one of the two reasons the derived count
                // UNDER-counts (module doc's canonical sentence).
                crate::say!(
                    args.json,
                    "canon findings create: note — no --introduced-rev, so this finding is UNSOURCED for fix-of-fix derivation. That is the correct record when the introducing commit was not established; never guess one."
                );
            }
            if settled.exit_code() == 0 {
                let record = FindingAddReport {
                    id: finding_id(args.change_id.as_str(), args.round, args.seq),
                    landing: settled.landing(&receipt.location),
                    change_id: args.change_id.as_str(),
                    round: args.round,
                    seq: args.seq,
                    severity: severity_slug(args.severity),
                    disposition: args.disposition.as_str(),
                    unsourced: args.introduced_rev.is_none(),
                    introduced_unknown: args.introduced_unknown,
                    review_id: args.review_id.map(|id| id.to_string()),
                };
                crate::next::finish(
                    &repo,
                    "findings create",
                    &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
                    matches!(settled, crate::gate::StagedOutcome::Staged),
                    args.json,
                    &record,
                );
            }
            settled.exit_code()
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon findings create", args.json),
    }
}

/// `canon findings close`'s inputs — the natural key of an
/// already-committed finding, plus the disposition to move it to.
///
/// Deliberately NOT [`FindingArgs`] with an extra flag. Every content
/// field is READ from the committed record rather than re-typed, so a
/// close structurally cannot alter the severity, the reviewer, the
/// summary, or either sourced sha: the only thing this command can
/// change is the one thing it is for. Re-typing them would turn a typo
/// into `canon_gate::promote`'s "two records under one identity"
/// refusal — the correct refusal for the wrong reason.
#[derive(Debug, Clone)]
pub struct FindingCloseArgs {
    pub change_id: ChangeId,
    pub round: u32,
    pub seq: u32,
    /// Where the finding lands: `fixed`, `rejected` or `deferred` ([`CLOSE_DISPOSITION_VALUES`]). A finding is not reopened: a defect that
    /// came back is a new finding, and the parser refuses `open`.
    pub disposition: FindingDisposition,
    /// `--resolution-rev`; `None` means `HEAD` when the disposition is `fixed`.
    pub resolution_rev: Option<String>,
    /// Why it was closed (0.25, #98): required for `rejected` and
    /// `deferred`, optional otherwise, always one line.
    pub reason: Option<String>,
    pub actor_id: String,
    /// `--role`: the role the close is attributed to, when it was given. Never defaulted (0.38): the role recorded is the declared one
    /// (`--as` / `CANON_ROLE`), else this, else none ([`closing_role`]).
    pub role: Option<RoleId>,
    /// The session that authored the transition, recorded as
    /// `actor.session_id`.
    pub session_id: Option<SessionId>,
    /// `--workflow` and `--step` (0.58): the tag of this version of the finding.
    pub workflow: Option<String>,
    pub step: Option<String>,
    /// `--promote`/`--no-promote` (0.16 D2; [`crate::write_mode`]).
    pub promote: crate::write_mode::PromoteFlag,
    /// `--json`: one JSON document on stdout, every human line on stderr.
    pub json: bool,
}

/// The role a close is recorded under (0.38): the declared role (`--as`, else `CANON_ROLE`); `--role` only when it names that same role,
/// or when nothing is declared; none when neither is given. A role is never invented. `declared` is the caller's, which [`run_close`] reads
/// and a unit test gives, so no test depends on the role of whoever runs it.
fn closing_role(
    declared: Option<crate::role::Role>,
    role_flag: Option<&RoleId>,
) -> Result<Option<RoleId>, CliError> {
    match (declared, role_flag) {
        (Some(declared), Some(flag)) if flag.as_str() != declared.as_str() => Err(crate::cli_error::refused(
            "FINDING_ARGUMENT_INVALID",
            format!("--role {flag} names a different role from the declared one (`{declared}`, from --as or CANON_ROLE); the record carries the declared role"),
        ).hint(atip::Hint::text(format!("drop --role, or pass --role {declared}")))
        .field("/role")),
        (Some(declared), _) => Ok(Some(RoleId::parse(declared.as_str()).expect("a role name is a valid role id"))),
        (None, flag) => Ok(flag.cloned()),
    }
}

/// The refusal of a `rejected` or `deferred` close made under a role other than `reviewer`, or under none (0.68): overturning the
/// judgement of whoever raised the finding is the reviewer's, and the refusal writes nothing, so the finding stays open and a blocker
/// keeps blocking the gate.
fn closer_not_reviewer(args: &FindingCloseArgs, role: Option<&RoleId>) -> CliError {
    let declares = role.map_or_else(
        || "no role (--as, CANON_ROLE or --role)".to_string(),
        |role| format!("the `{role}` role"),
    );
    crate::cli_error::refused(
        "FINDING_ROLE_DENIED",
        format!("`findings close --disposition {}` is the reviewer's, and this call declares {declares}; the finding stays open", args.disposition.as_str()),
    ).hint(atip::Hint::text(format!(
        "leave the finding to a reviewer (`{}`), or, if you fixed it, close it with `{}`",
        dismissal_shape(args, ""),
        fixed_shape(args)
    )))
    .field("/disposition")
}

/// The reviewer's own close, with `more` options after it.
fn dismissal_shape(args: &FindingCloseArgs, more: &str) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition {} --reason \"<why>\" --as reviewer{more}",
        args.change_id,
        args.round,
        args.seq,
        args.disposition.as_str()
    )
}

fn fixed_shape(args: &FindingCloseArgs) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition fixed",
        args.change_id, args.round, args.seq
    )
}

/// The gate's view of what a finding of `change` is judged by. The records of the change's subjects are enough, and all of them
/// where those cannot be told apart (#374).
fn subjects_context(repo: &Path, change: &ChangeId) -> Result<GateContext, CliError> {
    let ledger = GateCtx::from_repo(repo).ledger_root;
    let picked = Scope::of_subjects(repo, &ledger, change);
    let whole = picked.is_none();
    let records = picked.map_or_else(|| Snapshot::new(&ledger), |scope| scope.records);
    let mut ctx = crate::delegation::load_context_over(repo, records)?;
    if whole {
        crate::inventory::overlay_stale_index(&mut ctx);
    } else {
        crate::set_aside::attach(&mut ctx);
    }
    Ok(ctx)
}

/// The mark of a `fixed` close of `finding` by `closer` (0.68), who has the role the call declared. Only a blocker's is asked whether
/// it is the look at the fix, and only of a closer that can have taken it.
fn first_fixed(
    repo: &Path,
    finding: &Finding,
    at: chrono::DateTime<Utc>,
    closer: &Actor,
) -> Result<FirstFixed, CliError> {
    let mark = finding.first_fixed.clone().unwrap_or_else(|| FirstFixed {
        at,
        by: closer.clone(),
        looked: false,
    });
    if mark.looked
        || finding.severity != FindingSeverity::Blocker
        || closer.session_id.is_none()
        || closer
            .role
            .as_ref()
            .is_none_or(|role| role.as_str() != "reviewer")
    {
        return Ok(mark);
    }
    let ctx = subjects_context(repo, &finding.change_id)?;
    let staged = crate::evidence::staged(&ctx.ctx.ledger_root)?;
    Ok(FirstFixed {
        looked: closed_after_reading(&ctx, &staged, finding, closer),
        ..mark
    })
}

/// The refusal of a `rejected` or `deferred` close of another's blocker by the session that recorded evidence of what the blocker is
/// about (0.68, #440), whatever role it declares: it would drop the objection to its own work. `None` when the close may go on: below
/// `blocker`, with no session to compare, for a blocker of one's own, and where the policy asks for no reviewer apart from the author
/// (`require_review` with `distinct_actor`).
fn dismisses_own_blocker(
    repo: &Path,
    args: &FindingCloseArgs,
    existing: &Finding,
    session: Option<&SessionId>,
) -> Option<CliError> {
    let session = session?;
    if existing.severity != FindingSeverity::Blocker {
        return None;
    }
    let read = subjects_context(repo, &args.change_id).and_then(|ctx| {
        let staged = crate::evidence::staged(&ctx.ctx.ledger_root)?;
        Ok((ctx, staged))
    });
    let (ctx, staged) = match read {
        Ok(read) => read,
        Err(e) => return Some(e),
    };
    if !active_require_review(&ctx).is_some_and(|(rr, _)| rr.distinct_actor)
        || !session_attested(&ctx, &staged, existing, session)
        || raised_by(&ctx, existing, session, &args.actor_id)
    {
        return None;
    }
    Some(
        crate::cli_error::refused(
            "FINDING_ROLE_DENIED",
            format!("session `{session}` recorded evidence of what this blocker is about, and another session raised it: the author of a fix does not close the objection to it as `{}`; the finding stays open", args.disposition.as_str()),
        )
        .reason("SELF_REVIEW")
        .hint(atip::Hint::text(format!(
            "an independent reviewer closes it from its own session (`{}`): one started from this session inherits its session variables and names its own with --session; if you fixed it, close it with `{}`",
            dismissal_shape(args, " --session <the reviewer's session>"),
            fixed_shape(args)
        )))
        .field("/session"),
    )
}

/// Whether `session` raised `finding`, by the record that raised it: a close carries the session of whoever closed. A record with no
/// session, or none on record, is one's own only under the name that raised it.
fn raised_by(ctx: &GateContext, finding: &Finding, session: &SessionId, actor_id: &str) -> bool {
    let identity = finding.identity_key();
    let raised = ctx
        .findings
        .iter()
        .chain(archived_findings(ctx))
        .find(|version| {
            (&version.change_id, version.round, version.seq)
                == (&finding.change_id, finding.round, finding.seq)
                && (version.disposition() == FindingDisposition::Open
                    || version.envelope.activity
                        == Some(canon_model::envelope::RecordActivity::FindingRaised))
                && version.identity_key() == identity
        });
    match raised.and_then(|raised| raised.envelope.actor.session_id.as_ref()) {
        Some(raiser) => raiser == session,
        None => {
            raised.map_or(finding.reviewer.as_str(), |raised| {
                raised.envelope.actor.agent_id.as_str()
            }) == actor_id
        }
    }
}

/// The command shape `FINDING_REASON_REQUIRED`'s hint shows: this close,
/// with the one flag it lacks.
fn reason_shape(args: &FindingCloseArgs) -> String {
    format!(
        "canon findings close {}_{}_{} --disposition {} --reason \"<why, one line>\"",
        args.change_id,
        args.round,
        args.seq,
        args.disposition.as_str()
    )
}

/// Stage the DISPOSITION TRANSITION of one already-committed finding
/// (`canon findings close`).
///
/// # Why this is a second verb and not a flag on `add`
/// [`run_add`] refuses an occupied natural key, and must: two different
/// findings under one `{change_id}__{round}__{seq}` are two reviewers'
/// work collapsed into one identity. But a finding's whole life is
/// `open` → `fixed`/`rejected`/`deferred`, and every reader folds by
/// natural key to the LATEST version precisely so the disposition
/// columns report the state NOW. Before this verb there was no way to
/// author that second version, so a repo that recorded its findings at
/// review time — the honest moment, while the reviewer still has them —
/// could never record that it fixed them. The disposition columns could
/// only ever report the state a finding was BORN in.
///
/// # The append, and what stays
/// This writes a NEW record; the committed one stays exactly where it
/// is. The ledger is append-only and the pair IS the history: `open` at
/// one instant, `fixed` at another, both attributable. `canon gate
/// promote` admits the second only after re-deriving
/// [`Finding::is_disposition_transition_of`] itself, so the exemption is
/// enforced at the authority and a hand-written body must clear the
/// same bar as this command's output.
pub fn run_close(repo: &Path, args: &FindingCloseArgs) -> u8 {
    run_close_as(repo, args, crate::role::Role::current(None))
}

/// [`run_close`] for the caller `declared` (`--as`, else `CANON_ROLE`, else none).
fn run_close_as(repo: &Path, args: &FindingCloseArgs, declared: Option<crate::role::Role>) -> u8 {
    // What it asks of the records before the write is asked again by the promotion and the next steps (#374).
    let _one_command = crate::record_scope::hold();
    let repo = resolve_repo_root(repo);
    let promote = match crate::write_mode::should_promote(&repo, args.promote) {
        Ok(promote) => promote,
        Err(error) => {
            return crate::read_cause::config_error(error.to_string())
                .emit("canon findings close", args.json);
        }
    };

    if args.round == 0 || args.seq == 0 {
        return crate::cli_error::refused(
            "FINDING_ARGUMENT_INVALID",
            format!(
                "finding id `{}_{}_{}` has a zero round or sequence; both parts start at 1",
                args.change_id.as_str(),
                args.round,
                args.seq
            ),
        )
        .hint(atip::Hint::text(
            "use `<change>_<round>_<seq>`, starting both numbers at 1",
        ))
        .field("/id")
        .emit("canon findings close", args.json);
    }

    // The role the record will carry, and who may close what (0.38): refused before anything is read or written.
    let closer = match closing_role(declared, args.role.as_ref()) {
        Ok(role) => role,
        Err(refusal) => return refusal.emit("canon findings close", args.json),
    };
    let dismisses = matches!(
        args.disposition,
        FindingDisposition::Rejected | FindingDisposition::Deferred
    );
    if let Some(role) = closer.as_ref().filter(|role| role.as_str() != "reviewer") {
        if dismisses {
            return closer_not_reviewer(args, Some(role)).emit("canon findings close", args.json);
        }
    }
    // The session the record carries: the one named, else the harness's (0.68). A harness id canon does not accept stops only the close
    // that is judged by it.
    let session = match &args.session_id {
        Some(named) => Some(named.clone()),
        None => match crate::authors::resolve_optional_session(None) {
            Ok(session) => session.map(|session| session.id),
            Err(refusal) if dismisses => return refusal.emit("canon findings close", args.json),
            Err(_) => None,
        },
    };

    // The same coherence pair `add` enforces, in this command's own
    // voice. It runs BEFORE the lookup so a caller who named the wrong
    // flags is told that, rather than being told a finding they spelled
    // correctly does not exist.
    if let (disposition, Some(rev)) = (args.disposition, &args.resolution_rev) {
        if disposition != FindingDisposition::Fixed {
            return crate::cli_error::refused("FINDING_RESOLUTION_REV_CONFLICT", format!("--resolution-rev {rev} was given with --disposition {}; only a `fixed` finding was closed by a commit, so drop the revision or set --disposition fixed",
                disposition.as_str()
            )).hint(atip::Hint::text("drop --resolution-rev, or set --disposition fixed")).field("/resolutionRev").emit("canon findings close", args.json);
        }
    }

    // `--reason`, refused before any lookup or write: owed by `rejected`
    // and `deferred`, never blank, always one line.
    match args.reason.as_deref() {
        None if dismisses => {
            return crate::cli_error::refused("FINDING_REASON_REQUIRED", format!("--disposition {0} requires --reason; a {0} finding with no recorded why leaves the next reader nothing to go on", args.disposition.as_str())).hint(atip::Hint::text(format!("run `{}`", reason_shape(args)))).field("/reason").emit("canon findings close", args.json);
        }
        Some(reason) if reason.trim().is_empty() => {
            return crate::cli_error::refused(
                "FINDING_REASON_REQUIRED",
                "--reason must be non-empty text; a blank reason records no why",
            )
            .hint(atip::Hint::text(format!("run `{}`", reason_shape(args))))
            .field("/reason")
            .emit("canon findings close", args.json);
        }
        Some(reason) => {
            if let Some((offset, separator)) = first_row_line_break(reason) {
                return crate::cli_error::refused("FINDING_REASON_REQUIRED", format!("--reason carries the line separator {separator:?} at byte offset {offset}; a reason is ONE line")).hint(atip::Hint::text(format!("run `{}` with the reason on one line", reason_shape(args)))).field("/reason").emit("canon findings close", args.json);
            }
        }
        None => {}
    }
    // After the options are complete, so a call that lacks one of them is told that first.
    if dismisses && closer.is_none() {
        return closer_not_reviewer(args, None).emit("canon findings close", args.json);
    }

    let resolution = match (args.disposition, args.resolution_rev.as_deref()) {
        (FindingDisposition::Fixed, rev) => {
            match crate::git_rev::bind(&repo, rev.unwrap_or(crate::git_rev::DEFAULT_REV)) {
                Ok(bound) => Some(bound),
                Err(refusal) => return refusal.emit("canon findings close", args.json),
            }
        }
        _ => None,
    };
    let mut tolerance = Tolerance::of(&repo);
    // what the change turns on (#374), picked when first asked for: a call refused before leaves no index
    let under = GateCtx::from_repo(&repo).ledger_root;
    let scope = LazyCell::new(|| Scope::of(&repo, &under, &args.change_id));
    let tag = match check_tag_of(
        &repo,
        &scope,
        args.workflow.as_deref(),
        args.step.as_deref(),
        &args.change_id,
        &mut tolerance,
    ) {
        Ok(tag) => tag,
        Err(refusal) => return refusal.emit("canon findings close", args.json),
    };

    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings close", args.json),
    };
    let staging = GitTier::new(evidence_staging_dir(&ledger_root));

    // A STAGED occupant is refused rather than transitioned. The
    // original was never committed, so there is nothing to supersede —
    // and `canon gate promote` deliberately refuses two transitions of
    // one key in a single drain, since they have no defined order
    // between them. Editing the staged copy is the honest repair.
    let staged = staging
        .read(&TierQuery::kind(RecordKind::Finding))
        .map(|read| find_findings(args, read.records));
    match staged {
        Ok(held) if !held.is_empty() => {
            return crate::cli_error::refused("FINDING_CONFLICT", format!("`{}` round {} seq {} is still STAGED, never committed, so there is no recorded disposition to move. Run `canon gate promote` first, or delete the staged copy and re-author it with `canon findings create --disposition {}`.",
                args.change_id,
                args.round,
                args.seq,
                args.disposition.as_str()
            )).reason("STAGED").hint(atip::Hint::text("run `canon gate promote` first, then close the finding")).emit("canon findings close", args.json);
        }
        Ok(_) => {}
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings close", args.json);
        }
    }

    let recorded = match committed_findings(&scope.records) {
        Ok(recorded) => recorded,
        Err(e) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings close", args.json);
        }
    };
    let mut held = find_findings(args, recorded.clone());
    // An id that names two different findings is refused: a close of it would move one of them, and the other reviewer's open blocker
    // could read as closed. Nothing is written.
    if held.len() > 1 {
        let next = match highest_seq(&args.change_id, args.round, &staging, &recorded) {
            Ok(highest) => highest.saturating_add(1),
            Err(e) => {
                return crate::read_cause::repo_error(e.to_string())
                    .emit("canon findings close", args.json);
            }
        };
        let named = held
            .iter()
            .map(|held| {
                format!(
                    "reviewer `{}`, {}, \"{}\", record `{}`",
                    held.finding.reviewer,
                    severity_slug(held.finding.severity),
                    held.finding.summary,
                    held.file
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        return crate::cli_error::refused("FINDING_CONFLICT", format!("`{}_{}_{}` names {} different findings ({named}); closing it would move one of them, not necessarily the one meant, so nothing was recorded.",
            args.change_id, args.round, args.seq, held.len()
        )).reason("AMBIGUOUS").hint(atip::Hint::text(format!("record one of them again with `canon findings create` under `--seq {next}` (the next free seq of `{}` round {}) and remove its old record file, then run `canon findings close` for the other", args.change_id, args.round))).emit("canon findings close", args.json);
    }
    let existing = match held.pop() {
        Some(held) => held.finding,
        None => {
            return crate::cli_error::refused("FINDING_NOT_FOUND", format!("no committed finding at (`{}`, round {}, seq {}). `close` moves an EXISTING finding's disposition; authoring a new one is `canon findings create`.",
                args.change_id, args.round, args.seq
            )).hint(atip::Hint::text("`canon findings list` shows the committed findings; author a new one with `canon findings create`")).emit("canon findings close", args.json);
        }
    };

    let updating_fixed_sha = existing.disposition() == FindingDisposition::Fixed
        && args.disposition == FindingDisposition::Fixed
        && args.resolution_rev.is_some()
        && resolution
            .as_ref()
            .is_some_and(|bound| existing.resolution_sha() != Some(&bound.sha));

    if existing.disposition() == args.disposition && !updating_fixed_sha {
        // Not an error: re-running a close is how a caller recovers from
        // a half-finished batch. But it stages NOTHING — an identical
        // body at one key is not a transition, `promote` would refuse
        // it, and saying so here is cheaper than a refusal two commands
        // later.
        crate::say!(
            args.json,
            "canon findings close: no-op — (`{}`, round {}, seq {}) is already `{}`; nothing staged.",
            args.change_id,
            args.round,
            args.seq,
            args.disposition.as_str()
        );
        crate::json_out::mark_unchanged();
        let noop = FindingCloseReport {
            landing: None,
            change_id: args.change_id.as_str(),
            round: args.round,
            seq: args.seq,
            from: None,
            disposition: args.disposition.as_str(),
        };
        crate::next::finish(
            &repo,
            "findings close",
            &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
            false,
            args.json,
            &noop,
        );
        return 0;
    }

    if dismisses {
        if let Some(refusal) = dismisses_own_blocker(&repo, args, &existing, session.as_ref()) {
            return refusal.emit("canon findings close", args.json);
        }
    }

    // Rebuilt FROM the committed record, so every content field survives
    // byte-identically and only the disposition pair moves. The envelope
    // is fresh: the transition happened NOW, authored by whoever ran
    // this, and stamping the original author's `at` would lose exactly
    // the fact that makes the pair a history.
    let close_authority = crate::authority::for_policy(&repo);
    let closed = Envelope::current(
        RecordKind::Finding,
        Utc::now(),
        closing_actor(&args.actor_id, closer.as_ref(), session.as_ref()),
    );
    // The first `fixed` close stays the first, over a new commit and over a dismissal: whoever read the fix is not asked again. One an
    // older canon closed gets no mark when only its commit moves.
    let mark = if args.disposition != FindingDisposition::Fixed
        || (updating_fixed_sha && existing.first_fixed.is_none())
    {
        existing.first_fixed.clone()
    } else {
        match first_fixed(&repo, &existing, closed.at, &closed.actor) {
            Ok(mark) => Some(mark),
            Err(refusal) => return refusal.emit("canon findings close", args.json),
        }
    };
    let mut transitioned = Finding::new(
        closed
            .with_authority(close_authority)
            .with_activity(canon_model::envelope::RecordActivity::FindingClosed),
        existing.change_id.clone(),
        existing.round,
        existing.seq,
        existing.severity,
        existing.reviewer.as_str(),
        existing.summary.as_str(),
    );
    transitioned = match (args.disposition, resolution) {
        (FindingDisposition::Fixed, Some(resolution)) => {
            let mut next = transitioned
                .fixed_by(resolution.sha)
                .with_resolution_code(&resolution.code_tree, resolution.worktree_dirty);
            if updating_fixed_sha
                && existing.resolution_code_tree.as_deref() == Some(resolution.code_tree.as_str())
            {
                next = next.with_fixed_at(existing.fixed_at.unwrap_or(existing.envelope.at));
            }
            next
        }
        (FindingDisposition::Rejected, _) => transitioned.rejected(),
        (FindingDisposition::Deferred, _) => transitioned.deferred(),
        // Unreachable: the parser takes only the three dispositions that close a finding (`CLOSE_DISPOSITION_VALUES`).
        (FindingDisposition::Open, _) => {
            unreachable!("`--disposition open` is refused by the parser: a finding is not reopened")
        }
        // Unreachable: a `fixed` close always binds a commit above.
        (FindingDisposition::Fixed, None) => unreachable!("a fixed close always resolves a commit"),
    };
    transitioned.first_fixed = mark;
    if let Some(sha) = existing.reviewed_sha.clone() {
        transitioned = transitioned.reviewing_sha(sha);
    }
    transitioned.commit_defaulted = existing.commit_defaulted;
    if let (Some(tree), Some(dirty)) = (&existing.code_tree, existing.worktree_dirty) {
        transitioned = transitioned.with_code(tree, dirty);
    }
    if let Some(sha) = existing.introduced_by.clone() {
        transitioned = transitioned.with_introduced_by(sha);
    }
    if existing.introduced_unknown {
        transitioned = transitioned.introduced_unknown();
    }
    if let Some(review_id) = existing.review_id {
        transitioned = transitioned.raised_in_review(review_id);
    }
    if let Some(file_ref) = &existing.file_ref {
        transitioned = transitioned.with_file_ref(file_ref.as_str());
    }
    if let Some(file_quote) = &existing.file_quote {
        transitioned = transitioned.with_file_quote(file_quote.clone());
    }
    if let Some(pointer) = &existing.pointer {
        transitioned = transitioned.with_pointer(pointer.clone());
    }
    if let Some(reason) = &args.reason {
        transitioned = transitioned.with_reason(reason.trim());
    } else if updating_fixed_sha {
        if let Some(reason) = &existing.reason {
            transitioned = transitioned.with_reason(reason.as_str());
        }
    }
    // The scenarios it is about carry over: a close takes no list of its
    // own, and dropping them would widen the re-verification to the suite.
    transitioned = transitioned.with_scenario_ids(existing.scenario_ids.iter().cloned());
    // The stage and the escalation carry over (0.61): a closed over-cap finding never reads as unescalated, and its
    // stage is the one it was written with. A finding written before 0.61 carries neither, and its close carries none.
    if let Some(stage) = existing.stage {
        transitioned = transitioned.in_stage(stage);
    }
    if let Some(escalation) = &existing.escalation {
        transitioned = transitioned.escalated(escalation.clone());
    }
    // The tag is this version's own (0.58): the step the close was made in, never the finding's.
    if let Some((workflow, step)) = &tag {
        transitioned = transitioned.with_workflow_tag(workflow, step);
    }

    // The predicate `canon gate promote` will re-derive, asserted here
    // so a divergence between this construction and the exemption fails
    // LOUDLY at authoring time rather than as a refusal the operator
    // cannot act on.
    debug_assert!(
        transitioned.is_disposition_transition_of(&existing),
        "a close must construct a body that `promote`'s exemption accepts"
    );

    transitioned.envelope.advisory = tolerance.mark();
    let body = serde_json::to_value(&transitioned).expect("a Finding always serializes");
    let (staging_dir, ledger_dir) = (evidence_staging_dir(&ledger_root), ledger_root.as_path());
    let targets: Vec<&Path> = if promote {
        vec![staging_dir.as_path(), ledger_dir]
    } else {
        vec![staging_dir.as_path()]
    };
    if let Some(code) =
        crate::write_mode::refuse_unwritable(&targets, "canon findings close", args.json)
    {
        return code;
    }
    match staging.write(&RawWrite(RawRecord(body))) {
        Ok(receipt) => {
            let settled = crate::gate::promote_after_stage(
                "canon findings close",
                "FINDING_INCOMPLETE",
                &ledger_root,
                &receipt.location,
                promote,
                args.json,
            );
            crate::record_scope::wrote(&ledger_root, RecordKind::Finding);
            tolerance.say("canon findings close");
            crate::say!(
                args.json,
                "canon findings close: {} — {} round {} seq {} ({} → {}) — {}",
                settled.landed(&receipt.location),
                args.change_id,
                args.round,
                args.seq,
                existing.disposition().as_str(),
                args.disposition.as_str(),
                settled.suffix()
            );
            if settled.exit_code() == 0 {
                let record = FindingCloseReport {
                    landing: Some(settled.landing(&receipt.location)),
                    change_id: args.change_id.as_str(),
                    round: args.round,
                    seq: args.seq,
                    from: Some(existing.disposition().as_str()),
                    disposition: args.disposition.as_str(),
                };
                crate::next::finish(
                    &repo,
                    "findings close",
                    &crate::next::Scope::ChangeAlone(args.change_id.as_str().to_string()),
                    matches!(settled, crate::gate::StagedOutcome::Staged),
                    args.json,
                    &record,
                );
            }
            settled.exit_code()
        }
        Err(e) => crate::cli_error::refused("WRITE_FAILED", e.to_string())
            .hint(atip::Hint::text(crate::served::operators(
                "check that the path is writable and the disk has room, then run the command again",
            )))
            .emit("canon findings close", args.json),
    }
}

/// `canon findings list` (0.18, #34).
#[derive(Debug, Clone)]
pub struct FindingListArgs {
    pub change_id: ChangeId,
    /// Only findings whose CURRENT disposition is `open`.
    pub open: bool,
    pub json: bool,
    pub page: crate::paging::Page,
    /// `--fields`: the row fields `--json` keeps.
    pub fields: Option<String>,
}

/// The current version of every committed finding on `change_id`, one
/// per `(round, seq, identity)`, ordered by round, seq, then the time it
/// was raised: two reviewers' findings under one id are two rows
/// ([`Finding::identity_key`]). The fold is [`fold_latest_by_key`], the
/// rule [`find_findings`] and the report use, so a closed finding lists
/// with its closing disposition, never the one it was raised with.
enum FindingsReadError {
    Store(canon_store::tier::StoreError),
    Corrupt(canon_model::EvidenceViolation),
}

fn current_findings(
    tier: &GitTier,
    change_id: &ChangeId,
) -> Result<Vec<Finding>, FindingsReadError> {
    let read = tier
        .read(&TierQuery::kind(RecordKind::Finding))
        .map_err(FindingsReadError::Store)?;
    if let Some(corrupt) = read
        .violations
        .iter()
        .find(|v| v.class == canon_model::FailureClass::RecordMalformed)
    {
        return Err(FindingsReadError::Corrupt(corrupt.clone()));
    }
    let versions: Vec<(Finding, String)> = read
        .records
        .into_iter()
        .filter_map(|raw| {
            let finding = Finding::from_body(&raw.0).ok()?;
            (&finding.change_id == change_id).then(|| (finding, content_digest(&raw.0)))
        })
        .collect();
    let mut current: Vec<Finding> = fold_latest_by_key(
        versions,
        |(f, _)| (f.round, f.seq, f.identity_key()),
        |(f, _)| f.envelope.at,
        |(f, _)| f.envelope.schema,
        |(_, digest)| digest.as_str(),
    )
    .into_values()
    .map(|(finding, _)| finding)
    .collect();
    current.sort_by_key(|f| (f.round, f.seq, f.envelope.at));
    Ok(current)
}

/// Print the findings recorded against one change (`canon findings
/// list`, 0.18 #34): round, seq, severity, disposition, reviewer and
/// summary per finding, each at its latest version
/// ([`current_findings`]). `--open` keeps the findings whose current
/// disposition is `open`; `--json` prints `{change_id, findings: [...]}`.
///
/// Committed findings only: a staged one is not yet a record, and its
/// count is named on stderr with the command that commits it. Exit `0`
/// whether or not anything matched; `2` when the ledger cannot be read.
pub fn run_list(repo: &Path, args: &FindingListArgs) -> u8 {
    let repo = resolve_repo_root(repo);
    let ledger_root = match crate::gate::checked_ctx(&repo) {
        Ok(ctx) => ctx.ledger_root,
        Err(e) => return e.emit("canon findings list", args.json),
    };
    let read =
        current_findings(&GitTier::new(&ledger_root), &args.change_id).and_then(|committed| {
            Ok((
                committed,
                current_findings(
                    &GitTier::new(evidence_staging_dir(&ledger_root)),
                    &args.change_id,
                )?
                .len(),
            ))
        });
    let (mut findings, staged) = match read {
        Ok(read) => read,
        Err(FindingsReadError::Store(e)) => {
            return crate::read_cause::repo_error(e.to_string())
                .emit("canon findings list", args.json);
        }
        Err(FindingsReadError::Corrupt(v)) => {
            return crate::cli_error::record_corrupt_from_violation(&v)
                .emit("canon findings list", args.json);
        }
    };
    if args.open {
        findings.retain(|f| f.disposition() == FindingDisposition::Open);
    }
    if let Err(e) = crate::fields::select("findings list", args.fields.as_deref(), None) {
        return e.emit("canon findings list", args.json);
    }
    let (findings, meta) = match crate::paging::paginate(
        "findings list",
        findings,
        |f| format!("{}-{}", f.round, f.seq),
        &args.page,
    ) {
        Ok(paged) => paged,
        Err(e) => return e.emit("canon findings list", args.json),
    };

    // Only a finding settlement makes this command read the sources a reference resolves in.
    let sources = ledger_root
        .join(format!("kind={}", RecordKind::FindingSettlement.as_str()))
        .is_dir()
        .then(|| crate::references::Sources::load(&repo))
        .and_then(|sources| {
            sources
                .map_err(|error| {
                    crate::say_err!(
                        args.json,
                        "canon findings list: settlements not shown: {error}"
                    );
                })
                .ok()
        });
    let settled: Vec<Vec<crate::references::Settled>> = findings
        .iter()
        .map(|finding| {
            sources.as_ref().map_or_else(Vec::new, |sources| {
                serde_json::to_value(finding)
                    .map_or_default(|body| sources.settled(RecordKind::Finding, &body))
            })
        })
        .collect();

    if args.json {
        let rows = findings.iter().zip(settled).map(|(f, settled)| FindingRow {
            id: finding_id(args.change_id.as_str(), f.round, f.seq),
            round: f.round,
            seq: f.seq,
            severity: severity_slug(f.severity),
            disposition: f.disposition().as_str(),
            reviewer: &f.reviewer,
            summary: &f.summary,
            resolution_sha: f.resolution_sha().map(canon_model::Sha::as_str),
            file_ref: f.file_ref.as_deref(),
            file_quote: f.file_quote.as_ref(),
            pointer: f.pointer.as_ref(),
            pointer_resolved: f
                .pointer
                .as_ref()
                .and_then(|ptr| resolve_pointer_by_digest(&repo, &ledger_root, ptr)),
            reason: f.reason.as_deref(),
            closed_by: closer_of(f).map(|actor| actor.agent_id.as_str()),
            closed_role: closer_of(f)
                .and_then(|actor| actor.role.as_ref())
                .map(RoleId::as_str),
            settled,
        });
        crate::json_out::data_with_meta(
            "findings list",
            &FindingListReport {
                change_id: args.change_id.as_str(),
                items: rows.collect(),
            },
            meta.to_json(),
        );
    } else if findings.is_empty() {
        let which = if args.open {
            "open findings"
        } else {
            "findings"
        };
        println!(
            "canon findings list: no committed {which} on change `{}`",
            args.change_id
        );
    } else {
        print!("{}", render_finding_table(&findings, &settled));
        if let Some(line) = meta.human_line() {
            println!("{line}");
        }
    }
    if staged > 0 {
        crate::say_err!(args.json, "canon findings list: {staged} staged finding(s) on change `{}` are not listed until committed — run `canon gate promote`", args.change_id);
    }
    0
}

/// The actor of the version that closed `finding`; `None` while it is open.
fn closer_of(finding: &Finding) -> Option<&Actor> {
    (finding.disposition() != FindingDisposition::Open).then_some(&finding.envelope.actor)
}

/// One header row and one row per finding, columns padded to their
/// widest cell; the summary, last, is never padded and carries the
/// closing reason, when there is one, as a trailing `[reason: …]`.
fn render_finding_table(
    findings: &[Finding],
    settled: &[Vec<crate::references::Settled>],
) -> String {
    const LIST_COLUMNS: usize = 7;
    let header: [&str; LIST_COLUMNS] = [
        "round",
        "seq",
        "severity",
        "disposition",
        "reviewer",
        "closed by",
        "summary",
    ];
    let rows: Vec<[String; LIST_COLUMNS]> = findings
        .iter()
        .zip(settled)
        .map(|(f, settled)| {
            [
                f.round.to_string(),
                f.seq.to_string(),
                severity_slug(f.severity).to_string(),
                f.disposition().as_str().to_string(),
                f.reviewer.clone(),
                match closer_of(f) {
                    Some(actor) => match &actor.role {
                        Some(role) => format!("{} ({role})", actor.agent_id),
                        None => actor.agent_id.clone(),
                    },
                    None => "-".to_string(),
                },
                {
                    let mut cell = f.summary.clone();
                    if let Some(reason) = &f.reason {
                        cell = format!("{cell} [reason: {reason}]");
                    }
                    for reference in settled {
                        cell = format!(
                            "{cell} [settled: {} `{}` — {} ({})]",
                            reference.target, reference.id, reference.reason, reference.approver
                        );
                    }
                    cell
                },
            ]
        })
        .collect();
    let mut widths = header.map(str::len);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: [&str; LIST_COLUMNS]| {
        let mut out = String::new();
        for (i, cell) in cells.iter().enumerate() {
            if i + 1 == cells.len() {
                out.push_str(cell);
            } else {
                out.push_str(cell);
                out.push_str(&" ".repeat(widths[i] - cell.chars().count() + 2));
            }
        }
        out.push('\n');
        out
    };
    let mut out = line(header);
    for row in &rows {
        out.push_str(&line([
            &row[0], &row[1], &row[2], &row[3], &row[4], &row[5], &row[6],
        ]));
    }
    out
}

/// A finding `tier` holds under a natural key, at its latest version, and the record file of that version.
struct Held {
    finding: Finding,
    /// `<change>_<round>_<seq>_<hash>.json`, the name the ledger gives the record.
    file: String,
}

/// The CURRENT findings `tier` holds under `args`' natural key: one per identity
/// ([`Finding::identity_key`]), each at its latest version, never merely the first one read. An id
/// that two reviewers recorded in separate checkouts holds two.
///
/// # Why a fold and not a first match
/// A finding's key can legitimately carry more than one committed
/// record now: that is exactly what a transition appends. Reading the
/// first match would answer with whichever version the walk reached
/// first, so a second close would compare against the ORIGINAL `open`
/// body, miss the no-op, and stage a third record that says nothing new.
/// The fold is `canon_store::fold::fold_latest_by_key` — the ONE
/// supersession rule every reader of this corpus already uses, so this
/// command's idea of "the current disposition" is the same one
/// `.canon/REPORT.md` prints.
///
/// # What it matches on
/// The PARSED record's own key fields, not a re-`format!`ed composite
/// string — [`occupied_by`]'s "never a second `format!` of the
/// composite" rule turned one step further. That function must compare
/// key strings because it works from raw bodies; this one already
/// deserializes to return a `Finding` at all, so comparing the three
/// typed fields is both cheaper and immune to the key grammar changing
/// underneath it.
///
/// A record too malformed to parse as a `Finding` is invisible here for
/// [`occupied_by`]'s stated reason: it carries no readable body, every
/// consumer of the corpus already skips it, and `canon gate promote`
/// refuses it on its own.
fn find_findings(args: &FindingCloseArgs, records: Vec<RawRecord>) -> Vec<Held> {
    let versions: Vec<(Finding, String, serde_json::Value)> = records
        .into_iter()
        .filter_map(|raw| {
            let finding = Finding::from_body(&raw.0).ok()?;
            (finding.change_id == args.change_id
                && finding.round == args.round
                && finding.seq == args.seq)
                .then(|| (finding, content_digest(&raw.0), raw.0))
        })
        .collect();
    fold_latest_by_key(
        versions,
        |(f, _, _)| f.identity_key(),
        |(f, _, _)| f.envelope.at,
        |(f, _, _)| f.envelope.schema,
        |(_, digest, _)| digest.as_str(),
    )
    .into_values()
    .map(|(finding, _, body)| Held {
        file: record_file(&body),
        finding,
    })
    .collect()
}

/// The name the ledger gives the record `body`: `<change>_<round>_<seq>_<hash>.json`.
fn record_file(body: &serde_json::Value) -> String {
    canon_store::partition::expected_relative_path(RecordKind::Finding, body)
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "(unnamed)".to_string())
}

/// The highest seq of any finding of `change` in `round`, in any of `tiers` (0 when there is none): the next free seq is one past it.
fn highest_seq(
    change: &ChangeId,
    round: u32,
    staging: &GitTier,
    committed: &[RawRecord],
) -> Result<u32, canon_store::tier::StoreError> {
    let staged = staging.read(&TierQuery::kind(RecordKind::Finding))?.records;
    let highest = staged
        .iter()
        .chain(committed)
        .filter_map(|raw| Finding::from_body(&raw.0).ok())
        .filter(|finding| &finding.change_id == change && finding.round == round)
        .map(|finding| finding.seq)
        .max();
    Ok(highest.unwrap_or(0))
}

/// The workflow tag of a write on `change`, checked against the records `scope` picks. A call that names no tag, or half
/// of one, is judged without them, so neither picks them.
fn check_tag_of<F: FnOnce() -> Scope>(
    repo: &Path,
    scope: &LazyCell<Scope, F>,
    workflow: Option<&str>,
    step: Option<&str>,
    change: &ChangeId,
    tolerance: &mut Tolerance<'_>,
) -> Result<Option<(String, String)>, CliError> {
    let unread;
    let records = if workflow.is_some() && step.is_some() {
        &scope.records
    } else {
        unread = Snapshot::new(&GateCtx::from_repo(repo).ledger_root);
        &unread
    };
    crate::workflow::commands::check_tag_over(
        repo,
        records,
        workflow,
        step,
        std::slice::from_ref(change),
        tolerance,
    )
}

/// The committed findings `records` holds.
fn committed_findings(records: &Snapshot) -> Result<Vec<RawRecord>, canon_store::tier::StoreError> {
    let read = records.ledger(RecordKind::Finding)?;
    Ok(read.records.iter().map(|raw| (**raw).clone()).collect())
}

/// Whether a review in the ledger or the archive carries `review_id` in its
/// body (0.30), and if so whether it is a plan review (0.61, a finding's
/// stage): `None` when none carries it. The one place `--review` is checked.
/// The archive is read, when no ledger review carries the id, because the next review of the same scenario (or
/// plan) by the same reviewer moves the earlier one there, and its id still
/// names the review a finding came out of. Whether it is a plan review is the
/// gate's judgement ([`canon_gate::review_round_cap::plan_review_ids`],
/// `Review::is_plan`), so a `"plan": null` body is a code-stage review here as
/// there. A review record that does not read (the tiers report it, so its body
/// cannot be searched for the id) may be the one named: when no readable record
/// carries the id and one does not read, the stage cannot be told, so the write
/// refuses (`RECORD_CORRUPT`) rather than guessing `code` or calling the review
/// missing. A store entry the store refuses to read (a symlink, a misplaced
/// file) is such a record too (`RECORD_CORRUPT`, as [`crate::round_cap`] judges
/// it); a store that cannot be read at all is the repository's read error.
fn review_is_plan(
    ledger_root: &Path,
    records: &Snapshot,
    review_id: ReviewId,
) -> Result<Option<bool>, CliError> {
    let wanted = review_id.to_string();
    let unreadable = |e| {
        crate::round_cap::store_unreadable(
            e,
            "whether the finding belongs to the plan stage cannot be told, so nothing was written",
        )
    };
    let carries = |raw: &RawRecord| {
        raw.0.get("review_id").and_then(serde_json::Value::as_str) == Some(wanted.as_str())
    };
    let ledger = GitTier::new(ledger_root);
    // `records` holds the reviews the change turns on; a review it does not hold is looked for in all of them
    let mut history = records
        .ledger(RecordKind::Review)
        .map_err(unreadable)?
        .clone();
    if !history.records.iter().any(|raw| carries(raw)) {
        history = ledger
            .read_shared(&TierQuery::kind(RecordKind::Review))
            .map_err(unreadable)?;
    }
    // One run writes one kind of review under its id, so the ledger's carriers answer alone. No name holds a review id:
    // an id none of them carries is looked for in the whole archive.
    if !history.records.iter().any(|raw| carries(raw)) {
        let archived = ledger
            .archive_names(RecordKind::Review)
            .and_then(|names| names.read(|_| true))
            .map_err(unreadable)?;
        history.records.extend(archived.records);
        history.violations.extend(archived.violations);
    }
    let carrying: Vec<&RawRecord> = history
        .records
        .iter()
        .map(|raw| &**raw)
        .filter(|raw| carries(raw))
        .collect();
    if carrying.is_empty() {
        return match history.violations.first() {
            Some(violation) => Err(crate::round_cap::record_corrupt(&format!(
                "{}: {}; no readable review carries review id `{review_id}` and this review record does not read, so whether it is the one named and whether the finding belongs to the plan stage cannot be told; nothing was written",
                violation.subject, violation.detail
            ))),
            None => Ok(None),
        };
    }
    let mut reviews: Vec<canon_model::Review> = Vec::with_capacity(carrying.len());
    for raw in carrying {
        match serde_json::from_value(raw.0.clone()) {
            Ok(review) => reviews.push(review),
            Err(e) => {
                return Err(crate::round_cap::record_corrupt(&format!(
                    "the review carrying review id `{review_id}` does not read as a review ({e}); whether the finding belongs to the plan stage cannot be told, so nothing was written"
                )))
            }
        }
    }
    Ok(Some(
        canon_gate::review_round_cap::plan_review_ids(&reviews).contains(&review_id),
    ))
}

/// Which tier, if either, already carries a readable finding at
/// `natural_key` — the DIAGNOSTIC half of the `--seq` collision story
/// (module doc), never the enforcement half.
///
/// It cannot be the enforcement half and the module doc says why: this
/// scan and [`run_add`]'s later `staging.write` are separate steps, so a
/// concurrent add can slip between them. `canon_gate::promote`'s
/// `NaturalKeyRule::Unique` is where "one key, one record" is actually
/// made to hold.
///
/// Scoped honestly: it scans the records each tier can READ. A record
/// so malformed that the tier reports it as a violation instead is not
/// matched here — it carries no body to derive a key from, it is
/// invisible to every consumer of the corpus, and `canon gate promote`
/// refuses it on its own. The key is derived with
/// `canon_store::partition::resolve_partition`, the same function the
/// layout itself uses, never a second `format!` of the composite.
fn occupied_by(
    natural_key: &str,
    staging: &GitTier,
    committed: &[RawRecord],
) -> Result<Option<&'static str>, canon_store::tier::StoreError> {
    let holds = |raw: &RawRecord| {
        resolve_partition(RecordKind::Finding, &raw.0)
            .is_ok_and(|key| key.natural_key == natural_key)
    };
    let staged = staging.read(&TierQuery::kind(RecordKind::Finding))?.records;
    Ok(if staged.iter().any(holds) {
        Some("staged")
    } else {
        committed.iter().any(holds).then_some("committed")
    })
}

/// Refuse a `--scenario` the scenario index does not know, naming it,
/// so a finding never scopes a re-verification to a scenario that cannot
/// be evidenced. Matched by id across spec roots, as the finding keys it.
fn check_scenarios_exist(repo: &Path, scope: &Scope, ids: &[ScenarioId]) -> Result<(), CliError> {
    let unreadable = |e: String| crate::read_cause::config_error(e);
    let unknown = |known: &dyn Fn(&ScenarioId) -> bool| -> Vec<String> {
        ids.iter()
            .filter(|id| !known(id))
            .map(|id| format!("`{}`", id.as_str()))
            .collect()
    };
    // the scope names every scenario on record (#374); without that, every record is asked
    let missing = if let Some(on_record) = &scope.on_record {
        unknown(&|id| on_record.iter().any(|s| &s.scenario == id))
    } else {
        let ctx = crate::gate::checked_ctx(repo)?;
        let registry = canon_policy::SchemaRegistry::load();
        let context = canon_gate::GateContext::load(ctx, &registry, Utc::now())
            .map_err(|e| unreadable(e.to_string()))?;
        let indexed = canon_gate::spec_coverage::all_scenarios(&context);
        unknown(&|id| indexed.iter().any(|s| &s.scenario_id == id))
    };
    if missing.is_empty() {
        return Ok(());
    }
    Err(crate::cli_error::refused(
        "SCENARIO_NOT_FOUND",
        format!("no scenario record for {}; a finding names scenarios the index knows, so fresh evidence for them can re-verify its fix", missing.join(", ")),
    )
    .field("/scenario").hint(atip::Hint::text("run `canon inventory sync`, or name an id from `canon query --kind scenario`, then run `canon findings create` again")))
}

/// The commit options of one `canon findings create`, each resolved to the full
/// sha its record stores.
struct ResolvedCommits {
    /// `--rev`, with the code tree it saw.
    reviewed: crate::git_rev::Bound,
    /// `--resolution-rev`, or `HEAD` for a `fixed` finding; `None` for any other disposition.
    resolution: Option<crate::git_rev::Bound>,
    /// `--introduced-rev`; `None` when it was not sourced.
    introduced: Option<Sha>,
}

/// Resolve every commit option through [`crate::git_rev`], or the refusal
/// (`COMMIT_REQUIRED`) of the first that does not resolve (module doc).
fn resolve_commits(repo: &Path, args: &FindingArgs) -> Result<ResolvedCommits, CliError> {
    let reviewed = crate::git_rev::bind(repo, &args.rev)?;
    let resolution = match (args.disposition, args.resolution_rev.as_deref()) {
        (FindingDisposition::Fixed, rev) => Some(crate::git_rev::bind(
            repo,
            rev.unwrap_or(crate::git_rev::DEFAULT_REV),
        )?),
        _ => None,
    };
    let introduced = match args.introduced_rev.as_deref() {
        Some(rev) => {
            let sha = crate::git_rev::resolve_rev(repo, rev)?;
            Some(Sha::parse(&sha).map_err(|e| {
                crate::git_rev::no_commit(format!(
                    "`{rev}` resolves to `{sha}`, which is not a 40-digit sha: {e}"
                ))
            })?)
        }
        None => None,
    };
    Ok(ResolvedCommits {
        reviewed,
        resolution,
        introduced,
    })
}

/// A [`FindingSeverity`]'s operator-facing spelling, matching
/// [`parse_severity`]'s own accepted domain. An exhaustive match rather
/// than a `Debug` render, so a variant added later has to choose its
/// wording here instead of silently leaking a Rust identifier —
/// `crate::evidence::verdict_slug`'s established shape. (There is no
/// counterpart for [`FindingDisposition`]: canon-model already exposes
/// `FindingDisposition::as_str`, and a second spelling of it here is
/// exactly the drift this pattern exists to avoid.)
pub(crate) fn severity_slug(severity: FindingSeverity) -> &'static str {
    match severity {
        FindingSeverity::Blocker => "blocker",
        FindingSeverity::ShouldFix => "should-fix",
        FindingSeverity::Note => "note",
    }
}

/// Parse a ranged `--file-ref` suffix (`path:L` or `path:start-end`) vs a plain path (0.58a F3).
fn split_ranged_file_ref(raw: &str) -> Option<(&str, usize, usize)> {
    let (path, tail) = raw.rsplit_once(':')?;
    if path.is_empty() || tail.is_empty() {
        return None;
    }
    if let Some((start_s, end_s)) = tail.split_once('-') {
        if !start_s.bytes().all(|b| b.is_ascii_digit())
            || !end_s.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let start: usize = start_s.parse().ok()?;
        let end: usize = end_s.parse().ok()?;
        Some((path, start, end))
    } else {
        if !tail.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let line: usize = tail.parse().ok()?;
        Some((path, line, line))
    }
}

/// Resolve a ranged `--file-ref` (`path:L` or `path:start-end`) against the reviewed revision (0.58a F3).
/// Plain paths without a numeric range return `Ok(None)`.
fn resolve_file_quote(
    repo: &Path,
    raw: &str,
    rev_arg: &str,
    reviewed_sha: &canon_model::Sha,
) -> Result<Option<canon_model::TextQuote>, CliError> {
    let Some((rel_path, start, end)) = split_ranged_file_ref(raw) else {
        return Ok(None);
    };
    let unreadable = |detail: String| {
        crate::cli_error::refused("INPUT_INVALID", detail)
            .reason("FILE_REF_UNREADABLE")
            .field("/fileRef")
            .hint(atip::Hint::text(
                "pass a valid 1-based line range for a file present at --rev, pass `--rev <old-rev>` for a deleted file, or cite the plain path without line numbers",
            ))
    };
    if start == 0 || end < start {
        return Err(unreadable(format!(
            "--file-ref `{raw}` has invalid line range {start}-{end}"
        )));
    }
    let committed = if rev_arg == crate::git_rev::DEFAULT_REV {
        crate::git_rev::committed_file(repo, rel_path)
            .map_err(|e| unreadable(format!("--file-ref `{raw}` cannot be read: {e}")))?
    } else {
        None
    };
    let content = if let Some(bytes) = committed {
        String::from_utf8(bytes).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` is not valid UTF-8 at revision `{}`: {e}",
                reviewed_sha.as_str()
            ))
        })?
    } else if rev_arg == crate::git_rev::DEFAULT_REV {
        // the commit has no such file: what is left on a server is a record
        if crate::served::served() && canon_model::paths::leads_out(repo, rel_path) {
            return Err(unreadable(format!(
                "--file-ref `{raw}` is not a place inside the repository"
            )));
        }
        let path = repo.join(rel_path);
        std::fs::read_to_string(&path).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` cannot be read at HEAD/working tree (`{}`): {e}",
                path.display()
            ))
        })?
    } else {
        let spec = format!("{}:{rel_path}", reviewed_sha.as_str());
        let out = canon_store::git::GitCall::new(repo)
            .args(["show", &spec])
            .run()
            .map_err(|e| {
                unreadable(format!(
                    "--file-ref `{raw}` could not be read from git at `{}`: {e}",
                    reviewed_sha.as_str()
                ))
            })?;
        String::from_utf8(out.stdout).map_err(|e| {
            unreadable(format!(
                "--file-ref `{raw}` is not valid UTF-8 at revision `{}`: {e}",
                reviewed_sha.as_str()
            ))
        })?
    };
    // Collect byte spans of each line (1-based).
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut offset = 0usize;
    for piece in content.split_inclusive('\n') {
        let trimmed_len = piece
            .strip_suffix("\r\n")
            .or_else(|| piece.strip_suffix('\n'))
            .map_or(piece.len(), str::len);
        spans.push((offset, offset + trimmed_len));
        offset += piece.len();
    }
    if content.is_empty() || end > spans.len() {
        return Err(unreadable(format!(
            "--file-ref `{raw}` line range {start}-{end} is out of bounds (file has {} line(s))",
            spans.len()
        )));
    }
    let byte_start = spans[start - 1].0;
    let byte_end = spans[end - 1].1;
    let exact = content[byte_start..byte_end].to_string();
    let prefix_text: String = content[..byte_start]
        .chars()
        .rev()
        .take(32)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let suffix_text: String = content[byte_end..].chars().take(32).collect();
    Ok(Some(canon_model::TextQuote {
        exact,
        prefix: (!prefix_text.is_empty()).then_some(prefix_text),
        suffix: (!suffix_text.is_empty()).then_some(suffix_text),
    }))
}

/// Resolve `--pointer <record-path>#<json-pointer>` against committed ledger/archive records (0.58a F5).
fn resolve_record_pointer(
    repo: &Path,
    ledger_root: &Path,
    raw: &str,
) -> Result<canon_model::RecordPointer, CliError> {
    let unresolved = |detail: String| {
        crate::cli_error::refused("INPUT_INVALID", detail)
            .reason("POINTER_UNRESOLVED")
            .field("/pointer")
            .hint(atip::Hint::text(
                "pass `--pointer <committed-record-path>#<rfc-6901-json-pointer>` targeting an existing member of a newest-generation committed record",
            ))
    };
    let Some((record_path, json_pointer)) = raw.split_once('#') else {
        return Err(unresolved(format!(
            "--pointer `{raw}` must be `<record-path>#<json-pointer>`"
        )));
    };
    if record_path.is_empty() || (!json_pointer.is_empty() && !json_pointer.starts_with('/')) {
        return Err(unresolved(format!(
            "--pointer `{raw}` carries an invalid path or RFC 6901 JSON Pointer"
        )));
    }
    // Locate the committed record file (never absolute, never `..`, never `_staging`,
    // and strictly inside a committed `kind=*` directory under ledger or archive).
    let raw_rel = Path::new(record_path);
    if raw_rel.is_absolute()
        || raw_rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` must be a relative path inside the committed ledger or archive"
        )));
    }
    // one record of an evidence file is named by its line, as the messages about it do: `<file>:<line>`
    let (file_path, line) = match record_path.rsplit_once(':') {
        Some((file, number)) if file.ends_with(EVIDENCE_FILE) => {
            (file, number.parse::<usize>().ok())
        }
        _ => (record_path, None),
    };
    let raw_rel = Path::new(file_path);
    let candidate_paths = [repo.join(raw_rel), ledger_root.join(raw_rel)];
    let resolved_path = candidate_paths
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| unresolved(format!("--pointer target `{record_path}` does not exist")))?;
    let canonical_target = std::fs::canonicalize(&resolved_path).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` cannot be resolved: {e}"
        ))
    })?;
    let staging_dir = evidence_staging_dir(ledger_root);
    if std::fs::canonicalize(&staging_dir)
        .is_ok_and(|canon_staging| canonical_target.starts_with(&canon_staging))
        || resolved_path.starts_with(&staging_dir)
    {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` is staged, not committed"
        )));
    }
    let is_committed_kind_file = |root: &Path| -> bool {
        let Ok(canon_root) = std::fs::canonicalize(root) else {
            return false;
        };
        let Ok(rel) = canonical_target.strip_prefix(&canon_root) else {
            return false;
        };
        rel.components()
            .next()
            .is_some_and(|dir| dir.as_os_str().to_string_lossy().starts_with("kind="))
            && rel.components().count() > 1
            && (rel.extension().is_some_and(|e| e == "json") || is_evidence_file(rel))
    };
    let in_ledger = is_committed_kind_file(ledger_root);
    let in_archive = canon_store::archive::archive_root_of(ledger_root)
        .as_deref()
        .is_some_and(is_committed_kind_file);
    if !in_ledger && !in_archive {
        return Err(unresolved(format!(
            "--pointer target `{record_path}` is not a committed ledger or archive record"
        )));
    }
    let bytes = std::fs::read(&canonical_target).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` cannot be read: {e}"
        ))
    })?;
    let text = if is_evidence_file(&canonical_target) {
        let mut lines = bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty());
        let found = match line {
            Some(number) => number.checked_sub(1).and_then(|before| lines.nth(before)),
            None => lines.next().filter(|_| lines.next().is_none()),
        };
        found.ok_or_else(|| {
            unresolved(format!(
                "--pointer target `{record_path}` is a file of several evidence records; name one as `{file_path}:<line>`"
            ))
        })?
    } else {
        &*bytes
    };
    let doc: serde_json::Value = serde_json::from_slice(text).map_err(|e| {
        unresolved(format!(
            "--pointer target `{record_path}` is not valid JSON: {e}"
        ))
    })?;
    let Some(digest) = doc
        .get("digest")
        .and_then(serde_json::Value::as_str)
        .filter(|d| canon_model::jcs::is_valid_jcs_digest(d))
    else {
        return Err(crate::cli_error::refused(
            "INPUT_INVALID",
            format!(
                "--pointer target `{record_path}` is an older-generation record with no JCS `digest`"
            ),
        )
        .reason("POINTER_TARGET_LEGACY")
        .field("/pointer")
        .hint(atip::Hint::text(
            "point `--pointer` at a newest-generation committed record that carries a `digest`",
        )));
    };
    if doc.pointer(json_pointer).is_none() {
        return Err(unresolved(format!(
            "--pointer `{json_pointer}` does not resolve in `{record_path}`"
        )));
    }
    Ok(canon_model::RecordPointer {
        digest: digest.to_string(),
        pointer: json_pointer.to_string(),
        path: record_path.to_string(),
    })
}

/// Resolve a stored [`canon_model::RecordPointer`] by its target JCS `digest` across both the
/// committed ledger and `.canon/archive/`, so archiving the target record does not break the
/// pointer (0.58a F5).
fn resolve_pointer_by_digest(
    repo: &Path,
    ledger_root: &Path,
    ptr: &canon_model::RecordPointer,
) -> Option<ResolvedRecordPointer> {
    let archive_root = canon_store::archive::archive_root_of(ledger_root);
    let mut roots: Vec<(&Path, bool)> = vec![(ledger_root, false)];
    if let Some(arch) = archive_root.as_deref() {
        roots.push((arch, true));
    }
    let digest = canon_store::evidence_files::FieldText::new("digest");
    let holds = |text: &[u8]| {
        serde_json::from_slice::<serde_json::Value>(text)
            .ok()
            .filter(|doc| {
                doc.get("digest").and_then(serde_json::Value::as_str) == Some(ptr.digest.as_str())
            })
    };
    for (root, archived) in roots {
        let mut files = Vec::new();
        committed_files(root, &mut files);
        for path in files {
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let (doc, line) = if is_evidence_file(&path) {
                let found = bytes
                    .split(|byte| *byte == b'\n')
                    .enumerate()
                    .filter(|(_, line)| digest.values(line).any(|found| found == ptr.digest))
                    .find_map(|(before, line)| Some((holds(line)?, before + 1)));
                match found {
                    Some((doc, number)) => (doc, Some(number)),
                    None => continue,
                }
            } else {
                match holds(&bytes) {
                    Some(doc) => (doc, None),
                    None => continue,
                }
            };
            let value = match doc.pointer(&ptr.pointer)? {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let mut rel = path
                .strip_prefix(repo)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if let Some(number) = line {
                rel.push_str(&format!(":{number}"));
            }
            return Some(ResolvedRecordPointer {
                path: rel,
                archived,
                value,
            });
        }
    }
    None
}

const EVIDENCE_FILE: &str = ".jsonl";

fn is_evidence_file(path: &Path) -> bool {
    path.to_string_lossy().ends_with(EVIDENCE_FILE)
}

/// The record files below the `kind=` directories of `root`.
fn committed_files(root: &Path, out: &mut Vec<std::path::PathBuf>) {
    let kinds = std::fs::read_dir(root).into_iter().flatten().flatten();
    let mut folders: Vec<_> = kinds
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("kind="))
        .map(|entry| entry.path())
        .collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(_)
                    if path.extension().is_some_and(|e| e == "json") || is_evidence_file(&path) =>
                {
                    out.push(path);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_store::git::GitCall;

    /// A close by a caller who declared the role its disposition needs (`rejected` and `deferred` are the reviewer's), else none, whoever
    /// runs the tests: the role of the environment is never read here.
    fn run_close(repo: &Path, args: &FindingCloseArgs) -> u8 {
        let dismisses = matches!(
            args.disposition,
            FindingDisposition::Rejected | FindingDisposition::Deferred
        );
        run_close_as(repo, args, dismisses.then_some(crate::role::Role::Reviewer))
    }

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_severity("minor").unwrap_err();
        parse_disposition("wontfix").unwrap_err();
        parse_introduced_rev("self").unwrap_err();
        parse_introduced_rev(" ").unwrap_err();
        parse_change_id("Bad Id").unwrap_err();
    }

    fn args(change_id: &str, round: u32, seq: u32) -> FindingArgs {
        FindingArgs {
            change_id: ChangeId::parse(change_id).unwrap(),
            rev: "HEAD".to_string(),
            round,
            seq,
            severity: FindingSeverity::Blocker,
            disposition: FindingDisposition::Open,
            reviewer: "reviewer-1".to_string(),
            summary: "the release count was typed from memory".to_string(),
            resolution_rev: None,
            introduced_rev: None,
            introduced_unknown: true,
            review_id: None,
            escalation: None,
            file_ref: None,
            pointer: None,
            scenario_ids: Vec::new(),
            actor_id: "canon".to_string(),
            role: None,
            session_id: None,
            workflow: None,
            step: None,
            promote: crate::write_mode::PromoteFlag::Config,
            json: false,
        }
    }

    fn repo() -> tempfile::TempDir {
        git_repo().0
    }

    fn files() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: local\n")
            .expect("writing canon.yaml");
        dir
    }

    fn staged_bodies(repo: &Path) -> Vec<serde_json::Value> {
        let staging = GitTier::new(evidence_staging_dir(&GateCtx::from_repo(repo).ledger_root));
        staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading staging")
            .records
            .into_iter()
            .map(|raw| raw.0)
            .collect()
    }

    /// The fixture files committed as one git commit, which every
    /// revision-binding command needs.
    fn git_repo() -> (tempfile::TempDir, Sha) {
        let dir = files();
        let git = |args: &[&str]| {
            GitCall::new(dir.path())
                .args(args)
                .run()
                .unwrap_or_else(|error| panic!("{error}"));
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "test@canon.invalid"]);
        git(&["config", "user.name", "canon test"]);
        git(&["add", "canon.yaml"]);
        git(&["commit", "-q", "-m", "initial"]);
        let out = GitCall::new(dir.path())
            .args(["rev-parse", "HEAD"])
            .run()
            .expect("git rev-parse");
        let head = Sha::parse(out.stdout_trimmed()).expect("HEAD is a 40-hex sha");
        (dir, head)
    }

    /// The three revision flags with the mutation that sets each one.
    /// `--resolution-rev` drags `--disposition fixed` along, or the
    /// coherence refusal fires first and the revision check never runs.
    fn rev_flags() -> [(&'static str, FlagMutation); 3] {
        [
            ("--rev", |a: &mut FindingArgs, r: &str| {
                a.rev = r.to_string();
            }),
            ("--introduced-rev", |a: &mut FindingArgs, r: &str| {
                a.introduced_rev = Some(r.to_string());
            }),
            ("--resolution-rev", |a: &mut FindingArgs, r: &str| {
                a.disposition = FindingDisposition::Fixed;
                a.resolution_rev = Some(r.to_string());
            }),
        ]
    }

    type FlagMutation = fn(&mut FindingArgs, &str);

    /// A revision that names no commit is refused on every flag, and a
    /// refused add stages nothing.
    #[test]
    fn a_revision_that_names_no_commit_is_refused_on_every_flag() {
        for revision in ["f".repeat(40), "no-such-branch".to_string()] {
            for (label, apply) in rev_flags() {
                let (dir, _head) = git_repo();
                let mut fabricating = args("s43-findings-are-records", 2, 10);
                apply(&mut fabricating, &revision);
                assert_eq!(
                    run_add(dir.path(), &fabricating),
                    2,
                    "{label} accepted `{revision}`"
                );
                assert!(
                    staged_bodies(dir.path()).is_empty(),
                    "{label}: a refused add must stage nothing"
                );
            }
        }
    }

    /// Outside a git work tree there is nothing to bind to: refused.
    #[test]
    fn outside_a_git_checkout_the_add_is_refused() {
        let dir = files();
        assert!(
            !dir.path().join(".git").exists(),
            "the premise: this fixture is not a checkout"
        );
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 2, 12)),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A revision this repository holds goes through on every flag, in
    /// any spelling git resolves, and is stored as the full sha.
    #[test]
    fn a_revision_this_repository_holds_is_accepted_and_stored_in_full() {
        let (dir, head) = git_repo();
        let mut resolvable = args("s43-findings-are-records", 2, 11);
        resolvable.rev = head.as_str()[..8].to_string();
        resolvable.introduced_rev = Some("HEAD".to_string());
        resolvable.introduced_unknown = false;
        resolvable.disposition = FindingDisposition::Fixed;
        resolvable.resolution_rev = Some("main".to_string());
        assert_eq!(run_add(dir.path(), &resolvable), 0);
        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        for field in ["reviewed_sha", "introduced_by", "resolution_sha"] {
            assert_eq!(staged[0][field].as_str(), Some(head.as_str()), "{field}");
        }
    }

    /// The round-trip contract at the authoring surface: a record this
    /// command STAGED is a record the tier's own read returns, with no
    /// violations. `staging.read()` runs the identical
    /// `canon_store::partition::validate_body` the committed read path
    /// does, so a body canon wrote and canon cannot read would surface
    /// here as a violation rather than a record.
    #[test]
    fn every_staged_record_reads_back_without_a_violation() {
        let dir = repo();

        for (seq, apply) in [
            (1, (|_: &mut FindingArgs| {}) as fn(&mut FindingArgs)),
            (2, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Fixed;
                a.resolution_rev = Some("HEAD".to_string());
            }),
            (3, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Rejected;
            }),
            (4, |a: &mut FindingArgs| {
                a.disposition = FindingDisposition::Deferred;
            }),
        ] {
            let mut authored = args("s43-findings-are-records", 9, seq);
            apply(&mut authored);
            assert_eq!(run_add(dir.path(), &authored), 0, "seq {seq}");
        }

        let staging = GitTier::new(evidence_staging_dir(
            &GateCtx::from_repo(dir.path()).ledger_root,
        ));
        let read_back = staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading staging");
        assert!(
            read_back.violations.is_empty(),
            "canon wrote records canon cannot read: {:?}",
            read_back.violations
        );
        assert_eq!(read_back.records.len(), 4);
    }

    /// The whole point of `--seq` being required: the second add at an
    /// occupied key is REFUSED, not staged. Without this, two records
    /// would sit under one finding's identity and inflate the count s43
    /// exists to make trustworthy.
    #[test]
    fn a_second_add_at_an_occupied_natural_key_is_refused_naming_the_key() {
        let dir = repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 1)),
            0
        );

        let mut clashing = args("s43-findings-are-records", 1, 1);
        // A DIFFERENT body at the SAME key — the case `GitTier::write`'s
        // own duplicate-path check cannot catch, because the content
        // digest in the filename differs.
        clashing.summary = "a completely different finding".to_string();
        assert_eq!(run_add(dir.path(), &clashing), 2);

        assert_eq!(
            staged_bodies(dir.path()).len(),
            1,
            "the clashing add must stage nothing"
        );
    }

    /// A different `seq` in the same round is a different finding and
    /// must go through — the collision check must not be a blanket
    /// per-round refusal.
    #[test]
    fn a_different_seq_in_the_same_round_stages_normally() {
        let dir = repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 1)),
            0
        );
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 1, 2)),
            0
        );
        assert_eq!(staged_bodies(dir.path()).len(), 2);
    }

    /// An add with no `--rev` binds HEAD and records the code tree.
    #[test]
    fn an_add_without_rev_records_head_and_its_code_tree() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s43-findings-are-records", 8, 1)),
            0
        );

        let body = &staged_bodies(dir.path())[0];
        assert_eq!(body["reviewed_sha"].as_str(), Some(head.as_str()), "{body}");
        assert!(body["code_tree"].is_string(), "{body}");
        assert!(body["worktree_dirty"].is_boolean(), "{body}");
        assert!(body.get("introduced_by").is_none(), "{body}");
        assert!(body.get("resolution_sha").is_none(), "{body}");
        assert_eq!(body["change_id"], "s43-findings-are-records");
        assert_eq!(body["round"], 8);
        assert_eq!(body["disposition"], "open");
    }

    /// The `Fixed` path builds through `fixed_by`, so the staged body
    /// carries both halves of the biconditional.
    #[test]
    fn a_fixed_finding_stages_with_its_resolution_sha() {
        let (dir, head) = git_repo();
        let mut fixed = args("s43-findings-are-records", 2, 1);
        fixed.disposition = FindingDisposition::Fixed;
        fixed.resolution_rev = Some("HEAD".to_string());
        fixed.introduced_unknown = false;
        fixed.introduced_rev = Some("HEAD".to_string());
        assert_eq!(run_add(dir.path(), &fixed), 0);

        let body = &staged_bodies(dir.path())[0];
        assert_eq!(body["disposition"], "fixed");
        assert_eq!(body["resolution_sha"].as_str(), Some(head.as_str()));
        assert_eq!(body["introduced_by"].as_str(), Some(head.as_str()));
        assert!(body["resolution_code_tree"].is_string(), "{body}");
    }

    /// `fixed` with no `--resolution-rev` resolves HEAD.
    #[test]
    fn fixed_without_a_resolution_rev_defaults_to_head() {
        let (dir, head) = git_repo();
        let mut fixed = args("s43-findings-are-records", 3, 1);
        fixed.disposition = FindingDisposition::Fixed;
        assert_eq!(run_add(dir.path(), &fixed), 0);
        assert_eq!(
            staged_bodies(dir.path())[0]["resolution_sha"].as_str(),
            Some(head.as_str())
        );
    }

    #[test]
    fn severity_slug_round_trips_through_parse_severity() {
        for severity in [
            FindingSeverity::Blocker,
            FindingSeverity::ShouldFix,
            FindingSeverity::Note,
        ] {
            assert_eq!(
                parse_severity(severity_slug(severity)),
                Ok(severity),
                "{severity:?}"
            );
        }
    }

    #[test]
    fn parse_disposition_accepts_exactly_the_models_own_wire_spellings() {
        for disposition in [
            FindingDisposition::Open,
            FindingDisposition::Fixed,
            FindingDisposition::Rejected,
            FindingDisposition::Deferred,
        ] {
            assert_eq!(
                parse_disposition(disposition.as_str()),
                Ok(disposition),
                "{disposition:?}"
            );
        }
        assert!(
            parse_disposition("fix-of-fix").is_err(),
            "fix-of-fix is DERIVED and must never be an authorable disposition"
        );
    }

    fn close_args(
        change_id: &str,
        round: u32,
        seq: u32,
        disposition: FindingDisposition,
    ) -> FindingCloseArgs {
        FindingCloseArgs {
            change_id: ChangeId::parse(change_id).unwrap(),
            round,
            seq,
            disposition,
            resolution_rev: None,
            reason: matches!(
                disposition,
                FindingDisposition::Rejected | FindingDisposition::Deferred
            )
            .then(|| "by design".to_string()),
            actor_id: "canon".to_string(),
            role: Some(RoleId::parse("reviewer").unwrap()),
            session_id: None,
            workflow: None,
            step: None,
            promote: crate::write_mode::PromoteFlag::Config,
            json: false,
        }
    }

    fn committed_bodies(repo: &Path) -> Vec<serde_json::Value> {
        let committed = GitTier::new(GateCtx::from_repo(repo).ledger_root);
        committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading ledger")
            .records
            .into_iter()
            .map(|raw| raw.0)
            .collect()
    }

    /// Commit whatever is staged, the way `canon gate promote` would,
    /// so the close path under test sees a COMMITTED occupant. Written
    /// through the tier rather than by moving files, so the committed
    /// copy lands at its own content-derived path.
    fn promote_staged(repo: &Path) {
        let ledger_root = GateCtx::from_repo(repo).ledger_root;
        let staging = GitTier::new(evidence_staging_dir(&ledger_root));
        let committed = GitTier::new(&ledger_root);
        for raw in staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .expect("reading staging")
            .records
        {
            committed
                .write(&RawWrite(raw))
                .expect("committing the staged finding");
        }
        std::fs::remove_dir_all(evidence_staging_dir(&ledger_root)).expect("draining staging");
    }

    /// The gap s46 closes. A finding raised `open` at review time — the
    /// honest moment — must be closeable, and before `close` existed the
    /// disposition columns could only ever report the state a finding
    /// was BORN in.
    #[test]
    fn close_stages_a_transition_that_preserves_every_content_field() {
        let (dir, _initial) = git_repo();
        let src = dir.path().join("crates/canon-cli/src/finding.rs");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, "line one\nline two\nline three\n").unwrap();
        canon_store::git::GitCall::new(dir.path())
            .args(["add", "crates/canon-cli/src/finding.rs"])
            .run()
            .unwrap();
        canon_store::git::GitCall::new(dir.path())
            .args(["commit", "-m", "add cited file"])
            .run()
            .unwrap();
        let head = canon_store::git::GitCall::new(dir.path())
            .args(["rev-parse", "HEAD"])
            .run()
            .unwrap()
            .stdout_trimmed();
        let mut raised = args("s44-spec-derived-worklist", 1, 1);
        raised.file_ref = Some("crates/canon-cli/src/finding.rs:1-2".to_string());
        raised.introduced_rev = Some(head.clone());
        raised.introduced_unknown = false;
        raised.rev = head.clone();
        assert_eq!(run_add(dir.path(), &raised), 0);
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.clone());
        close.actor_id = "someone-who-fixed-it".to_string();
        assert_eq!(run_close(dir.path(), &close), 0);

        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        let body = &staged[0];
        assert_eq!(body["disposition"].as_str(), Some("fixed"));
        assert_eq!(body["resolution_sha"].as_str(), Some(head.as_str()));
        for (field, expected) in [
            ("severity", "blocker"),
            ("reviewer", "reviewer-1"),
            ("summary", "the release count was typed from memory"),
            ("file_ref", "crates/canon-cli/src/finding.rs:1-2"),
        ] {
            assert_eq!(
                body[field].as_str(),
                Some(expected),
                "`{field}` is READ from the committed record, never re-typed"
            );
        }
        assert_eq!(
            body["introduced_by"].as_str(),
            Some(head.as_str()),
            "the sourced introducing commit survives the transition"
        );
        assert_eq!(body["reviewed_sha"].as_str(), Some(head.as_str()));
        assert_eq!(
            body["actor"]["agent_id"].as_str(),
            Some("someone-who-fixed-it"),
            "the TRANSITION's author is recorded, not the original finding's"
        );
    }

    /// The committed record is untouched: the ledger is append-only and
    /// the pair IS the history.
    #[test]
    fn close_never_edits_the_record_it_supersedes() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let before = committed_bodies(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        assert_eq!(
            committed_bodies(dir.path()),
            before,
            "close appends; it must never rewrite the committed corpus"
        );
    }

    /// Re-running a close is how a caller recovers from a half-finished
    /// batch, so it exits 0 — but it must stage NOTHING, because an
    /// identical disposition carries no new fact and `canon gate
    /// promote` would refuse the append.
    #[test]
    fn closing_to_the_current_disposition_is_a_no_op_that_stages_nothing() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        promote_staged(dir.path());

        assert_eq!(
            run_close(dir.path(), &close),
            0,
            "a repeated close is recovery, not an error"
        );
        assert!(
            staged_bodies(dir.path()).is_empty(),
            "the current disposition is already `fixed`, so there is nothing to append"
        );
    }

    /// The no-op is judged against the CURRENT version. Reading the
    /// first record at the key instead would compare a second close
    /// against the original `open` body and stage a third record saying
    /// nothing new.
    #[test]
    fn the_current_disposition_is_the_latest_version_not_the_first_read() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 0);
        promote_staged(dir.path());
        assert_eq!(
            committed_bodies(dir.path()).len(),
            1,
            "the ledger holds the key's current version: the fixed one"
        );
        let ledger_root = GateCtx::from_repo(dir.path()).ledger_root;
        assert_eq!(
            GitTier::new(ledger_root)
                .read_history(RecordKind::Finding)
                .unwrap()
                .records
                .len(),
            2,
            "the open version it replaced is in the archive"
        );

        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    1,
                    1,
                    FindingDisposition::Rejected
                )
            ),
            0
        );
        let staged = staged_bodies(dir.path());
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0]["disposition"].as_str(), Some("rejected"));
        assert!(staged[0].get("resolution_sha").is_none(), "moving off `fixed` clears the sha rather than leaving it to contradict the disposition");
    }

    /// `close` moves an EXISTING finding. Authoring a new one is `add`,
    /// and conflating them would let a typo in `--seq` mint a finding
    /// nobody raised.
    #[test]
    fn close_refuses_a_key_no_committed_finding_holds() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    9,
                    9,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A staged-but-unpromoted finding has no recorded disposition to
    /// move, and `canon gate promote` refuses two transitions of one key
    /// in a single drain. Editing the staged copy is the honest repair,
    /// and the refusal says so.
    #[test]
    fn close_refuses_a_finding_that_was_never_committed() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some(head.to_string());
        assert_eq!(run_close(dir.path(), &close), 2);
        assert_eq!(
            staged_bodies(dir.path()).len(),
            1,
            "the staged original is left exactly as it was"
        );
    }

    /// `close --disposition fixed` with no `--resolution-rev` resolves
    /// HEAD; any other disposition refuses one.
    #[test]
    fn close_defaults_fixed_to_head_and_refuses_a_rev_on_other_dispositions() {
        let (dir, head) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut with_rev = close_args(
            "s44-spec-derived-worklist",
            1,
            1,
            FindingDisposition::Rejected,
        );
        with_rev.resolution_rev = Some(head.to_string());
        assert_eq!(
            run_close(dir.path(), &with_rev),
            2,
            "only a `fixed` finding was closed by a commit"
        );
        assert!(
            staged_bodies(dir.path()).is_empty(),
            "the refusal stages nothing"
        );

        assert_eq!(
            run_close(
                dir.path(),
                &close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed)
            ),
            0
        );
        assert_eq!(
            staged_bodies(dir.path())[0]["resolution_sha"].as_str(),
            Some(head.as_str())
        );
    }

    /// A resolution sha nobody can check out closes nothing.
    #[test]
    fn close_refuses_a_resolution_sha_this_repo_does_not_hold() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());

        let mut close = close_args("s44-spec-derived-worklist", 1, 1, FindingDisposition::Fixed);
        close.resolution_rev = Some("b".repeat(40));
        assert_eq!(run_close(dir.path(), &close), 2);
        assert!(staged_bodies(dir.path()).is_empty());
    }

    /// A declared role that is not the reviewer's closes `rejected` and `deferred` nowhere, and the declared role is the caller's to give.
    #[test]
    fn a_declared_implementer_does_not_close_rejected_and_a_declared_reviewer_does() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_add(dir.path(), &args("s44-spec-derived-worklist", 1, 1)),
            0
        );
        promote_staged(dir.path());
        let mut close = close_args(
            "s44-spec-derived-worklist",
            1,
            1,
            FindingDisposition::Rejected,
        );
        close.role = None;
        assert_eq!(
            run_close_as(dir.path(), &close, Some(crate::role::Role::Implementer)),
            2
        );
        assert!(staged_bodies(dir.path()).is_empty());
        assert_eq!(
            run_close_as(dir.path(), &close, Some(crate::role::Role::Reviewer)),
            0
        );
    }

    /// A finding is never reopened: `findings close` takes the three dispositions that close one, and a defect that came back is a new finding.
    #[test]
    fn close_takes_the_three_closing_dispositions_and_not_open() {
        use clap::builder::TypedValueParser as _;
        let command = clap::Command::new("close");
        let parser = close_disposition_parser();
        for word in ["fixed", "rejected", "deferred"] {
            assert!(
                parser
                    .parse_ref(&command, None, std::ffi::OsStr::new(word))
                    .is_ok(),
                "{word}"
            );
        }
        assert!(
            parser
                .parse_ref(&command, None, std::ffi::OsStr::new("open"))
                .is_err(),
            "`open` closes nothing"
        );
        assert_eq!(CLOSE_DISPOSITION_VALUES, ["fixed", "rejected", "deferred"]);
    }

    /// 1-based, like `add`'s: no finding was ever authored under a 0.
    #[test]
    fn close_refuses_a_zero_round_or_seq() {
        let (dir, _) = git_repo();
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    0,
                    1,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
        assert_eq!(
            run_close(
                dir.path(),
                &close_args(
                    "s44-spec-derived-worklist",
                    1,
                    0,
                    FindingDisposition::Rejected
                )
            ),
            2
        );
    }

    /// PR 323 AR-4: a review whose body says `"plan": null` is not a plan review (the gate's `Review::is_plan`), so a
    /// finding naming it is a code-stage finding, as the gate derives it.
    #[test]
    fn a_review_whose_plan_is_null_is_not_a_plan_review() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let mut body = serde_json::to_value(&review).unwrap();
        body["plan"] = serde_json::Value::Null;
        GitTier::new(&ledger)
            .write(&RawWrite(RawRecord(body)))
            .unwrap();
        assert_eq!(
            review_is_plan(&ledger, &Snapshot::new(&ledger), review_id).ok(),
            Some(Some(false))
        );
        assert_eq!(
            review_is_plan(&ledger, &Snapshot::new(&ledger), ReviewId::new()).ok(),
            Some(None)
        );
    }

    /// PR 323 R2-4: the review a finding names does not read as a review (the tier reports it), so whether the finding is a
    /// plan-stage one cannot be told: the write refuses (`RECORD_CORRUPT`) rather than storing it as a code-stage finding or
    /// calling the review missing.
    #[test]
    fn a_review_that_does_not_read_refuses_rather_than_defaulting_the_stage() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let mut body = serde_json::to_value(&review).unwrap();
        assert!(
            body.get("pin").is_some_and(serde_json::Value::is_string),
            "{body}"
        );
        body["pin"] = serde_json::json!(5);
        GitTier::new(&ledger)
            .write(&RawWrite(RawRecord(body)))
            .unwrap();
        let refusal = review_is_plan(&ledger, &Snapshot::new(&ledger), review_id)
            .expect_err("a review that does not read");
        assert_eq!(refusal.code(), "RECORD_CORRUPT");
    }

    /// PR 323 R3-3: a review store entry the store refuses to read (here a symlink) is judged as `RECORD_CORRUPT`, as the
    /// round checks of `crate::round_cap` judge it, not as the repository's read error.
    #[cfg(unix)]
    #[test]
    fn a_review_store_entry_the_store_refuses_is_record_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = dir.path().join(".canon/ledger");
        let review_id = ReviewId::new();
        let review = canon_model::Review::for_change(
            Envelope::new(
                1,
                RecordKind::Review,
                Utc::now(),
                Actor::new("r", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ProjectId::parse("root").unwrap(),
            ChangeId::parse("c").unwrap(),
            "r",
            "head",
            canon_model::ProvenanceRef::OriginalSpecRef(".canon/changes/c/brief.md".into()),
        )
        .with_review_id(review_id);
        let receipt = GitTier::new(&ledger).write(&review).unwrap();
        let written = ledger.join(&receipt.location);
        let linked = written.with_file_name("linked.json");
        std::os::unix::fs::symlink(&written, &linked).unwrap();
        let refusal = review_is_plan(&ledger, &Snapshot::new(&ledger), review_id)
            .expect_err("a store entry the store refuses to read");
        assert_eq!(refusal.code(), "RECORD_CORRUPT");
    }
}
