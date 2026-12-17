import { afterEach, expect, test } from "bun:test";
import { boot } from "../src/boot";

// report.dashboard.04: when `canon dashboard` says the repo has no snapshot,
// the panels page shows why and the fix instead of panels, and loads nothing.

class FakeElement {
  className = "";
  textContent = "";
  style: Record<string, string> = {};
  dataset: Record<string, string> = {};
  children: FakeElement[] = [];
  constructor(
    readonly tag: string,
    private readonly removed: string[],
  ) {}
  replaceChildren(...nodes: FakeElement[]): void {
    this.children = nodes;
  }
  append(...nodes: FakeElement[]): void {
    this.children.push(...nodes);
  }
  remove(): void {
    this.removed.push(this.tag);
  }
  texts(): string[] {
    return this.children.map((c) => c.textContent);
  }
}

const status = {
  available: false,
  reason: "duckdb is not on PATH",
  fix: "install DuckDB (https://duckdb.org/docs/installation)",
};

const originalDocument = Object.getOwnPropertyDescriptor(globalThis, "document");
const originalWindow = Object.getOwnPropertyDescriptor(globalThis, "window");

function restoreGlobal(name: "document" | "window", desc: PropertyDescriptor | undefined): void {
  if (desc) {
    Object.defineProperty(globalThis, name, desc);
  } else {
    Reflect.deleteProperty(globalThis, name);
  }
}

afterEach(() => {
  restoreGlobal("document", originalDocument);
  restoreGlobal("window", originalWindow);
});

test("report.dashboard.04 the unavailable-snapshot page shows the reason and the fix and loads no panel", async () => {
  const removed: string[] = [];
  const loaded: string[] = [];
  const banner = new FakeElement("banner", removed);
  const panels = new FakeElement("panels", removed);
  const body = new FakeElement("body", removed);
  const selectors: Record<string, FakeElement> = { "#banner": banner, "#panels": panels };
  Object.assign(globalThis, {
    document: {
      createElement: (tag: string) => new FakeElement(tag, removed),
      querySelector: (selector: string) => selectors[selector] ?? null,
      body,
    },
    window: { location: { search: "" } },
  });

  const trackLoad = (name: string) => async () => {
    loaded.push(name);
  };

  await boot({
    renderNav: () => {},
    fetchSnapshotStatus: async () => status,
    loadSnapshot: async () => {
      loaded.push("snapshot");
      throw new Error("the snapshot must not be loaded");
    },
    renderTrustMatrix: trackLoad("trust-matrix"),
    renderRoleMemory: trackLoad("role-memory"),
    renderFlywheelFunnel: trackLoad("flywheel-funnel"),
    renderReviewBurndown: trackLoad("review-burndown"),
    renderReviewRounds: trackLoad("review-rounds"),
    renderReviewTotals: trackLoad("review-totals"),
  });

  expect(banner.className).toContain("banner-error");
  const shown = banner.texts();
  expect(shown).toContain("No snapshot to show.");
  expect(shown).toContain(status.reason);
  expect(shown).toContain(status.fix);
  expect(removed).toEqual(["panels"]);
  expect(body.dataset.status).toBe("no-snapshot");
  expect(loaded).toEqual([]);
});
