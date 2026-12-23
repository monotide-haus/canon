// The briefs page's view of `GET /api/briefs` (crates/canon-cli/src/
// dashboard_briefs.rs): the server parses each brief with `canon brief
// check`'s own parser, so this file only reads the result into what the page
// (briefs-page.tsx and its parts) draws.

export interface Finding {
  /** `blocker` or `advisory`; any other string a later canon names is read as the cautious one, a finding that is not an advisory (atip/1 15.6). */
  severity: string;
  rule: string;
  line: number;
  message: string;
  hint: string;
  section: string | null;
  /** A blocker that stops the approval (coverage rules gate shipping, not approval). */
  blocksApproval: boolean;
}

export interface FlowStep {
  id: string;
  text: string;
  line: number;
}

export interface Section {
  key: string;
  role: string;
  heading: string | null;
  line: number;
  body: string[];
  steps: FlowStep[];
}

export interface Brief {
  changeId: string;
  subjects: string[];
  brief: string;
  text: string;
  sha256: string;
  language: string;
  languageSource?: string;
  languageNote?: string | null;
  changedSinceApproval: boolean;
  /** The relay of the approval this brief was edited after, when an agent recorded it. */
  previousRelay?: { role: string; actor: string; tool: string };
  legacy: boolean;
  sections: Section[];
  findings: Finding[];
  counts: { blockers: number; advisories: number };
  approvable: boolean;
}

/** An approved brief whose approval an agent recorded for the human (0.32). */
export interface RelayedBrief {
  changeId: string;
  brief: string;
  approval: string;
  relay: { role: string; actor: string; tool: string };
}

/** An approved brief whose approval was given under the policy's delegation (0.46): not the human's answer, and not a relay of it. */
export interface DelegatedBrief {
  changeId: string;
  brief: string;
  approval: string;
  delegation: {
    approver: string;
    role: string;
    actor: string;
    policyDigest: string;
    /** Absent when the approval rests on the approver's own reading (0.61.3). */
    reviewId?: string;
  };
}

export const EMPTY_MESSAGE = "No brief awaits approval";

/** A run of brief text: as it is, or marked bold or code. */
export type Inline = string | { mark: "strong" | "code"; text: string };

