import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import type { Server } from "bun";
import type { Browser, Page } from "puppeteer-core";
import type {
  BoardDesign,
  BoardDesignSection,
  BriefList,
  ChangeView,
  Me,
  PortfolioBoard,
  RepoBoard,
  ScenarioLedger,
  SpecDetail,
  SpecList,
  VaultResearchResponse,
} from "../src/web-api";
import { launchBrowser } from "./browser";
import { atPartStrength, framesUntilStill, watchFromHere, watchFromStart } from "./frames";

// The server's pages as built (`dist-web`, so `bun run build` first) in a real browser, over a stand-in that keeps the
// calls under `/web/api/` in memory.

const DIST = new URL("../dist-web", import.meta.url).pathname;
const PAGE = "/web/acme/widget/changes/sign-in";
const LIST = "/web/acme/widget";
const CALLS = "/web/api/repos/acme/widget/changes/sign-in";
const DIGEST = `sha256:${"3f9c2a71".repeat(8)}`;

interface Api {
  /** What the server holds of the change's files and attachments, by the end of its address. */
  held: Record<string, Blob>;
  /** Until when it keeps a request for one of them waiting. */
  sent: Promise<void>;
  me: Me;
  change: ChangeView;
  briefs: BriefList;
  specs: SpecList;
  specById: Record<string, SpecDetail>;
  scenarios: ScenarioLedger;
  /** Last query string received by `/web/api/board` or `/web/api/repos/acme/widget/board`. */
  lastBoardQuery?: string;
  portfolioBoard: PortfolioBoard;
  repoBoard: RepoBoard;
  vaultResearch: VaultResearchResponse;
  approve: (body: unknown) => Response;
  /** The status the change's call is refused with, when it is. */
  refused?: number;
  /** How many calls of `/web/api/me` find the sign-on expired before one answers. */
  expired: number;
  /** What the sign-on in front of the server does with such a call. */
  signedOut: () => Response;
}

let api: Api;
let server: Server<undefined>;
/** The sign-on's own page, on another origin. */
let signOn: Server<undefined>;
let browser: Browser;

const unauthorized = () =>
  Response.json(
    { ok: false, error: { code: "AUTHENTICATION_REQUIRED", message: "expired" } },
    { status: 401 },
  );
const redirected = () => Response.redirect(`http://127.0.0.1:${signOn.port}/login`, 302);

/** A file as the server answers for it: the part that is asked for, else the whole. */
function part(file: Blob, range: string | null): Response {
  const asked = /^bytes=(\d+)-(\d*)$/.exec(range ?? "");
  const headers = { "content-type": file.type, "accept-ranges": "bytes" };
  if (!asked) return new Response(file, { headers });
  const from = Number(asked[1]);
  const to = Math.min(asked[2] ? Number(asked[2]) : Infinity, file.size - 1);
  return new Response(file.slice(from, to + 1, file.type), {
    status: 206,
    headers: { ...headers, "content-range": `bytes ${from}-${to}/${file.size}` },
  });
}

function waitingChange(): ChangeView {
  return {
    change: "sign-in",
    title: "The sign-in page",
    status: "waiting",
    complete: true,
    links: { state: "present", items: [] },
    brief: {
      state: "present",
      approvalDigest: DIGEST,
      body: "# The sign-in page\n",
      blockers: [],
      sections: [
        {
          key: "flow",
          role: "contract",
          heading: "User flow",
          line: 3,
          body: [
            "People arrive here from a link in an invitation.",
            "",
            "1. F1 A person types their name → the page shows it.",
          ],
          steps: [{ id: "F1", text: "F1 A person types their name → the page shows it.", line: 7 }],
        },
      ],
    },
    approval: { state: "missing", current: false },
    reviews: { state: "present", items: [] },
    findings: {
      state: "present",
      items: [
        {
          id: "sign-in_1_1_5d0c19ab",
          record: {
            at: "2026-12-20T09:00:00Z",
            actor: { agent_id: "rev" },
            round: 1,
            seq: 1,
            severity: "note",
            disposition: "open",
            reviewer: "rev",
            summary: "The empty field has no words",
          },
        },
      ],
    },
    evidence: { state: "present", items: [] },
    files: { state: "present", items: [] },
  };
}

const APPROVER: Me = {
  name: "Ana",
  email: "ana@example.com",
  mayApprove: true,
  approvers: ["Ana", "Sam"],
  repositories: ["acme/widget"],
};

beforeAll(async () => {
  signOn = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response("sign on") });
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/web/api/me") {
        if (api.expired > 0) {
          api.expired -= 1;
          return api.signedOut();
        }
        return Response.json({ ok: true, data: api.me });
      }
      if (pathname === "/web/api/repos/acme/widget/briefs")
        return Response.json({ ok: true, data: api.briefs });
      if (pathname === "/web/api/repos/acme/widget/specs")
        return Response.json({ ok: true, data: api.specs });
      if (pathname.startsWith("/web/api/repos/acme/widget/specs/")) {
        const id = decodeURIComponent(pathname.slice("/web/api/repos/acme/widget/specs/".length));
        const found = api.specById[id];
        return found
          ? Response.json({ ok: true, data: found })
          : Response.json(
              { ok: false, error: { code: "TEXT_NOT_FOUND", message: "there is no such spec" } },
              { status: 404 },
            );
      }
      if (pathname === "/web/api/board") {
        api.lastBoardQuery = new URL(request.url).search;
        return Response.json({ ok: true, data: api.portfolioBoard });
      }
      if (pathname === "/web/api/vault/research") {
        const q = new URL(request.url).searchParams.get("q")?.toLowerCase() ?? "";
        const items = q
          ? api.vaultResearch.items.filter(
              (item) => item.title.toLowerCase().includes(q) || item.id.toLowerCase().includes(q),
            )
          : api.vaultResearch.items;
        return Response.json({
          ok: true,
          data: { ...api.vaultResearch, total: items.length, items },
        });
      }
      if (pathname === "/web/api/repos/acme/widget/board") {
        api.lastBoardQuery = new URL(request.url).search;
        return Response.json({ ok: true, data: api.repoBoard });
      }
      if (pathname === "/web/api/repos/acme/widget/scenarios")
        return Response.json({ ok: true, data: api.scenarios });
      if (pathname === CALLS)
        return api.refused
          ? Response.json(
              { ok: false, error: { code: "INPUT_INVALID", message: "the input is not taken" } },
              { status: api.refused },
            )
          : Response.json({ ok: true, data: api.change });
      if (pathname === `${CALLS}/approve` && request.method === "POST")
        return api.approve(await request.json());
      const held = api.held[pathname.split("/").at(-1)!];
      if (pathname.includes("/attachments/")) await api.sent;
      if (held) return part(held, request.headers.get("range"));
      if (pathname.startsWith("/web/api/")) return new Response(null, { status: 404 });
      const file = pathname.startsWith("/web/assets/")
        ? `${DIST}${pathname.slice("/web".length)}`
        : `${DIST}/web.html`;
      return new Response(Bun.file(file));
    },
  });
  browser = await launchBrowser();
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
  await signOn?.stop(true);
}, 60_000);

