//! `canon runs end`: the close lock, the terminal status and the version of the run that closes it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use canon_model::envelope::RecordKind;
use canon_model::ids::RunId;
use canon_model::records::{Run, RunStatus};
use canon_store::file_lock::{FileLock, FileLockError};
use canon_store::write_atomic;
use chrono::{DateTime, TimeDelta, Utc};
use schemars::JsonSchema;
use serde::Serialize;

use super::begin::DispatchArgError;
use super::error::DispatchError;
use super::{DISPATCH_DIR, open_run_store, persist_run};
use crate::cli_error::CliErrorExt as _;
use crate::context::resolve_repo_root;

/// `canon runs end`: the run closed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DispatchEndReport {
    pub run_id: String,
    pub manifest: String,
    /// The outcome the run was closed with (`succeeded`, `failed`, …).
    pub status: &'static str,
    pub ended_at: Option<DateTime<Utc>>,
    /// Where the run record is kept: `.canon/progress.db`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress_store: Option<String>,
}

impl crate::reports::Report for DispatchEndReport {
    /// 2.0 (0.51): the store member is `progressStore`.
    const SCHEMA_VERSION: &'static str = "2.0";
}

/// `canon runs end --status`'s clap `value_parser`. The domain is
/// exactly the two TERMINAL outcomes a dispatcher can report about its
/// own run: `pending`/`running` are not terminal, and `aborted` is
/// not something a closing dispatcher observes about itself.
pub fn run_status_parser() -> impl clap::builder::TypedValueParser<Value = RunStatus> {
    crate::cli_error::closed_set(["succeeded", "failed"], parse_run_status)
}

/// A terminal run status, as `--status` spells it.
pub fn parse_run_status(s: &str) -> Result<RunStatus, DispatchArgError> {
    match s {
        "succeeded" => Ok(RunStatus::Succeeded),
        "failed" => Ok(RunStatus::Failed),
        other => Err(DispatchArgError::UnknownRunStatus(other.to_string())),
    }
}

/// A `RunStatus`'s on-disk spelling, mirroring the enum's own
/// `#[serde(rename_all = "snake_case")]`. An exhaustive match rather
/// than a `Debug` render, so a variant added later has to choose its
/// wording here instead of silently leaking a Rust identifier into an
/// operator-facing message.
fn status_slug(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Pending => "pending",
        RunStatus::Running => "running",
        RunStatus::Succeeded => "succeeded",
        RunStatus::Failed => "failed",
        RunStatus::Aborted => "aborted",
    }
}

/// What [`end`] produced: the closed run id, the manifest rewritten in
/// place, and the updated `Run` (also written to `.canon/progress.db`).
#[derive(Debug, Clone)]
pub struct Ended {
    pub run_id: RunId,
    pub manifest_path: PathBuf,
    pub run: Run,
}

/// The exclusive per-run lock [`end`] holds across its whole
/// read -> validate -> replace sequence: an OS advisory lock
/// ([`canon_store::file_lock::FileLock`]) on `<run_id>.json.lock`, beside
/// the manifest it guards.
///
/// # Why a lock at all, and why THIS one
/// Without it the close is a read/check/write TOCTOU: two concurrent
/// `canon runs end` processes both observe `ended_at: None`, both
/// pass the transition check, and both replace the manifest — the
/// later writer silently overwriting the first close's status and
/// timestamp. [`write_atomic`] cannot help: it makes ONE write
/// all-or-nothing, it does not make read-then-write exclusive.
///
/// The lock is the OS's, not the file's existence: the OS releases it when
/// the holder's descriptor closes, however the holder died, so a hosting
/// unit that is stopped or killed mid-close leaves at most an empty file
/// that blocks nothing, and the next close locks that file and removes it.
/// It is a separate FILE rather than a lock on the manifest itself because
/// `write_atomic` replaces the manifest by rename: any handle-based
/// lock would be attached to the inode that rename discards. Nobody
/// waits: a held lock is [`DispatchError::EndInProgress`] at once.
///
/// The `.lock` suffix keeps the file out of
/// [`read_dispatch_manifests`](super::sources::read_dispatch_manifests)' `*.json` scan by construction.
///
/// Dropping removes the file while the lock is still held (a
/// [`FileLock`] waiter that locked the removed file notices and opens
/// the file that is there instead), then lets go, so BOTH the success
/// path and every rejection leave `.canon/dispatch/` as they found it.
struct EndLock {
    path: PathBuf,
    _lock: FileLock,
}

