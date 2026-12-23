import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Server } from "bun";
import type { Browser, Page } from "puppeteer-core";
import { launchBrowser } from "../../dashboard/test/browser";
import {
  atPartStrength,
  framesUntilStill,
  watchFromHere,
  type Frame,
} from "../../dashboard/test/frames";

// What opens, closes and changes on the built site (`bun run build` first), read frame by frame in a real browser.

const DIST = new URL("../dist", import.meta.url).pathname;
/** A busy machine can draw nothing for the 150 ms something takes to leave, so a step may be played again. */
const PLAYED = { timeout: 60_000, retry: 2 };
const DOCS = "concepts/canon/";

let server: Server<undefined>;
let browser: Browser;
/** How long the server keeps the next search result, in the order they are asked for. */
let delays: number[] = [];

beforeAll(async () => {
  server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname.startsWith("/pagefind/fragment/")) await Bun.sleep(delays.shift() ?? 0);
      const file = Bun.file(`${DIST}${pathname}${pathname.endsWith("/") ? "index.html" : ""}`);
      return (await file.exists()) ? new Response(file) : new Response(null, { status: 404 });
    },
  });
  browser = await launchBrowser();
}, PLAYED.timeout);

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
}, PLAYED.timeout);

async function open(path: string, width = 1440): Promise<Page> {
  const page = await browser.newPage();
  await page.setViewport({ width, height: 900 });
  await page.goto(`${server.url.href}${path}`, { waitUntil: "networkidle0" });
  return page;
}

/** The frames that `act` sets going. */
async function framesOf(
  page: Page,
  watched: Record<string, string>,
  act: () => Promise<unknown>,
): Promise<Frame[]> {
  await watchFromHere(page, watched);
  await act();
  return framesUntilStill(page);
}

const heights = (frames: Frame[], name: string) => [
  ...new Set(frames.flatMap((frame) => frame[name]!.map((box) => box.height))),
];

const LIVE = "#starlight__search > .pagefind-ui:not([data-leaving])";
const SEARCH = {
  window: "site-search dialog",
  count: `${LIVE} .pagefind-ui__message`,
  rows: `${LIVE} .pagefind-ui__result-inner > :not(.pagefind-ui__loading)`,
};

async function search(page: Page, words: string): Promise<void> {
  await page.type(".pagefind-ui__search-input", words);
  await page.waitForFunction(
    (selector) => /\d/.test(document.querySelector(selector)?.textContent ?? ""),
    { timeout: 20_000 },
    SEARCH.count,
  );
}

test(
  "website.motion.10: the search window, its results and its height come and go in motion",
  async () => {
    const page = await open(DOCS);
    const opened = await framesOf(page, SEARCH, () => page.click("button[data-open-modal]"));
    expect(atPartStrength(opened, "window")).not.toEqual([]);

    const found = await framesOf(page, SEARCH, () => search(page, "canon"));
    expect(atPartStrength(found, "rows")).not.toEqual([]);
    expect(heights(found, "window").length).toBeGreaterThan(2);

    // It leaves as it stands: closed by a press outside, it keeps its height until it is gone.
    const [full] = heights(found.slice(-1), "window");
    const closed = await framesOf(page, SEARCH, () => page.mouse.click(10, 450));
    expect(atPartStrength(closed, "window")).not.toEqual([]);
    const seen = closed.filter((frame) => frame.window![0]!.opacity > 0.02);
    expect(heights(seen, "window")).toEqual([full!]);
    expect(heights(closed.slice(-1), "window")).toEqual([0]);
    await page.close();
  },
  PLAYED,
);

test(
  "website.motion.11: a result that takes over a second arrives once, and one that is shown stays",
  async () => {
    const page = await open(DOCS);
    await page.click("button[data-open-modal]");
    delays = [0, 1300, 1700, 2100, 2500];
    await watchFromHere(page, SEARCH);
    await search(page, "canon");
    await page.waitForFunction(
      () =>
        document.querySelectorAll(".pagefind-ui__result").length > 1 &&
        !document.querySelector(".pagefind-ui__loading"),
      { timeout: 20_000 },
    );
    const frames = await framesUntilStill(page);
    delays = [];
    const strength = new Map<number, number[]>();
    for (const { id, opacity } of frames.flatMap((frame) => frame.rows!))
      strength.set(id, [...(strength.get(id) ?? []), opacity]);
    const fades = [...strength.values()];
    expect(fades.length).toBeGreaterThan(4);
    expect(fades.filter((one) => one.some((now, at) => now < (one[at - 1] ?? 0)))).toEqual([]);
    expect(fades.filter((one) => one.at(-1) !== 1)).toEqual([]);
    expect(atPartStrength(frames, "rows")).not.toEqual([]);
    await page.close();
  },
  PLAYED,
);

/** Presses a summary and reads how strong its list is before that and in every frame of the next half second. */
const strengthsOf = (page: Page, selector: string) =>
  page.$eval(`${selector} > summary`, async (summary) => {
    const read = () =>
      Number(getComputedStyle(summary.parentElement!, "::details-content").opacity);
    const strengths = [read()];
    (summary as HTMLElement).click();
    for (const end = performance.now() + 500; performance.now() < end;) {
      await new Promise(requestAnimationFrame);
      strengths.push(read());
    }
    return strengths;
  });

test(
  "website.motion.12: the phone menu and the list of the page's headings fade in and out",
  async () => {
    const page = await open(DOCS, 390);
    const pane = { menu: "#starlight__sidebar" };
    for (const at of ["opens", "closes"]) {
      const frames = await framesOf(page, pane, () => page.click(".sl-menu-button"));
      expect([at, atPartStrength(frames, "menu").length > 0]).toEqual([at, true]);
    }
    for (const [from, to] of [
      [0, 1],
      [1, 0],
    ]) {
      const strengths = await strengthsOf(page, "#starlight__mobile-toc");
      expect([strengths[0], strengths.at(-1)]).toEqual([from, to]);
      expect(strengths.filter((one) => one > 0.02 && one < 0.98)).not.toEqual([]);
    }
    await page.close();
  },
  PLAYED,
);

test(
  "website.motion.13: the check log glides open and closed, and the copy button's two words cross in its one width",
  async () => {
    for (const path of ["", "ko/"]) {
      const page = await open(path);
      const log = { log: ".check-d" };
      for (let turn = 0; turn < 2; turn++) {
        const frames = await framesOf(page, log, () => page.click(".check-d > summary"));
        expect(heights(frames, "log").length).toBeGreaterThan(2);
      }

      await page.evaluate(() => {
        navigator.clipboard.writeText = async () => {};
      });
      const width = () => page.$eval(".cmd-copy", (one) => one.getBoundingClientRect().width);
      const before = await width();
      const words = { words: ".cmd-label > span" };
      const crossed = await framesOf(page, words, () => page.click(".cmd-copy"));
      expect(new Set(atPartStrength(crossed, "words").map((word) => word.id)).size).toBe(2);
      expect(await width()).toBe(before);
      await page.close();
    }
  },
  PLAYED,
);