beforeEach(() => {
  api = {
    held: {},
    sent: Promise.resolve(),
    me: APPROVER,
    change: waitingChange(),
    briefs: { complete: true, briefs: [] },
    specs: { complete: true, specs: [] },
    specById: {},
    scenarios: { subjects: [], unowned: [], scenarios: [] },
    portfolioBoard: {
      asOf: "2026-12-31T00:00:00Z",
      repos: [],
      errors: [],
      omittedRepos: 0,
      summary: {
        reposTotal: 0,
        reposHealthy: 0,
        worksOpen: 0,
        worksBlocked: 0,
        milestonesTotal: 0,
        milestonesDone: 0,
        milestonesAtRisk: 0,
        milestonesLate: 0,
        waitingOnOperator: 0,
      },
      waitingOnOperator: [],
      hotSheet: { completed: [], atRiskOrBlocked: [], needsDecision: [] },
    },
    repoBoard: {
      asOf: "2026-12-31T00:00:00Z",
      repository: "acme/widget",
      health: "ok",
      summary: {
        worksTotal: 0,
        worksOpen: 0,
        worksBlocked: 0,
        worksClosed: 0,
        milestonesTotal: 0,
        milestonesDone: 0,
        milestonesLate: 0,
        subjectsTotal: 0,
        subjectsBlocked: 0,
        blockersTotal: 0,
        openAsks: 0,
        overdueWaits: 0,
      },
      works: [],
      blockers: [],
    },
    vaultResearch: { configured: false, total: 0, items: [] },
    approve: () => new Response(null, { status: 500 }),
    expired: 0,
    signedOut: unauthorized,
  };
});

async function open(width = 1200, path = PAGE): Promise<Page> {
  const page = await browser.newPage();
  const touch = width < 768;
  await page.setViewport({ width, height: 800, hasTouch: touch, isMobile: touch });
  await page.goto(`http://127.0.0.1:${server.port}${path}`);
  await page.waitForSelector('body[data-status="ready"]');
  return page;
}

/** The words of every button that can be pressed inside the approval box: one on its way out cannot. */
const approvalButtons = (page: Page) =>
  page.$$eval("[data-approval] button:not([disabled])", (buttons) =>
    buttons
      .filter((button) => !button.closest("[inert], [aria-hidden='true']"))
      .map((button) => (button as HTMLElement).innerText.trim()),
  );

/** Waits until what a new answer or a new page took the place of is gone. */
const still = (page: Page) =>
  page.waitForFunction(
    () => !document.querySelector("[data-present='false'], [data-slot='presence'][inert]"),
    { timeout: 5_000 },
  );

const shows = (page: Page, words: string) =>
  page.evaluate((words) => document.body.innerText.includes(words), words);

/** Waits until the page says `words`; fails well within the test's time, showing what it says instead. */
const says = (page: Page, words: string) =>
  page
    .waitForFunction((words) => document.body.innerText.includes(words), { timeout: 5_000 }, words)
    .catch(async () => {
      const text = await page.evaluate(() => document.body.innerText);
      throw new Error(`the page does not say "${words}": ${text}`);
    });

test("server.web.07 a person who may not approve sees no button to approve", async () => {
  api.me = { ...APPROVER, name: "sub-9", email: "bo@example.com", mayApprove: false };
  const page = await open();
  await says(page, "Waiting for Ana or Sam.");
  expect(await approvalButtons(page)).toEqual([]);
  const approving = await page.$$eval(
    "button, a",
    (all) => all.filter((one) => /approv/i.test(one.textContent ?? "")).length,
  );
  expect(approving).toBe(0);
  await page.close();
}, 30_000);

test("server.web.03 the click sends the digest the page showed, and the page then says who approved", async () => {
  let sent: unknown;
  // the line canon writes into the brief when it records the approval
  const record = `Approved: Ana 2026-12-24T03:00:00Z (approval) — "Approved on the web" (brief ${DIGEST})`;
  api.approve = (body) => {
    sent = body;
    const change = waitingChange();
    change.status = "approved";
    change.approval = {
      state: "present",
      approver: "Ana",
      at: "2026-12-24T03:00:00Z",
      current: true,
    };
    change.brief.body = `# The sign-in page\n\n## Out of scope\n\nSocial sign-in.\n\n${record}\n`;
    change.brief.sections.push({
      key: "out_of_scope",
      role: "contract",
      heading: "Out of scope",
      line: 9,
      body: ["Social sign-in.", "", record],
      steps: [],
    });
    api.change = change;
    return Response.json({ ok: true, data: {} });
  };
  const page = await open();
  expect(await approvalButtons(page)).toEqual(["Approve brief"]);
  await says(
    page,
    `Approving as Ana (${DIGEST.slice(7, 15)}), with 1 open finding. Once approved, work on it can start.`,
  );
  await page.locator("[data-approval] button").click();
  await says(page, "Approved by Ana");
  await says(page, "All briefs");
  expect(sent).toEqual({ digest: DIGEST });
  expect(await approvalButtons(page)).toEqual([]);
  // the approval box says it; the brief's text does not repeat it, the raw brief keeps it
  await says(page, "Social sign-in.");
  expect(await shows(page, "(brief sha256:")).toBe(false);
  const raw = '[data-part="Brief"]';
  expect(await page.$eval(`${raw} pre`, (one) => one.textContent)).toContain("(brief sha256:");
  // opened by keyboard
  await page.focus(`${raw} button`);
  await page.keyboard.press("Enter");
  await page.waitForSelector(`${raw} button[aria-expanded="true"]`, { timeout: 5_000 });
  await page.waitForSelector(`${raw} pre`, { visible: true, timeout: 5_000 });
  await page.close();
}, 30_000);

