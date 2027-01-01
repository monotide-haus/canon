//! `canon query --kind <k> [--since <t>] [--plugin <id>] [--json]` (S2
//! task 4.1; s16 P3, tasks.md 3.3, adds `--plugin`): the CLI surface
//! over `canon_store::store::Store::query`, which reads the one store
//! the kind lives in (unified-query spec, design D4) — no cross-store
//! JOIN happens here or in the library it calls.
//!
//! `--plugin <id>` (s16, `plugin-overlay-projection` spec) is a
//! SEPARATE, ADDITIVE layer: [`run`] and the default formatter wrappers
//! remain the pre-s16 query surface, while the `*_with_sensitive`
//! variants carry the already-policy-validated authorization from
//! `main.rs::run_query`. [`run_with_plugin`] is a superset function
//! calling the identical query steps [`run`] does, plus
//! [`resolve_and_project`]'s own resolution; the overlay formatters
//! preserve the same default-redacted behavior. `main.rs::run_query`
//! reaches for the overlay formatters only when a projection actually
//! resolved (`PluginQueryOutcome::projections` non-empty), and otherwise
//! uses the core formatter path.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use canon_model::envelope::RecordKind;
use canon_model::evidence::RawRecord;
use canon_model::ids::{ChangeId, ProjectId, ScenarioId, TaskId};
use canon_model::records::Scenario;
use canon_plugin::manifest::snapshot::OverlayDecl;
use canon_plugin::{Diagnostic as PluginDiagnostic, project_overlay, resolve_plugin_snapshot};
use canon_store::fold_latest_by_key;
use canon_store::git_tier::GitTier;
use canon_store::storage::{Placement, placement};
use canon_store::tier::{StoreError, TierQuery};
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::json_out::Report;

use crate::cli_error::CliError;
use crate::context::resolve_canon_yaml;
use crate::paging::{self, Page, PageMeta};
use crate::stores::{self, StoreCliError};

#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error(transparent)]
    Open(#[from] StoreCliError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{}: {}", .0.subject, .0.detail)]
    Corrupt(canon_model::EvidenceViolation),
    /// Originals of old evidence that are not here; the answer would lack them.
    #[error("{0}")]
    Moved(String),
}

#[derive(Debug)]
pub struct QueryOutcome {
    pub kind: RecordKind,
    pub since: Option<DateTime<Utc>>,
    pub records: Vec<RawRecord>,
    pub violation_count: usize,
    /// s19 `query-scope-filters` (design D6): `Some((done, total))` for
    /// `--kind task` only, computed over `records` (i.e. AFTER any
    /// `--change`/`--status` filtering) — every other kind's
    /// `QueryOutcome` always carries `None`.
    pub rollup: Option<(usize, usize)>,
    /// Set by [`page_outcome`]: what the page says about the rest of the
    /// result. `None` leaves `records` and the output unbounded.
    pub page: Option<PageMeta>,
    /// 0.30 `record-links`: the references of the records this query returned that no committed source
    /// holds ([`crate::references`]); `None` for a kind whose references are not checked.
    pub references: Option<ReferenceCheck>,
}

/// What checking the references of a query's records found.
#[derive(Debug)]
pub enum ReferenceCheck {
    /// Every record was checked.
    Scanned(crate::references::QueryScan),
    /// The sources could not be read, so nothing was checked; why.
    Unchecked(String),
}

/// Check the references of `records` (of `kind`), when `kind` has any worth checking.
fn check_references(
    repo: &Path,
    kind: RecordKind,
    records: &[RawRecord],
) -> Option<ReferenceCheck> {
    if !crate::references::is_checked(kind) {
        return None;
    }
    let repo = crate::context::resolve_repo_root(repo);
    Some(match crate::references::Sources::load(&repo) {
        Ok(sources) => ReferenceCheck::Scanned(crate::references::QueryScan::of(
            &sources,
            kind,
            records,
            |raw| record_key(kind, raw),
        )),
        Err(error) => ReferenceCheck::Unchecked(error.to_string()),
    })
}

/// `--kind`'s `clap` value parser — `<k>` is a [`RecordKind`] spelled by
/// [`RecordKind::as_str`] (e.g. `work_event`, `strategy_item`, `evidence`): the
/// one name every surface uses, the record's own `kind` field, the ledger
/// directory and `canon.yaml`'s `routing`/`aging` keys (0.30).
pub fn parse_kind(s: &str) -> Result<RecordKind, RecordKindError> {
    RecordKind::ALL
        .into_iter()
        .find(|k| k.as_str() == s)
        .ok_or_else(|| RecordKindError::Unknown(s.to_string()))
}

/// `--kind` named no record kind.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RecordKindError {
    #[error("unknown record kind `{0}` (expected one of: {known})", known = RecordKind::ALL.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", "))]
    Unknown(String),
}

/// `--kind`'s clap parser: one of the record kinds, known to clap. The
/// removed `<kind>_record` spellings do not parse ([`crate::removed`]).
pub fn kind_parser() -> impl clap::builder::TypedValueParser<Value = RecordKind> {
    let visible = RecordKind::ALL
        .iter()
        .map(|k| clap::builder::PossibleValue::new(k.as_str()));
    crate::cli_error::closed_set(visible.collect::<Vec<_>>(), parse_kind)
}

/// `purge --kind`'s clap parser: the record kinds purge accepts ([`canon_store::tier::PURGEABLE_KINDS`]).
pub fn purge_kind_parser() -> impl clap::builder::TypedValueParser<Value = RecordKind> {
    let kinds = canon_store::tier::PURGEABLE_KINDS
        .iter()
        .map(|k| clap::builder::PossibleValue::new(k.as_str()));
    crate::cli_error::closed_set(kinds.collect::<Vec<_>>(), parse_purge_kind)
}

/// `purge --kind`'s value: a purgeable record kind.
pub fn parse_purge_kind(s: &str) -> Result<RecordKind, PurgeKindError> {
    canon_store::tier::PURGEABLE_KINDS
        .iter()
        .copied()
        .find(|k| k.as_str() == s)
        .ok_or_else(|| PurgeKindError::Unknown(s.to_string()))
}

/// `purge --kind` named no kind purge accepts.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PurgeKindError {
    #[error("purge kind `{0}` is not allowed; allowed kinds: run, trajectory")]
    Unknown(String),
}

/// `--change`'s `clap` value parser — grammar-level `ChangeId::parse`
/// only; KIND-gating (whether `--change` even applies to the queried
/// `--kind`) happens in [`validate_scope`], not here, so a malformed
/// grammar and an inapplicable kind produce two distinctly-worded
/// errors (design D5).
pub fn parse_change_id(s: &str) -> Result<ChangeId, canon_model::ids::JoinKeyError> {
    ChangeId::parse(s)
}

