import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Server } from "bun";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Browser, Page } from "puppeteer-core";
import type { Brief } from "../src/briefs-render";
import { launchBrowser } from "./browser";
import { duckdbAvailable, queryJson, sqlLiteral } from "./duckdb-cli";
import {
  atPartStrength,
  crossingAt,
  difference,
  framesUntilStill,
  holdCrossings,
  isCrossing,
  isHeld,
  look,
  placesOfLast,
  stepsBack,
  watchFromHere,
  watchFromStart,
} from "./frames";

// What appears, leaves or moves on the built pages (`bun run build` first), read frame by frame in a real browser:
// something at part strength, or in a place between the old and the new one, shows that it did not change in one frame.

const ROOT = new URL("..", import.meta.url).pathname;
const LONG = "mart_trust_matrix.parquet";
const scratch = mkdtempSync(join(tmpdir(), "canon-dashboard-motion-"));
/** A busy machine can draw nothing for the 150 ms something takes to leave, so a step may be played again. */
const PLAYED = { timeout: 60_000, retry: 2 };
/** Squares of `look` this near to each other are the same to a reader. */
const SAME = 16;

let server: Server<undefined>;
/** The same pages as a browser without transitions between documents reads them: it skips what it does not know. */
let plain: Server<undefined>;
let browser: Browser;
let approve: (changeIds: string[]) => Response;

const brief = (changeId: string): Brief => ({
  changeId,
  subjects: ["demo"],
  brief: `.canon/changes/${changeId}/brief.md`,
  text: `# ${changeId}\n`,
  sha256: Bun.SHA256.hash(changeId, "hex"),
  language: "en",
  changedSinceApproval: false,
  legacy: false,
  sections: [
    {
      key: "intent",
      role: "context",
      heading: "Intent",
      line: 3,
      body: [`What ${changeId} changes.`],
      steps: [],
    },
  ],
  findings: [],
  counts: { blockers: 0, advisories: 0 },
  approvable: true,
});

const approved = (changeIds: string[]) =>
  Response.json({
    ok: true,
    data: {
      approvedBy: "Ana",
      policyApproved: false,
      approvals: changeIds.map((change) => ({ change, outcome: "written" })),
    },
  });

beforeAll(async () => {
  // 290 rows: the last page is shorter than the others.
  if (duckdbAvailable())
    queryJson(
      `COPY (SELECT matrix.* REPLACE (matrix.task_id || '.' || lpad(copy::VARCHAR, 2, '0') AS task_id)
         FROM read_parquet(${sqlLiteral(`${ROOT}fixtures/snapshot/${LONG}`)}) AS matrix, range(60) AS copies(copy) LIMIT 290)
       TO ${sqlLiteral(join(scratch, LONG))} (FORMAT parquet)`,
    );
  server = serve((file) => new Response(file));
  plain = serve(async (file) => {
    if (!/\.(?:css|html)$/.test(file.name ?? "")) return new Response(file);
    const known = (await file.text())
      .replace(/@view-transition\s*\{[^}]*\}/, "")
      .replace(' blocking="render"', "");
    return new Response(known, { headers: { "content-type": file.type } });
  });
  browser = await launchBrowser();
}, PLAYED.timeout);

function serve(answer: (file: Bun.BunFile) => Response | Promise<Response>): Server<undefined> {
  return Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/api/status")
        return Response.json({ data: { snapshot: { available: true, reason: null, fix: null } } });
      if (pathname === "/api/briefs") {
        const briefs = ["add-cart", "add-login", "add-search"].map(brief);
        return Response.json({
          ok: true,
          data: { briefs, relayed: [], delegated: [], unreadable: [] },
        });
      }
      if (pathname === "/api/briefs/approve") {
        const { briefs } = (await request.json()) as { briefs: { changeId: string }[] };
        return approve(briefs.map((one) => one.changeId));
      }
      const table = /^\/(live-snapshot|long)\/([\w.-]+)$/.exec(pathname);
      const file = Bun.file(
        !table
          ? `${ROOT}dist${pathname === "/" ? "/index.html" : pathname}`
          : table[1] === "long" && table[2] === LONG
            ? join(scratch, LONG)
            : `${ROOT}fixtures/snapshot/${table[2]}`,
      );
      return (await file.exists()) ? answer(file) : new Response(null, { status: 404 });
    },
  });
}

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
  await plain?.stop(true);
  rmSync(scratch, { recursive: true, force: true });
}, PLAYED.timeout);

