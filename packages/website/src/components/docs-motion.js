// The motion the docs cannot state in CSS (styles/motion.css). Pagefind redraws its list from nothing
// on every search: what was shown stays until the new results are drawn, what no longer matches fades
// out where it stood, what arrives fades in, and the window glides to its height. The values are
// rhei-ui's; test/motion.test.ts holds them to it.
const ENTER = { duration: 250, easing: "cubic-bezier(0.16, 1, 0.3, 1)" };
const EXIT = { duration: 150, easing: "cubic-bezier(0.64, 0, 0.78, 0)" };
const MOVE = { duration: 300, easing: "cubic-bezier(0.22, 1, 0.36, 1)" };
const FADE = { duration: 150, easing: "ease-out" };

const dialog = document.querySelector("site-search dialog");
// Absent in `astro dev`, where the dialog holds a notice.
const root = dialog?.querySelector("#starlight__search");

if (root) {
  const frame = dialog.querySelector(".dialog-frame");
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const LIVE = ":scope > .pagefind-ui:not([data-leaving])";
  const AREA = `${LIVE} .pagefind-ui__results-area`;
  // One row is one box the reader sees: a count, a page, its excerpt, a section of it, "load more".
  const ROWS =
    ".pagefind-ui__message, .pagefind-ui__result-inner > :not(.pagefind-ui__loading), .pagefind-ui__button";

  let shown; // the last drawn state: where its blocks and rows stood, and how high it was
  let held; // the copy of what left, while the new results are still coming
  let fade; // the copy's way out
  let glide; // the window's way to its new height
  let timer = 0;
  let late = false; // some results took over a second: the rest are shown one by one as they come

  const key = (row) => {
    // The count is one of what is found: another one crosses with the results it counts.
    if (row.matches(".pagefind-ui__message")) return `message ${row.textContent}`;
    if (row.matches(".pagefind-ui__button")) return "more";
    const link = row.querySelector("a") ?? row.parentElement.querySelector("a");
    return `${row.className} ${link?.getAttribute("href")}`;
  };

  const snapshot = (height) => {
    const area = root.querySelector(AREA);
    const origin = root.getBoundingClientRect().top;
    const top = (node) => node.getBoundingClientRect().top - origin;
    // A result that has been shown stays in place while more are loading (motion.css).
    for (const result of area?.querySelectorAll(".pagefind-ui__result") ?? []) {
      if (!result.querySelector(".pagefind-ui__loading")) result.dataset.shown = "";
    }
    return {
      height,
      room: root.offsetHeight,
      blocks: area ? [...area.children].map((node) => [node, top(node)]) : [],
      rows: new Map(
        area ? [...area.querySelectorAll(ROWS)].map((row) => [key(row), [row, top(row)]]) : [],
      ),
    };
  };

  // Puts the blocks that left back where they stood, as a copy nobody can press or hear.
  const copy = (gone) => {
    const live = root.querySelector(LIVE);
    const layer = live.cloneNode(false);
    const drawer = live.querySelector(".pagefind-ui__drawer").cloneNode(false);
    drawer.classList.remove("pagefind-ui__hidden");
    layer.dataset.leaving = "";
    layer.setAttribute("aria-hidden", "true");
    layer.inert = true;
    for (const [node, top] of gone) {
      node.style.top = `${top}px`;
      drawer.append(node);
    }
    layer.append(drawer);
    root.append(layer);
    return layer;
  };

  // Draws the change from `shown` to what Pagefind has drawn now. `pending`: results are still coming.
  const settle = (pending) => {
    root.removeAttribute("data-pending");
    frame.style.overflow = "";
    const scrolled = frame.scrollTop;
    if (!pending) {
      clearTimeout(timer);
      timer = 0;
      root.removeAttribute("data-loading");
      root.style.minHeight = "";
      dialog.style.height = "";
    }
    const from = shown.height;
    const to = pending ? from : dialog.offsetHeight;
    const next = snapshot(to);
    const fits =
      root.querySelector(LIVE).getBoundingClientRect().bottom <=
      frame.getBoundingClientRect().bottom;
    const layer = held;
    held = undefined;
    // A shorter list may have pulled the scroll up: what left stays where it stood.
    if (layer) layer.style.top = `${frame.scrollTop - scrolled}px`;

    let left = false;
    for (const row of layer?.querySelectorAll(ROWS) ?? []) {
      // A row that still matches is already drawn in the new list.
      if (next.rows.has(key(row))) row.style.visibility = "hidden";
      else left = true;
    }
    for (const [name, [row, top]] of next.rows) {
      const before = shown.rows.get(name);
      if (!before) row.animate({ opacity: [0, 1] }, reduced.matches ? FADE : ENTER);
      else if (!reduced.matches && Math.abs(before[1] - top) >= 1) {
        row.animate({ transform: [`translateY(${before[1] - top}px)`, "none"] }, MOVE);
      }
    }

    fade = undefined;
    if (left) {
      fade = layer.animate(
        { opacity: [1, 0] },
        { ...(reduced.matches ? FADE : EXIT), fill: "forwards" },
      );
      fade.onfinish = () => {
        layer.remove();
        changes.takeRecords();
      };
    } else {
      layer?.remove();
    }

    // The window shrinks only once the rows below its new edge are gone.
    const wait = left && to < from ? EXIT.duration : 0;
    glide = undefined;
    if (to !== from) {
      if (!reduced.matches) {
        glide = dialog.animate(
          { height: [`${from}px`, `${to}px`] },
          { ...MOVE, delay: wait, fill: "backwards" },
        );
      } else if (wait) {
        glide = dialog.animate({ height: [`${from}px`, `${from}px`] }, { duration: wait });
      }
    }
    shown = next;

    // No scrollbar for the moment in which a window that will hold everything is still too short.
    if (fits && (fade || glide)) {
      frame.style.overflow = "hidden";
      Promise.allSettled([fade?.finished, glide?.finished]).then(() => {
        frame.style.overflow = "";
      });
    }
  };

  const update = () => {
    // Held before anything is measured: a layout without what left would pull the scroll up.
    root.style.minHeight = `${shown.room}px`;
    if (glide?.playState === "running") {
      shown.height = dialog.offsetHeight;
      glide.cancel();
    }
    const gone = shown.blocks.filter(([node]) => !root.contains(node));
    if (gone.length) held = copy(gone);
    const area = root.querySelector(AREA);
    const pending =
      !!area &&
      (!area.querySelector(".pagefind-ui__results") ||
        !!area.querySelector(".pagefind-ui__loading"));
    // Something left: this is another search.
    if (!pending || gone.length) late = false;
    if (!pending || late) {
      settle(false);
    } else {
      // What was shown stays until everything new is here, for a second at the most.
      dialog.style.height = `${shown.height}px`;
      root.setAttribute("data-loading", "");
      timer ||= setTimeout(() => {
        late = true;
        settle(false);
        changes.takeRecords();
      }, 1000);
      // A new search replaces the count with the list; "load more" only adds to the list.
      if (held?.querySelector(".pagefind-ui__message")) root.setAttribute("data-pending", "");
      // Nothing was shown and no result is drawn: "Searching…" arrives alone.
      else if (!held && !area.querySelector(".pagefind-ui__result")) settle(true);
    }
    changes.takeRecords();
  };

  const changes = new MutationObserver(update);

  const stop = () => {
    changes.disconnect();
    clearTimeout(timer);
    timer = 0;
    late = false;
    held = undefined;
    fade?.cancel();
    glide?.cancel();
    fade = undefined;
    glide = undefined;
    root.removeAttribute("data-pending");
    root.removeAttribute("data-loading");
    root.style.minHeight = "";
    dialog.style.height = "";
    frame.style.overflow = "";
    for (const layer of root.querySelectorAll(":scope > [data-leaving]")) layer.remove();
  };

  new MutationObserver(() => {
    if (dialog.open) {
      stop();
      shown = snapshot(dialog.offsetHeight);
      changes.observe(root, { childList: true, subtree: true });
    } else {
      changes.disconnect();
      clearTimeout(timer);
      // Escape empties the field as it closes the window. The window leaves as it stood: what that
      // emptying has just set in motion is held at its start, and cleared once the window's own exit is
      // over. What was in motion before goes on, and what is over is not begun again.
      for (const animation of [fade, glide]) {
        if (!animation?.pending) continue;
        animation.pause();
        animation.currentTime = 0;
      }
      const exit = dialog.getAnimations().filter((animation) => animation !== glide);
      Promise.allSettled(exit.map((animation) => animation.finished)).then(() => {
        if (!dialog.open) stop();
      });
    }
  }).observe(dialog, { attributeFilter: ["open"] });
}

// A page change from inside the search (a result was followed): the header's own picture would lie
// over the window that is still leaving, so the old page goes as one.
if (dialog) {
  const NAMED = ".page > header.header, #starlight__sidebar, .sl-menu-button";
  addEventListener("pageswap", () => {
    if (!dialog.open && !dialog.getAnimations().length) return;
    for (const element of document.querySelectorAll(NAMED))
      element.style.viewTransitionName = "none";
  });
  // Back from the history cache, the names are the stylesheet's again.
  addEventListener("pageshow", () => {
    for (const element of document.querySelectorAll(NAMED)) element.style.viewTransitionName = "";
  });
}