const TASK_STATUSES: [&str; 2] = ["open", "done"];
const CHANGE_STATUSES: [&str; 4] = ["proposed", "in_progress", "completed", "archived"];
/// s36 `subject-domain-loop`: the closed [`canon_model::SubjectStatus`]
/// vocabulary — `--status`'s valid domain for `--kind subject`, the
/// same snake_case wire strings the model serializes.
const SUBJECT_STATUSES: [&str; 6] = [
    "proposed",
    "specced",
    "building",
    "verifying",
    "shipped",
    "retired",
];

/// 0.42 `change-drop` + 0.58b F4: the closed [`canon_model::ChangeDecision`] vocabulary, `--status`'s domain for `--kind change_state`
/// (the record's `state` member).
const CHANGE_STATE_STATUSES: [&str; 4] = ["deferred", "dropped", "reopened", "approved"];
const SCENARIO_STATE_STATUSES: [&str; 2] = ["retired", "superseded"];

fn status_domain(kind: RecordKind) -> &'static [&'static str] {
    match kind {
        RecordKind::Task => &TASK_STATUSES,
        RecordKind::Change => &CHANGE_STATUSES,
        RecordKind::Subject => &SUBJECT_STATUSES,
        RecordKind::ChangeState => &CHANGE_STATE_STATUSES,
        RecordKind::ScenarioState => &SCENARIO_STATE_STATUSES,
        _ => &[],
    }
}

/// s19 `query-scope-filters` design D5, extended by s36
/// `subject-domain-loop`: `--change`/`--status`/`--domain` usage
/// faults — a flag on a `--kind` that does not support it, or a
/// `--status` value outside the QUERIED kind's own status domain.
#[derive(Debug, thiserror::Error)]
pub enum ScopeError {
    #[error("`{flag}` applies only to {supported} (got `--kind {}`)", .kind.as_str())]
    UnsupportedKind {
        flag: &'static str,
        supported: &'static str,
        kind: RecordKind,
    },
    #[error("`--status {value}` is not valid for `--kind {}` (expected one of: {})", .kind.as_str(), .valid.join(", "))]
    InvalidStatus {
        kind: RecordKind,
        value: String,
        valid: Vec<String>,
    },
}

impl ScopeError {
    /// The refusal `canon query` reports: the offending flag, and for a bad
    /// `--status` the values the queried kind accepts.
    pub fn to_cli_error(&self) -> CliError {
        match self {
            ScopeError::UnsupportedKind { flag, .. } => {
                crate::cli_error::refused("QUERY_ARGUMENT_INVALID", self.to_string())
                    .hint(atip::Hint::text(
                        "`canon schema query` lists the accepted filters and their values",
                    ))
                    .field(*flag)
            }
            // A change_state's states are a closed set of the kind (the brief's F4): a value outside it is a usage fault that lists the three.
            ScopeError::InvalidStatus {
                kind: kind @ (RecordKind::ChangeState | RecordKind::ScenarioState),
                valid,
                ..
            } => crate::cli_error::refused(
                "INPUT_INVALID",
                format!(
                    "`--status` for `--kind {}` is one of: {}",
                    kind.as_str(),
                    valid.join(", ")
                ),
            )
            .reason("INVALID_VALUE")
            .hint(atip::Hint::text(
                "`canon schema query` lists the accepted filters and their values",
            ))
            .field("/status")
            .expected(valid.iter().cloned()),
            ScopeError::InvalidStatus { valid, .. } => {
                crate::cli_error::refused("QUERY_ARGUMENT_INVALID", self.to_string())
                    .hint(atip::Hint::text(
                        "`canon schema query` lists the accepted filters and their values",
                    ))
                    .field("/status")
                    .expected(valid.iter().cloned())
            }
        }
    }
}

/// Validate `--change`/`--status`/`--domain` BEFORE any tier read
/// (task 3.2): per-flag kind-gating (design D5) first, then — only
/// once gating passes — `--status`'s value against the queried kind's
/// own domain (design D5, task 3.3). `--change` applies to
/// `change`/`task`/`change_state`/`review` (a change's plan or chore reviews); `--status` to `change`/`task`/`subject` (s36);
/// `--domain` to `subject` only (s36).
pub fn validate_scope(
    kind: RecordKind,
    change_id: Option<&ChangeId>,
    status: Option<&str>,
    domain: Option<&str>,
) -> Result<(), ScopeError> {
    if change_id.is_some()
        && !matches!(
            kind,
            RecordKind::Change | RecordKind::Task | RecordKind::ChangeState | RecordKind::Review
        )
    {
        return Err(ScopeError::UnsupportedKind {
            flag: "--change",
            supported: "`--kind change`/`--kind task`/`--kind change_state`/`--kind review`",
            kind,
        });
    }
    if status.is_some()
        && !matches!(
            kind,
            RecordKind::Change
                | RecordKind::Task
                | RecordKind::Subject
                | RecordKind::ChangeState
                | RecordKind::ScenarioState
        )
    {
        return Err(ScopeError::UnsupportedKind {
            flag: "--status",
            supported: "`--kind change`/`--kind task`/`--kind subject`/`--kind change_state`/`--kind scenario_state`",
            kind,
        });
    }
    if domain.is_some() && kind != RecordKind::Subject {
        return Err(ScopeError::UnsupportedKind {
            flag: "--domain",
            supported: "`--kind subject`",
            kind,
        });
    }
    if let Some(value) = status {
        let allowed = status_domain(kind);
        if !allowed.contains(&value) {
            return Err(ScopeError::InvalidStatus {
                kind,
                value: value.to_string(),
                valid: allowed
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect(),
            });
        }
    }
    Ok(())
}

fn record_change_id(raw: &RawRecord) -> Option<ChangeId> {
    raw.0
        .get("change_id")
        .and_then(Value::as_str)
        .and_then(|s| ChangeId::parse(s).ok())
}

fn record_task_id(raw: &RawRecord) -> Option<TaskId> {
    raw.0
        .get("task_id")
        .and_then(Value::as_str)
        .and_then(|s| TaskId::parse(s).ok())
}

/// `--change`'s per-record match (design D5/spec Requirement 2):
/// `Change` records by `change_id` equality, `Task` records by
/// `TaskId::change_id()`'s owning change — the SAME derivation
/// `canon-ingest`'s plan/verdict adapters already use, never a second
/// parsing of the task id string.
fn matches_change_id(kind: RecordKind, raw: &RawRecord, change_id: &ChangeId) -> bool {
    match kind {
        RecordKind::Change | RecordKind::ChangeState | RecordKind::Review => {
            record_change_id(raw).as_ref() == Some(change_id)
        }
        RecordKind::Task => record_task_id(raw).map(|t| t.change_id()).as_ref() == Some(change_id),
        _ => true,
    }
}

/// `--status <s>`'s per-record match: the record's `status` member, or for a `change_state` its `state` member.
fn matches_status(kind: RecordKind, raw: &RawRecord, status: &str) -> bool {
    let member = if matches!(kind, RecordKind::ChangeState | RecordKind::ScenarioState) {
        "state"
    } else {
        "status"
    };
    raw.0.get(member).and_then(Value::as_str) == Some(status)
}

