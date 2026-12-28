import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Server } from "bun";
import type { Browser, KeyInput, Page } from "puppeteer-core";
import { PANELS } from "../src/panels";
import type { SnapshotManifest } from "../src/snapshot";
import type { SnapshotStatus } from "../src/status";
import { launchBrowser } from "./browser";
import { duckdbAvailable, queryJson, sqlLiteral } from "./duckdb-cli";

// End-to-end proof of task 5.6 / design.md D4: the built app instantiates
// DuckDB-Wasm (self-hosted mvp/eh bundle + self-hosted `parquet` core
// extension, src/duckdb-bundles.ts + src/duckdb-extensions.ts), loads this
// package's committed fixture snapshot (fixtures/snapshot/), and renders
// non-empty data in every panel — while every non-localhost host is
// UNREACHABLE, not merely unobserved.
//
// Network isolation is enforced at the browser-process level via
// `--proxy-server`/`--proxy-bypass-list` (routes everything except
// localhost through a closed port, so a stray external request gets a
// real connection failure) rather than CDP `Page.setRequestInterception`:
// interception proxies every response body through the DevTools protocol,
// which corrupts `WebAssembly.instantiateStreaming`'s streamed read of the
// ~35-40MB core wasm module under CDP's per-request round-trip latency
// (verified empirically — interception produced a nondeterministic "RuntimeError:
// function signature mismatch" wasm trap; the proxy approach does not,
// because Chrome's own network stack denies the request before it ever
// reaches page/DevTools-protocol code). Requests are still recorded
// (passively, no interception) to additionally assert no non-local URL was
// even attempted.
//
// Requires a real browser — DuckDB-Wasm needs Worker + WebAssembly
// execution no DOM-emulation library provides — resolved via
// `PUPPETEER_EXECUTABLE_PATH` or a handful of standard OS install paths
// (no puppeteer browser download).

const PKG_ROOT = new URL("..", import.meta.url).pathname;
const DIST = `${PKG_ROOT}dist`;
const FIXTURE = `${PKG_ROOT}fixtures/snapshot`;
const MANIFEST = (await Bun.file(`${FIXTURE}/manifest.json`).json()) as SnapshotManifest;

const LIVE: SnapshotStatus = { available: true, reason: null, fix: null };
const NO_SNAPSHOT: SnapshotStatus = {
  available: false,
  reason: "duckdb is not on PATH",
  fix: "install DuckDB (https://duckdb.org/docs/installation)",
};
const LONG_FILE = "mart_trust_matrix.parquet";
const ROUNDS_FILE = "mart_review_rounds.parquet";
/** A browser launch and a first DuckDB-Wasm load are external-process latency. */
const PAGE_TIMEOUT_MS = 60_000;

const servers: Server<undefined>[] = [];
const scratch = mkdtempSync(join(tmpdir(), "canon-dashboard-smoke-"));
let browser: Browser;

/**
 * The built app as `canon dashboard` serves it: `/api/status` (absent when `status` is null, as under any other
 * server) and `/live-snapshot/`. Two more snapshots fail part way: `/torn/` lists a file it does not have, and
 * `/short/` lacks the last panel's table. `/long/` has the trust matrix `writeLongMatrix` made. `requested` holds
 * every path asked for, the workers' too. `/empty/` has the tables `writeEmptyTables` made, `/rounds/` the review
 * rounds `writeLongRounds` made.
 */
function serve(status: SnapshotStatus | null, answerAfter?: Promise<void>) {
  const requested: string[] = [];
  const notFound = () => new Response("not found", { status: 404, statusText: "Not Found" });
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      requested.push(pathname);
      if (pathname === "/api/status") {
        await answerAfter;
        return status ? Response.json({ data: { snapshot: status } }) : notFound();
      }
      if (pathname === "/short/manifest.json") {
        const tables = MANIFEST.tables.filter(({ table }) => table !== PANELS.at(-1)?.source);
        return Response.json({ ...MANIFEST, tables });
      }
      if (pathname === `/torn/${PANELS.at(-1)?.source}.parquet`) return notFound();
      const snapshot = /^\/(?:live-snapshot|empty|long|rounds|short|torn)\/([\w.-]+)$/.exec(
        pathname,
      );
      const file = Bun.file(
        pathname === `/long/${LONG_FILE}` || pathname === `/rounds/${ROUNDS_FILE}`
          ? join(scratch, snapshot![1]!)
          : pathname.startsWith("/empty/") && pathname.endsWith(".parquet")
            ? join(scratch, `empty-${snapshot?.[1]}`)
            : snapshot
              ? `${FIXTURE}/${snapshot[1]}`
              : `${DIST}${pathname === "/" ? "/index.html" : pathname}`,
      );
      return (await file.exists()) ? new Response(file) : notFound();
    },
  });
  servers.push(server);
  return { url: `http://localhost:${server.port}/`, requested };
}

