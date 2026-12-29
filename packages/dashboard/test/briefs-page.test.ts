import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Server } from "bun";
import type { Browser, Page } from "puppeteer-core";
import type { Brief, RelayedBrief } from "../src/briefs-render";
import { launchBrowser } from "./browser";

// The built briefs page (`dist/briefs.html`, so `bun run build` first) in a real browser, over a server that
// keeps `/api/briefs` and `/api/briefs/approve` in memory. As in the smoke test, every host but localhost
// routes through a closed port (test/browser.ts).

const DIST = new URL("../dist", import.meta.url).pathname;

interface Api {
  list: () => Response | Promise<Response>;
  approve: (body: unknown) => Response | Promise<Response>;
}

let api: Api;
let server: Server<undefined>;
let browser: Browser;

beforeAll(async () => {
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/api/briefs") return api.list();
      if (pathname === "/api/briefs/approve" && request.method === "POST")
        return api.approve(await request.json());
      const file = Bun.file(`${DIST}${pathname}`);
      return (await file.exists()) ? new Response(file) : new Response(null, { status: 404 });
    },
  });
  browser = await launchBrowser();
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
}, 60_000);

function brief(changeId: string, over: Partial<Brief> = {}): Brief {
  return {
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
    ...over,
  };
}

function advised(changeId: string, advisories: number): Brief {
  return brief(changeId, {
    findings: Array.from({ length: advisories }, (_, index) => ({
      level: "warn",
      fixed: false,
      rule: "prose.long-sentence",
      line: index + 1,
      message: "a long one",
      hint: "split it",
      section: "intent",
      blocksApproval: false,
    })),
    counts: { blockers: 0, advisories },
  });
}

/** Opens the briefs page and waits until it has settled; `whileLoading` runs first and has to let it. */
async function open(
  status: "ready" | "error",
  whileLoading?: (page: Page) => Promise<void>,
): Promise<{ page: Page; faults: string[] }> {
  const page = await browser.newPage();
  const faults: string[] = [];
  page.on("pageerror", (error) => faults.push(String(error)));
  page.on("request", (request) => {
    if (new URL(request.url()).hostname !== "127.0.0.1") faults.push(request.url());
  });
  await page.goto(`${server.url.href}briefs.html`);
  await whileLoading?.(page);
  await page.waitForSelector(`body[data-status='${status}']`);
  return { page, faults };
}

/** What the form's two fields hold: the values are read in the page. */
const FIELD_VALUES = `[...document.querySelectorAll("form input")].map((input) => input.value)`;
const BUTTON = "form button[data-slot='button']";
const box = (changeId: string) => `article[data-change="${changeId}"] h2 label`;

function textOf(page: Page, selector: string): Promise<string[]> {
  return page.$$eval(selector, (nodes) =>
    nodes.map((node) => (node.textContent ?? "").replaceAll("\u2060", "")),
  );
}

function isDisabled(page: Page): Promise<boolean> {
  return page.$eval(BUTTON, (button) => (button as HTMLButtonElement).disabled);
}

/** What the button says it waits for: the line it names with `aria-describedby`, or `null` when it names none. */
function stillNeeded(page: Page): Promise<string | null> {
  return page.$eval(BUTTON, (button) => {
    const id = button.getAttribute("aria-describedby");
    return id ? document.getElementById(id)!.textContent : null;
  });
}

/** How far down the document an element starts. */
function top(page: Page, selector: string): Promise<number> {
  return page.$eval(selector, (node) => node.getBoundingClientRect().top + window.scrollY);
}

/** What holds the focus: the element's tag and text. */
function focused(page: Page): Promise<{ tag: string; text: string }> {
  return page.evaluate(() => ({
    tag: document.activeElement?.tagName ?? "",
    text: document.activeElement?.textContent ?? "",
  }));
}