impl EndLock {
    /// Take the lock for `manifest_path`, or report that another close holds it.
    /// Callers MUST already have established the manifest's directory
    /// exists (a `runs end` that mints `.canon/dispatch/` for a run
    /// that was never begun would be its own defect).
    fn acquire(manifest_path: &Path, run_id: RunId) -> Result<Self, DispatchError> {
        // `<run_id>.json` -> `<run_id>.json.lock`. Total by
        // construction: a `RunId`'s Display is a ULID (26 alphanumeric
        // characters, never a dot), so the manifest's extension is
        // always exactly `json`.
        let path = manifest_path.with_extension("json.lock");
        match FileLock::acquire(&path, Duration::ZERO) {
            Ok(lock) => Ok(Self { path, _lock: lock }),
            Err(FileLockError::Busy(_)) => Err(DispatchError::EndInProgress {
                run_id: run_id.to_string(),
            }),
            Err(FileLockError::Io(e)) => Err(DispatchError::Io(e)),
        }
    }
}

impl Drop for EndLock {
    fn drop(&mut self) {
        // Best-effort by necessity: a destructor cannot report. A removal
        // that fails leaves an empty file that blocks nothing: the next
        // close locks it and removes it.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Reads `<repo>/.canon/dispatch/<run_id>.json` as a TYPED [`Run`] and
/// establishes that the manifest is the one `run_id` names: the
/// admission half of [`end`]'s contract, factored out so a second
/// caller reuses the rule rather than restating it.
///
/// Three rungs, in order, each a distinct diagnosis rather than a
/// shared "bad manifest":
///
/// 1. the file must be READABLE — only [`std::io::ErrorKind::NotFound`]
///    is [`DispatchError::NoSuchRun`] ("this repo never began that
///    run"); a read the system refuses (the manifest, or `.canon/dispatch`
///    above it) is [`DispatchError::Denied`], one a repeat can pass is
///    [`DispatchError::ManifestUnavailable`], and any other failure (bytes
///    that are not UTF-8 text, an entry that is a DIRECTORY rather than a
///    file) is a manifest that is no run record,
///    [`DispatchError::Unreadable`]; none is reported as an unknown run;
/// 2. its bytes must deserialize as a `Run`
///    ([`DispatchError::Unreadable`]) — a truncated, hand-edited or
///    foreign JSON document is not a dispatch record, however plausibly
///    it is named; and
/// 3. the `Run`'s OWN `run_id` must equal the id it is filed under
///    ([`DispatchError::RunIdMismatch`]) — the filename is a path, the
///    embedded id is the record, and a misfiled manifest would
///    otherwise let one run's identity answer for another's.
///
/// Deliberately stops there. The LIFECYCLE rung — which states a run
/// may be in — is each caller's own: [`end`] admits exactly
/// `(RunStatus::Running, ended_at: None)` because it MUTATES the run,
/// while a read-only caller (`crate::artifact_ingest`'s `--run`
/// attribution) only needs the run to have been dispatched at all. Both
/// share this function's identity rungs, which is where a false
/// attribution would actually come from.
pub(crate) fn read_dispatched_manifest(
    manifest_path: &Path,
    run_id: RunId,
) -> Result<Run, DispatchError> {
    let text = match canon_store::eio::read_to_string(manifest_path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(DispatchError::NoSuchRun {
                run_id: run_id.to_string(),
                path: manifest_path.display().to_string(),
            });
        }
        Err(e) => match crate::read_cause::of_io(&e) {
            crate::read_cause::Cause::Denied => {
                return Err(DispatchError::Denied {
                    path: manifest_path.display().to_string(),
                    detail: e.to_string(),
                });
            }
            crate::read_cause::Cause::Unavailable => {
                return Err(DispatchError::ManifestUnavailable {
                    path: manifest_path.display().to_string(),
                    detail: e.to_string(),
                });
            }
            // Not UTF-8 text, a directory where the file belongs, a path that is no directory: a manifest canon wrote that cannot be read as a run record.
            _ => {
                return Err(DispatchError::Unreadable {
                    path: manifest_path.display().to_string(),
                    detail: e.to_string(),
                });
            }
        },
    };
    let run: Run = serde_json::from_str(&text).map_err(|e| DispatchError::Unreadable {
        path: manifest_path.display().to_string(),
        detail: e.to_string(),
    })?;
    if run.run_id != run_id {
        return Err(DispatchError::RunIdMismatch {
            path: manifest_path.display().to_string(),
            expected: run_id.to_string(),
            found: run.run_id.to_string(),
        });
    }
    Ok(run)
}

/// The record-VERSION timestamp a close stamps into `envelope.at`
/// (s42 `close-the-open-loops`): the later of `observed` — the wall
/// clock read at the close — and the smallest instant STRICTLY after
/// `recorded`, the `envelope.at` the manifest being closed already
/// carries.
///
/// [`end`]'s latest-version guarantee is that the closed version
/// out-ranks the `running` one under
/// `canon_store::fold_latest_by_key`'s `(at, schema, digest)` order.
/// Two versions of one run share a `schema`, so that reduces to `at`
/// — and a bare `Utc::now()` DELIVERS a greater `at` without
/// ENFORCING one. Taking the max makes the ordering a property of the
/// DATA rather than of the host clock, and costs the common case
/// nothing: while the clock is monotone `observed` wins and the
/// version stamp IS the close instant.
///
/// One nanosecond is chrono's smallest representable step, and it
/// survives the round trip both homes take: a `DateTime<Utc>`
/// serializes as RFC3339 under `SecondsFormat::AutoSi`, which emits
/// all nine fractional digits as soon as any of them is non-zero, and
/// `canon_store::tier::raw_record_at` parses them back at full
/// precision. The order the fold sees on disk is therefore the order
/// computed here, never a rounded one.
///
/// `recorded` comes off a hand-editable manifest, so it is
/// caller-supplied data and gets no `expect`: the successor is
/// computed with `checked_add_signed` and saturates at
/// `DateTime::<Utc>::MAX_UTC`. Only an input already AT `MAX_UTC`
/// reaches that saturation, and there the result equals `recorded`
/// because no strictly greater instant is representable at all —
/// every other input yields a strict successor.
pub(crate) fn close_version_at(recorded: DateTime<Utc>, observed: DateTime<Utc>) -> DateTime<Utc> {
    let successor = recorded
        .checked_add_signed(TimeDelta::nanoseconds(1))
        .unwrap_or(DateTime::<Utc>::MAX_UTC);
    observed.max(successor)
}

/// Close a dispatched run: read `<repo>/.canon/dispatch/<run_id>.json`,
/// stamp a terminal [`RunStatus`] and `ended_at`, rewrite the manifest
/// through the SAME atomic write [`begin`](super::begin::begin) used to create it (s40),
/// and re-persist the closed `Run` through the SAME [`persist_run`]
/// path `begin` used (s42 task 1.2). Before s40, `begin` minted
/// `RunStatus::Running` and nothing in the CLI ever closed it, so every dispatched run stayed `Running`
/// forever and the flywheel funnel's last stage had nothing to compute
/// from.
///
/// # The close lands on the row `begin` wrote, not a second row
/// `Run`'s partition natural key IS its `run_id`, so both writes
/// resolve to the same key and `canon query --kind run` returns
/// exactly ONE row for this run — the closed one. Two things make
/// that true rather than hoped for:
///
/// 1. [`persist_run`]'s per-backend note: a progress store appends a second
///    `records_history` version at the same `(kind, id)` and a
///    git/s3 rung writes a second Hive object. `crate::query`'s fold
///    reduces those versions to one winner per natural key, so for
///    every reader that goes THROUGH it — `canon query --kind run`,
///    `canon report`'s Rust-side reads, [`reconcile_runs`](super::sources::reconcile_runs) — the two
///    versions are one logical row.
///
///    That fold is NOT inherited by every reader, and this comment
///    used to claim it was ("before any reader sees them"), which was
///    false. `crates/canon-store/sql/views.sql` reads the physical
///    files directly: `stg_records` is a plain `UNION ALL` over both
///    roots and folds nothing, so a mart sees BOTH versions of this
///    run. Left alone that multiplied a mart's run-derived sums by the
///    version count: one closed dispatch counted twice. The mart-side rule
///    that now handles it is stated in that file's own
///    "Multi-version records" header section and applied per view:
///    every view whose join or aggregate needs CURRENT state folds
///    its own key with `arg_max(body, "at")` (`mart_run_observability`'s
///    `runs` among them),
///    while the views for which a version IS the event being counted
///    — `mart_records_by_kind`'s physical census,
///    `mart_review_burndown`'s opened/resolved curve — deliberately
///    read the raw stream. `mart_flywheel_funnel` needs neither: its
///    `count(DISTINCT strategy_id)` grain absorbs a run stored twice.
///    So the two versions ARE reconciled for every reader, but by two
///    different mechanisms, and a NEW mart over `kind = 'run'` gets
///    the fold only by asking for it.
/// 2. That fold's winner is the greatest `(at, schema, digest)`
///    (`canon_store::fold_latest_by_key`), and `at` is
///    `envelope.at` — which is why this function ADVANCES
///    `run.envelope.at`, to a value [`close_version_at`] DERIVES to
///    be strictly greater than the one the manifest being closed
///    already carries. Leaving the envelope at `begin`'s instant
///    would tie the two versions on `at` AND on `schema`, handing the
///    decision to a lexicographic content digest that is uncorrelated
///    with which version is newer — i.e. `canon query --kind run`
///    would show the run still `running` on roughly half of all
///    closes, with no diagnostic. Merely re-reading the wall clock
///    does not close that hole: it DELIVERS a greater `at` without
///    ENFORCING one, and a close is routinely minutes-to-hours after
///    its begin — ample room for an NTP step back, a restore onto a
///    host whose clock is behind, or a `begin` that ran while the
///    clock was fast. Under any of those the fresh reading is `<=`
///    the stored one, and the fold then deterministically keeps the
///    `running` row: the exact failure this advance exists to remove.
///    This is the same re-stamp `canon subjects adopt`/`status` make
///    before re-persisting a subject at its existing key, with the
///    ordering made unconditional rather than clock-dependent.
///
/// The manifest is rewritten with that same advanced envelope, so the
/// two homes stay byte-comparable and [`reconcile_runs`](super::sources::reconcile_runs) has nothing
/// spurious to report.
///
/// # `ended_at` and `envelope.at` are two different clocks
/// `envelope.at` is the record VERSION's timestamp; `ended_at` is the
/// RUN's, as is `started_at`, which stays untouched. On a monotone
/// clock a close's two stamps are the same instant, which is exactly
/// what makes the distinction easy to lose. They DIVERGE when
/// [`close_version_at`] has to bound the version stamp away from a
/// stored `at` the wall clock has not reached: `ended_at` keeps the
/// honest observation — when THIS process saw the run close — while
/// `envelope.at` becomes the derived successor, a monotone version
/// counter that asserts nothing about wall time.
///
/// So a reader asking WHEN THE RUN ENDED reads `ended_at`; a reader
/// asking WHICH VERSION OF THIS RECORD SUPERSEDES WHICH reads
/// `envelope.at`. Stamping the derived value into `ended_at` as well
/// would be the cheaper fix and the wrong one — `ended_at` is
/// PROVENANCE (the rejection paths below exist to defend it), and a
/// future-dated manifest would make the CLI assert a close that has
/// not happened yet.
///
/// Nothing else reads a dispatched run's `envelope.at` as wall clock,
/// which is what makes the derived stamp safe to write: its only
/// consumers are the supersession fold above and `Store::query`'s
/// native `at`-merge order — both want precisely
/// the version stamp. Every reader that reports run TIME reads a
/// different field: `mart_run_observability` reads the run's own
/// `started_at` and `ended_at`, `mart_flywheel_funnel` reads no
/// timestamp at all, and `canon runs diff` compares the two homes
/// of the SAME record, which carry an identical value
/// ([`reconcile_runs`](super::sources::reconcile_runs)).
///
/// # Exactly ONE transition, taken under an exclusive lock
/// The predicate is `(RunStatus::Running, ended_at: None)` -> the
/// requested terminal status, and nothing else — the status is
/// checked, not merely the timestamp. Reading `ended_at` alone would
/// accept an internally inconsistent manifest whose status is already
/// `succeeded`/`failed` but whose `ended_at` is absent (a hand edit, a
/// partial restore) and stamp it with a fresh instant, inventing a
/// close time for a run that did not close then. Every other state is
/// rejected: an already-dated close as
/// [`DispatchError::AlreadyEnded`], any other origin status as
/// [`DispatchError::NotRunning`], and a manifest whose own `run_id`
/// disagrees with the filename it is filed under as
/// [`DispatchError::RunIdMismatch`].
///
/// The read, the validation, and the replacement all happen while
/// [`EndLock`] is held, so the whole sequence is exclusive per run:
/// the second of two concurrent closes fails on the lock
/// ([`DispatchError::EndInProgress`]) or, if it arrives after the
/// first released, on `AlreadyEnded` — never by silently overwriting.
///
/// # A rejected end leaves the manifest BYTE-IDENTICAL
/// Every rejection returns before the single [`write_atomic`] call,
/// which is the only write in this function; nothing is opened for
/// writing and no field is mutated in a `Run` that is ever serialized
/// on a rejection path. `ended_at` and the terminal status are
/// PROVENANCE — the observed close of a real run — so rewriting them
/// at a later instant under a possibly different status would leave
/// no trace the first close happened. An operator who genuinely closed
/// the wrong run removes the manifest deliberately; the CLI never
/// guesses that for them.
pub fn end(repo: &Path, run_id: RunId, status: RunStatus) -> Result<Ended, DispatchError> {
    let repo = resolve_repo_root(repo);
    let manifest_path = repo.join(DISPATCH_DIR).join(format!("{run_id}.json"));
    // Probe BEFORE taking the lock, purely so an unknown run never
    // causes `.canon/dispatch/` (and a sidecar inside it) to be minted
    // for a run that was never begun, and before any writability check, so
    // that a manifest that cannot be read is told as what it is. Only
    // ABSENCE is "no such run": a manifest the system refuses is
    // `DISPATCH_MANIFEST_DENIED`, one that is no run record
    // (`DISPATCH_MANIFEST_CORRUPT`), and none is reported as a run the
    // operator never began. The read that counts is the one under the lock.
    read_dispatched_manifest(&manifest_path, run_id)?;
    let store = open_run_store(&repo)?;
    // The close rewrites the manifest (a temp file beside it, then a rename) and takes a lock beside it: the directory and the manifest must take them.
    for target in [repo.join(DISPATCH_DIR), manifest_path.clone()] {
        crate::write_mode::check_writable(&target).map_err(|cause| {
            DispatchError::Unavailable(crate::write_mode::unwritable(&target, &cause))
        })?;
    }
    let _lock = EndLock::acquire(&manifest_path, run_id)?;

    // The read, the typed parse and the filed-under-the-right-id check
    // are [`read_dispatched_manifest`]'s, shared with every other caller
    // that has to establish a manifest really is the run it names. A
    // `NoSuchRun` here is still reachable under the lock: the manifest
    // can be removed between the probe and this read by something that
    // is not another `runs end` (an operator deleting a wrongly-
    // closed run, this module's documented remedy).
    let mut run = read_dispatched_manifest(&manifest_path, run_id)?;
    match (run.status, run.ended_at) {
        // The one closeable state.
        (RunStatus::Running, None) => {}
        // A dated close already exists — the provenance case.
        (recorded, Some(ended_at)) => {
            return Err(DispatchError::AlreadyEnded {
                run_id: run_id.to_string(),
                ended_at: ended_at.to_rfc3339(),
                status: status_slug(recorded),
            });
        }
        // Undated, but not a running run: `pending`, or a terminal
        // status with no timestamp to prove when it closed.
        (recorded, None) => {
            return Err(DispatchError::NotRunning {
                run_id: run_id.to_string(),
                status: status_slug(recorded),
            });
        }
    }

    // TWO clocks, deliberately kept apart (see this function's doc):
    // `observed` is when THIS process saw the run close and is what
    // `ended_at` — provenance — records; `version_at` is the record
    // VERSION's stamp, DERIVED to out-rank the running version the
    // read-side fold is choosing against even when the wall clock
    // cannot be trusted to. On a monotone clock they are one instant.
    // `started_at` is the run's own clock and is left alone.
    let observed = Utc::now();
    let version_at = close_version_at(run.envelope.at, observed);
    run.status = status;
    run.ended_at = Some(observed);
    run.envelope.at = version_at;
    if run.envelope.schema == RecordKind::Run.schema_version() {
        run.envelope.digest = None;
        let mut val =
            serde_json::to_value(&run).map_err(|e| DispatchError::Serialize(e.to_string()))?;
        canon_store::seal_record(RecordKind::Run, &mut val)
            .map_err(|e| DispatchError::Serialize(e.detail))?;
        run.envelope.digest = val
            .get("digest")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);
    }
    let json =
        serde_json::to_string_pretty(&run).map_err(|e| DispatchError::Serialize(e.to_string()))?;
    // Same atomicity argument `begin` makes: a mid-write kill must
    // never leave a torn manifest, and here it would additionally
    // destroy the only record of a run that DID happen.
    write_atomic(&manifest_path, json.as_bytes())?;
    persist_run(&store, &run)?;
    Ok(Ended {
        run_id,
        manifest_path,
        run,
    })
}

