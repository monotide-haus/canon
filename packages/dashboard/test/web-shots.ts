import { mkdirSync, writeFileSync } from "node:fs";
import type { CDPSession, HTTPRequest, Page } from "puppeteer-core";
import { launchBrowser } from "./browser";

// The server's pages against the real server with a fixture, driven by the ignored tests of
// crates/canon-server/tests/identity.rs. Each state is opened and checked; with a folder to write to, it is also
// pictured at each width and colour scheme (`<state>.<width>.<scheme>.png`, and `.screen.png` for the phone's first
// screen where something is held at its foot), reading and approving on a phone is recorded
// (`open-read-approve.390.webm`), and what the browser saw is kept in `log.txt`. The phone is one with a touch screen.
// Where the server cannot be brought to a state (no answer, a long list), the script answers that call itself.

interface Scene {
  url: string;
  /** Where the pictures go; `null` to check the pages only. */
  out: string | null;
  /** Sign-on tokens: of a listed approver, of another person, and one past its expiry. */
  approver: string;
  reader: string;
  expired: string;
  /** An agent's token, which edits a brief behind an open page. */
  agent: string;
}

const scene = JSON.parse(process.env.WEB_SHOTS!) as Scene;
const PHONE = 390;
const WIDTHS = [PHONE, 1280];
const SCHEMES = ["light", "dark"] as const;
const REPOSITORY = "acme/widget";
const changePath = (change: string) => `/web/${REPOSITORY}/changes/${change}`;
const BUTTON = "[data-approval] button";
const BAR = "[data-approval-bar]";

if (scene.out) mkdirSync(scene.out, { recursive: true });
const browser = await launchBrowser();
const log: string[] = [];
const problems: string[] = [];
/** The pages of the state being taken. */
let shown: Page[] = [];
const devices = new WeakMap<Page, CDPSession>();

function note(line: string): void {
  log.push(line);
  console.log(line);
}

/** Everything the browser says about `page`: its console, its faults and every answer that is not a success. */
function listen(page: Page, at: string): void {
  page.on("console", (message) => note(`${at} console.${message.type()}: ${message.text()}`));
  page.on("pageerror", (error) => note(`${at} page error: ${String(error)}`));
  page.on("requestfailed", (request) =>
    note(`${at} failed: ${request.method()} ${request.url()} ${request.failure()?.errorText}`),
  );
  page.on("response", async (response) => {
    if (response.request().resourceType() === "document")
      note(`${at} ${response.status()} ${response.url()} ${JSON.stringify(response.headers())}`);
    if (response.status() >= 400)
      note(
        `${at} ${response.status()} ${response.request().method()} ${response.url()} ${await response.text().catch(() => "")}`,
      );
  });
}

const signedOn = (page: Page, token: string) =>
  page.setExtraHTTPHeaders({ "x-id-token": token, "x-auth-email": "ana@example.com" });

const status = (page: Page) => page.evaluate(() => document.body.dataset.status);

/** A screen `width` wide: the phone's with touch. Not `setViewport`, which loads the page again when touch changes. */
async function size(page: Page, width: number): Promise<void> {
  const device = devices.get(page)!;
  const mobile = width === PHONE;
  await device.send("Emulation.setDeviceMetricsOverride", {
    width,
    height: 844,
    deviceScaleFactor: 1,
    mobile,
  });
  await device.send("Emulation.setTouchEmulationEnabled", { enabled: mobile });
}

interface Visit {
  origin?: string;
  /** What the page holds once it has settled. */
  settled?: string;
  prepare?: (page: Page) => Promise<void>;
}

/** A page at `path`, once it has settled, as content or as a fault. */
async function visit(
  token: string,
  path: string,
  { origin = scene.url, settled = "body[data-status]", prepare }: Visit = {},
): Promise<Page> {
  const page = await browser.newPage();
  shown.push(page);
  listen(page, path);
  await page.setViewport(null);
  devices.set(page, await page.createCDPSession());
  await size(page, PHONE);
  // dates are the reader's own: a zone where the fixture's day differs from UTC's shows it
  await page.emulateTimezone("Asia/Seoul");
  await signedOn(page, token);
  await prepare?.(page);
  await page.goto(`${origin}${path}`);
  await page.waitForSelector(settled);
  return page;
}

/** A page at `path` that has its content. */
async function open(token: string, path: string, how?: Visit): Promise<Page> {
  const page = await visit(token, path, how);
  if ((await status(page)) !== "ready")
    throw new Error(`no content: ${await page.evaluate(() => document.body.innerText)}`);
  return page;
}

