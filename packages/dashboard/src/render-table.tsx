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
  InlineCode,
  Pagination,
  SearchField,
  type DataTableColumn,
} from "@rhodeve/rhei-ui";
import { Check, X } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";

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
  /**
   * The column that names a row. In a table narrower than `3xl` (48 rem) every other column folds under it, labelled
   * by its header. Where two rows can share the name, the folded values tell them apart.
   */
  name: string;
  note?: string;
}

/** A queried row: the view's columns, and under `ROW_KEY` its place in the result. */
export type Row = Record<string, unknown>;

/** No column of a view is named this. */
export const ROW_KEY = "#";

/** Ids and commit hashes, set in the mono face. */
const MONO_COLUMNS: Record<string, true> = { change_id: true, task_id: true, reviewed_sha: true };

const rowId = (row: Row) => row[ROW_KEY] as number;

// Up to this many rows a table draws them all, so the browser's find reaches each one. A longer table is read a page
// at a time and has a search field of its own: drawing 3,000 rows took 9.5 s to ready against 1.6 s, and 10,000
// crashed the tab.
const UNPAGED_ROWS = 200;
const PAGE_ROWS = 25;

/** A value as the page words it. */
function cellText(column: ColumnDef, value: unknown): string {
  if (value === null || value === undefined) return "-";
  if (typeof value === "boolean") return value ? "yes" : "no";
  return column.format ? column.format(value) : String(value);
}

function cellContent(column: ColumnDef, value: unknown) {
  const text = cellText(column, value);
  if (typeof value !== "boolean") return text;
  const Mark = value ? Check : X;
  return (
    <span
      // The word sits on the line's baseline, with the mark on its middle.
      className={`inline-flex items-baseline gap-1 ${value ? "font-semibold text-success" : "text-destructive"}`}
    >
      <Mark aria-hidden="true" className="size-3 shrink-0 self-center" />
      {text}
    </span>
  );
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

/**
 * A head's label, in two lines when it is longer than every value under it, broken where the longer line is shortest:
 * the column is then as wide as its widest value or about half its header. `width: "max-content"` holds a head on the
 * lines it is given and cuts nothing.
 */
function headLabel(column: ColumnDef, rows: readonly Row[]): ReactNode {
  // A lone "#" stays with its word.
  const words = column.label.split(/ (?!#)/);
  const fits = (row: Row) => cellText(column, row[column.key]).length >= column.label.length;
  if (words.length === 1 || rows.some(fits)) return column.label;
  const lines = words.slice(1).map((_, at) => {
    return [words.slice(0, at + 1).join(" "), words.slice(at + 1).join(" ")] as const;
  });
  const [first, second] = lines.reduce((best, next) =>
    Math.max(next[0].length, next[1].length) < Math.max(best[0].length, best[1].length)
      ? next
      : best,
  );
  return (
    <>
      {first} <br />
      {second}
    </>
  );
}

/** A label with the statement of what its column computes, where it has one. */
function explained(column: ColumnDef, label: ReactNode) {
  return column.description ? (
    <span
      title={column.description}
      className="cursor-help underline decoration-dotted underline-offset-4"
    >
      {label}
    </span>
  ) : (
    label
  );
}

function tableColumn(panel: Panel, column: ColumnDef, rows: readonly Row[]): DataTableColumn<Row> {
  return {
    id: column.key,
    header: explained(column, headLabel(column, rows)),
    // As wide as its widest value or head line, so nothing is cut: a wide table scrolls.
    width: "max-content",
    align: isNumeric(rows, column.key) ? "end" : "start",
    mono: MONO_COLUMNS[column.key],
    cell: (row) => cellContent(column, row[column.key]),
    ...(column.key === panel.name
      ? { isRowHeader: true }
      : {
          hideBelow: "3xl",
          // Folded under the name, the label and its value are one run of text: it breaks between the two only when
          // the pair is wider than the line, and the value takes the ink. The part's own label would not break.
          secondaryLabel: false,
          secondary: (row) => (
            <span>
              <span className="font-sans">{explained(column, column.label)}</span>{" "}
              <span className="inline-block text-foreground">
                {cellContent(column, row[column.key])}
              </span>
            </span>
          ),
        }),
  };
}

/**
 * A panel's rows. A table read a page at a time has a field that keeps the rows holding what is typed, in any column,
 * in the queried order: the browser's find reaches only the page that is drawn.
 */
function PanelTable({ panel, rows }: { panel: Panel; rows: readonly Row[] }) {
  const paged = rows.length > UNPAGED_ROWS;
  const columns = useMemo(
    () => panel.columns.map((column) => tableColumn(panel, column, rows)),
    [panel, rows],
  );
  // Each row's words, once: a key press only searches them.
  const texts = useMemo(
    () =>
      paged
        ? rows.map((row) =>
            panel.columns
              .map((column) => cellText(column, row[column.key]))
              .join("\n")
              .toLowerCase(),
          )
        : [],
    [panel, rows, paged],
  );
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);
  const wanted = query.trim().toLowerCase();
  const found = wanted ? rows.filter((row) => texts[rowId(row)]?.includes(wanted)) : rows;
  const table = (
    <DataTable
      aria-label={panel.title}
      className="tabular-nums"
      columns={columns}
      rows={paged ? found.slice((page - 1) * PAGE_ROWS, page * PAGE_ROWS) : found}
      getRowId={rowId}
      virtualize={false}
      empty={rows.length === 0 ? "no rows in this snapshot" : "No row contains this text"}
    />
  );
  if (!paged) return table;
  return (
    <>
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Find a row"
          className="w-full max-w-xs"
          onChange={(value) => {
            setQuery(value);
            setPage(1);
          }}
        />
        <p role="status" className="flex h-control items-center text-xs text-muted-foreground">
          {found.length.toLocaleString("en-US")} of {rows.length.toLocaleString("en-US")} rows
        </p>
      </div>
      {table}
      <Pagination
        aria-label={`Pages of ${panel.title}`}
        page={page}
        pageSize={PAGE_ROWS}
        total={found.length}
        onPageChange={setPage}
      />
    </>
  );
}

/** A panel's table and note. */
export function renderTable(panel: Panel, rows: readonly Row[]) {
  return (
    <>
      <PanelTable panel={panel} rows={rows} />
      {/* The note describes the METRIC, not the data, so an empty snapshot
          still gets it — otherwise the one reader most likely to misread a
          column ("why is this zero?") is the one who never sees the caveat.
          It sits outside the table's own scroller: it stays put and wraps. */}
      {panel.note ? (
        <p className="panel-note text-xs/5 text-muted-foreground">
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
