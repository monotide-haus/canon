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
//! `open-blocker` like one a reviewer raised.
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
//!
//! [`occupied_by`]: add::occupied_by

use crate::advisory::Tolerance;
use crate::cli_error::CliError;
use crate::record_scope::Scope;
use canon_gate::GateCtx;
#[cfg(doc)]
use canon_model::FindingDisposition;
use canon_model::{
    Actor, ChangeId, Finding, FindingSeverity, RawRecord, RecordKind, RoleId, SessionId,
};
use canon_store::git_tier::GitTier;
use canon_store::snapshot::Snapshot;
use canon_store::tier::{Tier, TierQuery};
use std::cell::LazyCell;
use std::path::Path;

mod add;
mod arguments;
mod citations;
mod close;
mod list;

pub(crate) use add::check_add;
pub use add::{run_add, FindingAddReport, FindingArgs};
pub use arguments::{
    accept_introduced_rev, close_disposition_parser, disposition_parser, parse_change_id,
    parse_disposition, parse_finding_key, parse_introduced_rev, parse_review_id, parse_severity,
    severity_parser, FindingArgError, FindingKey, CLOSE_DISPOSITION_VALUES, DISPOSITION_VALUES,
    SEVERITY_VALUES,
};
pub use citations::ResolvedRecordPointer;
pub use close::{run_close, FindingCloseArgs, FindingCloseReport};
pub use list::{run_list, FindingListArgs, FindingListReport, FindingRow};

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::evidence_staging_dir;
    use canon_model::{FindingDisposition, Sha};
    use canon_store::git::GitCall;

    pub(crate) fn args(change_id: &str, round: u32, seq: u32) -> FindingArgs {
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
            repro_cmd: None,
            observed: None,
            expected_outcome: None,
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

    pub(crate) fn repo() -> tempfile::TempDir {
        git_repo().0
    }

    pub(crate) fn files() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::fs::write(dir.path().join("canon.yaml"), "storage:\n  mode: local\n")
            .expect("writing canon.yaml");
        dir
    }

    pub(crate) fn staged_bodies(repo: &Path) -> Vec<serde_json::Value> {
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
    pub(crate) fn git_repo() -> (tempfile::TempDir, Sha) {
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
}
