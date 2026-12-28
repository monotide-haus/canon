//! `canon subjects {new,adopt,move}` (s36 `subject-domain-loop`): the
//! authoring + lifecycle surface for the reviewed 13th record kind,
//! [`canon_model::Subject`] — the durable product/management unit a
//! team plans, designs, builds, verifies, and ships across many
//! changes. Every write goes through
//! [`canon_store::store::Store`] (the SAME path every other authored
//! kind uses via [`crate::stores`]), never a hand-rolled `GitTier`, so
//! records land in the ledger and `canon query --kind subject` reads
//! them back from the identical store.
//!
//! # Re-writes append; the query fold reads latest
//! `adopt`/`status` do NOT mutate a subject in place: the git tier is
//! append-only (`canon_store::partition` module doc — a logically
//! different record sharing one natural key resolves to a NEW path), so
//! each stamps a FRESH envelope `at = Utc::now()` and persists a new
//! record whose greater `at` deterministically wins `canon query`'s
//! `fold_latest_by_key` (winner = greatest `(at, schema, digest)`) — the
//! SAME fold `canon-gate::ledger` and `canon query`'s pg-routed reader
//! already apply, so adopt/status re-writes read back as ONE latest
//! row. `Subject`'s `at` is wall-clock, so its two re-writes never tie
//! and the `schema`/`digest` rungs below `at` never engage here — the
//! bumped `at` is load-bearing, not cosmetic. (The `schema` rung exists
//! for the kinds whose `at` is byte-stable and therefore CAN tie —
//! plan-derived `Task`/`Change`, `s38-evidence-bearing-memory`.)
//!
//! # `verifying → shipped` is evidence-gated, fail-closed
//! That ONE transition additionally requires the subject to own at least
//! one scenario, and every scenario it owns to carry a latest
//! NON-`Divergent` verdict in the ledger; with `spec_coverage.
//! require_cases`, each owned feature surface must also specify a
//! scenario of every required case; and no owned scenario may have a
//! `refuted` latest audit (`false-success`) or, under
//! `spec_coverage.require_audit`, an audit still owed. A subject owns the scenarios
//! whose `@subject:<id>` Gherkin tag `canon inventory sync` indexed onto
//! `Scenario.subject_id` — read through
//! [`canon_gate::spec_coverage::subject_scenarios`], the same join the
//! gate's `spec_coverage.scope` and `canon report`'s Subjects panel use.
//! Verdicts resolve by REUSING [`canon_gate::latest_verdicts`] over a
//! [`canon_gate::GateContext`] loaded exactly as `canon gate check`
//! loads it (never a second verdict fold). A violation prints by failure
//! class ([`canon_gate::FailureClass`]), exits `1`, and leaves the record
//! UNCHANGED (fail closed). Every other transition is the pure
//! [`is_valid_transition`] chain; an off-chain transition is refused
//! (exit `2`), the record likewise unchanged.
//!
//! # `verifying → shipped` needs the approved brief where one exists (0.16 D1, 0.17 D3)
//! The same transition also refuses when the subject's brief is
//! enforced and not approved, through [`crate::brief::brief_of`], the
//! one call `canon status` reports the brief with: its newest adopted
//! change has a brief to answer (its `.canon/changes/<change>/brief.md`),
//! and the canon `brief.md` carries no `Approved:` line outside
//! HTML comments and code fences. The refusal names that `brief.md`
//! (with the `Source:` pointer to write, for an external plan) and says
//! a human must answer the brief; the agent records the line only from
//! that answer. It is an
//! `unreviewed-promotion` naming the subject, a review check like those
//! below, so `--override-reason` lets it through and records it in the
//! waiver. With no adopted change or no brief to answer, the guard
//! prints an advisory saying the
//! brief is not approved and does not refuse. A brief that says the
//! human ships changes who runs the transition, not the guard. It runs
//! whatever the policy says, as status reports the brief whatever the
//! policy says.
//!
//! # The review rules guard every transition into their scope
//! With `review-missing`, `open-blocker` or `blocker-unverified` on (issue #2), a transition whose target status
//! the scope of the rule covers also runs
//! [`canon_gate::review_gate::subject_guard`]: every owned scenario needs
//! a qualifying review, and no adopted change may carry an open blocker
//! finding. A refusal exits `1` with the record unchanged, like the ship
//! gate. Where the policy writes a rule about blockers, a Finding row the ledger read refused
//! is a `malformed-evidence` refusal naming its file
//! ([`canon_gate::review_gate::malformed_findings`]), never waivable.
//! So is evidence of the ledger that does not read
//! ([`canon_gate::ledger::unread_evidence`]): nobody can tell whether the
//! reviewer is the one who recorded it.
//! `--override-reason` lets ONLY the review checks through; the
//! reason, the waived classes, and the actor are recorded on the new
//! Subject record ([`canon_model::StatusOverride`]), and `canon gate
//! check` keeps reporting the gaps as advisories. The guard prints, on
//! stderr, which checks it ran and which it skipped. Without the policy
//! none of this runs and the output is unchanged.
//!
//! # A reason on any transition (0.21.1)
//! `--reason` is accepted on every transition and recorded with the actor
//! on the new record ([`canon_model::StatusReason`]); the reopen is the one
//! transition that requires it, and records [`canon_model::Reopen`] too.
//!
//! # Reopening a shipped subject (0.18 D3)
//! `shipped → verifying` is the one backward step: follow-up work on a
//! shipped subject (a fix, a review round, a scenario its gate now
//! misses) reopens it. It needs `--reason`, recorded with the actor on
//! the new record ([`canon_model::Reopen`], with the change the work goes
//! into). Inside the approved scope it needs no human: the subject's
//! newest adopted change has an approved brief, or there is no brief to
//! answer. Otherwise it refuses, unwaivably, naming the brief to approve.
//! The review guard does not run on it (it moves the subject back to fix
//! its gaps); shipping again runs every guard above, as the first ship
//! did.
//!
//! # A change may belong to several subjects (0.18 D4)
//! `canon subjects adopt` appends: adopting a change under a second
//! subject adds that subject to the change's `subject_ids` and the
//! change to the subject's `change_ids`, and says the change now belongs
//! to both. Every guard reads a subject's changes joined from both sides
//! ([`canon_gate::spec_coverage::subject_change_ids`]), so an open
//! blocker on a shared change gates each subject it belongs to.

