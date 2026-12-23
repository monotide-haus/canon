//! Staging → promote (design decision 5, O13 `cmd_promote`; extended by
//! s15 P3b / design D10 to `RecordKind::Divergence`). Reviewers write
//! unordered records under `_staging/` (no `run_seq`); [`promote`]
//! assigns a monotonic per-`(role, surface)` `run_seq` to `EvidenceRecord`
//! candidates, re-validates each candidate with the SAME structural check
//! the gate itself applies, writes the committed file, and deletes the
//! staging source. Generalizes `tools/parity.py`'s `_next_run_seq` +
//! `cmd_promote` (the donor parity-harness audit's divergence-log notes
//! §3.2/§3.5) over this crate's `EvidenceRecord`
//! corpus, all through `canon-store`'s [`GitTier`] (S2) — never a
//! hand-rolled filesystem writer.
//!
//! # `(role, surface)`, not parity.py's `(lane, surface)`
//! Design decision 5 picks canon's own role-namespacing (S6) over the
//! donor's `lane` axis (design doc's Open Questions: this choice is
//! "decided when S11 wires the donor consumer repo's actual corpus through
//! `canon-gate`" for THAT consumer; this crate's own generic
//! implementation commits to `(role, surface)` now). Both halves are
//! already-typed fields, no companion type needed: `role` is the
//! writing actor's own `envelope.actor.role`; `surface` is
//! `ScenarioId::surface_key()` (`canon-model/src/ids.rs`, parity.py's
//! own `_surface_key_of`: `<area>-<surface>`) when the candidate
//! carries a `scenario_id`, falling back to `TaskId::change_id()`
//! (the owning change, a coarser but still stable grouping)
//! when it carries only a `task_id`. A candidate with neither, or with
//! no `actor.role` at all, has no derivable partition key and is
//! refused (`malformed-evidence`) — never silently assigned an
//! arbitrary one.
//!
//! # Why `staging`/`committed` are two separate [`GitTier`] roots
//! `GitTier::read`'s scan walks `<root>/kind={kind}/` RECURSIVELY
//! (`walkdir::WalkDir`) — unlike parity.py's own fixed-depth
//! `Path.glob`, which naturally excludes a `_staging/` directory one
//! path segment deeper than its glob pattern by construction. Nesting
//! staging inside the SAME `kind=evidence/` subtree a committed
//! [`GitTier`] scans would make staging candidates visible to
//! `committed.read()` by accident. The caller instead roots `staging`
//! at a SEPARATE directory — by convention
//! `GitTier::new(ledger_root.join("_staging"))` — keeping the two
//! subtrees disjoint under any recursive walk, while both still
//! resolve every kind's Hive layout identically
//! (`canon_store::partition::expected_relative_path` is a pure
//! function of `(kind, json)`, independent of which root it is
//! interpreted under).
//!
//! # Re-validation: the SAME check the gate applies, literally
//! `staging.read()` already runs every well-formedness check
//! `crate::context::GateContext::load` itself runs on the committed
//! ledger (layout self-consistency, then `canon_model::validate_evidence`
//! — the identical function, not a re-implementation): a structurally
//! malformed staging candidate lands in `staged.violations`, never
//! `staged.records`, and this module refuses it directly from that
//! list — it is IMPOSSIBLE for `promote` to accept a candidate the
//! gate's own read path would reject (mirrors parity.py's own
//! `_run_problems` re-validation guarantee, divergence-log.md §3.5:
//! "ONE validator guarantees `promote` never emits a committed run the
//! gate would reject, and never refuses one the gate would accept").
//!
//! # A present-malformed native field is refused UPSTREAM, at `staging.read()`
//! `lifecycle`/`flagged`/`evidence_sha`/`surface_ref`/`run_seq` are now
//! `EvidenceRecord`'s own native, typed fields (s15 P1/D9) — a
//! present-malformed one fails `canon_model::validate_evidence`'s full
//! `EvidenceRecord::deserialize` (the SAME check `staging.read()` already
//! runs, paragraph above), so it lands in `staged.violations`, never
//! `staged.records`, and is refused by THIS module's very first loop
//! (over `staged.violations`) before candidate processing even begins —
//! never a second, redundant re-check inside the per-candidate loop (an
//! earlier revision's `trust_ladder_tag_of` re-check is gone: it is now
//! structurally unreachable, since no present-malformed native field can
//! ever survive into `candidates` at all). The gate's own
//! `crate::trust::TrustLadderCheck` never even sees such a record
//! (`ctx.evidence` excludes it too) — the SAME "promote never emits a
//! run the gate would reject" guarantee two paragraphs up already states,
//! now enforced at ONE validation point instead of two.
//!
//! # Retry after an INTERRUPTED promotion is recovery, never a duplicate
//! Each candidate's two side effects — `committed.write` then
//! `remove_file(<staging source>)` — are two syscalls with no
//! transaction around them, and no filesystem gives us one. So the
//! window is real: the committed record lands, the removal fails (or the
//! process dies), and the staging file survives. Before s42
//! (`close-the-open-loops`)'s review found this, the retry that
//! operators are explicitly told to run then re-scanned `committed`,
//! saw the higher partition maximum, and appended the SAME attestation
//! again at the next `run_seq` — permanently, into an append-only
//! ledger, once per retry. A best-effort "try harder to delete" would
//! not have fixed it; the duplicate came from the retry being unable to
//! RECOGNIZE its own earlier work.
//!
//! So a candidate carries a stable identity across the window:
//! `staging_candidate_id`, the content digest of its staged body — the
//! same digest its staging filename already ends in, promoted from an
//! implicit path detail to an explicit `staging_id` field
//! (`committed_body` stamps it alongside `run_seq`). [`promote`] indexes
//! `committed` by that field, and a candidate whose identity is already
//! committed is treated as COMPLETE: no second write, no `run_seq`
//! consumed, the staging source drained, and the outcome reported in
//! [`PromoteReport::recovered`] rather than [`PromoteReport::promoted`],
//! carrying the `run_seq` the interrupted call already assigned. Retrying
//! until it succeeds is therefore safe by construction, and the number of
//! committed records equals the number of distinct staged bodies no matter
//! how many times the removal failed.
//!
//! Identity is the STAGED body, before `run_seq`/`staging_id` are stamped
//! on, so it is computable from the surviving staging file alone — the
//! only artifact a retry still has. Two byte-identical staged bodies
//! share one identity because they already share one staging FILE (the
//! digest is that filename); distinct attestations differ in `at` and so
//! never collide (`canon evidence add`'s own "not idempotent,
//! deliberately" contract).
//!
//! # What one promotion reads of the committed history (#374)
//! The archive keeps every superseded version, so promotion opens of it only
//! what can change its answer, chosen by file name ([`RecordNames`]):
//!
//! - **Finding.** Recovery and the one-record-per-key rule ask about the
//!   candidate's own key, so its versions in the ledger and the archive are all
//!   that is read.
//! - **Evidence.** Recovery asks about the candidate's own scenario or task.
//!   `run_seq` is monotonic per `(role, surface)`, which several scenarios
//!   share, so the whole ledger is read too: the archive rule keeps the record
//!   holding a partition's highest `run_seq` in the ledger
//!   ([`canon_store::archive::superseded`]), so no other scenario's archived
//!   record can be higher. Where the ledger holds no record of the partition
//!   that says nothing, and the archived records of the whole surface are read.
//! - **Divergence.** The whole history: its partition spans scenarios too, and
//!   the records are few.
//!
//! # WHICH kinds are drained is DATA ([`STAGED_KINDS`]), not a match arm
//! [`promote`] drains every kind registered in [`STAGED_KINDS`], and
//! branches only on what promotion has to ASSIGN that kind
//! ([`StagedAssignment`]) — the one axis on which its members actually
//! differ. A kind absent from that list is INVISIBLE to promotion: an
//! authoring command staging it would print "run `canon gate promote`"
//! while promote printed "nothing staged", and the record would sit
//! under `_staging/` forever, unreadable by every committed-tier query
//! — a surface asserting something no query computes, which is the
//! defect class s43 exists to stop. Registration is therefore the
//! whole cost of adding a staged kind.
//!
//! # `Finding` stages for RE-VALIDATION and batch atomicity, not identity
//! s43 registers `RecordKind::Finding` under
//! [`StagedAssignment::Nothing`], and the distinction matters to anyone
//! reading this after the `EvidenceRecord` section above.
//! `EvidenceRecord` MUST be staged: its `run_seq` does not exist until
//! promotion assigns it, so a record that skipped promotion would be
//! incomplete. `Finding`'s natural key is
//! `{change_id}__{round}__{seq}` — complete the moment it is authored,
//! with nothing for promotion to compute. So staging buys it two
//! different things: the re-validation guarantee two sections up (for
//! a `Finding`, `staging.read()` runs
//! `canon_store::partition::validate_body`, whose `Finding` arm is
//! `Finding::check_coherence` — the identical call the committed read
//! path makes), and batch atomicity for an author staging a whole
//! review round before committing any of it. Do NOT read
//! [`StagedAssignment::Nothing`] as a weaker `RunSeqPerRoleSurface`;
//! it is a kind that needs no identity assigned, not one whose
//! identity is skipped.
//!
//! # `Divergence` stages the same way (0.23)
//! A divergence is staged exactly like evidence: the full `Divergence`
//! record under `_staging/kind=divergence/`, with `run_seq` `0` meaning
//! "not assigned yet" (committed sequences start at 1). Promotion
//! assigns the monotonic `run_seq` within the `(project_id, role,
//! surface)` partition (`project_id` from the record, `role` from the
//! writing actor, `surface` from `scenario_id.surface_key()`), stamps
//! the `staging_id` companion key, and recovers an interrupted commit
//! the way evidence does ([`StagedAssignment::RunSeqPerProjectRoleSurface`]).
//! There is one staging directory, one promote path and one recovery
//! rule for every staged kind; `canon divergences resolve`/`defer`/`accept`
//! stage and promote like every other authoring command.
//!
//! # Promote on write: one candidate, never the batch (0.16)
//! An authoring command run with `--promote` (or under `write: {
//! promote: auto }`) promotes the ONE record it just staged:
//! [`promote_staged`] for every [`STAGED_KINDS`] family. It runs
//! the batch path's own per-kind code over a one-candidate set, so the
//! validation and assignment are identical; what they never do is drain
//! a record some other author staged and has not chosen to commit.
//! `canon gate promote` (and `canon gate promote --kind divergence`, which drains
//! only the staged divergences) remain the only commands that drain
//! everything.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canon_model::layout::{split_key, unescape};
use canon_model::{
    Divergence, EvidenceRecord, ProjectId, RawRecord, RecordKind, RoleId, ScenarioId,
};
use canon_store::fold::fold_latest_by_key;
use canon_store::git_tier::{GitTier, RecordNames};
use canon_store::partition::{
    content_digest, expected_relative_path, resolve_name, resolve_partition,
};
use canon_store::tier::{RawWrite, StoreError, Tier, TierQuery};
use chrono::{DateTime, Utc};

use crate::failure_class::{FailureClass, Violation};

/// One candidate that reached the committed ledger.
///
/// Reported under [`PromoteReport::promoted`] when THIS call wrote it,
/// and under [`PromoteReport::recovered`] when an earlier, interrupted
/// call already had (module doc's recovery section) — same facts either
/// way, so the two lists share one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promoted {
    /// Which staged kind this candidate is. Reported so a batch that
    /// drained several kinds at once is readable PER KIND: "promoted
    /// evidence=1, finding=6" is a claim an operator can check
    /// against the ledger, where a bare "promoted 7" is not.
    pub kind: RecordKind,
    /// What promotion assigned this candidate — `None` for a kind it
    /// assigns nothing to ([`StagedAssignment::Nothing`]).
    ///
    /// `None` is not "unknown" and not "failed to derive": it is a kind
    /// that HAS no `run_seq` partition, and rendering a fabricated one
    /// would report a value promotion never computed.
    pub assigned: Option<RunSeqAssignment>,
    /// The committed-tier-relative path the record lives at —
    /// content-derived. Under [`StagedAssignment::RunSeqPerRoleSurface`]
    /// it is resolved AFTER `run_seq`/`staging_id` are stamped onto the
    /// body (stamping changes the content-digest suffix, so it is never
    /// the path the staging copy resolved to); under
    /// [`StagedAssignment::Nothing`] the body is unchanged, so it is the
    /// SAME relative path under both roots. For a RECOVERED candidate it
    /// is the path of the committed record actually found on disk.
    pub target: PathBuf,
}

/// The `run_seq` promotion assigned a candidate, together with the
/// `(role, surface)` partition that `run_seq` is monotonic within
/// (module doc's first section).
///
/// One struct rather than three [`Promoted`] fields because the three
/// co-vary absolutely: a `run_seq` without the partition it is
/// monotonic within is a meaningless number, and this makes that pair
/// unrepresentable rather than merely discouraged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSeqAssignment {
    pub role: RoleId,
    pub surface: String,
    pub run_seq: u64,
}

impl Promoted {
    /// The `run_seq` promotion assigned, or `None` for a kind it
    /// assigns nothing to.
    pub fn run_seq(&self) -> Option<u64> {
        self.assigned.as_ref().map(|assigned| assigned.run_seq)
    }

    /// The `(role, surface)` partition's surface half, or `None` as
    /// above.
    pub fn surface(&self) -> Option<&str> {
        self.assigned
            .as_ref()
            .map(|assigned| assigned.surface.as_str())
    }

    /// This candidate's operator-facing label: the kind, then the
    /// partition and `run_seq` only when promotion actually assigned
    /// one.
    ///
    /// One function so every printer renders an unassigned kind
    /// identically, instead of each inventing a placeholder
    /// (`run_seq=0`, `-/-`) for a value that does not exist — a
    /// placeholder in a promote line is indistinguishable from a real
    /// assignment to the operator reading it.
    pub fn label(&self) -> String {
        match &self.assigned {
            Some(assigned) => format!(
                "{} {}/{} run_seq={}",
                self.kind.as_str(),
                assigned.role.as_str(),
                assigned.surface,
                assigned.run_seq
            ),
            None => self.kind.as_str().to_string(),
        }
    }
}

