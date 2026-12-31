//! The one storage trait every adapter conforms to: `GitTier` and
//! `SqliteTier` each implement [`Tier`]; a caller (`canon-ingest`,
//! `canon-gate`, `canon-learn`) writes and reads through this trait and
//! [`Store`](crate::store::Store), never a tier-specific method reached from
//! outside `canon-store`.

use canon_model::envelope::{CanonRecord, RecordKind};
use canon_model::evidence::{EvidenceViolation, RawRecord};
use chrono::{DateTime, Utc};

/// Object-safe view over anything a [`Tier`] can write (design D1's
/// `&dyn StoredRecord`) — deliberately NOT `canon_model::CanonRecord`
/// itself, since `Serialize`/`Deserialize` are not `dyn`-safe. Every
/// `T: CanonRecord` gets this via the blanket impl below (the typed,
/// ingest-time write path); [`RawWrite`] wraps an untyped
/// [`RawRecord`] for the same trait (the path [`Tier::age`] uses to
/// move already-serialized content across tiers without
/// reconstructing a concrete Rust type) — a
/// distinct newtype, not a second `impl … for RawRecord`, because
/// Rust's coherence rules reject two potentially-overlapping
/// blanket/concrete impls of the same trait even though `RawRecord`
/// never implements `CanonRecord`.
pub trait StoredRecord {
    /// This record's kind — resolves `TierPolicy.routing`/`.aging`
    /// (never a caller-side literal-kind branch, tier-policy spec).
    fn kind(&self) -> RecordKind;
    /// This record's envelope `at` — the field every tier orders reads
    /// by and aging thresholds against.
    fn at(&self) -> DateTime<Utc>;
    /// The canonical JSON body a tier actually persists — envelope
    /// fields flattened alongside the record's own fields, exactly as
    /// `serde_json::to_value` produces for any `CanonRecord` (S1
    /// interface note: "ordinary `serde_json::to_value`/`from_value`,
    /// no custom serializer").
    fn to_raw(&self) -> RawRecord;
}

impl<T: CanonRecord> StoredRecord for T {
    fn kind(&self) -> RecordKind {
        T::KIND
    }

    fn at(&self) -> DateTime<Utc> {
        self.envelope().at
    }

    fn to_raw(&self) -> RawRecord {
        RawRecord(serde_json::to_value(self).expect("CanonRecord always serializes (S1 invariant)"))
    }
}

/// Parse the `at` field out of a raw record's JSON — shared by
/// [`RawWrite::at`] and any caller (e.g. `R2Tier::read`'s `since`
/// filter) that only has a bare [`RawRecord`], not a [`StoredRecord`]
/// (coherence forbids `impl StoredRecord for RawRecord` directly — see
/// [`RawWrite`]'s doc comment).
pub fn raw_record_at(raw: &RawRecord) -> DateTime<Utc> {
    raw.0
        .get("at")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .expect("raw record reaching raw_record_at already passed validate_envelope_shape")
}

/// Parse the `schema` field out of a raw record's JSON — the
/// [`crate::fold::fold_latest_by_key`] generation discriminator
/// (`s38-evidence-bearing-memory`) for any caller that folds bare
/// [`RawRecord`]s rather than typed records with an
/// `envelope.schema` in hand (`canon query`'s natural-key fold,
/// `canon subject`'s re-write fold, the plugin-overlay projection).
///
/// Unlike [`raw_record_at`] this NEVER panics on a malformed field: it
/// falls back to `0`, which sorts strictly below every real format
/// generation (a kind's `schema` starts at `1`), so a record whose
/// `schema` is missing or non-integer can never out-rank a well-formed
/// record of the same key on an equal-`at` tie. Folding is a read-side
/// resolution, not a validation surface —
/// `canon_model::validate_envelope_shape` is where a missing `schema`
/// is reported as `Malformed`.
pub fn raw_record_schema(raw: &RawRecord) -> u32 {
    raw.0
        .get("schema")
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0)
}

/// Untyped, already-serialized content ready for `Tier::write` — the
/// aging/migration write path (module doc: coherence forces this to be
/// a distinct newtype rather than a second `impl StoredRecord for
/// RawRecord`).
#[derive(Debug)]
pub struct RawWrite(pub RawRecord);

impl StoredRecord for RawWrite {
    fn kind(&self) -> RecordKind {
        self.0
            .0
            .get("kind")
            .and_then(|v| v.as_str())
            .and_then(|s| RecordKind::ALL.into_iter().find(|k| k.as_str() == s))
            .expect("RawWrite reaching StoredRecord::kind already passed validate_envelope_shape")
    }