/** The fixture's trust matrix, each row sixty times over under a task id of its own. */
function writeLongMatrix(): void {
  queryJson(
    `COPY (SELECT matrix.* REPLACE (matrix.task_id || '.' || lpad(copy::VARCHAR, 2, '0') AS task_id)
       FROM read_parquet(${sqlLiteral(`${FIXTURE}/${LONG_FILE}`)}) AS matrix, range(60) AS copies(copy))
     TO ${sqlLiteral(join(scratch, LONG_FILE))} (FORMAT parquet)`,
  );
}

/** 201 review rounds, each with a commit of its own: `change-137` reviewed `00000089` five times over. */
function writeLongRounds(): void {
  queryJson(
    `COPY (SELECT round.* REPLACE ('change-' || lpad(nth::VARCHAR, 3, '0') AS change_id,
                                   repeat(lpad(lower(to_hex(nth)), 8, '0'), 5) AS reviewed_sha)
       FROM (SELECT * FROM read_parquet(${sqlLiteral(`${FIXTURE}/${ROUNDS_FILE}`)}) LIMIT 1) AS round,
            range(201) AS copies(nth))
     TO ${sqlLiteral(join(scratch, ROUNDS_FILE))} (FORMAT parquet)`,
  );
}

/** The fixture's tables with no row. */
function writeEmptyTables(): void {
  for (const { table } of MANIFEST.tables) {
    queryJson(
      `COPY (SELECT * FROM read_parquet(${sqlLiteral(`${FIXTURE}/${table}.parquet`)}) LIMIT 0)
       TO ${sqlLiteral(join(scratch, `empty-${table}.parquet`))} (FORMAT parquet)`,
    );
  }
}

/** A new page, and every URL it asks for that is not this machine's. */
async function newPage(): Promise<{ page: Page; external: string[] }> {
  const page = await browser.newPage();
  const external: string[] = [];
  page.on("request", (request) => {
    const { protocol, hostname } = new URL(request.url());
    if (protocol.startsWith("http") && hostname !== "localhost" && hostname !== "127.0.0.1") {
      external.push(request.url());
    }
  });
  return { page, external };
}

async function settled(page: Page, status: "ready" | "error" | "no-snapshot"): Promise<void> {
  await page.waitForSelector(`body[data-status='${status}']`, { timeout: 20_000 });
  await still(page);
}

/** What a change on the page replaced has faded out and is gone, and no box glides to a new height. */
async function still(page: Page): Promise<void> {
  await page.waitForFunction(
    () =>
      !document.querySelector("[data-present='false']") &&
      [...document.querySelectorAll("[data-slot='swap']")].every(
        (box) => box.getAnimations().length === 0,
      ),
    { timeout: 5_000 },
  );
}

/** Presses one of the page links and waits for the page it loads. */
async function followLink(page: Page, name: "Panels" | "Briefs"): Promise<void> {
  const href = name === "Briefs" ? '="briefs.html"' : '^="./"';
  const link = await page.waitForSelector(`nav[aria-label='Pages'] a[href${href}]`);
  expect(await link!.evaluate((found) => found.textContent)).toBe(name);
  await Promise.all([page.waitForNavigation({ waitUntil: "networkidle0" }), link!.click()]);
}

const bannerText = (page: Page) =>
  page.$eval("[data-slot='alert-banner']", (banner) => banner.textContent ?? "");
const panelCount = (page: Page) => page.$$eval("[id^='panel-']", (panels) => panels.length);

/** What each panel shows, as the page draws it. */
function readPanels(page: Page) {
  return page.$$eval("main section[id^='panel-']", (sections) =>
    sections.map((section) => ({
      id: section.id,
      title: section.querySelector("h2")?.textContent,
      source: section.querySelector(".panel-source")?.textContent,
      headers: [...section.querySelectorAll("th")].map((th) => {
        const hint = th.querySelector("[title]");
        return {
          label: th.textContent,
          hint: hint?.getAttribute("title") ?? null,
          underline: hint ? getComputedStyle(hint).textDecorationStyle : null,
        };
      }),
      rows: [...section.querySelectorAll("tbody tr")].map((row) =>
        [...row.children].map((cell) => cell.textContent),
      ),
      // `InlineCode` ends each span of code in a word joiner, which is not part of the sentence.
      note: section.querySelector(".panel-note")?.textContent?.replaceAll("\u2060", "") ?? null,
      // Every value and header label is readable whole: none is wider than its box, folded under a name or not.
      cut: [...section.querySelectorAll("th, td, [data-slot='data-table-secondary'] *")]
        .filter((box) => box.clientWidth > 0 && box.scrollWidth > box.clientWidth)
        .map((box) => box.textContent),
    })),
  );
}

