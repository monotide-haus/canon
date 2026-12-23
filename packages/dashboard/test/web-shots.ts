import { mkdirSync, writeFileSync } from "node:fs";
import type { HTTPRequest, Page } from "puppeteer-core";
import { launchBrowser } from "./browser";

// The server's pages against the real server with a fixture, driven by the ignored tests of
// crates/canon-server/tests/identity.rs. Each state is opened and checked; with a folder to write to, it is also
// pictured at each width and colour scheme (`<state>.<width>.<scheme>.png`), reading and approving on a phone is
// recorded (`open-read-approve.390.webm`), and what the browser saw is kept in `log.txt`.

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
const WIDTHS = [390, 1280];
const SCHEMES = ["light", "dark"] as const;
const REPOSITORY = "acme/widget";
const changePath = (change: string) => `/web/${REPOSITORY}/changes/${change}`;
const BUTTON = "[data-approval] button";

if (scene.out) mkdirSync(scene.out, { recursive: true });
const browser = await launchBrowser();
const log: string[] = [];
const problems: string[] = [];
/** The pages of the state being taken. */
let shown: Page[] = [];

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

/** A page at `path`, once it has settled, as content or as a fault. */
async function visit(token: string, path: string): Promise<Page> {
  const page = await browser.newPage();
  shown.push(page);
  listen(page, path);
  await page.setViewport({ width: 390, height: 844 });
  // dates are the reader's own: a zone where the fixture's day differs from UTC's shows it
  await page.emulateTimezone("Asia/Seoul");
  await signedOn(page, token);
  await page.goto(`${scene.url}${path}`);
  await page.waitForSelector("body[data-status]");
  return page;
}

/** A page at `path` that has its content. */
async function open(token: string, path: string): Promise<Page> {
  const page = await visit(token, path);
  if ((await status(page)) !== "ready")
    throw new Error(`no content: ${await page.evaluate(() => document.body.innerText)}`);
  return page;
}

/** The page as it stands, at each width in each scheme. `themed` is false for a page that is not the app. */
async function shoot(page: Page, state: string, themed = true): Promise<void> {
  for (const width of WIDTHS)
    for (const scheme of SCHEMES) {
      await page.setViewport({ width, height: 844 });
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
          .catch(() =>
            problems.push(`${state}.${width}: the page does not follow the ${scheme} scheme`),
          );
      const sideways = await page.evaluate(
        () => document.documentElement.scrollWidth - window.innerWidth,
      );
      if (sideways > 0) problems.push(`${state}.${width}: ${sideways}px of sideways scroll`);
      if (scene.out)
        await page.screenshot({
          path: `${scene.out}/${state}.${width}.${scheme}.png`,
          fullPage: true,
        });
    }
  await page.setViewport({ width: 390, height: 844 });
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

try {
  await take("list", async () => {
    await shoot(await open(scene.approver, `/web/${REPOSITORY}`), "list");
  });

  await take("may-not-approve", async () => {
    const page = await open(scene.reader, changePath("shared-calendar"));
    await says(page, "Waiting for an approver.");
    await shoot(page, "may-not-approve");
  });

  await take("no-such-change", async () => {
    const page = await visit(scene.approver, changePath("no-such-change"));
    await says(page, "Reload");
    if ((await status(page)) !== "error")
      throw new Error("a missing change did not end as a fault");
    await shoot(page, "no-such-change");
  });

  // the sign-on runs out while the page is open: the click is refused and the page is asked for again
  await take("expired-sign-on", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await signedOn(page, scene.expired);
    await Promise.all([page.waitForNavigation(), page.locator(BUTTON).click()]);
    await says(page, "Sign in again");
    await shoot(page, "expired-sign-on", false);
  });

  // a second refusal right after a reload stays on the page
  await take("expired-sign-on-after-click", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await page.evaluate(() => sessionStorage.setItem("canon.signon-reload", String(Date.now())));
    await signedOn(page, scene.expired);
    await page.locator(BUTTON).click();
    await says(page, "Sign in again");
    await shoot(page, "expired-sign-on-after-click");
  });

  await take("changed-since-opened", async () => {
    const page = await open(scene.approver, changePath("export-report"));
    await editBrief("export-report");
    await page.locator(BUTTON).click();
    await says(page, "changed after you opened the page");
    await shoot(page, "changed-since-opened");
  });

  await take("approve", async () => {
    const page = await open(scene.approver, changePath("shared-calendar"));
    await shoot(page, "waiting");
    // the approval is held back, so that the waiting button can be seen
    const released = Promise.withResolvers<void>();
    const asked = Promise.withResolvers<void>();
    await page.setRequestInterception(true);
    page.on("request", (request: HTTPRequest) => {
      if (!request.url().endsWith("/approve")) return void request.continue();
      asked.resolve();
      void released.promise.then(() => request.continue());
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
    await shoot(page, "after-click");
    const place = () =>
      page.$eval("#approval", (one) => {
        const box = one.getBoundingClientRect();
        return `${Math.round(box.top + window.scrollY)}+${Math.round(box.height)}`;
      });
    const waiting = await place();
    released.resolve();
    await says(page, "Approved by Ana");
    const approved = await place();
    if (approved !== waiting)
      problems.push(
        `approved: the approval box moved or changed height, ${waiting} -> ${approved}`,
      );
    if (await page.evaluate(() => document.body.innerText.includes("(brief sha256:")))
      problems.push("approved: canon's approval line stands in the brief");
    await shoot(page, "approved");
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
    await Bun.sleep(2_000);
    await recorder?.stop();
  });
} finally {
  note(problems.length ? problems.join("\n") : "no problem seen");
  if (scene.out) writeFileSync(`${scene.out}/log.txt`, `${log.join("\n")}\n`);
  await browser.close();
}

process.exit(problems.length ? 1 : 0);