async function newPage(isReduced = false, width = 1440): Promise<Page> {
  const page = await browser.newPage();
  await page.setViewport({ width, height: 900 });
  await page.emulateMediaFeatures([
    { name: "prefers-reduced-motion", value: isReduced ? "reduce" : "no-preference" },
  ]);
  return page;
}

async function open(page: Page, path: string, status = "ready", from = server): Promise<void> {
  await page.goto(`${from.url.href}${path}`);
  await page.waitForSelector(`body[data-status='${status}']`, { timeout: 20_000 });
}

/** Opens a page and waits until its arrival is over. */
async function openStill(page: Page, path: string): Promise<void> {
  await open(page, path);
  await watchFromHere(page, { all: "[data-slot='swap-view'], [data-slot='presence']" });
  await framesUntilStill(page);
}

const PANELS = {
  loading: "main [role='status'][aria-busy='true']",
  first: "#panel-trust-matrix",
  panels: "[id^='panel-']",
  banner: "[data-slot='callout']",
  alert: "[role='alert']",
};

test(
  "report.dashboard.30 the panels fade in where the loading picture stood, under a banner that is never absent",
  async () => {
    const page = await newPage();
    await watchFromStart(page, PANELS);
    await open(page, "?snapshot=/live-snapshot/");
    const frames = await framesUntilStill(page);
    expect(atPartStrength(frames, "loading")).not.toEqual([]);
    expect(atPartStrength(frames, "first")).not.toEqual([]);
    const drawn = frames.slice(frames.findIndex((frame) => frame.banner!.length > 0));
    expect(drawn.filter((frame) => frame.banner!.every((box) => box.opacity < 0.1))).toEqual([]);
    const crossing = drawn.filter((frame) => frame.loading!.length > 0 && frame.first!.length > 0);
    expect(crossing).not.toEqual([]);
    for (const frame of crossing) {
      expect(frame.first![0]!.top).toBe(frame.loading![0]!.top);
      expect([...frame.loading!, ...frame.first!].filter((box) => box.offered)).toHaveLength(1);
    }
    expect(frames.at(-1)!.loading).toEqual([]);
    await page.close();
  },
  PLAYED,
);

test(
  "report.dashboard.31 with a snapshot that cannot be read the loading picture leaves and no panel is drawn",
  async () => {
    const page = await newPage();
    await watchFromStart(page, PANELS);
    await open(page, "?snapshot=/absent/", "error");
    const frames = await framesUntilStill(page);
    expect(atPartStrength(frames, "loading")).not.toEqual([]);
    expect(atPartStrength(frames, "alert")).not.toEqual([]);
    expect(new Set(frames.flatMap((frame) => frame.alert!.map((box) => box.id))).size).toBe(1);
    expect(frames.filter((frame) => frame.panels!.length > 0)).toEqual([]);
    expect(frames.at(-1)!.loading).toEqual([]);
    await page.close();
  },
  PLAYED,
);

const MATRIX = "#panel-trust-matrix";
const TABLE = {
  table: `${MATRIX} [data-slot='scroll-area']`,
  controls: `${MATRIX} nav`,
};
const FIELD = `${MATRIX} input`;