/// `--domain <d>`'s per-record match (s36 `subject-domain-loop`):
/// `Subject` records by their own `domain` field equality. Only
/// `--kind subject` ever carries `--domain` ([`validate_scope`]), so
/// this is only reached for subject rows.
fn matches_domain(raw: &RawRecord, domain: &str) -> bool {
    raw.0.get("domain").and_then(Value::as_str) == Some(domain)
}

/// A `Task`'s natural key (its `task_id` string) decomposed into
/// `(owning change, dot-separated task number parsed as integers)`, so
/// `1.2` sorts before `1.10` (never a lexicographic string compare of
/// the whole id, which would order them the other way).
///
/// `pub(crate)` because s40 (`plan-vs-actual-diff`) orders plan-graph
/// EDGES — pairs of bare [`TaskId`]s, not whole records — by this same
/// key (`crate::dispatch::task_sort_key`). Extracted rather than
/// re-derived there so the two orderings can never drift into two
/// conventions for reading one id.
pub(crate) fn task_number_key(task_id: &str) -> (String, Vec<u64>) {
    let (change, number) = task_id.split_once('#').unwrap_or((task_id, ""));
    (
        change.to_string(),
        number.split('.').filter_map(|s| s.parse().ok()).collect(),
    )
}

/// `--kind change`/`--kind task`'s deterministic sort key (design D6):
/// `(change_id, task-number-segments)`, reusing the SAME natural key
/// [`canon_store::partition::resolve_partition`] already derives for
/// these two kinds (`format_human`'s own per-row call) — a `Task`'s
/// own decomposition is [`task_number_key`]'s.
fn scope_sort_key(kind: RecordKind, raw: &RawRecord) -> (String, Vec<u64>) {
    let natural_key =
        canon_store::partition::resolve_partition(kind, &raw.0).map_or_default(|p| p.natural_key);
    match kind {
        RecordKind::Task => task_number_key(&natural_key),
        _ => (natural_key, Vec::new()),
    }
}

/// The kinds kept in `.canon/progress.db` (`task`, `run`) hold every
/// retained historical version of a record, not one row per key — a raw
/// `Store::query` result for one of them is not safe to hand straight to
/// [`apply_scope`]/[`rollup_for`]. Folds via the SAME shared
/// `fold_latest_by_key` every other multi-version reader already applies
/// (`canon-gate::ledger::latest_verdicts`, `canon-report::divergence`),
/// keyed by the SAME natural key [`scope_sort_key`]/[`format_human`]
/// already derive (`canon_store::partition::resolve_partition`), winner =
/// greatest `(at, envelope.schema, content_digest)`. A no-op for every
/// ledger kind (returned untouched) and for a corpus with no supersession
/// (row-count parity). Derived from [`canon_store::storage::placement`], so a
/// kind placed in the progress db is folded here with no list to keep in step.
fn fold_progress_kind<R: Borrow<RawRecord>>(kind: RecordKind, records: Vec<R>) -> Vec<R> {
    if placement(kind) != Placement::Progress {
        return records;
    }
    fold_latest_by_natural_key(kind, records)
}

/// The current records of `kind` among `records`, every version a store holds: what `canon query` shows
/// without `--history`, in the same fold (`canon search` indexes exactly these).
pub(crate) fn current_of<R: Borrow<RawRecord>>(kind: RecordKind, records: Vec<R>) -> Vec<R> {
    fold_rewritten_kind(kind, fold_progress_kind(kind, records))
}

/// The ledger kinds that are nonetheless RE-WRITTEN — each append
/// is a genuine new ledger record at a new path
/// (`canon_store::partition` module doc), so a bare
/// `Store::query` returns EVERY historical version and this
/// folds them to one current row per natural key. A no-op for every
/// other kind.
///
/// - `subject` (s36 `subject-domain-loop`): `canon subjects adopt` /
///   `canon subjects move` append links / flip state at a bumped
///   envelope `at`.
/// - `finding` (s46): `canon findings close` appends the disposition
///   TRANSITION of an already-committed finding — the second version
///   is the whole point, since a finding is raised `open` and closed
///   later, and this fold is what makes the pair read as ONE finding
///   in its CURRENT state. Unlike `subject`, `finding` is additionally
///   `NaturalKeyRule::Unique` at `canon_gate::promote`, which admits
///   the second version ONLY when it is a transition — so the versions
///   this fold collapses are always the same finding, never two.
/// - `scenario` (s47): `canon inventory sync` re-materializes the index
///   record for every scanned scenario, so editing one `.feature` line
///   and re-syncing leaves BOTH generations on disk. `canon_gate::
///   spec_coverage` has folded them since s44 — it must, or it would
///   judge one scenario twice and judge the STALE copy — but `canon
///   query --kind scenario` did not, and reported this repo's 24
///   scenarios as 38. That divergence between what the gate evaluates
///   and what the operator can read is the bug, not the row count. For
///   the same reason a scenario whose CURRENT generation is a tombstone
///   (`removed: true`, written by `canon inventory sync` once no feature
///   file declares it) is dropped after the fold, as the gate drops it.
/// - `change` (0.18 D4): `canon subjects adopt` / `canon changes create`
///   append a version that adds a subject to `subject_ids`, and a plan
///   re-import appends another, so a change adopted by two subjects
///   would otherwise read as one row per version. Folded, it reads as
///   its one current version listing every subject, as the gate reads it.
/// - `change_state` (0.42): each `canon changes defer|drop|reopen` appends a
///   version for the change (natural key: the change id); the latest is the
///   change's current state and the earlier ones are `--history`.
/// - `scenario_state` (0.84): `canon scenarios amend` appends a correction
///   version for the scenario (natural key: `{project_id}_{scenario_id}`);
///   the latest is the scenario's current state and earlier versions are `--history`.
///
/// KIND-gated for [`fold_progress_kind`]'s stated reason, and by the
/// same trade-off: a kind that gains a re-writing verb must be added
/// here or its `canon query` result regresses to N-independent-versions.
///
/// `review` is deliberately ABSENT and is not an oversight: the pin is not
/// in its name (0.30 R2), so two attestations of one scenario at two
/// commits are two records under one key prefix, told apart by digest —
/// both are history to read, not versions of one. Folding by key would
/// silently drop every attestation but the newest.
fn fold_rewritten_kind<R: Borrow<RawRecord>>(kind: RecordKind, records: Vec<R>) -> Vec<R> {
    if !matches!(
        kind,
        RecordKind::Subject
            | RecordKind::Finding
            | RecordKind::Scenario
            | RecordKind::Change
            | RecordKind::ChangeState
            | RecordKind::ScenarioState
    ) {
        return records;
    }
    let folded = fold_latest_by_natural_key(kind, records);
    if kind != RecordKind::Scenario {
        return folded;
    }
    folded
        .into_iter()
        .filter(|record| record.borrow().0.get("removed").and_then(Value::as_bool) != Some(true))
        .collect()
}

