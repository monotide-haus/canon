//! What `canon runs diff` reads: the plan's declared edges and the runs of the tier and the side-channel, reconciled.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use canon_model::envelope::RecordKind;
use canon_model::ids::{RunId, TaskId};
use canon_model::records::Run;
use serde_json::Value;

use super::diff::TaskEdge;
use super::DISPATCH_DIR;

fn str_field<'a>(record: &'a Value, field: &str) -> Option<&'a str> {
    record.get(field).and_then(Value::as_str)
}

/// `record`'s `field` as a [`TaskId`], or `None`. An id that does not
/// parse is DROPPED, never `unwrap()`ed: these records come off disk
/// or out of a foreign plan import, so a malformed id is a corpus fact
/// the report must survive, not a caller-contract violation.
fn task_id_field(record: &Value, field: &str) -> Option<TaskId> {
    str_field(record, field).and_then(|s| TaskId::parse(s).ok())
}

/// The DECLARED edge set (task 2.1): one `dep -> task` edge for every
/// entry in every task's own `depends_on`.
///
/// A self-edge (`dep == task`) is dropped. A task cannot be its own
/// antecedent, so such an entry declares nothing; dropping it here as
/// well as on the observed side keeps the two sides SYMMETRIC — were
/// it kept only here, a plan's self-dependency would be reported
/// forever as declared-not-observed, since [`observed_edges`] can
/// never produce the matching edge to satisfy it.
pub(crate) fn declared_edges(tasks: &[Value]) -> BTreeSet<TaskEdge> {
    let mut edges = BTreeSet::new();
    for task in tasks {
        let Some(to) = task_id_field(task, "task_id") else {
            continue;
        };
        let Some(depends_on) = task.get("depends_on").and_then(Value::as_array) else {
            continue;
        };
        for dep in depends_on {
            let Some(from) = dep.as_str().and_then(|s| TaskId::parse(s).ok()) else {
                continue;
            };
            if from == to {
                continue;
            }
            edges.insert(TaskEdge {
                from,
                to: to.clone(),
            });
        }
    }
    edges
}

/// The OBSERVED edge set (task 2.1): one `parent.task_id ->
/// child.task_id` edge per run carrying BOTH a `task_id` and a
/// `parent_run_id` whose parent itself names a task.
///
/// A run missing EITHER field contributes no edge as a child — which,
/// on this repo today, is every one of its 5079 ingested runs
/// (`task_id` on 0 of them). That is a legitimately EMPTY observed
/// side and a normal zero-edge report, never an error: only
/// `canon runs create --task` binds a plan task to a run. A run missing
/// only `parent_run_id` is still usable as a PARENT — a root dispatch
/// bound to a task is exactly the far end of the first edge.
///
/// A self-edge (parent and child on the same task) is dropped: that is
/// one task spawning a helper agent, execution detail rather than a
/// dependency. See [`declared_edges`] for why the declared side drops
/// it too.
pub(crate) fn observed_edges(runs: &[Value]) -> BTreeSet<TaskEdge> {
    // run_id -> the task that run served, for every run that names
    // one. Since s42 (`close-the-open-loops`) [`reconcile_runs`] has
    // already collapsed the two sources to one record per `run_id`
    // before this runs, so no `run_id` can appear twice here; the
    // first-writer-wins `or_insert` is kept as the total, order-free
    // rule for a caller that hands over an unreconciled list
    // (`tests` builds such lists directly).
    let mut task_of: BTreeMap<&str, TaskId> = BTreeMap::new();
    for run in runs {
        let (Some(run_id), Some(task)) = (str_field(run, "run_id"), task_id_field(run, "task_id"))
        else {
            continue;
        };
        task_of.entry(run_id).or_insert(task);
    }

    let mut edges = BTreeSet::new();
    for run in runs {
        let Some(to) = task_id_field(run, "task_id") else {
            continue;
        };
        let Some(parent_run_id) = str_field(run, "parent_run_id") else {
            continue;
        };
        let Some(from) = task_of.get(parent_run_id) else {
            continue;
        };
        if *from == to {
            continue;
        }
        edges.insert(TaskEdge {
            from: from.clone(),
            to,
        });
    }
    edges
}