/// One staging candidate refused promotion — no `run_seq` was ever
/// consumed for it (design decision 5: "refuses without consuming a
/// `run_seq`"). The underlying staging file is left in place (never
/// deleted), so a reviewer can see and fix it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub violation: Violation,
}

/// One [`promote`] call's outcome — every candidate lands in exactly
/// one of `promoted`/`recovered`/`refused`, never two, and refusal never
/// shrinks or reorders another candidate's assigned `run_seq`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromoteReport {
    /// Candidates THIS call wrote into the committed ledger.
    pub promoted: Vec<Promoted>,
    /// Candidates already committed under their own `staging_id` by an
    /// earlier call whose staging removal did not land (module doc's
    /// recovery section) — no second write, no `run_seq` consumed, the
    /// staging source drained. Not a failure: it is the retry doing
    /// exactly what it was run for, so it does not affect
    /// [`PromoteReport::is_clean`].
    ///
    /// Only [`promote`] populates this. [`promote_divergence`] has its own
    /// staging representation and its own (still unaddressed) window;
    /// this list stays empty there rather than pretending otherwise.
    pub recovered: Vec<Promoted>,
    pub refused: Vec<Refused>,
}

impl PromoteReport {
    /// Whether every candidate this call saw ended up committed —
    /// `refused` empty. A `recovered` candidate IS committed, so it never
    /// makes a report unclean: `canon gate promote`'s retry after an
    /// interrupted run has to be able to exit `0`, or the recovery is
    /// unusable.
    pub fn is_clean(&self) -> bool {
        self.refused.is_empty()
    }
}

/// The committed body's companion key carrying a promoted record's
/// originating staging identity (module doc's recovery section) — read
/// back by [`promote`] to recognize its own interrupted work.
///
/// A companion key, exactly like `evidence`/`evidence_note`:
/// `EvidenceRecord`'s own `Deserialize` is not
/// `deny_unknown_fields`, so it survives every read that re-parses a
/// committed body while staying invisible to the typed model — the
/// established "re-read the raw ledger JSON for a companion key" pattern
/// `crate::markers::evidence_note_of` and `crate::trust`'s
/// `trust_ladder`/`evidence_sha` readers already use.
const STAGING_ID_KEY: &str = "staging_id";

/// One staging candidate's stable identity: the content digest of its
/// STAGED body, before `run_seq`/`staging_id` are stamped on (module
/// doc's recovery section).
///
/// Deliberately the same `content_digest` the candidate's own staging
/// FILENAME already ends in (`canon_store::partition`'s Hive object key)
/// — the identity is not a new invented token, it is the one the staging
/// layout already assigned, made explicit so a committed record can carry
/// it forward.
fn staging_candidate_id(staged_body: &serde_json::Value) -> String {
    content_digest(staged_body)
}

/// The EXACT committed body a staged candidate promotes to: its staged
/// body plus `run_seq` and [`STAGING_ID_KEY`].
///
/// One function so the write path and the identity it records can never
/// disagree — the whole recovery guarantee rests on a later call being
/// able to find, by that field, the record an earlier call wrote here.
fn committed_body(
    kind: RecordKind,
    staged_body: &serde_json::Value,
    run_seq: u64,
    staging_id: &str,
) -> Result<serde_json::Value, StoreError> {
    let mut body = staged_body.clone();
    let object = body
        .as_object_mut()
        .expect("a staged record's raw body is always a JSON object");
    object.insert("run_seq".to_string(), serde_json::json!(run_seq));
    object.insert(
        STAGING_ID_KEY.to_string(),
        serde_json::Value::String(staging_id.to_string()),
    );
    canon_store::seal_record(kind, &mut body).map_err(StoreError::Layout)?;
    Ok(body)
}

/// Where one already-committed `staging_id` landed — the `run_seq` the
/// interrupted call assigned it and the committed path it wrote.
///
/// A named struct rather than a `(u64, PathBuf)` pair: the index it lives
/// in is read back a hundred lines from where it is built, and both halves
/// are copied verbatim into a [`Promoted`] an operator reads as
/// `run_seq=N -> <path>`.
#[derive(Debug)]
struct RecoveredCommit {
    run_seq: u64,
    target: PathBuf,
}

/// This candidate's `(role, surface)` run_seq-partition key (module
/// doc). `None` when neither a role nor a derivable surface exists —
/// such a candidate cannot be promoted under this scheme.
/// Whether promotion would refuse the evidence record `body` (the body a command stages), judged without writing anything: the
/// checks `canon gate promote` makes of a staged evidence candidate (it reads as a record of its kind; it carries the `actor.role`
/// and the scenario or task that give its `run_seq` partition). A batch that stages many records asks this of each before its first write.
pub fn judge_evidence_body(body: &serde_json::Value) -> Result<(), Refused> {
    let mut sealed = body.clone();
    if let Err(violation) = canon_store::seal_record(RecordKind::Evidence, &mut sealed) {
        return Err(refuse(violation.subject, violation.detail));
    }
    if let Some(violation) = GitTier::staged_body_violation(RecordKind::Evidence, &sealed) {
        return Err(refuse(violation.subject, violation.detail));
    }
    match serde_json::from_value::<EvidenceRecord>(sealed) {
        Ok(record) if partition_key(&record).is_some() => Ok(()),
        Ok(record) => Err(refuse(subject_of(&record), "no derivable (role, surface) run_seq partition key: record carries no `actor.role`, or neither a `scenario_id` nor a `task_id`")),
        Err(e) => Err(refuse("<staging>", format!("candidate re-parse failed after passing the staging read's own validation: {e}"))),
    }
}

/// Computes the exact committed relative path and sealed body for an evidence record WITHOUT
/// writing anything to `_staging/` or the committed ledger, so 0.58b `op_journal` callers can
/// stage the full target payload before mutating disk.
pub fn plan_promoted_evidence(
    committed: &GitTier,
    body: &serde_json::Value,
) -> Result<(PathBuf, serde_json::Value), StoreError> {
    let mut staged = body.clone();
    canon_store::seal_record(RecordKind::Evidence, &mut staged).map_err(StoreError::Layout)?;
    let record: EvidenceRecord = serde_json::from_value(staged.clone()).map_err(|e| {
        StoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("evidence record failed validation before promotion planning: {e}"),
        ))
    })?;
    let Some(key) = partition_key(&record) else {
        return Err(StoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{}: no derivable (role, surface) run_seq partition key",
                subject_of(&record)
            ),
        )));
    };
    let mut index = EvidenceIndex::read(committed)?;
    index.cover(&key, &staged)?;
    let highest_seq = index.next_seq.get(&key).copied().unwrap_or(0);
    let staging_id = staging_candidate_id(&staged);
    let final_body = committed_body(RecordKind::Evidence, &staged, highest_seq + 1, &staging_id)?;
    let target =
        expected_relative_path(RecordKind::Evidence, &final_body).map_err(StoreError::Layout)?;
    Ok((target, final_body))
}

fn partition_key(record: &EvidenceRecord) -> Option<(RoleId, String)> {
    let role = record.envelope.actor.role.clone()?;
    let surface = record
        .scenario_id
        .as_ref()
        .map(canon_model::ScenarioId::surface_key)
        .or_else(|| {
            record
                .task_id
                .as_ref()
                .map(|task_id| task_id.change_id().to_string())
        })?;
    Some((role, surface))
}

/// This record's `Violation::subject` — `task_id` preferred, then
/// `scenario_id`, then `run_id`, matching `crate::trust::subject_of`'s
/// own preference order.
fn subject_of(record: &EvidenceRecord) -> String {
    if let Some(task_id) = &record.task_id {
        task_id.to_string()
    } else if let Some(scenario_id) = &record.scenario_id {
        scenario_id.to_string()
    } else if let Some(run_id) = &record.run_id {
        run_id.to_string()
    } else {
        "<unscoped>".to_string()
    }
}

fn refuse(subject: impl Into<String>, detail: impl Into<String>) -> Refused {
    Refused {
        violation: Violation::new(FailureClass::MalformedEvidence, subject, detail),
    }
}

/// What promotion has to ASSIGN a staged candidate before its body can
/// be committed — the only axis on which [`STAGED_KINDS`]'s members
/// differ, and therefore the only thing [`promote`] branches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedAssignment {
    /// A monotonic `run_seq` per `(role, surface)` (module doc's first
    /// section). This is WHY `EvidenceRecord` must be staged: the value
    /// does not exist until promotion computes it, so a record that
    /// skipped promotion would carry none.
    ///
    /// The scheme is `EvidenceRecord`-specific by construction — it
    /// reads `scenario_id`/`task_id`/`actor.role` off that concrete
    /// type — so this variant has exactly one member and adding a
    /// second would mean generalizing the partition key first.
    RunSeqPerRoleSurface,
    /// A monotonic `run_seq` per `(project_id, role, surface)` for a
    /// staged `Divergence` (module doc): the same assignment and
    /// recovery as [`Self::RunSeqPerRoleSurface`] over the partition
    /// that adds the record's `project_id`.
    RunSeqPerProjectRoleSurface,
    /// Nothing at all: the kind's natural key is complete the moment it
    /// is authored, so the committed body is the staged body byte for
    /// byte.
    ///
    /// Not a weaker `RunSeqPerRoleSurface` — a kind with nothing to
    /// assign, which still gets the two things staging buys regardless
    /// (module doc's `Finding` section): re-validation through the tier
    /// read path, and batch atomicity.
    Nothing,
}

/// How many COMMITTED records one natural key may carry — the axis
/// [`promote_verbatim`] enforces on, orthogonal to
/// [`StagedAssignment`]'s "what does promotion compute".
///
/// It cannot be inferred from the storage layout, which is why it has
/// to be declared: `canon_store::partition`'s object key is
/// `{natural_key}__{content_digest}.json` for EVERY kind, so two
/// different bodies at one natural key always resolve to two different
/// paths and always both write. That is deliberate — it is how a
/// re-emitted record appends instead of overwriting — and it means the
/// storage layer structurally cannot tell a legitimate new version from
/// a corrupting duplicate. Only the kind knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaturalKeyRule {
    /// One committed record per natural key, plus whatever SUPERSEDING
    /// versions of that same record the kind itself recognizes. A
    /// second, DIFFERENT body at an occupied key is a corruption, not
    /// an append, and [`promote_verbatim`] refuses it with both
    /// candidates left in place rather than picking a winner.
    ///
    /// `Finding`'s rule. Its key is `{change_id}__{round}__{seq}` — a
    /// reviewer's own numbering of their own round — so two distinct
    /// findings under one key are two reviewers' work collapsed into
    /// one identity, and every reader that folds by natural key
    /// silently drops one of them. That the DROPPED one is chosen by
    /// digest order rather than by anything meaningful is the whole
    /// problem: the count s43 exists to make trustworthy would be short
    /// by one, with nothing anywhere saying so. (Naming a specific
    /// downstream reader here would invert the dependency this crate
    /// deliberately does not have — see `gate_independence`.)
    ///
    /// # The one exemption, and why it is not a weaker rule
    /// A finding is raised `open` and closed later, so its DISPOSITION
    /// must be able to move; `canon findings close` appends that second
    /// version. [`promote_verbatim`] admits it only when
    /// `Finding::is_disposition_transition_of` holds against the
    /// CURRENT committed version — every identity/content field
    /// byte-equal, only the disposition and its coupled
    /// `resolution_sha` moved. The predicate lives on the record
    /// because only the kind knows which of its fields carry identity
    /// and which carry state.
    ///
    /// This is narrower than [`Self::Versioned`], not a softer spelling
    /// of it: `Versioned` admits ANY new body at an occupied key, so
    /// the two-reviewers-one-seq collapse above would sail through it.
    /// Under `Unique` that body is still refused, byte for byte, and
    /// the count s43 protects stays honest. What the exemption buys is
    /// the other half of the same honesty — without it a repo that
    /// recorded its findings at review time could never record that it
    /// FIXED them, and the disposition columns would report only the
    /// state each finding was born in.
    Unique,
    /// Multiple committed records per natural key are EXPECTED, and the
    /// readers that care fold them (`canon query`'s
    /// `fold_latest_by_key`).
    ///
    /// `EvidenceRecord`'s rule, and not a weaker `Unique`: `canon
    /// evidence add` is "not idempotent, deliberately" — two
    /// attestations at two times are two pieces of evidence about the
    /// same task, and promotion mints each a distinct `run_seq`.
    Versioned,
}

/// One staged record kind [`promote`] drains, and what promotion owes
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StagedKind {
    pub kind: RecordKind,
    pub assignment: StagedAssignment,
    /// How many committed records one natural key may carry — declared
    /// here rather than derived, for [`NaturalKeyRule`]'s reason.
    pub natural_key: NaturalKeyRule,
}

/// Every kind `canon gate promote` drains from `<ledger_root>/_staging`
/// (module doc). DATA, so registering a kind is the whole cost of
/// making it promotable — and so the set of promotable kinds is
/// enumerable from one place by an operator, a diagnostic, and the
/// per-kind tally `canon gate promote` prints.
pub const STAGED_KINDS: [StagedKind; 3] = [
    StagedKind {
        kind: RecordKind::Evidence,
        assignment: StagedAssignment::RunSeqPerRoleSurface,
        natural_key: NaturalKeyRule::Versioned,
    },
    // s43: a review finding. Natural key `{change_id}__{round}__{seq}`,
    // complete at authoring time — nothing for promotion to assign, and
    // exactly one record allowed to claim it.
    StagedKind {
        kind: RecordKind::Finding,
        assignment: StagedAssignment::Nothing,
        natural_key: NaturalKeyRule::Unique,
    },
    // 0.23: a divergence, staged like evidence and promoted with a
    // `run_seq` per `(project_id, role, surface)`.
    StagedKind {
        kind: RecordKind::Divergence,
        assignment: StagedAssignment::RunSeqPerProjectRoleSurface,
        natural_key: NaturalKeyRule::Versioned,
    },
];

