import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const script = readFileSync(new URL("../src/components/scheme-class.js", import.meta.url), "utf8");

// The script as the page runs it: after Starlight's own has set `data-theme`.
function page(dataTheme: "dark" | "light") {
  const classes = new Set<string>();
  const dataset: { theme: string } = { theme: dataTheme };
  let changed = () => {};
  const documentElement = {
    dataset,
    classList: {
      toggle: (name: string, on: boolean) => (on ? classes.add(name) : classes.delete(name)),
    },
  };
  class Observer {
    constructor(callback: () => void) {
      changed = callback;
    }
    observe() {}
  }
  new Function("document", "MutationObserver", script)({ documentElement }, Observer);
  return {
    dark: () => classes.has("dark"),
    switchTo(theme: "dark" | "light") {
      dataset.theme = theme;
      changed();
    },
  };
}

test("website.scheme.01: the theme's values follow Starlight's scheme from the first run", () => {
  expect(page("dark").dark()).toBe(true);
  expect(page("light").dark()).toBe(false);
});

test("website.scheme.01: a later switch moves the theme's values with it", () => {
  const reader = page("dark");
  reader.switchTo("light");
  expect(reader.dark()).toBe(false);
  reader.switchTo("dark");
  expect(reader.dark()).toBe(true);
});