/// Read `kind`'s records through the SAME path `canon query --kind <k>`
/// uses ([`crate::query::run`]: the store read and its progress-db
/// supersession fold), never a second read convention for one kind.
///
/// A store that cannot be opened degrades THIS SIDE ONLY to empty,
/// with a note — not a new error path. A diff over half the
/// corpus is still a useful report, and aborting would turn a
/// read-only surface into a failure mode over a condition it does not
/// own.
pub(crate) fn read_kind(
    repo: &Path,
    kind: RecordKind,
    notes: &mut Vec<crate::json_out::Warning>,
) -> Vec<Value> {
    match crate::query::run(repo, kind, None, None, None, None, false) {
        Ok(outcome) => outcome.records.into_iter().map(|record| record.0).collect(),
        Err(err) => {
            notes.push(crate::json_out::Warning::new(
                "DISPATCH_DIFF_RECORDS_UNAVAILABLE",
                format!(
                    "`{}` records unavailable ({err}) — that side of the diff is empty",
                    kind.as_str()
                ),
            ));
            Vec::new()
        }
    }
}

/// Read `<repo>/.canon/dispatch/*.json` (this module's own private
/// side-channel, [`DISPATCH_DIR`]) as additional `Run` manifests.
///
/// A FALLBACK since s42 (`close-the-open-loops`, task 1.3), not the
/// primary source it used to be: [`begin`](super::begin::begin)/[`end`](super::end::end) now persist the
/// `Run` into `.canon/progress.db`, so [`read_kind`] sees a dispatched
/// run like any other record. The directory is still read, because
/// two populations of run exist that the store does not hold — a run
/// dispatched BEFORE s42, and a run whose manifest outlived its
/// store row — and a dispatched run is still the
/// only run that carries a `task_id` at all, so dropping this side
/// would silently empty the observed half of the diff for exactly
/// those repos. [`reconcile_runs`] decides what happens where both
/// sources answer for one `run_id`.
///
/// # Every degrade is NAMED, and only `Run` bytes get in
/// Paths are sorted so the scan order is data-derived rather than
/// directory order, and so are the notes this produces.
///
/// An ABSENT directory is the ordinary never-dispatched-here case and
/// produces no note. Any OTHER `read_dir` failure (a permission
/// change, a mount that went away) does produce one: silently
/// returning empty there is indistinguishable from "nothing was ever
/// dispatched", so every live observed edge would vanish from the
/// report with no diagnostic at all.
///
/// Each file is deserialized as a TYPED [`Run`], never as a bare
/// `serde_json::Value`. [`observed_edges`] reads four strings off a
/// record; against untyped JSON, any hand-written or stray file in
/// this directory that happens to carry `run_id`/`task_id`/
/// `parent_run_id` would invent an edge indistinguishable from a real
/// dispatch. The typed parse makes the whole `Run` shape the
/// admission bar. The manifest's own `run_id` must ALSO agree with the
/// filename it is filed under — the filename is this side-channel's
/// only index ([`end`](super::end::end) resolves a close through it), so a copied or
/// renamed manifest is ambiguous evidence, not extra evidence.
///
/// Anything skipped — an unreadable entry, a non-`Run` body, a
/// misfiled `run_id` — is skipped WITH a note. Notes reach stderr via
/// [`run_diff`](super::diff::run_diff); the report itself still succeeds, because this is a
/// read-only surface that degrades rather than gates.
pub(crate) fn read_dispatch_manifests(
    repo: &Path,
    notes: &mut Vec<crate::json_out::Warning>,
) -> Vec<Value> {
    let dir = repo.join(DISPATCH_DIR);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            notes.push(crate::json_out::Warning::new(
                "DISPATCH_MANIFEST_UNREADABLE",
                format!("dispatch side-channel {} could not be listed ({e}) — no live dispatch run contributes an observed edge", dir.display()),
            ));
            return Vec::new();
        }
    };

    let mut paths: Vec<PathBuf> = Vec::new();
    // Collected and sorted rather than pushed straight through: a
    // dirent error carries no path, so directory-iteration order is
    // the only order available and it is not data-derived.
    let mut entry_errors: Vec<String> = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    paths.push(path);
                }
            }
            Err(e) => entry_errors.push(format!(
                "a dispatch side-channel entry under {} could not be read ({e}) — skipped",
                dir.display()
            )),
        }
    }
    paths.sort();
    entry_errors.sort();
    notes.extend(
        entry_errors
            .into_iter()
            .map(|note| crate::json_out::Warning::new("DISPATCH_MANIFEST_UNREADABLE", note)),
    );

    let mut runs = Vec::with_capacity(paths.len());
    for path in paths {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                notes.push(crate::json_out::Warning::new(
                    "DISPATCH_MANIFEST_UNREADABLE",
                    format!(
                        "unreadable dispatch manifest {} ({e}) — skipped",
                        path.display()
                    ),
                ));
                continue;
            }
        };
        let run: Run = match serde_json::from_str(&text) {
            Ok(run) => run,
            Err(e) => {
                notes.push(crate::json_out::Warning::new(
                    "DISPATCH_MANIFEST_UNREADABLE",
                    format!(
                        "dispatch manifest {} is not a readable Run record ({e}) — skipped",
                        path.display()
                    ),
                ));
                continue;
            }
        };
        let filed_under = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| RunId::parse(stem).ok());
        if filed_under != Some(run.run_id) {
            notes.push(crate::json_out::Warning::new(
                "DISPATCH_MANIFEST_MISMATCH",
                format!("dispatch manifest {} records run_id `{}` but is not filed under that id — skipped rather than counted as an observed run", path.display(), run.run_id),
            ));
            continue;
        }
        match serde_json::to_value(&run) {
            Ok(value) => runs.push(value),
            // Structurally unreachable (`Run`'s fields are all
            // string-keyed), but a `.expect()` on artifact-derived
            // content is exactly what this read-only surface must not
            // do — degrade with a note instead.
            Err(e) => notes.push(crate::json_out::Warning::new(
                "DISPATCH_MANIFEST_UNREADABLE",
                format!(
                    "dispatch manifest {} will not re-serialize ({e}) — skipped",
                    path.display()
                ),
            )),
        }
    }
    runs
}