test("report.dashboard.20: two briefs are approved with one name and one answer, and leave the list", async () => {
  const sent: unknown[] = [];
  const listing = Promise.withResolvers<void>();
  const held = Promise.withResolvers<void>();
  const briefs = [advised("add-cart", 1), advised("add-login", 2), brief("add-search")];
  const relayed: RelayedBrief[] = [
    {
      changeId: "add-pay",
      brief: ".canon/changes/add-pay/brief.md",
      approval: "Ana 2026-10-30T00:00:00Z",
      relay: { role: "planner", actor: "plan-1", tool: "ask" },
    },
  ];
  api = {
    async list() {
      await listing.promise;
      return Response.json({ ok: true, data: { briefs, relayed, delegated: [], unreadable: [] } });
    },
    async approve(body) {
      sent.push(body);
      await held.promise;
      const { by, briefs: named } = body as { by: string; briefs: { changeId: string }[] };
      return Response.json({
        ok: true,
        data: {
          approvedBy: by,
          policyApproved: false,
          approvals: named.map(({ changeId }) => ({ change: changeId, outcome: "written" })),
        },
      });
    },
  };
  const { page, faults } = await open("ready", async (loading) => {
    await loading.waitForSelector("main[aria-busy='true'] [role='status']");
    expect(await textOf(loading, "main [role='status']")).toEqual(["Loading briefs…"]);
    listing.resolve();
  });
  expect(await page.$$("main[aria-busy]")).toEqual([]);

  // The system goes dark: in the frame after the change the page is dark and nothing is still fading.
  const switched = page.evaluate(() => {
    const { promise, resolve } = Promise.withResolvers<{ dark: boolean; fading: number }>();
    const changed = () =>
      requestAnimationFrame(() =>
        resolve({
          dark: document.documentElement.classList.contains("dark"),
          fading: document.getAnimations().filter((a) => a instanceof CSSTransition).length,
        }),
      );
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", changed, { once: true });
    return promise;
  });
  await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: "dark" }]);
  expect(await switched).toEqual({ dark: true, fading: 0 });
  await page.waitForSelector("html:not([data-theme-switching])");

  expect(await textOf(page, "form ~ * article h2")).toEqual([
    "add-cart",
    "add-login",
    "add-search",
  ]);
  expect(await textOf(page, "main p")).toContain("3 advisories in 2 of 3 briefs.");

  await page.click(box("add-login"));
  await page.click(box("add-cart"));
  await page.type("input[name='by']", "Ana");
  await page.type("input[name='note']", "Go.");
  expect(await textOf(page, "form [role='status']")).toContain("2 selected");

  const cardTop = await top(page, "article");
  await page.click(BUTTON);
  await page.waitForSelector(`${BUTTON}[aria-disabled='true']`);
  // What was sent cannot be changed while it is sent; nothing moves and the focus stays on the button.
  expect(
    await page.$$eval("article input[type='checkbox'], form input", (inputs) =>
      inputs.map((input) => {
        const { type, disabled, readOnly } = input as HTMLInputElement;
        return type === "checkbox" ? disabled : readOnly;
      }),
    ),
  ).toEqual([true, true, true, true, true]);
  expect((await focused(page)).tag).toBe("BUTTON");
  expect(await top(page, "article")).toBe(cardTop);
  // Pending: neither another press nor Enter sends a second request.
  await page.click(BUTTON);
  await page.keyboard.press("Enter");
  await page.focus("input[name='note']");
  await page.keyboard.press("Enter");
  await page.focus(BUTTON);
  held.resolve();
  // One brief is left, which needs no list: the list leaves with the approved cards.
  await page.waitForFunction(
    () =>
      document.querySelectorAll("article").length === 1 &&
      document.querySelector("[data-overview]") === null,
  );

  expect(sent).toEqual([
    {
      by: "Ana",
      note: "Go.",
      briefs: [
        { changeId: "add-cart", sha256: briefs[0]!.sha256 },
        { changeId: "add-login", sha256: briefs[1]!.sha256 },
      ],
    },
  ]);
  expect(await textOf(page, "[data-slot='inline-alert'][role='status']")).toEqual([
    "Approved add-cart, add-login by Ana.",
  ]);
  expect(await stillNeeded(page)).toBe("Still needed: a brief");
  expect(await textOf(page, "main p")).toContain("No advisories in the listed briefs.");
  expect(await textOf(page, "form [role='status']")).toContain("None selected");
  expect(await page.evaluate(FIELD_VALUES)).toEqual(["Ana", "Go."]);
  expect(await isDisabled(page)).toBe(true);
  // The button that held the focus is off now: the focus is on what happened, not on the page.
  expect(await focused(page)).toEqual({
    tag: "DIV",
    text: "Approved add-cart, add-login by Ana.",
  });

  // Enter in a field submits; with the last brief the form goes, and the focus with it to the new notice.
  await page.click(box("add-search"));
  await page.focus("input[name='note']");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector("form") === null);
  expect(sent).toHaveLength(2);
  expect(await textOf(page, "main")).toEqual([expect.stringContaining("No brief awaits approval")]);
  expect(await focused(page)).toEqual({ tag: "DIV", text: "Approved add-search by Ana." });
  expect(await textOf(page, "section h2")).toEqual(["Approved through an agent"]);
  expect(faults).toEqual([]);
  await page.close();
}, 60_000);