/// Promote every well-formed `_staging/` candidate of every kind in
/// [`STAGED_KINDS`] to the committed ledger (module doc). `dry_run`
/// computes and returns the FULL plan (assigned `run_seq`, target path)
/// WITHOUT touching disk — `canon gate promote --dry-run`'s printer is
/// the intended caller of that mode; this function only guarantees the
/// plan itself is side-effect free.
///
/// IDEMPOTENT across an interrupted call (module doc's recovery
/// section), under BOTH assignment strategies: a candidate already
/// committed by an earlier call is drained from staging and reported
/// under [`PromoteReport::recovered`], never written twice and never
/// consuming a `run_seq`. So `canon gate promote` may be retried until
/// it reports success, and the committed record count equals the number
/// of distinct staged bodies regardless of how many retries that took.
///
/// # The window this function does NOT close, stated rather than implied
/// [`promote_verbatim`] enforces [`NaturalKeyRule::Unique`] by reading
/// both tiers and then writing, which makes it the place a durable
/// duplicate is actually prevented — but read-then-write is not one
/// operation, and nothing here takes a lock. TWO `canon gate promote`
/// processes running against one ledger at the same instant can each
/// scan a committed tier that does not yet hold the other's write, and
/// each commit a different body under one natural key. That is the
/// residual race, and it is the whole of it: a single promoter is safe
/// against any number of concurrent AUTHORS (they all land in staging,
/// and one promoter sees every one of them together), which is the
/// configuration this repo actually runs — reviews are authored in
/// parallel, `canon gate promote` is one operator or one CI step.
///
/// It is left open deliberately rather than papered over. Closing it
/// needs a mutual-exclusion primitive canon does not have: a lockfile
/// reintroduces stale-lock recovery (a killed promoter blocks every
/// later one, and any expiry policy reopens the same window), and an
/// exclusive-create claim keyed on the natural key means a second
/// on-disk structure under the ledger whose lifecycle has to be kept in
/// step with the records — both are worse than a named window. If a
/// second promoter ever becomes a real configuration, `flock(2)` around
/// this function is the fix, because the kernel releases it on process
/// death and so has no stale state.
///
/// Kinds are drained in [`STAGED_KINDS`] order and each accumulates
/// into the SAME report, so one call's outcome is one report an
/// operator reads per kind ([`Promoted::kind`]) — never one report per
/// kind the caller has to remember to ask for.
pub fn promote(
    staging: &GitTier,
    committed: &GitTier,
    dry_run: bool,
) -> Result<PromoteReport, StoreError> {
    let mut report = PromoteReport::default();
    for staged_kind in STAGED_KINDS {
        promote_kind(
            staged_kind,
            staging,
            committed,
            Scope::All,
            dry_run,
            &mut report,
        )?;
    }
    Ok(report)
}

/// Promote ONE staged candidate — the record at staging-relative
/// `relative` (an authoring command's own `WriteReceipt::location`) —
/// and nothing else staged beside it (0.16 promote on write).
///
/// The candidate goes through the SAME per-kind path [`promote`] runs:
/// the same re-validation (`GitTier::read_at` shares the scan's per-file
/// check), the same `run_seq`/`staging_id` assignment and recovery for
/// `EvidenceRecord`, the same [`NaturalKeyRule::Unique`], transition and
/// obstruction rules for `Finding`. Only the candidate set differs: one
/// path instead of the whole staging tier. Every other staged record,
/// whoever wrote it, stays staged for `canon gate promote`.
///
/// The report carries exactly that one candidate, in exactly one of
/// `promoted`/`recovered`/`refused`. A path outside every
/// [`STAGED_KINDS`] directory, or one nothing is staged at, is a
/// refusal naming the path.
pub fn promote_staged(
    staging: &GitTier,
    committed: &GitTier,
    relative: &Path,
) -> Result<PromoteReport, StoreError> {
    let mut report = PromoteReport::default();
    let subject = relative.display().to_string();
    let kind_segment = relative
        .components()
        .next()
        .and_then(|component| component.as_os_str().to_str());
    let Some(staged_kind) = STAGED_KINDS
        .into_iter()
        .find(|staged| kind_segment == Some(format!("kind={}", staged.kind.as_str()).as_str()))
    else {
        report.refused.push(refuse(subject, "not under a promotable kind's staging directory (`kind=<kind>/` for a kind in STAGED_KINDS)"));
        return Ok(report);
    };
    promote_kind(
        staged_kind,
        staging,
        committed,
        Scope::One(relative),
        false,
        &mut report,
    )?;
    Ok(report)
}

/// Which staged candidates one promotion covers: the whole staging tier
/// ([`promote`]) or the one path an authoring command just wrote
/// ([`promote_staged`]). The per-kind functions take it so both entry
/// points run one implementation.
#[derive(Debug, Clone, Copy)]
enum Scope<'a> {
    All,
    One(&'a Path),
}

/// Promote `staged_kind`'s candidates in `scope` — the one branch on
/// [`StagedAssignment`] both entry points share.
fn promote_kind(
    staged_kind: StagedKind,
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    match staged_kind.assignment {
        StagedAssignment::RunSeqPerRoleSurface => {
            promote_with_run_seq(staging, committed, scope, dry_run, report)
        }
        StagedAssignment::RunSeqPerProjectRoleSurface => {
            promote_divergences(staging, committed, scope, dry_run, report)
        }
        StagedAssignment::Nothing => {
            promote_verbatim(staged_kind, staging, committed, scope, dry_run, report)
        }
    }
}

/// The well-formed staged `kind` candidates in `scope`, plus a refusal
/// for each malformed one — the module doc's re-validation guarantee:
/// both arms validate through the staging tier's own read path, so a
/// candidate the gate's read would reject never reaches a write.
fn staged_in_scope(
    staging: &GitTier,
    kind: RecordKind,
    scope: Scope<'_>,
) -> Result<(Vec<RawRecord>, Vec<Refused>), StoreError> {
    match scope {
        Scope::All => {
            let staged = staging.read(&TierQuery::kind(kind))?;
            Ok((staged.records, staged.violations.into_iter().map(|violation| refuse(violation.subject, violation.detail)).collect()))
        }
        Scope::One(relative) => match staging.read_at(kind, relative) {
            Ok(Ok(raw)) => Ok((vec![raw], Vec::new())),
            Ok(Err(violation)) => Ok((Vec::new(), vec![refuse(violation.subject, violation.detail)])),
            Err(StoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok((Vec::new(), vec![refuse(relative.display().to_string(), "nothing is staged at this path — it left staging before this promotion read it")]))
            }
            Err(e) => Err(e),
        },
    }
}

/// Promote the staged candidates in `scope` of a kind promotion assigns
/// NOTHING to ([`StagedAssignment::Nothing`]): re-validate, commit the
/// staged body UNCHANGED, delete the staging source.
///
/// No `run_seq`, no `staging_id` companion, and no recovery index —
/// none of which is a simplification of [`promote_with_run_seq`]'s
/// scheme so much as a consequence of not needing one. Because the
/// committed body IS the staged body, `expected_relative_path` (a pure
/// function of `(kind, json)`) resolves the SAME tier-relative path
/// under both roots, so an interrupted call's own work is recognizable
/// by that path alone. `staging_id` exists precisely because promotion
/// REWRITES an `EvidenceRecord` body and so cannot find it that way;
/// here there is nothing to rewrite.
///
/// # Recovery is READ, never inferred from a path that exists
/// s43 round 1 found the earlier shape of this: it took
/// `target.exists()` as proof an interrupted call had committed the
/// record, then DELETED the staging copy on that basis. An interrupted
/// promotion that left a truncated, misfiled, or directory-shaped
/// target therefore destroyed the only readable copy of the finding and
/// reported `recovered` while doing it. `Path::exists` answers "is
/// there a directory entry here", which is not the question; the
/// question is "can a consumer read this record back", and only a read
/// answers it.
///
/// So recovery now requires the committed tier's OWN read
/// (`committed.read()`, the same layout + `validate_body` pass the gate
/// applies) to have returned a record at exactly this path whose body
/// EQUALS the staged one. Anything else at that path — a directory, an
/// unreadable or truncated file, JSON the read rejected, or a body that
/// is not this candidate — is a refusal that PRESERVES staging and
/// names what was found ([`obstruction_at`]).
///
/// # One natural key, one committed record
/// For a [`NaturalKeyRule::Unique`] kind, promotion is also where that
/// rule is ENFORCED, because it is the only place it can be. The
/// authoring command's preflight scan (`canon findings create`) refuses an
/// occupied key and gives the good sequential diagnostic, but it cannot
/// be the defence: its occupancy scan and its staged write are separate
/// steps, and two concurrent adds that both observe a free key write
/// two different bodies to two different paths (the content digest is
/// in the filename) and both succeed. Promotion is the single point
/// where a record becomes durable, and it already re-reads both tiers,
/// so it is where "at most one" can actually hold.
///
/// The first candidate at a key — first in the deterministic
/// sorted-path order this function already drains in — commits. Every
/// later DISTINCT body at that key, whether it came from the same batch
/// or was already committed, is REFUSED and left staged, named, and
/// byte-unmodified. So the batch still makes progress and the corpus
/// holds exactly one record per key, while the second author's work is
/// held for a human to re-number instead of being dropped — which is
/// what actually happened before: both committed, and every reader that
/// folds by natural key discarded one of them by digest order, leaving
/// the count short by one with nothing saying so.
///
/// Which one commits is therefore deliberately meaningless, and must
/// not be read as promotion adjudicating between two reviewers. The
/// refusal is the load-bearing half. The residual window — two
/// CONCURRENT promoters — is named in [`promote`]'s own doc.
fn promote_verbatim(
    staged_kind: StagedKind,
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    let kind = staged_kind.kind;

    // The same re-validation guarantee [`promote_with_run_seq`] states:
    // the staging read has already run
    // `canon_store::partition::validate_body` over every candidate —
    // for `Finding` that arm IS `Finding::from_body`, whose
    // `check_coherence` the committed read path runs identically — so a
    // candidate the gate's own read would reject cannot reach the write
    // below. A malformed candidate is refused with its staging file left
    // in place, never deleted, so it can be fixed and re-promoted.
    let (staged, malformed) = staged_in_scope(staging, kind, scope)?;
    report.refused.extend(malformed);

    // The committed versions of the candidates' own keys AS READ — every
    // record here survived the layout check and `validate_body`, so its
    // content-derived path IS its actual path and re-deriving one is not a
    // second source of truth. This index is what replaces `Path::exists` for
    // BOTH questions below: "did an earlier call already commit this exact
    // body" and "is this natural key already claimed". No record of another
    // key can answer either, so no other is opened (module doc, #374).
    let mut names: HashSet<String> = HashSet::with_capacity(staged.len());
    for raw in &staged {
        names.insert(resolve_name(kind, &raw.0).map_err(StoreError::Layout)?.key);
    }
    let mut committed_by_path: HashMap<PathBuf, RawRecord> = HashMap::new();
    let mut committed_versions: Vec<(String, PathBuf, RawRecord)> = Vec::new();
    // History, not just the ledger: a retry of a promotion whose commit was since
    // archived must be recognised as already committed (0.23 D2).
    for raw in committed
        .read_versions(kind, |key| names.contains(key))?
        .into_owned()
        .records
    {
        let relative = expected_relative_path(kind, &raw.0).map_err(StoreError::Layout)?;
        let natural_key = resolve_partition(kind, &raw.0)
            .map_err(StoreError::Layout)?
            .natural_key;
        committed_versions.push((natural_key, relative.clone(), raw.clone()));
        committed_by_path.insert(relative, raw);
    }
    // LATEST version wins per key, through the ONE supersession rule
    // every reader of this corpus already folds by
    // (`canon_store::fold::fold_latest_by_key`) — not the first path in
    // walk order.
    //
    // Which version is "the occupant" became a real question the moment
    // a key could legitimately carry more than one: `Unique`'s
    // transition exemption below asks whether the candidate supersedes
    // what is COMMITTED, and a corpus already holding `open` then
    // `fixed` must answer with `fixed` — the state every consumer sees.
    // Answering with `open` would re-admit an already-recorded
    // transition on every subsequent promote, appending a third body
    // that says nothing new.
    //
    // All three fold rungs are the record's own data, so the winner is
    // independent of the order this vector was built in.
    let mut committed_by_key: HashMap<String, PathBuf> = fold_latest_by_key(
        committed_versions,
        |(key, _, _)| key.clone(),
        |(_, _, raw)| record_at(raw),
        |(_, _, raw)| {
            u32::try_from(
                raw.0
                    .get("schema")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    & u64::from(u32::MAX),
            )
            .expect("masked to 32 bits")
        },
        |(_, relative, _)| relative.to_str().unwrap_or_default(),
    )
    .into_iter()
    .map(|(key, (_, relative, _))| (key, relative))
    .collect();

    // Paths resolved up front and sorted, so the same staging set drains
    // in the same order every run rather than in filesystem-walk order —
    // the determinism [`promote_with_run_seq`] gets from sorting by
    // subject, over the only total order this path has.
    let mut candidates: Vec<(PathBuf, String, RawRecord)> = Vec::with_capacity(staged.len());
    for raw in staged {
        let relative = expected_relative_path(kind, &raw.0).map_err(StoreError::Layout)?;
        let natural_key = resolve_partition(kind, &raw.0)
            .map_err(StoreError::Layout)?
            .natural_key;
        candidates.push((relative, natural_key, raw));
    }
    // The typed name components in table order, then the body digest (R5):
    // never the order the staging directory happened to scan in.
    candidates.sort_by_cached_key(|(_, _, raw)| {
        (
            canon_model::layout::components(kind, &raw.0).unwrap_or_default(),
            content_digest(&raw.0),
        )
    });

    // Natural keys this call has itself claimed. Tracked even under
    // `dry_run`, so the PLAN reports the same refusals a real run would
    // — a dry run that showed two candidates promoting where a real one
    // refuses the second would be worse than no plan.
    let mut claimed_here: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (relative, natural_key, raw) in candidates {
        // Recovery, VERIFIED: a record the committed tier READ BACK at
        // exactly this path, whose body is this candidate's. Both halves
        // matter — the read proves a consumer can see it, the equality
        // proves it is THIS record and not something else that resolved
        // to the same path.
        if committed_by_path
            .get(&relative)
            .is_some_and(|existing| existing.0 == raw.0)
        {
            if !dry_run {
                std::fs::remove_file(staging.root().join(&relative))?;
            }
            report.recovered.push(Promoted {
                kind,
                assigned: None,
                target: relative,
            });
            continue;
        }

        // Something is at the target path that is NOT a readable copy of
        // this record. Refuse and PRESERVE staging: this is precisely the
        // case where the staged file may be the only intact copy left.
        if let Some(found) = obstruction_at(&committed.root().join(&relative)) {
            report.refused.push(refuse(
                natural_key,
                format!(
                    "committing `{}` would target a path that already holds {found}. Refusing rather than reading a path that merely EXISTS as proof an earlier promotion committed this record — the staged copy may be the only readable one left, so it is preserved. Repair or remove the committed path, then retry.",
                    relative.display()
                ),
            ));
            continue;
        }

        if staged_kind.natural_key == NaturalKeyRule::Unique {
            if let Some(occupant) = committed_by_key.get(&natural_key) {
                // The ONE exemption: the same finding, transitioned.
                // Judged by `Finding::is_disposition_transition_of`,
                // which lives on the record because only the kind knows
                // which of its fields carry identity and which carry
                // state — every identity/content field byte-equal, only
                // the disposition (and its coupled `resolution_sha`)
                // moved. Enforced HERE, at the authority, not merely in
                // whichever CLI verb authored the candidate: a
                // hand-written body must clear the same bar.
                //
                // Never for a body promoted earlier in THIS call: two
                // staged transitions of one finding in one drain have no
                // defined order between them, and picking by sorted path
                // would be the meaningless judgement the refusal below
                // exists to avoid.
                let superseding = !claimed_here.contains(&natural_key)
                    && is_disposition_transition(kind, &raw, occupant, committed);
                if !superseding {
                    // WHICH copy commits is the sorted-path order above:
                    // deterministic, and deliberately meaningless. The pick
                    // is not the point and must never be read as a judgement
                    // between two authors — the REFUSAL is the point, and it
                    // leaves the other body staged, named, and intact for a
                    // human to re-number rather than dropping it the way a
                    // natural-key fold silently would.
                    let origin = if claimed_here.contains(&natural_key) {
                        "a DIFFERENT staged body this same call already promoted"
                    } else {
                        "an already-committed record with a DIFFERENT body"
                    };
                    report.refused.push(refuse(
                        natural_key.clone(),
                        format!(
                            "natural key `{natural_key}` is held at `{}` by {origin}, so committing `{}` would put two {} records under one identity — the duplicate every natural-key fold then silently drops one half of, leaving a count short by one with nothing saying so. Left staged and unmodified; re-number or delete it, then retry.",
                            occupant.display(),
                            relative.display(),
                            kind.as_str()
                        ),
                    ));
                    continue;
                }
            }
        }

        // A superseding transition intentionally leaves the occupant in
        // place: the ledger is append-only, and the pair IS the
        // history — `open` at one instant, `fixed` at another. Every
        // reader folds by natural key to the latest version, so the
        // count stays one.

        if !dry_run {
            committed.write(&RawWrite(raw))?;
            // The same unprotected window as the run_seq path: if this
            // removal does not land, the record above is committed and
            // the staging file survives, and the next call takes the
            // VERIFIED recovery branch above rather than writing a
            // second copy.
            std::fs::remove_file(staging.root().join(&relative))?;
        }
        if staged_kind.natural_key == NaturalKeyRule::Unique {
            committed_by_key.insert(natural_key.clone(), relative.clone());
            claimed_here.insert(natural_key);
        }
        report.promoted.push(Promoted {
            kind,
            assigned: None,
            target: relative,
        });
    }
    Ok(())
}