/// Fold the two run sources into ONE run per `run_id` (s42 task 1.3):
/// the TIER's copy wins, the side-channel manifest fills in a
/// `run_id` the tier does not hold, and a `run_id` both sources carry
/// with DIFFERENT content produces a note naming the fields that
/// disagree.
///
/// # Why prefer the tier, and why say so out loud
/// The tier is the reconciled record every other canon reader
/// (`canon query --kind run`, the DuckDB marts, the funnel) already
/// resolves through, and its rows have been through
/// `crate::query`'s supersession fold — so preferring it is what
/// keeps `canon runs diff` agreeing with every other surface
/// rather than being a fourth opinion.
///
/// But preferring SILENTLY is what produced the funnel/burn-down
/// confusion s42 exists to close: the two sources disagreeing is a
/// real, diagnosable state — a close whose tier write degraded leaves
/// the tier holding `status: running` while the manifest holds
/// `succeeded` — and a report that quietly showed one of them gave an
/// operator no way to find out. So the divergence is REPORTED, in
/// `notes`, with the differing field names, and the report still
/// succeeds: this surface degrades and informs, it never gates
/// ([`run_diff`](super::diff::run_diff)).
///
/// # Determinism
/// Keyed by a `BTreeMap` over the `run_id` string, so the output is
/// ordered by run id rather than by which source was scanned first,
/// and each divergence note lists its differing field names sorted —
/// both orders are functions of the data alone. A record carrying no
/// string `run_id` cannot be keyed and is passed through unchanged
/// (it contributes no edge either way: [`observed_edges`] needs the
/// field); it is never dropped, because narrowing a corpus silently
/// is the failure this whole function exists to avoid.
///
/// `tier` holds at most one entry per `run_id` by construction —
/// `read_kind` goes through `crate::query::run`, whose fold reduces a
/// kind's versions to one winner per natural key — and `manifests`
/// likewise, since a manifest is filed under (and re-checked against)
/// its own `run_id`. A duplicate arriving anyway keeps the FIRST and
/// notes the rest, rather than letting scan order pick.
pub(crate) fn reconcile_runs(
    tier: Vec<Value>,
    manifests: Vec<Value>,
    notes: &mut Vec<crate::json_out::Warning>,
) -> Vec<Value> {
    /// One `run_id`'s winning record plus the source it came from —
    /// named so the divergence note can say WHICH copy is being
    /// reported, rather than a bare bool.
    struct Winner {
        record: Value,
        source: &'static str,
    }

    let mut by_run: BTreeMap<String, Winner> = BTreeMap::new();
    let mut unkeyed: Vec<Value> = Vec::new();
    let mut divergences: Vec<String> = Vec::new();

    // Tier first so it is the incumbent every manifest is compared
    // against; the manifest pass below never replaces one.
    for (source, records) in [("tier", tier), ("dispatch manifest", manifests)] {
        for record in records {
            // Keyed in its own statement, so the shared borrow of
            // `record` is over before either branch below MOVES it —
            // a `let ... else` on the borrow directly would keep the
            // initializer's temporaries alive across the `else`.
            let keyed = str_field(&record, "run_id").map(std::string::ToString::to_string);
            let Some(run_id) = keyed else {
                unkeyed.push(record);
                continue;
            };
            if let Some(incumbent) = by_run.get(&run_id) {
                if incumbent.record != record {
                    divergences.push(format!(
                        "run `{run_id}` differs between its {} copy (used) and its {source} copy (ignored) on: {} — the two sources are out of sync; re-run `canon runs end` to bring them back together",
                        incumbent.source,
                        describe_divergence(&incumbent.record, &record)
                    ));
                }
                continue;
            }
            by_run.insert(run_id, Winner { record, source });
        }
    }

    // Sorted: `divergences` is built in (tier, then manifest) scan
    // order, which is `BTreeMap` order for neither source.
    divergences.sort();
    notes.extend(
        divergences
            .into_iter()
            .map(|note| crate::json_out::Warning::new("DISPATCH_RUN_COPIES_DIVERGE", note)),
    );

    let mut runs: Vec<Value> = by_run.into_values().map(|winner| winner.record).collect();
    runs.append(&mut unkeyed);
    runs
}