test.skipIf(!duckdbAvailable())(
  "report.dashboard.32 a page turn and a search cross the rows of a long table in one place",
  async () => {
    const page = await newPage(false, 850);
    await openStill(page, "?snapshot=/long/");
    const scrolled = await page.$eval(TABLE.table, (box) => {
      box.scrollLeft = 60;
      return box.scrollLeft;
    });
    expect(scrolled).toBeGreaterThan(0);
    const left = () => page.$eval(TABLE.table, (box) => box.scrollLeft);

    await watchFromHere(page, TABLE);
    await page.click(`${MATRIX} nav button[aria-label='Last page']`);
    const turned = await framesUntilStill(page);
    expect(new Set(atPartStrength(turned, "table").map((box) => box.id)).size).toBe(2);
    expect(new Set(turned.flatMap((frame) => frame.table!.map((box) => box.top))).size).toBe(1);
    expect(placesOfLast(turned, "controls").length).toBeGreaterThan(2);
    expect(await left()).toBe(scrolled);

    await watchFromHere(page, TABLE);
    await page.type(FIELD, ".07");
    const found = await framesUntilStill(page);
    expect(new Set(atPartStrength(found, "table").map((box) => box.id)).size).toBeGreaterThan(1);
    expect(await left()).toBe(scrolled);
    expect(await page.$eval(FIELD, (field) => (field as HTMLInputElement).value)).toBe(".07");
    expect(await page.$eval(FIELD, (field) => field === document.activeElement)).toBe(true);
    await page.close();
  },
  PLAYED,
);

test.skipIf(!duckdbAvailable())(
  "report.dashboard.33 a search without a match crosses to the table's sentence, and clearing it crosses back",
  async () => {
    const page = await newPage();
    await openStill(page, "?snapshot=/long/");
    const before = await page.$eval(TABLE.table, (box) => box.textContent);

    await watchFromHere(page, TABLE);
    await page.type(FIELD, "~");
    const gone = await framesUntilStill(page);
    expect(new Set(atPartStrength(gone, "table").map((box) => box.id)).size).toBe(2);
    expect(await page.$$eval(TABLE.table, (all) => all.length)).toBe(1);
    expect(await page.$eval(TABLE.table, (box) => box.textContent)).not.toBe(before);

    await watchFromHere(page, TABLE);
    await page.keyboard.press("Backspace");
    const back = await framesUntilStill(page);
    expect(new Set(atPartStrength(back, "table").map((box) => box.id)).size).toBe(2);
    expect(await page.$eval(TABLE.table, (box) => box.textContent)).toBe(before);
    await page.close();
  },
  PLAYED,
);

const BRIEFS = {
  cart: "article[data-change='add-cart']",
  login: "article[data-change='add-login']",
  search: "article[data-change='add-search']",
  nothing: "[data-slot='empty']",
  overview: "[data-overview]",
  waiting: "[data-slot='glide-height']:has(form)",
  form: "form",
  notices: "[data-slot='inline-alert'][role='status']",
  alert: "[role='alert']",
  badge: "[data-change='add-cart'] [data-slot='badge']",
  tick: "[data-overview] [data-change='add-cart'] .lucide-check",
};
const box = (changeId: string) => `article[data-change="${changeId}"] h2 label`;
const SEND = "form button[type='submit']";

async function answer(page: Page, ...changeIds: string[]): Promise<void> {
  for (const changeId of changeIds) await page.click(box(changeId));
  await page.type("input[name='by']", "Ana");
  await page.type("input[name='note']", "Go.");
}