/// A committed record's `Envelope::at`, for the supersession fold.
///
/// A body that reached this point already passed `validate_body`, so its
/// `at` parses; `unwrap_or_default` is the unreachable arm, and it is
/// the SAFE one — the epoch sorts before every real stamp, so a record
/// that somehow lost its timestamp can never win a fold and be mistaken
/// for the current state.
fn record_at(raw: &RawRecord) -> DateTime<Utc> {
    raw.0
        .get("at")
        .and_then(serde_json::Value::as_str)
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map_or_default(|at| at.with_timezone(&Utc))
}

/// Whether `candidate` supersedes the record committed at
/// `occupant_relative` by a DISPOSITION TRANSITION and nothing else —
/// the sole exemption [`NaturalKeyRule::Unique`] makes.
///
/// Both sides are deserialized through the kind's own typed reader, so
/// the judgement is made on records, never on raw JSON: a body that
/// does not parse as the kind is not a transition of anything, and
/// falls through to the ordinary refusal. `Finding` is the only
/// `Unique` kind today and the only one with a transition concept; any
/// other kind answers `false`, which is the pre-exemption behavior.
///
/// An unreadable occupant also answers `false`. Refusing on "I could
/// not read what is already there" is the safe direction: the
/// alternative admits a second body at one identity on the strength of
/// a failed read.
fn is_disposition_transition(
    kind: RecordKind,
    candidate: &RawRecord,
    occupant_relative: &Path,
    committed: &GitTier,
) -> bool {
    if kind != RecordKind::Finding {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(committed.root().join(occupant_relative)) else {
        return false;
    };
    let Ok(occupant_body) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let (Ok(new), Ok(old)) = (
        serde_json::from_value::<canon_model::Finding>(candidate.0.clone()),
        serde_json::from_value::<canon_model::Finding>(occupant_body),
    ) else {
        return false;
    };
    new.is_disposition_transition_of(&old)
}

/// What is sitting at a committed target path that is NOT the readable
/// record a retry would be recovering — the phrase
/// [`promote_verbatim`]'s refusal names. `None` when nothing is there at
/// all, which is the ordinary "this is a fresh commit" case.
///
/// Deliberately observed DIRECTLY rather than looked up in
/// `committed.read()`'s `violations`: a `TierReadResult` violation
/// carries a subject that is sometimes the offending path and sometimes
/// a field name (`layout`, `<candidate>`), so matching one back to a
/// path is guesswork, and a guess is exactly the wrong thing in a
/// diagnostic whose whole job is saying what was actually found. A
/// directory, a symlink, an unreadable file and a truncated one are
/// four different repairs, so they are four different sentences.
///
/// `symlink_metadata`, not `metadata`: a symlink pointing at a valid
/// record elsewhere is still not a record the append-only committed tier
/// wrote, and following it would report the target's shape instead of
/// the obstruction's.
fn obstruction_at(absolute: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(absolute).ok()?;
    if metadata.is_dir() {
        return Some("a DIRECTORY".to_string());
    }
    if metadata.is_symlink() {
        return Some("a SYMLINK, which no tier write ever creates".to_string());
    }
    if !metadata.is_file() {
        return Some("neither a regular file nor a directory".to_string());
    }
    match std::fs::read(absolute) {
        Err(e) => Some(format!("a file that cannot be read ({e})")),
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Err(e) => Some(format!(
                "{} bytes that are not valid JSON ({e}) — a truncated or torn write",
                bytes.len()
            )),
            Ok(_) => Some(
                "JSON that the committed tier's own read REJECTED as malformed or misfiled"
                    .to_string(),
            ),
        },
    }
}

/// Promote the staged `EvidenceRecord`s in `scope`, assigning each the
/// monotonic per-`(role, surface)` `run_seq` it has none of until now
/// ([`StagedAssignment::RunSeqPerRoleSurface`]).
///
/// Hardcoded to `EvidenceRecord`, and honestly so: the partition key it
/// assigns within is read off that concrete type's own
/// `scenario_id`/`task_id`/`actor.role` fields, so this is not a
/// generic function with one caller — it is the one kind whose identity
/// promotion mints.
///
/// This path does NOT share [`promote_verbatim`]'s s43 recovery defect,
/// and the difference is structural rather than lucky. It recognizes
/// its own interrupted work by looking up a candidate's
/// [`STAGING_ID_KEY`] in an index built from `committed.read()` — a
/// full layout + `validate_body` pass — so an entry in that index is by
/// construction a record a consumer can read back. A truncated,
/// misfiled, or directory-shaped target never enters it, and the retry
/// therefore promotes afresh instead of draining staging against
/// something unreadable. No `Path::exists` appears on this path at all;
/// staging is removed only after this call's own successful
/// `committed.write`, or after a VALIDATED prior commit was found.
fn promote_with_run_seq(
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    // Malformed/misfiled staging candidates never reach run_seq
    // assignment at all (module doc's re-validation guarantee).
    let (staged, malformed) = staged_in_scope(staging, RecordKind::Evidence, scope)?;
    report.refused.extend(malformed);

    let mut index = EvidenceIndex::read(committed)?;
    promote_evidence_candidates(
        staging,
        &mut index,
        staged,
        dry_run,
        &mut |write| committed.write(write),
        report,
    )
}

/// What promotion reads off the committed evidence history: the highest
/// `run_seq` per partition, and every committed attestation by the
/// `staging_id` it was promoted under.
///
/// `1 + max(run_seq)` per (role, surface), over the committed records
/// (parity.py `_next_run_seq`) — `next_seq` holds the HIGHEST run_seq
/// assigned so far per key; each successful promotion bumps it by exactly
/// one, so N candidates for the same key get N distinct sequential values
/// without re-scanning disk per candidate. The recovery index reads the
/// archive too: a committed attestation that a newer version archived is
/// still "already committed" (0.23 D2).
///
/// The ledger is read whole; of the archive, the names are listed once and
/// [`Self::cover`] opens what a candidate stands on (module doc, #374).
#[derive(Debug)]
struct EvidenceIndex {
    next_seq: HashMap<(RoleId, String), u64>,
    already_committed: HashMap<String, RecoveredCommit>,
    archive: RecordNames,
    /// The scenarios and tasks (`scenario_<id>`, `task_<id>`, as their name
    /// keys spell them) whose archived records are indexed.
    subjects: HashSet<String>,
    /// The partitions whose highest `run_seq` `next_seq` is known to hold.
    numbered: HashSet<(RoleId, String)>,
}

impl EvidenceIndex {
    fn read(committed: &GitTier) -> Result<Self, StoreError> {
        let ledger = committed.read_shared(&TierQuery::kind(RecordKind::Evidence))?;
        let mut index = Self {
            next_seq: HashMap::new(),
            already_committed: HashMap::new(),
            archive: committed.archive_names(RecordKind::Evidence)?,
            subjects: HashSet::new(),
            numbered: HashSet::new(),
        };
        index.add(&ledger.records)?;
        // A ledger record that does not read may be the one that holds a
        // partition's highest number, so nothing is taken from the ledger's
        // maxima then.
        if ledger.violations.is_empty() {
            index.numbered = index.next_seq.keys().cloned().collect();
        }
        Ok(index)
    }

    /// Read what of the archive the staged record `body`, of `partition`,
    /// stands on: the versions of its own scenario or task, and, when the
    /// ledger does not answer for the partition, every record that can be of
    /// it.
    fn cover(
        &mut self,
        partition: &(RoleId, String),
        body: &serde_json::Value,
    ) -> Result<(), StoreError> {
        let key = resolve_name(RecordKind::Evidence, body)
            .map_err(StoreError::Layout)?
            .key;
        let subject = split_key(&key).map_or(key.as_str(), |(_, subject)| subject);
        if !self.subjects.contains(subject) {
            let own = self
                .archive
                .read(|key| split_key(key).is_some_and(|(_, other)| other == subject))?;
            self.add(&own.records)?;
            self.subjects.insert(subject.to_string());
        }
        if !self.numbered.contains(partition) {
            let surface = partition.1.as_str();
            let near = self.archive.read(|key| may_be_of_surface(key, surface))?;
            self.add(&near.records)?;
            self.numbered.insert(partition.clone());
        }
        Ok(())
    }

    /// The SAME pass indexes each committed record's partition maximum and
    /// the `staging_id` it was promoted under (module doc's recovery
    /// section), so the per-candidate loop can recognize an attestation an
    /// interrupted earlier call already committed instead of appending it a
    /// second time. Adding a record twice changes nothing.
    fn add(&mut self, records: &[Arc<RawRecord>]) -> Result<(), StoreError> {
        for raw in records {
            let Ok(record) = <EvidenceRecord as serde::Deserialize>::deserialize(&raw.0) else {
                continue;
            };
            let Some(key) = partition_key(&record) else {
                continue;
            };
            let Some(seq) = raw.0.get("run_seq").and_then(serde_json::Value::as_u64) else {
                continue;
            };
            let slot = self.next_seq.entry(key).or_insert(0);
            *slot = (*slot).max(seq);

            let Some(staging_id) = raw
                .0
                .get(STAGING_ID_KEY)
                .and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            // LOWEST `run_seq` wins when one identity somehow appears twice
            // (a corpus that already carries duplicates from before this
            // recovery existed): the earliest commit is the original, and
            // "earliest" is a total order over the data rather than an
            // artifact of directory-walk order.
            if self
                .already_committed
                .get(staging_id)
                .is_some_and(|existing| existing.run_seq <= seq)
            {
                continue;
            }
            let target =
                expected_relative_path(RecordKind::Evidence, &raw.0).map_err(StoreError::Layout)?;
            self.already_committed.insert(
                staging_id.to_string(),
                RecoveredCommit {
                    run_seq: seq,
                    target,
                },
            );
        }
        Ok(())
    }
}

