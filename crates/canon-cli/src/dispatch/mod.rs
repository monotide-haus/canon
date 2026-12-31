//! `canon runs create --role <r> --regime <k> [--repo <dir>]
//! [--actor <id>] [--task <task_id>] [--parent-run <run_id>]
//! [--provider <name>] [--model <name>] [--skill <id>]
//! [--skill-digest <digest>] [--json]` (S8 `retrieve-before-task`, task 2.3):
//! the LIVE run-manifest write seam. Everything else in S8 shipped
//! standalone (design.md Migration Plan Step 1 — `canon retrieve` + the
//! pre-dispatch hook "work with zero manifest integration"); this is
//! Step 2: at the moment a run is dispatched, retrieve the role+regime
//! guidance ONCE and record it verbatim into a `Run` manifest's
//! [`canon_model::records::Run::injected_guidance`], so a later replay
//! reproduces the run's inputs byte-for-byte even after the source
//! strategies are edited or demoted (the whole point of the snapshot
//! field, `Run::injected_guidance`'s own doc).
//!
//! # Two homes for one run: the manifest AND the tier
//! Until s42 (`close-the-open-loops`) the dispatch record lived ONLY
//! in a private, non-canonical side-channel
//! (`<repo>/.canon/dispatch/<run_id>.json`), keyed by the
//! freshly-minted `RunId`, and NOTHING ingested it. Three visible
//! consequences: a dispatched run — still the only run that carries a
//! `task_id` — was invisible to every tier-backed read, [`diff`](fn@diff)
//! scanned that directory as a SECOND source purely to work around
//! that, and `mart_flywheel_funnel` reported `retrieved 0` on this
//! repo immediately after a dispatch that had just recorded guidance
//! into `injected_guidance`.
//!
//! s42 tasks 1.1/1.2 close it: [`begin`](fn@begin) and [`end`](fn@end) persist the SAME
//! `Run` through `canon_store::store::Store` — the one write
//! path every other record uses — reached through
//! [`crate::stores::open_store`] and
//! [`crate::stores::persist_idempotent`], the one write convention for
//! the `Run` kind. [`persist_run`] holds that whole contract:
//! where the record goes, and what a re-write at one `run_id` does there.
//!
//! The manifest STAYS, and stays load-bearing: it is the live,
//! human-readable artifact and the replay input, its `<run_id>.json`
//! filename is the only index [`end`](fn@end) can resolve a close through, and
//! it is the fallback [`diff`](fn@diff) still reads for a run whose tier write
//! degraded or that predates s42 ([`reconcile_runs`](sources::reconcile_runs)).
//!
//! The pre-s42 text here justified the side-channel by claiming a
//! git-tier write would collide with the later post-hoc ingest `Run`
//! for the same session. It would not, and that claim is retracted
//! rather than quietly dropped: the git tier's Hive path is
//! `{natural_key}__{digest12}`
//! (`canon_store::partition::hive_object_key`), so only a
//! BYTE-IDENTICAL body occupies an already-taken path — two runs
//! differing in any field, `RunId` included, resolve to two distinct
//! paths. [`persist_run`] tolerates `DuplicatePath` regardless,
//! through the same shared helper ingest uses.
//!
//! FAIL-SOFT retrieval, FAIL-LOUD MANIFEST write: the retrieval half
//! reuses `canon_learn::retrieve_guidance`'s own fail-soft contract (a
//! store outage yields empty guidance, never an error); only a
//! `--role`/`--regime` usage mismatch (exit `2`) or a filesystem write
//! failure on the MANIFEST (exit `1`) is surfaced.
//!
//! s42's store write is part of the same dispatch: a failed write of the
//! `Run` record is an error ([`DispatchError::Store`], exit `1`), and the
//! manifest written before it stays.
//!
//! # s40 (`plan-vs-actual-diff`): the two edges, and closing a run
//! Until s40 this seam wrote `None, None` for `session_id, task_id` and
//! left `parent_run_id` at its `Run::new` default, so across this
//! repo's 5079 real runs `task_id` was set on ZERO of them — the
//! execution tree and the plan DAG both existed with no edge between
//! them, and s37's "a plan-vs-actual diff is now possible" claim was
//! false. `--task` and `--parent-run` ([`DispatchBinding`]) populate
//! exactly those two fields, and [`end`](fn@end) supplies the terminal status
//! `begin` never could: `begin` mints `RunStatus::Running` and, before
//! s40, NOTHING in the CLI ever closed it, so every dispatched run
//! stayed `Running` forever.
//!
//! Both flags stay OPTIONAL and both keys stay
//! `skip_serializing_if = "Option::is_none"`, so the single-agent,
//! no-plan dispatch still omits both binding keys. Every begin also
//! captures context/policy lineage, independent of those bindings.
//!
//! `--task` joins the FAIL-LOUD half (exit `2`): a typo must never
//! persist a dangling `Run.task_id`, which is the very
//! relationship-asserted-without-data defect s40 exists to remove.
//! `--parent-run` deliberately does NOT — see
//! [`DispatchBinding::parent_run_id`].
//!
//! # `canon runs diff` — the reader those two edges finally feed
//! [`run_diff`] is the surface s37 claimed and could not deliver: the
//! DECLARED plan DAG (`Task.depends_on`) against the OBSERVED
//! execution graph (`Run.task_id` + `Run.parent_run_id`), classified
//! into satisfied / declared-not-observed / observed-not-declared. It
//! READS both halves and it never gates — see [`run_diff`]'s own doc
//! for why an undeclared edge is information rather than a violation.
//! It reads the canonical tier FIRST and the private side-channel as a
//! fallback, reconciling the two by `run_id` and reporting any
//! disagreement between them in [`PlanActualDiff::notes`] rather than
//! silently preferring one — see [`reconcile_runs`](sources::reconcile_runs).

