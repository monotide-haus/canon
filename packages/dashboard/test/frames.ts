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

/** Runs in the page: writes down every frame of what the selectors match, until `stopped`. */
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
  const draw = () => {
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