/** Answers some of the page's calls in the server's place; `handle` is false for a call to let through. */
async function intercept(page: Page, handle: (request: HTTPRequest) => boolean): Promise<void> {
  await page.setRequestInterception(true);
  page.on("request", (request: HTTPRequest) => {
    if (!handle(request)) void request.continue();
  });
}

const answered = (data: unknown) => ({
  status: 200,
  contentType: "application/json",
  body: JSON.stringify({ ok: true, data }),
});

/** Gives the page the `scheme` and waits for the app to follow it; `themed` is false for a page that is not the app. */
async function colour(
  page: Page,
  scheme: (typeof SCHEMES)[number],
  at: string,
  themed: boolean,
): Promise<void> {
  await page.emulateMediaFeatures([{ name: "prefers-color-scheme", value: scheme }]);
  if (themed)
    await page
      .waitForFunction(
        (dark) =>
          document.documentElement.classList.contains("dark") === dark &&
          !("themeSwitching" in document.documentElement.dataset),
        { timeout: 5_000 },
        scheme === "dark",
      )
      .catch(() => problems.push(`${at}: the page does not follow the ${scheme} scheme`));
}

/**
 * Waits until nothing is on its way in or out: a picture shows where the page comes to rest. A glide that is held at its
 * first frame until one has been drawn is paused, not running, and is on its way all the same.
 */
async function still(page: Page): Promise<void> {
  // What answers a change of the window's size, a box that glides to its new height, starts only once a frame has been
  // laid out: two frames pass before the page is asked whether anything still moves.
  await frames(page);
  await page.waitForFunction(
    () =>
      [...document.querySelectorAll("[data-slot='swap-view'], [data-slot='presence']")].every(
        (one) =>
          one.getAttribute("data-present") !== "false" &&
          !one.hasAttribute("inert") &&
          getComputedStyle(one).opacity === "1",
      ) &&
      document
        .getAnimations()
        .every(
          (one) =>
            (one.playState !== "running" && one.playState !== "paused") ||
            one.effect?.getTiming().iterations === Infinity,
        ),
    { timeout: 5_000 },
  );
}

/** Two frames of the page. */
const frames = (page: Page) =>
  page.evaluate(
    () =>
      new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))),
  );

/** The top and height of each block of a change page, and how many of its glides are under way. */
const blocks = (page: Page) =>
  page.evaluate(() => {
    const parts = document.querySelectorAll(
      "[data-change] > header > *, [data-change] aside, [data-change] aside + div > *",
    );
    const found = [...parts].map((one) => {
      const { top, height } = one.getBoundingClientRect();
      const name =
        one.getAttribute("data-part") ?? one.id ?? one.getAttribute("data-slot") ?? one.tagName;
      return `${name || one.tagName.toLowerCase()} ${Math.round(top + window.scrollY)}+${Math.round(height)}`;
    });
    const under = document
      .getAnimations()
      .filter((one) => one.effect?.getTiming().iterations !== Infinity)
      .map((one) => one.playState)
      .filter((state) => state !== "finished");
    return `${found.join(" | ")} (${under.length ? under.join(", ") : "nothing moving"})`;
  });

/** What the phone shows now, after a press: taken before anything changes the window's size, which moves the page. */
async function onPhone(page: Page, state: string): Promise<void> {
  await still(page);
  if (!scene.out) return;
  for (const scheme of SCHEMES) {
    await colour(page, scheme, `${state}.${PHONE}`, true);
    await page.screenshot({
      path: `${scene.out}/${state}.${PHONE}.${scheme}.screen.png`,
      captureBeyondViewport: false,
    });
  }
}

/** Adds to what is wrong when the answer to the press is not whole on the phone's screen. */
async function inView(page: Page, state: string): Promise<void> {
  await still(page);
  const out = await page.$eval("#approval > div", (answer) => {
    const box = answer.getBoundingClientRect();
    return box.top < 0 || box.bottom > window.innerHeight
      ? `${Math.round(box.top)}..${Math.round(box.bottom)} of ${window.innerHeight}`
      : "";
  });
  if (out) problems.push(`${state}: the answer is not on the phone's screen, ${out}`);
}

/**
 * The page as it stands, at each width in each scheme. `themed` is false for a page that is not the app; `pressed` is
 * true where [`onPhone`] has already pictured the phone's screen.
 */