mod begin;
mod diff;
mod end;
mod error;
mod sources;

use std::path::Path;

use canon_model::records::Run;
use canon_store::store::Store;

use crate::context::resolve_canon_yaml;

pub(crate) use begin::validate_task_binding;
pub use begin::{
    Begun, DispatchArgError, DispatchBeginReport, DispatchBinding, DispatchMetadata, begin,
    parse_prompt_bundle, parse_run_id, parse_task_id, run_begin,
};
pub use diff::{
    ClassifiedEdge, DispatchDiffReport, EdgeClass, EdgeCounts, EdgeEntry, PlanActualDiff, TaskEdge,
    diff, run_diff,
};
pub(crate) use end::read_dispatched_manifest;
pub use end::{DispatchEndReport, Ended, end, parse_run_status, run_end, run_status_parser};
pub use error::DispatchError;

/// The private side-channel directory a dispatch record lands under,
/// relative to the repo root. NOT the record's only home since s42
/// (`close-the-open-loops`) — [`persist_run`] also writes it to
/// `.canon/progress.db` — but still the live artifact,
/// the replay input, and the index [`end`](fn@end) resolves a close through
/// (module doc).
pub const DISPATCH_DIR: &str = ".canon/dispatch";

/// Persist `run` through the SAME `Store` write path every other canon
/// record uses (s42 task 1.1): `crate::stores::persist_idempotent`.
///
/// # What a re-write at one `run_id` does
/// `Run`'s partition natural key IS its `run_id`
/// (`canon_store::partition::resolve_partition`), so [`end`](fn@end)'s
/// re-write targets the row [`begin`](fn@begin) wrote — but that is not an
/// in-place `UPDATE`: the closed version lands in `.canon/progress.db` as a
/// second `records_history` row at the same `(kind, id)` (`INSERT … ON
/// CONFLICT (kind, id, digest) DO NOTHING`), and the read side folds
/// the two to ONE current row (`crate::query::fold_progress_kind`). This is
/// canon's supersession, not a duplicate. `DuplicatePath` is tolerated
/// by the shared helper, so a byte-identical re-write is a no-op.
///
/// A failed write is an error: the run record is the dispatch's
/// queryable home, and the manifest already written stays.
pub fn persist_run(store: &Store, run: &Run) -> Result<(), DispatchError> {
    crate::stores::persist_idempotent(store, run).map_err(DispatchError::Store)
}

