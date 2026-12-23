import { PANELS } from "./panels";
import { ROW_KEY, type Row } from "./render-table";
import type { LoadedSnapshot, SnapshotManifest } from "./snapshot";
import type { SnapshotStatus } from "./status";

export interface BootDeps {
  fetchSnapshotStatus: () => Promise<SnapshotStatus | null>;
  loadSnapshot: (baseUrl: string) => Promise<LoadedSnapshot>;
}

/** What the panels page shows. `rows` holds each panel's result, in `PANELS` order. */
export type PageState =
  | { status: "loading" }
  | { status: "no-snapshot"; reason: string | null; fix: string | null }
  | { status: "error"; message: string }
  | { status: "ready"; manifest: SnapshotManifest; rows: Row[][] };

/** Loads the snapshot the address names and queries every panel. It never rejects: a failure is a state. */
export async function boot(deps: BootDeps, search: string): Promise<PageState> {
  // Snapshot base defaults to this app's own committed fixture
  // (fixtures/snapshot/, served at /snapshot/ — see vite.config.ts's
  // `publicDir`); `?snapshot=<url>` overrides it, e.g. when `canon
  // dashboard --snapshot <dir>` (task 6.1) serves a real snapshot at a
  // different path alongside the built app.
  const snapshotParam = new URLSearchParams(search).get("snapshot");

  // Under `canon dashboard` the server says whether the repo has a snapshot.
  // When it has none the page says why instead of showing panels, and never
  // falls back to the demo fixture; any other server has no status endpoint
  // and the page reads its own fixture as before.
  const status = await deps.fetchSnapshotStatus();
  if (status && !status.available) {
    return { status: "no-snapshot", reason: status.reason, fix: status.fix };
  }
  const snapshotBaseUrl = snapshotParam ?? (status ? "/live-snapshot/" : "snapshot/");

  try {
    const { manifest, conn } = await deps.loadSnapshot(snapshotBaseUrl);

    // Sequential, not Promise.all: DuckDB-Wasm serializes commands over
    // one Worker message channel per connection, so overlapping queries
    // on the same AsyncDuckDBConnection are not a supported concurrency
    // pattern — six small SELECTs have no meaningful latency cost from
    // running one after another.
    const rows: Row[][] = [];
    for (const panel of PANELS) {
      const result = await conn.query(panel.query);
      rows.push(
        result
          .toArray()
          .map((row, index) => Object.assign(row.toJSON() as Row, { [ROW_KEY]: index })),
      );
    }
    return { status: "ready", manifest, rows };
  } catch (error) {
    console.error(error);
    return { status: "error", message: error instanceof Error ? error.message : String(error) };
  }
}