async function shoot(
  page: Page,
  state: string,
  { themed = true, pressed = false } = {},
): Promise<void> {
  for (const width of WIDTHS)
    for (const scheme of SCHEMES) {
      await size(page, width);
      await colour(page, scheme, `${state}.${width}`, themed);
      await still(page);
      const coarse = await page.evaluate(() => matchMedia("(pointer: coarse)").matches);
      if (coarse !== (width === PHONE))
        problems.push(`${state}.${width}: the pointer is ${coarse ? "a finger" : "a mouse"}`);
      const sideways = await page.evaluate(
        () => document.documentElement.scrollWidth - window.innerWidth,
      );
      if (sideways > 0) problems.push(`${state}.${width}: ${sideways}px of sideways scroll`);
      if (!scene.out) continue;
      const name = `${scene.out}/${state}.${width}.${scheme}`;
      const held = width === PHONE && (await page.$(BAR)) !== null;
      // what is held at the screen's foot is pictured on the screen; in the whole page it would cover its end
      if (held && !pressed)
        await page.screenshot({ path: `${name}.screen.png`, captureBeyondViewport: false });
      const hidden = held
        ? await page.addStyleTag({ content: `${BAR} { visibility: hidden }` })
        : undefined;
      await page.screenshot({ path: `${name}.png`, fullPage: true });
      await hidden?.evaluate((style) => (style as HTMLStyleElement).remove());
    }
  await size(page, PHONE);
}

/** One state. A state that stops is pictured as it stands, with its DOM, and the others are still taken. */
async function take(state: string, run: () => Promise<void>): Promise<void> {
  try {
    await run();
  } catch (error) {
    note(`${state}: ${error instanceof Error ? error.message : String(error)}`);
    problems.push(`${state} stopped`);
    if (scene.out)
      for (const [at, page] of shown.entries()) {
        const name = `${scene.out}/failed.${state}.${at}` as const;
        await page.screenshot({ path: `${name}.png`, fullPage: true }).catch(() => {});
        writeFileSync(`${name}.html`, await page.content().catch(() => ""));
      }
  } finally {
    for (const page of shown) await page.close().catch(() => {});
    shown = [];
  }
}

const says = (page: Page, words: string) =>
  page.waitForFunction((words) => document.body.innerText.includes(words), {}, words);

/**
 * Where the approval box stands and how tall it is, on the phone and on a wide window. With `log`, each block above it
 * is written down too, as it stands right after the window changed and once it rests.
 */
async function places(page: Page, log?: string): Promise<string> {
  const found: string[] = [];
  for (const width of WIDTHS) {
    await size(page, width);
    if (log) {
      await frames(page);
      note(`${log} ${width} at once: ${await blocks(page)}`);
    }
    await still(page);
    if (log) note(`${log} ${width} at rest: ${await blocks(page)}`);
    const place = await page.$eval("#approval", (one) => {
      const box = one.getBoundingClientRect();
      return `${Math.round(box.top + window.scrollY)}+${Math.round(box.height)}`;
    });
    found.push(`${width}: ${place}`);
  }
  await size(page, PHONE);
  return found.join(", ");
}

/** Adds to what is wrong when the approval box is not where and as tall as it was at `before`. */
async function unmoved(page: Page, before: string, state: string, log?: string): Promise<void> {
  const after = await places(page, log);
  if (after !== before)
    problems.push(`${state}: the approval box moved or changed height, ${before} -> ${after}`);
}

/** The press that the box answers with `words`, pictured as `state`. */
async function pressed(page: Page, words: string, state: string): Promise<void> {
  const before = await places(page);
  await page.locator(BUTTON).click();
  await says(page, words);
  await inView(page, state);
  await onPhone(page, state);
  await unmoved(page, before, state);
  await shoot(page, state, { pressed: true });
}

/** A change page behind an address of its own before the server, `posted` answering what is pressed there. */
async function behind(
  posted: (request: Request, address: string) => Response | Promise<Response>,
  run: (page: Page) => Promise<void>,
): Promise<void> {
  const front = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch(request) {
      const { pathname, search } = new URL(request.url);
      const address = `${scene.url}${pathname}${search}`;
      if (request.method === "POST") return posted(request, address);
      return fetch(address, { headers: request.headers });
    },
  });
  try {
    const origin = `http://127.0.0.1:${front.port}`;
    await run(await open(scene.approver, changePath("shared-calendar"), { origin }));
  } finally {
    await front.stop(true);
  }
}

