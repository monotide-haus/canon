import { afterAll, beforeAll, expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Server } from "bun";
import puppeteer, { type Browser, type Page } from "puppeteer-core";
import { PANELS } from "../src/panels";
import type { SnapshotManifest } from "../src/snapshot";
import type { SnapshotStatus } from "../src/status";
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
/** A browser launch and a first DuckDB-Wasm load are external-process latency. */
const PAGE_TIMEOUT_MS = 60_000;

function findChromeExecutable(): string {
  const candidates = [
    process.env.PUPPETEER_EXECUTABLE_PATH,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ].filter((candidate): candidate is string => Boolean(candidate));
  const found = candidates.find((candidate) => existsSync(candidate));
  if (!found) {
    throw new Error(
      "no Chrome/Chromium executable found for the smoke test; set PUPPETEER_EXECUTABLE_PATH",
    );
  }
  return found;
}

const servers: Server<undefined>[] = [];
const scratch = mkdtempSync(join(tmpdir(), "canon-dashboard-smoke-"));
let browser: Browser;

/**
 * The built app as `canon dashboard` serves it: `/api/status` (absent when `status` is null, as under any other
 * server) and `/live-snapshot/`. Two more snapshots fail part way: `/torn/` lists a file it does not have, and
 * `/short/` lacks the last panel's table. `/long/` has the trust matrix `writeLongMatrix` made. `requested` holds
 * every path asked for, the workers' too.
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
      const snapshot = /^\/(?:live-snapshot|long|short|torn)\/([\w.-]+)$/.exec(pathname);
      const file = Bun.file(
        pathname === `/long/${LONG_FILE}`
          ? join(scratch, LONG_FILE)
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
  return page.$$eval("main > section", (sections) =>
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
      // Every value and header label is readable whole: none is wider than its cell.
      cut: [...section.querySelectorAll("th, td")]
        .filter((cell) => cell.scrollWidth > cell.clientWidth)
        .map((cell) => cell.textContent),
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
      panel.columns.map(({ key, format }) => {
        const value = row[key];
        if (value === null || value === undefined) return "-";
        if (typeof value === "boolean") return value ? "yes" : "no";
        return format ? format(value) : String(value);
      }),
    ),
  );
}

beforeAll(async () => {
  browser = await puppeteer.launch({
    executablePath: findChromeExecutable(),
    headless: true,
    args: [
      "--no-sandbox",
      "--disable-gpu",
      // Every host but localhost routes through an unreachable proxy port
      // — any accidental external request fails fast at the network
      // layer instead of merely going unobserved.
      "--proxy-server=http://127.0.0.1:1",
      "--proxy-bypass-list=127.0.0.1,localhost",
    ],
  });
}, PAGE_TIMEOUT_MS);

afterAll(async () => {
  await browser?.close();
  for (const server of servers) await server.stop(true);
  rmSync(scratch, { recursive: true, force: true });
});

test(
  "report.dashboard.17 six panels show rows and notes from the snapshot, light and dark",
  async () => {
    const dashboard = serve(null);
    const { page, external } = await newPage();
    const expected = duckdbAvailable() ? expectedRows() : null;
    if (!expected)
      console.error("skipping the row-by-row comparison: `duckdb` CLI not found on PATH");
    const backgrounds: string[] = [];

    for (const scheme of ["light", "dark"]) {
      await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: scheme }]);
      await page.goto(dashboard.url);
      await settled(page, "ready");
      backgrounds.push(await page.evaluate(() => getComputedStyle(document.body).backgroundColor));

      const banner = await bannerText(page);
      expect(banner).toContain("not necessarily the live checkout");
      for (const field of ["generated_at", "source_git_sha", "source_digest"] as const) {
        expect(banner).toContain(field);
        expect(banner).toContain(MANIFEST[field]);
      }
      // It can be neither dismissed nor collapsed, and it is no alert.
      expect(
        await page.$$eval(
          "[data-slot='alert-banner'] :is(button, [aria-expanded]), [role='alert']",
          (found) => found.length,
        ),
      ).toBe(0);

      const panels = await readPanels(page);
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
  "report.dashboard.17 on a phone a wide table scrolls in its own frame and the note stays put",
  async () => {
    const dashboard = serve(null);
    const { page } = await newPage();
    await page.setViewport({ width: 390, height: 844 });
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

    // With text twice the size, set as a reader sets it in the browser, the same holds and nothing is cut.
    const devtools = await page.createCDPSession();
    await devtools.send("Page.enable");
    await devtools.send("Page.setFontSizes", { fontSizes: { standard: 32 } });
    await page.reload();
    await settled(page, "ready");
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).fontSize)).toBe(
      "32px",
    );
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth),
    ).toBe(0);
    expect((await readPanels(page)).flatMap((panel) => panel.cut)).toEqual([]);
    await page.close();
  },
  PAGE_TIMEOUT_MS,
);

test.skipIf(!duckdbAvailable())(
  "report.dashboard.17 a long table draws the rows in view, reaches the last one and cuts nothing",
  async () => {
    writeLongMatrix();
    const dashboard = serve(null);
    const { page } = await newPage();
    // Narrow, so the last columns are out of view too.
    await page.setViewport({ width: 390, height: 844 });
    await page.goto(`${dashboard.url}?snapshot=/long/`);
    await settled(page, "ready");

    const frame = "#panel-trust-matrix [data-slot='data-table-container']";
    const drawn = () =>
      page.$$eval(`${frame} [role='row']`, (rows) => rows.map((row) => row.textContent ?? ""));
    const cut = () =>
      page.$$eval(
        `${frame} :is([data-slot='data-table-column-label'], [data-slot='data-table-cell-text'])`,
        (texts) =>
          texts.filter(
            (text) => text.scrollWidth > text.clientWidth || text.scrollHeight > text.clientHeight,
          ).length,
      );
    const start = await drawn();
    expect(start.length).toBeLessThan(100);
    expect(start[0]).not.toContain("Latest at");
    expect(await cut()).toBe(0);

    // The frame scrolls both ways; what comes into view is drawn then.
    await page.$eval(frame, (scroller) => (scroller.scrollTop = scroller.scrollHeight));
    await page.waitForFunction(
      (selector) =>
        document.querySelector(selector)?.textContent?.includes("fix-retry-backoff#1.2.59"),
      { timeout: 5_000 },
      frame,
    );
    expect(await cut()).toBe(0);
    await page.$eval(frame, (scroller) => (scroller.scrollLeft = scroller.scrollWidth));
    await page.waitForFunction(
      (selector) => document.querySelector(selector)?.textContent?.includes("Latest at"),
      { timeout: 5_000 },
      frame,
    );
    expect((await drawn()).at(-1)).toEndWith("2026-07-10 19:02:00");
    expect(await cut()).toBe(0);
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

    // While it loads the panels' places are held without rows, and rhei-ui's own words show.
    await page.goto(dashboard.url);
    await page.waitForSelector(".panel-source");
    expect(await page.evaluate(() => navigator.language)).toBe("ko-KR");
    const loading = await words();
    expect(loading).toContain("Loading snapshot…");
    expect(loading).toMatch(/^Loading$/m);
    expect(loading).not.toMatch(/\p{Script=Hangul}/u);
    expect(await panelCount(page)).toBe(PANELS.length);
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
      expect(await panelCount(page)).toBe(0);
    }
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
