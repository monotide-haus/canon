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
//! what can change its answer:
//!
//! - **Finding.** Recovery and the one-record-per-key rule ask about the
//!   candidate's own key, so its versions in the ledger and the archive are all
//!   that is read.
//! - **Evidence.** An archive's evidence file holds many records, so its text is
//!   gone over once for all candidates of a run and only the lines that name one
//!   of them are parsed ([`GitTier::evidence_with`]).
//!   Recovery asks about the candidate's own scenario or task.
//!   `run_seq` is monotonic per `(role, surface)`, which several scenarios
//!   share, so the whole ledger is read too: the archive rule keeps the record
//!   holding a partition's highest `run_seq` in the ledger
//!   ([`canon_store::archive::superseded`]), so no other scenario's archived
//!   record can be higher. Where the ledger holds no record of the partition
//!   that says nothing, and the archived records of the whole surface are read.
//! - **Divergence.** The whole history: its partition spans scenarios too, and
//!   the records are few.
//!
//! # A staged evidence file is promoted whole
//! `canon evidence add` stages the records of one call as one file, and their
//! promotion is one file of the ledger: its write is the commit of all of them,
//! and the staged file is removed after it. A file with a record promotion
//! refuses is refused as a whole and stays as it is, so nothing of it is
//! committed and nothing is lost.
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

mod divergence;
mod run_seq;
mod verbatim;

use std::path::{Path, PathBuf};

use canon_model::{EvidenceRecord, RawRecord, RecordKind, RoleId, ScenarioId, TaskId};
use canon_store::evidence_files::file_of;
use canon_store::git_tier::GitTier;
use canon_store::partition::content_digest;
use canon_store::tier::{StoreError, Tier, TierQuery};

use crate::failure_class::{FailureClass, Violation};
use divergence::promote_divergences;
use run_seq::{EvidenceIndex, NO_PARTITION, promote_with_run_seq};
use verbatim::promote_verbatim;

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
        Ok(record) => Err(refuse(subject_of(&record), NO_PARTITION)),
        Err(e) => Err(refuse(
            "<staging>",
            format!(
                "candidate re-parse failed after passing the staging read's own validation: {e}"
            ),
        )),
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
    index.cover([(&key, &record)])?;
    let highest_seq = index.next_seq.get(&key).copied().unwrap_or(0);
    let staging_id = staging_candidate_id(&staged);
    let final_body = committed_body(RecordKind::Evidence, &staged, highest_seq + 1, &staging_id)?;
    let (target, _) = file_of(std::slice::from_ref(&final_body)).map_err(StoreError::Layout)?;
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

/// [`partition_key`] of a record told by what its line names.
fn numbered_partition(
    role: Option<&str>,
    scenario_id: Option<&str>,
    task_id: Option<&str>,
) -> Option<(RoleId, String)> {
    let role = RoleId::parse(role?).ok()?;
    let surface = match scenario_id {
        Some(id) => ScenarioId::parse(id).ok()?.surface_key(),
        None => TaskId::parse(task_id?).ok()?.change_id().to_string(),
    };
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
            Ok((
                staged.records,
                staged
                    .violations
                    .into_iter()
                    .map(|violation| refuse(violation.subject, violation.detail))
                    .collect(),
            ))
        }
        Scope::One(relative) => match staging.read_at(kind, relative) {
            Ok(read) => Ok((
                read.records,
                read.violations
                    .into_iter()
                    .map(|violation| refuse(violation.subject, violation.detail))
                    .collect(),
            )),
            Err(StoreError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok((
                Vec::new(),
                vec![refuse(
                    relative.display().to_string(),
                    "nothing is staged at this path — it left staging before this promotion read it",
                )],
            )),
            Err(e) => Err(e),
        },
    }
}

/// The `run_seq` a staged `Divergence` carries until promotion assigns
/// one (module doc).
pub const UNASSIGNED_RUN_SEQ: u64 = 0;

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
mod tests;