test(
  "report.dashboard.34 approved briefs leave where they stood, the rest glides, and the focus stays on the notice",
  async () => {
    approve = approved;
    const page = await newPage();
    await openStill(page, "briefs.html");
    const focus = () => page.evaluate(() => document.activeElement?.textContent);

    await answer(page, "add-cart");
    await watchFromHere(page, BRIEFS);
    await page.click(SEND);
    const first = await framesUntilStill(page);
    const leaving = atPartStrength(first, "cart");
    expect(leaving).not.toEqual([]);
    expect(leaving.filter((one) => one.offered)).toEqual([]);
    expect(first.at(-1)!.cart).toEqual([]);
    // The notice pushes it down, and the room of the card that is gone lets it up: it never turns on either way.
    const goneAt = first.findIndex((frame) => frame.cart!.length === 0);
    const down = placesOfLast(first.slice(0, goneAt), "search");
    const up = placesOfLast(first.slice(goneAt), "search");
    expect(stepsBack(down, "down")).toEqual([]);
    expect(stepsBack(up, "up")).toEqual([]);
    expect(up.length).toBeGreaterThan(2);
    // The room of the card goes only when the card is gone: until then the last one stands as far below it as before.
    const between = first.flatMap(({ cart, search }) =>
      cart!.length > 0 ? [search![0]!.top - cart![0]!.top] : [],
    );
    expect(Math.max(...between) - Math.min(...between)).toBeLessThanOrEqual(1);
    expect(atPartStrength(first, "notices")).not.toEqual([]);
    expect(await focus()).toBe("Approved add-cart by Ana.");
    // It rises 8 px at the most: the focus did not scroll it inside the box that opens.
    const tops = first.flatMap((frame) => frame.notices!.map((one) => one.top));
    expect(Math.max(...tops) - Math.min(...tops)).toBeLessThanOrEqual(8);

    for (const changeId of ["add-login", "add-search"]) await page.click(box(changeId));
    await watchFromHere(page, BRIEFS);
    await page.focus("input[name='note']");
    await page.keyboard.press("Enter");
    const last = await framesUntilStill(page);
    for (const name of ["login", "search", "overview", "form"]) {
      const gone = atPartStrength(last, name);
      expect(gone).not.toEqual([]);
      expect(gone.filter((one) => one.offered)).toEqual([]);
      expect(last.at(-1)![name]).toEqual([]);
    }
    // They fade whole: the box that holds them keeps its height until they are gone.
    const held = last.flatMap((frame) => frame.waiting!.map((one) => one.height));
    expect(new Set(held).size).toBe(1);
    // The sentence comes while they go.
    const crossing = last.filter((frame) => frame.form!.length > 0);
    expect(atPartStrength(crossing, "nothing")).not.toEqual([]);
    expect(last.at(-1)!.nothing).toMatchObject([
      { opacity: 1, offered: true, text: expect.stringContaining("No brief awaits approval") },
    ]);
    expect(await focus()).toBe("Approved add-login, add-search by Ana.");
    await page.close();
  },
  PLAYED,
);

test(
  "report.dashboard.35 a refusal opens its message, and on the next try it leaves with its own words",
  async () => {
    let tries = 0;
    approve = () => {
      tries += 1;
      return Response.json(
        {
          ok: false,
          error: {
            code: "BRIEF_PAGE_STALE",
            message: "refused",
            details: [{ code: "BRIEF_PAGE_STALE", message: `\`add-cart\`: refusal ${tries}` }],
          },
        },
        { status: 409 },
      );
    };
    const page = await newPage();
    await openStill(page, "briefs.html");
    await answer(page, "add-cart");
    await watchFromHere(page, BRIEFS);
    await page.click(SEND);
    const once = await framesUntilStill(page);
    for (const name of ["alert", "badge", "tick"])
      expect(atPartStrength(once, name)).not.toEqual([]);
    expect(placesOfLast(once, "search").length).toBeGreaterThan(2);
    expect(stepsBack(placesOfLast(once, "search"), "down")).toEqual([]);
    expect(once.at(-1)!.tick).toEqual([]);

    await watchFromHere(page, BRIEFS);
    await page.click(SEND);
    const twice = await framesUntilStill(page);
    const words = new Map<number, Set<string>>();
    const said = (text: string) => /refusal \d/.exec(text)?.[0] ?? "";
    for (const { id, text } of twice.flatMap((frame) => frame.alert!))
      words.set(id, (words.get(id) ?? new Set()).add(said(text)));
    expect([...words.values()].map((all) => [...all])).toEqual([["refusal 1"], ["refusal 2"]]);
    expect(new Set(atPartStrength(twice, "alert").map((one) => one.id)).size).toBe(2);
    expect(twice.at(-1)!.alert!.map((one) => said(one.text))).toEqual(["refusal 2"]);
    // While the first message still shows, what stands below the form does not come up over it.
    const [start] = twice.map((frame) => frame.search![0]!.top);
    const under = twice.filter((frame) => frame.alert!.some((one) => /refusal 1/.test(one.text)));
    expect(under.filter((frame) => frame.search![0]!.top < start! - 1)).toEqual([]);
    await page.close();
  },
  PLAYED,
);

