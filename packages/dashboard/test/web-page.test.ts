import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import type { Server } from "bun";
import type { Browser, Page } from "puppeteer-core";
import type { ChangeView, Me } from "../src/web-api";
import { launchBrowser } from "./browser";

// The server's pages as built (`dist-web`, so `bun run build` first) in a real browser, over a stand-in that keeps the
// calls under `/web/api/` in memory.

const DIST = new URL("../dist-web", import.meta.url).pathname;
const PAGE = "/web/acme/widget/changes/sign-in";
const CALLS = "/web/api/repos/acme/widget/changes/sign-in";
const DIGEST = `sha256:${"3f9c2a71".repeat(8)}`;

interface Api {
  me: Me;
  change: ChangeView;
  approve: (body: unknown) => Response;
  /** The status the change's call is refused with, when it is. */
  refused?: number;
  /** How many calls of `/web/api/me` answer 401 before one answers. */
  expired: number;
}

let api: Api;
let server: Server<undefined>;
let browser: Browser;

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
  repositories: ["acme/widget"],
};

beforeAll(async () => {
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === "/web/api/me") {
        if (api.expired > 0) {
          api.expired -= 1;
          return Response.json(
            { ok: false, error: { code: "AUTHENTICATION_REQUIRED", message: "expired" } },
            { status: 401 },
          );
        }
        return Response.json({ ok: true, data: api.me });
      }
      if (pathname === CALLS)
        return api.refused
          ? Response.json(
              { ok: false, error: { code: "INPUT_INVALID", message: "the input is not taken" } },
              { status: api.refused },
            )
          : Response.json({ ok: true, data: api.change });
      if (pathname === `${CALLS}/approve` && request.method === "POST")
        return api.approve(await request.json());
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
}, 60_000);

beforeEach(() => {
  api = {
    me: APPROVER,
    change: waitingChange(),
    approve: () => new Response(null, { status: 500 }),
    expired: 0,
  };
});

async function open(width = 1200): Promise<Page> {
  const page = await browser.newPage();
  await page.setViewport({ width, height: 800 });
  await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
  await page.waitForSelector('body[data-status="ready"]');
  return page;
}

/** The words of every button that can be pressed inside the approval box. */
const approvalButtons = (page: Page) =>
  page.$$eval("[data-approval] button:not([disabled])", (buttons) =>
    buttons.map((button) => button.textContent?.trim()),
  );

const says = (page: Page, words: string) =>
  page.waitForFunction((words) => document.body.innerText.includes(words), {}, words);

test("server.web.07 a person who may not approve sees no button to approve", async () => {
  api.me = { ...APPROVER, name: "sub-9", email: "bo@example.com", mayApprove: false };
  const page = await open();
  await says(page, "Waiting for an approver.");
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
  await page.locator("[data-approval] button").click();
  await says(page, "Approved by Ana");
  expect(sent).toEqual({ digest: DIGEST });
  expect(await approvalButtons(page)).toEqual([]);
  // the approval box says it; the brief's text does not repeat it, the raw brief keeps it
  await says(page, "Social sign-in.");
  expect(await page.evaluate(() => document.body.innerText.includes("(brief sha256:"))).toBe(false);
  await page.locator("::-p-text(Raw brief)").click();
  await says(page, "(brief sha256:");
  await page.close();
}, 30_000);

test("server.web.08 a brief changed since the page opened is not approved, and the page asks to reload", async () => {
  api.approve = () =>
    Response.json(
      { ok: false, error: { code: "BRIEF_PAGE_STALE", message: "it changed" } },
      { status: 409 },
    );
  const page = await open();
  await page.locator("[data-approval] button").click();
  await says(page, "This brief changed after you opened the page. Nothing was approved.");
  expect(await approvalButtons(page)).toEqual(["Reload"]);
  await page.close();
}, 30_000);

test("server.web.09 an expired sign-on loads the page again", async () => {
  api.expired = 1;
  const page = await browser.newPage();
  await page.goto(`http://127.0.0.1:${server.port}${PAGE}`);
  await page.waitForSelector('[data-change="sign-in"] h1');
  expect(api.expired).toBe(0);
  await page.close();
}, 30_000);

test("server.web.09 a click refused right after a reload offers to sign in", async () => {
  api.approve = () =>
    Response.json(
      { ok: false, error: { code: "AUTHENTICATION_REQUIRED", message: "expired" } },
      { status: 401 },
    );
  const page = await open();
  await page.evaluate(() => sessionStorage.setItem("canon.signon-reload", String(Date.now())));
  await page.locator("[data-approval] button").click();
  await says(page, "Sign in again to go on.");
  expect(await approvalButtons(page)).toEqual(["Sign in"]);
  await page.close();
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