test("server.web.03 an approval beside a changed policy says the gate stays closed", async () => {
  api.approve = () => {
    const change = waitingChange();
    change.status = "approved";
    change.policy = "changed";
    change.approval = { state: "present", approver: "Ana", current: true };
    api.change = change;
    return Response.json({ ok: true, data: {} });
  };
  const page = await open();
  await page.locator("[data-approval] button").click();
  await says(
    page,
    "Work on it can start, but the gate stays closed until the policy itself is approved: canon policy approve --approver <name>",
  );
  await page.close();
}, 30_000);

test("server.web.03 an approval that is recorded stays approved when the page cannot be read again", async () => {
  api.approve = () => {
    api.refused = 500;
    return Response.json({ ok: true, data: {} });
  };
  const page = await open();
  await page.locator("[data-approval] button").click();
  await says(page, "This page could not be read again.");
  await says(page, "Approved by Ana");
  await still(page);
  expect(await approvalButtons(page)).toEqual(["Reload"]);
  expect(await shows(page, "Waiting for approval")).toBe(false);
  await page.close();
}, 30_000);

test(
  "server.web.03 the approval box does not move in any frame while the approval is shown, on a phone and a wide window",
  async () => {
    api.approve = () => {
      const change = waitingChange();
      change.status = "approved";
      change.approval = {
        state: "present",
        approver: "Ana",
        at: "2026-12-24T03:00:00Z",
        current: true,
      };
      api.change = change;
      return Response.json({ ok: true, data: {} });
    };
    for (const width of [375, 1280]) {
      api.change = waitingChange();
      const page = await open(width);
      await still(page);
      await watchFromHere(page, { box: "#approval", header: "[data-change] > header" });
      await page.locator("[data-approval] button").click();
      await says(page, "Approved by Ana");
      const frames = await framesUntilStill(page);
      const places = (name: string) =>
        new Set(frames.flatMap((frame) => frame[name]!.map((one) => `${one.top}+${one.height}`)));
      expect([width, ...places("header")]).toHaveLength(2);
      expect([width, ...places("box")]).toHaveLength(2);
      await page.close();
    }
  },
  { timeout: 60_000, retry: 2 },
);

test("server.web.03 a click that gets no answer does not say that nothing was approved", async () => {
  api.approve = () => new Response("bad gateway", { status: 502 });
  const page = await open();
  await page.locator("[data-approval] button").click();
  await says(page, "It is not known whether your approval was recorded.");
  expect(await shows(page, "Nothing was approved")).toBe(false);
  expect(await approvalButtons(page)).toEqual(["Reload"]);
  await page.close();
}, 30_000);

test("server.web.04 a press the server does not take says why under Details, and does not blame a wrong address on the person", async () => {
  const cases = [
    {
      code: "ORIGIN_MISMATCH",
      status: 403,
      why: "the approval came from http://10.0.0.9, and this server is set up for https://canon.example.com",
      says: "this address is not the one the server is set up for. Tell whoever runs it.",
      buttons: ["Details"],
    },
    {
      code: "GATE_BLOCKED",
      status: 409,
      why: "the brief has a problem canon names here",
      says: "Nothing was approved. Reload the page, then approve again.",
      buttons: ["Reload", "Details"],
    },
  ];
  for (const { code, status, why, says: line, buttons } of cases) {
    api.approve = () => Response.json({ ok: false, error: { code, message: why } }, { status });
    const page = await open(375);
    await page.locator("[data-approval] button").click();
    await says(page, line);
    expect(await shows(page, "you may not approve")).toBe(false);
    expect(await approvalButtons(page)).toEqual(buttons);
    expect(await shows(page, why)).toBe(false);
    await page.locator('[data-approval] button[aria-expanded="false"]').click();
    await says(page, why);
    await page.close();
  }
}, 30_000);

test("a brief that cannot be read is offered a reload where it stands", async () => {
  api.change.brief = { state: "unreadable", blockers: [], sections: [] };
  api.change.complete = false;
  const page = await open();
  await says(page, "The brief cannot be read now.");
  await says(page, "Part of this brief cannot be read.");
  expect(await approvalButtons(page)).toEqual(["Reload"]);
  await page.close();
}, 30_000);

test("server.web.08 a brief changed since the page opened is not approved, and its new version marks what differs", async () => {
  api.approve = () =>
    Response.json(
      { ok: false, error: { code: "BRIEF_PAGE_STALE", message: "it changed" } },
      { status: 409 },
    );
  const page = await open(375);
  await page.locator("[data-approval] button").click();
  await says(page, "This brief changed after you opened the page. Nothing was approved.");
  await still(page);
  expect(await approvalButtons(page)).toEqual(["Read the new version"]);

  const change = waitingChange();
  change.brief.approvalDigest = `sha256:${"b".repeat(64)}`;
  change.brief.sections[0]!.body = [
    "People arrive here from a link in an invitation.",
    "",
    "A picture of it is wanted too.",
    "",
    "1. F1 A person types their name → the page shows it.",
  ];
  api.change = change;
  await watchFromHere(page, { change: "[data-change='sign-in']" });
  await page.locator("[data-approval] button").click();
  await page.waitForSelector("[data-changed]");
  expect(atPartStrength(await framesUntilStill(page), "change")).not.toEqual([]);
  await still(page);
  expect(
    await page.$$eval("[data-slot='marker-highlight']", (all) => all.map((one) => one.textContent)),
  ).toEqual(["A picture of it is wanted too."]);
  expect(
    await page.$eval("[data-changed]", (one) => one.closest("section")?.dataset["section"]),
  ).toBe("flow");
  expect(await approvalButtons(page)).toEqual(["Approve brief"]);
  await page.close();
}, 30_000);

test(
  "what arrives, answers and leaves on a page does so over several frames, with reduced motion too",
  async () => {
    api.approve = () => new Response("bad gateway", { status: 502 });
    for (const motion of ["no-preference", "reduce"]) {
      const page = await browser.newPage();
      await page.setViewport({ width: 375, height: 300, hasTouch: true, isMobile: true });
      await page.emulateMediaFeatures([{ name: "prefers-reduced-motion", value: motion }]);
      await watchFromStart(page, {
        change: "[data-change='sign-in']",
        bar: "[data-approval-bar]",
      });
      await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
      await page.waitForSelector("[data-approval-bar]");
      const arrived = await framesUntilStill(page);
      expect(atPartStrength(arrived, "change")).not.toEqual([]);
      expect(atPartStrength(arrived, "bar")).not.toEqual([]);

      await watchFromHere(page, { bar: "[data-approval-bar]" });
      await page.locator("[data-approval-bar] a").click();
      expect(atPartStrength(await framesUntilStill(page), "bar")).not.toEqual([]);

      await watchFromHere(page, { answer: "[data-approval] [data-slot='swap-view']" });
      await page.locator("[data-approval] button").click();
      await says(page, "It is not known whether");
      expect(atPartStrength(await framesUntilStill(page), "answer")).not.toEqual([]);
      await page.close();
    }
  },
  { timeout: 60_000, retry: 2 },
);