test("report.dashboard.28: the list at the top says which briefs can be approved, leads to each, and follows the page", async () => {
  const long = (changeId: string, over: Partial<Brief> = {}): Brief =>
    brief(changeId, {
      sections: [
        {
          key: "intent",
          role: "context",
          heading: "Intent",
          line: 3,
          body: Array.from({ length: 20 }, () => [`What ${changeId} changes.`, ""]).flat(),
          steps: [],
        },
      ],
      ...over,
    });
  const briefs = [
    long("add-cart"),
    long("add-login", {
      approvable: false,
      findings: [
        {
          level: "error",
          fixed: false,
          rule: "brief.placeholder",
          line: 7,
          message: "TODO",
          hint: "write it",
          section: "intent",
          blocksApproval: true,
        },
      ],
      counts: { blockers: 1, advisories: 0 },
    }),
    long("add-search"),
    long("add-sync"),
  ];
  api = {
    list: () =>
      Response.json({ ok: true, data: { briefs, relayed: [], delegated: [], unreadable: [] } }),
    approve: () =>
      Response.json({
        ok: true,
        data: {
          approvedBy: "Ana",
          policyApproved: false,
          approvals: [{ change: "add-cart", outcome: "written" }],
        },
      }),
  };
  const { page, faults } = await open("ready");
  await page.setViewport({ width: 1440, height: 900 });

  const rows = "[data-overview] li:not([aria-hidden])";
  expect(await textOf(page, "[data-overview] p")).toEqual(["3 of 4 briefs can be approved"]);
  expect(await textOf(page, rows)).toEqual([
    "add-cart can be approved",
    "add-loginNot approvable yet: 1 blocker to clear in the brief.",
    "add-search can be approved",
    "add-sync can be approved",
  ]);
  // The cards stand in the same order, and the list is above the form.
  expect(await textOf(page, "article h2")).toEqual([
    "add-cart",
    "add-login",
    "add-search",
    "add-sync",
  ]);
  expect(await top(page, "[data-overview]")).toBeLessThan(await top(page, "form"));
  expect(
    await page.$$eval(rows, (items) =>
      items.map((item) => item.querySelector("svg")!.classList.contains("lucide-lock")),
    ),
  ).toEqual([false, true, false, false]);
  // The form is still on the first screen.
  expect(await page.$eval(BUTTON, (b) => b.getBoundingClientRect().bottom)).toBeLessThan(900);

  // A link brings its card into view, with its top clear of the edge, and puts the focus on its title.
  const inView = (changeId: string) =>
    page.$eval(`article[data-change="${changeId}"]`, (card) => {
      const { top } = card.getBoundingClientRect();
      return top > 0 && top < 100;
    });
  await page.click(`${rows} [data-change="add-search"] a`);
  expect(await inView("add-search")).toBe(true);
  expect(await focused(page)).toEqual({ tag: "H2", text: "add-search" });
  await page.focus(`${rows} [data-change="add-login"] a`);
  await page.keyboard.press("Enter");
  expect(await inView("add-login")).toBe(true);
  expect(await focused(page)).toEqual({ tag: "H2", text: "add-login" });

  await page.click(box("add-cart"));
  await page.type("input[name='by']", "Ana");
  await page.type("input[name='note']", "Go.");
  await page.click(BUTTON);
  await page.waitForFunction(
    () =>
      document.querySelectorAll("article").length === 3 &&
      document.querySelectorAll("[data-overview] li:not([aria-hidden])").length === 3,
  );
  expect(await textOf(page, "[data-overview] p")).toEqual(["2 of 3 briefs can be approved"]);
  expect(await textOf(page, rows)).toEqual([
    "add-loginNot approvable yet: 1 blocker to clear in the brief.",
    "add-search can be approved",
    "add-sync can be approved",
  ]);
  expect(faults).toEqual([]);
  await page.close();
}, 60_000);

