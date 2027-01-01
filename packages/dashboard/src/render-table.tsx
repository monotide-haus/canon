// Presentation shared by all six dashboard panels: a rhei-ui `DataTable`
// built from column defs + row objects, plus the two annotations a web
// surface has and the markdown report does not: what a column counts (on
// its head and in a list under the table) and a short note. Carries no query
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
  Button,
  Collapsible,
  CollapsibleContent,
  DataTable,
  DescriptionList,
  DisclosureChevron,
  InlineCode,
  Pagination,
  SearchField,
  Swap,
  type DataTableColumn,
} from "@rhodeve/rhei-ui";
import { Check, X } from "lucide-react";
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { shortAmong } from "./web-view";

export interface ColumnDef {
  key: string;
  label: string;
  /** Optional per-cell formatter; defaults to a bigint/null-safe stringify. */
  format?: (value: unknown) => string;
  /**
   * A commit: drawn short among the column's values (`shortAmong`), while the search field still finds the whole one.
   */
  hex?: boolean;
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

/** `column` as it is drawn over `rows`: one of commits shows each as short as tells it from the others there. */
function drawnColumn(column: ColumnDef, rows: readonly Row[]): ColumnDef {
  if (!column.hex) return column;
  const shown = shortAmong(rows.map((row) => String(row[column.key] ?? "")));
  return { ...column, format: (value) => shown(String(value)) };
}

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

function tableColumn(panel: Panel, column: ColumnDef, rows: readonly Row[]): DataTableColumn<Row> {
  const head = headLabel(column, rows);
  return {
    id: column.key,
    header: column.description ? (
      <span
        title={column.description}
        className="cursor-help underline decoration-dotted underline-offset-4"
      >
        {head}
      </span>
    ) : (
      head
    ),
    // As wide as its widest value or head line, so nothing is cut: a wide table scrolls.
    width: "max-content",
    align: isNumeric(rows, column.key) ? "end" : "start",
    isMono: MONO_COLUMNS[column.key],
    cell: (row) => cellContent(column, row[column.key]),
    ...(column.key === panel.name
      ? { isRowHeader: true }
      : {
          hideBelow: "3xl",
          // Folded under the name, the label and its value are one run of text: it breaks between the two only when
          // the pair is wider than the line, and the value takes the ink. The part's own label would not break.
          showSecondaryLabel: false,
          secondary: (row) => (
            <span>
              <span className="font-sans">{column.label}</span>{" "}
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
    () => panel.columns.map((column) => tableColumn(panel, drawnColumn(column, rows), rows)),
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
  const drawn = paged ? found.slice((page - 1) * PAGE_ROWS, page * PAGE_ROWS) : found;
  // Other rows are another view of the table: the two cross in place, with the columns' new widths inside the fade.
  const view = drawn.map(rowId).join() || "none";
  const table = (
    <DataTable
      aria-label={panel.title}
      // Folded to the name alone the part keeps its head for a screen reader only, yet the arrow keys reach it: while
      // the focus is there it is drawn.
      className="tabular-nums [&_thead.sr-only:focus-within]:not-sr-only"
      columns={columns}
      rows={drawn}
      getRowId={rowId}
      isVirtualized={false}
      empty={rows.length === 0 ? "no rows in this snapshot" : "No row contains this text"}
    />
  );
  if (!paged) return table;
  return (
    <>
      <div className="flex flex-wrap items-end gap-x-3 gap-y-0">
        <SearchField
          label="Find a row"
          className="w-full max-w-xs"
          onChange={(value) => {
            setQuery(value);
            setPage(1);
          }}
        />
        <p role="status" className="flex h-control items-center text-xs text-muted-foreground">
          {`${found.length.toLocaleString("en-US")} of ${rows.length.toLocaleString("en-US")} rows`}
        </p>
      </div>
      <TableSwap view={view}>{table}</TableSwap>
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

/** The box of a table that scrolls sideways. */
const SCROLLER = '[data-slot="scroll-area"]';
/** The rows that are leaving, which scroll no more. */
const LEAVING = '[data-present="false"]';

/** Crosses the tables of two sets of rows, and keeps how far the reader scrolled sideways. */
function TableSwap({ view, children }: { view: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const left = useRef(0);
  useLayoutEffect(() => {
    const was = left.current;
    if (was === 0) return;
    const keep = () => {
      for (const scroller of box.current?.querySelectorAll(SCROLLER) ?? [])
        if (!scroller.closest(LEAVING)) scroller.scrollLeft = was;
    };
    keep();
    // The part draws its rows in a second pass, and is only then as wide as it was.
    const frame = requestAnimationFrame(keep);
    return () => cancelAnimationFrame(frame);
  }, [view]);
  return (
    <div
      ref={box}
      onScrollCapture={({ target }) => {
        if (target instanceof Element && target.matches(SCROLLER) && !target.closest(LEAVING))
          left.current = target.scrollLeft;
      }}
    >
      <Swap view={view}>{children}</Swap>
    </div>
  );
}

/**
 * Splits prose on backtick-delimited spans, so a sentence the markdown report prints can be pasted here and still
 * render its identifiers as code rather than as stray backticks.
 */
function withCode(text: string) {
  return text
    .split("`")
    .map((part, index) => (index % 2 === 1 ? <InlineCode key={index}>{part}</InlineCode> : part));
}

/** What each explained column counts, for a reader who cannot hover its head: a tap or the keyboard opens it. */
function ColumnMeanings({ panel }: { panel: Panel }) {
  const items = panel.columns.flatMap((column) =>
    column.description ? { label: column.label, value: withCode(column.description) } : [],
  );
  if (items.length === 0) return null;
  return (
    <Collapsible>
      <Button slot="trigger" variant="ghost" size="sm" className="-ms-2">
        What the columns count
        <DisclosureChevron className="size-3" />
      </Button>
      <CollapsibleContent>
        <DescriptionList layout="stacked" items={items} className="pt-2 text-xs/5" />
      </CollapsibleContent>
    </Collapsible>
  );
}

/** A panel's table, what its columns count, and its note. */
export function renderTable(panel: Panel, rows: readonly Row[]) {
  return (
    <>
      <PanelTable panel={panel} rows={rows} />
      <ColumnMeanings panel={panel} />
      {/* The note describes the METRIC, not the data, so an empty snapshot
          still gets it — otherwise the one reader most likely to misread a
          column ("why is this zero?") is the one who never sees the caveat.
          It sits outside the table's own scroller: it stays put and wraps. */}
      {panel.note ? (
        <p className="panel-note text-xs/5 text-muted-foreground">{withCode(panel.note)}</p>
      ) : null}
    </>
  );
}