use canon_model::{Change, ChangeId, RawRecord, RecordKind, Subject, SubjectId};
use canon_store::store::Store;
use canon_store::tier::{StoreError, TierQuery};
use chrono::{DateTime, Utc};
use serde_json::Value;

mod adoption;
mod create;
mod report;
mod ship;
mod show;
mod status;
mod transition;

pub(crate) use adoption::{adopt_command, change_owners, lookup_adoption, persist_adoption};
pub use adoption::{run_adopt, run_unadopt};
pub use create::{enum_membership_in, enum_membership_violation, run_new, NewSubject};
pub use report::{override_lines, SubjectMoveReport, SubjectPreviewReport, SubjectReport};
pub(crate) use ship::{ship_refusals, shipped_gate_gaps, shipped_under_advisory, ShipReads};
pub use show::run_show;
pub use status::{
    is_valid_transition, parse_change_id, parse_status, parse_subject_id, status_parser,
    SubjectMoveError,
};
pub use transition::run_move;

/// Fold every retained version of `kind` to one latest row per natural
/// key — winner = greatest `(at, envelope.schema, content_digest)`,
/// via the shared [`canon_store::fold_latest_by_key`] every
/// multi-version reader uses, keyed by the SAME `resolve_partition`
/// natural key `canon query` derives. This is how an `adopt`/`status`
/// re-write (a new append at a bumped `at`) reads back as the one
/// current record; the `schema` rung
/// (`s38-evidence-bearing-memory`) is what keeps a same-`at` pair of
/// format generations from resolving by digest luck.
fn fold_latest(kind: RecordKind, records: Vec<RawRecord>) -> Vec<RawRecord> {
    struct Candidate {
        key: String,
        at: DateTime<Utc>,
        schema: u32,
        digest: String,
        record: RawRecord,
    }
    let candidates = records.into_iter().map(|record| {
        let key = canon_store::partition::resolve_partition(kind, &record.0)
            .map_or_default(|p| p.natural_key);
        let at = canon_store::tier::raw_record_at(&record);
        let schema = canon_store::tier::raw_record_schema(&record);
        let digest = canon_store::partition::content_digest(&record.0);
        Candidate {
            key,
            at,
            schema,
            digest,
            record,
        }
    });
    canon_store::fold_latest_by_key(
        candidates,
        |c| c.key.clone(),
        |c| c.at,
        |c| c.schema,
        |c| c.digest.as_str(),
    )
    .into_values()
    .map(|c| c.record)
    .collect()
}

/// The current, folded-to-latest set of `kind` records read through
/// `registry` (also `crate::plans`' adoption read).
pub(crate) fn latest_records(
    registry: &Store,
    kind: RecordKind,
) -> Result<Vec<RawRecord>, StoreError> {
    let result = registry.query(&TierQuery::kind(kind))?;
    Ok(fold_latest(kind, result.records))
}

/// The latest [`Subject`] whose `subject_id` equals `id`, or `None`.
fn find_subject(registry: &Store, id: &SubjectId) -> Result<Option<Subject>, String> {
    let target = id.as_str();
    for raw in latest_records(registry, RecordKind::Subject).map_err(|e| e.to_string())? {
        if raw.0.get("subject_id").and_then(Value::as_str) == Some(target) {
            let subject: Subject = serde_json::from_value(raw.0)
                .map_err(|e| format!("stored subject `{target}` is malformed: {e}"))?;
            return Ok(Some(subject));
        }
    }
    Ok(None)
}

/// The latest [`Change`] whose `change_id` equals `id`, or `None`
/// (fold-latest semantics — a re-emitted change reads as its one
/// current lifecycle state).
fn find_change(registry: &Store, id: &ChangeId) -> Result<Option<Change>, String> {
    let target = id.as_str();
    for raw in latest_records(registry, RecordKind::Change).map_err(|e| e.to_string())? {
        if raw.0.get("change_id").and_then(Value::as_str) == Some(target) {
            let change: Change = serde_json::from_value(raw.0)
                .map_err(|e| format!("stored change `{target}` is malformed: {e}"))?;
            return Ok(Some(change));
        }
    }
    Ok(None)
}

/// Who wrote a subject, and in which session.
#[derive(Debug, Clone, Copy)]
pub struct Actor<'a> {
    pub id: &'a str,
    pub session: Option<&'a canon_model::SessionId>,
}
