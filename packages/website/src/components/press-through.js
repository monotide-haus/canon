// While two pages cross, a press lands on the browser's picture of them and not on the page. No press
// waits for a motion: it ends the crossing and goes on to what stands under it. Written into each
// page's head, so that it listens before the page is first drawn.
addEventListener("pagereveal", ({ viewTransition }) => {
  if (!viewTransition) return;
  const listening = new AbortController();
  // Ahead of the page's own listeners: they must not take the lost click for a press outside.
  const first = { capture: true, signal: listening.signal };
  let pressed = false;
  addEventListener(
    "pointerdown",
    () => {
      pressed = true;
      viewTransition.skipTransition();
    },
    first,
  );
  addEventListener(
    "click",
    (event) => {
      listening.abort();
      if (event.target !== document.documentElement) return;
      const control = document
        .elementFromPoint(event.clientX, event.clientY)
        ?.closest("a, button, label, summary, select");
      if (!control) return;
      event.stopPropagation();
      // A list of choices opens only when asked for. A held key stays held: Ctrl still opens a new tab.
      if (control.matches("select")) control.showPicker?.();
      else control.dispatchEvent(new MouseEvent("click", event));
    },
    first,
  );
  viewTransition.finished.finally(() => {
    if (!pressed) listening.abort();
  });
});
