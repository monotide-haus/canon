// The words and figures the server's pages draw from canon's reports. No state name of canon's reaches the page. The
// local dashboard's pages take their short numbers from here too.

import {
  attachedHref,
  fileHref,
  type Attached,
  type BriefRow,
  type BriefStatus,
  type ChangeView,
  type EvidenceRecord,
  type FindingRecord,
  type RecordItem,
  type ReviewRecord,
} from "./web-api";

/** A number as shown: the 8 hex characters of a digest, a commit or a record id (`…_<8 hex>`). */
export function short(id: string): string {
  const record = /_([0-9a-f]{8})$/.exec(id);
  if (record) return record[1]!;
  return id.replace(/^sha256:/, "").slice(0, 8);
}

const HEX = /^[0-9a-f]+$/i;

/** The digits at the start of `value` that `other` has too. */
function alike(value: string, other: string): number {
  let at = 0;
  while (at < value.length && value[at] === other[at]) at += 1;
  return at;
}

/**
 * The hex numbers of one place (a column, a list, a banner), each as `short` shows it, longer only where two different
 * ones begin alike, until they differ. A value that is no hex number stays as it is.
 */
export function shortAmong(place: readonly string[]): (value: string) => string {
  const numbers = [...new Set(place.filter((value) => HEX.test(value)))].sort();
  // The one that shares the longest beginning with a number stands next to it in order.
  const shown = new Map(
    numbers.map((value, at) => {
      const length = Math.max(
        8,
        1 + alike(value, numbers[at - 1] ?? ""),
        1 + alike(value, numbers[at + 1] ?? ""),
      );
      return [value, value.slice(0, length)];
    }),
  );
  return (value) => shown.get(value) ?? value;
}

export function day(at: string): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime())
    ? at
    : date.toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric" });
}

/** A moment a person comes back to: the day and the minute, in the reader's own zone. */
export function moment(at: string): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime())
    ? at
    : date.toLocaleString("en-US", {
        year: "numeric",
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
        hourCycle: "h23",
      });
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
  "approved",
  "unreadable",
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

/** "2 open findings, 1 marked Should fix": how many are open and how many of those are grave, under the badge's name. */
export function findingsText(open: number, blockers: number, fixes: number): string {
  return [
    count(open, "open finding"),
    blockers ? count(blockers, "blocker") : "",
    fixes ? `${fixes} marked ${SEVERITY_WORDS.should_fix}` : "",
  ]
    .filter(Boolean)
    .join(", ");
}

/** [`findingsText`] of the open findings `items`. */
export function openText(items: RecordItem<FindingRecord>[]): string {
  const of = (severity: string) => items.filter((item) => item.record.severity === severity).length;
  return findingsText(items.length, of("blocker"), of("should_fix"));
}

/** How an answer or a result reads: the mark beside its word, so that it is not told by colour alone. */
export type Outcome = "good" | "bad" | "open";

/** What a review says, in words: what it was of, and its answer. */
export function reviewText(review: ReviewRecord): {
  subject: string;
  answer: string;
  outcome: Outcome;
} {
  if (review.plan) {
    const approves = review.plan.verdict === "approve";
    return {
      subject: `Brief review, round ${review.plan.round}`,
      answer: approves ? "Approved" : "Changes asked",
      outcome: approves ? "good" : "bad",
    };
  }
  const signed = review.outcome === undefined || review.outcome === "signed";
  return {
    subject: review.scenario_id ?? "Whole brief",
    answer: signed ? "Signed off" : "Not concluded",
    outcome: signed ? "good" : "open",
  };
}

export function evidenceResult(evidence: EvidenceRecord): { word: string; outcome: Outcome } {
  const verdict = evidence.verification ?? evidence.validation ?? evidence.verdict;
  if (verdict === "faithful") return { word: "Passed", outcome: "good" };
  if (verdict === "divergent") return { word: "Failed", outcome: "bad" };
  return { word: "Not applicable", outcome: "open" };
}

export const FRESHNESS_WORDS = {
  current: "Up to date",
  stale: "Out of date",
  unknown: "Not checked",
} as const;

