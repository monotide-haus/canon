import { beforeAll, describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const website = fileURLToPath(new URL("..", import.meta.url));
const stylesheet = readFileSync(join(website, "src/styles/motion.css"), "utf8").replace(
  /\/\*[\s\S]*?\*\//g,
  "",
);
const script = readFileSync(join(website, "src/components/docs-motion.js"), "utf8");

// The design system exports no entry for its motion values: they are found beside a theme it does
// export, so their path is known only when this runs.
const theme = Bun.resolveSync("@rhodeve/rhei-ui/themes/tide.css", website);
const { MOTION_MS, MOTION_EASE } = (await import(join(theme, "../../../lib/motion.ts"))) as {
  MOTION_MS: Record<"enter" | "exit" | "move" | "fade", number>;
  MOTION_EASE: Record<"enter" | "exit" | "move", readonly number[]>;
};
const allowed = [
  ...(["enter", "exit", "move"] as const).map(
    (name) => `${MOTION_MS[name]} cubic-bezier(${MOTION_EASE[name].join(", ")})`,
  ),
  `${MOTION_MS.fade} ease-out`,
].sort();

test("website.motion.01: the website's motion writes the design system's times and curves", () => {
  const styled = [...stylesheet.matchAll(/(\d+)ms\s+(cubic-bezier\([^)]*\)|ease[\w-]*|linear)/g)];
  const scripted = [...script.matchAll(/duration: (\d+), easing: "([^"]+)"/g)];
  // A view transition names its time and its curve in two declarations.
  const paged = stylesheet.match(
    /animation-duration: (\d+)ms;\s*animation-timing-function: ([^;]+);/,
  );
  expect(paged).not.toBeNull();
  for (const written of [styled, [...scripted, paged!]]) {
    const pairs = new Set(written.map(([, ms, curve]) => `${ms} ${curve}`));
    expect([...pairs].sort()).toEqual(allowed);
  }
  // A time with no curve of its own (a discrete property's) is still one of the system's.
  const times = [...stylesheet.matchAll(/(\d+)ms\b/g)].map(([, ms]) => Number(ms));
  expect(times.filter((ms) => !Object.values(MOTION_MS).includes(ms))).toEqual([]);
});

// Every `@supports` block, braces matched.
function unsupported(css: string) {
  let rest = css;
  for (let at = rest.indexOf("@supports"); at >= 0; at = rest.indexOf("@supports")) {
    let depth = 0;
    let end = rest.indexOf("{", at);
    for (; end < rest.length; end++) {
      if (rest[end] === "{") depth++;
      else if (rest[end] === "}" && --depth === 0) break;
    }
    rest = rest.slice(0, at) + rest.slice(end + 1);
  }
  return rest;
}

test("website.motion.02: a browser without the features is given nothing that could leave a thing hidden or held", () => {
  const rest = unsupported(stylesheet);
  expect(rest).toContain("::view-transition-old");
  for (const needsSupport of [
    "allow-discrete",
    "interactivity",
    "::details-content",
    "interpolate-size",
  ]) {
    expect(rest).not.toContain(needsSupport);
  }
});