/** Each row of a narrow table: its name, and under it each folded label and value. */
function readFolded(page: Page) {
  return page.$$eval("main section[id^='panel-']", (sections) =>
    sections.map((section) => ({
      headers: [...section.querySelectorAll("th")].map((th) => th.textContent),
      rows: [...section.querySelectorAll("tbody tr")].map((row) => {
        const line = row.querySelector("[data-slot='data-table-secondary']")!;
        return {
          name: line.previousElementSibling?.textContent,
          folded: [...line.children].map((item) => {
            const value = item.querySelector("span > span:last-child.inline-block")!;
            const label = value.previousElementSibling!;
            const hint = label.querySelector("[title]");
            return {
              label: label.textContent,
              value: value.textContent,
              hint: hint?.getAttribute("title") ?? null,
              underline: hint ? getComputedStyle(hint).textDecorationStyle : null,
              // A line breaks between values: each of these is short enough to hold one line.
              lines: Math.round(
                value.getBoundingClientRect().height /
                  Number.parseFloat(getComputedStyle(item).lineHeight),
              ),
              past: item.getBoundingClientRect().right > line.getBoundingClientRect().right + 0.5,
            };
          }),
        };
      }),
    })),
  );
}

/** Each panel's rows read from the committed Parquet by the native CLI, as the page words them. */
function expectedRows(): string[][][] {
  const views = MANIFEST.tables
    .map(
      ({ table, file }) =>
        `CREATE VIEW ${table} AS SELECT * FROM read_parquet(${sqlLiteral(`${FIXTURE}/${file}`)});`,
    )
    .join("");
  return PANELS.map((panel) =>
    queryJson(`${views}${panel.query}`).map((row) =>
      panel.columns.map(({ key, format, hex }) => {
        const value = row[key];
        if (value === null || value === undefined) return "-";
        // No two commits of the fixture begin alike.
        if (hex) return String(value).slice(0, 8);
        if (typeof value === "boolean") return value ? "yes" : "no";
        return format ? format(value) : String(value);
      }),
    ),
  );
}

beforeAll(async () => {
  browser = await launchBrowser();
}, PAGE_TIMEOUT_MS);

afterAll(async () => {
  await browser?.close();
  for (const server of servers) await server.stop(true);
  rmSync(scratch, { recursive: true, force: true });
}, PAGE_TIMEOUT_MS);

