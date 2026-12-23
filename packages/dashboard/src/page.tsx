import "./style.css";
import { I18nProvider, SegmentedNav, SegmentedNavLink } from "@rhodeve/rhei-ui";
import { StrictMode, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";

export type PageName = "panels" | "briefs";

/** Where the Panels link leads. `canon dashboard` serves the live snapshot at /live-snapshot/, which the panels page
 * reads from its address, so the panels page keeps the query it was opened with. */
export function panelsHref(current: PageName, search: string): string {
  return current === "panels" ? `./${search}` : "./?snapshot=/live-snapshot/";
}

/** What both pages share: the Panels and Briefs links over the page's own content. The words are English in every
 * browser, rhei-ui's own included. */
export function PageFrame({ current, children }: { current: PageName; children: ReactNode }) {
  return (
    <I18nProvider locale="en-US">
      <div className="mx-auto flex max-w-6xl flex-col gap-6 px-margin py-6">
        <header className="flex flex-wrap items-center justify-between gap-3 [view-transition-name:header]">
          <h1 className="text-sm font-semibold">canon dashboard</h1>
          <SegmentedNav aria-label="Pages">
            <SegmentedNavLink
              href={panelsHref(current, window.location.search)}
              isCurrent={current === "panels"}
            >
              Panels
            </SegmentedNavLink>
            <SegmentedNavLink href="briefs.html" isCurrent={current === "briefs"}>
              Briefs
            </SegmentedNavLink>
          </SegmentedNav>
        </header>
        {children}
      </div>
    </I18nProvider>
  );
}

/** While two pages cross, a press lands on the browser's picture of them and not on the page. No press waits for a
 * motion here: it ends the crossing, and goes on to what stands under it, with the keys held. Ctrl or the middle
 * button opens a link in a new tab, and a press let go somewhere else is taken back. */
function pressThrough(crossing: ViewTransition): void {
  const listening = new AbortController();
  const { signal } = listening;
  let pressed: PointerEvent | undefined;
  const under = ({ clientX, clientY }: MouseEvent) =>
    document.elementFromPoint(clientX, clientY)?.closest("a, button, label, summary");
  const press = (event: PointerEvent) => {
    pressed = event;
    crossing.skipTransition();
  };
  const follow = (event: MouseEvent) => {
    listening.abort();
    if (!pressed || event.target !== document.documentElement) return;
    const control = under(event);
    if (!control || control !== under(pressed)) return;
    const isMiddle = event.button === 1;
    if (event.button !== 0 && !(isMiddle && control.matches("a"))) return;
    const { shiftKey, altKey } = event;
    const [ctrlKey, metaKey] = [event.ctrlKey || isMiddle, event.metaKey || isMiddle];
    const keys = { ctrlKey, metaKey, shiftKey, altKey };
    // A checkbox of the design system takes a click of its own, not one of its label.
    const taker = control instanceof HTMLLabelElement ? (control.control ?? control) : control;
    taker.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...keys }));
  };
  addEventListener("pointerdown", press, { signal });
  addEventListener("click", follow, { signal });
  addEventListener("auxclick", follow, { signal });
  void crossing.finished.finally(() => {
    if (!pressed) listening.abort();
  });
}

/** Draws a page into the document's `#root`, at once: the page before it stays on the screen until this one has its
 * header (`blocking="render"`, vite.config.ts), and the two then cross. */
export function mountPage(page: ReactNode): void {
  addEventListener("pagereveal", ({ viewTransition }) => {
    if (viewTransition) pressThrough(viewTransition);
  });
  const root = document.querySelector("#root");
  if (!root) throw new Error("missing #root element");
  flushSync(() => createRoot(root).render(<StrictMode>{page}</StrictMode>));
}