test("the first Tab offers a way past the header to the page", async () => {
  const page = await open();
  await page.keyboard.press("Tab");
  expect(await page.evaluate(() => document.activeElement?.textContent)).toBe("Skip to content");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => document.activeElement?.id)).toBe("main");
  await page.close();
}, 30_000);

test("server.web.09 an expired sign-on loads the page again, as a 401 or as a redirect to the sign-on", async () => {
  for (const signedOut of [unauthorized, redirected]) {
    api.expired = 1;
    api.signedOut = signedOut;
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
    await page.waitForSelector('[data-change="sign-in"] h1');
    expect(api.expired).toBe(0);
    await page.close();
  }
}, 30_000);

test("server.web.09 a click with an expired sign-on says nothing was approved and offers to sign in", async () => {
  for (const signedOut of [unauthorized, redirected]) {
    api.approve = signedOut;
    const page = await open(375);
    await page.locator("[data-approval] button").click();
    await says(page, "You were signed out. Nothing was approved. Sign in, then approve again.");
    await still(page);
    expect(await approvalButtons(page)).toEqual(["Sign in"]);
    // signing in loads the page again and comes back to the approval
    await page.setViewport({ width: 375, height: 300, hasTouch: true, isMobile: true });
    await page.evaluateOnNewDocument(() => {
      addEventListener("pagereveal", (event) => {
        const crossing = (event as Event & { viewTransition?: unknown }).viewTransition;
        Object.assign(window, { isCrossed: crossing != null });
      });
    });
    await Promise.all([page.waitForNavigation(), page.locator("[data-approval] button").click()]);
    await page.waitForSelector('body[data-status="ready"]');
    // the page crosses into the one loaded again: it is not gone in one frame
    expect(await page.evaluate(() => (window as { isCrossed?: boolean }).isCrossed)).toBe(true);
    await page.waitForFunction(() => {
      const box = document.querySelector("#approval")!.getBoundingClientRect();
      return box.top < window.innerHeight && box.bottom > 0;
    });
    await page.close();
  }
}, 30_000);

test("server.web.06 on a phone the brief reads whole, what it says before its first step too, with no sideways scroll", async () => {
  const page = await open(375);
  await says(page, "People arrive here from a link in an invitation.");
  await says(page, "The empty field has no words");
  await says(page, "5d0c19ab");
  // a part that holds nothing has no card
  const parts = await page.$$eval("[data-part]", (all) =>
    all.map((one) => one.getAttribute("data-part")),
  );
  expect(parts).toEqual(["Brief", "Open findings"]);
  const width = await page.evaluate(() => document.documentElement.scrollWidth);
  expect(width).toBeLessThanOrEqual(375);
  // what a finger presses above the brief is 44 px tall
  const heights = await page.$$eval("header a", (all) =>
    all.filter((one) => one.checkVisibility()).map((one) => one.getBoundingClientRect().height),
  );
  expect(heights.length).toBeGreaterThanOrEqual(3);
  expect(Math.min(...heights)).toBeGreaterThanOrEqual(44);
  // the way to the approval is at the foot of the screen until the box is on it
  await page.setViewport({ width: 375, height: 300, hasTouch: true, isMobile: true });
  await page.locator("[data-approval-bar] a").click();
  await page.waitForSelector("[data-approval-bar]", { hidden: true });
  await page.close();
}, 30_000);

/** A video of a second that the browser itself makes, so that no file of one lies in the repository. */
async function filmed(page: Page): Promise<Blob> {
  const { type, bytes } = await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    canvas.width = 64;
    canvas.height = 36;
    const brush = canvas.getContext("2d")!;
    const recorder = new MediaRecorder(canvas.captureStream(20), { mimeType: "video/webm" });
    const chunks: Blob[] = [];
    recorder.ondataavailable = ({ data }) => chunks.push(data);
    const done = new Promise((resolve) => (recorder.onstop = resolve));
    recorder.start();
    for (let n = 0; n < 20; n++) {
      brush.fillStyle = `hsl(${n * 18} 80% 50%)`;
      brush.fillRect(0, 0, 64, 36);
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    recorder.stop();
    await done;
    const film = new Blob(chunks);
    return { type: "video/webm", bytes: [...new Uint8Array(await film.arrayBuffer())] };
  });
  return new Blob([new Uint8Array(bytes)], { type });
}