/// `canon runs end`'s CLI wrapper: `0` on a rewritten manifest, `2`
/// on a usage failure (unknown run id, an already-ended run, a
/// manifest that is not in the one closeable state or is filed under
/// the wrong run id, an unreadable manifest, a `canon.yaml` whose
/// `storage:` setting cannot be used), `1` on a write/serialize
/// failure (the run record included) or a close another process is already
/// holding — the same three-way contract [`run_begin`](super::begin::run_begin) and `canon gate` use.
pub fn run_end(repo: &Path, run_id: RunId, status: RunStatus, json: bool) -> ExitCode {
    match end(repo, run_id, status) {
        Ok(ended) => {
            let progress = crate::progress_store::ProgressStore;
            if !json {
                println!(
                    "dispatch {} ended `{}` -> {}",
                    ended.run_id,
                    status_slug(ended.run.status),
                    ended.manifest_path.display()
                );
                println!("{}", progress.line());
            }
            let report = DispatchEndReport {
                run_id: ended.run_id.to_string(),
                manifest: ended.manifest_path.display().to_string(),
                status: status_slug(ended.run.status),
                ended_at: ended.run.ended_at,
                progress_store: Some(progress.location()),
            };
            crate::next::finish(
                repo,
                "runs end",
                &crate::next::Scope::Repo,
                false,
                json,
                &report,
            );
            ExitCode::SUCCESS
        }
        Err(err) => ExitCode::from(err.to_cli_error().emit("canon runs end", json)),
    }
}