/** Notes in each document whether the browser crosses into it, and whether its header stands in the first frame. */
async function noteArrivals(page: Page): Promise<void> {
  await page.evaluateOnNewDocument(() => {
    addEventListener("pagereveal", (event) => {
      const header = document.querySelector("header");
      const isCrossed = (event as Event & { viewTransition?: unknown }).viewTransition != null;
      const part = header && getComputedStyle(header).getPropertyValue("view-transition-name");
      Object.assign(window, { arrival: { isCrossed, part } });
    });
  });
}
const arrival = (page: Page) =>
  page.evaluate(() => (window as unknown as { arrival: unknown }).arrival);

async function follow(page: Page, name: "Panels" | "Briefs"): Promise<void> {
  const link = `nav[aria-label='Pages'] a[href${name === "Briefs" ? '="briefs.html"' : '^="./"'}]`;
  await Promise.all([page.waitForNavigation(), page.click(link)]);
  await page.waitForSelector("header");
}

test(
  "report.dashboard.36 between Panels and Briefs no frame is empty and the header stands still",
  async () => {
    const page = await newPage();
    await noteArrivals(page);
    await open(page, "?snapshot=/live-snapshot/");
    const { href } = await page.evaluate(() => ({ href: location.href }));
    await follow(page, "Briefs");
    expect(await arrival(page)).toEqual({ isCrossed: true, part: "header" });
    await follow(page, "Panels");
    expect(await arrival(page)).toEqual({ isCrossed: true, part: "header" });
    expect(await page.evaluate(() => location.href)).toBe(href);
    await page.waitForSelector("body[data-status='ready']", { timeout: 20_000 });

    // As the screen shows it all through: the name stands as it did, and what crosses is never an empty page.
    await holdCrossings(page);
    await open(page, "?snapshot=/live-snapshot/");
    const name = await page.$eval("header h1", (one) => {
      const { x, y, width, height } = one.getBoundingClientRect();
      return { x, y, width, height };
    });
    const body = { x: 0, y: 60, width: 1200, height: 600 };
    const still = await look(page, name);
    await follow(page, "Briefs");
    await isHeld(page);
    for (const ms of [0, 60, 120, 180, 240]) {
      await crossingAt(page, ms);
      expect(difference(still, await look(page, name))).toBeLessThan(SAME);
      const seen = await look(page, body);
      expect(Math.max(...seen) - Math.min(...seen)).toBeGreaterThan(10);
    }

    // The two still cross, and stay so until the link is pressed.
    expect(await isCrossing(page)).toBe(true);
    await follow(page, "Panels");
    expect(await page.evaluate(() => location.href)).toBe(href);
    await page.close();
  },
  PLAYED,
);