/// The store `run` records go to, opened (not yet written) before anything is: a `canon.yaml` whose `storage:` setting cannot be used
/// refuses the command with nothing written.
pub(crate) fn open_run_store(repo: &Path) -> Result<Store, DispatchError> {
    crate::stores::open_store(&resolve_canon_yaml(repo)).map_err(DispatchError::Open)
}

/// s42 (`close-the-open-loops`) task group 1: a dispatched run is a
/// real record. A third module rather than more cases in
/// `begin_tests` (s40's binding + close half) or `tests` (s40's diff
/// half), because the subject here is the STORE seam both of those
/// predate.
#[cfg(test)]
mod store_tests {
    use super::*;
    use canon_model::envelope::RecordKind;
    use canon_model::ids::{RunId, TaskId};
    use canon_model::records::RunStatus;
    use chrono::{DateTime, TimeDelta, Utc};
    use serde_json::Value;
    use tempfile::TempDir;

    use crate::dispatch::begin::begin_tests::{changes_dir, regime, role, write_change};
    use crate::dispatch::end::close_version_at;
    use crate::dispatch::sources::reconcile_runs;

    /// A repo with the plan corpus `--task` binds against (canon's own `.canon/changes`);
    /// `canon.yaml` holds no `storage:` key, so `run` records go to `.canon/progress.db`.
    fn repo_with_plans() -> TempDir {
        let tmp = tempfile::tempdir().expect("a temp dir");
        std::fs::write(tmp.path().join("canon.yaml"), "project: demo\n")
            .expect("writing canon.yaml");
        write_change(
            &changes_dir(tmp.path()),
            "demo-change",
            "# demo-change — tasks\n\n- [ ] 1.1 Persist the dispatched run\n- [ ] 1.2 Upsert it on close\n",
        );
        tmp
    }

    fn store_of(repo: &Path) -> Store {
        crate::stores::open_store(&repo.join("canon.yaml")).expect("a usable canon.yaml")
    }

    /// Every version of every `Run` the progress db holds in `repo`.
    fn run_versions(repo: &Path) -> usize {
        store_of(repo)
            .query(&canon_store::tier::TierQuery::kind(RecordKind::Run))
            .expect("the progress db answers")
            .records
            .len()
    }

    /// Every `Run` `canon query --kind run` resolves in `repo` —
    /// literally `crate::query::run`, the subcommand's own backing
    /// call, so these tests assert the surface an operator reads
    /// rather than a store-internal detail (task 1.4).
    fn queried_runs(repo: &Path) -> Vec<Value> {
        crate::query::run(repo, RecordKind::Run, None, None, None, None, false)
            .expect("a reachable store answers a run query")
            .records
            .into_iter()
            .map(|record| record.0)
            .collect()
    }

    fn binding_to(task_id: &str, parent: Option<RunId>) -> DispatchBinding {
        DispatchBinding {
            task_id: Some(TaskId::parse(task_id).expect("a literal task id")),
            parent_run_id: parent,
            ..Default::default()
        }
    }

    /// Task 1.1 + 1.4: the acceptance criterion in one test — a
    /// dispatch writes BOTH homes, and the
    /// record is readable through the same query path `canon query
    /// --kind run` uses.
    #[test]
    fn a_dispatch_lands_in_both_the_manifest_and_the_progress_db() {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding_to("demo-change#1.1", None),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");

        assert!(begun.manifest_path.is_file(), "the manifest is written");

        let rows = queried_runs(tmp.path());
        assert_eq!(
            rows.len(),
            1,
            "exactly the dispatched run is queryable: {rows:?}"
        );
        assert_eq!(
            rows[0]["run_id"],
            serde_json::json!(begun.run_id.to_string())
        );
        assert_eq!(
            rows[0]["task_id"],
            serde_json::json!("demo-change#1.1"),
            "the binding travels into the store, not just the manifest"
        );
        assert_eq!(rows[0]["status"], serde_json::json!("running"));
    }