/** `code`, **bold** and the ==key sentence== marks; everything else is text. */
export function inline(text: string): Inline[] {
  const out: Inline[] = [];
  const parts = text.split(/(`[^`]+`|\*\*[^*]+\*\*|==)/);
  for (const part of parts) {
    if (part === "" || part === "==") continue;
    if (part.length > 4 && part.startsWith("**") && part.endsWith("**"))
      out.push({ mark: "strong", text: part.slice(2, -2) });
    else if (part.length > 2 && part.startsWith("`") && part.endsWith("`"))
      out.push({ mark: "code", text: part.slice(1, -1) });
    else out.push(part);
  }
  return out;
}

const LIST_ITEM = /^\s*(?:([-*])|(\d+)[.)])\s+(.*)$/;

/** One block of a brief section's body. */
export type Block =
  | { kind: "paragraph"; text: Inline[] }
  | { kind: "heading"; text: Inline[] }
  | { kind: "list"; ordered: boolean; items: Inline[][] };

/** Paragraphs, bulleted and numbered lists, and `###` sub-headings: the
 * subset of markdown a brief uses. Anything else is a paragraph of text. */
export function parseBody(lines: string[]): Block[] {
  const out: Block[] = [];
  let paragraph: string[] = [];
  let list: Extract<Block, { kind: "list" }> | null = null;
  const flushParagraph = () => {
    if (paragraph.length) out.push({ kind: "paragraph", text: inline(paragraph.join(" ")) });
    paragraph = [];
  };
  const flushList = () => {
    if (list) out.push(list);
    list = null;
  };
  for (const line of lines) {
    if (line.trim() === "") {
      flushParagraph();
      flushList();
      continue;
    }
    const heading = /^\s*#{3,6}\s+(.*)$/.exec(line);
    if (heading) {
      flushParagraph();
      flushList();
      out.push({ kind: "heading", text: inline(heading[1]!) });
      continue;
    }
    const item = LIST_ITEM.exec(line);
    if (item) {
      flushParagraph();
      const ordered = item[2] !== undefined;
      if (list && list.ordered !== ordered) flushList();
      list ??= { kind: "list", ordered, items: [] };
      list.items.push(inline(item[3]!));
      continue;
    }
    if (list && /^\s+\S/.test(line)) {
      // A wrapped list item continues the last one.
      list.items[list.items.length - 1]!.push(" ", ...inline(line.trim()));
      continue;
    }
    flushList();
    paragraph.push(line.trim());
  }
  flushParagraph();
  flushList();
  return out;
}

export interface RuleGroup {
  rule: string;
  findings: Finding[];
}

/** The advisories grouped by rule id: the rule with the most findings
 * first, ties by rule id; findings keep their line order. */
export function groupAdvisories(findings: Finding[]): RuleGroup[] {
  const by = new Map<string, Finding[]>();
  for (const f of findings) {
    if (f.severity !== "advisory") continue;
    by.set(f.rule, [...(by.get(f.rule) ?? []), f]);
  }
  return [...by.entries()]
    .map(([rule, list]) => ({ rule, findings: [...list].sort((a, b) => a.line - b.line) }))
    .sort(
      (a, b) =>
        b.findings.length - a.findings.length || (a.rule < b.rule ? -1 : a.rule > b.rule ? 1 : 0),
    );
}

/** The one Approve button is off until a brief is selected, while a request
 * is in flight, and until both the name and the note hold something. */
export function approveDisabled(
  selected: number,
  by: string,
  note: string,
  busy: boolean,
): boolean {
  return selected === 0 || busy || by.trim() === "" || note.trim() === "";
}

/** What Approve still waits for, as the line beside it says it; empty when it waits for nothing. */
export function stillNeededText(selected: number, by: string, note: string): string {
  const missing =
    selected === 0
      ? ["a brief"]
      : [by.trim() === "" && "your name", note.trim() === "" && "your answer"].filter(Boolean);
  return missing.length ? `Still needed: ${missing.join(", ")}` : "";
}

/** Why a brief cannot be approved, in the words its card and the list at the top both use; empty when nothing blocks it. */
export function blockedText(brief: Pick<Brief, "findings">): string {
  const blocking = brief.findings.filter((f) => f.blocksApproval).length;
  if (blocking === 0) return "";
  return `Not approvable yet: ${blocking} blocker${blocking === 1 ? "" : "s"} to clear in the brief.`;
}

/** The line over the list of waiting briefs. */
export function approvableText(briefs: Pick<Brief, "approvable">[]): string {
  return `${briefs.filter((b) => b.approvable).length} of ${briefs.length} briefs can be approved`;
}

/** "None selected" / "1 selected" / "3 selected". */
export function selectionText(count: number): string {
  return count === 0 ? "None selected" : `${count} selected`;
}

/** The `POST /api/briefs/approve` body: one name and answer, and for each
 * selected brief its change id and the sha256 of the file this page read. */
export function approvalRequest(
  selected: Pick<Brief, "changeId" | "sha256">[],
  by: string,
  note: string,
): { by: string; note: string; briefs: { changeId: string; sha256: string }[] } {
  return { by, note, briefs: selected.map((b) => ({ changeId: b.changeId, sha256: b.sha256 })) };
}

export interface Refusal {
  changeId: string;
  code: string;
  message: string;
}

export interface ApproveFailure {
  code: string;
  message: string;
  /** Absent when the server had no hint (atip/1 omits the member; `null` is tolerated). */
  hint?: string | null;
  /** The briefs a multi-brief call refused, each with its own code. */
  refused: Refusal[];
}

/** The failure an approve answer carries: `error` of the atip/1 envelope (`hint` absent when there is none). A call
 * that named several briefs and had several refused answers with the first refused brief's own code and one
 * `error.details` entry per refused brief, whose message starts with the change id in backquotes. */
export function approveFailure(
  json: {
    error?: {
      code: string;
      message: string;
      hint?: string | null;
      details?: { code: string; message: string }[];
    };
  },
  status: number,
): ApproveFailure {
  const error = json.error ?? { code: "UNKNOWN", message: `the server answered ${status}` };
  const refused: Refusal[] = [];
  for (const detail of "details" in error ? (error.details ?? []) : []) {
    const named = /^`([^`]+)`: ([\s\S]*)$/.exec(detail.message);
    if (named) refused.push({ changeId: named[1]!, code: detail.code, message: named[2]! });
  }
  return { code: error.code, message: error.message, hint: error.hint ?? undefined, refused };
}

/** The changes an approval answer recorded: an entry whose `outcome` is `written` or `unchanged`. An entry
 * with an outcome this page does not know is left out and the others are read (atip/1 15.6): a newer
 * canon may name a new outcome, and that one entry is not this page's to count as done. */
export function approvedChanges(data: {
  approvals: { change: string; outcome: string }[];
}): string[] {
  return data.approvals
    .filter((a) => a.outcome === "written" || a.outcome === "unchanged")
    .map((a) => a.change);
}

/** The change ids a refusal names, for marking their cards. */
export function refusedIds(failure: Pick<ApproveFailure, "refused">): string[] {
  return failure.refused.map((r) => r.changeId);
}

/** "language: ko (detected)" / "language: en (configured; the text reads as ko)". */
export function languageText(
  brief: Pick<Brief, "language" | "languageSource" | "languageNote">,
): string {
  const source = brief.languageSource ?? "detected";
  return `language: ${brief.language} (${source}${brief.languageNote ? `; ${brief.languageNote}` : ""})`;
}

/** "1 advisory" / "3 advisories". */
export function advisoryText(count: number): string {
  return `${count} ${count === 1 ? "advisory" : "advisories"}`;
}

/** The page's total line: advisories across the listed briefs. */
export function advisoryTotal(briefs: Pick<Brief, "counts">[]): string {
  const total = briefs.reduce((sum, b) => sum + b.counts.advisories, 0);
  if (total === 0) return "No advisories in the listed briefs.";
  const holding = briefs.filter((b) => b.counts.advisories > 0).length;
  return `${advisoryText(total)} in ${holding} of ${briefs.length} brief${briefs.length === 1 ? "" : "s"}.`;
}

/** "relayed by planner `impl-1` via ask": how an agent recorded the human's answer. */
export function relayText(relay: { role: string; actor: string; tool: string }): string {
  return `relayed by ${relay.role} \`${relay.actor}\` via ${relay.tool}`;
}

/** "delegated by Journey to orchestrator `impl-1` after plan review 01J…": who delegated, who approved, and what it rests on. */
export function delegationText(delegation: DelegatedBrief["delegation"]): string {
  const after = delegation.reviewId
    ? `plan review ${delegation.reviewId}`
    : "its own reading of the brief";
  return `delegated by ${delegation.approver} to ${delegation.role} \`${delegation.actor}\` after ${after}`;
}
