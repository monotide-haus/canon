import type { AsyncDuckDBConnection } from "@duckdb/duckdb-wasm";
import type { LoadedSnapshot } from "./snapshot";
import type { renderNav } from "./nav";
import type { SnapshotStatus } from "./status";
import {
  renderFreshnessBanner,
  renderErrorBanner,
  renderUnavailableBanner as renderUnavailable,
} from "./banner";

export interface BootDeps {
  renderNav: typeof renderNav;
  fetchSnapshotStatus: () => Promise<SnapshotStatus | null>;
  loadSnapshot: (baseUrl: string) => Promise<LoadedSnapshot>;
  renderTrustMatrix: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
  renderRoleMemory: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
  renderFlywheelFunnel: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
  renderReviewBurndown: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
  renderReviewRounds: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
  renderReviewTotals: (conn: AsyncDuckDBConnection, container: HTMLElement) => Promise<void>;
}

function panelBody(sectionId: string): HTMLElement {
  const el = document.querySelector<HTMLElement>(`#${sectionId} .panel-body`);
  if (!el) throw new Error(`missing panel container: #${sectionId} .panel-body`);
  return el;
}

export async function boot(deps: BootDeps): Promise<void> {
  // Snapshot base defaults to this app's own committed fixture
  // (fixtures/snapshot/, served at /snapshot/ — see vite.config.ts's
  // `publicDir`); `?snapshot=<url>` overrides it, e.g. when `canon
  // dashboard --snapshot <dir>` (task 6.1) serves a real snapshot at a
  // different path alongside the built app.
  const params = new URLSearchParams(window.location.search);
  const snapshotParam = params.get("snapshot");

  const banner = document.querySelector<HTMLElement>("#banner");
  if (!banner) throw new Error("missing #banner element");
  const nav = document.querySelector<HTMLElement>("#nav");
  if (nav) deps.renderNav(nav, "panels");

  // Under `canon dashboard` the server says whether the repo has a snapshot.
  // When it has none the page says why instead of showing panels, and never
  // falls back to the demo fixture; any other server has no status endpoint
  // and the page reads its own fixture as before.
  const status = await deps.fetchSnapshotStatus();
  if (status && !status.available) {
    renderUnavailable(banner, status.reason, status.fix);
    document.querySelector<HTMLElement>("#panels")?.remove();
    document.body.dataset.status = "no-snapshot";
    return;
  }
  const snapshotBaseUrl = snapshotParam ?? (status ? "/live-snapshot/" : "snapshot/");

  try {
    const { manifest, conn } = await deps.loadSnapshot(snapshotBaseUrl);
    renderFreshnessBanner(banner, manifest);

    // Sequential, not Promise.all: DuckDB-Wasm serializes commands over
    // one Worker message channel per connection, so overlapping queries
    // on the same AsyncDuckDBConnection are not a supported concurrency
    // pattern — six small SELECTs have no meaningful latency cost from
    // running one after another.
    await deps.renderTrustMatrix(conn, panelBody("panel-trust-matrix"));
    await deps.renderRoleMemory(conn, panelBody("panel-role-memory"));
    await deps.renderFlywheelFunnel(conn, panelBody("panel-flywheel-funnel"));
    await deps.renderReviewBurndown(conn, panelBody("panel-review-burndown"));
    await deps.renderReviewRounds(conn, panelBody("panel-review-rounds"));
    await deps.renderReviewTotals(conn, panelBody("panel-review-totals"));

    // Deterministic hook for the headless smoke test (test/smoke.test.ts)
    // to wait on instead of polling the DOM for table rows.
    document.body.dataset.status = "ready";
  } catch (error) {
    renderErrorBanner(banner, error);
    document.body.dataset.status = "error";
    throw error;
  }
}