    /// A store that cannot take the run record is an error: the run
    /// record is the dispatch's queryable home. The manifest written
    /// before the store write stays, complete.
    #[test]
    fn a_progress_db_that_cannot_open_fails_the_dispatch_and_keeps_the_manifest() {
        let tmp = repo_with_plans();
        std::fs::create_dir_all(tmp.path().join(".canon/progress.db"))
            .expect("a directory where the db file belongs");
        let error = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect_err("a store that cannot open takes no run record");
        assert!(matches!(error, DispatchError::Store(_)), "{error:?}");
        assert!(
            !error.is_usage(),
            "the invocation was fine; the machine failed under it (exit 1)"
        );

        let manifests: Vec<_> = std::fs::read_dir(tmp.path().join(DISPATCH_DIR))
            .expect("the manifest directory exists")
            .filter_map(Result::ok)
            .collect();
        assert_eq!(
            manifests.len(),
            1,
            "the manifest was written before the store write"
        );
        let manifest =
            std::fs::read_to_string(manifests[0].path()).expect("the manifest was written");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(round_tripped.status, RunStatus::Running);
    }

    /// Task 1.2's acceptance criterion: the close lands on the row
    /// `begin` wrote. Both physical versions are asserted precisely
    /// so this cannot pass by accident — if a future change made the
    /// store overwrite in place, the version count would drop and this
    /// test would say so rather than silently keep passing.
    #[test]
    fn closing_a_run_leaves_exactly_one_row_at_that_run_id() {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding_to("demo-change#1.1", None),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");

        let ended = end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect(
            "a running run closes, and the close reaches the store too, or the row stays `running`",
        );

        let versions = run_versions(tmp.path());
        assert_eq!(
            versions, 2,
            "the progress db keeps both VERSIONS of the run"
        );

        let rows = queried_runs(tmp.path());
        assert_eq!(
            rows.len(),
            1,
            "but the reader resolves ONE row per run_id, never two: {rows:?}"
        );
        assert_eq!(
            rows[0]["run_id"],
            serde_json::json!(begun.run_id.to_string())
        );
        assert_eq!(
            rows[0]["status"],
            serde_json::json!("succeeded"),
            "and it is the CLOSED version that wins the fold"
        );
        assert_eq!(
            rows[0]["ended_at"],
            serde_json::json!(ended.run.ended_at),
            "the close's own timestamp, not a re-derived one"
        );
    }

    /// What makes the fold above DECIDABLE rather than a coin flip.
    /// `canon_store::fold_latest_by_key` orders by `(at, schema,
    /// digest)`; the two versions of one run share a `schema`, so
    /// leaving `envelope.at` at `begin`'s instant would hand the
    /// decision to a content digest uncorrelated with recency — and
    /// `canon query --kind run` would report a closed run as still
    /// `running` about half the time, with no diagnostic.
    #[test]
    fn a_close_advances_the_record_version_timestamp_but_never_started_at() {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let ended =
            end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("a running run closes");

        let ended_at = ended.run.ended_at.expect("end always stamps ended_at");
        assert_eq!(
            ended.run.envelope.at, ended_at,
            "on a monotone clock the two stamps ARE one instant — they part only where `close_version_at` has to bound the version away from a stored `at` the wall clock has not reached"
        );
        assert!(
            ended.run.envelope.at > begun.run.envelope.at,
            "strictly later, so the fold is decided by data: {} vs {}",
            ended.run.envelope.at,
            begun.run.envelope.at
        );
        assert_eq!(
            ended.run.started_at, begun.run.started_at,
            "the RUN's own clock is provenance and is never restamped"
        );

        // Both homes carry the same advanced envelope, so
        // `reconcile_runs` has nothing spurious to report.
        let manifest =
            std::fs::read_to_string(&ended.manifest_path).expect("the manifest was rewritten");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(round_tripped.envelope.at, ended_at);
        assert_eq!(round_tripped.started_at, begun.run.started_at);
    }