/// The shared fold-to-latest-per-natural-key body (design D11/s21 D3,
/// `s38-evidence-bearing-memory`): winner per natural key
/// ([`canon_store::partition::resolve_partition`]) is the greatest
/// `(at, envelope.schema, content_digest)` triple, via the SAME
/// [`fold_latest_by_key`] `canon-gate::ledger` and `canon-report`
/// already use. Called by both [`fold_progress_kind`] (the kinds kept in
/// `.canon/progress.db`) and [`fold_rewritten_kind`] (ledger kinds that are
/// re-written), so the two can never drift in fold rule.
///
/// This is the reader where the `schema` rung EARNS its place: a plan
/// `Task`'s `at` is `file_modified_at(<source doc>)` (s20 D7,
/// byte-stable so an unchanged plan re-imports idempotently), so a canon
/// PARSER change — which does not touch the source document's mtime —
/// leaves the stale and fresh record for one `task_id` tied on `at`.
/// Before the `schema` rung, the lexicographic digest decided that tie,
/// which meant `canon query --kind task` surfaced a newly-parsed field
/// on an ARBITRARY SUBSET of rows from one file, with no diagnostic.
fn fold_latest_by_natural_key<R: Borrow<RawRecord>>(kind: RecordKind, records: Vec<R>) -> Vec<R> {
    struct Candidate<R> {
        key: String,
        at: DateTime<Utc>,
        schema: u32,
        digest: String,
        record: R,
    }
    let candidates = records.into_iter().map(|record| {
        let raw: &RawRecord = record.borrow();
        let key = canon_store::partition::resolve_partition(kind, &raw.0)
            .map_or_default(|p| p.natural_key);
        let at = canon_store::tier::raw_record_at(raw);
        let schema = canon_store::tier::raw_record_schema(raw);
        let digest = canon_store::partition::content_digest(&raw.0);
        Candidate {
            key,
            at,
            schema,
            digest,
            record,
        }
    });
    fold_latest_by_key(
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

/// Whether 0.29 returned `kind`'s latest-only records in natural-key order (the kinds it folded, whose
/// fold is a key-ordered map) rather than in `at` order.
fn is_key_ordered(kind: RecordKind) -> bool {
    matches!(
        kind,
        RecordKind::Task
            | RecordKind::Run
            | RecordKind::Subject
            | RecordKind::Finding
            | RecordKind::ChangeState
            | RecordKind::Scenario
            | RecordKind::Change
    )
}

/// 0.29's joined-key string for a record: components as written, integers zero-padded to ten digits,
/// joined by `_` (for ordering only; never a name).
fn legacy_sort_key(components: &[canon_model::layout::Component]) -> String {
    use canon_model::layout::Component;
    components
        .iter()
        .map(|c| match c {
            Component::Int(n) => format!("{n:010}"),
            other => other.value(),
        })
        .collect::<Vec<_>>()
        .join("_")
}

/// The order `canon query` shows latest-only records in, as 0.29 did: the kinds it folded by their joined
/// key, every other kind by `at`; ties fall to `at`, the typed components and the body digest.
fn latest_order(
    kind: RecordKind,
    raw: &RawRecord,
) -> (
    String,
    DateTime<Utc>,
    Vec<canon_model::layout::Component>,
    String,
) {
    let (at, components, digest) = canon_store::partition::record_order(kind, raw);
    let key = if is_key_ordered(kind) {
        legacy_sort_key(&components)
    } else {
        String::new()
    };
    (key, at, components, digest)
}

/// Post-merge scope application (design D5/D6, tasks 3.4/3.6;
/// `--domain` added by s36): filters `records` by
/// `change_id`/`status`/`domain` when given, then — for `--kind
/// change`/`--kind task` UNCONDITIONALLY, filtered or not — sorts
/// ascending by [`scope_sort_key`]. Every other kind's records pass
/// through completely untouched (order and all), preserving
/// `Store::query`'s native `at`-merge order (design D6).
fn apply_scope(
    kind: RecordKind,
    records: Vec<RawRecord>,
    change_id: Option<&ChangeId>,
    status: Option<&str>,
    domain: Option<&str>,
) -> Vec<RawRecord> {
    let mut records: Vec<RawRecord> = records
        .into_iter()
        .filter(|r| change_id.is_none_or(|c| matches_change_id(kind, r, c)))
        .filter(|r| status.is_none_or(|s| matches_status(kind, r, s)))
        .filter(|r| domain.is_none_or(|d| matches_domain(r, d)))
        .collect();
    if matches!(kind, RecordKind::Change | RecordKind::Task) {
        records.sort_by_key(|r| scope_sort_key(kind, r));
    }
    records
}

/// `--kind task`'s `done`/`total` rollup (design D6, task 3.5), computed
/// over the (possibly `--change`/`--status`-filtered) result set —
/// `None` for every other kind.
fn rollup_for(kind: RecordKind, records: &[RawRecord]) -> Option<(usize, usize)> {
    if kind != RecordKind::Task {
        return None;
    }
    let done = records
        .iter()
        .filter(|r| matches_status(kind, r, "done"))
        .count();
    Some((done, records.len()))
}

/// The refusal of a history whose originals are not all here ([`QueryError::Moved`]).
pub(crate) fn originals_missing(missing: &str) -> CliError {
    crate::cli_error::failed("UPSTREAM_UNAVAILABLE", missing).hint(atip::Hint::text(
        crate::served::or(
            "ask the canon server these records come from; without `--history` the query answers from the records here",
            "run the same query again later; without `--history` it answers from the records in force",
        ),
    ))
}

/// `history`: every version of the kind, the ledger's and the archive's
/// ([`canon_store::git_tier::GitTier::read_history`]), unfolded, oldest
/// first. Without it, the current records only: the ledger holds one
/// version per key, so this is the working set the gate reads.
pub fn run(
    repo: &Path,
    kind: RecordKind,
    since: Option<DateTime<Utc>>,
    change_id: Option<&ChangeId>,
    status: Option<&str>,
    domain: Option<&str>,
    history: bool,
) -> Result<QueryOutcome, QueryError> {
    let canon_yaml_path = resolve_canon_yaml(repo);
    let registry = stores::open_store_for_read(&canon_yaml_path)?;
    let archive = if history && canon_store::archive::is_archived_kind(kind) {
        registry.ledger().archive_tier()
    } else {
        None
    };

    let mut query = TierQuery::kind(kind);
    if let Some(since) = since {
        query = query.since(since);
    }

    let mut result = registry.query(&query)?;
    if let Some(archive) = archive {
        if kind == RecordKind::Evidence {
            let archived = archive.read_whole_evidence(since)?;
            result.records.extend(archived.records);
            result.violations.extend(archived.violations);
            crate::moved_evidence::add(archived.moved, &mut result.records)
                .map_err(QueryError::Moved)?;
        } else {
            let archived = canon_store::tier::Tier::read(&archive, &query)?;
            result.records.extend(archived.records);
            result.violations.extend(archived.violations);
        }
        canon_store::partition::sort_records(kind, &mut result.records);
    }
    if let Some(corrupt) = result
        .violations
        .iter()
        .find(|v| v.class == canon_model::FailureClass::RecordMalformed)
    {
        return Err(QueryError::Corrupt(corrupt.clone()));
    }
    let violation_count = result.violations.len();
    let records = if history {
        result.records
    } else {
        let mut latest = fold_rewritten_kind(kind, fold_progress_kind(kind, result.records));
        latest.sort_by_cached_key(|raw| latest_order(kind, raw));
        latest
    };
    let records = apply_scope(kind, records, change_id, status, domain);
    let rollup = rollup_for(kind, &records);
    let references = check_references(repo, kind, &records);
    Ok(QueryOutcome {
        kind,
        since,
        records,
        violation_count,
        rollup,
        page: None,
        references,
    })
}

/// The top-level members of every kind's record (`--kind` aside), each with the kinds that carry it: what `QueryRecord`
/// declares and `--fields` may name. A kind's own members come from its record schema (`canon context --json`'s
/// `kinds.<kind>`); a change's `--json` record adds `subject_ids` and a `--plugin` run adds `overlay`.
pub fn all_record_members() -> BTreeMap<String, Vec<&'static str>> {
    let mut members: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for kind in RecordKind::ALL {
        for member in kind_members(kind, false) {
            members.entry(member).or_default().push(kind.as_str());
        }
    }
    members.entry("overlay".to_string()).or_default();
    members
}

/// The top-level members a record of `kind` can carry.
fn kind_members(kind: RecordKind, plugin: bool) -> BTreeSet<String> {
    let registry = canon_policy::SchemaRegistry::load();
    let mut members: BTreeSet<String> = registry
        .get(kind)
        .and_then(|schema| {
            schema
                .as_value()
                .get("properties")
                .and_then(Value::as_object)
                .map(|props| props.keys().cloned().collect())
        })
        .unwrap_or_default();
    if kind == RecordKind::Change {
        members.insert("subject_ids".to_string());
    }
    if plugin {
        members.insert("overlay".to_string());
    }
    members
}

/// The key a cursor names a record by: `at`, id and content digest, the
/// same three the human table shows.
fn record_key(kind: RecordKind, raw: &RawRecord) -> String {
    let id =
        canon_store::partition::resolve_partition(kind, &raw.0).map_or_default(|p| p.natural_key);
    format!(
        "{}|{id}|{}",
        canon_store::tier::raw_record_at(raw).to_rfc3339(),
        canon_store::partition::content_digest(&raw.0)
    )
}

/// Applies `--limit`/`--cursor`/`--all` and `--fields` to a finished query:
/// `outcome.records` becomes the requested page, in the order the query
/// returned them, and `page` records what remains. `--fields` is checked
/// before anything is cut, so a typo fails on the first call, not the last.
/// A path the declaration holds but this `--kind` has no member for selects nothing: the records simply lack it.
pub fn page_outcome(
    mut outcome: QueryOutcome,
    page: &Page,
    fields: Option<&str>,
    plugin: bool,
) -> Result<QueryOutcome, CliError> {
    let kind = outcome.kind;
    let own: Vec<String> = kind_members(kind, plugin).into_iter().collect();
    crate::fields::select(
        "query",
        fields,
        Some(&format!(
            "`--kind {}` records carry: {}",
            kind.as_str(),
            own.join(", ")
        )),
    )?;
    let (records, meta) = paging::paginate(
        "query",
        std::mem::take(&mut outcome.records),
        |raw| record_key(kind, raw),
        page,
    )?;
    outcome.records = records;
    outcome.page = Some(meta);
    Ok(outcome)
}

/// Default human-table report: a header line (`--kind`, `--since`,
/// record count) plus one row per merged record — natural key (via
/// [`canon_store::partition::resolve_partition`]) and content digest,
/// ordered by `at` exactly as [`Store::query`] returns them.
pub fn format_human(outcome: &QueryOutcome) -> String {
    format_human_with_sensitive(outcome, false)
}

/// Human output is intentionally a metadata table: ids and digests, never record bodies.
pub fn format_human_with_sensitive(outcome: &QueryOutcome, _include_sensitive: bool) -> String {
    let since_desc = outcome
        .since
        .map_or_else(|| "none".to_string(), |s| s.to_rfc3339());
    let mut out = format!(
        "canon query --kind {} --since {}: {} record(s)",
        outcome.kind.as_str(),
        since_desc,
        outcome.records.len()
    );
    if outcome.violation_count > 0 {
        out.push_str(&format!(
            "  ({} violation(s) reported, excluded)",
            outcome.violation_count
        ));
    }
    out.push('\n');
    match &outcome.references {
        Some(ReferenceCheck::Scanned(scan)) => {
            if let Some(kinds) = scan.summary.describe() {
                out.push_str(&format!(
                    "{} reference(s) to a source nothing committed holds ({kinds})\n",
                    scan.summary.count
                ));
            }
            if let Some(settled) = &scan.summary.settled {
                out.push_str(&format!(
                    "{} settled reference(s) to a lost source ({})\n",
                    settled.count,
                    settled.describe()
                ));
            }
        }
        Some(ReferenceCheck::Unchecked(reason)) => {
            out.push_str(&format!("references not checked: {reason}\n"));
        }
        None => {}
    }
    if let Some((done, total)) = outcome.rollup {
        out.push_str(&format!("{done}/{total} done\n"));
    }

    if outcome.records.is_empty() {
        return out;
    }

    out.push_str("\nAT                             ID                              DIGEST\n");
    for raw in &outcome.records {
        let at = canon_store::tier::raw_record_at(raw);
        let id = canon_store::partition::resolve_partition(outcome.kind, &raw.0)
            .map_or_else(|_| "-".to_string(), |p| p.natural_key);
        let digest = canon_store::partition::content_digest(&raw.0);
        // Shortened before the column is padded to its width.
        let id = crate::short::text(&id);
        out.push_str(&format!("{:<30} {:<30} {}", at.to_rfc3339(), id, digest));
        if let Some(ReferenceCheck::Scanned(scan)) = &outcome.references {
            for reference in scan
                .by_record
                .get(&record_key(outcome.kind, raw))
                .into_iter()
                .flatten()
            {
                out.push_str(&format!(
                    "  <- {} `{}` ({}) has no committed source",
                    reference.target, reference.id, reference.field
                ));
            }
        }
        out.push('\n');
    }
    finish_human(out, outcome)
}

fn query_record(kind: RecordKind, raw: &RawRecord) -> Value {
    match kind {
        RecordKind::Change => change_record(raw),
        _ => raw.0.clone(),
    }
}

/// A change as `--json` shows it (0.18 D4): a version written before
/// 0.18 carries one `subject_id`, shown as the one-element `subject_ids`
/// the model reads it as, so every version names its subjects the same
/// way. Presentation only: the stored record is never modified.
fn change_record(raw: &RawRecord) -> Value {
    let mut record = raw.0.clone();
    if let Some(object) = record.as_object_mut()
        && let Some(old) = object.remove("subject_id")
        && !old.is_null()
        && !object.contains_key("subject_ids")
    {
        object.insert("subject_ids".to_string(), Value::Array(vec![old]));
    }
    record
}

/// `canon query --json`'s report (`QueryReport`): the page state travels in
/// `meta` ([`QueryOutcome::page`]), not here.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryReport {
    pub kind: &'static str,
    pub since: Option<String>,
    /// The records in this answer: report content, not paging state (`meta.page` is the paging).
    pub count: usize,
    /// Records the tiers reported as violations and the query left out.
    pub violations: usize,
    /// The resolved plugin id (`--plugin`) when its overlays were projected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// The overlay identities actually projected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overlays: Option<Vec<String>>,
    pub records: Vec<QueryRecord>,
    /// `--kind finding|evidence|subject|change_state` (0.30, 0.42): the references to a source nothing committed holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dangling: Option<QueryDangling>,
    /// `--kind task`: tasks done of tasks listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rollup: Option<QueryRollup>,
}