test(
  "report.dashboard.39 a press made while two pages cross reaches its control, with the key held",
  async () => {
    const page = await newPage();
    await holdCrossings(page);
    const targets = {
      button: "article button[aria-expanded]",
      checkbox: "article h2 label",
      Control: "nav[aria-label='Pages'] a[href^='./']",
      middle: "nav[aria-label='Pages'] a[href^='./']",
    };
    for (const [press, target] of Object.entries(targets)) {
      await open(page, "?snapshot=/live-snapshot/");
      await follow(page, "Briefs");
      await page.waitForSelector(target);
      // The pages still cross when the press is made.
      await isHeld(page);
      const opened = new Promise((resolve) => browser.once("targetcreated", resolve));
      if (press === "Control") await page.keyboard.down("Control");
      await page.click(target, { button: press === "middle" ? "middle" : "left" });
      if (press === "Control") await page.keyboard.up("Control");
      if (press === "button") await page.waitForSelector(`${target}[aria-expanded='true']`);
      else if (press === "checkbox") await page.waitForSelector("article input:checked");
      else await opened;
      expect(await page.evaluate(() => location.pathname)).toBe("/briefs.html");
    }
    for (const other of (await browser.pages()).slice(1)) await other.close();
  },
  PLAYED,
);

test(
  "report.dashboard.37 in a browser without transitions between pages both links work as before",
  async () => {
    const page = await newPage();
    await noteArrivals(page);
    await open(page, "?snapshot=/live-snapshot/", "ready", plain);
    const { href } = await page.evaluate(() => ({ href: location.href }));
    await follow(page, "Briefs");
    expect(await arrival(page)).toMatchObject({ isCrossed: false });
    await page.waitForSelector("body[data-status='ready'] article[data-change='add-cart']", {
      timeout: 20_000,
    });
    await follow(page, "Panels");
    expect(await arrival(page)).toMatchObject({ isCrossed: false });
    expect(await page.evaluate(() => location.href)).toBe(href);
    await page.waitForSelector("body[data-status='ready']", { timeout: 20_000 });
    await page.close();
  },
  PLAYED,
);

// Skipped pending upstream fix in rhodeve/rhei-ui#1002: under prefers-reduced-motion: reduce,
// Swap.tsx runs take() (data-out + height reset) in the same commit that starts the 150ms
// opacity fade without holdEntry, causing DataTable/ScrollArea relayout to consume the fade
// window on headless software Chrome.
test.skip(
  "report.dashboard.38 with reduced motion nothing on the dashboard glides and everything still fades",
  async () => {
    approve = approved;
    const page = await newPage(true);
    await watchFromStart(page, PANELS);
    await open(page, "?snapshot=/long/");
    expect(atPartStrength(await framesUntilStill(page), "first")).not.toEqual([]);

    await watchFromHere(page, TABLE);
    await page.click(`${MATRIX} nav button[aria-label='Last page']`);
    const turned = await framesUntilStill(page);
    expect(new Set(atPartStrength(turned, "table").map((one) => one.id)).size).toBe(2);
    expect(placesOfLast(turned, "controls").length).toBeLessThanOrEqual(2);

    const briefs = await newPage(true);
    await openStill(briefs, "briefs.html");
    await answer(briefs, "add-cart");
    await watchFromHere(briefs, BRIEFS);
    await briefs.click(SEND);
    const left = await framesUntilStill(briefs);
    expect(atPartStrength(left, "cart")).not.toEqual([]);
    expect(atPartStrength(left, "notices")).not.toEqual([]);
    // The notice takes its room at once and the card gives its own up when it is gone: two steps, none between.
    expect(placesOfLast(left, "search").length).toBeLessThanOrEqual(3);
    // And no empty place is left: what stood under the card and its line has moved up by them.
    const [before, after] = [left[0]!, left.at(-1)!];
    const room = (before.search![0]!.top - before.cart![0]!.top) / 2;
    const under = (frame: typeof before) => frame.search![0]!.top - frame.form![0]!.top;
    expect(Math.abs(under(before) - under(after) - room)).toBeLessThanOrEqual(1);
    expect(after.overview![0]!.height).toBeLessThan(before.overview![0]!.height - 10);
    await page.close();
    await briefs.close();
  },
  PLAYED,
);