test("server.web.19 on a phone a picture is shown and a video plays in place, and nothing moves when they load", async () => {
  const PICTURE = new Blob(
    [
      `<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="2400"><rect width="1600" height="2400"/></svg>`,
    ],
    { type: "image/svg+xml" },
  );
  const maker = await open(375);
  api.held = { "run.webm": await filmed(maker), "wide.png": PICTURE, "design~shot.png": PICTURE };
  await maker.close();
  const actor = { agent_id: "impl" };
  api.change.evidence.items = [
    {
      id: "sign-in_5d0c19ab",
      freshness: "current",
      record: {
        at: "2026-12-20T09:00:00Z",
        actor,
        scenario_id: "auth.sign-in.01",
        verification: "faithful",
        attachments: [
          { path: "out/run.webm", sha256: "a".repeat(64) },
          { path: "out/wide.png", sha256: "b".repeat(64) },
          { path: "out/gone.png", sha256: "c".repeat(64) },
          { path: "out/junit.xml", sha256: "d".repeat(64) },
        ],
      },
    },
  ];
  api.change.files.items = [
    { id: "design~shot.png", name: "design/shot.png", state: "present", bytes: 2048 },
    { id: "receipt.json", name: "receipt.json", state: "present", bytes: 12 },
  ];
  const page = await open(375);
  await page.evaluate(() => {
    const seen = window as unknown as { moved: number };
    seen.moved = 0;
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries())
        seen.moved += (entry as unknown as { value: number }).value;
    }).observe({ type: "layout-shift", buffered: true });
  });
  await says(page, "3 pictures, 1 video");
  const names = await page.$$eval("[data-medium] figcaption", (all) =>
    all.map((one) => (one as HTMLElement).innerText),
  );
  expect(names).toEqual([
    "run.webm · auth.sign-in.01",
    "wide.png · auth.sign-in.01",
    "gone.png · auth.sign-in.01",
    "design/shot.png · 2 KB",
  ]);
  // the video plays where it stands, with its controls and without taking the screen
  const video = (await page.$("video"))!;
  await video.scrollIntoView();
  const played = await video.evaluate(async (video) => {
    const { controls, playsInline } = video;
    video.muted = true;
    await video.play();
    await new Promise((resolve) => video.addEventListener("timeupdate", resolve, { once: true }));
    return { controls, playsInline, width: video.videoWidth, at: video.currentTime > 0 };
  });
  expect(played).toEqual({ controls: true, playsInline: true, width: 64, at: true });
  // each picture has loaded once it is on the screen, and the one the server has not says so
  for (const figure of await page.$$("[data-medium='picture']")) await figure.scrollIntoView();
  await says(page, "This picture cannot be shown here.");
  await page.waitForFunction(() =>
    ["wide.png", "design/shot.png"].every(
      (name) => document.querySelector<HTMLImageElement>(`img[alt='${name}']`)!.naturalWidth > 0,
    ),
  );
  const seen = await page.$$eval("[data-medium] img", (all) =>
    all.map((one) => one.checkVisibility({ visibilityProperty: true })),
  );
  expect(seen).toEqual([true, false, true]);
  // whole inside its frame, however large it is
  const fits = await page.$$eval("[data-medium] > div", (frames) =>
    frames.every((frame) => frame.firstElementChild!.clientHeight <= frame.clientHeight),
  );
  expect(fits).toBe(true);
  // what is neither stays a line of its own
  await says(page, "receipt.json");
  const { moved, width } = await page.evaluate(() => ({
    moved: (window as unknown as { moved: number }).moved,
    width: document.documentElement.scrollWidth,
  }));
  expect(moved).toBe(0);
  expect(width).toBeLessThanOrEqual(375);
  await page.close();
}, 60_000);

test(
  "server.web.19 a picture, and what says that one cannot be shown, come over several frames, with reduced motion too",
  async () => {
    const PICTURE = new Blob([`<svg xmlns="http://www.w3.org/2000/svg" width="16" height="9"/>`], {
      type: "image/svg+xml",
    });
    api.change.evidence.items = [
      {
        id: "sign-in_5d0c19ab",
        freshness: "current",
        record: {
          at: "2026-12-20T09:00:00Z",
          actor: { agent_id: "impl" },
          scenario_id: "auth.sign-in.01",
          verification: "faithful",
          attachments: [
            { path: "out/wide.png", sha256: "b".repeat(64) },
            { path: "out/gone.png", sha256: "c".repeat(64) },
          ],
        },
      },
    ];
    api.held = { "wide.png": PICTURE };
    for (const motion of ["no-preference", "reduce"]) {
      let send = () => {};
      api.sent = new Promise((resolve) => (send = resolve));
      const page = await browser.newPage();
      await page.setViewport({ width: 375, height: 1600, hasTouch: true, isMobile: true });
      await page.emulateMediaFeatures([{ name: "prefers-reduced-motion", value: motion }]);
      await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
      await says(page, "2 pictures");
      expect(await shows(page, "This picture cannot be shown here.")).toBe(false);
      const parts = { picture: "img[alt='wide.png']", words: "[data-medium] p" };
      await watchFromHere(page, parts);
      await framesUntilStill(page);
      await watchFromHere(page, parts);
      send();
      await says(page, "This picture cannot be shown here.");
      await page.waitForFunction(
        () => getComputedStyle(document.querySelector("img[alt='wide.png']")!).opacity === "1",
      );
      const frames = await framesUntilStill(page);
      for (const [name, at] of [
        ["picture", 0],
        ["words", 1],
      ] as const) {
        expect(atPartStrength(frames, name)).not.toEqual([]);
        // where it stands, it stays
        expect(new Set(frames.map((frame) => frame[name]![at]!.top)).size).toBe(1);
      }
      await page.close();
    }
  },
  { timeout: 60_000, retry: 2 },
);

test("server.web.06 the list counts what waits and goes page by page, what waits first", async () => {
  api.briefs = {
    complete: true,
    briefs: Array.from({ length: 27 }, (_, index) => ({
      change: `change-${String(index).padStart(2, "0")}`,
      status: index < 4 ? "approved" : "waiting",
      openFindings: index === 4 ? 2 : 0,
      openBlockers: 0,
      openShouldFix: index === 4 ? 1 : 0,
    })),
  };
  const rows = (page: Page) =>
    page.$$eval("li[data-change]", (all) => all.map((one) => one.getAttribute("data-change")));
  const first = await open(375, LIST);
  await says(first, "23 briefs waiting for you");
  await says(first, "of 27");
  // the heading says what these wait for, so their rows do not say it again
  await says(first, "2 open findings, 1 marked Should fix");
  expect(await shows(first, "Waiting for approval")).toBe(false);
  expect(await rows(first)).toHaveLength(20);
  expect((await rows(first))[0]).toBe("change-04");
  await first.close();
  const second = await open(375, `${LIST}?page=2`);
  await says(second, "Approved");
  expect(await rows(second)).toEqual([
    "change-24",
    "change-25",
    "change-26",
    "change-00",
    "change-01",
    "change-02",
    "change-03",
  ]);
  await second.close();
  // a person who may not approve is not told that the briefs wait for them
  api.me = { ...APPROVER, name: "sub-9", mayApprove: false };
  const reader = await open(375, LIST);
  await says(reader, "23 briefs waiting for approval");
  await reader.close();
}, 30_000);

test("server.web.06 a repository with no brief says what will be there", async () => {
  const page = await open(375, LIST);
  await says(page, "No brief yet");
  await says(page, "All repositories");
  await page.close();
}, 30_000);

test("a page the server refuses says so, offers a reload and does not stay loading", async () => {
  api.refused = 422;
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
  await page.waitForSelector('body[data-status="error"]');
  await says(page, "Reload");
  expect(await page.evaluate(() => document.body.innerText.includes("Loading"))).toBe(false);
  await page.close();
}, 30_000);