/// The unresolved references of a query (0.30 `record-links`): the count and the count per kind of reference
/// cover every record the query found, `references` the records of this page.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QueryDangling {
    pub count: usize,
    /// `<record kind>.<field>` to its count.
    pub by_reference: BTreeMap<String, usize>,
    pub references: Vec<DanglingRecord>,
    /// Historical references whose scenarios were intentionally retired or superseded (omitted when zero).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retired: Option<crate::references::RetiredSummary>,
    /// Missing references a settlement covers (0.62): not part of `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<QuerySettled>,
    /// Why nothing was checked, when the sources could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unchecked: Option<String>,
}

/// The settled references of a query (0.62): the counts cover every record the query found, `references` this page.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuerySettled {
    pub count: usize,
    pub by_reference: BTreeMap<String, usize>,
    pub references: Vec<SettledRecord>,
}

/// One record's settled reference.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SettledRecord {
    /// The record's id, as the query's ID column shows it.
    pub record: String,
    #[serde(flatten)]
    pub settled: crate::references::Settled,
}

/// One record's unresolved reference.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DanglingRecord {
    /// The record's id, as the query's ID column shows it.
    pub record: String,
    pub field: &'static str,
    /// The kind of thing the field names: `change`, `review`, `task` or `scenario`.
    pub target: &'static str,
    pub id: String,
}