// ─── s40 (`plan-vs-actual-diff`), task 2: `canon runs diff` ───

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::begin::begin_tests::{regime, repo_without_plan_sources, role};
    use crate::dispatch::begin::{DispatchBinding, DispatchMetadata, begin};

    #[test]
    fn ending_a_run_preserves_lineage_bytes() {
        let tmp = repo_without_plan_sources();
        let metadata = DispatchMetadata {
            provider: Some("provider".into()),
            model: Some("model".into()),
            skill_id: Some("skill".into()),
            skill_digest: Some("sha256:skill".into()),
            ..DispatchMetadata::default()
        };
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &metadata,
        )
        .expect("the dispatch begins");
        let lineage_before = serde_json::to_vec(begun.run.lineage.as_ref().unwrap()).unwrap();
        let ended = end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("the run closes");
        let lineage_after = serde_json::to_vec(ended.run.lineage.as_ref().unwrap()).unwrap();
        assert_eq!(
            lineage_after, lineage_before,
            "runs end must only change lifecycle fields"
        );
        let round_tripped: Run =
            serde_json::from_str(&std::fs::read_to_string(&ended.manifest_path).unwrap()).unwrap();
        assert_eq!(round_tripped.lineage, ended.run.lineage);
    }

    #[test]
    fn beginning_then_ending_lands_a_terminal_status_and_an_ended_at() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        assert_eq!(
            begun.run.status,
            RunStatus::Running,
            "begin mints a Running run"
        );
        assert!(begun.run.ended_at.is_none(), "a begun run is not closed");

        let ended =
            end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("a running run closes");
        assert_eq!(ended.run.status, RunStatus::Succeeded);
        let ended_at = ended.run.ended_at.expect("end always stamps ended_at");
        assert!(
            ended_at >= begun.run.started_at,
            "a run cannot end before it started"
        );

        let manifest = std::fs::read_to_string(&ended.manifest_path)
            .expect("the manifest was rewritten in place");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(round_tripped.status, RunStatus::Succeeded);
        assert_eq!(round_tripped.ended_at, Some(ended_at));
        assert_eq!(
            round_tripped.run_id, begun.run_id,
            "end rewrites the SAME manifest, never a new one"
        );
    }

    #[test]
    fn ending_an_unknown_run_fails_loud_naming_the_id_and_the_path() {
        let tmp = repo_without_plan_sources();
        let missing = RunId::new();
        let err = end(tmp.path(), missing, RunStatus::Succeeded)
            .expect_err("a run that was never begun cannot be ended");

        assert!(
            matches!(err, DispatchError::NoSuchRun { .. }),
            "expected NoSuchRun, got {err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains(&missing.to_string()),
            "the message must name the id: {message}"
        );
        assert!(
            message.contains(DISPATCH_DIR),
            "the message must name the path consulted: {message}"
        );
        assert!(err.is_usage());
    }

    /// `ended_at` is provenance: the second close must fail AND the
    /// first close must survive it untouched.
    #[test]
    fn ending_an_already_ended_run_fails_loud_and_preserves_the_first_close() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let first =
            end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("the first close succeeds");

        let err = end(tmp.path(), begun.run_id, RunStatus::Failed)
            .expect_err("a second close must be rejected");
        assert!(
            matches!(err, DispatchError::AlreadyEnded { .. }),
            "expected AlreadyEnded, got {err:?}"
        );
        assert!(
            err.to_string().contains("succeeded"),
            "the message must name the status already recorded: {err}"
        );
        assert!(err.is_usage());

        let manifest = std::fs::read_to_string(&first.manifest_path)
            .expect("the manifest survives the rejected close");
        let round_tripped: Run =
            serde_json::from_str(&manifest).expect("the manifest deserializes as a Run");
        assert_eq!(
            round_tripped.status,
            RunStatus::Succeeded,
            "the rejected close must not have rewritten the status"
        );
        assert_eq!(
            round_tripped.ended_at, first.run.ended_at,
            "the rejected close must not have rewritten ended_at"
        );
    }

    /// The close lock file [`end`] locks, by the same construction
    /// [`EndLock::acquire`] uses.
    fn lock_path_for(repo: &Path, run_id: RunId) -> PathBuf {
        repo.join(DISPATCH_DIR).join(format!("{run_id}.json.lock"))
    }

    /// The environment variable that turns [`hold_the_close_lock_helper`] into the holder of a lock.
    const HOLD_ENV: &str = "CANON_TEST_HOLD_CLOSE_LOCK";

    /// The process that holds the OS lock of `lock` until it is killed: this test binary again, which runs only [`hold_the_close_lock_helper`].
    /// The holder is another process, never a [`FileLock`] of this one: a test thread of this process that forks while the lock is held shares
    /// its descriptor until the child has exec'd, so the lock would outlive the holder's drop for a moment and the next close would find it held.
    fn spawn_close_lock_holder(lock: &Path) -> std::process::Child {
        use std::io::{BufRead as _, BufReader};
        use std::process::{Command, Stdio};
        let mut child = Command::new(std::env::current_exe().expect("this test binary"))
            .args([
                "--exact",
                "dispatch::end::tests::hold_the_close_lock_helper",
                "--nocapture",
                "--test-threads",
                "1",
            ])
            .env(HOLD_ENV, lock)
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn the holder");
        let mut lines = BufReader::new(child.stdout.take().expect("the holder's stdout")).lines();
        loop {
            let line = lines
                .next()
                .expect("the holder says it holds the lock")
                .expect("read the holder's stdout");
            if line.ends_with("HELD") {
                break;
            }
        }
        child
    }

    /// Not a test: when `CANON_TEST_HOLD_CLOSE_LOCK` names a file this takes its OS lock, says so and waits to be killed.
    #[test]
    fn hold_the_close_lock_helper() {
        let Some(path) = std::env::var_os(HOLD_ENV) else {
            return;
        };
        let _lock = FileLock::acquire(Path::new(&path), Duration::ZERO).expect("take the lock");
        println!("HELD");
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    /// BLOCKER regression (`ReviewDispatch`): the close was a
    /// read/check/write TOCTOU, so two concurrent `runs end` runs
    /// could both observe `ended_at: None` and both write, the later
    /// silently replacing the first terminal status and timestamp.
    /// A close in flight is now visible to the second process, which
    /// refuses rather than overwrites — and refuses without touching a
    /// byte of the manifest.
    #[test]
    fn a_close_already_in_flight_blocks_a_second_end_instead_of_overwriting_it() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let before = std::fs::read(&begun.manifest_path).expect("the begun manifest");

        // Stand in for the other process: it holds the OS lock across
        // its own read -> validate -> replace.
        let lock = lock_path_for(tmp.path(), begun.run_id);
        let mut holder = spawn_close_lock_holder(&lock);

        let err = end(tmp.path(), begun.run_id, RunStatus::Failed)
            .expect_err("a close already in flight must not be raced");
        assert!(
            matches!(err, DispatchError::EndInProgress { .. }),
            "expected EndInProgress, got {err:?}"
        );
        assert!(
            !err.is_usage(),
            "a concurrent close is retryable machinery, exit 1 — never a flag to fix"
        );
        assert_eq!(
            std::fs::read(&begun.manifest_path).expect("the manifest survives"),
            before,
            "a blocked close must not touch a byte"
        );

        // Once the holder is gone (killed: the OS lets go however the holder died) the close proceeds normally, and
        // leaves no lock file of its own behind.
        holder.kill().expect("stop the holder");
        holder.wait().expect("reap the holder");
        let ended = end(tmp.path(), begun.run_id, RunStatus::Failed)
            .expect("the close succeeds once the lock is free");
        assert_eq!(ended.run.status, RunStatus::Failed);
        assert!(
            !lock.exists(),
            "the lock file is removed on the success path"
        );
    }

    /// A lock file nobody holds (what a killed close leaves behind) blocks nothing: the close
    /// locks it, closes the run and removes it.
    #[test]
    fn an_unheld_lock_file_does_not_block_the_close() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let lock = lock_path_for(tmp.path(), begun.run_id);
        std::fs::write(&lock, b"").expect("leave the file a dead holder leaves");

        let ended = end(tmp.path(), begun.run_id, RunStatus::Succeeded)
            .expect("an unheld lock file blocks nothing");
        assert_eq!(ended.run.status, RunStatus::Succeeded);
        assert!(!lock.exists(), "the close removes the file it locked");
    }

    /// A rejected close must release the lock too — otherwise one bad
    /// `runs end` would wedge that run's manifest permanently.
    #[test]
    fn a_rejected_close_still_releases_the_lock() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        end(tmp.path(), begun.run_id, RunStatus::Succeeded).expect("the first close succeeds");

        end(tmp.path(), begun.run_id, RunStatus::Failed).expect_err("the second close is rejected");
        let lock = lock_path_for(tmp.path(), begun.run_id);
        assert!(
            !lock.exists(),
            "a rejected close must not leave its lock file behind"
        );
    }

    /// BLOCKER regression (`ReviewDispatch`): checking `ended_at`
    /// ALONE accepted an internally inconsistent manifest whose status
    /// was already terminal but whose timestamp was absent, stamping it
    /// with a fresh instant and inventing a close time for a run that
    /// did not close then. The predicate is the STATUS: only
    /// `running` (undated) is closeable.
    #[test]
    fn a_terminal_status_with_no_ended_at_is_not_a_closeable_run() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        // A hand edit / partial restore: terminal status, no timestamp.
        let mut inconsistent = begun.run.clone();
        inconsistent.status = RunStatus::Succeeded;
        inconsistent.ended_at = None;
        let body =
            serde_json::to_string_pretty(&inconsistent).expect("a Run is always serializable");
        std::fs::write(&begun.manifest_path, &body).expect("write the inconsistent manifest");

        let err = end(tmp.path(), begun.run_id, RunStatus::Failed)
            .expect_err("a terminal manifest is not a running run");
        assert!(
            matches!(err, DispatchError::NotRunning { .. }),
            "expected NotRunning, got {err:?}"
        );
        assert!(
            err.to_string().contains("succeeded"),
            "the message must name the status recorded: {err}"
        );
        assert!(
            err.is_usage(),
            "a manifest to repair is a fixable invocation, exit 2"
        );
        assert_eq!(
            std::fs::read_to_string(&begun.manifest_path).expect("the manifest survives"),
            body,
            "a rejected close must not touch a byte"
        );
    }

    /// A `pending` run was never dispatched live by this CLI, so it has
    /// no close to record either — the same one-transition predicate,
    /// exercised from the other side of `running`.
    #[test]
    fn a_pending_run_is_not_a_closeable_run() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let mut pending = begun.run.clone();
        pending.status = RunStatus::Pending;
        std::fs::write(
            &begun.manifest_path,
            serde_json::to_string_pretty(&pending).expect("serializable"),
        )
        .expect("write");

        let err = end(tmp.path(), begun.run_id, RunStatus::Succeeded)
            .expect_err("a pending run has no live dispatch to close");
        assert!(
            matches!(err, DispatchError::NotRunning { .. }),
            "expected NotRunning, got {err:?}"
        );
        assert!(err.to_string().contains("pending"), "{err}");
    }

    /// The filename is this side-channel's only index, so a manifest
    /// whose own `run_id` disagrees with it would have a terminal
    /// status stamped onto a run the operator never named.
    #[test]
    fn a_manifest_filed_under_another_run_id_is_not_closeable() {
        let tmp = repo_without_plan_sources();
        let begun = begin(
            tmp.path(),
            &role(),
            &regime(),
            "canon",
            &DispatchBinding::default(),
            &DispatchMetadata::default(),
        )
        .expect("the dispatch begins");
        let mut impostor = begun.run.clone();
        impostor.run_id = RunId::new();
        let body = serde_json::to_string_pretty(&impostor).expect("a Run is always serializable");
        std::fs::write(&begun.manifest_path, &body).expect("write the misfiled manifest");

        let err = end(tmp.path(), begun.run_id, RunStatus::Succeeded)
            .expect_err("a misfiled manifest must not be closed");
        assert!(
            matches!(err, DispatchError::RunIdMismatch { .. }),
            "expected RunIdMismatch, got {err:?}"
        );
        let message = err.to_string();
        assert!(
            message.contains(&begun.run_id.to_string()),
            "the message must name the id asked for: {message}"
        );
        assert!(
            message.contains(&impostor.run_id.to_string()),
            "the message must name the id found: {message}"
        );
        assert!(err.is_usage());
        assert_eq!(
            std::fs::read_to_string(&begun.manifest_path).expect("the manifest survives"),
            body,
            "a rejected close must not touch a byte"
        );
    }

    #[test]
    fn only_the_two_terminal_outcomes_parse_as_an_end_status() {
        assert_eq!(parse_run_status("succeeded"), Ok(RunStatus::Succeeded));
        assert_eq!(parse_run_status("failed"), Ok(RunStatus::Failed));
        for rejected in ["running", "pending", "aborted", "Succeeded", ""] {
            assert!(
                parse_run_status(rejected).is_err(),
                "{rejected:?} must not close a run"
            );
        }
    }
}
