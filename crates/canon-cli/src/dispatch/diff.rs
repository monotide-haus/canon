//! `canon runs diff`: the declared plan edges against the observed execution edges, classified and printed.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use canon_model::envelope::RecordKind;
use canon_model::ids::TaskId;
use schemars::JsonSchema;
use serde::Serialize;

use super::sources::{
    declared_edges, observed_edges, read_dispatch_manifests, read_kind, reconcile_runs,
};
use crate::context::resolve_repo_root;

/// How many edges of the plan-vs-actual diff fell into each class.
#[derive(Debug, Serialize, JsonSchema)]
pub struct EdgeCounts {
    pub satisfied: usize,
    #[serde(rename = "declared-not-observed")]
    pub declared_not_observed: usize,
    #[serde(rename = "observed-not-declared")]
    pub observed_not_declared: usize,
}

/// One edge of the plan-vs-actual diff.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EdgeEntry<'a> {
    pub from: &'a str,
    pub to: &'a str,
    /// `satisfied`, `declared-not-observed` or `observed-not-declared`.
    pub class: &'static str,
}

/// `canon runs diff`: the declared plan DAG against the observed execution graph.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DispatchDiffReport<'a> {
    /// Distinct edges the plan declares.
    pub declared: usize,
    /// Distinct edges the runs' lineage shows.
    pub observed: usize,
    pub counts: EdgeCounts,
    /// The union of both sides, one entry per distinct edge, in task order.
    pub edges: Vec<EdgeEntry<'a>>,
    pub notes: Vec<&'a str>,
}

impl crate::reports::Report for DispatchDiffReport<'_> {}

/// One directed edge between two plan tasks: `from` is the antecedent,
/// `to` the dependent — `from` is meant to precede `to` (s40
/// (`plan-vs-actual-diff`), task 2.1).
///
/// Both edge sets name the ANTECEDENT first, which is the only reason
/// they are comparable at all:
/// - DECLARED reads [`canon_model::records::Task::depends_on`]: a task
///   listing `A` among its own dependencies yields `A -> task`.
/// - OBSERVED reads a dispatch lineage hop: a child run's
///   [`Run::parent_run_id`](canon_model::records::Run::parent_run_id) resolves to the parent run's own
///   [`Run::task_id`](canon_model::records::Run::task_id), yielding `parent.task_id -> child.task_id`.
///
/// The DERIVED [`Ord`] is a lexicographic compare of the two id
/// strings and exists ONLY to give [`BTreeSet`] its identity and
/// dedup. It is never the order anything is rendered in — rendering
/// sorts by `edge_sort_key`, which reads `#1.2` before `#1.10`
/// exactly as `canon query --kind task` already does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskEdge {
    pub from: TaskId,
    pub to: TaskId,
}

/// Which of the two edge sets an edge turned up in (task 2.2). A named
/// class carried BY each edge, rather than three positionally-
/// meaningful lists, so the class travels with the edge into both
/// renderers and the `--json` `class` field can never disagree with
/// the heading an edge was printed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeClass {
    /// Declared by `Task.depends_on` AND observed in dispatch lineage:
    /// the plan held.
    Satisfied,
    /// The plan declares the ordering; nothing ever ran that way.
    DeclaredNotObserved,
    /// It ran that way; the plan never declared it. INFORMATION, never
    /// a violation — see [`run_diff`]'s never-gates contract.
    ObservedNotDeclared,
}

impl EdgeClass {
    /// Every class, in the order both renderers list them: the plan
    /// holding first, then the two ways it does not.
    pub const ALL: [EdgeClass; 3] = [
        EdgeClass::Satisfied,
        EdgeClass::DeclaredNotObserved,
        EdgeClass::ObservedNotDeclared,
    ];

    /// The report vocabulary — ONE set of strings shared by the human
    /// list headings, the `--json` per-edge `class` field, AND the
    /// `--json` `counts` object's own keys, so a consumer can index
    /// `counts[edge.class]` and the two renderings can never drift
    /// into two names for one class.
    pub fn as_str(self) -> &'static str {
        match self {
            EdgeClass::Satisfied => "satisfied",
            EdgeClass::DeclaredNotObserved => "declared-not-observed",
            EdgeClass::ObservedNotDeclared => "observed-not-declared",
        }
    }
}

