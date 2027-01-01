import { afterEach, beforeEach, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import {
  appendFileSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const dashboard = fileURLToPath(new URL("..", import.meta.url));
let copy: string;

beforeEach(() => {
  copy = mkdtempSync(join(tmpdir(), "canon-dashboard-design-"));
  for (const part of ["src", "index.html", "briefs.html", "web.html"]) {
    cpSync(join(dashboard, part), join(copy, part), { recursive: true });
  }
});
afterEach(() => rmSync(copy, { recursive: true, force: true }));

// Each of these starts another process over the whole package, which takes longer than bun's 5 s default on a
// loaded machine.
const PROCESS_TIMEOUT_MS = 60_000;

function run(command: string, args: string[]) {
  const result = spawnSync(command, args, { cwd: dashboard, encoding: "utf8" });
  return { status: result.status, out: result.stdout + result.stderr };
}

/** `scripts/design-lint.mjs` over the copy (default or `--strict`). */
function lintCopy(strict = false) {
  return run("node", [
    join(dashboard, "../../scripts/design-lint.mjs"),
    ...(strict ? ["--strict"] : []),
    copy,
    "src",
    "index.html",
    "briefs.html",
    "web.html",
  ]);
}

/** The font files under a build's folder. */
function fontFiles(folder: string): string[] {
  return readdirSync(folder, { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(?:woff2?|ttf|otf)$/i.test(file))
    .sort();
}

test(
  "report.dashboard.24 the dashboard's sources have no colour of their own",
  () => {
    const { status, out } = run("bun", ["run", "check"]);
    expect(out).toContain(" 0 colour findings, 0 warnings, 0 waived");
    expect(status).toBe(0);
  },
  PROCESS_TIMEOUT_MS,
);

test(
  "report.dashboard.24 a new colour literal fails the check with its file, line and rule",
  () => {
    appendFileSync(join(copy, "src/style.css"), "\n.planted {\n  color: #ff0000;\n}\n");
    const { status, out } = lintCopy(true);
    expect(out).toMatch(/^error src\/style\.css:\d+ global-roles-only /m);
    expect(status).toBe(1);
  },
  PROCESS_TIMEOUT_MS,
);

test(
  "report.dashboard.24 a dash only warns",
  () => {
    writeFileSync(join(copy, "src/planted.ts"), 'export const planted = "one — two";\n');
    const { status, out } = lintCopy(false);
    expect(out).toMatch(/^warning src\/planted\.ts:1 global-no-em-dash /m);
    expect(status).toBe(0);
  },
  PROCESS_TIMEOUT_MS,
);

test(
  "report.dashboard.24 a dash fails under --strict",
  () => {
    writeFileSync(join(copy, "src/planted.ts"), 'export const planted = "one — two";\n');
    const { status, out } = lintCopy(true);
    expect(out).toMatch(/^error src\/planted\.ts:1 global-no-em-dash /m);
    expect(status).toBe(1);
  },
  PROCESS_TIMEOUT_MS,
);

test(
  "report.dashboard.17 the stylesheet's list of rhei-ui files is current",
  () => {
    const { status, out } = run("bun", ["run", "sources", "--check"]);
    expect({ status, out }).toMatchObject({ status: 0 });
  },
  PROCESS_TIMEOUT_MS,
);

test("report.dashboard.18 the build output holds no font file, and a planted one fails the check", () => {
  expect(fontFiles(join(dashboard, "dist"))).toEqual([]);
  expect(fontFiles(join(dashboard, "dist-web"))).toEqual([]);

  mkdirSync(join(copy, "dist/assets"), { recursive: true });
  const planted = ["a.otf", "a.ttf", "a.woff", "a.woff2"].map((name) => join("assets", name));
  for (const file of planted) writeFileSync(join(copy, "dist", file), "");
  expect(fontFiles(join(copy, "dist"))).toEqual(planted);
});