test("server.web.23 repository header navigates between Briefs, Specs and Scenarios", async () => {
  const page = await open(1200, LIST);
  const current = () =>
    page.$eval('nav[aria-label="Repository views"] [aria-current="page"]', (el) =>
      (el as HTMLElement).innerText.trim(),
    );
  expect(await current()).toBe("Briefs");
  await Promise.all([
    page.waitForNavigation(),
    page.click('nav[aria-label="Repository views"] a[href="/web/acme/widget/specs"]'),
  ]);
  await page.waitForSelector('body[data-status="ready"]');
  expect(await current()).toBe("Specs");
  await Promise.all([
    page.waitForNavigation(),
    page.click('nav[aria-label="Repository views"] a[href="/web/acme/widget/scenarios"]'),
  ]);
  await page.waitForSelector('body[data-status="ready"]');
  expect(await current()).toBe("Scenarios");
  await page.close();
}, 30_000);

test("server.web.24 and server.web.25 specs list, reader, literal markup and 375px layout", async () => {
  const id = ".canon~specs~kind:feature~area:auth~login.feature";
  const body = [
    "Feature: Sign in",
    "  @auth.login.01",
    "  Scenario: Literal markup <script>window.__xss=1</script> stays text",
    "    Given a reader opens the spec on a phone",
    "    Then the raw text renders with no sideways overflow",
  ].join("\n");
  api.specs = {
    complete: true,
    specs: [
      {
        id,
        path: ".canon/specs/kind=feature/area=auth/login.feature",
        kind: "feature",
        state: "present",
        bytes: body.length,
        sha256: "a1b2c3d4".repeat(8),
      },
    ],
  };
  api.specById[id] = {
    id,
    path: ".canon/specs/kind=feature/area=auth/login.feature",
    kind: "feature",
    bytes: body.length,
    sha256: "a1b2c3d4".repeat(8),
    body,
  };
  const page = await open(375, `${LIST}/specs`);
  await says(page, "login.feature");
  await says(page, "a1b2c3d4");
  await Promise.all([
    page.waitForNavigation(),
    page.click('li[data-spec=".canon/specs/kind=feature/area=auth/login.feature"] a'),
  ]);
  await page.waitForSelector('body[data-status="ready"]');
  await says(page, "<script>window.__xss=1</script>");
  const state = await page.evaluate(() => ({
    xss: (window as unknown as { __xss?: number }).__xss ?? 0,
    overflow: document.documentElement.scrollWidth - window.innerWidth,
  }));
  expect(state.xss).toBe(0);
  expect(state.overflow).toBeLessThanOrEqual(0);
  await page.close();

  const missing = await browser.newPage();
  await missing.goto(`http://127.0.0.1:${server.port}${LIST}/specs/no-such-spec`);
  await missing.waitForSelector('body[data-status="error"]');
  await says(missing, "There is no such spec");
  await says(missing, "All specs");
  await missing.close();
}, 30_000);

test("server.web.26 and server.web.27 scenarios page filters, expands steps and resets empty filter", async () => {
  api.scenarios = {
    subjects: [
      {
        id: "auth",
        title: "Authentication",
        status: "shipped",
        scenarios: 2,
        excluded: 0,
        evidenced: 2,
        validated: 0,
        divergent: 0,
        reviewed: 2,
        staleReviews: 0,
        openBlockers: 0,
      },
    ],
    unowned: [],
    scenarios: [
      {
        project_id: "canon",
        scenario_id: "auth.login.01",
        title: "Valid sign-in opens the workspace",
        subject_id: "auth",
        case: "happy",
        steps: [
          { keyword: "Given", text: "a registered person" },
          { keyword: "When", text: "they sign in" },
          { keyword: "Then", text: "the workspace loads" },
        ],
      },
      {
        project_id: "canon",
        scenario_id: "auth.login.02",
        title: "Expired token is refused",
        subject_id: "auth",
        case: "failure",
        steps: [{ keyword: "Then", text: "access is refused with 401" }],
      },
    ],
  };
  const page = await open(1200, `${LIST}/scenarios`);
  await says(page, "Authentication");
  await says(page, "2 evidenced");
  await says(page, "Valid sign-in opens the workspace");
  // expand steps on first scenario
  await page.click('li[data-scenario="auth.login.01"] button');
  await says(page, "the workspace loads");
  // filter by failure case
  const buttons = await page.$$('div[role="group"][aria-label="Filter by case"] button');
  await buttons[2]!.click();
  await still(page);
  await says(page, "Expired token is refused");
  expect(await shows(page, "Valid sign-in opens the workspace")).toBe(false);
  // search unmatched text -> empty state with reset button
  await page.type('input[type="search"]', "no-such-scenario-xyz");
  await says(page, "No matching scenario");
  await page.click('button:has-text("Reset filters")').catch(async () => {
    await page.evaluate(() => {
      const btn = [...document.querySelectorAll("button")].find((b) =>
        b.textContent?.includes("Reset filters"),
      );
      (btn as HTMLButtonElement | undefined)?.click();
    });
  });
  await says(page, "Valid sign-in opens the workspace");
  await page.close();
}, 30_000);