    /// SHOULD-FIX regression (`ReviewRuns`, s42
    /// `close-the-open-loops`): the latest-version guarantee above
    /// must not be a property of the HOST CLOCK. A manifest whose
    /// recorded `envelope.at` is AHEAD of the wall clock — an NTP
    /// step back between the two commands, a restore onto a host
    /// whose clock is behind, a `begin` that ran while the clock was
    /// fast — used to make the close's fresh reading `<=` the running
    /// version's `at`, and the fold then deterministically kept
    /// `running`: a finished run reported as live, with no
    /// diagnostic. [`close_version_at`](end::close_version_at) DERIVES the stamp from the
    /// stored one instead of merely observing a new one.
    #[test]
    fn a_close_out_ranks_a_future_dated_running_version() {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");

        // The running version as a clock 30 days fast would have left
        // it — in BOTH homes, since that is the state a real
        // future-dated `begin` produces and the tier copy is the one
        // the fold actually ranks. `begin`'s original object stays
        // behind and loses either way; only the newest `at` matters.
        let future = Utc::now() + TimeDelta::days(30);
        let mut ahead = begun.run.clone();
        ahead.envelope.at = future;
        std::fs::write(
            &begun.manifest_path,
            serde_json::to_string_pretty(&ahead).expect("a Run is always serializable"),
        )
        .expect("re-dating the running manifest");
        persist_run(&store_of(tmp.path()), &ahead)
            .expect("the future-dated running version must reach the store");

        let ended =
            end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("a running run closes");
        assert_eq!(
            ended.run.envelope.at,
            future + TimeDelta::nanoseconds(1),
            "the version stamp is the smallest instant that out-ranks the stored one, not a fresh reading of a clock that is behind it"
        );

        let rows = queried_runs(tmp.path());
        assert_eq!(
            rows.len(),
            1,
            "one run_id still resolves to one row: {rows:?}"
        );
        assert_eq!(
            rows[0]["status"],
            serde_json::json!("succeeded"),
            "and the fold resolves the CLOSED row, not the future-dated running one"
        );

        // The two clocks part here, and each stays honest: the
        // version stamp is derived, `ended_at` is what was observed.
        let ended_at = ended.run.ended_at.expect("end always stamps ended_at");
        assert!(
            ended_at < ended.run.envelope.at,
            "`ended_at` records the observed close, never the derived version stamp: {ended_at} vs {}",
            ended.run.envelope.at
        );

        // The nanosecond step has to survive the RFC3339 round trip
        // both homes take, or the order on disk is not the one
        // computed above.
        let manifest =
            std::fs::read_to_string(&ended.manifest_path).expect("the manifest was rewritten");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(
            round_tripped.envelope.at, ended.run.envelope.at,
            "RFC3339 `AutoSi` keeps all nine fractional digits"
        );
        assert_eq!(round_tripped.ended_at, Some(ended_at));
    }

