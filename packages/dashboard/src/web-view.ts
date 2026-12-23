// The words and figures the server's pages draw from canon's reports. No state name of canon's reaches the page.

import type {
  BriefRow,
  BriefStatus,
  ChangeView,
  EvidenceRecord,
  FindingRecord,
  RecordItem,
  ReviewRecord,
} from "./web-api";

/** A number as shown: the 8 hex characters of a digest, a commit or a record id (`…_<8 hex>`). */
export function short(id: string): string {
  const record = /_([0-9a-f]{8})$/.exec(id);
  if (record) return record[1]!;
  return id.replace(/^sha256:/, "").slice(0, 8);
}

export function day(at: string): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime())
    ? at
    : date.toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric" });
}

/**
 * The line canon itself writes into a brief when it records an approval, `Approved: …`, as
 * `canon_ingest::contract::approval_line` finds it: the last one that ends in a digest, else one that ends the brief.
 */
export function approvalLine(body: string): string | undefined {
  const lines = body
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  const approved = (line: string) => line.startsWith("Approved:");
  const bound = lines.findLast(
    (line) => approved(line) && /\(brief sha256:[0-9a-f]{64}\)$/.test(line),
  );
  const last = lines.at(-1);
  return bound ?? (last && approved(last) ? last : undefined);
}

export const STATUS_WORDS: Record<BriefStatus, string> = {
  waiting: "Waiting for approval",
  edited: "Changed since approval",
  approved: "Approved",
  deferred: "Deferred",
  dropped: "Dropped",
  unreadable: "Cannot be read",
};

const STATUS_ORDER: BriefStatus[] = [
  "waiting",
  "edited",
  "unreadable",
  "approved",
  "deferred",
  "dropped",
];

/** What waits for an answer first, then by name. */
export function listed(rows: BriefRow[]): BriefRow[] {
  return [...rows].sort(
    (a, b) =>
      STATUS_ORDER.indexOf(a.status) - STATUS_ORDER.indexOf(b.status) ||
      a.change.localeCompare(b.change),
  );
}

export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** The findings still open, the gravest first. */
export function openFindings(items: RecordItem<FindingRecord>[]): RecordItem<FindingRecord>[] {
  const rank = (severity: string) => ["blocker", "should_fix", "note"].indexOf(severity);
  return items
    .filter((item) => item.record.disposition === "open")
    .sort((a, b) => rank(a.record.severity) - rank(b.record.severity));
}

export const SEVERITY_WORDS: Record<string, string> = {
  blocker: "Blocker",
  should_fix: "Should fix",
  note: "Note",
};

/** What a review says, in words: what it was of, and its answer. */
export function reviewText(review: ReviewRecord): { subject: string; answer: string } {
  if (review.plan)
    return {
      subject: `Brief review, round ${review.plan.round}`,
      answer: review.plan.verdict === "approve" ? "Approved" : "Changes asked",
    };
  const answer =
    review.outcome === undefined || review.outcome === "signed" ? "Signed off" : "Not concluded";
  return { subject: review.scenario_id ?? "Whole change", answer };
}

export function evidenceResult(evidence: EvidenceRecord): string {
  const verdict = evidence.verification ?? evidence.validation ?? evidence.verdict;
  if (verdict === "faithful") return "Passed";
  if (verdict === "divergent") return "Failed";
  return "Not applicable";
}

export const FRESHNESS_WORDS = {
  current: "Up to date",
  stale: "Out of date",
  unknown: "Not checked",
} as const;

/** "3 up to date, 1 out of date", or that there is none. */
export function evidenceSummary(items: RecordItem<EvidenceRecord>[]): string {
  if (items.length === 0) return "No evidence yet";
  const counts = (["current", "stale", "unknown"] as const)
    .map((freshness) => {
      const n = items.filter((item) => (item.freshness ?? "unknown") === freshness).length;
      return n === 0 ? "" : `${n} ${FRESHNESS_WORDS[freshness].toLowerCase()}`;
    })
    .filter(Boolean);
  return counts.join(", ");
}

/** Why the brief on the page, not yet approved, cannot be approved now; empty when it can. */
export function approvalHeld(change: ChangeView): string {
  if (change.status === "deferred" || change.status === "dropped") return "This change is closed.";
  if (!change.complete || change.brief.state !== "present" || !change.brief.approvalDigest)
    return "Part of this change cannot be read. Reload in a moment.";
  if (change.brief.blockers.length > 0)
    return `${count(change.brief.blockers.length, "problem")} in the brief must be fixed first.`;
  return "";
}

/** A link leads out only to a web address. */
export function webAddress(url: string): string | undefined {
  return /^https?:\/\//i.test(url) ? url : undefined;
}

export function sizeText(bytes: number | undefined): string {
  if (bytes === undefined) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
