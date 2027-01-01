// The design gate of a package on rhei-ui: `rhei lint` over its sources. By
// default the two colour rules fail it and every other finding (and stale
// waivers) prints as a warning; with `--strict`, every finding and stale waiver
// fails it. Run it from the package, whose own rhei-ui does the lint and whose
// `design-waivers.json`, if any, applies.
//
//   node ../../scripts/design-lint.mjs [--strict] <dir> <path>...
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const COLOUR_RULES = new Set(["color-oklch", "global-roles-only"]);
const WAIVERS = "design-waivers.json";
const rawArgs = process.argv.slice(2);
const strict = rawArgs.includes("--strict");
const [dir, ...paths] = rawArgs.filter((arg) => arg !== "--strict");
if (!dir || paths.length === 0) {
  console.error("usage: node design-lint.mjs [--strict] <dir> <path>...");
  process.exit(2);
}
const root = resolve(dir);
// The package exports no CLI entry; it is found from a theme it does export.
const theme = createRequire(join(process.cwd(), "package.json")).resolve(
  "@rhodeve/rhei-ui/themes/tide.css",
);
const rhei = join(theme, "../../../../scripts/rhei.mjs");
const waivers = existsSync(join(root, WAIVERS)) ? ["--waivers", WAIVERS] : [];

const run = spawnSync(process.execPath, [rhei, "lint", ...paths, ...waivers, "--json"], {
  cwd: root,
  encoding: "utf8",
  maxBuffer: 16 * 1024 * 1024,
});
// 0 is clean and 1 is findings; anything else means the lint did not run.
if (run.status !== 0 && run.status !== 1) {
  console.error(run.stderr || run.error?.message || `rhei lint stopped by ${run.signal}`);
  process.exit(2);
}

const { files, failures, waived = [], staleWaivers = [] } = JSON.parse(run.stdout);
let colour = 0;
for (const { file, line, rule, message } of failures) {
  const isColour = COLOUR_RULES.has(rule);
  if (isColour) colour += 1;
  const blocks = strict || isColour;
  const oneLine = String(message).replace(/\s*\n\s*/g, " ");
  console.log(`${blocks ? "error" : "warning"} ${file}:${line} ${rule} ${oneLine}`);
}
for (const { rule, file, expires } of staleWaivers) {
  console.log(
    `${strict ? "error" : "warning"} ${file} ${rule}: the waiver until ${expires} has expired or holds nothing`,
  );
}
const warnings = failures.length - colour + staleWaivers.length;
console.log(
  `${files} files: ${colour} colour findings, ${warnings} warnings, ${waived.length} waived`,
);
process.exitCode = colour > 0 || (strict && warnings > 0) ? 1 : 0;