test("report.dashboard.20: of three waiting briefs the two approvable ones are approved, and the total counts the third", async () => {
  const waiting = advised("add-search", 3);
  const blocked: Brief = {
    ...waiting,
    findings: [
      ...waiting.findings,
      {
        level: "error",
        fixed: false,
        rule: "brief.placeholder",
        line: 7,
        message: "TODO",
        hint: "write it",
        section: "intent",
        blocksApproval: true,
      },
    ],
    counts: { blockers: 1, advisories: 3 },
    approvable: false,
  };
  const briefs = [advised("add-cart", 1), advised("add-login", 2), blocked];
  const sent: unknown[] = [];
  api = {
    list: () =>
      Response.json({ ok: true, data: { briefs, relayed: [], delegated: [], unreadable: [] } }),
    approve(body) {
      sent.push(body);
      return Response.json({
        ok: true,
        data: {
          approvedBy: "Ana",
          policyApproved: false,
          approvals: [
            { change: "add-cart", outcome: "written" },
            { change: "add-login", outcome: "written" },
          ],
        },
      });
    },
  };
  const { page, faults } = await open("ready");
  expect(await textOf(page, "main p")).toContain("6 advisories in 3 of 3 briefs.");
  expect(
    await page.$$eval("article input[type='checkbox']", (boxes) =>
      boxes.map((input) => (input as HTMLInputElement).disabled),
    ),
  ).toEqual([false, false, true]);

  await page.click(box("add-cart"));
  await page.click(box("add-login"));
  await page.type("input[name='by']", "Ana");
  await page.type("input[name='note']", "Go.");
  await page.click(BUTTON);
  await page.waitForFunction(() => document.querySelectorAll("article").length === 1);

  expect(sent).toEqual([
    {
      by: "Ana",
      note: "Go.",
      briefs: [
        { changeId: "add-cart", sha256: briefs[0]!.sha256 },
        { changeId: "add-login", sha256: briefs[1]!.sha256 },
      ],
    },
  ]);
  expect(await textOf(page, "[data-slot='inline-alert'][role='status']")).toEqual([
    "Approved add-cart, add-login by Ana.",
  ]);
  expect(await textOf(page, "article h2")).toEqual(["add-search"]);
  expect(await textOf(page, "main p")).toContain("3 advisories in 1 of 1 brief.");
  expect(faults).toEqual([]);
  await page.close();
}, 60_000);

const SCRIPT = "<script>window.briefRan = true</script>";
const IMAGE = '<img src="x" onerror="window.briefRan = true">';

const STALE =
  ".canon/changes/add-script/brief.md changed after this page loaded it, so the answer given here is not about the brief as it is now; nothing was recorded";

test("format.approvals.09: an approval beside a changed policy says that the policy needs its own", async () => {
  api = {
    list: () =>
      Response.json({
        ok: true,
        data: { briefs: [brief("add-cart")], relayed: [], delegated: [], unreadable: [] },
      }),
    approve: () =>
      Response.json({
        ok: true,
        data: {
          approvedBy: "Ana",
          policyApproved: false,
          approvals: [{ change: "add-cart", outcome: "written" }],
        },
        meta: { warnings: [{ code: "POLICY_CHANGED_SINCE_APPROVAL", message: "changed" }] },
      }),
  };
  const { page, faults } = await open("ready");
  await page.click(box("add-cart"));
  await page.type("input[name='by']", "Ana");
  await page.type("input[name='note']", "Go.");
  await page.click(BUTTON);
  await page.waitForFunction(() => document.querySelectorAll("article").length === 0);
  expect(await textOf(page, "[data-slot='inline-alert'][role='status']")).toEqual([
    "Approved add-cart by Ana. The policy needs its own approval: run canon policy approve.",
  ]);
  expect(faults).toEqual([]);
  await page.close();
}, 30_000);

