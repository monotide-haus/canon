import { afterAll, beforeAll, expect, test } from "bun:test";
import type { Server } from "bun";
import type { Browser, Page } from "puppeteer-core";
import { launchBrowser } from "../../dashboard/test/browser";
import {
  atPartStrength,
  crossingAt,
  difference,
  framesUntilStill,
  holdCrossings,
  isHeld,
  look,
  placesOfLast,
  stepsBack,
  watchFromHere,
  type Clip,
  type Frame,
} from "../../dashboard/test/frames";
import { BUILD_TIMEOUT_MS, buildSite, serveSite, unsupported } from "./site";

// What opens, closes and changes on the built site, read frame by frame in a real browser.

/** A busy machine can draw nothing for the 150 ms something takes to leave, so a step may be played again. */
const PLAYED = { timeout: 60_000, retry: 2 };
/** Squares of `look` this near to each other are the same to a reader. */
const SAME = 6;
const DOCS = "concepts/canon/";

let server: Server<undefined>;
/** The same pages for a browser that lacks the features `motion.css` asks for. */
let plain: Server<undefined>;
let browser: Browser;
/** How long the server keeps the next search result, in the order they are asked for. */
let delays: number[] = [];

beforeAll(async () => {
  buildSite();
  server = serveSite({
    before: async (pathname) => {
      if (pathname.startsWith("/pagefind/fragment/")) await Bun.sleep(delays.shift() ?? 0);
    },
  });
  plain = serveSite({ css: unsupported });
  browser = await launchBrowser();
}, BUILD_TIMEOUT_MS);

afterAll(async () => {
  await browser?.close();
  await server?.stop(true);
  await plain?.stop(true);
}, PLAYED.timeout);

async function open(
  path: string,
  { width = 1440, from = server, isReduced = false } = {},
): Promise<Page> {
  const page = await browser.newPage();
  await page.setViewport({ width, height: 900 });
  await page.emulateMediaFeatures([
    { name: "prefers-reduced-motion", value: isReduced ? "reduce" : "no-preference" },
    { name: "prefers-color-scheme", value: "dark" },
  ]);
  await page.goto(`${from.url.href}${path}`, { waitUntil: "networkidle0" });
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
  /** What no longer matches, on its way out. A row keeps its number when it is taken out of the list. */
  leaving: "#starlight__search > [data-leaving] .pagefind-ui__result-inner > *",
  field: ".pagefind-ui__search-input",
};