describe("the built site", () => {
  const dist = join(website, "dist");

  // Built here, so the pages read are the sources'. A loaded machine takes minutes over it.
  beforeAll(() => {
    const build = spawnSync("bun", ["run", "build"], {
      cwd: website,
      encoding: "utf8",
      // `bun test` sets NODE_ENV=test, under which the build leaves the search out.
      env: { ...process.env, NODE_ENV: "production" },
    });
    if (build.status !== 0) throw new Error(build.stdout + build.stderr);
  }, 600_000);

  const html = (path: string) => readFileSync(join(dist, path, "index.html"), "utf8");
  // A page's styles: the sheets it links and the ones written into it.
  const css = (page: string) =>
    [
      ...[...page.matchAll(/<link rel="stylesheet" href="\/([^"]+)"/g)].map(([, href]) =>
        readFileSync(join(dist, href), "utf8"),
      ),
      ...[...page.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map(([, text]) => text),
    ].join("\n");

  const docs = ["getting-started", "concepts/trust-spine", "ko/getting-started"];
  const landing = ["", "ko"];

  test("website.motion.03: every docs and landing page asks in its own head for a transition to the next", () => {
    // In the page itself: a browser does not always read a linked sheet's rule in time.
    for (const path of [...docs, ...landing]) {
      const page = html(path);
      const head = page.split("</head>")[0];
      expect(head).toMatch(
        /<style>\s*@view-transition\s*\{\s*navigation:\s*auto;?\s*\}\s*<\/style>/,
      );
      // And is not drawn before the element it names is read.
      const awaited = head.match(/<link rel="expect" href="#([^"]+)" blocking="render"/)![1];
      expect(page).toContain(`id="${awaited}"`);
    }
  });

  test("website.motion.04: the docs' header, sidebar and menu button are named, each name on one element", () => {
    for (const path of docs) {
      const page = html(path);
      const styles = css(page);
      for (const name of ["docs-header", "docs-sidebar", "docs-menu"]) {
        expect(styles.split(`view-transition-name:${name}`).length - 1).toBe(1);
      }
      expect(page.match(/<header class="header/g)).toHaveLength(1);
      expect(page.match(/id="starlight__sidebar"/g)).toHaveLength(1);
      expect(page.match(/<button [^>]*class="sl-menu-button/g)).toHaveLength(1);
    }
    for (const path of landing) {
      expect(html(path)).not.toMatch(/class="page |id="starlight__sidebar"|sl-menu-button/);
    }
  });

  const copy = [
    { path: "", word: "Copy", done: "Copied", name: "Copy the install command" },
    { path: "ko", word: "복사", done: "복사됨", name: "설치 명령 복사" },
  ];

  test("website.motion.05: the copy button holds both words from the start and keeps its name", () => {
    for (const { path, word, done, name } of copy) {
      const button = html(path).match(/<button [^>]*class="cmd-copy"[\s\S]*?<\/button>/)![0];
      expect(button).toContain(`aria-label="${name}"`);
      const words = button.replace(/<[^>]*>/g, "|").split("|");
      expect(words.map((part) => part.trim()).filter(Boolean)).toEqual([word, done]);
    }
  });

  // The page's own script, run against a button whose clipboard answers or refuses.
  async function pressCopy(refused: boolean) {
    const source = [...html("").matchAll(/<script type="module">([\s\S]*?)<\/script>/g)]
      .map(([, text]) => text)
      .find((text) => text.includes("data-copy"))!;
    const classes = new Set<string>();
    const status = { textContent: "" };
    let press = async () => {};
    const button = {
      dataset: { copy: "install", copied: "Copied" },
      classList: {
        add: (name: string) => classes.add(name),
        remove: (name: string) => classes.delete(name),
      },
      closest: () => ({ nextElementSibling: status }),
      addEventListener: (_: string, listener: () => Promise<void>) => (press = listener),
    };
    const clipboard = {
      writeText: () => (refused ? Promise.reject(new Error("refused")) : Promise.resolve()),
    };
    new Function("document", "navigator", "window", "clearTimeout", source)(
      { querySelectorAll: () => [button] },
      { clipboard },
      { setTimeout: () => 0 },
      () => {},
    );
    await press();
    return { copied: classes.has("is-copied"), status: status.textContent };
  }

  test("website.motion.06: a copy that works shows the second word and says so", async () => {
    expect(await pressCopy(false)).toEqual({ copied: true, status: "Copied" });
  });

  test("website.motion.07: a refused clipboard changes nothing", async () => {
    expect(await pressCopy(true)).toEqual({ copied: false, status: "" });
  });

  // The page's own script, run against a press made while the pages cross.
  function crossing(path: string) {
    const source = [...html(path).matchAll(/<script>([\s\S]*?)<\/script>/g)]
      .map(([, text]) => text)
      .find((text) => text.includes("skipTransition"))!;
    const listeners: Record<string, (event: object) => void> = {};
    const done: string[] = [];
    const root = {};
    const control = {
      matches: () => false,
      dispatchEvent: ({ type, ctrlKey }: { type: string; ctrlKey: boolean }) =>
        done.push(ctrlKey ? `Ctrl+${type}` : type),
    };
    class MouseEvent {
      constructor(type: string, init: object) {
        Object.assign(this, init, { type });
      }
    }
    new Function("addEventListener", "document", "MouseEvent", source)(
      (type: string, listener: (event: object) => void) => (listeners[type] = listener),
      { documentElement: root, elementFromPoint: () => ({ closest: () => control }) },
      MouseEvent,
    );
    listeners.pagereveal({
      viewTransition: {
        skipTransition: () => done.push("skip"),
        finished: new Promise(() => {}),
      },
    });
    const press = (target: object, ctrlKey = false) => {
      listeners.pointerdown({});
      listeners.click({ button: 0, target, ctrlKey, stopPropagation: () => done.push("stop") });
    };
    return { root, done, press };
  }

  test("website.motion.08: a press made while two pages cross ends the crossing and reaches its control", () => {
    for (const path of [...docs, ...landing]) {
      for (const ctrlKey of [false, true]) {
        const { root, done, press } = crossing(path);
        press(root, ctrlKey);
        expect(done).toEqual(["skip", "stop", ctrlKey ? "Ctrl+click" : "click"]);
      }
    }
  });

  test("website.motion.09: a press that reached the page itself is not made a second time", () => {
    const { done, press } = crossing("");
    press({});
    expect(done).toEqual(["skip"]);
  });
});