test("report.dashboard.21: markup in a brief is text, Approve waits, and a refusal names the brief and changes nothing", async () => {
  const hostile = brief("add-script", {
    text: `# ${SCRIPT}\n${IMAGE}\n`,
    sections: [
      {
        key: "intent",
        role: "context",
        heading: SCRIPT,
        line: 1,
        body: [SCRIPT, "", `- ${IMAGE}`],
        steps: [],
      },
    ],
    findings: [
      {
        level: "warn",
        fixed: false,
        rule: "prose.evaluative",
        line: 1,
        message: SCRIPT,
        hint: IMAGE,
        section: "intent",
        blocksApproval: false,
      },
    ],
    counts: { blockers: 0, advisories: 1 },
  });
  let requests = 0;
  const briefs = [hostile, brief("add-login")];
  api = {
    list: () =>
      Response.json({ ok: true, data: { briefs, relayed: [], delegated: [], unreadable: [] } }),
    approve() {
      requests += 1;
      if (requests > 1) return new Response("gone", { status: 502 });
      // Word for word what `canon dashboard` answers when the one selected brief changed.
      return Response.json(
        {
          ok: false,
          error: {
            code: "BRIEF_PAGE_STALE",
            field: "/sha256",
            hint: { text: "reload the page, read the brief as it is now, then approve it again" },
            message: STALE,
            refused: true,
            retryable: false,
          },
        },
        { status: 409 },
      );
    },
  };
  const { page, faults } = await open("ready");

  expect(await page.$$("#root script, #root img")).toEqual([]);
  expect(await page.evaluate(() => "briefRan" in window)).toBe(false);
  const [card] = await textOf(page, "article[data-change='add-script']");
  expect(card).toContain(SCRIPT);
  expect(card).toContain(IMAGE);

  expect(await isDisabled(page)).toBe(true);
  expect(await stillNeeded(page)).toBe("Still needed: a brief");
  await page.click(box("add-script"));
  expect(await isDisabled(page)).toBe(true);
  expect(await stillNeeded(page)).toBe("Still needed: your name, your answer");
  const cardTop = await top(page, "article");
  await page.type("input[name='by']", "Ana");
  expect(await isDisabled(page)).toBe(true);
  expect(await stillNeeded(page)).toBe("Still needed: your answer");
  await page.type("input[name='note']", "  ");
  expect(await isDisabled(page)).toBe(true);
  await page.type("input[name='note']", "Go.");
  expect(await isDisabled(page)).toBe(false);
  expect(await stillNeeded(page)).toBeNull();
  // The line keeps its room, so nothing moved while typing.
  expect(await top(page, "article")).toBe(cardTop);
  expect(requests).toBe(0);

  await page.click(BUTTON);
  await page.waitForSelector("[role='alert']");
  const [refusal] = await textOf(page, "[role='alert']");
  expect(refusal).toContain("The brief was refused, so it was not approved");
  expect(refusal).toContain(`add-script BRIEF_PAGE_STALE: ${STALE}`);
  expect(refusal).toContain("reload the page, read the brief as it is now");
  expect(await textOf(page, "[role='alert'] button")).toEqual(["Reload the page"]);
  // It is announced once: one live region holds it, and that one is the alert.
  expect(
    await page.$$eval("[role='alert'], [role='status'], [aria-live]", (regions) =>
      regions
        .filter((region) => region.textContent?.includes("it was not approved"))
        .map((region) => region.getAttribute("role")),
    ),
  ).toEqual(["alert"]);
  // The refused card says so beside its title, and only that one.
  expect(await textOf(page, "article h2")).toEqual(["add-scriptRefused", "add-login"]);
  // The list neither marks nor counts it as one that can be approved.
  expect(await textOf(page, "[data-overview] p")).toEqual(["1 of 2 briefs can be approved"]);
  expect(await textOf(page, "[data-overview] li")).toEqual([
    "add-scriptRefused",
    "add-login can be approved",
  ]);
  // Its tick fades out where the badge says it now.
  await page.waitForFunction(
    () => !document.querySelector("[data-overview] [data-change='add-script'] .lucide-check"),
  );
  expect(
    await page.$$eval("article", (cards) =>
      cards.map((one) => [one.dataset.change, one.dataset.refused !== undefined]),
    ),
  ).toEqual([
    ["add-script", true],
    ["add-login", false],
  ]);
  expect(await page.$$("[data-slot='inline-alert']")).toEqual([]);
  expect(await textOf(page, "form [role='status']")).toContain("1 selected");
  expect(await page.evaluate(FIELD_VALUES)).toEqual(["Ana", "  Go."]);
  expect(await isDisabled(page)).toBe(false);
  expect((await focused(page)).text).toBe("Approve selected");

  // An answer that is not the server's document: the request failed, and the page says so.
  await page.click(BUTTON);
  await page.waitForFunction(() =>
    document.querySelector("[role='alert']")?.textContent?.startsWith("The request failed: "),
  );
  expect(await page.$$("article")).toHaveLength(2);
  expect(faults).toEqual([]);
  await page.close();
}, 60_000);

test("the page says why when the briefs cannot be loaded", async () => {
  api = {
    list: () =>
      Response.json(
        { ok: false, error: { code: "REPO_NOT_FOUND", message: "no .canon directory here" } },
        { status: 500 },
      ),
    approve: () => new Response(null, { status: 404 }),
  };
  const { page, faults } = await open("error");

  expect(await textOf(page, "main [role='alert']")).toEqual([
    "Failed to load the briefs: REPO_NOT_FOUND: no .canon directory here",
  ]);
  expect(await page.$$("form, article")).toEqual([]);
  expect(faults).toEqual([]);
  await page.close();
}, 60_000);
