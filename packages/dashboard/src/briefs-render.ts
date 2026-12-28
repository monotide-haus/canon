// The briefs page's view of `GET /api/briefs` (crates/canon-cli/src/
// dashboard_briefs.rs): the server parses each brief with `canon brief
// check`'s own parser, so this file only reads the result into what the page
// (briefs-page.tsx and its parts) draws.

export interface Finding {
  /** `error`, `warn`, `info` or `hint`; any other string a later canon names is read as the cautious one, `error` (atip/1 15.6). */
  level: string;
  /** The rule takes no level: the brief is false or does not read, or its writer had no right. */
  fixed: boolean;
  rule: string;
  line: number;
  message: string;
  hint: string;
  section: string | null;
  /** An error that stops the approval (coverage rules gate shipping, not approval). */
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
  /** The hex of the contract digest of `text`, which the approval sends back. */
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
  /** The plan review's short number in full, which the page cuts to tell the listed reviews apart. */
  reviewNumber?: string;
}

export const EMPTY_MESSAGE = "No brief awaits approval";

/** A run of brief text: as it is, or marked bold or code. */
export type Inline = string | { mark: "strong" | "code"; text: string };

/** The language a reader's voice should read `text` in: Korean where it holds Hangul, else English. */
export function langOf(text: string): "ko" | "en" {
  return /\p{Script=Hangul}/u.test(text) ? "ko" : "en";
}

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

/** A step id at the head of a line, after the markers it may carry, as `canon briefs check` reads it. */
const STEP_HEAD = /^\s*#*\s*[-*]*\s*(?:\d+[.)]\s*)?[*[]*(F\d+)(?![\p{L}\p{N}])/u;

/** The flow section's lines before its first step, which no step holds. */
export function leadIn(section: Section): string[] {
  const first = section.steps[0]?.id;
  const at = section.body.findIndex((line) => STEP_HEAD.exec(line)?.[1] === first);
  return section.body.slice(0, Math.max(at, 0));
}

/** A flow step's text without the id it starts with. */
export function stepRuns(step: FlowStep): Inline[] {
  return inline(
    step.text.startsWith(step.id) ? step.text.slice(step.id.length).trimStart() : step.text,
  );
}

/**
 * What a section shows, piece by piece: each paragraph, heading, list item, table row and step. A newer version is
 * compared with the one read before by these.
 */
export function sectionUnits(section: Section): unknown[] {
  const isFlow = section.key === "flow" && section.steps.length > 0;
  const units = parseBody(isFlow ? leadIn(section) : section.body).flatMap((block): unknown[] => {
    if (block.kind === "list") return block.items;
    if (block.kind === "table") return [block.head, ...block.rows];
    return [block.text];
  });
  if (isFlow) units.push(...section.steps.map(stepRuns));
  return units;
}

/** One block of a brief section's body. */
export type Block =
  | { kind: "paragraph"; text: Inline[] }
  | { kind: "heading"; text: Inline[] }
  | { kind: "list"; ordered: boolean; items: Inline[][] }
  | { kind: "table"; head: Inline[][]; rows: Inline[][][] };

/** The line under a table's head: `|---|:--|`. */
const TABLE_RULE = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

/** The cells of one table line; `\|` is a bar inside a cell. */
const cells = (line: string) =>
  line
    .trim()
    .replace(/^\|/, "")
    .replace(/(?<!\\)\|$/, "")
    .split(/(?<!\\)\|/)
    .map((cell) => inline(cell.trim().replaceAll("\\|", "|")));