async function editBrief(change: string): Promise<void> {
  const id = `.canon~changes~${change}~brief.md`;
  const headers = {
    authorization: `Bearer ${scene.agent}`,
    "canon-role": "planner",
    "canon-actor": "plan",
    "canon-session": "plan-2",
  };
  const base = `${scene.url}/repos/${REPOSITORY}/v2/texts/${id}`;
  const read = await fetch(base, { headers });
  if (!read.ok) throw new Error(`the brief is not read: ${read.status} ${await read.text()}`);
  const { data } = (await read.json()) as { data: { body: string; sha256: string } };
  const saved = await fetch(`${base}/put`, {
    method: "POST",
    headers: { ...headers, "content-type": "application/json", "idempotency-key": '"shots-1"' },
    body: JSON.stringify({
      content: data.body.replace(
        "## Desired outcome",
        "A picture of it is wanted too.\n\n## Desired outcome",
      ),
      expected: data.sha256,
      actor: "plan",
      session: "plan-2",
    }),
  });
  if (!saved.ok) throw new Error(`the brief is not saved: ${saved.status} ${await saved.text()}`);
}

/** A list of more than one page, as the server would answer it. */
const LONG_LIST = {
  complete: true,
  briefs: Array.from({ length: 45 }, (_, index) => ({
    change: `change-${String(index + 1).padStart(2, "0")}`,
    title: `Change number ${index + 1}`,
    status: index < 27 ? "waiting" : "approved",
    openFindings: index % 7 === 3 ? 2 : 0,
    openBlockers: 0,
    openShouldFix: index % 7 === 3 ? 1 : 0,
    ...(index < 27 ? {} : { approver: "Ana", at: "2026-12-20T09:00:00Z" }),
  })),
};

async function takeList(state: string, briefs: unknown, path = ""): Promise<void> {
  await take(state, async () => {
    const page = await open(scene.approver, `/web/${REPOSITORY}${path}`, {
      prepare: (page) =>
        intercept(page, (request) => {
          if (!request.url().endsWith("/briefs")) return false;
          void request.respond(answered(briefs));
          return true;
        }),
    });
    await shoot(page, state);
  });
}