    /// ingest.removal.05 (F3, failure path): `persist_idempotent` (in `crate::stores`): writing a Run the store already holds,
    /// byte for byte, is not an error; the same run id with other content
    /// is a new version the fold ranks, never a silent overwrite.
    #[test]
    fn ingest_removal_05_rewriting_the_same_run_is_not_an_error_and_other_content_is_a_new_version()
    {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let store = store_of(tmp.path());
        let stored = run_versions(tmp.path());
        persist_run(&store, &begun.run)
            .expect("a byte-identical re-write is a no-op, not an error");
        assert_eq!(queried_runs(tmp.path()).len(), 1, "no second row");
        assert_eq!(
            run_versions(tmp.path()),
            stored,
            "a byte-identical re-write stores no second version"
        );
        let mut other = begun.run;
        other.envelope.actor.model = Some("another-model".into());
        other.envelope.at += TimeDelta::seconds(1);
        persist_run(&store, &other).expect("other content is a new version");
        assert_eq!(
            run_versions(tmp.path()),
            stored + 1,
            "the other content is stored as a new version, neither dropped nor written over the first"
        );
        let rows = queried_runs(tmp.path());
        assert_eq!(rows.len(), 1, "one run_id resolves to one row: {rows:?}");
        assert!(
            rows[0].to_string().contains("another-model"),
            "the fold ranks the newer version first: {rows:?}"
        );
    }

    /// [`close_version_at`](end::close_version_at)'s whole contract, including the two
    /// inputs a bare wall-clock reading gets wrong.
    #[test]
    fn a_close_version_is_derived_to_out_rank_the_version_it_supersedes() {
        let recorded = Utc::now();

        // Monotone clock: the observation wins outright and the
        // version stamp IS the close instant — the common case,
        // deliberately unchanged.
        let later = recorded + TimeDelta::seconds(5);
        assert_eq!(
            close_version_at(recorded, later),
            later,
            "a clock that moved forward needs no correction"
        );

        // A regressed clock, and the exact tie: both still yield a
        // STRICTLY greater version than the one being superseded.
        for observed in [recorded, recorded - TimeDelta::hours(3)] {
            let version_at = close_version_at(recorded, observed);
            assert!(
                version_at > recorded,
                "{version_at} must out-rank the version it supersedes, {recorded}"
            );
            assert_eq!(
                version_at,
                recorded + TimeDelta::nanoseconds(1),
                "and by the smallest step that does"
            );
        }

        // `recorded` is hand-editable manifest data, so the top of
        // the representable range saturates rather than panicking —
        // there is no strictly greater instant to return.
        assert_eq!(
            close_version_at(DateTime::<Utc>::MAX_UTC, recorded),
            DateTime::<Utc>::MAX_UTC
        );
    }

    /// One run's diff-relevant body, as either source would carry it.
    /// Deliberately a hand-built object rather than a serialized
    /// [`Run`]: [`reconcile_runs`](sources::reconcile_runs) compares whole bodies and names
    /// differing FIELDS, so a three-key record makes the assertion
    /// about the reconciliation rule rather than about `Run`'s shape.
    fn run_body(run_id: &str, status: &str) -> Value {
        serde_json::json!({ "run_id": run_id, "status": status, "at": "2026-07-31T00:00:00Z" })
    }

    /// Task 1.3: a run only the side-channel holds — a pre-s42
    /// dispatch, or one whose tier write degraded — still reaches the
    /// report. Dropping the fallback would silently empty the
    /// observed half of the diff for exactly those repos.
    #[test]
    fn a_manifest_only_run_still_reaches_the_report() {
        let run_id = RunId::new().to_string();
        let manifest = run_body(&run_id, "running");
        let mut notes = Vec::new();

        let runs = reconcile_runs(Vec::new(), vec![manifest.clone()], &mut notes);
        assert_eq!(runs, vec![manifest]);
        assert!(
            notes.is_empty(),
            "a run the tier simply does not hold is not a divergence: {notes:?}"
        );
    }

    /// The healthy steady state after a dispatch: both homes hold the
    /// same bytes. One record out, no note — otherwise every ordinary
    /// dispatch would emit noise.
    #[test]
    fn a_run_both_sources_carry_identically_produces_no_note() {
        let run_id = RunId::new().to_string();
        let record = run_body(&run_id, "running");
        let mut notes = Vec::new();

        let runs = reconcile_runs(vec![record.clone()], vec![record.clone()], &mut notes);
        assert_eq!(
            runs,
            vec![record],
            "one run_id yields one record, never two"
        );
        assert!(
            notes.is_empty(),
            "identical copies are agreement, not divergence: {notes:?}"
        );
    }

