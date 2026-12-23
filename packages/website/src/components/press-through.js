// While two pages cross, a press lands on the browser's picture of them and not on the page. No press
// waits for a motion: it ends the crossing and goes on to what stands under it, with the keys held.
// The website writes this into each page's head, so that it listens before the page is first drawn;
// the dashboard imports it (packages/dashboard/src/page.tsx).
addEventListener("pagereveal", ({ viewTransition }) => {
  if (!viewTransition) return;
  const listening = new AbortController();
  // Ahead of the page's own listeners: they must not take the lost click for a press outside.
  const first = { capture: true, signal: listening.signal };
  let pressed;
  const under = ({ clientX, clientY }) =>
    document
      .elementFromPoint(clientX, clientY)
      ?.closest("a, button, label, summary, select, textarea, input");
  const follow = (event) => {
    listening.abort();
    if (!pressed || event.target !== document.documentElement) return;
    const control = under(event);
    // Let go over something else, a press is taken back.
    if (!control || control !== under(pressed)) return;
    // The middle button opens a link in a new tab, as Ctrl does (Command on a Mac).
    const isMiddle = event.button === 1;
    if (event.button !== 0 && !(isMiddle && control.matches("a"))) return;
    event.stopPropagation();
    // A list of choices opens only when asked for.
    if (control.matches("select")) return control.showPicker?.();
    // A checkbox of the design system takes a click of its own, not one of its label.
    const taker = control.control ?? control;
    // A field to write in takes the focus; the ones that are pressed take the click below.
    if (taker.matches("textarea, input:not([type=checkbox], [type=radio], [type=submit])"))
      return taker.focus();
    const { shiftKey, altKey } = event;
    const [ctrlKey, metaKey] = [event.ctrlKey || isMiddle, event.metaKey || isMiddle];
    const keys = { ctrlKey, metaKey, shiftKey, altKey };
    taker.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...keys }));
  };
  addEventListener(
    "pointerdown",
    (event) => {
      pressed = event;
      viewTransition.skipTransition();
    },
    first,
  );
  addEventListener("click", follow, first);
  addEventListener("auxclick", follow, first);
  viewTransition.finished.finally(() => {
    if (!pressed) listening.abort();
  });
});
