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
    constructor(private callback: () => void) {}
    // Only a watch of `data-theme` on the root hears of a switch.
    observe(target: unknown, { attributeFilter }: { attributeFilter: string[] }) {
      if (target === documentElement && attributeFilter.includes("data-theme")) {
        changed = this.callback;
      }
    }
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

// The built site, so `bun run build` first.
test("website.scheme.01: a built docs page sets the class in its head, after Starlight has named the scheme", () => {
  const html = readFileSync(new URL("../dist/cli/index.html", import.meta.url), "utf8");
  const head = html.slice(0, html.indexOf("</head>"));
  const scripts = [...head.matchAll(/<script([^>]*)>([\s\S]*?)<\/script>/gi)];
  const starlight = scripts.findIndex((found) =>
    found[2]!.includes("document.documentElement.dataset.theme ="),
  );
  const ours = scripts.findIndex((found) => found[2]!.includes('classList.toggle("dark"'));
  expect(starlight).toBeGreaterThanOrEqual(0);
  expect(ours).toBeGreaterThan(starlight);
  // Neither is deferred or loaded: both run before anything is painted.
  for (const at of [starlight, ours]) {
    expect(scripts[at]![1]).not.toMatch(/\b(?:async|defer|src|type)\b/);
  }
});