test(
  "report.dashboard.17 six panels show rows and notes from the snapshot, light and dark",
  async () => {
    const dashboard = serve(null);
    const { page, external } = await newPage();
    const expected = duckdbAvailable() ? expectedRows() : null;
    if (!expected)
      console.error("skipping the row-by-row comparison: `duckdb` CLI not found on PATH");
    const backgrounds: string[] = [];

    await page.setViewport({ width: 1440, height: 900 });
    for (const scheme of ["light", "dark"]) {
      await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: scheme }]);
      await page.goto(dashboard.url);
      await settled(page, "ready");
      backgrounds.push(await page.evaluate(() => getComputedStyle(document.body).backgroundColor));

      const banner = await bannerText(page);
      expect(banner).toContain("not necessarily the live checkout");
      for (const field of ["generated_at", "source_git_sha", "source_digest"] as const) {
        expect(banner).toContain(field);
      }
      // The commit of the fixture is no hex number and stands whole; its digest is shown in eight digits.
      expect(banner).toContain(MANIFEST.generated_at);
      expect(banner).toContain(MANIFEST.source_git_sha);
      expect(banner).toContain(MANIFEST.source_digest.slice(0, 8));
      expect(banner).not.toContain(MANIFEST.source_digest);
      // It can be neither dismissed nor collapsed, and it is no alert.
      expect(
        await page.$$eval(
          "[data-slot='alert-banner'] :is(button, [aria-expanded]), [role='alert']",
          (found) => found.length,
        ),
      ).toBe(0);

      // Each note stands under its table.
      expect(
        await page.$$eval(".panel-note", (notes) =>
          notes.map(
            (note) =>
              note.getBoundingClientRect().top >=
              note.closest("section")!.querySelector("table")!.getBoundingClientRect().bottom,
          ),
        ),
      ).toEqual(PANELS.filter((panel) => panel.note).map(() => true));

      const panels = await readPanels(page);
      expect(panels).toHaveLength(6);
      expect(panels.map((panel) => ({ ...panel, rows: undefined }))).toEqual(
        PANELS.map((panel) => ({
          id: `panel-${panel.id}`,
          title: panel.title,
          source: panel.source,
          headers: panel.columns.map((column) => ({
            label: column.label,
            hint: column.description ?? null,
            underline: column.description ? "dotted" : null,
          })),
          note: panel.note?.replaceAll("`", "") ?? null,
          cut: [],
        })),
      );
      for (const panel of PANELS) {
        expect(MANIFEST.tables.map(({ table }) => table)).toContain(panel.source);
      }
      const rows = panels.map((panel) => panel.rows);
      for (const panelRows of rows) expect(panelRows.length).toBeGreaterThan(0);
      if (expected) expect(rows).toEqual(expected);
      // The fixture holds an empty value, and both answers of a true or false.
      expect(rows.flat(2)).toEqual(expect.arrayContaining(["-", "yes", "no"]));
    }
    expect(backgrounds[0]).not.toBe(backgrounds[1]);

    // yes and no keep their words and take the success and destructive roles.
    const colours = await page.evaluate(() => {
      const spans = [...document.querySelectorAll("#panel-trust-matrix td span")];
      const colour = (element: Element | undefined) => element && getComputedStyle(element).color;
      const role = (name: string) => {
        const probe = document.body.appendChild(document.createElement("span"));
        probe.style.color = `var(--${name})`;
        const found = colour(probe);
        probe.remove();
        return found;
      };
      return {
        yes: colour(spans.find((span) => span.textContent === "yes")),
        no: colour(spans.find((span) => span.textContent === "no")),
        success: role("success"),
        destructive: role("destructive"),
      };
    });
    expect([colours.yes, colours.no]).toEqual([colours.success, colours.destructive]);
    expect(external).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.17 from 768 px up a wide table scrolls in its own frame and the note stays put",
  async () => {
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 1440, height: 900 });
    await page.goto(dashboard.url);
    await settled(page, "ready");

    const found = await page.$eval("#panel-review-totals", async (panel) => {
      const frame = panel.querySelector<HTMLElement>("[data-slot='scroll-area']")!;
      const note = panel.querySelector<HTMLElement>(".panel-note")!;
      const before = note.getBoundingClientRect().x;
      frame.scrollLeft = frame.scrollWidth;
      const { promise: drawn, resolve } = Promise.withResolvers<number>();
      requestAnimationFrame(resolve);
      await drawn;
      return {
        scrolled: frame.scrollLeft,
        noteMoved: note.getBoundingClientRect().x - before,
        noteOverflows: note.scrollWidth > note.clientWidth,
        lastHeaderPastFrame:
          [...frame.querySelectorAll("th")].at(-1)!.getBoundingClientRect().right -
          frame.getBoundingClientRect().right,
        pageOverflow: document.documentElement.scrollWidth - window.innerWidth,
      };
    });
    expect(found.scrolled).toBeGreaterThan(0);
    expect(found.lastHeaderPastFrame).toBeLessThanOrEqual(1);
    expect(found).toMatchObject({ noteMoved: 0, noteOverflows: false, pageOverflow: 0 });
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.17 on a phone each row's values fold under its name, with no sideways scroll",
  async () => {
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 1440, height: 900 });
    await page.goto(dashboard.url);
    await settled(page, "ready");
    const wide = await readPanels(page);

    await page.setViewport({ width: 390, height: 844 });
    await page.reload();
    await settled(page, "ready");
    const expected = PANELS.map((panel, index) => {
      const name = panel.columns.findIndex((column) => column.key === panel.name);
      return {
        headers: [panel.columns[name]!.label],
        rows: wide[index]!.rows.map((cells) => ({
          name: cells[name],
          folded: panel.columns.flatMap((column, at) =>
            at === name
              ? []
              : {
                  label: column.label,
                  value: cells[at],
                  // Nothing opens on a folded label, so it has no cue that something would.
                  hint: null,
                  underline: null,
                  lines: 1,
                  past: false,
                },
          ),
        })),
      };
    });
    expect(await readFolded(page)).toEqual(expected);

    const fits = () =>
      page.evaluate(() => ({
        pageOverflow: document.documentElement.scrollWidth - window.innerWidth,
        // A frame whose content is wider than it scrolls sideways.
        scrolling: [...document.querySelectorAll("[data-slot='scroll-area']")].filter(
          (frame) =>
            getComputedStyle(frame).overflowX !== "visible" &&
            frame.scrollWidth > frame.clientWidth,
        ).length,
      }));
    expect(await fits()).toEqual({ pageOverflow: 0, scrolling: 0 });
    expect(
      await page.$$eval(
        ".panel-note",
        (notes) => notes.filter((note) => note.scrollWidth > note.clientWidth).length,
      ),
    ).toBe(0);
    expect((await readPanels(page)).flatMap((panel) => panel.cut)).toEqual([]);

    // With text twice the size, set as a reader sets it in the browser, the same holds and nothing is cut.
    const devtools = await page.createCDPSession();
    await devtools.send("Page.enable");
    await devtools.send("Page.setFontSizes", { fontSizes: { standard: 32 } });
    await page.reload();
    await settled(page, "ready");
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).fontSize)).toBe(
      "32px",
    );
    expect(await fits()).toEqual({ pageOverflow: 0, scrolling: 0 });
    expect((await readPanels(page)).flatMap((panel) => panel.cut)).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.29 on a phone what the columns count opens by tap and by keyboard",
  async () => {
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 390, height: 844, hasTouch: true });
    await page.goto(dashboard.url);
    await settled(page, "ready");

    const explained = PANELS.flatMap((panel) => {
      const items = panel.columns.flatMap((column) =>
        // A span in backticks reads as code, as in the notes; the words are the same.
        column.description ? [[column.label, column.description.replaceAll("`", "")]] : [],
      );
      return items.length > 0 ? { id: `panel-${panel.id}`, items } : [];
    });
    expect(explained.length).toBeGreaterThan(0);
    /** Each panel that has the button: whether it is open, and the labels and explanations it shows. */
    const lists = () =>
      page.$$eval("main section[id^='panel-']", (sections) =>
        sections.flatMap((section) => {
          const button = [...section.querySelectorAll("button")].find(
            (found) => found.textContent === "What the columns count",
          );
          if (!button) return [];
          return {
            id: section.id,
            open: button.getAttribute("aria-expanded"),
            items: [...section.querySelectorAll("dl > div")]
              .filter((row) => row.checkVisibility())
              .map((row) => [
                row.querySelector("dt")!.textContent,
                // `InlineCode` ends each span of code in a word joiner, which is not part of the sentence.
                row.querySelector("dd")!.textContent!.replaceAll("\u2060", ""),
              ]),
          };
        }),
      );
    const closed = explained.map(({ id }) => ({ id, open: "false", items: [] }));
    const open = explained.map(({ id, items }) => ({ id, open: "true", items }));
    // The page does not scroll sideways, and no explanation reaches past its card.
    const overflow = () =>
      page.evaluate(() => ({
        page: document.documentElement.scrollWidth - window.innerWidth,
        pastCard: [...document.querySelectorAll("main section[id^='panel-'] dl *")].filter(
          (box) => {
            const edge = box.closest("section")!.getBoundingClientRect().right;
            return [...box.getClientRects()].some((rect) => rect.right > edge);
          },
        ).length,
      }));
    const tapAll = async () => {
      for (const button of await page.$$("main section[id^='panel-'] button[aria-expanded]")) {
        await button.tap();
      }
    };

    expect(await lists()).toEqual(closed);
    await tapAll();
    expect(await lists()).toEqual(open);
    expect(await overflow()).toEqual({ page: 0, pastCard: 0 });

    await page.reload();
    await settled(page, "ready");
    for (let presses = 0, pressed = 0; pressed < explained.length; presses++) {
      expect(presses).toBeLessThan(60);
      await page.keyboard.press("Tab");
      const onButton = await page.evaluate(
        () => document.activeElement?.textContent === "What the columns count",
      );
      if (!onButton) continue;
      await page.keyboard.press("Enter");
      pressed++;
    }
    expect(await lists()).toEqual(open);

    // Open, with text twice the size, nothing scrolls sideways.
    const devtools = await page.createCDPSession();
    await devtools.send("Page.enable");
    await devtools.send("Page.setFontSizes", { fontSizes: { standard: 32 } });
    await page.reload();
    await settled(page, "ready");
    await tapAll();
    expect(await lists()).toEqual(open);
    expect(await overflow()).toEqual({ page: 0, pastCard: 0 });
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test.skipIf(!duckdbAvailable())(
  "report.dashboard.26 report.dashboard.27 a table of more than 200 rows is read a page at a time and finds a row in any page",
  async () => {
    writeLongMatrix();
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 390, height: 844 });
    await page.goto(`${dashboard.url}?snapshot=/long/`);
    await settled(page, "ready");

    const matrix = "#panel-trust-matrix";
    const input = `${matrix} input`;
    const pages = `${matrix} nav[aria-label='Pages of ${PANELS[0]!.title}']`;
    /** The pages stand under the table, so they move while its box glides to another height. */
    const press = async (button: string) => {
      await still(page);
      await page.click(`${pages} button[aria-label='${button}']`);
    };
    const range = () => page.$eval(pages, (nav) => nav.textContent ?? "");
    const says = (count: string) =>
      page.waitForFunction(
        (selector, wanted) => document.querySelector(selector)?.textContent === wanted,
        { timeout: 5_000 },
        `${matrix} [role='status']`,
        count,
      );
    /** The rows drawn, whether any is clipped, and whether the table or the page scrolls sideways. */
    const table = async () => {
      await still(page);
      return page.$eval(matrix, (panel) => ({
        rows: [...panel.querySelectorAll("tbody tr")].map((row) => row.textContent ?? ""),
        // By role, not by the part's slot names, so a renamed slot cannot pass it.
        clipped: [...panel.querySelectorAll("[role='rowheader'], [role='gridcell']")].filter(
          (cell) => cell.scrollHeight > cell.clientHeight + 1,
        ).length,
        sideways: [...panel.querySelectorAll("[data-slot='scroll-area']")].reduce(
          (widest, frame) => Math.max(widest, frame.scrollWidth - frame.clientWidth),
          document.documentElement.scrollWidth - window.innerWidth,
        ),
      }));
    };
    const shows = async (count: number, first: string, last: string) => {
      const found = await table();
      expect(found).toMatchObject({ clipped: 0, sideways: 0 });
      expect(found.rows).toHaveLength(count);
      expect(found.rows[0]).toStartWith(first);
      expect(found.rows.at(-1)).toStartWith(last);
      return found;
    };

    // Only the table past 200 rows has the field and the pages.
    expect(
      await page.$$eval("main :is(input, nav)", (controls) =>
        controls.map((control) => control.closest("section")?.id),
      ),
    ).toEqual(["panel-trust-matrix", "panel-trust-matrix"]);
    await says("300 of 300 rows");
    await shows(25, "add-json-export#1.1.00", "add-json-export#1.1.24");

    await press("Next page");
    await shows(25, "add-json-export#1.1.25", "add-json-export#1.1.49");

    // The last page is reached by keyboard, from the field.
    await page.focus(input);
    const focused = () =>
      page.evaluate(() => document.activeElement?.getAttribute("aria-label") ?? "");
    for (let presses = 0; (await focused()) !== "Last page"; presses++) {
      expect(presses).toBeLessThan(40);
      await page.keyboard.press("Tab");
    }
    await page.keyboard.press("Enter");
    await shows(25, "fix-retry-backoff#1.2.35", "fix-retry-backoff#1.2.59");

    // What is typed is matched in any column of any page, whatever its case or the spaces at its ends; the order
    // stays, and the first page of what is found shows.
    await page.type(input, "  BACKOFF#1.2.5 ");
    await says("10 of 300 rows");
    const found = await shows(10, "fix-retry-backoff#1.2.50", "fix-retry-backoff#1.2.59");
    expect(found.rows[0]).toContain("Green yes");
    expect(found.rows[0]).toContain("Who agent-s3");

    await page.keyboard.press("Escape");
    await says("300 of 300 rows");
    await shows(25, "add-json-export#1.1.00", "add-json-export#1.1.24");

    // Typed from page 3, what is found shows from its first page; past 25 rows it is paged too, and the count line
    // gives the rows of all its pages.
    await press("Next page");
    await press("Next page");
    await shows(25, "add-json-export#1.1.50", "add-json-export#1.2.14");
    // Part of the id of tasks on this page: what is found shows from its first page all the same.
    await page.type(input, "export#1.1.5");
    await says("10 of 300 rows");
    await shows(10, "add-json-export#1.1.50", "add-json-export#1.1.59");
    await page.keyboard.press("Escape");
    await says("300 of 300 rows");
    await press("Next page");
    await press("Next page");
    await page.type(input, "in_progress");
    await says("60 of 300 rows");
    const first = await table();
    expect(await range()).toContain("1–25 of 60");
    expect(first.rows).toHaveLength(25);
    expect(first.rows.filter((row) => row.includes("in_progress"))).toHaveLength(25);
    await press("Page 3");
    expect((await table()).rows).toHaveLength(10);
    expect(await range()).toContain("51–60 of 60");
    await says("60 of 300 rows");

    await page.$eval(input, (field) => (field as HTMLInputElement).select());
    await page.type(input, "backoff#1.2.5");
    await says("10 of 300 rows");
    await shows(10, "fix-retry-backoff#1.2.50", "fix-retry-backoff#1.2.59");

    await page.$eval(input, (field) => (field as HTMLInputElement).select());
    await page.type(input, "no such row");
    await says("0 of 300 rows");
    expect((await table()).rows).toEqual(["No row contains this text"]);
    await page.click(`${matrix} button[aria-label='Clear search']`);
    await says("300 of 300 rows");
    await shows(25, "add-json-export#1.1.00", "add-json-export#1.1.24");

    // Widened and narrowed again without a reload, the rows fold just as whole.
    await page.setViewport({ width: 1440, height: 844 });
    const heads = (count: number) =>
      page.waitForFunction(
        (selector, wanted) =>
          document.querySelectorAll(`${selector} [role='columnheader']`).length === wanted,
        { timeout: 5_000 },
        matrix,
        count,
      );
    await heads(PANELS[0]!.columns.length);
    await page.setViewport({ width: 390, height: 844 });
    await heads(1);
    await shows(25, "add-json-export#1.1.00", "add-json-export#1.1.24");
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test.skipIf(!duckdbAvailable())(
  "report.dashboard.17 a page of rows walked by keyboard keeps the focused cell in sight",
  async () => {
    writeLongMatrix();
    const dashboard = serve(null);
    const { page } = await newPage();
    const matrix = "#panel-trust-matrix";
    // Down the page of 25 rows, up again and on into the column head, back, and to both ends.
    const walk: { keys: string[]; row: number }[] = [
      ...Array.from({ length: 24 }, (_, at) => ({ keys: ["ArrowDown"], row: at + 1 })),
      ...Array.from({ length: 24 }, (_, at) => ({ keys: ["ArrowUp"], row: 23 - at })),
      { keys: ["ArrowUp"], row: -1 },
      { keys: ["ArrowDown"], row: 0 },
      { keys: ["Control", "End"], row: 24 },
      { keys: ["Control", "Home"], row: 0 },
    ];
    const widths = [1440, 820, 390];
    const walked: { width: number; rows: number[]; outOfSight: string[] }[] = [];
    for (const width of widths) {
      await page.setViewport({ width, height: 844 });
      await page.goto(`${dashboard.url}?snapshot=/long/`);
      await settled(page, "ready");
      await page.focus(`${matrix} input`);
      // Into the table, on its first row, and from the row onto its first cell.
      await page.keyboard.press("Tab");
      await page.keyboard.press("ArrowRight");

      const rows: number[] = [];
      const outOfSight: string[] = [];
      for (const { keys } of walk) {
        const key = keys.at(-1) as KeyInput;
        if (keys.length > 1) await page.keyboard.down("Control");
        await page.keyboard.press(key);
        if (keys.length > 1) await page.keyboard.up("Control");
        const seen = await page.evaluate(async () => {
          await new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn)));
          const focused = document.activeElement as HTMLElement;
          const box = focused.getBoundingClientRect();
          // In the window, and on top there at its middle and its upper edge: not under the head, and not drawn for
          // a screen reader alone.
          const onTop = (y: number) =>
            focused.contains(document.elementFromPoint(box.left + box.width / 2, y));
          const row = focused.closest("tr")!;
          return {
            row: [...row.closest("table")!.querySelectorAll("tbody tr")].indexOf(row),
            inSight:
              box.top >= 0 &&
              box.bottom <= window.innerHeight &&
              onTop(box.top + box.height / 2) &&
              onTop(box.top + 2),
          };
        });
        rows.push(seen.row);
        if (!seen.inSight) outOfSight.push(`${rows.length}: ${keys.join("+")} to row ${seen.row}`);
      }
      walked.push({ width, rows, outOfSight });
    }
    expect(walked).toEqual(
      widths.map((width) => ({ width, rows: walk.map((step) => step.row), outOfSight: [] })),
    );
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test.skipIf(!duckdbAvailable())(
  "report.dashboard.17 a panel with no row keeps its column heads and says so",
  async () => {
    writeEmptyTables();
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 1440, height: 900 });
    await page.goto(`${dashboard.url}?snapshot=/empty/`);
    await settled(page, "ready");
    expect(
      (await readPanels(page)).map(({ headers, rows }) => ({
        headers: headers.map((header) => header.label),
        rows,
      })),
    ).toEqual(
      PANELS.map((panel) => ({
        headers: panel.columns.map((column) => column.label),
        rows: [["no rows in this snapshot"]],
      })),
    );
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.18 in a Korean browser the words are English and no request leaves the app",
  async () => {
    const { promise: answered, resolve: answer } = Promise.withResolvers<void>();
    const dashboard = serve(null, answered);
    const { page, external } = await newPage();
    await page.setExtraHTTPHeaders({ "Accept-Language": "ko-KR" });
    await page.evaluateOnNewDocument(() => {
      Object.defineProperty(navigator, "language", { get: () => "ko-KR" });
      Object.defineProperty(navigator, "languages", { get: () => ["ko-KR", "ko"] });
    });
    const words = () =>
      page.evaluate(() =>
        [
          document.body.innerText,
          ...[...document.querySelectorAll("[aria-label], [title]")].flatMap((element) => [
            element.getAttribute("aria-label"),
            element.getAttribute("title"),
          ]),
        ].join("\n"),
      );

    // While it loads one placeholder holds the panels' place, and rhei-ui's own words show.
    await page.goto(dashboard.url);
    await page.waitForSelector("main [aria-busy='true']");
    expect(await page.evaluate(() => navigator.language)).toBe("ko-KR");
    const loading = await words();
    expect(loading).toContain("Loading snapshot…");
    expect(loading).toMatch(/^Loading$/m);
    expect(loading).not.toMatch(/\p{Script=Hangul}/u);
    expect(await page.$$eval("main [aria-busy='true']", (held) => held.length)).toBe(1);
    expect(await panelCount(page)).toBe(0);
    expect(await page.$$eval("tbody tr", (rows) => rows.length)).toBe(0);

    answer();
    await settled(page, "ready");
    expect(await words()).not.toMatch(/\p{Script=Hangul}/u);
    expect(external).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.19 Panels, Briefs, Panels ends on the live snapshot and Briefs loads no database engine",
  async () => {
    const dashboard = serve(LIVE);
    const { page, external } = await newPage();
    await page.goto(dashboard.url);
    await settled(page, "ready");
    expect(dashboard.requested).toContain("/live-snapshot/manifest.json");

    const follow = async (name: "Panels" | "Briefs") => {
      // A mark on this document: an ordinary page load leaves it behind.
      await page.evaluate(() => Object.assign(window, { left: true }));
      dashboard.requested.length = 0;
      await followLink(page, name);
      expect(await page.evaluate(() => "left" in window)).toBe(false);
    };

    await follow("Briefs");
    expect(new URL(page.url()).pathname).toBe("/briefs.html");
    expect(dashboard.requested.filter((path) => /duckdb|parquet|\.wasm/.test(path))).toEqual([]);

    await follow("Panels");
    expect(page.url()).toBe(`${dashboard.url}?snapshot=/live-snapshot/`);
    await settled(page, "ready");
    expect(dashboard.requested).toContain("/live-snapshot/manifest.json");
    expect(dashboard.requested.filter((path) => path.startsWith("/snapshot/"))).toEqual([]);
    // Panels keeps the query it was opened with.
    expect(await page.$eval("a[aria-current='page']", (link) => link.getAttribute("href"))).toBe(
      "./?snapshot=/live-snapshot/",
    );
    expect(external).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.22 report.dashboard.04 no snapshot shows the reason and the fix and no panel",
  async () => {
    const dashboard = serve(NO_SNAPSHOT);
    const { page } = await newPage();
    await page.goto(dashboard.url, { waitUntil: "networkidle0" });
    await settled(page, "no-snapshot");

    const alert = await page.$eval("[role='alert']", (banner) => banner.textContent);
    expect(alert).toContain("No snapshot to show.");
    expect(alert).toContain(NO_SNAPSHOT.reason!);
    expect(alert).toContain(NO_SNAPSHOT.fix!);
    expect(await panelCount(page)).toBe(0);
    expect(await page.$$("[role='alert'] button")).toHaveLength(0);
    expect(dashboard.requested.filter((path) => /snapshot|parquet|\.wasm/.test(path))).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.23 a load error shows in the banner and no panel is drawn",
  async () => {
    const dashboard = serve(null);
    const { page } = await newPage();
    const failures = [
      ["/missing/", "failed to fetch manifest.json (404"],
      ["/torn/", "failed to fetch mart_review_totals.parquet (404"],
      // Five panels' queries succeed before the sixth fails.
      ["/short/", "mart_review_totals"],
    ] as const;
    for (const [snapshot, why] of failures) {
      await page.goto(`${dashboard.url}?snapshot=${snapshot}`);
      await settled(page, "error");
      const alert = await page.$eval("[role='alert']", (banner) => banner.textContent);
      expect(alert).toStartWith("Failed to load snapshot: ");
      expect(alert).toContain(why);
      expect(alert).toContain("on the computer that runs it and start it again");
      expect(await panelCount(page)).toBe(0);
    }

    // The banner offers a way on: the page reads the snapshot again.
    const reads = () =>
      dashboard.requested.filter((path) => path === "/short/manifest.json").length;
    const before = reads();
    const button = await page.$("[role='alert'] button");
    expect(await button!.evaluate((found) => found.textContent)).toBe("Reload the page");
    await Promise.all([page.waitForNavigation(), button!.click()]);
    await settled(page, "error");
    expect(reads()).toBe(before + 1);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.25 from Briefs, Panels without a snapshot shows why and never asks for demo data",
  async () => {
    const dashboard = serve(NO_SNAPSHOT);
    const { page } = await newPage();
    await page.goto(`${dashboard.url}briefs.html`, { waitUntil: "networkidle0" });
    await followLink(page, "Panels");
    await settled(page, "no-snapshot");

    const alert = await page.$eval("[role='alert']", (banner) => banner.textContent);
    expect(alert).toContain(NO_SNAPSHOT.reason!);
    expect(alert).toContain(NO_SNAPSHOT.fix!);
    expect(
      dashboard.requested.filter((path) => /^\/(?:live-)?snapshot(?:\/|$)/.test(path)),
    ).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test(
  "report.dashboard.42 a commit of the Review Rounds table is eight digits, and the long or the short one finds its row",
  async () => {
    writeLongRounds();
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 1440, height: 900 });
    await page.goto(`${dashboard.url}?snapshot=/rounds/`);
    await settled(page, "ready");

    const panel = "#panel-review-rounds";
    const input = `${panel} input`;
    const says = (count: string) =>
      page.waitForFunction(
        (selector, wanted) => document.querySelector(selector)?.textContent === wanted,
        { timeout: 5_000 },
        `${panel} [role='status']`,
        count,
      );
    /** The change and the reviewed commit of each row drawn. */
    const rows = async () => {
      await still(page);
      return page.$$eval(`${panel} tbody tr`, (drawn) =>
        drawn.map((row) => [row.children[0]!.textContent, row.children[2]!.textContent]),
      );
    };
    expect((await rows()).slice(0, 2)).toEqual([
      ["change-000", "00000000"],
      ["change-001", "00000001"],
    ]);

    for (const typed of ["00000089".repeat(5), "00000089"]) {
      await page.type(input, typed);
      await says("1 of 201 rows");
      expect(await rows()).toEqual([["change-137", "00000089"]]);
      await page.$eval(input, (field) => (field as HTMLInputElement).select());
      await page.keyboard.press("Backspace");
      await says("201 of 201 rows");
    }
  },
  PAGE_TIMEOUT_MS,
);
