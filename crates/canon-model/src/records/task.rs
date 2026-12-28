//! The task record: one item of a change's plan, with the scenarios and tasks it names.

use crate::envelope::{CanonRecord, Envelope, RecordKind};
use crate::ids::{ScenarioId, TaskId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A `tasks.md` checkbox's canonical state — `Open` is the unchecked
/// `- [ ]`, `Done` the checked `- [x]`. `evidence_note` carries the
/// same "one-line evidence note" discipline this very change's own
/// tasks.md is held to — a `Done` task without one is a checkbox
/// overclaim, not evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Open,
    Done,
}

/// A task within a change (join-spine `task_id` row: task ↔ evidence ↔
/// trajectory). `change_id` is never a separate field — `task_id`
/// already embeds it; use [`TaskId::change_id`] to decompose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Task {
    #[serde(flatten)]
    pub envelope: Envelope,
    pub task_id: TaskId,
    pub title: String,
    pub status: TaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_note: Option<String>,
    /// Optional, declaratively-authored scenario-coverage references
    /// (design s20 Decision 1) — which `Scenario`(s) this task is
    /// meant to satisfy, populated ONLY from an explicit `[covers:
    /// …]` `tasks.md` segment, never inferred from prose. Empty by
    /// default, mirroring `EvidenceRecord.surface_ref`'s own
    /// additive-field shape; a `Task` with no declared refs is
    /// byte-identical to a pre-s20 `Task` on the wire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenario_refs: Vec<ScenarioId>,
    /// Optional, declaratively-authored DEPENDENCY references (s37
    /// `execution-graph-topology`, subject `flywheel-execution-graph`)
    /// — which sibling `Task`(s) in the SAME change this task's own
    /// plan text declares it comes after. Populated ONLY from a
    /// dependency expression the dialect's corpus demonstrably uses
    /// (canon's own change dirs' in-row `depends on <n>`/`after <n>`
    /// marker prose; the superpowers dialect's `- Consumes: … from
    /// Task <n>` interface line), never from a syntax invented for
    /// canon's convenience and never from dotted-numbering nesting —
    /// `<change>#6.2` does NOT implicitly depend on `<change>#6`. A
    /// reference that fails to resolve to a real sibling row is
    /// DROPPED with a named import diagnostic, never an import
    /// failure, because prose is ambiguous and "malformed evidence is
    /// no evidence".
    ///
    /// DECLARED INTENT ONLY: canon never schedules, orders, blocks, or
    /// executes anything from this field. It is the PLAN-side half of
    /// the execution graph — the half s37's plan-vs-actual diff reads
    /// against `Run.parent_run_id`'s OBSERVED dispatch lineage, which
    /// is what makes a declared-but-never-honored ordering visible to
    /// the reward flywheel at all.
    ///
    /// Empty by default, mirroring [`Task::scenario_refs`]'s own
    /// additive-field shape (and, like it, `skip_serializing_if` so an
    /// empty vec never introduces a spurious key — every pre-s37
    /// `Task` stays byte-identical on the wire, and its content digest
    /// with it).
    ///
    /// This field IS nonetheless what bumped `Task` to
    /// [`RecordKind::schema_version`] `2`
    /// (`s38-evidence-bearing-memory`), and NOT because the wire form
    /// broke — it did not. A `Task`'s `Envelope.at` is
    /// `file_modified_at(<source plan doc>)` (s20 D7), byte-stable so an
    /// unchanged plan re-imports idempotently; adding this field changed
    /// the PARSER, not the source document's mtime, so the stale and
    /// fresh record for one `task_id` carry an IDENTICAL `at` and
    /// `canon_store::fold::fold_latest_by_key` needs a generation signal
    /// to order them. Without the bump it fell through to the
    /// lexicographic digest tie-break and surfaced this field on an
    /// arbitrary SUBSET of one file's rows. See
    /// [`RecordKind::schema_version`] for why `Run` gained
    /// fields on the same branch and correctly stayed at `1`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<TaskId>,
}

impl Task {
    pub fn new(
        envelope: Envelope,
        task_id: TaskId,
        title: impl Into<String>,
        status: TaskStatus,
        evidence_note: Option<String>,
    ) -> Self {
        debug_assert_eq!(envelope.kind, RecordKind::Task);
        Self {
            envelope,
            task_id,
            title: title.into(),
            status,
            evidence_note,
            scenario_refs: Vec::new(),
            depends_on: Vec::new(),
        }
    }

    /// Builder for [`Task::scenario_refs`] — mirrors
    /// `EvidenceRecord::with_surface_ref`'s additive-field pattern;
    /// `Task::new`'s own signature stays unchanged.
    pub fn with_scenario_refs(mut self, scenario_refs: Vec<ScenarioId>) -> Self {
        self.scenario_refs = scenario_refs;
        self
    }