try {
  await take("list", async () => {
    const page = await open(scene.approver, `/web/${REPOSITORY}`);
    await says(page, "2 open findings, 1 marked Should fix");
    await shoot(page, "list");
    await page.keyboard.press("Tab");
    await shoot(page, "skip-link");
  });
  await takeList("list-long", LONG_LIST);
  await takeList("list-long-page-2", LONG_LIST, "?page=2");
  await takeList("list-empty", { complete: true, briefs: [] });

  await take("may-not-approve", async () => {
    const page = await open(scene.reader, changePath("shared-calendar"));
    await says(page, "Waiting for Ana.");
    await shoot(page, "may-not-approve");
  });

  await take("no-such-change", async () => {
    const page = await visit(scene.approver, changePath("no-such-change"));
    await says(page, "There is no such brief");
    await shoot(page, "no-such-change");
  });

  await take("expired-sign-on", async () => {
    const page = await visit(scene.expired, changePath("shared-calendar"), { settled: "h1" });
    await says(page, "Sign in to read this brief in acme/widget");
    await shoot(page, "expired-sign-on", { themed: false });
  });

  // the sign-on runs out while the page is open
  await take("expired-sign-on-after-click", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await signedOn(page, scene.expired);
    await pressed(page, "You were signed out.", "expired-sign-on-after-click");
  });

  // the sign-on in front of the server sends the press to its own page instead of answering 401
  await take("redirected-sign-on-after-click", () =>
    behind(
      () => Response.redirect("http://sign-on.invalid/", 302),
      (page) => pressed(page, "You were signed out.", "redirected-sign-on-after-click"),
    ),
  );

  // the server is reached by another address than the one its settings name
  await take("wrong-address-after-click", () =>
    behind(
      async (request, address) =>
        fetch(address, {
          method: "POST",
          headers: request.headers,
          body: await request.arrayBuffer(),
        }),
      async (page) => {
        await pressed(page, "this address is not the one", "wrong-address-after-click");
        await page.locator('[data-approval] button[aria-expanded="false"]').click();
        await says(page, `set up for ${scene.url}`);
        await Bun.sleep(300);
        await onPhone(page, "wrong-address-details");
        await shoot(page, "wrong-address-details", { pressed: true });
      },
    ),
  );

  await take("no-answer-after-click", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await intercept(page, (request) => {
      if (!request.url().endsWith("/approve")) return false;
      void request.abort("connectionfailed");
      return true;
    });
    await pressed(page, "It is not known whether", "no-answer-after-click");
  });

  await take("changed-since-opened", async () => {
    const page = await open(scene.approver, changePath("export-report"));
    await editBrief("export-report");
    await pressed(page, "changed after you opened the page", "changed-since-opened");
    await page.locator(BUTTON).click();
    await page.waitForSelector("[data-changed]", { timeout: 5_000 });
    await page.waitForSelector("[data-slot='marker-highlight']", { timeout: 5_000 });
    // the view goes to what differs
    await Bun.sleep(1_000);
    await onPhone(page, "new-version");
    await shoot(page, "new-version", { pressed: true });
  });

  await take("approved-but-reread-failed", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    let recorded = false;
    await intercept(page, (request) => {
      if (request.url().endsWith("/approve")) {
        recorded = true;
        void request.respond(answered({}));
        return true;
      }
      if (!recorded || !request.url().endsWith("/changes/shared-calendar")) return false;
      void request.respond({ status: 502, body: "" });
      return true;
    });
    await pressed(page, "This page could not be read again.", "approved-but-reread-failed");
    if (await page.evaluate(() => document.body.innerText.includes("Approve brief")))
      problems.push("approved-but-reread-failed: the button is drawn again");
  });

  await take("approve", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await shoot(page, "waiting");
    // the approval is held back, so that the waiting button can be seen
    const released = Promise.withResolvers<void>();
    const asked = Promise.withResolvers<void>();
    await intercept(page, (request) => {
      if (!request.url().endsWith("/approve")) return false;
      asked.resolve();
      void released.promise.then(() => request.continue());
      return true;
    });
    const button = (await page.waitForSelector(BUTTON))!;
    await button.scrollIntoView();
    const before = JSON.stringify(await button.boundingBox());
    await button.click();
    await asked.promise;
    await Bun.sleep(300);
    const during = JSON.stringify(await (await page.$(BUTTON))?.boundingBox());
    if (during !== before)
      problems.push(`after-click: the button moved or changed size, ${before} -> ${during}`);
    await inView(page, "after-click");
    await onPhone(page, "after-click");
    // where the page stood at the press: the pictures at other sizes move it, and a phone does not change its size
    const pressedAt = await page.evaluate(() => window.scrollY);
    await shoot(page, "after-click", { pressed: true });
    // above the approval nothing may move, and the box keeps its height
    const waiting = await places(page, "waiting");
    await page.evaluate((top) => window.scrollTo({ top, behavior: "instant" }), pressedAt);
    released.resolve();
    await says(page, "Approved by Ana");
    await inView(page, "approved");
    await onPhone(page, "approved");
    await unmoved(page, waiting, "approved", "approved");
    if (await page.evaluate(() => document.body.innerText.includes("(brief sha256:")))
      problems.push("approved: canon's approval line stands in the brief");
    await shoot(page, "approved", { pressed: true });
    const raw = '[data-part="Brief"]';
    await page.locator(`${raw} button`).click();
    await page.waitForSelector(`${raw} button[aria-expanded="true"]`, { timeout: 5_000 });
    await page.waitForSelector(`${raw} pre`, { visible: true, timeout: 5_000 });
    await Bun.sleep(300);
    await shoot(page, "raw-brief");
  });

  await take("open-read-approve", async () => {
    const page = await open(scene.approver, `/web/${REPOSITORY}`);
    const recorder = scene.out
      ? await page.screencast({ path: `${scene.out}/open-read-approve.390.webm` })
      : undefined;
    await Bun.sleep(1_000);
    await Promise.all([
      page.waitForNavigation(),
      page.locator(`a[href$="/changes/sign-out"]`).click(),
    ]);
    await page.waitForSelector('body[data-status="ready"]');
    await Bun.sleep(1_500);
    const height = await page.evaluate(() => document.documentElement.scrollHeight);
    for (let at = 0; at < height - 844; at += 200) {
      await page.evaluate((top) => window.scrollTo({ top, behavior: "smooth" }), at + 200);
      await Bun.sleep(600);
      if (
        await page.$eval(BUTTON, (one) => one.getBoundingClientRect().bottom < window.innerHeight)
      )
        break;
    }
    await Bun.sleep(800);
    await page.locator(BUTTON).click();
    await says(page, "Approved by Ana");
    await Bun.sleep(1_000);
    // a last movement: the recording keeps a picture only for as long as the next one comes after it
    await page.evaluate(() => window.scrollBy({ top: -60, behavior: "smooth" }));
    await Bun.sleep(1_500);
    await recorder?.stop();
  });
} finally {
  note(problems.length ? problems.join("\n") : "no problem seen");
  if (scene.out) writeFileSync(`${scene.out}/log.txt`, `${log.join("\n")}\n`);
  await browser.close();
}

process.exit(problems.length ? 1 : 0);