/// Whether the evidence record named `key` can be of a `run_seq` partition of
/// `surface`: a record of a scenario of that surface, or a task's record,
/// whose body may name such a scenario and whose change is its surface when
/// it names none.
fn may_be_of_surface(key: &str, surface: &str) -> bool {
    match split_key(key).and_then(|(_, subject)| split_key(subject)) {
        Some(("task", _)) => true,
        Some(("scenario", id)) => unescape(id)
            .and_then(|id| ScenarioId::parse(id).ok())
            .is_some_and(|id| id.surface_key() == surface),
        _ => false,
    }
}

/// Promote staged evidence candidates against `index`, committing each
/// through `commit` (`GitTier::write`, or `write_unarchived` for a batch
/// that archives once at its end) and recording what it assigned in
/// `report`.
fn promote_evidence_candidates(
    staging: &GitTier,
    index: &mut EvidenceIndex,
    staged: Vec<RawRecord>,
    dry_run: bool,
    commit: &mut dyn FnMut(&RawWrite) -> Result<canon_store::tier::WriteReceipt, StoreError>,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    // Parse every well-formed staging candidate up front so processing
    // order is deterministic (same staging set -> same run_seq
    // assignment every run) rather than filesystem-walk order.
    let mut candidates: Vec<(EvidenceRecord, RawRecord)> = Vec::new();
    for raw in staged {
        match serde_json::from_value::<EvidenceRecord>(raw.0.clone()) {
            Ok(record) => candidates.push((record, raw)),
            Err(e) => {
                // Unreachable in practice — the staging read already
                // validated this exact JSON as an EvidenceRecord a few
                // lines above — but §7 forbids assuming that instead
                // of handling it.
                report.refused.push(refuse("<staging>", format!("candidate re-parse failed after passing the staging read's own validation: {e}")));
            }
        }
    }
    candidates.sort_by_cached_key(|(record, raw)| {
        (
            subject_of(record),
            canon_model::layout::components(RecordKind::Evidence, &raw.0).unwrap_or_default(),
            content_digest(&raw.0),
        )
    });

    for (record, raw) in candidates {
        let subject = subject_of(&record);

        let Some((role, surface)) = partition_key(&record) else {
            report.refused.push(refuse(
                subject,
                "no derivable (role, surface) run_seq partition key: record carries no `actor.role`, or neither a `scenario_id` nor a `task_id`",
            ));
            continue;
        };

        let partition = (role, surface);
        index.cover(&partition, &raw.0)?;
        let (role, surface) = partition;

        // The identity this candidate would be (or already was) committed
        // under — computed from the STAGED body, the only artifact a retry
        // after an interrupted call still has (module doc).
        let staging_id = staging_candidate_id(&raw.0);

        if let Some(existing) = index.already_committed.get(&staging_id) {
            // This exact attestation is already in the append-only
            // committed ledger: an earlier call wrote it and did not get
            // to remove the staging source. Completing that call means
            // draining staging — NOT writing a second copy, and NOT
            // consuming a `run_seq`, which would also shift every later
            // candidate in this batch.
            if !dry_run {
                let staging_relative = expected_relative_path(RecordKind::Evidence, &raw.0)
                    .map_err(StoreError::Layout)?;
                std::fs::remove_file(staging.root().join(&staging_relative))?;
            }
            report.recovered.push(Promoted {
                kind: RecordKind::Evidence,
                assigned: Some(RunSeqAssignment {
                    role,
                    surface,
                    run_seq: existing.run_seq,
                }),
                target: existing.target.clone(),
            });
            continue;
        }

        let seq = {
            let slot = index
                .next_seq
                .entry((role.clone(), surface.clone()))
                .or_insert(0);
            *slot += 1;
            *slot
        };

        let body = committed_body(RecordKind::Evidence, &raw.0, seq, &staging_id)?;
        let target =
            expected_relative_path(RecordKind::Evidence, &body).map_err(StoreError::Layout)?;

        if !dry_run {
            commit(&RawWrite(RawRecord(body)))?;
            // The window (module doc): if this removal does not land, the
            // record above is committed and the staging file survives. A
            // retry then finds `staging_id` in `already_committed` and
            // takes the recovery branch instead of promoting again.
            let staging_relative =
                expected_relative_path(RecordKind::Evidence, &raw.0).map_err(StoreError::Layout)?;
            std::fs::remove_file(staging.root().join(&staging_relative))?;
            index.already_committed.insert(
                staging_id,
                RecoveredCommit {
                    run_seq: seq,
                    target: target.clone(),
                },
            );
        }

        report.promoted.push(Promoted {
            kind: RecordKind::Evidence,
            assigned: Some(RunSeqAssignment {
                role,
                surface,
                run_seq: seq,
            }),
            target,
        });
    }

    Ok(())
}

/// [`promote_staged`] for a sequence of staged evidence records that one
/// command stages together (`canon evidence add` over a batch): the
/// committed history is read once, on the first record, and every later
/// record is promoted against the index that read built, which each
/// commit updates. Records are promoted in the order they are passed, one
/// [`PromoteReport`] each, exactly as the same number of [`promote_staged`]
/// calls would assign and report them.
///
/// Commits are NOT archived one by one: a version a record supersedes
/// moves to the archive in one pass, [`Self::archive`], once the caller
/// has landed every record. A caller whose batch fails drops the promoter
/// instead, and nothing was archived.
///
/// The committed files match per-record promotion always; the archive
/// matches it when no two records of the batch share a `(project,
/// scenario)` or task. With two that do, a risk approval the first record
/// made stale and the second made current again stays in the ledger,
/// where per-record archiving would have moved it. `canon evidence add`'s
/// batches hold one record per indexed scenario, so they never do.
#[derive(Debug)]
pub struct EvidencePromoter<'a> {
    staging: &'a GitTier,
    committed: &'a GitTier,
    index: Option<EvidenceIndex>,
    /// The last record committed and where it landed, for the archive pass
    /// and the warning it prints when it fails.
    last: Option<(RawRecord, String)>,
}

impl<'a> EvidencePromoter<'a> {
    pub fn new(staging: &'a GitTier, committed: &'a GitTier) -> Self {
        Self {
            staging,
            committed,
            index: None,
            last: None,
        }
    }

    /// Promote the one staged record at staging-relative `relative`.
    /// A path outside `kind=evidence/` takes [`promote_staged`]'s
    /// own route.
    pub fn promote(&mut self, relative: &Path) -> Result<PromoteReport, StoreError> {
        let kind_dir = format!("kind={}", RecordKind::Evidence.as_str());
        if relative
            .components()
            .next()
            .and_then(|component| component.as_os_str().to_str())
            != Some(kind_dir.as_str())
        {
            return promote_staged(self.staging, self.committed, relative);
        }
        let mut report = PromoteReport::default();
        let (staged, malformed) =
            staged_in_scope(self.staging, RecordKind::Evidence, Scope::One(relative))?;
        report.refused.extend(malformed);
        let committed = self.committed;
        let index = match &mut self.index {
            Some(index) => index,
            empty => empty.insert(EvidenceIndex::read(committed)?),
        };
        let last = &mut self.last;
        promote_evidence_candidates(
            self.staging,
            index,
            staged,
            false,
            &mut |write| {
                let receipt = committed.write_unarchived(write)?;
                *last = Some((write.0.clone(), receipt.location.clone()));
                Ok(receipt)
            },
            &mut report,
        )?;
        Ok(report)
    }

    /// Move every evidence version the batch superseded to the archive,
    /// once. A failure leaves the ledger readable and is reported on
    /// stderr like [`Tier::write`]'s own, for the next append or `canon
    /// ledger compact` to finish.
    pub fn archive(self) {
        let Some((written, location)) = self.last else {
            return;
        };
        if let Err(e) = self
            .committed
            .archive_after_write(RecordKind::Evidence, &written)
        {
            eprintln!("canon: wrote {location} but could not archive the versions it supersedes ({e}); `canon ledger compact` moves them");
        }
    }
}

/// The `run_seq` a staged `Divergence` carries until promotion assigns
/// one (module doc).
pub const UNASSIGNED_RUN_SEQ: u64 = 0;

/// This divergence's `(project_id, role, surface)` run_seq-partition key
/// (module doc). `None` when it carries no `actor.role` at all: such a
/// record cannot be promoted under this scheme.
fn divergence_partition_key(record: &Divergence) -> Option<(ProjectId, RoleId, String)> {
    Some((
        record.project_id.clone(),
        record.envelope.actor.role.clone()?,
        record.scenario_id.surface_key(),
    ))
}

/// Promote the staged `Divergence` candidates in `scope`: `1 +
/// max(run_seq)` per `(project_id, role, surface)` over the committed
/// tier, the `staging_id` recovery [`promote_with_run_seq`] has, and a
/// refusal (never consuming a `run_seq`) for a candidate with no
/// derivable partition key.
fn promote_divergences(
    staging: &GitTier,
    committed: &GitTier,
    scope: Scope<'_>,
    dry_run: bool,
    report: &mut PromoteReport,
) -> Result<(), StoreError> {
    let (staged, malformed) = staged_in_scope(staging, RecordKind::Divergence, scope)?;
    report.refused.extend(malformed);

    // History, not just the ledger: an archived divergence still owns its
    // `run_seq`, and a retried promotion whose commit was archived since
    // is still recovered rather than appended again (0.23 D2). The whole
    // history: the `(project_id, role, surface)` partition spans scenarios,
    // and divergences are few (module doc).
    let committed_read = committed.read_history(RecordKind::Divergence)?;
    let mut next_seq: HashMap<(ProjectId, RoleId, String), u64> = HashMap::new();
    let mut already_committed: HashMap<String, RecoveredCommit> = HashMap::new();
    for raw in &committed_read.records {
        let Ok(record) = serde_json::from_value::<Divergence>(raw.0.clone()) else {
            continue;
        };
        let Some(key) = divergence_partition_key(&record) else {
            continue;
        };
        let seq = record.run_seq.get();
        let slot = next_seq.entry(key).or_insert(0);
        *slot = (*slot).max(seq);

        let Some(staging_id) = raw
            .0
            .get(STAGING_ID_KEY)
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if already_committed
            .get(staging_id)
            .is_some_and(|existing| existing.run_seq <= seq)
        {
            continue;
        }
        let target =
            expected_relative_path(RecordKind::Divergence, &raw.0).map_err(StoreError::Layout)?;
        already_committed.insert(
            staging_id.to_string(),
            RecoveredCommit {
                run_seq: seq,
                target,
            },
        );
    }

    let mut candidates: Vec<(Divergence, RawRecord)> = Vec::new();
    for raw in staged {
        match serde_json::from_value::<Divergence>(raw.0.clone()) {
            Ok(record) => candidates.push((record, raw)),
            Err(e) => report.refused.push(refuse("<staging>", format!("candidate re-parse failed after passing the staging read's own validation: {e}"))),
        }
    }
    candidates.sort_by_cached_key(|(record, raw)| {
        (
            record.project_id.clone(),
            record.scenario_id.clone(),
            record.round,
            content_digest(&raw.0),
        )
    });

    for (record, raw) in candidates {
        let subject = record.scenario_id.to_string();
        let Some(key) = divergence_partition_key(&record) else {
            report.refused.push(refuse(subject, "no derivable (project_id, role, surface) run_seq partition key: candidate carries no `actor.role`"));
            continue;
        };
        let staging_id = staging_candidate_id(&raw.0);
        let staging_relative =
            expected_relative_path(RecordKind::Divergence, &raw.0).map_err(StoreError::Layout)?;

        if let Some(existing) = already_committed.get(&staging_id) {
            if !dry_run {
                std::fs::remove_file(staging.root().join(&staging_relative))?;
            }
            report.recovered.push(Promoted {
                kind: RecordKind::Divergence,
                assigned: Some(RunSeqAssignment {
                    role: key.1,
                    surface: key.2,
                    run_seq: existing.run_seq,
                }),
                target: existing.target.clone(),
            });
            continue;
        }

        let seq = {
            let slot = next_seq.entry(key.clone()).or_insert(0);
            *slot += 1;
            *slot
        };
        let body = committed_body(RecordKind::Divergence, &raw.0, seq, &staging_id)?;
        let target =
            expected_relative_path(RecordKind::Divergence, &body).map_err(StoreError::Layout)?;
        if !dry_run {
            committed.write(&RawWrite(RawRecord(body)))?;
            std::fs::remove_file(staging.root().join(&staging_relative))?;
        }
        report.promoted.push(Promoted {
            kind: RecordKind::Divergence,
            assigned: Some(RunSeqAssignment {
                role: key.1,
                surface: key.2,
                run_seq: seq,
            }),
            target,
        });
    }
    Ok(())
}

