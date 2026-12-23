import { mkdirSync } from "node:fs";
import type { HTTPRequest, Page } from "puppeteer-core";
import { launchChrome } from "./chrome";

// Pictures of the server's pages for a person to look at: the real server with a fixture, started by the ignored test
// `web_shots` of crates/canon-server/tests/identity.rs. One file per state, width and colour scheme
// (`<state>.<width>.<scheme>.png`), and a recording of open, read and approve on a phone (`open-read-approve.390.webm`).

interface Scene {
  url: string;
  out: string;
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

mkdirSync(scene.out, { recursive: true });
const browser = await launchChrome();
const problems: string[] = [];

const signedOn = (page: Page, token: string) =>
  page.setExtraHTTPHeaders({ "x-id-token": token, "x-auth-email": "ana@example.com" });

async function open(token: string, path: string, width = 390): Promise<Page> {
  const page = await browser.newPage();
  await page.setViewport({ width, height: 844 });
  await signedOn(page, token);
  await page.goto(`${scene.url}${path}`);
  await page.waitForSelector('body[data-status="ready"]');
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
      await page.screenshot({
        path: `${scene.out}/${state}.${width}.${scheme}.png`,
        fullPage: true,
      });
    }
  await page.setViewport({ width: 390, height: 844 });
}

const says = (page: Page, words: string) =>
  page.waitForFunction((words) => document.body.innerText.includes(words), {}, words);

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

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
  const list = await open(scene.approver, `/web/${REPOSITORY}`);
  await shoot(list, "list");
  await list.close();

  const reader = await open(scene.reader, changePath("shared-calendar"));
  await shoot(reader, "may-not-approve");
  await reader.close();

  // the sign-on runs out while the page is open: the click is refused and the page is asked for again
  const lapsed = await open(scene.approver, changePath("shared-calendar"));
  await signedOn(lapsed, scene.expired);
  await Promise.all([lapsed.waitForNavigation(), lapsed.locator(BUTTON).click()]);
  await says(lapsed, "Sign in again");
  await shoot(lapsed, "expired-sign-on", false);
  await lapsed.close();

  // a second refusal right after a reload stays on the page
  const held = await open(scene.approver, changePath("shared-calendar"));
  await held.evaluate(() => sessionStorage.setItem("canon.signon-reload", String(Date.now())));
  await signedOn(held, scene.expired);
  await held.locator(BUTTON).click();
  await says(held, "Sign in again");
  await shoot(held, "expired-sign-on-after-click");
  await held.close();

  const stale = await open(scene.approver, changePath("export-report"));
  await editBrief("export-report");
  await stale.locator(BUTTON).click();
  await says(stale, "changed after you opened the page");
  await shoot(stale, "changed-since-opened");
  await stale.close();

  const approving = await open(scene.approver, changePath("shared-calendar"));
  await shoot(approving, "waiting");
  // the approval is held back, so that the waiting button can be seen
  let release: () => void;
  const released = new Promise<void>((resolve) => (release = resolve));
  let arrived: () => void;
  const asked = new Promise<void>((resolve) => (arrived = resolve));
  await approving.setRequestInterception(true);
  approving.on("request", (request: HTTPRequest) => {
    if (!request.url().endsWith("/approve")) return void request.continue();
    arrived();
    void released.then(() => request.continue());
  });
  const button = (await approving.waitForSelector(BUTTON))!;
  await button.scrollIntoView();
  const before = JSON.stringify(await button.boundingBox());
  await button.click();
  await asked;
  await pause(300);
  const during = JSON.stringify(await (await approving.$(BUTTON))?.boundingBox());
  if (during !== before)
    problems.push(`after-click: the button moved or changed size, ${before} -> ${during}`);
  await shoot(approving, "after-click");
  release!();
  await says(approving, "Approved by Ana");
  await shoot(approving, "approved");
  await approving.close();

  const phone = await open(scene.approver, `/web/${REPOSITORY}`);
  const recorder = await phone.screencast({ path: `${scene.out}/open-read-approve.390.webm` });
  await pause(1_000);
  await Promise.all([
    phone.waitForNavigation(),
    phone.locator(`a[href$="/changes/sign-out"]`).click(),
  ]);
  await phone.waitForSelector('body[data-status="ready"]');
  await pause(1_500);
  const height = await phone.evaluate(() => document.documentElement.scrollHeight);
  for (let at = 0; at < height - 844; at += 200) {
    await phone.evaluate((top) => window.scrollTo({ top, behavior: "smooth" }), at + 200);
    await pause(600);
    if (await phone.$eval(BUTTON, (one) => one.getBoundingClientRect().bottom < window.innerHeight))
      break;
  }
  await pause(800);
  await phone.locator(BUTTON).click();
  await says(phone, "Approved by Ana");
  await pause(2_000);
  await recorder.stop();
  await phone.close();
} finally {
  await browser.close();
}

console.log(problems.length ? problems.join("\n") : "no problem seen");
process.exit(problems.length ? 1 : 0);
