// Presentation shared by all six dashboard panels: a rhei-ui `DataTable`
// built from column defs + row objects, plus the two annotation
// affordances a web surface has and the markdown report does not: a
// per-column tooltip and a short note under the table. Carries no query
// or aggregation logic of its own (design.md: panels are thin
// SELECT/filter over the snapshot; this module only turns already-
// queried rows into markup).
//
// s42 (`close-the-open-loops`) re-review: the dashboard is a SECOND
// surface over the same marts as `.canon/REPORT.md`, and a reader must
// not learn something different from it. The markdown report states
// each panel's exact computation in prose
// (`crates/canon-report/src/render.rs`); `note` is where the same
// statement lands here, and `description` is where a single column's
// rule lands. Neither is decoration: a friendly column label that
// asserts more than the mart computes is the defect class this release
// line has repeatedly shipped.
import {
  DataTable,
  EmptyState,
  InlineCode,
  LoadingState,
  type DataTableColumn,
} from "@rhodeve/rhei-ui";

export interface ColumnDef {
  key: string;
  label: string;
  /** Optional per-cell formatter; defaults to a bigint/null-safe stringify. */
  format?: (value: unknown) => string;
  /**
   * Exact statement of what this column computes, surfaced as the
   * header cell's `title` tooltip. Plain prose, no backticks — a
   * `title` attribute renders verbatim.
   */
  description?: string;
}

export interface Panel {
  id: string;
  title: string;
  /**
   * The bare name of the view the panel reads, and nothing else. s43 round
   * 2, finding 6: this line used to carry prose, one a retired reading and
   * one that read a co-occurrence funnel as a causal pipeline, and no
   * panel-text check reached it. Every claim lives in a panel module's
   * `NOTE`/`description`, which the tests read.
   */
  source: string;
  query: string;
  columns: readonly ColumnDef[];
  note?: string;
}

/** A queried row: the view's columns, and under `ROW_KEY` its place in the result. */
export type Row = Record<string, unknown>;

/** No column of a view is named this. */
export const ROW_KEY = "#";

/** Ids and commit hashes, set in the mono face. */
const MONO_COLUMNS: Record<string, true> = { change_id: true, task_id: true, reviewed_sha: true };

const rowId = (row: Row) => row[ROW_KEY] as number;

// The part's own threshold. Up to it every row is drawn, so the browser's find reaches all of them. Past it only the
// rows in view are drawn, and find reaches only those: the price of a page that opens, since drawing 3,000 rows took
// 9.5 s to ready against 1.6 s, and 10,000 crashed the tab.
const DRAWN_ROWS = 200;

/** A value as the page words it. */
function cellText(column: ColumnDef, value: unknown): string {
  if (value === null || value === undefined) return "-";
  if (typeof value === "boolean") return value ? "yes" : "no";
  return column.format ? column.format(value) : String(value);
}

function cellContent(column: ColumnDef, value: unknown) {
  const text = cellText(column, value);
  if (typeof value !== "boolean") return text;
  return <span className={value ? "font-semibold text-success" : "text-destructive"}>{text}</span>;
}

/**
 * The px that hold a column's header and every value on one line. A table that draws only the rows in view cannot
 * size a column to them (`width: "max-content"` measures the cells drawn, and there never settles), so the texts
 * are measured here, in the heaviest weight the table uses.
 */
function wholeWidth(column: ColumnDef, rows: readonly Row[]): number {
  const context = document.createElement("canvas").getContext("2d")!;
  const probe = document.body.appendChild(document.createElement("span"));
  const measure = (face: string) => {
    probe.className = face;
    const { fontSize, fontFamily } = getComputedStyle(probe);
    context.font = `600 ${fontSize} ${fontFamily}`;
  };
  measure("font-sans text-xs");
  let widest = context.measureText(column.label).width;
  if (MONO_COLUMNS[column.key]) measure("font-mono text-xs");
  for (const row of rows) {
    widest = Math.max(widest, context.measureText(cellText(column, row[column.key])).width);
  }
  probe.remove();
  // The cell's padding, with the wider inset of a cell on the table's edge.
  const padding = 1.5 * Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
  return Math.ceil(widest + padding);
}

// DuckDB's integers reach the page as numbers or bigints.
function isNumeric(rows: readonly Row[], key: string): boolean {
  let numeric = false;
  for (const row of rows) {
    const value = row[key];
    if (value === null || value === undefined) continue;
    if (typeof value !== "number" && typeof value !== "bigint") return false;
    numeric = true;
  }
  return numeric;
}

function tableColumn(
  column: ColumnDef,
  rows: readonly Row[],
  inView: boolean,
): DataTableColumn<Row> {
  return {
    id: column.key,
    header: column.description ? (
      <span
        title={column.description}
        className="cursor-help underline decoration-dotted underline-offset-4"
      >
        {column.label}
      </span>
    ) : (
      column.label
    ),
    // As wide as its widest header or value on one line, so nothing is cut: a wide table scrolls.
    ...(inView ? { minWidth: wholeWidth(column, rows) } : { width: "max-content" }),
    align: isNumeric(rows, column.key) ? "end" : "start",
    mono: MONO_COLUMNS[column.key],
    cell: (row) => cellContent(column, row[column.key]),
  };
}

function tableBody(panel: Panel, rows: readonly Row[] | undefined) {
  if (!rows) return <LoadingState />;
  if (rows.length === 0) return <EmptyState title="no rows in this snapshot" />;
  const inView = rows.length > DRAWN_ROWS;
  return (
    <DataTable
      aria-label={panel.title}
      // A table that draws the rows in view scrolls inside a height of its own.
      className={inView ? "h-96 tabular-nums" : "tabular-nums"}
      columns={panel.columns.map((column) => tableColumn(column, rows, inView))}
      rows={rows}
      getRowId={rowId}
      virtualize={inView}
    />
  );
}

/** A panel's table and note; `rows` is absent while the snapshot loads. */
export function renderTable(panel: Panel, rows: readonly Row[] | undefined) {
  return (
    <>
      {tableBody(panel, rows)}
      {/* The note describes the METRIC, not the data, so an empty snapshot
          still gets it — otherwise the one reader most likely to misread a
          column ("why is this zero?") is the one who never sees the caveat.
          It sits outside the table's own scroller: it stays put and wraps. */}
      {panel.note ? (
        <p className="panel-note text-sm/6 text-muted-foreground">
          {/* Splits a note on backtick-delimited spans so the same sentence
              the markdown report prints can be pasted here and still render
              its identifiers as code rather than as stray backticks. */}
          {panel.note.split("`").map((part, index) =>
            index % 2 === 1 ? (
              // `InlineCode` holds a word of up to 24 characters on one line, which at 200 % text is wider than a
              // phone: here such a word may break, so the page never scrolls sideways.
              <InlineCode key={index} className="*:wrap-anywhere *:whitespace-normal">
                {part}
              </InlineCode>
            ) : (
              part
            ),
          )}
        </p>
      ) : null}
    </>
  );
}