/// Promote only the staged `kind` candidates: what `canon gate
/// promote --kind divergence` runs, the batch of [`promote`] narrowed to one family.
pub fn promote_only(
    kind: RecordKind,
    staging: &GitTier,
    committed: &GitTier,
    dry_run: bool,
) -> Result<PromoteReport, StoreError> {
    let mut report = PromoteReport::default();
    if let Some(staged_kind) = STAGED_KINDS.into_iter().find(|staged| staged.kind == kind) {
        promote_kind(
            staged_kind,
            staging,
            committed,
            Scope::All,
            dry_run,
            &mut report,
        )?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use canon_model::{Actor, Envelope, EvidenceVerdict, Sha};
    use tempfile::TempDir;

    use super::*;
    use canon_model::DivergenceFields;

    fn tiers(dir: &TempDir) -> (GitTier, GitTier) {
        let ledger_root = dir.path().join(".canon").join("ledger");
        (
            GitTier::new(ledger_root.join("_staging")),
            GitTier::new(ledger_root),
        )
    }

    fn evidence(role: &str, scenario_id: Option<&str>) -> EvidenceRecord {
        EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                chrono::Utc::now(),
                Actor::new("test-agent", RoleId::parse(role).unwrap()),
            ),
            None,
            scenario_id.map(|s| ScenarioId::parse(s).unwrap()),
            None,
            EvidenceVerdict::Faithful,
        )
    }

    fn finding(change_id: &str, round: u32, seq: u32) -> canon_model::Finding {
        canon_model::Finding::new(
            Envelope::new(
                1,
                RecordKind::Finding,
                chrono::Utc::now(),
                Actor::new("reviewer-1", RoleId::parse("reviewer").unwrap()),
            ),
            canon_model::ChangeId::parse(change_id).unwrap(),
            round,
            seq,
            canon_model::FindingSeverity::Blocker,
            "reviewer-1",
            "the count was typed from memory",
        )
    }

    /// s43: a kind registered under [`StagedAssignment::Nothing`] is
    /// drained by the SAME `canon gate promote` call, in the same
    /// report. The regression this pins is the one that made the whole
    /// registry necessary: before it, `promote` read one hardcoded
    /// kind, so a staged `Finding` was invisible — `canon findings create`
    /// printed "run `canon gate promote`", promote printed "nothing
    /// staged", and the record sat in `_staging/` unreadable by every
    /// committed-tier query, forever.
    #[test]
    fn promote_drains_a_registered_kind_it_assigns_nothing_to() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        staging
            .write(&finding("s43-findings-are-records", 1, 1))
            .unwrap();
        staging
            .write(&finding("s43-findings-are-records", 1, 2))
            .unwrap();
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);

        // One report, readable per kind — the property `canon gate
        // promote`'s tally line is printed from.
        let findings: Vec<&Promoted> = report
            .promoted
            .iter()
            .filter(|p| p.kind == RecordKind::Finding)
            .collect();
        assert_eq!(
            findings.len(),
            2,
            "both findings promoted: {:?}",
            report.promoted
        );
        assert_eq!(
            report
                .promoted
                .iter()
                .filter(|p| p.kind == RecordKind::Evidence)
                .count(),
            1
        );

        // Nothing was assigned, and nothing is CLAIMED to have been —
        // a fabricated `run_seq=0` here would be indistinguishable from
        // a real assignment in the promote output.
        assert!(
            findings.iter().all(|p| p.assigned.is_none()),
            "a finding has no run_seq partition to report"
        );
        assert!(findings.iter().all(|p| p.run_seq().is_none()));
        assert_eq!(
            findings[0].label(),
            "finding",
            "an unassigned kind's label is the kind alone, never a placeholder"
        );

        assert!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .is_empty(),
            "promotion drains finding staging"
        );
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            2
        );
    }

    /// 0.16 promote on write: [`promote_staged`] commits the ONE named
    /// candidate through the same per-kind rules [`promote`] applies —
    /// `run_seq` assigned within the committed partition, a finding's
    /// occupied natural key refused — and leaves every other staged
    /// record exactly where it was.
    #[test]
    fn promote_staged_commits_only_the_named_candidate_under_the_batch_rules() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let bystander = staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
            .unwrap()
            .location;
        let own = staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
            .unwrap()
            .location;
        let report = promote_staged(&staging, &committed, Path::new(&own)).unwrap();
        assert!(
            report.is_clean() && report.recovered.is_empty(),
            "{report:?}"
        );
        assert_eq!(report.promoted.len(), 1);
        assert_eq!(
            report.promoted[0].run_seq(),
            Some(1),
            "the same per-(role, surface) run_seq the batch assigns"
        );
        assert!(
            !staging.root().join(&own).exists(),
            "the named candidate leaves staging"
        );
        assert!(
            staging.root().join(&bystander).exists(),
            "every other staged record stays"
        );

        // A second finding body under a committed natural key: the
        // `Unique` rule refuses it on this path exactly as in the batch.
        let first = staging
            .write(&finding("s43-findings-are-records", 1, 1))
            .unwrap()
            .location;
        assert!(promote_staged(&staging, &committed, Path::new(&first))
            .unwrap()
            .is_clean());
        let mut duplicate = finding("s43-findings-are-records", 1, 1);
        duplicate.summary = "a different finding under the same key".to_string();
        let second = staging.write(&duplicate).unwrap().location;
        let report = promote_staged(&staging, &committed, Path::new(&second)).unwrap();
        assert_eq!(
            (report.promoted.len(), report.refused.len()),
            (0, 1),
            "{report:?}"
        );
        assert!(
            staging.root().join(&second).exists(),
            "a refused candidate stays staged"
        );

        let gone = promote_staged(&staging, &committed, Path::new(&own)).unwrap();
        assert_eq!(
            gone.refused.len(),
            1,
            "nothing staged at the path is a refusal, never a silent success: {gone:?}"
        );
        let outside =
            promote_staged(&staging, &committed, Path::new("kind=review/x.json")).unwrap();
        assert_eq!(
            outside.refused.len(),
            1,
            "a path outside every promotable kind is refused: {outside:?}"
        );
    }

    /// The committed body of an unassigned kind is the staged body
    /// BYTE FOR BYTE — nothing is stamped onto it, which is exactly why
    /// it needs no `staging_id` to be recognizable later.
    #[test]
    fn promoting_an_unassigned_kind_rewrites_nothing_in_the_body() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let record =
            finding("s43-findings-are-records", 2, 1).fixed_by(Sha::parse("b".repeat(40)).unwrap());
        let staged_path = staging
            .root()
            .join(staging.write(&record).unwrap().location);
        let staged_bytes = std::fs::read(&staged_path).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        let target = &report
            .promoted
            .iter()
            .find(|p| p.kind == RecordKind::Finding)
            .expect("the finding promoted")
            .target;
        assert_eq!(
            std::fs::read(committed.root().join(target)).unwrap(),
            staged_bytes,
            "the committed body must be the staged body, unmodified"
        );
        assert!(!staged_path.exists(), "the staging source is drained");
    }

    /// The re-validation guarantee, over the arm that is `Finding`'s:
    /// `validate_body` runs `Finding::check_coherence`, so an incoherent
    /// candidate (`fixed` naming no closing commit) is refused at
    /// `staging.read()` and never reaches the committed ledger — with
    /// its staging file left in place to be fixed, and a well-formed
    /// sibling promoted anyway.
    #[test]
    fn promote_refuses_an_incoherent_finding_and_leaves_it_staged() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let mut incoherent =
            serde_json::to_value(finding("s43-findings-are-records", 3, 1)).unwrap();
        incoherent
            .as_object_mut()
            .unwrap()
            .insert("disposition".to_string(), serde_json::json!("fixed"));
        staging.write(&RawWrite(RawRecord(incoherent))).unwrap();
        staging
            .write(&finding("s43-findings-are-records", 3, 2))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert_eq!(
            report.promoted.len(),
            1,
            "only the coherent sibling promotes: {:?}",
            report.promoted
        );
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            report.refused[0].violation.class,
            FailureClass::MalformedEvidence
        );

        let staged_after = staging.read(&TierQuery::kind(RecordKind::Finding)).unwrap();
        assert!(
            staged_after.records.is_empty(),
            "the coherent one is drained"
        );
        assert_eq!(
            staged_after.violations.len(),
            1,
            "the incoherent one stays on disk to be fixed"
        );
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1
        );
    }

    /// A retry after an interrupted promote of an unassigned kind
    /// RECOVERS rather than aborting. Without the existence check,
    /// `GitTier::write` would refuse the already-occupied path with
    /// `DuplicatePath` and take the whole batch down with it.
    #[test]
    fn a_retried_promote_of_an_unassigned_kind_recovers_instead_of_erroring() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let record = finding("s43-findings-are-records", 4, 1);
        staging.write(&record).unwrap();
        let first = promote(&staging, &committed, false).unwrap();
        assert_eq!(first.promoted.len(), 1);
        assert!(first.recovered.is_empty());

        // The interruption: the committed write landed, the staging
        // removal did not.
        staging.write(&record).unwrap();

        let retry = promote(&staging, &committed, false).unwrap();
        assert!(
            retry.promoted.is_empty(),
            "the retry must not write a second record: {:?}",
            retry.promoted
        );
        assert_eq!(retry.recovered.len(), 1);
        assert_eq!(retry.recovered[0].target, first.promoted[0].target);
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "exactly one committed record, however many retries"
        );
        assert!(staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty());
    }

    /// s43 round 1, blocker 1 — the race the required-`--seq` rationale
    /// CLAIMED to prevent and did not.
    ///
    /// `canon findings create`'s occupancy scan and its staged write are two
    /// steps, so two concurrent adds for one `(change_id, round, seq)`
    /// both observe a free key and both stage. Their bodies differ, so
    /// the content digest in the filename differs, so the paths differ
    /// and `GitTier::write`'s duplicate-PATH check waves both through.
    /// The interleaving is simulated directly — two distinct staged
    /// bodies at one key IS the state that race leaves behind, and
    /// reproducing it by timing would test the scheduler rather than
    /// promotion.
    ///
    /// Before the fix, promote drained both and the committed corpus
    /// carried two findings claiming to be the same numbered finding.
    #[test]
    fn two_staged_bodies_at_one_natural_key_commit_exactly_one_and_refuse_the_other() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        // Same (change_id, round, seq); different summaries, so different
        // bodies, so different digest-suffixed paths.
        let reviewer_a = finding("s43-findings-are-records", 2, 5);
        let mut reviewer_b = finding("s43-findings-are-records", 2, 5);
        reviewer_b.summary = "a completely different defect, same seq".to_string();
        let path_a = staging.write(&reviewer_a).unwrap().location;
        let path_b = staging.write(&reviewer_b).unwrap().location;
        assert_ne!(
            path_a, path_b,
            "the premise: two bodies at one key are two paths, which is why the path check misses"
        );

        let report = promote(&staging, &committed, false).unwrap();

        assert_eq!(
            report.promoted.len(),
            1,
            "exactly one may become durable: {:?}",
            report.promoted
        );
        assert_eq!(
            report.refused.len(),
            1,
            "the other must be refused, not silently dropped: {:?}",
            report.refused
        );
        assert_eq!(
            report.refused[0].violation.subject,
            "s43-findings-are-records_2_5"
        );

        let durable = committed
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap();
        assert_eq!(
            durable.records.len(),
            1,
            "the whole point: one natural key, one durable record"
        );
        assert!(durable.violations.is_empty());

        // The loser is PRESERVED, byte-unmodified, for a human to
        // re-number — refusing is not deleting.
        let still_staged = staging.read(&TierQuery::kind(RecordKind::Finding)).unwrap();
        assert_eq!(
            still_staged.records.len(),
            1,
            "the refused body stays staged"
        );
        assert_ne!(
            still_staged.records[0].0, durable.records[0].0,
            "and it is the OTHER body, not a copy of the committed one"
        );
    }

    /// The same rule against a key the COMMITTED tier already holds — the
    /// case a later add reaches when its racing partner was promoted
    /// first.
    #[test]
    fn a_staged_body_at_an_already_committed_natural_key_is_refused_and_kept() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        staging
            .write(&finding("s43-findings-are-records", 2, 6))
            .unwrap();
        assert_eq!(
            promote(&staging, &committed, false).unwrap().promoted.len(),
            1
        );

        let mut latecomer = finding("s43-findings-are-records", 2, 6);
        latecomer.summary = "raised by the other reviewer in the same round".to_string();
        staging.write(&latecomer).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.promoted.is_empty(), "{:?}", report.promoted);
        assert!(
            report.recovered.is_empty(),
            "a DIFFERENT body is not recovery of the committed one"
        );
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1
        );
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "the refused candidate is preserved"
        );
    }

    /// The exemption `Unique` makes, at the authority: the SAME finding
    /// with only its disposition moved commits alongside the record it
    /// supersedes.
    ///
    /// Both stay. The ledger is append-only and the pair IS the
    /// history — `open` at one instant, `fixed` at another — and every
    /// reader folds by natural key to the latest, so the finding is
    /// still counted once.
    #[test]
    fn a_disposition_transition_commits_alongside_the_record_it_supersedes() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let open = finding("s44-spec-derived-worklist", 1, 1);
        staging.write(&open).unwrap();
        assert_eq!(
            promote(&staging, &committed, false).unwrap().promoted.len(),
            1
        );

        let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
        fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
        staging.write(&fixed).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(
            report.refused.is_empty(),
            "a disposition transition is the one supersession `Unique` admits: {:?}",
            report.refused
        );
        assert_eq!(report.promoted.len(), 1);
        let dispositions: Vec<String> = committed
            .read_history(RecordKind::Finding)
            .unwrap()
            .records
            .iter()
            .filter_map(|raw| {
                raw.0
                    .get("disposition")
                    .and_then(|d| d.as_str())
                    .map(str::to_string)
            })
            .collect();
        assert_eq!(
            dispositions.len(),
            2,
            "the superseded record STAYS — the pair is the history"
        );
        assert!(
            dispositions.contains(&"open".to_string())
                && dispositions.contains(&"fixed".to_string())
        );
        assert!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .is_empty(),
            "an admitted transition drains like any promotion"
        );
    }

    /// The exemption is judged against the CURRENT version, not the
    /// first one read. Without the supersession fold over the committed
    /// corpus, a key already holding `open` then `fixed` would compare a
    /// re-submitted `fixed` against `open`, call it a transition, and
    /// append a third body saying nothing new — forever, once per run.
    #[test]
    fn a_resubmitted_current_disposition_is_refused_against_the_latest_version() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let sha = Sha::parse("a".repeat(40)).unwrap();

        let open = finding("s44-spec-derived-worklist", 1, 1);
        staging.write(&open).unwrap();
        promote(&staging, &committed, false).unwrap();

        let mut fixed = open.clone().fixed_by(sha.clone());
        fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
        staging.write(&fixed).unwrap();
        promote(&staging, &committed, false).unwrap();

        let mut again = open.clone().fixed_by(sha);
        again.envelope.at = open.envelope.at + chrono::Duration::hours(2);
        staging.write(&again).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(
            report.promoted.is_empty(),
            "the current disposition is already `fixed`, so this body carries no new fact"
        );
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            committed
                .read_history(RecordKind::Finding)
                .unwrap()
                .records
                .len(),
            2,
            "no third body"
        );
    }

    /// Two transitions of one key in a SINGLE drain have no defined
    /// order between them, so the second is refused rather than
    /// committed on the strength of sorted-path order — the same
    /// meaningless judgement the duplicate refusal exists to avoid.
    #[test]
    fn two_transitions_of_one_key_in_one_drain_refuse_the_second() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let open = finding("s44-spec-derived-worklist", 1, 1);
        staging.write(&open).unwrap();
        promote(&staging, &committed, false).unwrap();

        let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
        fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
        let mut rejected = open.clone().rejected();
        rejected.envelope.at = open.envelope.at + chrono::Duration::hours(2);
        staging.write(&fixed).unwrap();
        staging.write(&rejected).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert_eq!(report.promoted.len(), 1, "exactly one of the two commits");
        assert_eq!(
            report.refused.len(),
            1,
            "the other is refused, not silently dropped"
        );
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "the refused candidate is preserved"
        );
    }

    /// The exemption is narrow by field, not by kind: a body that moved
    /// the disposition AND the summary is a DIFFERENT finding claiming
    /// an occupied identity, and is refused exactly as before.
    #[test]
    fn a_body_that_moves_more_than_the_disposition_is_still_refused() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        let open = finding("s44-spec-derived-worklist", 1, 1);
        staging.write(&open).unwrap();
        promote(&staging, &committed, false).unwrap();

        let mut forged = open.clone().rejected();
        forged.summary = "a defect the recorded reviewer never raised".to_string();
        forged.envelope.at = open.envelope.at + chrono::Duration::hours(1);
        staging.write(&forged).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.promoted.is_empty());
        assert_eq!(report.refused.len(), 1);
    }

    /// A DIFFERENT `seq` in the same round is a different finding and must
    /// still promote — the uniqueness rule must not become a per-round
    /// refusal.
    #[test]
    fn distinct_natural_keys_in_one_round_all_promote() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        for seq in 1..=3 {
            staging
                .write(&finding("s43-findings-are-records", 7, seq))
                .unwrap();
        }
        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        assert_eq!(report.promoted.len(), 3);
    }

    /// s43 round 1, blocker 2 — promotion must not treat a path that
    /// merely EXISTS as proof an earlier call committed the record.
    ///
    /// The scenario is an interrupted promotion that left a TORN target:
    /// the committed file is truncated (or a directory) while the staged
    /// copy — the only readable one — survived. The old code read
    /// `target.exists()`, reported `recovered`, and deleted that only
    /// readable copy, leaving the committed tier with no readable finding
    /// at all.
    #[test]
    fn a_retry_against_a_torn_committed_target_refuses_and_preserves_staging() {
        let break_truncated: fn(&Path) = |p| std::fs::write(p, b"{\"kind\":\"fin").unwrap();
        let break_directory: fn(&Path) = |p| std::fs::create_dir_all(p).unwrap();
        let break_empty: fn(&Path) = |p| std::fs::write(p, b"").unwrap();

        for (label, break_target) in [
            ("truncated file", break_truncated),
            ("directory", break_directory),
            ("empty file", break_empty),
        ] {
            let dir = TempDir::new().unwrap();
            let (staging, committed) = tiers(&dir);

            let record = finding("s43-findings-are-records", 8, 1);
            let relative = staging.write(&record).unwrap().location;
            let target = committed.root().join(&relative);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            break_target(&target);

            let report = promote(&staging, &committed, false).unwrap();

            assert!(
                report.recovered.is_empty(),
                "{label}: a broken target is not a prior successful commit: {:?}",
                report.recovered
            );
            assert!(report.promoted.is_empty(), "{label}: {:?}", report.promoted);
            assert_eq!(report.refused.len(), 1, "{label}: {:?}", report.refused);

            assert_eq!(
                staging
                    .read(&TierQuery::kind(RecordKind::Finding))
                    .unwrap()
                    .records
                    .len(),
                1,
                "{label}: the only readable copy of the finding must survive the refusal"
            );
        }
    }

    /// The obstruction diagnostic names the SHAPE it found, because a
    /// directory, a torn write and a rejected body are three different
    /// repairs.
    #[test]
    fn the_obstruction_diagnostic_distinguishes_what_it_found() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();

        assert_eq!(
            obstruction_at(&root.join("absent.json")),
            None,
            "nothing there is an ordinary fresh commit, not an obstruction"
        );

        std::fs::create_dir(root.join("a-dir")).unwrap();
        assert!(obstruction_at(&root.join("a-dir")).is_some());

        std::fs::write(root.join("torn.json"), b"{\"kind\":\"fin").unwrap();
        assert!(obstruction_at(&root.join("torn.json")).is_some());

        std::fs::write(root.join("wrong.json"), b"{\"kind\":\"finding\"}").unwrap();
        assert!(obstruction_at(&root.join("wrong.json")).is_some());
    }

    /// `--dry-run` is side-effect free for an unassigned kind too.
    #[test]
    fn dry_run_over_an_unassigned_kind_writes_and_deletes_nothing() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&finding("s43-findings-are-records", 5, 1))
            .unwrap();

        let report = promote(&staging, &committed, true).unwrap();
        assert_eq!(
            report.promoted.len(),
            1,
            "the plan still names the candidate"
        );
        assert!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .is_empty(),
            "dry-run must not write"
        );
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "dry-run must not delete"
        );
    }

    /// Every kind an authoring command can stage MUST be registered, or
    /// its records are stranded (module doc). Pinning the exact set makes
    /// adding a staging writer without registering its kind a test failure
    /// rather than a silent hole.
    #[test]
    fn the_staged_kind_registry_is_exactly_the_kinds_promote_drains() {
        let kinds: Vec<RecordKind> = STAGED_KINDS.iter().map(|staged| staged.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RecordKind::Evidence,
                RecordKind::Finding,
                RecordKind::Divergence
            ]
        );
    }

    #[test]
    fn promote_assigns_monotonic_gap_free_run_seq_within_one_invocation() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        // Same (area, surface) -> same surface_key(), different `nn`.
        let a = ScenarioId::parse("world.firstbuy-hotdeal.14").unwrap();
        let b = ScenarioId::parse("world.firstbuy-hotdeal.26").unwrap();
        assert_eq!(a.surface_key(), b.surface_key());

        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
            .unwrap();
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        assert_eq!(report.promoted.len(), 2);
        let mut seqs: Vec<Option<u64>> = report
            .promoted
            .iter()
            .map(super::Promoted::run_seq)
            .collect();
        seqs.sort_unstable();
        assert_eq!(seqs, vec![Some(1), Some(2)], "no gaps, strictly increasing");

        // Staging is now empty (both candidates landed + were deleted).
        assert!(staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty());
        // Both committed files exist, each carrying its own run_seq.
        let landed = committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert_eq!(landed.records.len(), 2);

        // A THIRD candidate for the SAME (role, surface), promoted in a
        // SEPARATE invocation, continues from the committed max — never
        // restarts at 1.
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.33")))
            .unwrap();
        let report2 = promote(&staging, &committed, false).unwrap();
        assert_eq!(report2.promoted.len(), 1);
        assert_eq!(report2.promoted[0].run_seq(), Some(3));
    }

    /// The names under `<dir>/.canon/<tier>/kind=evidence/`, sorted.
    fn evidence_names(dir: &TempDir, tier: &str) -> Vec<String> {
        let kind_dir = dir.path().join(".canon").join(tier).join("kind=evidence");
        let mut names: Vec<String> = std::fs::read_dir(kind_dir).map_or_default(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_file())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        });
        names.sort();
        names
    }

    /// A batch promoted through one [`EvidencePromoter`] lands exactly as
    /// the same records promoted by one [`promote_staged`] call each: the
    /// same reports (so the same `run_seq` per partition, in the order
    /// given), the same committed files, and, after the one archive pass,
    /// the same superseded versions in the archive.
    #[test]
    fn a_promoter_lands_a_batch_as_sequential_promote_staged_calls_do() {
        let first = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
        let mut second = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
        second.envelope.at = first.envelope.at + chrono::Duration::seconds(5);
        let other = evidence("implementer", Some("world.firstbuy-hotdeal.26"));
        let batch = [first, second, other];

        let sequential = TempDir::new().unwrap();
        let (staging, committed) = tiers(&sequential);
        let mut expected = Vec::new();
        for record in &batch {
            let location = staging.write(record).unwrap().location;
            expected.push(promote_staged(&staging, &committed, Path::new(&location)).unwrap());
        }

        let batched = TempDir::new().unwrap();
        let (staging, committed) = tiers(&batched);
        let locations: Vec<String> = batch
            .iter()
            .map(|record| staging.write(record).unwrap().location)
            .collect();
        let mut promoter = EvidencePromoter::new(&staging, &committed);
        let reports: Vec<PromoteReport> = locations
            .iter()
            .map(|location| promoter.promote(Path::new(location)).unwrap())
            .collect();
        assert!(
            evidence_names(&batched, "archive").is_empty(),
            "nothing is archived until the batch has landed"
        );
        promoter.archive();

        assert_eq!(reports, expected);
        assert_eq!(
            reports
                .iter()
                .map(|r| r.promoted[0].run_seq())
                .collect::<Vec<_>>(),
            vec![Some(1), Some(2), Some(3)]
        );
        assert_eq!(
            evidence_names(&batched, "ledger"),
            evidence_names(&sequential, "ledger")
        );
        assert_eq!(
            evidence_names(&batched, "archive"),
            evidence_names(&sequential, "archive")
        );
        assert!(
            !evidence_names(&batched, "archive").is_empty(),
            "the first version of .14 is superseded, so the pass moved it"
        );
    }

    /// A record that is not staged is refused by the promoter as it is by
    /// [`promote_staged`], and the batch's later records still promote
    /// against the index.
    #[test]
    fn a_promoter_refuses_a_missing_candidate_and_continues() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let mut promoter = EvidencePromoter::new(&staging, &committed);
        let gone = "kind=evidence/world.firstbuy-hotdeal.14__000000000000.json";
        let expected = promote_staged(&staging, &committed, Path::new(gone)).unwrap();
        let refused = promoter.promote(Path::new(gone)).unwrap();
        assert_eq!(refused, expected);
        assert_eq!(refused.refused.len(), 1);

        let location = staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.14")))
            .unwrap()
            .location;
        let report = promoter.promote(Path::new(&location)).unwrap();
        assert_eq!(report.promoted[0].run_seq(), Some(1));
    }

    #[test]
    fn promote_refuses_a_malformed_candidate_without_consuming_a_run_seq() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        // Malformed: missing the required `verdict` field.
        let malformed = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": chrono::Utc::now().to_rfc3339(),
            "actor": {"agent_id": "agent-x", "role": "implementer"},
            "scenario_id": "world.firstbuy-hotdeal.40",
        });
        staging.write(&RawWrite(RawRecord(malformed))).unwrap();

        // A well-formed sibling for the SAME (role, surface).
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.41")))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert_eq!(report.promoted.len(), 1);
        assert_eq!(
            report.promoted[0].run_seq(),
            Some(1),
            "the malformed sibling must not have consumed run_seq 1"
        );
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            report.refused[0].violation.class,
            FailureClass::MalformedEvidence
        );

        // The malformed staging file is left in place, never committed;
        // the well-formed one is gone (promoted + deleted from staging).
        let staged_after = staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert!(staged_after.records.is_empty());
        assert_eq!(staged_after.violations.len(), 1);
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1
        );
    }

    #[test]
    fn promote_refuses_a_staged_record_with_a_present_malformed_native_field() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        // A present-malformed native `lifecycle` field fails
        // `EvidenceRecord`'s own `Deserialize` — `staging.read()`
        // catches it at the SAME point `GateContext::load` would,
        // landing it in `staged.violations`, never `staged.records`
        // (module doc: no more per-candidate re-check needed).
        let malformed = serde_json::json!({
            "schema": 1,
            "kind": "evidence",
            "at": chrono::Utc::now().to_rfc3339(),
            "actor": {"agent_id": "agent-x", "role": "implementer"},
            "scenario_id": "world.firstbuy-hotdeal.80",
            "verdict": "faithful",
            "lifecycle": "bogus-lifecycle",
        });
        staging.write(&RawWrite(RawRecord(malformed))).unwrap();

        // A well-formed sibling for the SAME (role, surface).
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.81")))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert_eq!(report.promoted.len(), 1, "promoted: {:?}", report.promoted);
        assert_eq!(
            report.promoted[0].run_seq(),
            Some(1),
            "the malformed sibling must not have consumed run_seq 1"
        );
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            report.refused[0].violation.class,
            FailureClass::MalformedEvidence
        );

        // The malformed candidate is caught at `staging.read()` time —
        // it lands in `staged.violations`, so it never even reaches
        // `staged.records`, and stays on disk (never deleted, never
        // committed).
        let staged_after = staging
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert!(staged_after.records.is_empty());
        assert_eq!(staged_after.violations.len(), 1);
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1
        );
    }

    #[test]
    fn promote_refuses_a_candidate_with_no_derivable_partition_key() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);

        // Well-formed EvidenceRecord, but no `actor.role` at all.
        let record = EvidenceRecord::new(
            Envelope::new(
                1,
                RecordKind::Evidence,
                chrono::Utc::now(),
                Actor::new_unattributed("legacy-writer"),
            ),
            None,
            Some(ScenarioId::parse("world.firstbuy-hotdeal.50").unwrap()),
            None,
            EvidenceVerdict::Faithful,
        );
        staging.write(&record).unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.promoted.is_empty());
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            report.refused[0].violation.class,
            FailureClass::MalformedEvidence
        );
        assert!(committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap()
            .records
            .is_empty());
    }

    #[test]
    fn dry_run_computes_the_plan_without_writing_or_deleting() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.60")))
            .unwrap();

        let report = promote(&staging, &committed, true).unwrap();
        assert_eq!(report.promoted.len(), 1);
        assert_eq!(report.promoted[0].run_seq(), Some(1));

        assert!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .is_empty(),
            "dry-run must not write"
        );
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1,
            "dry-run must not delete"
        );
    }

    #[test]
    fn distinct_surfaces_get_independent_run_seq_sequences() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.70")))
            .unwrap();
        staging
            .write(&evidence("implementer", Some("place.lock.71")))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        assert_eq!(report.promoted.len(), 2);
        // Different surfaces -> both independently start at run_seq 1.
        assert!(report.promoted.iter().all(|p| p.run_seq() == Some(1)));
        let surfaces: std::collections::HashSet<&str> =
            report.promoted.iter().filter_map(|p| p.surface()).collect();
        assert_eq!(surfaces.len(), 2);
    }

    fn staged_divergence(
        project_id: &str,
        scenario_id: &str,
        role: Option<&str>,
        round: u32,
    ) -> Divergence {
        let actor = match role {
            Some(role) => Actor::new("reviewer-1", RoleId::parse(role).unwrap()),
            None => Actor::new_unattributed("legacy-writer"),
        };
        Divergence::new(DivergenceFields {
            envelope: Envelope::new(1, RecordKind::Divergence, chrono::Utc::now(), actor),
            project_id: ProjectId::parse(project_id).unwrap(),
            scenario_id: ScenarioId::parse(scenario_id).unwrap(),
            sha: canon_model::Sha::parse("a".repeat(40)).unwrap(),
            status: canon_model::DivergenceStatus::Open,
            run_seq: canon_model::TotalOrder::new(UNASSIGNED_RUN_SEQ),
            round,
            reviewer: "reviewer-1".into(),
            detail: "detail".into(),
        })
    }

    #[test]
    fn divergence_stage_then_promote_assigns_a_monotonic_run_seq() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.14",
                Some("reviewer"),
                1,
            ))
            .unwrap();
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.26",
                Some("reviewer"),
                1,
            ))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        let mut seqs: Vec<Option<u64>> = report
            .promoted
            .iter()
            .map(super::Promoted::run_seq)
            .collect();
        seqs.sort_unstable();
        assert_eq!(seqs, vec![Some(1), Some(2)]);
        assert!(staging
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .is_empty());
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Divergence))
                .unwrap()
                .records
                .len(),
            2
        );

        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.33",
                Some("reviewer"),
                1,
            ))
            .unwrap();
        let report2 = promote_only(RecordKind::Divergence, &staging, &committed, false).unwrap();
        assert_eq!(report2.promoted.len(), 1);
        assert_eq!(
            report2.promoted[0].run_seq(),
            Some(3),
            "continues from the committed max"
        );
    }

    #[test]
    fn divergence_promote_refuses_a_candidate_with_no_derivable_partition_key() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.50",
                None,
                1,
            ))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.promoted.is_empty());
        assert_eq!(report.refused.len(), 1);
        assert_eq!(
            report.refused[0].violation.class,
            FailureClass::MalformedEvidence
        );
        assert!(committed
            .read(&TierQuery::kind(RecordKind::Divergence))
            .unwrap()
            .records
            .is_empty());
    }

    #[test]
    fn divergence_promotion_partitions_run_seq_by_project_id_role_surface() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.14",
                Some("reviewer"),
                1,
            ))
            .unwrap();
        staging
            .write(&staged_divergence(
                "app-b",
                "world.firstbuy-hotdeal.26",
                Some("reviewer"),
                1,
            ))
            .unwrap();

        let report = promote(&staging, &committed, false).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        assert!(
            report.promoted.iter().all(|p| p.run_seq() == Some(1)),
            "a different project_id starts its own sequence"
        );
    }

    #[test]
    fn promote_staged_promotes_one_divergence_and_leaves_the_rest_staged() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let mine = staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.14",
                Some("reviewer"),
                1,
            ))
            .unwrap();
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.26",
                Some("reviewer"),
                1,
            ))
            .unwrap();

        let report = promote_staged(&staging, &committed, Path::new(&mine.location)).unwrap();
        assert!(report.is_clean(), "refused: {:?}", report.refused);
        assert_eq!(report.promoted.len(), 1);
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Divergence))
                .unwrap()
                .records
                .len(),
            1,
            "the other candidate is untouched"
        );
    }

    #[test]
    fn a_retried_divergence_promote_recovers_instead_of_duplicating() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let record = staged_divergence("app-a", "world.firstbuy-hotdeal.14", Some("reviewer"), 1);
        staging.write(&record).unwrap();
        let first = promote(&staging, &committed, false).unwrap();
        assert_eq!(first.promoted.len(), 1);

        staging.write(&record).unwrap();
        let retry = promote(&staging, &committed, false).unwrap();
        assert!(retry.promoted.is_empty());
        assert_eq!(retry.recovered.len(), 1);
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Divergence))
                .unwrap()
                .records
                .len(),
            1
        );
    }

    #[test]
    fn a_retried_divergence_promote_recognises_an_archived_commit() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let original = staged_divergence("app-a", "world.firstbuy-hotdeal.14", Some("reviewer"), 1);
        staging.write(&original).unwrap();
        let first = promote(&staging, &committed, false).unwrap();
        staging
            .write(&staged_divergence(
                "app-a",
                "world.firstbuy-hotdeal.14",
                Some("reviewer"),
                2,
            ))
            .unwrap();
        promote(&staging, &committed, false).unwrap();
        let held = committed.read(&TierQuery::kind(RecordKind::Divergence));
        assert_eq!(held.unwrap().records.len(), 1, "the first is archived");

        staging.write(&original).unwrap();
        let retry = promote(&staging, &committed, false).unwrap();
        assert!(retry.promoted.is_empty(), "{:?}", retry.promoted);
        assert_eq!(retry.recovered[0].target, first.promoted[0].target);
        let history = committed.read_history(RecordKind::Divergence).unwrap();
        assert_eq!(history.records.len(), 2, "nothing was appended");
    }

    /// 0.23 D2: a retry whose original commit was since ARCHIVED (a newer
    /// version of the same cell superseded it) is still recognised as
    /// already committed, never appended again.
    #[test]
    fn a_retried_promote_recognises_a_commit_that_was_archived_since() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let original = evidence("implementer", Some("world.firstbuy-hotdeal.15"));

        staging.write(&original).unwrap();
        let first = promote(&staging, &committed, false).unwrap();
        assert_eq!(first.promoted.len(), 1);

        let mut newer = evidence("implementer", Some("world.firstbuy-hotdeal.15"));
        newer.envelope.at = original.envelope.at + chrono::Duration::seconds(30);
        staging.write(&newer).unwrap();
        assert_eq!(
            promote(&staging, &committed, false).unwrap().promoted.len(),
            1
        );
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1,
            "the first commit is archived now"
        );
        assert_eq!(
            committed
                .read_history(RecordKind::Evidence)
                .unwrap()
                .records
                .len(),
            2
        );

        // The interruption, replayed: the original's staging file survives.
        staging.write(&original).unwrap();
        let retry = promote(&staging, &committed, false).unwrap();
        assert!(
            retry.promoted.is_empty(),
            "nothing new is appended: {:?}",
            retry.promoted
        );
        assert_eq!(retry.recovered.len(), 1);
        assert_eq!(retry.recovered[0].target, first.promoted[0].target);
        assert_eq!(
            committed
                .read_history(RecordKind::Evidence)
                .unwrap()
                .records
                .len(),
            2,
            "history is unchanged by the retry"
        );
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1
        );
        assert!(
            staging
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .is_empty(),
            "the retry drains staging"
        );
    }

    /// The same for the generic (finding) path: a body already committed at
    /// an archived path is drained, not re-appended.
    #[test]
    fn a_retried_finding_promote_recognises_an_archived_commit() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let open = finding("s44-spec-derived-worklist", 1, 1);
        staging.write(&open).unwrap();
        promote(&staging, &committed, false).unwrap();
        let mut fixed = open.clone().fixed_by(Sha::parse("a".repeat(40)).unwrap());
        fixed.envelope.at = open.envelope.at + chrono::Duration::hours(1);
        staging.write(&fixed).unwrap();
        promote(&staging, &committed, false).unwrap();
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Finding))
                .unwrap()
                .records
                .len(),
            1,
            "the open version is archived"
        );

        staging.write(&open).unwrap();
        let retry = promote(&staging, &committed, false).unwrap();
        assert!(retry.promoted.is_empty(), "{:?}", retry.promoted);
        assert_eq!(
            committed
                .read_history(RecordKind::Finding)
                .unwrap()
                .records
                .len(),
            2,
            "nothing was appended"
        );
        assert!(staging
            .read(&TierQuery::kind(RecordKind::Finding))
            .unwrap()
            .records
            .is_empty());
    }

    /// The `ReviewEvidence` BLOCKER (module doc's recovery section): the
    /// committed write lands, the staging removal does not, and the retry
    /// operators are told to run used to append the SAME attestation
    /// again at the next `run_seq` — permanently, into an append-only
    /// ledger.
    ///
    /// Re-writing the identical record reproduces the surviving staging
    /// file byte-for-byte (its path AND its contents are content-derived),
    /// which is precisely the on-disk state a killed process or a failed
    /// `remove_file` leaves behind — so this exercises the real recovery
    /// input, not a stand-in for it.
    #[test]
    fn a_retried_promote_after_an_interrupted_one_recovers_instead_of_duplicating() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));

        staging.write(&record).unwrap();
        let first = promote(&staging, &committed, false).unwrap();
        assert_eq!(first.promoted.len(), 1);
        assert!(
            first.recovered.is_empty(),
            "nothing to recover on a first, uninterrupted promote"
        );
        assert_eq!(first.promoted[0].run_seq(), Some(1));

        // The interruption.
        staging.write(&record).unwrap();
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1
        );

        let retry = promote(&staging, &committed, false).unwrap();
        assert!(
            retry.is_clean(),
            "a recovery must exit clean or the retry is unusable: {:?}",
            retry.refused
        );
        assert!(
            retry.promoted.is_empty(),
            "the retry must not write a second record: {:?}",
            retry.promoted
        );
        assert_eq!(retry.recovered.len(), 1);
        assert_eq!(
            retry.recovered[0].run_seq(),
            Some(1),
            "the recovery reports the run_seq the interrupted call already assigned"
        );
        assert_eq!(
            retry.recovered[0].target, first.promoted[0].target,
            "and the committed path that call actually wrote"
        );

        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1,
            "exactly one committed record survives the retry"
        );
        assert!(
            staging
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .is_empty(),
            "the retry drains staging"
        );

        // The identity is per-CANDIDATE, not per-(role, surface): a
        // different attestation in the SAME run_seq partition
        // (`world.firstbuy-hotdeal.26` shares `surface_key()` with `.14`)
        // still promotes, at the next run_seq. Without this the recovery
        // would silently swallow every later record for the surface.
        // Distinguished by scenario rather than by `at`, so the assertion
        // does not depend on two `Utc::now()` calls landing in different
        // serialized timestamps.
        staging
            .write(&evidence("implementer", Some("world.firstbuy-hotdeal.26")))
            .unwrap();
        let third = promote(&staging, &committed, false).unwrap();
        assert_eq!(
            third.promoted.len(),
            1,
            "a distinct attestation is not a recovery: {third:?}"
        );
        assert_eq!(third.promoted[0].run_seq(), Some(2));
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            2
        );
    }

    /// `--dry-run` stays side-effect free on the recovery path too: it
    /// reports what the retry WOULD drain without removing the staging
    /// file, so an operator can inspect the situation before acting.
    #[test]
    fn a_dry_run_retry_reports_the_recovery_without_draining_staging() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));

        staging.write(&record).unwrap();
        promote(&staging, &committed, false).unwrap();
        staging.write(&record).unwrap();

        let dry = promote(&staging, &committed, true).unwrap();
        assert_eq!(dry.recovered.len(), 1);
        assert!(dry.promoted.is_empty());
        assert_eq!(
            staging
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1,
            "--dry-run removes nothing"
        );
        assert_eq!(
            committed
                .read(&TierQuery::kind(RecordKind::Evidence))
                .unwrap()
                .records
                .len(),
            1,
            "--dry-run writes nothing"
        );
    }

    /// The identity is carried by the committed record itself, so it
    /// survives a fresh process: `promote` recovers by READING
    /// `staging_id` back off the committed ledger, never from in-memory
    /// state a crash would have taken with it.
    #[test]
    fn the_committed_record_carries_the_staging_identity_it_was_promoted_under() {
        let dir = TempDir::new().unwrap();
        let (staging, committed) = tiers(&dir);
        let record = evidence("implementer", Some("world.firstbuy-hotdeal.14"));
        let staged_body = serde_json::to_value(&record).unwrap();

        staging.write(&record).unwrap();
        promote(&staging, &committed, false).unwrap();

        let landed = committed
            .read(&TierQuery::kind(RecordKind::Evidence))
            .unwrap();
        assert_eq!(landed.records.len(), 1);
        assert_eq!(
            landed.records[0]
                .0
                .get(STAGING_ID_KEY)
                .and_then(serde_json::Value::as_str),
            Some(staging_candidate_id(&staged_body).as_str()),
            "the committed record must carry the digest of the staged body it came from: {:?}",
            landed.records[0].0
        );
    }
}