/** "3 results up to date, 1 result out of date". */
export function evidenceSummary(items: RecordItem<EvidenceRecord>[]): string {
  return (["current", "stale", "unknown"] as const)
    .map((freshness) => {
      const n = items.filter((item) => (item.freshness ?? "unknown") === freshness).length;
      return n === 0 ? "" : `${count(n, "result")} ${FRESHNESS_WORDS[freshness].toLowerCase()}`;
    })
    .filter(Boolean)
    .join(", ");
}

export interface Held {
  why: string;
  /** Reading the page again may clear it. */
  reload?: boolean;
}

/** Why the brief on the page, not yet approved, cannot be approved now. */
export function approvalHeld(change: ChangeView): Held | undefined {
  if (change.status === "deferred" || change.status === "dropped")
    return { why: "This brief is closed." };
  if (!change.complete || change.brief.state !== "present" || !change.brief.approvalDigest)
    return { why: "Part of this brief cannot be read.", reload: true };
  if (change.brief.blockers.length > 0)
    return {
      why: `${count(change.brief.blockers.length, "problem")} in the brief must be fixed first.`,
    };
  return undefined;
}

/** A link leads out only to a web address. */
export function webAddress(url: string): string | undefined {
  return /^https?:\/\//i.test(url) ? url : undefined;
}

/** A picture or a video the page shows in place. */
export interface Medium {
  kind: "picture" | "video";
  name: string;
  href: string;
  /** What it belongs to, or its size. */
  note?: string;
}

/** What the server sends as a picture or a video (`attached` in crates/canon-server/src/web.rs), by the name's ending. */
export function mediumKind(name: string): Medium["kind"] | undefined {
  const ending = /\.([a-z0-9]+)$/i.exec(name)?.[1]?.toLowerCase() ?? "";
  if (["png", "jpg", "jpeg", "gif", "webp", "avif"].includes(ending)) return "picture";
  if (["mp4", "m4v", "webm", "mov"].includes(ending)) return "video";
  return undefined;
}

/** The pictures and videos that records name, each file once, the newest record first. */
function named(
  repository: string,
  records: { at: string; note?: string; files?: Attached[] }[],
): Medium[] {
  const found = new Map<string, Medium>();
  for (const { note, files } of [...records].sort((a, b) => b.at.localeCompare(a.at)))
    for (const { path, sha256 } of files ?? []) {
      const name = path.split("/").at(-1) ?? path;
      const kind = mediumKind(name);
      if (kind && !found.has(sha256))
        found.set(sha256, { kind, name, href: attachedHref(repository, sha256, name), note });
    }
  return [...found.values()];
}

export const evidenceMedia = (repository: string, change: ChangeView): Medium[] =>
  named(
    repository,
    change.evidence.items.map(({ record }) => ({
      at: record.at,
      note: record.scenario_id,
      files: record.attachments,
    })),
  );

export const reviewMedia = (repository: string, change: ChangeView): Medium[] =>
  named(
    repository,
    change.reviews.items.map(({ record }) => ({
      at: record.at,
      note: record.scenario_id ?? `by ${record.reviewer}`,
      files: record.artifacts,
    })),
  );

export const fileMedia = (repository: string, change: ChangeView): Medium[] =>
  change.files.items.flatMap((file) => {
    const kind = file.state === "present" ? mediumKind(file.name) : undefined;
    return kind
      ? [
          {
            kind,
            name: file.name,
            href: fileHref(repository, change.change, file.id),
            note: sizeText(file.bytes),
          },
        ]
      : [];
  });

/** "2 pictures, 1 video". */
export function mediaText(media: Medium[]): string {
  const of = (kind: Medium["kind"]) => media.filter((medium) => medium.kind === kind).length;
  const [pictures, videos] = [of("picture"), of("video")];
  return [pictures ? count(pictures, "picture") : "", videos ? count(videos, "video") : ""]
    .filter(Boolean)
    .join(", ");
}

export function sizeText(bytes: number | undefined): string {
  if (bytes === undefined) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