test("server.web.28 portfolio board and repo board render daily counts, workflow skips, and vault research", async () => {
  api.portfolioBoard = {
    asOf: "2026-12-31T01:00:00Z",
    repos: [
      {
        repo: "acme/widget",
        health: "ok",
        summary: { worksOpen: 2, worksBlocked: 0, milestonesDone: 1, milestonesTotal: 2 },
        blockers: [],
      },
    ],
    errors: [],
    omittedRepos: 0,
    summary: {
      reposTotal: 1,
      reposHealthy: 1,
      worksOpen: 2,
      worksBlocked: 0,
      milestonesTotal: 2,
      milestonesDone: 1,
      milestonesAtRisk: 0,
      milestonesLate: 0,
      waitingOnOperator: 0,
    },
    waitingOnOperator: [],
    hotSheet: { completed: [], atRiskOrBlocked: [], needsDecision: [] },
    daily: [{ date: "2026-12-31", opened: 3, closed: 2 }],
    workflowSkips: [
      {
        repo: "acme/widget",
        change: "ch-board",
        workflow: "owner@1.0.0",
        step: "design",
        actor: "ada",
        rationale: "Backend only",
        at: "2026-12-31T00:30:00Z",
      },
    ],
  };
  api.repoBoard = {
    asOf: "2026-12-31T01:00:00Z",
    repository: "acme/widget",
    health: "ok",
    summary: {
      worksTotal: 2,
      worksOpen: 1,
      worksBlocked: 0,
      worksClosed: 1,
      milestonesTotal: 2,
      milestonesDone: 1,
      milestonesLate: 0,
      subjectsTotal: 1,
      subjectsBlocked: 0,
      blockersTotal: 0,
      openAsks: 0,
      overdueWaits: 0,
    },
    works: [
      {
        id: "w-open-1",
        state: "open",
        kind: "build",
        title: "Add portfolio board UI",
        holder: { actor: "ada", session: "s-1", since: "2026-12-31T00:00:00Z" },
        waits: [],
        overdue: [],
        openAsks: [],
        unverifiedLink: false,
        unknownActivity: false,
        emptyEvidenceClose: false,
        directiveBackrefMissing: false,
      },
      {
        id: "w-closed-1",
        state: "closed",
        kind: "fix",
        title: "Fix retry timer",
        closedAt: "2026-12-31T00:45:00Z",
        waits: [],
        overdue: [],
        openAsks: [],
        unverifiedLink: false,
        unknownActivity: false,
        emptyEvidenceClose: false,
        directiveBackrefMissing: false,
      },
    ],
    blockers: [],
    daily: [{ date: "2026-12-31", opened: 2, closed: 1 }],
    workflowSkips: [
      {
        change: "ch-board",
        workflow: "owner@1.0.0",
        step: "design",
        actor: "ada",
        rationale: "Backend only",
        at: "2026-12-31T00:30:00Z",
      },
    ],
  };
  api.vaultResearch = {
    configured: true,
    total: 1,
    items: [
      {
        id: "DOC-2026-0001",
        title: "Canon Closing Report Gap Audit",
        kind: "research",
        status: "in_force",
        updatedAt: "2026-12-30T10:00:00Z",
      },
    ],
  };

  const portfolio = await open(1200, "/web/board");
  await says(portfolio, "Portfolio board");
  await says(portfolio, "acme/widget");
  await says(portfolio, "2026-12-31");
  await says(portfolio, "Backend only");
  await says(portfolio, "Canon Closing Report Gap Audit");
  await portfolio.close();

  const repoPage = await open(1200, `${LIST}/board`);
  await says(repoPage, "Add portfolio board UI");
  await says(repoPage, "Backend only");
  await repoPage.close();
}, 30_000);

test("server.web.29 board defaults to since=7d and renders plan-vs-actual burn-up, milestone fidelity, and calibration table", async () => {
  const sampleBurnup = {
    since: "7d",
    totalScope: 7,
    completedBefore: 2,
    completedInWindow: 3,
    addedInWindow: 2,
    droppedInWindow: 1,
    remaining: 2,
  };
  const sampleCalibration = {
    summary: {
      source: "works",
      priorRatio: 0.1,
      totalRows: 6,
      directRows: 5,
      directPairedRows: 5,
      prorataRows: 1,
      noneRows: 0,
      classesTotal: 2,
      classesCalibrated: 1,
      classesInsufficient: 1,
    },
    classes: [
      {
        repository: "acme/widget",
        workKind: "build",
        status: "calibrated",
        insufficientData: false,
        scaleFactor: 0.3,
        shrinkageWeight: 0.5,
        directCount: 5,
        directPairedCount: 5,
        prorataCount: 0,
        noneCount: 0,
        activeMin: { p25: 40, p50: 48, p75: 55, p90: 62 },
        flowEfficiencyP50: 0.8,
        tokensTotalP50: 42000,
      },
      {
        repository: "acme/widget",
        workKind: "fix",
        status: "default_tenth",
        insufficientData: true,
        scaleFactor: 0.1,
        shrinkageWeight: 0,
        directCount: 0,
        directPairedCount: 0,
        prorataCount: 1,
        noneCount: 0,
      },
    ],
  };

  api.portfolioBoard = {
    asOf: "2027-01-01T12:00:00Z",
    since: "7d",
    repos: [
      {
        repo: "acme/widget",
        health: "ok",
        summary: {
          worksOpen: 2,
          worksBlocked: 0,
          milestonesDone: 2,
          milestonesTotal: 4,
          milestonesOnTime: 1,
          milestonesOnTimeJudged: 2,
          milestonesMissingTarget: 1,
          milestonesRetroactiveTarget: 0,
        },
        blockers: [],
        burnup: sampleBurnup,
        calibration: sampleCalibration,
      },
    ],
    errors: [],
    omittedRepos: 0,
    summary: {
      reposTotal: 1,
      reposHealthy: 1,
      worksOpen: 2,
      worksBlocked: 0,
      milestonesTotal: 4,
      milestonesDone: 2,
      milestonesAtRisk: 0,
      milestonesLate: 1,
      milestonesOnTime: 1,
      milestonesOnTimeJudged: 2,
      milestonesMissingTarget: 1,
      milestonesRetroactiveTarget: 0,
      waitingOnOperator: 0,
    },
    waitingOnOperator: [],
    hotSheet: { completed: [], atRiskOrBlocked: [], needsDecision: [] },
    daily: [{ date: "2027-01-01", opened: 2, closed: 3 }],
    workflowSkips: [],
  };

  const portfolio = await open(1200, "/web/board");
  expect(api.lastBoardQuery).toBe("?since=7d");
  await says(portfolio, "Scope completed");
  await says(portfolio, "5/7");
  await says(portfolio, "+2 added");
  await says(portfolio, "-1 dropped");
  await says(portfolio, "Milestone schedule fidelity");
  await says(portfolio, "Estimation calibration");
  await says(portfolio, "Calibrated");
  await says(portfolio, "Default 1/10");
  await says(portfolio, "1/2 classes");
  await says(portfolio, "0.30x");
  await says(portfolio, "48m");
  await says(portfolio, "80%");
  await says(portfolio, "42k");
  expect(await shows(portfolio, "$")).toBe(false);
  await portfolio.close();

  api.repoBoard = {
    ...api.repoBoard,
    summary: {
      ...api.repoBoard.summary,
      milestonesTotal: 3,
      milestonesDone: 2,
      milestonesOnTime: 2,
      milestonesOnTimeJudged: 2,
      milestonesMissingTarget: 0,
      milestonesRetroactiveTarget: 0,
      alerts: {
        total: 0,
        unverifiedLink: 0,
        unknownActivity: 0,
        emptyEvidenceClose: 0,
        directiveBackrefMissing: 0,
        unestimatedOpen: 2,
      },
    },
    burnup: sampleBurnup,
    calibration: sampleCalibration,
  };
  const repoPage = await open(1200, `${LIST}/board`);
  expect(api.lastBoardQuery).toBe("?since=7d");
  await says(repoPage, "Scope completed");
  await says(repoPage, "2 without raw estimate");
  await says(repoPage, "Estimation calibration");
  await says(repoPage, "48m");
  await says(repoPage, "80%");
  await says(repoPage, "42k");
  await repoPage.close();
}, 30_000);