/** Types on and waits for the count of what is then looked for. */
async function search(page: Page, words: string): Promise<void> {
  await page.type(SEARCH.field, words);
  await page.waitForFunction(
    (count, field) => {
      const { value } = document.querySelector<HTMLInputElement>(field)!;
      return document.querySelector(count)?.textContent?.endsWith(` for ${value}`);
    },
    { timeout: 20_000 },
    SEARCH.count,
    SEARCH.field,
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
    expect(stepsBack(heights(found, "window"), "down")).toEqual([]);
    expect(new Set(found.map((frame) => frame.field![0]!.top)).size).toBe(1);

    // Another word: what no longer matches fades where it stood, and the count changes with the results.
    const other = await framesOf(page, SEARCH, () => search(page, " trust"));
    const stood = new Map(other[0]!.rows!.map((row) => [row.id, row.top]));
    const leaving = other.flatMap((frame) => frame.leaving!);
    expect(leaving).not.toEqual([]);
    expect(leaving.filter((row) => row.offered)).toEqual([]);
    expect(leaving.filter((row) => Math.abs(row.top - stood.get(row.id)!) > 1)).toEqual([]);
    expect(atPartStrength(other, "leaving")).not.toEqual([]);
    expect(atPartStrength(other, "count")).not.toEqual([]);

    // It leaves as it stands: closed by a press outside, it keeps its height until it is gone.
    const [full] = heights(other.slice(-1), "window");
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
    // Every one of them fades, and none is drawn anew after it was there.
    expect(fades.filter((one) => !one.some((now) => now > 0.02 && now < 0.98))).toEqual([]);
    expect([...strength.keys()].sort()).toEqual(
      frames
        .at(-1)!
        .rows!.map((row) => row.id)
        .sort(),
    );
    // One that comes between two that are shown lets the lower ones down, and nothing goes up.
    for (const id of strength.keys()) {
      const tops = frames.flatMap((frame) => frame.rows!.filter((row) => row.id === id));
      expect(
        stepsBack(
          tops.map((row) => row.top),
          "down",
        ),
      ).toEqual([]);
    }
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
    const page = await open(DOCS, { width: 390 });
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
        const all = frames.map((frame) => frame.log![0]!.height);
        expect(stepsBack(all, turn === 0 ? "up" : "down")).toEqual([]);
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

const box = (page: Page, selector: string): Promise<Clip> =>
  page.$eval(selector, (one) => {
    const { x, y, width, height } = one.getBoundingClientRect();
    return { x, y, width, height };
  });

test(
  "website.motion.14: from one docs page to another the header and the sidebar stand still on the screen",
  async () => {
    for (const lang of ["", "ko/"]) {
      const page = await open(`${lang}${DOCS}`);
      // Neither is the page that is left or the one that is gone to: their mark moves.
      const parts = await Promise.all(
        [".site-title", `#starlight__sidebar a[href="/${lang}examples/"]`].map((one) =>
          box(page, one),
        ),
      );
      const before = await Promise.all(parts.map((part) => look(page, part)));
      await holdCrossings(page);
      await page.click(`#starlight__sidebar a[href="/${lang}architecture/"]`);
      await isHeld(page);
      for (const ms of [0, 60, 120, 180, 240]) {
        await crossingAt(page, ms);
        for (const [at, part] of parts.entries())
          expect(difference(before[at]!, await look(page, part))).toBeLessThan(SAME);
      }
      await page.close();
    }
  },
  PLAYED,
);

/** No article has a disclosure yet: one is added, to drive the rule for it. */
const addDisclosure = (page: Page) =>
  page.evaluate(() => {
    const details = document.createElement("details");
    details.id = "added";
    details.innerHTML = "<summary>More</summary><p>One paragraph.</p><p>And a second.</p>";
    document.querySelector(".sl-markdown-content")!.prepend(details);
  });

test(
  "website.motion.15: a disclosure in an article and a group in the sidebar glide open and closed",
  async () => {
    const page = await open(DOCS);
    await addDisclosure(page);
    for (const [selector, below, ways] of [
      ["#added", "#added + *", ["down", "up"]],
      [".sidebar-content details", ".sidebar-content li:has(> details) + li", ["up", "down"]],
    ] as const)
      for (const way of ways) {
        const watched = { part: selector, below };
        const frames = await framesOf(page, watched, () => page.click(`${selector} > summary`));
        const all = frames.map((frame) => frame.part![0]!.height);
        expect(new Set(all).size).toBeGreaterThan(2);
        expect(stepsBack(all, way)).toEqual([]);
        const places = placesOfLast(frames, "below");
        expect(places.length).toBeGreaterThan(2);
        expect(stepsBack(places, way)).toEqual([]);
      }
    await page.close();
  },
  PLAYED,
);

test(
  "website.motion.16: with reduced motion nothing on the website glides and everything still fades",
  async () => {
    const page = await open(DOCS, { isReduced: true });
    const opened = await framesOf(page, SEARCH, () => page.click("button[data-open-modal]"));
    expect(atPartStrength(opened, "window")).not.toEqual([]);
    const found = await framesOf(page, SEARCH, () => search(page, "canon"));
    expect(atPartStrength(found, "rows")).not.toEqual([]);
    expect(heights(found, "window")).toHaveLength(2);
    await framesOf(page, SEARCH, () => page.keyboard.press("Escape"));

    await addDisclosure(page);
    const added = { part: "#added" };
    for (let turn = 0; turn < 2; turn++) {
      const frames = await framesOf(page, added, () => page.click("#added > summary"));
      expect(heights(frames, "part")).toHaveLength(2);
    }
    const strengths = await strengthsOf(page, "#added");
    expect(strengths.filter((one) => one > 0.02 && one < 0.98)).not.toEqual([]);
    await page.close();
  },
  PLAYED,
);

test(
  "website.motion.17: in a browser without the CSS features everything opens and closes as before",
  async () => {
    const isShown = (from: Page, selector: string, shown: boolean) =>
      from.waitForFunction(
        (one, wanted) =>
          document.querySelector(one)!.checkVisibility({ opacityProperty: true }) === wanted,
        {},
        selector,
        shown,
      );
    // At rest a disclosure is as high as where it glides. One page after the other: a browser does not draw a tab that
    // another one covers.
    const rest = { moved: [] as number[], plain: [] as number[] };
    const moved = await open(DOCS);
    await addDisclosure(moved);
    for (let turn = 0; turn < 2; turn++) {
      await framesOf(moved, { part: "#added" }, () => moved.click("#added > summary"));
      rest.moved.push((await box(moved, "#added")).height);
    }
    await moved.close();

    const page = await open(DOCS, { from: plain });
    await addDisclosure(page);
    for (const shown of [true, false]) {
      await page.click("#added > summary");
      await isShown(page, "#added > p", shown);
      rest.plain.push((await box(page, "#added")).height);
    }
    expect(rest.plain).toEqual(rest.moved);
    await page.click("button[data-open-modal]");
    await isShown(page, SEARCH.field, true);
    await search(page, "canon");
    await isShown(page, SEARCH.count, true);
    await page.waitForFunction(
      (rows) => {
        const all = [...document.querySelectorAll(rows)];
        return all.length > 1 && all.every((row) => row.checkVisibility({ opacityProperty: true }));
      },
      { timeout: 20_000 },
      SEARCH.rows,
    );
    await page.keyboard.press("Escape");
    await isShown(page, SEARCH.field, false);
    await page.close();

    const phone = await open(DOCS, { width: 390, from: plain });
    for (const shown of [true, false]) {
      await phone.click(".sl-menu-button");
      await isShown(phone, "#starlight__sidebar", shown);
    }
    await phone.close();
  },
  PLAYED,
);