fn dangling_of(outcome: &QueryOutcome, check: &ReferenceCheck) -> QueryDangling {
    match check {
        ReferenceCheck::Scanned(scan) => {
            let references = outcome
                .records
                .iter()
                .filter_map(|raw| {
                    let unresolved = scan.by_record.get(&record_key(outcome.kind, raw))?;
                    let record = canon_store::partition::resolve_partition(outcome.kind, &raw.0)
                        .map_or_default(|p| p.natural_key);
                    Some(unresolved.iter().map(move |reference| DanglingRecord {
                        record: record.clone(),
                        field: reference.field,
                        target: reference.target,
                        id: reference.id.clone(),
                    }))
                })
                .flatten()
                .collect();
            let settled = scan.summary.settled.as_ref().map(|summary| QuerySettled {
                count: summary.count,
                by_reference: summary.by_reference.clone(),
                references: outcome
                    .records
                    .iter()
                    .filter_map(|raw| {
                        let settled = scan.settled_by_record.get(&record_key(outcome.kind, raw))?;
                        let record =
                            canon_store::partition::resolve_partition(outcome.kind, &raw.0)
                                .map_or_default(|p| p.natural_key);
                        Some(settled.iter().map(move |reference| SettledRecord {
                            record: record.clone(),
                            settled: reference.clone(),
                        }))
                    })
                    .flatten()
                    .collect(),
            });
            QueryDangling {
                settled,
                count: scan.summary.count,
                by_reference: scan.summary.by_reference.clone(),
                references,
                retired: scan.summary.retired.clone(),
                unchecked: None,
            }
        }
        ReferenceCheck::Unchecked(reason) => QueryDangling {
            settled: None,
            count: 0,
            by_reference: BTreeMap::new(),
            references: Vec::new(),
            retired: None,
            unchecked: Some(reason.clone()),
        },
    }
}

impl Report for QueryReport {
    /// 1.1 (0.62): the optional `dangling.settled`.
    const SCHEMA_VERSION: &'static str = "1.1";
}

#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
pub struct QueryRollup {
    pub done: usize,
    pub total: usize,
}

/// No record kind carries a redacted body (the `event` kind, the one that did, is
/// gone), so `--include-sensitive` changes nothing here; the flag stays accepted
/// and validated against policy.
pub fn report(outcome: &QueryOutcome, _include_sensitive: bool) -> QueryReport {
    let records = outcome
        .records
        .iter()
        .map(|r| QueryRecord(query_record(outcome.kind, r)))
        .collect();
    base_report(outcome, records)
}

fn base_report(outcome: &QueryOutcome, records: Vec<QueryRecord>) -> QueryReport {
    QueryReport {
        kind: outcome.kind.as_str(),
        since: outcome.since.map(|s| s.to_rfc3339()),
        count: outcome.records.len(),
        violations: outcome.violation_count,
        plugin: None,
        overlays: None,
        records,
        dangling: outcome
            .references
            .as_ref()
            .map(|check| dangling_of(outcome, check)),
        rollup: outcome
            .rollup
            .map(|(done, total)| QueryRollup { done, total }),
    }
}

/// One record of `--json`, as the ledger holds it (a
/// change's `subject_ids`, a `--plugin` overlay): its members are its kind's own, in the kind's own snake_case. The
/// schema lists every member any kind's record schema declares, so `--fields` can name them.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(transparent)]
pub struct QueryRecord(pub Value);

impl schemars::JsonSchema for QueryRecord {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "QueryRecord".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let members: BTreeMap<String, Value> = all_record_members()
            .into_iter()
            .map(|(name, kinds)| {
                let description = if name == "overlay" {
                    "with --plugin, the plugin's projected members of the record".to_string()
                } else {
                    format!("a member of the records of: {}", kinds.join(", "))
                };
                (name, serde_json::json!({ "description": description }))
            })
            .collect();
        schemars::json_schema!({
            "type": "object",
            "description": "A ledger record of the kind `--kind` names, verbatim: it keeps its own snake_case members (`crates/canon-model/schemas/<kind>.schema.json`), minus anything redacted. `properties` lists the members of every kind; a record has the ones its kind declares",
            "properties": members
        })
    }
}