const DESIGN = 'section[aria-label="Design and build"]';

const designRow = (
  name: string,
  title: string,
  progress: BoardDesignSection["progress"],
  since?: Pick<BoardDesignSection, "textAhead" | "codeChanged">,
): BoardDesignSection => ({
  id: `design#guide.md/${name}`,
  title,
  path: `docs/design/${name}.md`,
  progress,
  ...since,
});

const TEXT = { textAhead: [{ kind: "work" as const, id: "w-1" }] };

/** A board's design with `outOfStep` listed, and the numbers that count its rows as the server does. */
const design = (outOfStep: BoardDesignSection[]): BoardDesign => {
  const built = outOfStep.filter((row) => row.progress === "built");
  const textChangedSince = built.filter((row) => row.textAhead).length;
  return {
    sections: 99,
    built: 40,
    partlyBuilt: outOfStep.filter((row) => row.progress === "partly_built").length,
    inWork: 4,
    textFirst: outOfStep.filter((row) => row.progress === "text_first").length,
    unchecked: 5,
    textChangedSince,
    codeChangedSince: built.length - textChangedSince,
    outOfStep,
  };
};

/** The words of each element `selector` finds in the design's section, a line each. */
const inDesign = (page: Page, selector: string) =>
  page.$$eval(`${DESIGN} ${selector}`, (found) =>
    found.map((one) => (one as HTMLElement).innerText.replace(/\s*\n\s*/g, " | ").trim()),
  );

/** Presses the button of the design's section that says `words`. */
const press = async (page: Page, words: string) => {
  for (const button of await page.$$(`${DESIGN} button`))
    if ((await button.evaluate((one) => one.innerText.trim())) === words) return button.click();
  throw new Error(`there is no button "${words}"`);
};

test("the board shows how design and build stand in numbers, and what is out of step by group", async () => {
  api.repoBoard.design = design([
    designRow("invite", "Invitations", "text_first"),
    designRow("session", "Sessions", "partly_built"),
    designRow("sign-in", "Sign in", "built", {
      codeChanged: ["src/auth/session.rs", "src/auth/token.rs"],
    }),
    designRow("sign-out", "Sign out", "built", { codeChanged: ["src/auth/leave.rs"] }),
    designRow("billing", "Billing", "built", TEXT),
    designRow("export", "Export", "in_work"),
  ]);
  const page = await open(1200, `${LIST}/board`);

  expect(await inDesign(page, '[data-slot="stat-card"]')).toEqual([
    "Built | 40 | Text changed after build 1 | Code changed after build 2",
    "Partly built | 1",
    "In progress | 4",
    "Written only | 1",
    "Not checked | 5",
  ]);
  expect(await inDesign(page, "[data-design-section]")).toEqual([
    "Billing | docs/design/billing.md | Text changed after build",
    "Sign in | docs/design/sign-in.md · session.rs +1 | Code changed after build",
    "Sign out | docs/design/sign-out.md · leave.rs | Code changed after build",
    "Sessions | docs/design/session.md | Partly built",
    "Invitations | docs/design/invite.md | Written only",
  ]);
  expect(
    await page.$$eval("section[aria-label]", (all) =>
      all.slice(0, 2).map((one) => one.getAttribute("aria-label")),
    ),
  ).toEqual(["Plan vs actual tracking", "Design and build"]);
  for (const internal of ["text_first", "partly_built", "design#"])
    expect(await shows(page, internal)).toBe(false);

  await press(page, "Code changed after build 2");
  await page.waitForFunction(
    (selector) => document.querySelectorAll(selector).length === 2,
    { timeout: 5_000 },
    `${DESIGN} [data-design-section]`,
  );
  expect(await inDesign(page, "[data-design-section] > div > span:first-child")).toEqual([
    "Sign in",
    "Sign out",
  ]);
  await page.close();
}, 30_000);

test("the board of a repository without a design has no section for it", async () => {
  const page = await open(1200, `${LIST}/board`);
  await says(page, "Works");
  expect(await page.$(DESIGN)).toBeNull();
  expect(await shows(page, "Design and build")).toBe(false);
  await page.close();
}, 30_000);

test("the board says that design and build go together, with no list to filter", async () => {
  api.repoBoard.design = design([]);
  const page = await open(1200, `${LIST}/board`);
  await says(page, "Design and build go together.");
  expect(await inDesign(page, '[data-slot="stat-card"]')).toHaveLength(5);
  expect(await page.$(`${DESIGN} [aria-label="Filter sections"]`)).toBeNull();
  expect(await page.$(`${DESIGN} input`)).toBeNull();
  await page.close();
}, 30_000);

test("the board shows 20 sections of the design at once and counts every group on its filter", async () => {
  api.repoBoard.design = design([
    ...Array.from({ length: 25 }, (_, at) => designRow(`a-${at}`, `Changed ${at}`, "built", TEXT)),
    ...Array.from({ length: 5 }, (_, at) => designRow(`b-${at}`, `Written ${at}`, "text_first")),
  ]);
  const page = await open(1200, `${LIST}/board`);
  await says(page, "Showing first 20 of 30 sections.");
  expect(await inDesign(page, "[data-design-section]")).toHaveLength(20);
  // the groups the first twenty rows do not reach are seen all the same
  expect(await inDesign(page, '[aria-label="Filter sections"] button')).toEqual([
    "All",
    "Text changed after build 25",
    "Code changed after build 0",
    "Partly built 0",
    "Written only 5",
  ]);

  await page.type(`${DESIGN} input`, "written 4");
  await says(page, "Written 4");
  expect(await inDesign(page, "[data-design-section]")).toEqual([
    "Written 4 | docs/design/b-4.md | Written only",
  ]);
  expect(await shows(page, "Showing first 20 of")).toBe(false);

  await press(page, "Partly built 0");
  await says(page, "No matching sections");
  await press(page, "Show all sections");
  await says(page, "Showing first 20 of 30 sections.");
  await page.close();
}, 30_000);