/// One edge plus the class it fell into (task 2.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedEdge {
    pub edge: TaskEdge,
    pub class: EdgeClass,
}

/// The whole plan-vs-actual comparison (tasks 2.2/2.3) — what
/// [`diff`] produces and both renderers consume.
#[derive(Debug, Clone)]
pub struct PlanActualDiff {
    /// How many DISTINCT edges the declared side carried.
    pub declared: usize,
    /// How many DISTINCT edges the observed side carried.
    pub observed: usize,
    /// The UNION of the two sides: one entry per distinct edge, each
    /// carrying its own [`EdgeClass`], in ONE total, data-derived
    /// order (`edge_sort_key`). Filtering this by class PRESERVES
    /// that order, so every rendered per-class list is sorted by
    /// `(from, to)` without a second sort that could drift from it.
    pub edges: Vec<ClassifiedEdge>,
    /// Degrade diagnostics AND source disagreements: a tier that
    /// could not be read (`read_kind`), a dispatch manifest that
    /// would not parse (`read_dispatch_manifests`), and — s42
    /// (`close-the-open-loops`), task 1.3 — a `run_id` whose tier and
    /// manifest copies disagree ([`reconcile_runs`]). A degrade only
    /// NARROWS a side and a divergence narrows nothing at all; none
    /// is an error, and [`run_diff`] prints them on stderr and still
    /// exits `0`.
    pub notes: Vec<crate::json_out::Warning>,
}

impl PlanActualDiff {
    fn new(
        declared: BTreeSet<TaskEdge>,
        observed: BTreeSet<TaskEdge>,
        notes: Vec<crate::json_out::Warning>,
    ) -> Self {
        Self {
            declared: declared.len(),
            observed: observed.len(),
            edges: classify(&declared, &observed),
            notes,
        }
    }

    /// Every edge in `class`, in [`Self::edges`]' own total order.
    pub fn in_class(&self, class: EdgeClass) -> impl Iterator<Item = &TaskEdge> + '_ {
        self.edges
            .iter()
            .filter(move |classified| classified.class == class)
            .map(|classified| &classified.edge)
    }

    /// How many edges fell into `class`.
    pub fn count(&self, class: EdgeClass) -> usize {
        self.edges
            .iter()
            .filter(|classified| classified.class == class)
            .count()
    }
}

/// One task id's ordering key — named solely to keep
/// [`edge_sort_key`]'s signature under clippy's `type_complexity`
/// threshold.
type TaskSortKey = (String, Vec<u64>, String);

/// A task id's ordering key: `(owning change, task-number segments,
/// full id)`. The first two components are
/// [`crate::query::task_number_key`]'s — the SAME decomposition
/// `canon query --kind task` orders its rows by, extracted there
/// rather than re-derived here so a plan-graph edge and a plan-task
/// row can never sort by two different readings of one id.
///
/// The trailing full id makes the order TOTAL rather than merely
/// well-defined: the shared key drops any segment too large for a
/// `u64`, so two distinct ids can in principle tie on
/// `(change, segments)`, and a report whose row order then depends on
/// which of two tied edges happened to be visited first is not
/// reproducible.
fn task_sort_key(task: &TaskId) -> TaskSortKey {
    let (change, segments) = crate::query::task_number_key(task.as_str());
    (change, segments, task.as_str().to_string())
}

/// [`PlanActualDiff::edges`]' total order: `from`'s key, then `to`'s.
fn edge_sort_key(edge: &TaskEdge) -> (TaskSortKey, TaskSortKey) {
    (task_sort_key(&edge.from), task_sort_key(&edge.to))
}

/// Task 2.2: fold the two edge sets into ONE classified, totally
/// ordered list. The union is taken first and each class derived from
/// membership, so every distinct edge appears exactly once and no edge
/// can be double-counted as both satisfied and observed-only.
fn classify(declared: &BTreeSet<TaskEdge>, observed: &BTreeSet<TaskEdge>) -> Vec<ClassifiedEdge> {
    let mut edges: Vec<ClassifiedEdge> = declared
        .union(observed)
        .map(|edge| {
            let class = if !observed.contains(edge) {
                EdgeClass::DeclaredNotObserved
            } else if declared.contains(edge) {
                EdgeClass::Satisfied
            } else {
                EdgeClass::ObservedNotDeclared
            };
            ClassifiedEdge {
                edge: edge.clone(),
                class,
            }
        })
        .collect();
    edges.sort_by_cached_key(|classified| edge_sort_key(&classified.edge));
    edges
}

