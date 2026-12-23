import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig, type Plugin } from "vite";

/** Holds a page's first frame until its script has drawn the header, so that going from one page to the other shows no
 * empty page. A browser without `blocking` draws the empty page first, as before. */
function drawnBeforeShown(): Plugin {
  return {
    name: "drawn-before-shown",
    transformIndexHtml: {
      order: "post",
      handler: (html) =>
        html.replace('<script type="module"', '<script type="module" blocking="render"'),
    },
  };
}

// packages/dashboard is a static, zero-network-after-load app (design.md
// D4): `publicDir: "fixtures"` serves the committed
// `fixtures/snapshot/{manifest.json,*.parquet}` at `/snapshot/*` verbatim
// in both `vite dev` and `vite build` (copied byte-for-byte into
// `dist/snapshot/`, never processed) — the same fixture the smoke test
// (test/smoke.test.ts) and local dev both load, no duplicate copy to
// drift out of sync. `assetsInlineLimit: 0` guarantees the `?url`-imported
// DuckDB-Wasm binary/worker assets (src/duckdb-bundles.ts) are always
// emitted as real hashed files under dist/assets/, never base64-inlined,
// so they stay separately cacheable and are unambiguously "shipped
// files", not embedded script text.
export default defineConfig({
  plugins: [tailwindcss(), drawnBeforeShown()],
  // rhei-ui ships its source, so its peers must resolve to the one copy this app has.
  resolve: {
    dedupe: [
      "lucide-react",
      "motion",
      "react",
      "react-aria",
      "react-aria-components",
      "react-dom",
      "react-resizable-panels",
      "react-stately",
    ],
  },
  publicDir: "fixtures",
  build: {
    target: "es2022",
    outDir: "dist",
    assetsInlineLimit: 0,
    // Two pages: the panels (index.html) and the briefs page (briefs.html),
    // which loads no DuckDB.
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL("index.html", import.meta.url)),
        briefs: fileURLToPath(new URL("briefs.html", import.meta.url)),
      },
    },
  },
});
