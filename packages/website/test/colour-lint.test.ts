import { afterEach, beforeEach, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { appendFileSync, cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const website = fileURLToPath(new URL("..", import.meta.url));
let copy: string;

beforeEach(() => {
  copy = mkdtempSync(join(tmpdir(), "canon-website-lint-"));
  for (const part of ["src", "astro.config.mjs", "design-waivers.json"]) {
    cpSync(join(website, part), join(copy, part), { recursive: true });
  }
});
afterEach(() => rmSync(copy, { recursive: true, force: true }));

// Each test lints the whole site in a new process, which takes longer than bun's 5 s default on a
// loaded machine.
const LINT_TIMEOUT_MS = 60_000;

function check() {
  const run = spawnSync(
    "node",
    [join(website, "../../scripts/design-lint.mjs"), copy, "src", "astro.config.mjs"],
    {
      encoding: "utf8",
    },
  );
  return { status: run.status, out: run.stdout };
}

test(
  "website.colour.01: the website's sources have no colour of their own",
  () => {
    const { status, out } = check();
    expect(out).toContain(" 0 colour findings,");
    expect(status).toBe(0);
    // Whatever else the lint found is printed, each as a warning; the last line counts them.
    const [summary, ...found] = out.trim().split("\n").reverse();
    for (const line of found) expect(line).toStartWith("warning ");
    expect(summary).toContain(`, ${found.length} warnings,`);
  },
  LINT_TIMEOUT_MS,
);

test(
  "website.colour.02: a new colour literal fails the check",
  () => {
    appendFileSync(join(copy, "src/styles/landing.css"), "\n.planted {\n  color: #ff0000;\n}\n");
    const { status, out } = check();
    expect(out).toMatch(/^error src\/styles\/landing\.css:\d+ global-roles-only /m);
    expect(status).toBe(1);
  },
  LINT_TIMEOUT_MS,
);

test(
  "website.colour.02: a dash only warns",
  () => {
    writeFileSync(join(copy, "src/planted.ts"), 'export const planted = "one — two";\n');
    const { status, out } = check();
    expect(out).toMatch(/^warning src\/planted\.ts:1 global-no-em-dash /m);
    expect(status).toBe(0);
  },
  LINT_TIMEOUT_MS,
);

test(
  "website.colour.02: an expired waiver only warns",
  () => {
    const file = join(copy, "design-waivers.json");
    writeFileSync(file, readFileSync(file, "utf8").replace(/\d{4}-\d{2}-\d{2}/, "2000-01-01"));
    const { status, out } = check();
    expect(out).toMatch(/^warning src\/styles\/starlight\.css global-component-token: /m);
    expect(out).toMatch(/^warning src\/styles\/starlight\.css:\d+ global-component-token /m);
    expect(status).toBe(0);
  },
  LINT_TIMEOUT_MS,
);
