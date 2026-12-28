import "./dom";
import { cleanup, render } from "@testing-library/react";
import { afterEach, expect, test } from "bun:test";
import { createElement } from "react";
import { SnapshotBanner } from "../src/banner";
import { COLUMNS, REVIEW_ROUNDS } from "../src/panels/review-rounds";
import { renderTable, ROW_KEY, type Row } from "../src/render-table";

// report.dashboard.43 to .45: the commits and digests of the panels page are shown in eight digits, longer only where
// two shown in one place begin alike. The search of a long table (.42) is a browser's to prove: smoke.test.ts.

afterEach(cleanup);

/** The rows of the Review Rounds table, one a commit; `null` is a round that recorded none. */
function rounds(commits: readonly (string | null)[]): Row[] {
  return commits.map((reviewed_sha, at) => ({
    ...Object.fromEntries(COLUMNS.map((column) => [column.key, 0])),
    [ROW_KEY]: at,
    change_id: `change-${at}`,
    reviewed_sha,
  }));
}

function table(rows: Row[]) {
  return render(renderTable(REVIEW_ROUNDS, rows)).container;
}

/** The commit of each row the table draws: without a width, its columns are folded under the row's name. */
function commits(drawn: HTMLElement): (string | undefined)[] {
  return [...drawn.querySelectorAll("tbody tr [data-slot='data-table-secondary']")].map((folded) =>
    [...folded.children]
      .find((value) => value.textContent?.startsWith("Reviewed commit "))
      ?.textContent?.slice("Reviewed commit ".length),
  );
}

/** 40 hex digits no two of which begin alike. */
const sha = (at: number) => at.toString(16).padStart(8, "0").repeat(5);

test("report.dashboard.43 a round with no commit reads as before, and two commits that begin alike are longer", () => {
  const drawn = table(
    rounds([null, "abcdef01a" + "0".repeat(31), "abcdef01b" + "0".repeat(31), sha(7)]),
  );
  expect(commits(drawn)).toEqual(["-", "abcdef01a", "abcdef01b", "00000007"]);
});

/** The banner's values of a snapshot recorded at `source_git_sha` with `source_digest`, and the manifest it was given. */
function banner(source_git_sha: string, source_digest: string) {
  const manifest = {
    generated_at: "2026-07-11T00:00:00Z",
    source_git_sha,
    source_digest,
    tables: [],
  };
  const drawn = render(
    createElement(SnapshotBanner, { state: { status: "ready", manifest, rows: [] } }),
  ).container;
  const values = [...drawn.querySelectorAll("dd")].map((value) => value.textContent);
  cleanup();
  return { values, manifest };
}

test("report.dashboard.44 the banner shows the commit and the digest in eight digits and keeps the manifest whole", () => {
  const commit = "f438c610d9b4a71e0c53e2b8a19d7c46f0b3e185";
  const { values, manifest } = banner(commit, "811d889442b9");
  expect(values).toEqual(["2026-07-11T00:00:00Z", "f438c610", "811d8894"]);
  expect([manifest.source_git_sha, manifest.source_digest]).toEqual([commit, "811d889442b9"]);
});

test("report.dashboard.45 an unknown commit stands as it is, and two values that begin alike are longer", () => {
  expect(banner("unknown", "811d889442b9").values).toEqual([
    "2026-07-11T00:00:00Z",
    "unknown",
    "811d8894",
  ]);
  expect(banner("811d8894a0" + "0".repeat(30), "811d8894b042").values).toEqual([
    "2026-07-11T00:00:00Z",
    "811d8894a",
    "811d8894b",
  ]);
});