/// Build the plan-vs-actual comparison for `repo` (tasks 2.1/2.2):
/// DECLARED from every `Task`'s `depends_on`, OBSERVED from the `Run`s
/// the canonical tier holds RECONCILED (s42 task 1.3) against the
/// dispatch side-channel's manifests. Every read degrades rather than
/// fails, so this function is total — it always produces a report.
pub fn diff(repo: &Path) -> PlanActualDiff {
    let repo = resolve_repo_root(repo);
    let mut notes = Vec::new();
    let tasks = read_kind(&repo, RecordKind::Task, &mut notes);
    let tier_runs = read_kind(&repo, RecordKind::Run, &mut notes);
    let manifest_runs = read_dispatch_manifests(&repo, &mut notes);
    let runs = reconcile_runs(tier_runs, manifest_runs, &mut notes);
    PlanActualDiff::new(declared_edges(&tasks), observed_edges(&runs), notes)
}

/// The default human report: one counts line, then every class with
/// its own count and its edges (`(none)` when a class is empty, so the
/// three headings are always present and the shape never depends on
/// the data). [`PlanActualDiff::notes`] are NOT in here — [`run_diff`]
/// puts them on stderr, keeping stdout a clean report.
fn format_human(diff: &PlanActualDiff) -> String {
    let mut out = format!(
        "canon runs diff: declared={} observed={}",
        diff.declared, diff.observed
    );
    for class in EdgeClass::ALL {
        out.push_str(&format!(" {}={}", class.as_str(), diff.count(class)));
    }
    for class in EdgeClass::ALL {
        out.push_str(&format!("\n  {} ({}):", class.as_str(), diff.count(class)));
        let mut listed = false;
        for edge in diff.in_class(class) {
            listed = true;
            out.push_str(&format!("\n    {} -> {}", edge.from, edge.to));
        }
        if !listed {
            out.push_str("\n    (none)");
        }
    }
    out
}

/// `--json`: the same data as [`format_human`], in this stable shape.
/// Keys appear here in the order they actually serialize —
/// `serde_json::Map` is a `BTreeMap` in this workspace (no
/// `preserve_order` feature anywhere in the lockfile), so every object
/// is emitted in sorted key order, which is one more thing a consumer
/// diffing two reports can rely on:
///
/// ```text
/// {
///   "counts":   { "<class>": <count>, ... },   // every class, always
///   "declared": <count of distinct declared edges>,
///   "edges":    [ { "class": "<class>",
///                   "from": "<task_id>",
///                   "to": "<task_id>" }, ... ],
///   "notes":    [ "<degrade diagnostic>", ... ],
///   "observed": <count of distinct observed edges>
/// }
/// ```
///
/// `edges` is the UNION of both sides, one entry per distinct edge, in
/// [`PlanActualDiff::edges`]' own total order; grouping by class is a
/// filter, which is why no per-class array is duplicated here.
/// `counts` is keyed by the SAME [`EdgeClass::as_str`] vocabulary each
/// edge's `class` carries, so `counts[edge.class]` is a valid lookup.
fn diff_report(diff: &PlanActualDiff) -> DispatchDiffReport<'_> {
    DispatchDiffReport {
        declared: diff.declared,
        observed: diff.observed,
        counts: EdgeCounts {
            satisfied: diff.count(EdgeClass::Satisfied),
            declared_not_observed: diff.count(EdgeClass::DeclaredNotObserved),
            observed_not_declared: diff.count(EdgeClass::ObservedNotDeclared),
        },
        edges: diff
            .edges
            .iter()
            .map(|classified| EdgeEntry {
                from: classified.edge.from.as_str(),
                to: classified.edge.to.as_str(),
                class: classified.class.as_str(),
            })
            .collect(),
        notes: diff
            .notes
            .iter()
            .map(|note| note.message.as_str())
            .collect(),
    }
}