    /// Builder for [`Task::depends_on`] — mirrors
    /// [`Task::with_scenario_refs`]'s additive-field pattern; `Task::
    /// new`'s own signature stays unchanged. A plan adapter calls this
    /// only AFTER it has read the change's complete row set, since a
    /// declared reference is resolved against that set (a reference to
    /// a row that does not exist is dropped, not carried).
    pub fn with_depends_on(mut self, depends_on: Vec<TaskId>) -> Self {
        self.depends_on = depends_on;
        self
    }
}

impl CanonRecord for Task {
    const KIND: RecordKind = RecordKind::Task;
    fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::tests::{envelope, round_trip_test};
    use chrono::Utc;

    round_trip_test!(
        task_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s1-state-model-join-spine#6.2").unwrap(),
            "fixtures",
            TaskStatus::Done,
            Some("evidence".into())
        )
    );

    round_trip_test!(
        task_with_scenario_refs_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s1-state-model-join-spine#6.2").unwrap(),
            "fixtures",
            TaskStatus::Done,
            Some("evidence".into())
        )
        .with_scenario_refs(vec![
            ScenarioId::parse("wall.render.01").unwrap(),
            ScenarioId::parse("wall.render.02").unwrap()
        ])
    );

    /// A `Task` from before s20 (no `scenario_refs` key at all in the
    /// JSON) still deserializes — to an empty `Vec` — and every
    /// existing field/behavior is byte-identical to before this
    /// change (task-scenario-join spec, "A Task with no declared
    /// scenario refs is unchanged"). Forward stability mirrors
    /// `Run.injected_guidance`'s own bar: an empty `scenario_refs`
    /// never reserializes a spurious `"scenario_refs": []` key.
    #[test]
    fn task_without_scenario_refs_key_deserializes_empty_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s20_json = serde_json::json!({
            "schema": 1,
            "kind": "task",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "task_id": "s1-state-model-join-spine#6.2",
            "title": "fixtures",
            "status": "done",
            "evidence_note": "evidence",
        });

        let task: Task = serde_json::from_value(pre_s20_json.clone())
            .expect("a pre-s20 Task with no scenario_refs key must still deserialize");
        assert!(task.scenario_refs.is_empty());

        let reserialized = serde_json::to_value(&task).unwrap();
        assert_eq!(
            reserialized, pre_s20_json,
            "empty scenario_refs must not introduce a spurious key on reserialize"
        );
    }

    round_trip_test!(
        task_with_depends_on_round_trips,
        Task::new(
            envelope(RecordKind::Task),
            TaskId::parse("s37-execution-graph-topology#6.3").unwrap(),
            "fixtures",
            TaskStatus::Open,
            None
        )
        .with_depends_on(vec![
            TaskId::parse("s37-execution-graph-topology#6.1").unwrap(),
            TaskId::parse("s37-execution-graph-topology#6.2").unwrap()
        ])
    );

    /// A `Task` from before s37 (no `depends_on` key at all in the
    /// JSON) still deserializes — to an empty `Vec` — and reserializes
    /// byte-identically, so the whole pre-s37 corpus keeps its content
    /// digest. The same additive-field bar `scenario_refs` above (and
    /// `Run.injected_guidance` before it) is held to: an empty
    /// `depends_on` never reserializes a spurious `"depends_on": []`
    /// key.
    ///
    /// This fixture deliberately stays at `"schema": 1`: it MODELS a
    /// pre-bump record, which is exactly the generation
    /// `s38-evidence-bearing-memory` has to keep readable — a
    /// `Task` canon writes TODAY carries `2`
    /// ([`RecordKind::schema_version`]), and the two coexisting in one
    /// corpus is the whole point of the fold's schema rung. Bumping this
    /// literal would delete the backward-compatibility case it exists to
    /// prove.
    #[test]
    fn task_without_depends_on_key_deserializes_empty_and_reserializes_without_the_key() {
        let at = serde_json::to_value(Utc::now()).unwrap();
        let pre_s37_json = serde_json::json!({
            "schema": 1,
            "kind": "task",
            "at": at,
            "actor": {"agent_id": "codex-cli", "role": "implementer"},
            "task_id": "s1-state-model-join-spine#6.2",
            "title": "fixtures",
            "status": "done",
            "evidence_note": "evidence",
        });

        let task: Task = serde_json::from_value(pre_s37_json.clone())
            .expect("a pre-s37 Task with no depends_on key must still deserialize");
        assert!(task.depends_on.is_empty());

        let reserialized = serde_json::to_value(&task).unwrap();
        assert_eq!(
            reserialized, pre_s37_json,
            "empty depends_on must not introduce a spurious key on reserialize"
        );
    }
}