/// The sorted, comma-joined names of the top-level fields two records
/// for one `run_id` disagree on — the payload of a
/// [`reconcile_runs`] divergence note.
///
/// Field NAMES, never values: a `Run` carries a whole
/// `injected_guidance` snapshot, and pasting two copies of it into a
/// stderr note would bury the one fact an operator needs (WHICH
/// fields moved) under kilobytes of strategy text. A field present in
/// one record and absent in the other counts as differing, which is
/// how a manifest closed while the tier still says `running` reports
/// `ended_at` alongside `at`/`status`.
///
/// A non-object record (structurally impossible for a `Run`, but
/// these values come off disk and out of a tier) yields
/// `"the whole record"` rather than an empty list, so a note can
/// never claim a divergence with nothing named.
fn describe_divergence(left: &Value, right: &Value) -> String {
    let (Some(left), Some(right)) = (left.as_object(), right.as_object()) else {
        return "the whole record".to_string();
    };
    let differing: BTreeSet<&str> = left
        .keys()
        .chain(right.keys())
        .map(std::string::String::as_str)
        .filter(|field| left.get(*field) != right.get(*field))
        .collect();
    if differing.is_empty() {
        // Two objects that compare unequal must differ on some key,
        // so this is unreachable — but a note reading "differs on: "
        // would be worse than one that says it could not tell.
        return "no field (the two bodies compare unequal but share every field)".to_string();
    }
    differing.into_iter().collect::<Vec<_>>().join(", ")
}
