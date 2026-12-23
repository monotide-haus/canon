import type { ColumnDef, Panel } from "../render-table";

// Panel 1: change/task trust matrix — thin SELECT over mart_trust_matrix
// (crates/canon-store/sql/views.sql). No mart re-derivation:
// `covered`/`green`/`who` are computed columns of the view itself, not
// recomputed here. `latest_at` is cast to text in SQL to sidestep Arrow
// timestamp-unit ambiguity in the JS layer (display formatting, not
// aggregation).
const QUERY = `
  SELECT
    change_id,
    task_id,
    title,
    task_status,
    covered,
    green,
    who,
    evidence_count,
    CAST(latest_at AS VARCHAR) AS latest_at
  FROM mart_trust_matrix
  ORDER BY change_id, task_id
`;

const COLUMNS: ColumnDef[] = [
  { key: "change_id", label: "Change" },
  { key: "task_id", label: "Task" },
  { key: "title", label: "Title" },
  { key: "task_status", label: "Status" },
  {
    key: "covered",
    label: "Covered",
    description: "At least one evidence record exists for this task, whatever its verdict.",
  },
  {
    key: "green",
    label: "Green",
    description:
      "The verdict of this task's latest evidence record is `faithful`. A task without evidence is not green.",
  },
  { key: "who", label: "Who" },
  { key: "evidence_count", label: "Evidence #" },
  { key: "latest_at", label: "Latest at" },
];

export const TRUST_MATRIX: Panel = {
  id: "trust-matrix",
  title: "Change / Task Trust Matrix",
  source: "mart_trust_matrix",
  query: QUERY,
  columns: COLUMNS,
  name: "task_id",
};