/** Paragraphs, bulleted and numbered lists, `###` sub-headings and tables:
 * the subset of markdown a brief uses. Anything else is a paragraph of text. */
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
  for (let at = 0; at < lines.length; at++) {
    const line = lines[at]!;
    const under = lines[at + 1] ?? "";
    if (line.trimStart().startsWith("|") && under.includes("|") && TABLE_RULE.test(under)) {
      flushParagraph();
      flushList();
      const head = cells(line);
      const rows: Inline[][][] = [];
      for (at += 2; lines[at]?.trimStart().startsWith("|"); at++) rows.push(cells(lines[at]!));
      at--;
      out.push({ kind: "table", head, rows });
      continue;
    }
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

/** The findings the card lists one by one: those at `error`, or at a level this page does not know. */
export function errorsOf(findings: Finding[]): Finding[] {
  return findings.filter((f) => !["warn", "info", "hint"].includes(f.level));
}

/** The findings at `level` (`warn`: the advisories) grouped by rule id: the rule with the most findings
 * first, ties by rule id; findings keep their line order. */
export function groupAdvisories(findings: Finding[], level: "warn" | "info" = "warn"): RuleGroup[] {
  const by = new Map<string, Finding[]>();
  for (const f of findings) {
    if (f.level !== level) continue;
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
export function approvableText(ready: number, waiting: number): string {
  return `${ready} of ${waiting} briefs can be approved`;
}

/** "None selected" / "1 selected" / "3 selected". */
export function selectionText(count: number): string {
  return count === 0 ? "None selected" : `${count} selected`;
}

/** The `POST /api/briefs/approve` body: one name and answer, and for each
 * selected brief its change id and the `sha256` the list gave for it. */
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

/** The `error` member of an atip/1 envelope, as far as the page reads it. `hint` is an object (ATIP-0021 2.1): its
 * `text` is the prose for a reader, and a hint without one is a step for a program. */
export interface ServerError {
  code: string;
  message: string;
  hint?: { text?: string } | null;
  /** Only when two or more errors are listed. */
  details?: { code: string; message: string }[];
}

export interface ApproveFailure {
  code: string;
  message: string;
  /** Absent when the server had none for a reader. */
  hint?: string;
  /** The briefs the call refused, each with its own code: none when the refusal is not about a brief. */
  refused: Refusal[];
}

/** The codes that refuse a brief for what the brief or its change is. */
const BRIEF_REFUSALS = ["BRIEF_PAGE_STALE", "BRIEF_INVALID", "BRIEF_NOT_FOUND", "CHANGE_CONFLICT"];

/** "`add-login`: the message": how a call that named several briefs says which one a message is about. */
const NAMED = /^`([^`]+)`: ([\s\S]*)$/;

/** The briefs of `sent` that `error` refuses. Two or more have one `error.details` entry each. One has none and is
 * the error itself: its message names the brief when the call sent several, and not when the call sent only that one. */
function refusalsOf(error: ServerError, sent: string[]): Refusal[] {
  const { code, message, details = [] } = error;
  if (details.length > 0)
    return details.flatMap((detail) => {
      const named = NAMED.exec(detail.message);
      // A policy approval that does not read refuses every brief, and says nothing about any of them.
      return named && !detail.code.startsWith("POLICY_")
        ? [{ changeId: named[1]!, code: detail.code, message: named[2]! }]
        : [];
    });
  if (!BRIEF_REFUSALS.includes(code)) return [];
  const about = sent.length === 1 ? sent : sent.filter((id) => message.includes(`\`${id}\``));
  return about.map((changeId) => ({
    changeId,
    code,
    message: NAMED.exec(message)?.[2] ?? message,
  }));
}

/** The failure an approve answer carries, for the briefs the page `sent`. */
export function approveFailure(
  json: { error?: ServerError },
  status: number,
  sent: string[],
): ApproveFailure {
  const error = json.error ?? { code: "UNKNOWN", message: `the server answered ${status}` };
  const refused = refusalsOf(error, sent);
  let message = NAMED.exec(error.message)?.[2] ?? error.message;
  // The list below it holds the server's words for each refused brief.
  if (refused.length > 0)
    message =
      sent.length === 1
        ? "The brief was refused, so it was not approved"
        : `${refused.length} of ${sent.length} briefs refused, so none was approved`;
  return { code: error.code, message, hint: error.hint?.text, refused };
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

/** "delegated by Journey to orchestrator `impl-1` after plan review 3fa9c1d2": who delegated, who approved, and what it rests on. */
export function delegationText(
  { delegation, reviewNumber }: DelegatedBrief,
  shown: (value: string) => string,
): string {
  const after = reviewNumber
    ? `plan review ${shown(reviewNumber)}`
    : "its own reading of the brief";
  return `delegated by ${delegation.approver} to ${delegation.role} \`${delegation.actor}\` after ${after}`;
}