    /// Task 1.3's core claim: where the two sources disagree the tier
    /// wins, and the disagreement is REPORTED. Silently preferring one
    /// while the other says something else is how the funnel /
    /// burn-down confusion started.
    #[test]
    fn a_run_whose_two_copies_disagree_is_reported_not_silently_preferred() {
        let run_id = RunId::new().to_string();
        let tier = run_body(&run_id, "running");
        let manifest = serde_json::json!({
            "run_id": run_id,
            "status": "succeeded",
            "at": "2026-07-31T01:00:00Z",
            "ended_at": "2026-07-31T01:00:00Z",
        });
        let mut notes = Vec::new();

        let runs = reconcile_runs(vec![tier.clone()], vec![manifest], &mut notes);
        assert_eq!(
            runs,
            vec![tier],
            "the tier copy is the one the report reads"
        );
        assert_eq!(notes.len(), 1, "exactly one divergence note: {notes:?}");
        let note = &notes[0].message;
        assert!(note.contains(&run_id), "the note must name the run: {note}");
        assert!(
            note.contains("at, ended_at, status"),
            "the differing fields, sorted and named: {note}"
        );
    }

    /// Task 1.3 end to end through [`diff`]: with the run in BOTH
    /// homes, the reconciliation counts it once and says nothing —
    /// the regression this guards is a dispatched run being read
    /// twice now that it lives in two places.
    #[test]
    fn a_dispatched_run_is_counted_once_across_tier_and_side_channel() {
        let tmp = repo_with_plans();
        let parent = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding_to("demo-change#1.1", None),
            &DispatchMetadata::default(),
        )
        .expect("the parent dispatch begins");
        let _child = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding_to("demo-change#1.2", Some(parent.run_id)),
            &DispatchMetadata::default(),
        )
        .expect("the child dispatch begins");

        let report = diff(tmp.path());
        assert!(
            report.notes.is_empty(),
            "two agreeing homes produce no diagnostic at all: {:?}",
            report.notes
        );
        assert_eq!(report.observed, 1, "one lineage hop, counted once");
        assert_eq!(
            report.edges,
            vec![ClassifiedEdge {
                edge: TaskEdge {
                    from: TaskId::parse("demo-change#1.1").expect("a literal task id"),
                    to: TaskId::parse("demo-change#1.2").expect("a literal task id"),
                },
                class: EdgeClass::ObservedNotDeclared,
            }]
        );
    }

    /// Task 1.3 end to end, the unhappy path: exactly the state a
    /// degraded close leaves behind — the manifest closed, the tier
    /// still `running`. Simulated by closing the manifest by hand,
    /// because a real degrade needs the rung to fail between the two
    /// writes.
    #[test]
    fn a_stale_tier_copy_of_a_closed_run_surfaces_as_a_divergence_note() {
        let tmp = repo_with_plans();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &binding_to("demo-change#1.1", None),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");

        let closed_at = Utc::now();
        let mut closed = begun.run.clone();
        closed.status = RunStatus::Succeeded;
        closed.ended_at = Some(closed_at);
        closed.envelope.at = closed_at;
        std::fs::write(
            &begun.manifest_path,
            serde_json::to_string_pretty(&closed).expect("a Run is always serializable"),
        )
        .expect("rewriting the manifest by hand");

        let report = diff(tmp.path());
        let run_id = begun.run_id.to_string();
        let divergences: Vec<&str> = report
            .notes
            .iter()
            .map(|note| note.message.as_str())
            .filter(|note| note.contains(&run_id))
            .collect();
        assert_eq!(
            divergences.len(),
            1,
            "the disagreement must be reported, never hidden: {:?}",
            report.notes
        );
        assert!(
            divergences[0].contains("ended_at"),
            "and the fields that moved: {}",
            divergences[0]
        );
        assert!(
            divergences[0].contains("status"),
            "and the fields that moved: {}",
            divergences[0]
        );
    }
}