/// The human tail both formatters share: the next-cursor line when more
/// records remain.
fn finish_human(mut out: String, outcome: &QueryOutcome) -> String {
    if let Some(line) = outcome.page.as_ref().and_then(PageMeta::human_line) {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// One resolved overlay's projected view (task 3.3): the `<namespace>.
/// <kind>` identity it came from, plus [`project_overlay`]'s own
/// folded output.
#[derive(Debug)]
pub struct OverlayProjection {
    pub identity: String,
    pub projected: BTreeMap<(ProjectId, ScenarioId), serde_json::Map<String, Value>>,
}

/// `--plugin <id>`'s full resolution result (task 3.3, design.md D3,
/// `plugin-overlay-projection` spec's fail-soft requirement):
/// `projections` is EMPTY whenever the named plugin has no installed
/// manifest, the plugin declares no overlay at all, OR (parent-agent
/// steer, `--kind`/`--plugin` `core_kind` mismatch pin) the plugin's
/// overlay(s) all declare a DIFFERENT `core_kind` than the queried
/// `--kind` — every one of these degrades to the unmodified core view,
/// never a panic, never a process error. `diagnostics` is
/// human-readable text, always safe to print on stderr, carrying every
/// reason along the way (resolution diagnostics, the `core_kind`
/// mismatch message, or a per-record [`project_overlay`] skip) —
/// non-empty whenever `projections` is empty, and possibly non-empty
/// even when `projections` isn't (a malformed sibling overlay record
/// is still worth reporting).
#[derive(Debug, Default)]
pub struct PluginQueryOutcome {
    pub projections: Vec<OverlayProjection>,
    pub diagnostics: Vec<String>,
}

fn format_plugin_diag(d: &PluginDiagnostic) -> String {
    format!("[{}] {}: {}", d.code, d.subject, d.message)
}

/// Resolve `plugin_id`'s overlay declaration(s) for `kind` under
/// `project_dir` and project them onto `core` (task 3.3): fail-soft at
/// every step (spec.md "Projection is fail-soft when a plugin or an
/// overlay record is absent"). An unresolved plugin, a plugin
/// declaring no overlay at all, or — the exact scenario a
/// `--kind`/`--plugin` mismatch produces — every resolved overlay's
/// OWN `core_kind` disagreeing with `kind`, all degrade to an EMPTY
/// `projections` list plus an explanatory diagnostic; this function
/// NEVER deserializes `core` as `Scenario`, and NEVER scans a single
/// overlay record, unless at least one resolved overlay's `core_kind`
/// actually equals `kind.as_str()` — so a mismatched `--kind` never
/// even reaches [`project_overlay`], and the core view is guaranteed
/// untouched.
fn resolve_and_project(
    project_dir: &Path,
    git: &GitTier,
    kind: RecordKind,
    plugin_id: &str,
    core: &[RawRecord],
) -> PluginQueryOutcome {
    let mut diagnostics = Vec::new();
    let (snapshot, resolve_diags) = resolve_plugin_snapshot(project_dir);
    diagnostics.extend(resolve_diags.iter().map(format_plugin_diag));

    let Some(resolved) = snapshot.plugins.get(plugin_id) else {
        diagnostics.push(format!("plugin `{plugin_id}` has no installed manifest under `.canon/plugins/` -- unmodified core view"));
        return PluginQueryOutcome {
            projections: Vec::new(),
            diagnostics,
        };
    };

    // Select overlays this plugin OWNS (by identity), never every overlay
    // sharing its namespace -- two installed plugins may share a namespace
    // with different kinds, and `--plugin a` must never scan/project `b`'s
    // records (ReviewS16P3 F2).
    let mut owned_overlays: Vec<&OverlayDecl> = resolved
        .overlays
        .iter()
        .filter_map(|id| snapshot.overlays.get(id))
        .collect();
    owned_overlays.sort_by(|a, b| a.identity.cmp(&b.identity));

    if owned_overlays.is_empty() {
        diagnostics.push(format!(
            "plugin `{plugin_id}` declares no overlay -- unmodified core view"
        ));
        return PluginQueryOutcome {
            projections: Vec::new(),
            diagnostics,
        };
    }

    let matching: Vec<&OverlayDecl> = owned_overlays
        .iter()
        .filter(|d| d.core_kind == kind.as_str())
        .copied()
        .collect();
    if matching.is_empty() {
        let declared = owned_overlays[0].core_kind.clone();
        diagnostics.push(format!(
            "plugin `{plugin_id}` overlays core_kind=`{declared}`, not `{}`; no projection applied",
            kind.as_str()
        ));
        return PluginQueryOutcome {
            projections: Vec::new(),
            diagnostics,
        };
    }

    let scenarios: Vec<Scenario> = core
        .iter()
        .filter_map(|raw| match serde_json::from_value::<Scenario>(raw.0.clone()) {
            Ok(s) => Some(s),
            Err(e) => {
                diagnostics.push(format!("a queried record failed to deserialize as Scenario, excluded from projection: {e}"));
                None
            }
        })
        .collect();

    let mut projections = Vec::new();
    for decl in matching {
        let (overlay_raw, scan_violations) = match git.scan_namespaced_kind(&decl.identity) {
            Ok((records, violations)) => (
                records.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
                violations,
            ),
            Err(e) => {
                diagnostics.push(format!(
                    "scanning overlay records for `{}`: {e}",
                    decl.identity
                ));
                (Vec::new(), Vec::new())
            }
        };
        diagnostics.extend(
            scan_violations
                .iter()
                .map(|v| format!("overlay scan violation ({}): {v}", decl.identity)),
        );

        let (projected, project_diags) = project_overlay(&scenarios, &overlay_raw, decl);
        diagnostics.extend(project_diags.iter().map(format_plugin_diag));
        // Only a projection that actually produced rows carries the plugin
        // framing forward; an empty projected map (scan error,
        // zero overlay records, or all malformed) degrades to the unmodified
        // core view the diagnostics above promise (ReviewS16P3 F1) -- the
        // per-record no-overlay case is unaffected (its projected map is
        // non-empty for the keys that DID match).
        if !projected.is_empty() {
            projections.push(OverlayProjection {
                identity: decl.identity.clone(),
                projected,
            });
        }
    }

    PluginQueryOutcome {
        projections,
        diagnostics,
    }
}

/// `--plugin <id>`'s `(project_id, scenario_id)` key, extracted from a
/// queried [`RawRecord`]'s own JSON body — `None` for a record that
/// isn't a well-formed `Scenario` shape.
fn scenario_key(raw: &RawRecord) -> Option<(ProjectId, ScenarioId)> {
    let obj = raw.0.as_object()?;
    let project_id = obj
        .get("project_id")
        .and_then(Value::as_str)
        .and_then(|s| ProjectId::parse(s).ok())?;
    let scenario_id = obj
        .get("scenario_id")
        .and_then(Value::as_str)
        .and_then(|s| ScenarioId::parse(s).ok())?;
    Some((project_id, scenario_id))
}

/// `--plugin <id>` variant of [`run`] (task 3.3): the identical
/// `stores::open_store_for_read`/`Store::query` steps
/// [`run`] itself performs, PLUS
/// `--plugin <id>`'s resolved projection layered on
/// top. [`run`] is left completely untouched (never calls this
/// function, never shares a body with it) — task 3.4's byte-identical
/// hard test pins [`run`]'s own behavior, so this function duplicates
/// rather than refactors [`run`]'s few query-construction lines,
/// eliminating any risk of the two silently drifting into each other.
pub fn run_with_plugin(
    repo: &Path,
    kind: RecordKind,
    since: Option<DateTime<Utc>>,
    plugin_id: &str,
    change_id: Option<&ChangeId>,
    status: Option<&str>,
    domain: Option<&str>,
) -> Result<(QueryOutcome, PluginQueryOutcome), QueryError> {
    let canon_yaml_path = resolve_canon_yaml(repo);
    let registry = stores::open_store_for_read(&canon_yaml_path)?;
    let project_dir = stores::project_dir(&canon_yaml_path).to_path_buf();

    let mut query = TierQuery::kind(kind);
    if let Some(since) = since {
        query = query.since(since);
    }

    let result = registry.query(&query)?;
    if let Some(corrupt) = result
        .violations
        .iter()
        .find(|v| v.class == canon_model::FailureClass::RecordMalformed)
    {
        return Err(QueryError::Corrupt(corrupt.clone()));
    }
    let violation_count = result.violations.len();
    let records = fold_progress_kind(kind, result.records);
    let records = fold_rewritten_kind(kind, records);
    let records = apply_scope(kind, records, change_id, status, domain);
    let rollup = rollup_for(kind, &records);
    let references = check_references(repo, kind, &records);
    let outcome = QueryOutcome {
        kind,
        since,
        records,
        violation_count,
        rollup,
        page: None,
        references,
    };

    let plugin_outcome = resolve_and_project(
        &project_dir,
        registry.ledger(),
        kind,
        plugin_id,
        &outcome.records,
    );

    Ok((outcome, plugin_outcome))
}

/// `--json`, `--plugin <id>` variant of [`report`] (task 3.3):
/// identical `kind`/`since`/`count`/`violations` fields PLUS
/// `"plugin"` (the resolved plugin id) and `"overlays"` (the overlay
/// identities actually projected); each record in `"records"` gains an
/// `"overlay"` object — keyed by overlay identity, carrying ONLY that
/// overlay's declared fields — for every projection with a matching
/// key, and NO `"overlay"` key at all when no projection matched
/// (spec.md: "no default or guessed value is invented"). Never called
/// by `main.rs::run_query` unless `projections` is non-empty — the
/// empty case calls [`report`] verbatim instead.
pub fn report_with_overlay(
    outcome: &QueryOutcome,
    plugin_id: &str,
    projections: &[OverlayProjection],
    _include_sensitive: bool,
) -> QueryReport {
    let records = outcome
        .records
        .iter()
        .map(|raw| QueryRecord(merge_overlay_fields(outcome.kind, raw, projections)))
        .collect();
    let mut report = base_report(outcome, records);
    report.plugin = Some(plugin_id.to_string());
    report.overlays = Some(projections.iter().map(|p| p.identity.clone()).collect());
    report
}

fn merge_overlay_fields(
    kind: RecordKind,
    raw: &RawRecord,
    projections: &[OverlayProjection],
) -> Value {
    let Some(key) = scenario_key(raw) else {
        return query_record(kind, raw);
    };
    let mut overlay_obj = serde_json::Map::new();
    for projection in projections {
        if let Some(fields) = projection.projected.get(&key) {
            overlay_obj.insert(projection.identity.clone(), Value::Object(fields.clone()));
        }
    }
    if overlay_obj.is_empty() {
        return query_record(kind, raw);
    }
    let mut merged = query_record(kind, raw);
    if let Some(obj) = merged.as_object_mut() {
        obj.insert("overlay".to_string(), Value::Object(overlay_obj));
    }
    merged
}

/// `--plugin <id>` variant of [`format_human`] (task 3.3): the same
/// header line plus `--plugin <id>`, and a 4th `OVERLAY` table column
/// — a compact JSON object per matched record (identical shape to
/// [`report_with_overlay`]'s per-record `"overlay"` key), `-`
/// when no projection matched. `AT`/`ID`/`DIGEST` are computed from
/// each record's OWN untouched [`RawRecord`] (never a merged copy), so
/// the digest column always reflects the record's REAL on-disk content
/// — merging overlay fields into a record before hashing it would make
/// the digest column lie about what is actually stored (design.md D3).
/// Never called by `main.rs::run_query` unless `projections` is
/// non-empty — the empty case calls [`format_human`] verbatim instead.
pub fn format_human_with_overlay(
    outcome: &QueryOutcome,
    plugin_id: &str,
    projections: &[OverlayProjection],
) -> String {
    format_human_with_overlay_and_sensitive(outcome, plugin_id, projections, false)
}

pub fn format_human_with_overlay_and_sensitive(
    outcome: &QueryOutcome,
    plugin_id: &str,
    projections: &[OverlayProjection],
    _include_sensitive: bool,
) -> String {
    let since_desc = outcome
        .since
        .map_or_else(|| "none".to_string(), |s| s.to_rfc3339());
    let mut out = format!(
        "canon query --kind {} --since {} --plugin {}: {} record(s)",
        outcome.kind.as_str(),
        since_desc,
        plugin_id,
        outcome.records.len()
    );
    if outcome.violation_count > 0 {
        out.push_str(&format!(
            "  ({} violation(s) reported, excluded)",
            outcome.violation_count
        ));
    }
    out.push('\n');
    if let Some((done, total)) = outcome.rollup {
        out.push_str(&format!("{done}/{total} done\n"));
    }

    if outcome.records.is_empty() {
        return out;
    }

    out.push_str("\nAT                             ID                              DIGEST           OVERLAY\n");
    for raw in &outcome.records {
        let at = canon_store::tier::raw_record_at(raw);
        let id = canon_store::partition::resolve_partition(outcome.kind, &raw.0)
            .map_or_else(|_| "-".to_string(), |p| p.natural_key);
        let digest = canon_store::partition::content_digest(&raw.0);
        let overlay_desc = scenario_key(raw).map_or_else(
            || "-".to_string(),
            |key| {
                let mut obj = serde_json::Map::new();
                for projection in projections {
                    if let Some(fields) = projection.projected.get(&key) {
                        obj.insert(projection.identity.clone(), Value::Object(fields.clone()));
                    }
                }
                if obj.is_empty() {
                    "-".to_string()
                } else {
                    Value::Object(obj).to_string()
                }
            },
        );
        let id = crate::short::text(&id);
        out.push_str(&format!(
            "{:<30} {:<30} {:<16} {}\n",
            at.to_rfc3339(),
            id,
            digest,
            overlay_desc
        ));
    }
    finish_human(out, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_value_parsers_refuse_in_their_old_words() {
        parse_kind("bogus").unwrap_err();
        parse_change_id("Bad Id").unwrap_err();
    }
}