/// `canon runs diff [--repo <dir>] [--json]` (task 2.3): render the
/// DECLARED plan DAG against the OBSERVED execution graph.
///
/// # This REPORTS; it never gates
/// ALWAYS exits `0` on a successful read — there is exactly one return
/// value in this function and it is [`ExitCode::SUCCESS`]. A reader
/// will otherwise assume a `diff` command is a gate, so, explicitly:
/// an observed-not-declared edge is INFORMATION, not a violation.
/// canon records topology; it still does not schedule or execute from
/// it, so a run that took an undeclared path broke no rule canon
/// enforces. This is the same posture `canon divergences list` holds
/// — a read-only capability query over whatever is currently on the
/// ledger. `canon gate check` is where evidence is enforced.
///
/// An empty corpus is therefore a zero-edge report, not an error; so
/// is a corpus whose tiers cannot be read at all (`read_kind`
/// degrades each side independently and [`diff`] carries the reason
/// into [`PlanActualDiff::notes`], printed here on stderr so stdout
/// stays a clean report in both render modes). So, s42
/// (`close-the-open-loops`) task 1.3, is a run whose tier and
/// manifest copies DISAGREE: [`reconcile_runs`] reports it as a note
/// and this still exits `0`, because a stale copy of a record is a
/// fact to surface, not a rule anything broke.
pub fn run_diff(repo: &Path, json: bool) -> ExitCode {
    let report = diff(repo);
    if json {
        let coded: Vec<crate::json_out::Warning> = report
            .notes
            .iter()
            .map(|note| {
                crate::json_out::Warning::new(
                    &note.code,
                    format!("canon runs diff: {}", note.message),
                )
            })
            .collect();
        crate::json_out::data_with_meta(
            "runs diff",
            &diff_report(&report),
            crate::json_out::warnings_meta(&coded),
        );
        return ExitCode::SUCCESS;
    }
    for note in &report.notes {
        crate::human_err!("canon runs diff: {}", note.message);
    }
    println!("{}", format_human(&report));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use canon_model::envelope::{Actor, Envelope};
    use canon_model::ids::RunId;
    use canon_model::records::Run;
    use canon_model::records::RunStatus;
    use canon_model::RoleId;
    use chrono::Utc;
    use serde_json::Value;
    use tempfile::TempDir;

    use crate::dispatch::DISPATCH_DIR;

    /// A plan `Task` record's diff-relevant shape: its own id plus the
    /// ids it declares as antecedents.
    fn task(id: &str, depends_on: &[&str]) -> Value {
        serde_json::json!({ "task_id": id, "depends_on": depends_on })
    }

    /// A `Run` record's diff-relevant shape. Both `task_id` and
    /// `parent_run_id` are `Option` on the model AND
    /// `skip_serializing_if = "Option::is_none"`, so a run without one
    /// carries no key at all — which is exactly what passing `None`
    /// here reproduces, rather than a JSON `null` the real corpus
    /// never contains.
    fn run_record(run_id: &str, task_id: Option<&str>, parent_run_id: Option<&str>) -> Value {
        let mut record = serde_json::Map::new();
        record.insert("run_id".to_string(), Value::String(run_id.to_string()));
        if let Some(task_id) = task_id {
            record.insert("task_id".to_string(), Value::String(task_id.to_string()));
        }
        if let Some(parent_run_id) = parent_run_id {
            record.insert(
                "parent_run_id".to_string(),
                Value::String(parent_run_id.to_string()),
            );
        }
        Value::Object(record)
    }

    fn edge(from: &str, to: &str) -> TaskEdge {
        TaskEdge {
            from: TaskId::parse(from).expect("test task id"),
            to: TaskId::parse(to).expect("test task id"),
        }
    }

    /// A FULL `Run` manifest, exactly as [`begin`](super::begin::begin) writes one — the
    /// shape [`read_dispatch_manifests`] now demands, since a bare
    /// four-string object is precisely the invented-edge input its
    /// typed parse exists to refuse.
    fn run_manifest(run_id: RunId, task_id: Option<&str>, parent_run_id: Option<RunId>) -> Run {
        let actor = Actor::new(
            "canon".to_string(),
            RoleId::parse("implementer").expect("a literal role slug"),
        );
        let now = Utc::now();
        let run = Run::new(
            Envelope::current(RecordKind::Run, now, actor),
            run_id,
            None,
            task_id.map(|id| TaskId::parse(id).expect("test task id")),
            RunStatus::Running,
            now,
            None,
        );
        match parent_run_id {
            Some(parent) => run.with_parent_run_id(parent),
            None => run,
        }
    }

    /// Write `run` to the side-channel under `filename`, creating the
    /// directory on first use.
    fn write_manifest(repo: &Path, filename: &str, body: &str) {
        let manifests = repo.join(DISPATCH_DIR);
        std::fs::create_dir_all(&manifests).expect("side-channel dir");
        std::fs::write(manifests.join(filename), body).expect("write manifest");
    }

    /// A corpus carrying exactly one edge of each class: `c#1.1 ->
    /// c#1.2` declared and run, `c#2.1 -> c#2.2` declared only, and
    /// `c#3.1 -> c#3.2` run only.
    fn one_of_each_class() -> PlanActualDiff {
        let tasks = vec![task("c#1.2", &["c#1.1"]), task("c#2.2", &["c#2.1"])];
        let (satisfied_parent, satisfied_child) =
            (RunId::new().to_string(), RunId::new().to_string());
        let (undeclared_parent, undeclared_child) =
            (RunId::new().to_string(), RunId::new().to_string());
        let runs = vec![
            run_record(&satisfied_parent, Some("c#1.1"), None),
            run_record(
                &satisfied_child,
                Some("c#1.2"),
                Some(satisfied_parent.as_str()),
            ),
            run_record(&undeclared_parent, Some("c#3.1"), None),
            run_record(
                &undeclared_child,
                Some("c#3.2"),
                Some(undeclared_parent.as_str()),
            ),
        ];
        PlanActualDiff::new(declared_edges(&tasks), observed_edges(&runs), Vec::new())
    }

    #[test]
    fn a_declared_dependency_that_actually_ran_is_satisfied() {
        let tasks = vec![task("c#1.1", &[]), task("c#1.2", &["c#1.1"])];
        let (parent, child) = (RunId::new().to_string(), RunId::new().to_string());
        let runs = vec![
            run_record(&parent, Some("c#1.1"), None),
            run_record(&child, Some("c#1.2"), Some(parent.as_str())),
        ];

        let report = PlanActualDiff::new(declared_edges(&tasks), observed_edges(&runs), Vec::new());
        assert_eq!(
            report.edges,
            vec![ClassifiedEdge {
                edge: edge("c#1.1", "c#1.2"),
                class: EdgeClass::Satisfied
            }]
        );
        // One DISTINCT edge per side, and one union entry — a
        // satisfied edge is never double-counted.
        assert_eq!((report.declared, report.observed), (1, 1));
    }

    #[test]
    fn a_plan_dependency_nothing_ever_ran_is_declared_not_observed() {
        let tasks = vec![task("c#2.2", &["c#2.1"])];

        let report = PlanActualDiff::new(declared_edges(&tasks), observed_edges(&[]), Vec::new());
        assert_eq!(
            report.edges,
            vec![ClassifiedEdge {
                edge: edge("c#2.1", "c#2.2"),
                class: EdgeClass::DeclaredNotObserved
            }]
        );
        assert_eq!((report.declared, report.observed), (1, 0));
    }

    #[test]
    fn a_lineage_hop_the_plan_never_declared_is_observed_not_declared() {
        let (parent, child) = (RunId::new().to_string(), RunId::new().to_string());
        let runs = vec![
            run_record(&parent, Some("c#3.1"), None),
            run_record(&child, Some("c#3.2"), Some(parent.as_str())),
        ];

        let report = PlanActualDiff::new(declared_edges(&[]), observed_edges(&runs), Vec::new());
        assert_eq!(
            report.edges,
            vec![ClassifiedEdge {
                edge: edge("c#3.1", "c#3.2"),
                class: EdgeClass::ObservedNotDeclared
            }]
        );
        assert_eq!((report.declared, report.observed), (0, 1));
    }

    /// A parent and child run BOTH serving one task is a helper-agent
    /// spawn, not a dependency, and a task cannot be its own
    /// antecedent. Dropped on BOTH sides — kept on the declared side
    /// only, a plan's self-dependency would be reported forever as
    /// declared-not-observed.
    #[test]
    fn a_self_edge_is_dropped_by_both_sides() {
        let tasks = vec![task("c#4.1", &["c#4.1"])];
        let (parent, child) = (RunId::new().to_string(), RunId::new().to_string());
        let runs = vec![
            run_record(&parent, Some("c#4.1"), None),
            run_record(&child, Some("c#4.1"), Some(parent.as_str())),
        ];

        let report = PlanActualDiff::new(declared_edges(&tasks), observed_edges(&runs), Vec::new());
        assert!(
            report.edges.is_empty(),
            "a task is never its own antecedent: {:?}",
            report.edges
        );
        assert_eq!((report.declared, report.observed), (0, 0));
    }

    /// The shape of every run this repo currently holds: 5073 roots
    /// with neither field, 6 children with a parent but still no
    /// `task_id`. None of them can contribute an edge, and that is a
    /// normal empty observed side.
    #[test]
    fn runs_missing_either_field_contribute_no_observed_edge() {
        let unbound_root = RunId::new().to_string();
        let bound_root = RunId::new().to_string();
        let absent_parent = RunId::new().to_string();
        let runs = vec![
            // Neither field — the overwhelming single-agent case.
            run_record(&unbound_root, None, None),
            // Bound to a task, but its parent names no task, so the
            // FROM end of the edge is unknowable.
            run_record(
                &RunId::new().to_string(),
                Some("c#5.2"),
                Some(unbound_root.as_str()),
            ),
            // Bound to a task with no parent: a legitimate root
            // dispatch, usable as a parent but never a child.
            run_record(&bound_root, Some("c#5.1"), None),
            // A bound parent, but this child names no task, so the TO
            // end is unknowable.
            run_record(&RunId::new().to_string(), None, Some(bound_root.as_str())),
            // A parent_run_id naming a run that is not in the corpus
            // at all.
            run_record(
                &RunId::new().to_string(),
                Some("c#5.3"),
                Some(absent_parent.as_str()),
            ),
        ];

        assert!(observed_edges(&runs).is_empty());
    }

    #[test]
    fn an_empty_corpus_reports_zero_edges_and_still_succeeds() {
        // No `canon.yaml` and no `.canon` at all: both stores read as empty, which is the
        // barest corpus this command can meet, and it still reports.
        let dir = TempDir::new().expect("tempdir");

        let report = diff(dir.path());
        assert!(report.edges.is_empty());
        assert_eq!((report.declared, report.observed), (0, 0));
        assert!(
            report.notes.is_empty(),
            "nothing is unreadable, so nothing degrades: {:?}",
            report.notes
        );
        assert_eq!(
            format_human(&report),
            "canon runs diff: declared=0 observed=0 satisfied=0 declared-not-observed=0 observed-not-declared=0\
             \n  satisfied (0):\
             \n    (none)\
             \n  declared-not-observed (0):\
             \n    (none)\
             \n  observed-not-declared (0):\
             \n    (none)"
        );
        // `run_diff` has exactly ONE return value and it is
        // `ExitCode::SUCCESS` (`ExitCode` is not comparable, so the
        // never-gates contract is structural); exercise both renderers
        // to prove neither panics on the all-empty case.
        let _ = run_diff(dir.path(), false);
        let _ = run_diff(dir.path(), true);
    }

    #[test]
    fn the_human_report_leads_with_counts_then_lists_every_class() {
        assert_eq!(
            format_human(&one_of_each_class()),
            "canon runs diff: declared=2 observed=2 satisfied=1 declared-not-observed=1 observed-not-declared=1\
             \n  satisfied (1):\
             \n    c#1.1 -> c#1.2\
             \n  declared-not-observed (1):\
             \n    c#2.1 -> c#2.2\
             \n  observed-not-declared (1):\
             \n    c#3.1 -> c#3.2"
        );
    }

    #[test]
    fn the_json_shape_keys_counts_by_the_same_class_vocabulary_each_edge_carries() {
        let payload: Value = serde_json::to_value(diff_report(&one_of_each_class()))
            .expect("--json emits valid JSON");

        assert_eq!(payload["declared"], 2);
        assert_eq!(payload["observed"], 2);
        assert_eq!(payload["notes"], serde_json::json!([]));
        assert_eq!(
            payload["edges"],
            serde_json::json!([
                { "from": "c#1.1", "to": "c#1.2", "class": "satisfied" },
                { "from": "c#2.1", "to": "c#2.2", "class": "declared-not-observed" },
                { "from": "c#3.1", "to": "c#3.2", "class": "observed-not-declared" },
            ])
        );
        // `counts[edge.class]` is a valid lookup: the counts object is
        // keyed by the SAME strings the per-edge `class` field carries.
        for edge in payload["edges"].as_array().expect("edges is an array") {
            let class = edge["class"].as_str().expect("class is a string");
            assert_eq!(
                payload["counts"][class], 1,
                "counts is not keyed by `{class}`"
            );
        }
    }

    /// Determinism is not "a sort ran": it is that the SAME logical
    /// corpus, constructed in two different input orders, renders
    /// byte-identically — and in the task-NUMBER order `canon query
    /// --kind task` uses, never a lexicographic one.
    #[test]
    fn ordering_is_total_and_independent_of_input_order() {
        let (root, child) = (RunId::new().to_string(), RunId::new().to_string());
        let forward_tasks = vec![
            task("c#1.2", &["c#1.1"]),
            task("c#1.10", &["c#1.2"]),
            task("c#2.1", &["c#1.10"]),
        ];
        let forward_runs = vec![
            run_record(&root, Some("c#1.1"), None),
            run_record(&child, Some("c#1.2"), Some(root.as_str())),
        ];
        let reverse_tasks: Vec<Value> = forward_tasks.iter().rev().cloned().collect();
        let reverse_runs: Vec<Value> = forward_runs.iter().rev().cloned().collect();

        let forward = PlanActualDiff::new(
            declared_edges(&forward_tasks),
            observed_edges(&forward_runs),
            Vec::new(),
        );
        let reverse = PlanActualDiff::new(
            declared_edges(&reverse_tasks),
            observed_edges(&reverse_runs),
            Vec::new(),
        );
        assert_eq!(format_human(&forward), format_human(&reverse));
        assert_eq!(
            serde_json::to_string(&diff_report(&forward)).unwrap(),
            serde_json::to_string(&diff_report(&reverse)).unwrap()
        );

        let rendered: Vec<String> = forward
            .edges
            .iter()
            .map(|classified| format!("{} -> {}", classified.edge.from, classified.edge.to))
            .collect();
        assert_eq!(
            rendered,
            vec![
                "c#1.1 -> c#1.2".to_string(),
                "c#1.2 -> c#1.10".to_string(),
                "c#1.10 -> c#2.1".to_string()
            ],
            "`#1.2` sorts before `#1.10`; a lexicographic compare would order them the other way"
        );
    }

    /// A live `canon runs create` manifest lands in the private
    /// side-channel, NOT the canonical tier ([`begin`](super::begin::begin)'s own module
    /// doc), and no reconciliation step folds it in yet — so a diff
    /// that read only the tier would report zero observed edges no
    /// matter how many runs were dispatched with `--task`.
    #[test]
    fn dispatch_side_channel_manifests_are_read_as_runs() {
        let dir = TempDir::new().expect("tempdir");
        let (parent, child) = (RunId::new(), RunId::new());
        for run in [
            run_manifest(parent, Some("c#6.1"), None),
            run_manifest(child, Some("c#6.2"), Some(parent)),
        ] {
            write_manifest(
                dir.path(),
                &format!("{}.json", run.run_id),
                &serde_json::to_string(&run).expect("manifest"),
            );
        }
        // A file that is not JSON at all is skipped WITH a note, never
        // aborting the read.
        write_manifest(dir.path(), "torn.json", "{not json");

        let mut notes = Vec::new();
        let runs = read_dispatch_manifests(dir.path(), &mut notes);
        assert_eq!(runs.len(), 2);
        assert_eq!(
            notes.len(),
            1,
            "the torn manifest is the only note: {notes:?}"
        );
        assert_eq!(
            observed_edges(&runs),
            BTreeSet::from([edge("c#6.1", "c#6.2")])
        );
    }

    /// [`observed_edges`] reads four strings off a record, so untyped
    /// admission let ANY syntactically valid JSON object carrying them
    /// mint an execution edge — a hand-written note, a stray export, a
    /// half-written tool scratch file — indistinguishable in the
    /// report from a real dispatch and with no diagnostic at all. The
    /// typed `Run` parse is the admission bar.
    #[test]
    fn non_run_json_in_the_side_channel_cannot_invent_an_observed_edge() {
        let dir = TempDir::new().expect("tempdir");
        let (parent, child) = (RunId::new().to_string(), RunId::new().to_string());
        // Exactly the four strings the edge builder reads, in valid
        // JSON — and nothing else a `Run` requires.
        for (run_id, task_id, parent_run_id) in [
            (&parent, "c#7.1", None),
            (&child, "c#7.2", Some(parent.as_str())),
        ] {
            let record = run_record(run_id, Some(task_id), parent_run_id);
            write_manifest(
                dir.path(),
                &format!("{run_id}.json"),
                &serde_json::to_string(&record).expect("record"),
            );
        }

        let mut notes = Vec::new();
        let runs = read_dispatch_manifests(dir.path(), &mut notes);
        assert!(
            runs.is_empty(),
            "a bare four-string object is not a Run: {runs:?}"
        );
        assert!(
            observed_edges(&runs).is_empty(),
            "non-Run JSON must not mint an edge"
        );
        assert_eq!(notes.len(), 2, "each rejected file is named: {notes:?}");
    }

    /// The filename is this side-channel's only index ([`end`](super::end::end) resolves
    /// a close through it), so a manifest copied or renamed under
    /// another id is ambiguous evidence — counted, it would attribute
    /// one run's task binding to a second run id and mint an edge that
    /// never ran.
    #[test]
    fn a_manifest_filed_under_the_wrong_run_id_is_skipped_with_a_note() {
        let dir = TempDir::new().expect("tempdir");
        let (parent, child) = (RunId::new(), RunId::new());
        let parent_run = run_manifest(parent, Some("c#8.1"), None);
        write_manifest(
            dir.path(),
            &format!("{parent}.json"),
            &serde_json::to_string(&parent_run).expect("manifest"),
        );
        // A real `Run`, but copied under a run id that is not its own.
        let impostor = run_manifest(child, Some("c#8.2"), Some(parent));
        write_manifest(
            dir.path(),
            &format!("{}.json", RunId::new()),
            &serde_json::to_string(&impostor).expect("manifest"),
        );

        let mut notes = Vec::new();
        let runs = read_dispatch_manifests(dir.path(), &mut notes);
        assert_eq!(
            runs.len(),
            1,
            "only the correctly-filed manifest is admitted: {runs:?}"
        );
        assert!(
            observed_edges(&runs).is_empty(),
            "the misfiled child must contribute no edge"
        );
        assert_eq!(notes.len(), 1, "the misfiled manifest is named: {notes:?}");
    }

    /// A directory that cannot be listed is NOT the same fact as a
    /// directory that was never created: the first makes every live
    /// observed edge vanish, and reporting it as a clean zero-edge
    /// diff is a silent, unattributable data loss.
    ///
    /// The unlistable case here is a `.canon/dispatch` that exists as
    /// a regular FILE — the one `read_dir` failure reproducible on
    /// every platform and under every uid (a dropped read bit is a
    /// no-op for root, so it would silently stop testing anything in a
    /// container).
    #[test]
    fn an_unlistable_side_channel_degrades_with_a_note_not_in_silence() {
        // An ABSENT directory stays the silent normal case.
        let absent = TempDir::new().expect("tempdir");
        let mut absent_notes = Vec::new();
        assert!(read_dispatch_manifests(absent.path(), &mut absent_notes).is_empty());
        assert!(
            absent_notes.is_empty(),
            "never-dispatched-here is not a degrade: {absent_notes:?}"
        );

        let dir = TempDir::new().expect("tempdir");
        std::fs::create_dir_all(dir.path().join(".canon")).expect("the .canon dir");
        std::fs::write(dir.path().join(DISPATCH_DIR), b"not a directory")
            .expect("occupy the side-channel path");

        let mut notes = Vec::new();
        let runs = read_dispatch_manifests(dir.path(), &mut notes);
        assert!(runs.is_empty());
        assert_eq!(
            notes.len(),
            1,
            "an unlistable side-channel is reported, never silent: {notes:?}"
        );
    }
}
