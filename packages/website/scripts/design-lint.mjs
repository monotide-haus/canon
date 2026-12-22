// The website's colour gate: `rhei lint` over its sources. The two colour rules
// fail it; every other finding, and a waiver that has expired or holds nothing,
// is printed as a warning.
//
//   node scripts/design-lint.mjs [package-dir]
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const COLOUR_RULES = new Set(["color-oklch", "global-roles-only"]);
const root = resolve(process.argv[2] ?? fileURLToPath(new URL("..", import.meta.url)));
// The package exports no CLI entry; it is found from a theme it does export.
const rhei = fileURLToPath(
  new URL("../../../scripts/rhei.mjs", import.meta.resolve("@rhodeve/rhei-ui/themes/tide.css")),
);

const run = spawnSync(
  process.execPath,
  [rhei, "lint", "src", "astro.config.mjs", "--waivers", "design-waivers.json", "--json"],
  { cwd: root, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 },
);
// 0 is clean and 1 is findings; anything else means the lint did not run.
if (run.status !== 0 && run.status !== 1) {
  console.error(run.stderr || run.error?.message || `rhei lint stopped by ${run.signal}`);
  process.exit(2);
}

const { files, failures, waived, staleWaivers } = JSON.parse(run.stdout);
let colour = 0;
for (const { file, line, rule, message } of failures) {
  const blocks = COLOUR_RULES.has(rule);
  if (blocks) colour += 1;
  console.log(`${blocks ? "error" : "warning"} ${file}:${line} ${rule} ${message}`);
}
for (const { rule, file, expires } of staleWaivers) {
  console.log(`warning ${file} ${rule}: the waiver until ${expires} has expired or holds nothing`);
}
const warnings = failures.length - colour + staleWaivers.length;
console.log(
  `${files} files: ${colour} colour findings, ${warnings} warnings, ${waived.length} waived`,
);
process.exitCode = colour > 0 ? 1 : 0;
