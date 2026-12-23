import type { Page } from "puppeteer-core";

/** One watched element as one frame draws it. */
export interface Box {
  /** The element's number: the same element keeps it, and one drawn anew has another. */
  id: number;
  top: number;
  height: number;
  /** Its own strength times that of everything around it. */
  opacity: number;
  /** A press, the focus and a screen reader can reach it. */
  offered: boolean;
  text: string;
}
export type Frame = Record<string, Box[]>;

/** Runs in the page: writes down every frame of what the selectors match, until `stopped`. A frame is read as it is
 * painted: after the layout, and after the parts that set a height when they see another one (`ResizeObserver`). */
function watch(selectors: Record<string, string>): void {
  const seen = new WeakMap<Element, number>();
  let last = 0;
  const log = { frames: [] as Frame[], same: 0, stopped: false };
  Object.assign(window, { motionLog: log });
  const boxOf = (element: Element): Box => {
    if (!seen.has(element)) seen.set(element, (last += 1));
    let opacity = 1;
    for (let one: Element | null = element; one; one = one.parentElement)
      opacity *= Number(getComputedStyle(one).opacity);
    const { top, height } = element.getBoundingClientRect();
    return {
      id: seen.get(element)!,
      top: Math.round(top + scrollY),
      height: Math.round(height),
      opacity: Math.round(opacity * 100) / 100,
      offered: element.closest("[inert], [aria-hidden='true']") === null,
      text: (element.textContent ?? "").slice(0, 160),
    };
  };
  const read = () => {
    if (log.stopped) return;
    const frame = Object.fromEntries(
      Object.entries(selectors).map(([name, selector]) => [
        name,
        [...document.querySelectorAll(selector)].map(boxOf),
      ]),
    );
    const isSame = JSON.stringify(frame) === JSON.stringify(log.frames.at(-1));
    log.same = isSame ? log.same + 1 : 0;
    if (!isSame) log.frames.push(frame);
  };
  // The observers of one frame run in rounds, each for what is deeper in the page than the round before. Every probe
  // here is deeper than the last one and resized by it, so the last is seen when the page's own have run.
  const host = document.createElement("div");
  host.style.cssText = "position:fixed;inset:0 auto auto 0;width:0;height:0;overflow:hidden";
  const resize = (probe: HTMLElement) => {
    probe.style.width = probe.style.width === "1px" ? "2px" : "1px";
  };
  const probes: HTMLElement[] = [];
  let deepest = host;
  for (let depth = 1; depth <= 60; depth++) {
    deepest = deepest.appendChild(document.createElement("div"));
    if (depth >= 45 && depth % 3 === 0) probes.push(deepest);
  }
  probes.forEach((probe, at) => {
    const next = probes[at + 1];
    new ResizeObserver(() => (next ? resize(next) : read())).observe(probe);
  });
  const draw = () => {
    if (log.stopped) return host.remove();
    if (!host.isConnected) document.documentElement?.append(host);
    resize(probes[0]!);
    requestAnimationFrame(draw);
  };
  requestAnimationFrame(draw);
}

/** Watches from the page's first frame on; call it before the page is opened. */
export async function watchFromStart(page: Page, selectors: Record<string, string>): Promise<void> {
  await page.evaluateOnNewDocument(watch, selectors);
}

/** Watches from now on. */
export async function watchFromHere(page: Page, selectors: Record<string, string>): Promise<void> {
  await page.evaluate(watch, selectors);
}

/** The frames that differ from the one before, once nothing watched has changed for thirty frames. */
export async function framesUntilStill(page: Page): Promise<Frame[]> {
  type Log = { frames: Frame[]; same: number; stopped: boolean };
  await page.waitForFunction(() => (window as unknown as { motionLog: Log }).motionLog.same >= 30, {
    timeout: 20_000,
  });
  return page.evaluate(() => {
    const log = (window as unknown as { motionLog: Log }).motionLog;
    log.stopped = true;
    return log.frames;
  });
}

const isPart = ({ opacity }: Box) => opacity > 0.02 && opacity < 0.98;

/** The boxes that a frame shows at part strength: neither absent nor whole. */
export function atPartStrength(frames: Frame[], name: string): Box[] {
  return frames.flatMap((frame) => frame[name]!.filter(isPart));
}

/** The places of what matches last in every frame that has it, without repeats. */
export function placesOfLast(frames: Frame[], name: string): number[] {
  const tops = frames.flatMap((frame) => frame[name]!.at(-1)?.top ?? []);
  return tops.filter((top, at) => top !== tops[at - 1]);
}

/** The steps of more than a pixel that go against the way, `down` or `up`: something that glides has none. */
export function stepsBack(tops: number[], way: "down" | "up"): [number, number][] {
  const sign = way === "down" ? 1 : -1;
  return tops.flatMap((top, at) =>
    at > 0 && (top - tops[at - 1]!) * sign < -1 ? [[tops[at - 1]!, top] as [number, number]] : [],
  );
}

/** From here on a page that crosses with the one before it stays at the start of that, until it is told how far it is. */
export async function holdCrossings(page: Page): Promise<void> {
  await page.evaluateOnNewDocument(() => {
    addEventListener("pagereveal", async (event) => {
      const crossing = (event as Event & { viewTransition?: { ready: Promise<void> } })
        .viewTransition;
      if (!crossing) return;
      await crossing.ready;
      for (const animation of document.getAnimations()) animation.pause();
      (window as unknown as { isHeld: boolean }).isHeld = true;
    });
  });
}

/** Waits for a page that `holdCrossings` holds. */
export const isHeld = (page: Page) =>
  page.waitForFunction(() => (window as unknown as { isHeld?: boolean }).isHeld, {
    timeout: 20_000,
  });

/** The page is still crossing with the one before it. */
export const isCrossing = (page: Page) =>
  page.evaluate(() =>
    document
      .getAnimations()
      .some((animation) =>
        (animation.effect as KeyframeEffect).pseudoElement?.startsWith("::view-transition"),
      ),
  );

/** Shows the crossing as it is this long after its start. */
export function crossingAt(page: Page, ms: number): Promise<void> {
  return page.evaluate((time) => {
    for (const animation of document.getAnimations())
      if ((animation.effect as KeyframeEffect).pseudoElement?.startsWith("::view-transition"))
        animation.currentTime = time;
  }, ms);
}

export type Clip = { x: number; y: number; width: number; height: number };

/** How bright a part of the window is on the screen, square by square: a letter's edges, which a browser may smooth in
 * another way while it moves, do not count as a change. */
export async function look(page: Page, clip: Clip): Promise<number[]> {
  const picture = await page.screenshot({ clip, encoding: "base64", captureBeyondViewport: false });
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const SIDE = 4;
    const [width, height] = [image.width / SIDE, image.height / SIDE].map(Math.floor) as [
      number,
      number,
    ];
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d")!;
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, width, height);
    const { data: points } = context.getImageData(0, 0, width, height);
    return Array.from(
      { length: width * height },
      (_, at) => (points[at * 4]! + points[at * 4 + 1]! + points[at * 4 + 2]!) / 3,
    );
  }, picture);
}

/** The most any square differs between two looks, of 255. */
export function difference(one: number[], other: number[]): number {
  return Math.max(...one.map((square, at) => Math.abs(square - other[at]!)));
}
