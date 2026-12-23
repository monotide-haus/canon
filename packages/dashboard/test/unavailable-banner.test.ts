import { expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { boot } from "../src/boot";
import { PanelsView } from "../src/panels-page";

// report.dashboard.04: when `canon dashboard` says the repo has no snapshot,
// the panels page shows why and the fix instead of panels, and loads nothing.

const status = {
  available: false,
  reason: "duckdb is not on PATH",
  fix: "install DuckDB (https://duckdb.org/docs/installation)",
};

test("report.dashboard.04 report.dashboard.22 the unavailable-snapshot page shows the reason and the fix and loads no panel", async () => {
  const loaded: string[] = [];
  const state = await boot(
    {
      fetchSnapshotStatus: async () => status,
      loadSnapshot: async (baseUrl) => {
        loaded.push(baseUrl);
        throw new Error("the snapshot must not be loaded");
      },
    },
    // The address the Briefs page's Panels link leads to: the status still decides.
    "?snapshot=/live-snapshot/",
  );
  const page = renderToStaticMarkup(createElement(PanelsView, { state }));

  expect(state.status).toBe("no-snapshot");
  expect(page).toContain('role="alert"');
  expect(page).toContain("No snapshot to show.");
  expect(page).toContain(status.reason);
  expect(page).toContain(status.fix);
  expect(page).not.toContain('id="panel-');
  expect(loaded).toEqual([]);
});