    fn at(&self) -> DateTime<Utc> {
        raw_record_at(&self.0)
    }

    fn to_raw(&self) -> RawRecord {
        self.0.clone()
    }
}

/// The outcome of one [`Tier::write`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReceipt {
    pub kind: RecordKind,
    /// The tier-relative location the record was (or already was)
    /// stored at — a git-tier path, a pg-tier `(kind, id, digest)`
    /// composite key rendered as text (s21: `records_history` is
    /// append-only, so a version's own digest is part of its
    /// identity, exactly like a git-tier digest-suffixed path), or an
    /// r2-tier object key.
    pub location: String,
    /// The content digest (task 3.1's "digest-based idempotence"; see
    /// [`crate::partition::content_digest`]).
    pub digest: String,
    /// `true` when this write found the identical digest already
    /// present at the resolved location and performed no new write —
    /// the mechanism `Tier::age`'s re-run idempotence (tier-policy
    /// spec, tier-adapter-trait spec) and `R2Tier`'s duplicate-content
    /// aging writes rely on. `GitTier::write` never sets this: a
    /// git-tier duplicate-path write is a hard error instead (an
    /// operator/caller bug at fresh-authoring time, not a routine
    /// re-run — git-tier-layout-enforcement spec, "never silently
    /// overwriting").
    pub deduped: bool,
}

/// One `Tier::read` query: a kind (every tier resolution is per-kind,
/// tier-policy spec) and an optional `since` lower bound on `at`
/// (unified-query spec, "A tier-scoped query filters correctly").
#[derive(Debug, Clone)]
pub struct TierQuery {
    pub kind: RecordKind,
    pub since: Option<DateTime<Utc>>,
}

impl TierQuery {
    pub fn kind(kind: RecordKind) -> Self {
        Self { kind, since: None }
    }

    pub fn since(mut self, since: DateTime<Utc>) -> Self {
        self.since = Some(since);
        self
    }

    /// Whether `at` satisfies this query's `since` bound (or there is
    /// none) — the one predicate every tier's `read` and the unified
    /// merge (`crate::registry`) both apply, so "at or after `since`"
    /// can never drift between call sites.
    pub fn matches(&self, at: DateTime<Utc>) -> bool {
        self.since.is_none_or(|since| at >= since)
    }
}

/// `Tier::read`'s result: every record that validated (content AND, for
/// `GitTier`, layout), plus every violation encountered along the way —
/// the soft-skip-reader / fail-loud-twin duality collapsed into ONE
/// validator with two consumption modes (parity-harness audit §3.2):
/// a caller that only wants records ignores `violations`; `canon gate`
/// (S5) reports them.
#[derive(Debug, Clone, Default)]
pub struct TierReadResult {
    pub records: Vec<RawRecord>,
    pub violations: Vec<EvidenceViolation>,
}

/// One `records_history` row as the sqlite file stores it: the
/// key `(kind, id, digest)`, the body's `at` and the body itself.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredRow {
    pub kind: String,
    pub id: String,
    pub at: String,
    pub digest: String,
    pub body: serde_json::Value,
}

/// One row's move to another key (0.30 `canon migrate`): the key it has, the
/// key and body it gets. `at` never changes.
#[derive(Debug, Clone, PartialEq)]
pub struct RowRekey {
    pub from: (String, String, String),
    pub to: (String, String, String),
    pub body: serde_json::Value,
}

/// The outcome of one retention purge operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PurgeCount {
    /// Records matching the cutoff, including rows found during a dry run.
    pub matched: usize,
    /// Records actually deleted. This is zero for a dry run.
    pub deleted: usize,
}

/// The stable allowlist for canonical retention. Git history and authored
/// evidence are intentionally not represented here.
pub const PURGEABLE_KINDS: &[RecordKind] = &[RecordKind::Run, RecordKind::Trajectory];

pub fn is_purgeable_kind(kind: RecordKind) -> bool {
    PURGEABLE_KINDS.contains(&kind)
}

/// A record kind canon 0.39 retired. Rows of these kinds may still sit in a
/// store of an older canon, and `canon migrate` deletes them. This is a closed
/// list of names: it is not a [`RecordKind`] and never returns to the schema,
/// query, export, search or purge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RetiredKind {
    Session,
    Event,
}

impl RetiredKind {
    pub const ALL: [RetiredKind; 2] = [RetiredKind::Session, RetiredKind::Event];

    pub const fn as_str(self) -> &'static str {
        match self {
            RetiredKind::Session => "session",
            RetiredKind::Event => "event",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// The record kind canon 0.64 put `work_event` in the place of. What a repository
/// still holds of it is neither read nor deleted; `canon migrate` counts its rows.
pub const UNREAD_KIND: &str = "handoff";

/// Whether canon once had a record kind of this name and reads none of its records.
pub fn is_former_kind(name: &str) -> bool {
    name == UNREAD_KIND || RetiredKind::parse(name).is_some()
}

/// Every failure mode a store adapter can report: one shared enum so
/// `canon query`, `canon purge` and `canon gate` match on a single error type.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("layout violation: {0}")]
    Layout(#[from] EvidenceViolation),
    #[error(
        "{kind:?}: write to an already-occupied path {location:?} was rejected (append-only; corrections are new records, `canon migrate` is the sole exception)"
    )]
    DuplicatePath { kind: RecordKind, location: String },
    #[error(
        "`{location}` already holds different content under the same key (an 8-hex digest collision, or an edited file); a key is never overwritten and nothing of this write was kept"
    )]
    KeyConflict { location: String },
    #[error("purge kind `{kind}` is not allowed; allowed kinds: run, trajectory")]
    PurgeKindUnsupported { kind: String },
    #[error("partial purge: {matched} record(s) matched; at least {deleted} deleted before the {} store failed: {reason}; purge is non-transactional", store.as_str())]
    PurgePartial {
        store: crate::storage::Placement,
        matched: usize,
        deleted: usize,
        reason: String,
    },
    #[error("the {} store cannot be opened ({reason})", store.as_str())]
    StoreUnavailable {
        store: crate::storage::Placement,
        reason: String,
    },
    #[error("{}", progress_renamed_text(.0))]
    ProgressRenamed(crate::storage::ProgressDbRefusal),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// A directory of records that cannot be listed: the system's own error, with the directory it was refused on.
    #[error("failed to scan `{}`: {source}", path.display())]
    Scan {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("yaml: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("policy: {0}")]
    Policy(String),
    #[error("sql: {0}")]
    Sql(String),
}

/// What a refusal of the progress database's old name says: which names exist and what to do.
pub fn progress_renamed_text(refusal: &crate::storage::ProgressDbRefusal) -> String {
    use crate::storage::{LEGACY_PROGRESS_DB, PROGRESS_DB, ProgressDbState};
    match refusal.state {
        ProgressDbState::Both => format!(
            "both `{LEGACY_PROGRESS_DB}` and `{PROGRESS_DB}` exist; canon 0.51 reads only `{PROGRESS_DB}`"
        ),
        _ => format!(
            "the progress database is at `{LEGACY_PROGRESS_DB}`, its name before canon 0.51; canon reads only `{PROGRESS_DB}`, and `canon migrate` moves it"
        ),
    }
}

/// One storage trait, two conforming adapters (`GitTier`, `SqliteTier`).
pub trait Tier: Send + Sync {
    /// Which store this adapter is.
    fn placement(&self) -> crate::storage::Placement;

    /// Persist `record`. Every adapter round-trips a written record:
    /// `read`ing it back by identity right after a successful `write`
    /// returns an equal record.
    fn write(&self, record: &dyn StoredRecord) -> Result<WriteReceipt, StoreError>;

    /// Persist every record in `records`, in `records`' order. The provided
    /// default loops [`Self::write`]; an override's receipts MUST stay
    /// identical to what that loop would have produced (same
    /// `deduped`/`location`/`digest` per record, same order). The default
    /// loop is not a transaction: the first failing write short-circuits and
    /// the receipts already returned are durably persisted.
    fn write_batch(&self, records: &[&dyn StoredRecord]) -> Result<Vec<WriteReceipt>, StoreError> {
        records.iter().map(|r| self.write(*r)).collect()
    }

    /// Read every record of `query.kind` satisfying `query.since`,
    /// reporting (never panicking on) anything malformed or misfiled
    /// along the way.
    fn read(&self, query: &TierQuery) -> Result<TierReadResult, StoreError>;

    /// Delete (or count, in a dry run) every record for `kind` whose
    /// envelope `at` is older than `before`. Adapters MUST identify rows
    /// by their complete digest/key identity and MUST NOT follow symlinks.
    fn purge_before(
        &self,
        kind: RecordKind,
        before: DateTime<Utc>,
        dry_run: bool,
    ) -> Result<PurgeCount, StoreError>;

    /// The identity of every record `purge_before` would remove, sorted:
    /// a path or `(id, digest)` key, so a plan can tell a changed removal
    /// set from an unchanged one at equal count. Read-only; reads no more
    /// than the dry-run count already does.
    fn purge_keys(
        &self,
        kind: RecordKind,
        before: DateTime<Utc>,
    ) -> Result<Vec<String>, StoreError>;
}
