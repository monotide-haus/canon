import "./dom";
import { cleanup, render, within } from "@testing-library/react";
import { afterEach, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createElement, type ReactElement } from "react";
import { ApproveError } from "../src/briefs-approve";
import { BriefCard } from "../src/briefs-card";
import { BriefsPage, type BriefsData } from "../src/briefs-page";
import { DelegatedPanel, RelayedPanel } from "../src/briefs-panels";
import {
  advisoryTotal,
  approvalRequest,
  approveDisabled,
  approveFailure,
  EMPTY_MESSAGE,
  groupAdvisories,
  inline,
  parseBody,
  refusedIds,
  relayText,
  selectionText,
  stillNeededText,
  type ApproveFailure,
  type Brief,
  type DelegatedBrief,
} from "../src/briefs-render";

afterEach(cleanup);

const SRC = join(import.meta.dir, "..", "src");

/** The briefs page's own sources, and the frame that holds the page links. */
const PAGE_SOURCES = [...readdirSync(SRC).filter((file) => file.startsWith("briefs")), "page.tsx"];

function draw(node: ReactElement): HTMLElement {
  return render(node).container;
}

function card(of: Brief): HTMLElement {
  return draw(
    createElement(BriefCard, {
      brief: of,
      isSelected: false,
      isBusy: false,
      isRefused: false,
      onSelectionChange: () => {},
    }),
  );
}

function page(data: Partial<BriefsData>): HTMLElement {
  return draw(
    createElement(BriefsPage, {
      data: { briefs: [], relayed: [], delegated: [], unreadable: [], ...data },
    }),
  );
}

function refusalBox(failure: ApproveFailure): HTMLElement {
  return within(draw(createElement(ApproveError, { failure }))).getByRole("alert");
}

/** What a reader reads: inline code ends in a word joiner, which is not text of the brief. */
function text(element: Element): string {
  return element.textContent!.replaceAll("\u2060", "");
}

function all(element: Element, selector: string): HTMLElement[] {
  return [...element.querySelectorAll<HTMLElement>(selector)];
}

/** Nothing a brief or the server wrote became an element or a handler. */
function expectOnlyText(element: Element): void {
  expect(all(element, "script, img, iframe, a, style")).toEqual([]);
  for (const node of all(element, "*"))
    for (const name of node.getAttributeNames()) expect(name.startsWith("on")).toBe(false);
}

function brief(over: Partial<Brief> = {}): Brief {
  return {
    changeId: "add-login",
    subjects: ["demo"],
    brief: ".canon/changes/add-login/brief.md",
    text: "# Add login\n",
    sha256: "a".repeat(64),
    language: "en",
    changedSinceApproval: false,
    legacy: false,
    sections: [
      {
        key: "intent",
        role: "context",
        heading: "Intent",
        line: 3,
        body: ["Add login", "", "Visitors lose **their cart**."],
        steps: [],
      },
      {
        key: "flow",
        role: "normative",
        heading: "User flow",
        line: 9,
        body: ["1. F1 sees the form", "2. F2 submits a wrong password"],
        steps: [
          { id: "F1", text: "F1 sees the form", line: 10 },
          { id: "F2", text: "F2 submits a wrong password", line: 11 },
        ],
      },
      {
        key: "questions",
        role: "question",
        heading: "Questions and assumptions",
        line: 20,
        body: ["- Does `SSO` count?", "- None other."],
        steps: [],
      },
    ],
    findings: [
      {
        level: "warn",
        fixed: false,
        rule: "prose.long-sentence",
        line: 5,
        message: "a long one",
        hint: "split it",
        section: "outcome",
        blocksApproval: false,
      },
      {
        level: "error",
        fixed: false,
        rule: "brief.placeholder",
        line: 7,
        message: "TODO",
        hint: "write it",
        section: "intent",
        blocksApproval: true,
      },
    ],
    counts: { blockers: 1, advisories: 1 },
    approvable: false,
    ...over,
  };
}

const HOSTILE = `<script>alert(1)</script><img src=x onerror=alert(2)> & "quoted"`;

test("brief text is shown as text: markup in any field never becomes an element", () => {
  const hostile = brief({
    changeId: HOSTILE,
    subjects: [HOSTILE],
    brief: HOSTILE,
    text: HOSTILE,
    sections: [
      {
        key: "intent",
        role: "context",
        heading: HOSTILE,
        line: 1,
        body: [HOSTILE, `- ${HOSTILE}`, `### ${HOSTILE}`, `**${HOSTILE}** and \`${HOSTILE}\``],
        steps: [],
      },
      {
        key: "flow",
        role: "normative",
        heading: null,
        line: 2,
        body: [],
        steps: [{ id: "F1", text: `F1 ${HOSTILE}`, line: 3 }],
      },
    ],
    findings: [
      {
        level: "error",
        fixed: false,
        rule: HOSTILE,
        line: 1,
        message: HOSTILE,
        hint: HOSTILE,
        section: null,
        blocksApproval: true,
      },
    ],
  });
  const drawn = card(hostile);
  expectOnlyText(drawn);
  expect(text(drawn)).toContain(HOSTILE);
});

test("the server's notices and panels are shown as text", () => {
  const drawn = page({
    unreadable: [{ changeId: HOSTILE, message: HOSTILE }],
    relayed: [
      {
        changeId: HOSTILE,
        brief: HOSTILE,
        approval: HOSTILE,
        relay: { role: HOSTILE, actor: HOSTILE, tool: HOSTILE },
      },
    ],
    delegated: [
      {
        changeId: HOSTILE,
        brief: HOSTILE,
        approval: HOSTILE,
        delegation: {
          approver: HOSTILE,
          role: HOSTILE,
          actor: HOSTILE,
          policyDigest: HOSTILE,
          reviewId: HOSTILE,
        },
        reviewNumber: HOSTILE,
      },
    ],
  });
  expectOnlyText(drawn);
  expect(text(drawn)).toContain(`${HOSTILE}: ${HOSTILE}`);
});

test("the page code never assigns HTML", () => {
  for (const file of PAGE_SOURCES) {
    const source = readFileSync(join(SRC, file), "utf-8");
    expect(source.replace(/\/\/.*$/gm, "")).not.toMatch(
      /innerHTML|outerHTML|insertAdjacentHTML|document\.write|dangerouslySetInnerHTML/,
    );
  }
});

test("a brief shows its change id, subjects, and each section with its heading", () => {
  const drawn = card(brief());
  expect(drawn.querySelector("h2")!.textContent).toBe("add-login");
  expect(text(drawn)).toContain("subjects: demo");
  expect(all(drawn, "h3").map(text)).toEqual([
    "Intent",
    "User flow",
    "Questions and assumptions",
    "Checks",
  ]);
  expect(all(drawn, "strong").map(text)).toContain("their cart");
  expect(all(drawn, "code").map(text)).toContain("SSO");
});

test("flow steps keep their ids in an ordered list", () => {
  const flow = card(brief()).querySelector('section[data-section="flow"]')!;
  const steps = all(flow, "ol > li");
  expect(steps.map((s) => s.dataset.step)).toEqual(["F1", "F2"]);
  expect(steps[0]!.querySelector("strong")!.textContent).toBe("F1");
  expect(text(steps[0]!)).toBe("F1 sees the form");
});

test("a section with a Korean heading is shown under that heading", () => {
  const ko = brief({
    sections: [
      {
        key: "flow",
        role: "normative",
        heading: "사용자 흐름",
        line: 1,
        body: [],
        steps: [{ id: "F1", text: "F1 로그인", line: 2 }],
      },
    ],
  });
  expect(card(ko).querySelector("h3")!.textContent).toBe("사용자 흐름");
});

test("blockers are red and listed first, advisories muted", () => {
  const findings = all(card(brief()), "li[data-rule]");
  expect(findings.map((f) => f.dataset.rule)).toEqual(["brief.placeholder", "prose.long-sentence"]);
  expect(findings[0]!.closest(".text-destructive")).toBe(findings[0]!);
  expect(findings[1]!.closest(".text-destructive")).toBeNull();
  expect(findings[1]!.closest(".text-muted-foreground")).not.toBeNull();
});

test("a coverage blocker does not stop approval and is not drawn red", () => {
  const coverage = brief({
    approvable: true,
    findings: [
      {
        level: "error",
        fixed: false,
        rule: "brief.flow-uncovered",
        line: 10,
        message: "F1",
        hint: "tag a scenario",
        section: "flow",
        blocksApproval: false,
      },
    ],
  });
  const item = card(coverage).querySelector<HTMLElement>('li[data-rule="brief.flow-uncovered"]')!;
  expect(item.closest(".text-destructive")).toBeNull();
  expect(item.closest(".text-muted-foreground")).toBe(item);
  expect(text(item)).toContain("blocker, gates shipping");
});

test("report.dashboard.13: a brief with blockers cannot be selected, an approvable one can", () => {
  const blocked = card(brief());
  // The box names its reason.
  const locked = within(blocked).getByRole<HTMLInputElement>("checkbox", {
    description: /^Not approvable yet: 1 blocker /,
  });
  expect(locked.disabled).toBe(true);
  expect(text(blocked)).toContain("Not approvable yet: 1 blocker");
  cleanup();
  const open = card(brief({ approvable: true }));
  const box = within(open).getByRole<HTMLInputElement>("checkbox", { name: "Select add-login" });
  expect(box.disabled).toBe(false);
  expect(box.closest("article")!.dataset.change).toBe("add-login");
});

test("report.dashboard.13: the page has one name, one answer and one button, and shows how many are selected", () => {
  const drawn = page({
    briefs: [
      brief({ approvable: true }),
      brief({ changeId: "b", approvable: true }),
      brief({ changeId: "c", approvable: true }),
    ],
  });
  expect(within(drawn).getAllByRole("button", { name: "Approve selected" })).toHaveLength(1);
  expect(within(drawn).getAllByRole("textbox", { name: "Your name" })).toHaveLength(1);
  expect(within(drawn).getAllByRole("textbox", { name: "Your answer" })).toHaveLength(1);
  expect(within(drawn).getAllByRole("textbox")).toHaveLength(2);
  expect(within(drawn).getAllByRole("checkbox")).toHaveLength(3);
  expect(text(drawn)).toContain("None selected");
  expect(selectionText(0)).toBe("None selected");
  expect(selectionText(3)).toBe("3 selected");
});

test("report.dashboard.13: Approve waits for a selection, the name and the answer, and for a request in flight", () => {
  expect(approveDisabled(0, "Ana", "Go.", false)).toBe(true);
  expect(approveDisabled(2, "", "Go.", false)).toBe(true);
  expect(approveDisabled(2, "Ana", "  ", false)).toBe(true);
  expect(approveDisabled(2, "Ana", "Go.", true)).toBe(true);
  expect(approveDisabled(2, "Ana", "Go.", false)).toBe(false);
  // The line beside the button names the same things.
  expect(stillNeededText(0, "", "")).toBe("Still needed: a brief");
  expect(stillNeededText(2, "  ", "Go.")).toBe("Still needed: your name");
  expect(stillNeededText(2, "Ana", "Go.")).toBe("");
});

test("report.dashboard.13: the request carries the name and answer once and each selected brief's change id and sha256", () => {
  const picked = [
    brief({ changeId: "a", sha256: "1".repeat(64) }),
    brief({ changeId: "b", sha256: "2".repeat(64) }),
  ];
  expect(approvalRequest(picked, "Ana", "Go.")).toEqual({
    by: "Ana",
    note: "Go.",
    briefs: [
      { changeId: "a", sha256: "1".repeat(64) },
      { changeId: "b", sha256: "2".repeat(64) },
    ],
  });
});

// The refusals below are what `canon dashboard` of 0.61.5 answered, with other change ids and a shorter list of blockers.
const STALE = (id: string) =>
  `.canon/changes/${id}/brief.md changed after this page loaded it, so the answer given here is not about the brief as it is now; nothing was recorded`;
const RELOAD =
  "nothing was recorded: reload this page to read the briefs named as they are now, clear any blockers (`canon briefs check` lists them), then select and approve again";

test("report.dashboard.14: a refused multi-brief approval names each refused brief and says to read it again", () => {
  const blocked =
    ".canon/changes/c/brief.md has 1 blocker finding(s): brief.placeholder line 7; `canon briefs check` shows them, and the human approves a brief only once they are cleared";
  const failure = approveFailure(
    {
      error: {
        code: "BRIEF_PAGE_STALE",
        message: `\`b\`: ${STALE("b")}`,
        hint: { text: RELOAD },
        details: [
          { code: "BRIEF_PAGE_STALE", message: `\`b\`: ${STALE("b")}` },
          { code: "BRIEF_INVALID", message: `\`c\`: ${blocked}` },
        ],
      },
    },
    409,
    ["a", "b", "c"],
  );
  expect(refusedIds(failure)).toEqual(["b", "c"]);
  const box = refusalBox(failure);
  expect(all(box, "p").map(text)).toEqual(["2 of 3 briefs refused, so none was approved", RELOAD]);
  expect(all(box, "li strong").map(text)).toEqual(["b", "c"]);
  expect(all(box, "li").map(text)).toEqual([
    `b BRIEF_PAGE_STALE: ${STALE("b")}`,
    `c BRIEF_INVALID: ${blocked}`,
  ]);
  expect(within(box).getByRole("button", { name: "Reload the page" })).toBeDefined();
});

test("report.dashboard.14: one refused brief has no details, and is still named", () => {
  // One of several: the message names it.
  const ofTwo = approveFailure(
    {
      error: {
        code: "BRIEF_PAGE_STALE",
        message: `\`b\`: ${STALE("b")}`,
        hint: { text: RELOAD },
      },
    },
    409,
    ["a", "b"],
  );
  expect(ofTwo.message).toBe("1 of 2 briefs refused, so none was approved");
  expect(ofTwo.refused).toEqual([{ changeId: "b", code: "BRIEF_PAGE_STALE", message: STALE("b") }]);
  // The only one: nothing but the request says which it is.
  const alone = approveFailure(
    {
      error: {
        code: "BRIEF_PAGE_STALE",
        message: STALE("b"),
        hint: { text: "reload the page, read the brief as it is now, then approve it again" },
      },
    },
    409,
    ["b"],
  );
  expect(alone.message).toBe("The brief was refused, so it was not approved");
  expect(alone.refused).toEqual([{ changeId: "b", code: "BRIEF_PAGE_STALE", message: STALE("b") }]);
  // Removed since the page loaded: the message names it in its own way.
  const gone = approveFailure(
    { error: { code: "BRIEF_NOT_FOUND", message: "no live change `b` has a brief" } },
    404,
    ["a", "b"],
  );
  expect(refusedIds(gone)).toEqual(["b"]);
});

test("report.dashboard.14: a refusal that is not about a brief marks none and offers no reload", () => {
  const message =
    ".canon/policy.approval.json does not read, so the brief approval cannot tell whether it covers the policy in force and writes nothing: key must be a string at line 1 column 2";
  const code = "POLICY_APPROVAL_CORRUPT";
  const named = ["a", "b"].map((id) => ({ code, message: `\`${id}\`: ${message}` }));
  for (const failure of [
    approveFailure({ error: { code, message } }, 409, ["a"]),
    approveFailure({ error: { ...named[0]!, details: named } }, 409, ["a", "b"]),
  ]) {
    expect(failure).toEqual({ code, message, hint: undefined, refused: [] });
    const box = refusalBox(failure);
    expect(text(box)).toBe(message);
    expect(all(box, "button")).toEqual([]);
    cleanup();
  }
});

test("report.dashboard.14: refusal text from the server is shown as text, never markup", () => {
  const box = refusalBox({
    code: "X",
    message: HOSTILE,
    hint: HOSTILE,
    refused: [{ changeId: HOSTILE, code: "C", message: HOSTILE }],
  });
  expectOnlyText(box);
  expect(box.textContent).toContain(HOSTILE);
});

test("atip/1: an error without a hint member has no hint, and a null hint or one with no text is tolerated", () => {
  const error = { code: "X", message: "m" };
  for (const hint of [undefined, null, {}]) {
    const read = approveFailure({ error: { ...error, hint } }, 400, ["b"]);
    expect(read.hint).toBeUndefined();
    // The message is the one paragraph: no hint line.
    expect(all(refusalBox(read), "p").map(text)).toEqual(["m"]);
    cleanup();
  }
  const hinted = approveFailure({ error: { ...error, hint: { text: "reload" } } }, 400, ["b"]);
  expect(all(refusalBox(hinted), "p").map(text)).toEqual(["m", "reload"]);
  expect(approveFailure({}, 502, ["b"])).toEqual({
    code: "UNKNOWN",
    message: "the server answered 502",
    hint: undefined,
    refused: [],
  });
});

test("atip/1: no dashboard source reads an old canon JSON key", () => {
  const old =
    /canonVersion|hasMore|nextCursor|\.why\b|PLAN_CHANGED|INVALID_CURSOR|INPUT_ELEMENT_FAILED|meta\.(unchanged|waitingOn|nextOmitted|returned|total|context)/;
  for (const file of [
    ...PAGE_SOURCES,
    "status.ts",
    "banner.tsx",
    "snapshot.ts",
    "boot.ts",
    "main.tsx",
  ]) {
    expect(readFileSync(join(SRC, file), "utf-8")).not.toMatch(old);
  }
});

test("the selection boxes are empty on load and the fields hold no value, autofill off", () => {
  const drawn = page({ briefs: [brief({ approvable: true })] });
  const fields = within(drawn).getAllByRole<HTMLInputElement>("textbox");
  expect(fields.map((f) => [f.value, f.autocomplete, f.maxLength])).toEqual([
    ["", "off", 200],
    ["", "off", 2000],
  ]);
  expect(drawn.querySelector("form")!.getAttribute("autocomplete")).toBe("off");
  expect(within(drawn).getByRole<HTMLInputElement>("checkbox").checked).toBe(false);
});

test("no briefs shows the empty message", () => {
  const drawn = page({});
  expect(text(drawn)).toContain(EMPTY_MESSAGE);
  expect(drawn.querySelector("form")).toBeNull();
  expect(EMPTY_MESSAGE).toBe("No brief awaits approval");
});

test("a brief with no sections (pre-0.19) shows its text", () => {
  const legacy = brief({ sections: [], legacy: true, text: "Just prose <b>here</b>" });
  const drawn = card(legacy);
  expect(drawn.querySelector("pre")!.textContent).toBe("Just prose <b>here</b>");
  expect(drawn.querySelector("b")).toBeNull();
  expect(within(drawn).queryByRole("button", { name: "Raw brief" })).toBeNull();
});

test("markdown subset: paragraphs join, lists group, sub-headings, key-sentence marks drop", () => {
  const drawn = card(
    brief({
      sections: [
        {
          key: "intent",
          role: "context",
          heading: "Intent",
          line: 1,
          body: [
            "First line",
            "second line",
            "",
            "1. one",
            "2. two",
            "- bullet",
            "### F1 Submit",
            "==**Key.**==",
          ],
          steps: [],
        },
      ],
    }),
  );
  const blocks = all(drawn, 'section[data-section="intent"] .typeset > *');
  expect(blocks.map((n) => n.tagName)).toEqual(["P", "OL", "UL", "H4", "P"]);
  expect(blocks[0]!.textContent).toBe("First line second line");
  const key = blocks[4]!;
  expect(key.textContent).toBe("Key.");
  expect(all(key, "*").map((n) => n.tagName)).toEqual(["STRONG"]);
  expect(inline("a `b` **c** ==d==")).toEqual([
    "a ",
    { mark: "code", text: "b" },
    " ",
    { mark: "strong", text: "c" },
    " ",
    "d",
  ]);
});

const advisory = (rule: string, line: number, message: string) => ({
  level: "warn" as const,
  fixed: false,
  rule,
  line,
  message,
  hint: "",
  section: null,
  blocksApproval: false,
});

test("report.dashboard.11: advisories are grouped by rule, with the count, line and matched text", () => {
  const findings = [
    advisory("prose.evaluative", 9, "obviously"),
    advisory("prose.key-sentence", 30, "no key sentence"),
    advisory("prose.evaluative", 4, "very"),
  ];
  const groups = groupAdvisories(findings);
  expect(groups.map((g) => [g.rule, g.findings.map((f) => f.line)])).toEqual([
    ["prose.evaluative", [4, 9]],
    ["prose.key-sentence", [30]],
  ]);
  const drawn = card(brief({ findings, counts: { blockers: 0, advisories: 3 }, approvable: true }));
  expect(text(drawn.querySelector("[data-counts]")!)).toBe("3 advisories");
  const groupNodes = all(drawn, "section[data-rule-group]");
  expect(groupNodes.map((g) => g.dataset.ruleGroup)).toEqual([
    "prose.evaluative",
    "prose.key-sentence",
  ]);
  expect(all(groupNodes[0]!, "li").map(text)).toEqual(["line 4: very", "line 9: obviously"]);
  expect(text(groupNodes[0]!.querySelector("h4 [data-slot='badge']")!)).toBe("2");
});

test("gate.lint.14: the card marks the error that stops the approval, lists the warning and counts what is at info", () => {
  const at = (level: string, rule: string, over = {}) => ({
    ...advisory(rule, 4, `${level} text`),
    level,
    ...over,
  });
  const drawn = card(
    brief({
      findings: [
        at("hint", "prose.length"),
        at("info", "prose.degree"),
        at("info", "prose.degree"),
        at("warn", "brief.section-order"),
        at("later", "brief.later"),
        at("error", "brief.section-duplicate", { fixed: true, blocksApproval: true }),
      ],
      counts: { blockers: 2, advisories: 1 },
      approvable: false,
    }),
  );
  // A level this page does not know is read as an error.
  const rows = all(drawn, "li[data-rule]");
  expect(rows.map((row) => row.dataset.rule)).toEqual([
    "brief.section-duplicate",
    "brief.later",
    "brief.section-order",
  ]);
  expect(rows.map((row) => row.closest(".text-destructive") !== null)).toEqual([
    true,
    false,
    false,
  ]);
  const counted = drawn.querySelector<HTMLElement>('section[data-rule-group="prose.degree"]')!;
  expect(text(counted)).toBe("prose.degree 2");
  expect(text(drawn)).not.toContain("info text");
  expect(text(drawn)).not.toContain("prose.length");
  // The box is held by the one finding that stops the approval.
  within(drawn).getByRole("checkbox", { description: /^Not approvable yet: 1 blocker / });
});

test("gate.lint.14: findings below error leave the brief free to approve", () => {
  const drawn = card(
    brief({
      findings: [{ ...advisory("prose.degree", 4, "very"), level: "hint" }],
      counts: { blockers: 0, advisories: 0 },
      approvable: true,
    }),
  );
  expect(within(drawn).getByRole<HTMLInputElement>("checkbox").disabled).toBe(false);
  expect(text(drawn)).toContain("No findings.");
});

test("report.dashboard.11: the badge sits next to the blocker count and is absent with none", () => {
  const counts = card(brief()).querySelector("[data-counts]")!;
  expect(all(counts, "[data-slot='badge']").map(text)).toEqual(["1 blocker", "1 advisory"]);
  cleanup();
  const clean = brief({ findings: [], counts: { blockers: 0, advisories: 0 }, approvable: true });
  expect(card(clean).querySelector("[data-slot='badge']")).toBeNull();
});

test("report.dashboard.11: advisory text is a text node, never markup", () => {
  const drawn = card(
    brief({
      findings: [advisory("prose.evaluative", 1, HOSTILE)],
      counts: { blockers: 0, advisories: 1 },
    }),
  );
  expectOnlyText(drawn);
  expect(text(drawn)).toContain(HOSTILE);
});

test("report.dashboard.12: the page total counts advisories across briefs and says when there are none", () => {
  const two = [
    brief({ counts: { blockers: 0, advisories: 3 } }),
    brief({ changeId: "b", counts: { blockers: 0, advisories: 0 } }),
  ];
  expect(advisoryTotal(two)).toBe("3 advisories in 1 of 2 briefs.");
  expect(text(page({ briefs: two }))).toContain("3 advisories in 1 of 2 briefs.");
  expect(advisoryTotal([brief({ counts: { blockers: 1, advisories: 1 } })])).toBe(
    "1 advisory in 1 of 1 brief.",
  );
  expect(advisoryTotal([brief({ counts: { blockers: 0, advisories: 0 } })])).toBe(
    "No advisories in the listed briefs.",
  );
});

test("each brief card names the language it was judged in and where that came from", () => {
  const detected = card(brief({ language: "ko", languageSource: "detected" }));
  expect(text(detected)).toContain("language: ko (detected)");
  cleanup();
  const configured = card(
    brief({ language: "en", languageSource: "configured", languageNote: "the text reads as ko" }),
  );
  expect(text(configured)).toContain("language: en (configured; the text reads as ko)");
});

test("subject.lifecycle.52: the page lists the approvals an agent recorded for the human, and says so on an edited brief", () => {
  const relay = { role: "planner", actor: "plan-1", tool: "ask" };
  expect(relayText(relay)).toBe("relayed by planner `plan-1` via ask");
  expect(draw(createElement(RelayedPanel, { relayed: [] })).childElementCount).toBe(0);
  cleanup();
  const panel = draw(
    createElement(RelayedPanel, {
      relayed: [
        {
          changeId: "add-login",
          brief: ".canon/changes/add-login/brief.md",
          approval: "Ana 2026-10-30T00:00:00Z",
          relay,
        },
      ],
    }),
  );
  expect(within(panel).getByRole("heading").textContent).toBe("Approved through an agent");
  expect(text(panel)).toContain("add-login");
  expect(text(panel)).toContain("relayed by planner");
  cleanup();
  const edited = card(brief({ changedSinceApproval: true, previousRelay: relay }));
  expect(text(edited)).toContain("that approval was relayed by planner");
});

test("subject.lifecycle.52: the relayed panel stays on the page when the last waiting brief is approved", () => {
  const relayed = [
    {
      changeId: "add-login",
      brief: ".canon/changes/add-login/brief.md",
      approval: "Ana",
      relay: { role: "planner", actor: "plan-1", tool: "ask" },
    },
  ];
  const waiting = page({ briefs: [brief()], relayed });
  expect(within(waiting).getByRole("region", { name: "Approved through an agent" })).toBeDefined();
  cleanup();
  const afterLast = page({ briefs: [], relayed });
  expect(text(afterLast)).toContain(EMPTY_MESSAGE);
  const panel = within(afterLast).getByRole("region", { name: "Approved through an agent" });
  expect(text(panel)).toContain("add-login");
});

test("approval delegation: the page lists delegated approvals in a panel of their own, apart from the relayed ones", () => {
  const delegation = {
    approver: "Ana",
    role: "orchestrator",
    actor: "orch-1",
    policyDigest: "sha256:" + "a".repeat(64),
    reviewId: "01MAHRTKSYFPGMJBTW981AQCCK",
  };
  expect(draw(createElement(DelegatedPanel, { delegated: [] })).childElementCount).toBe(0);
  cleanup();
  const drawn = page({
    delegated: [
      {
        changeId: "add-cart",
        brief: ".canon/changes/add-cart/brief.md",
        approval: "Ana 2026-12-01T00:00:00Z",
        delegation,
        reviewNumber: "5ad569a6" + "0".repeat(56),
      },
    ],
    relayed: [
      {
        changeId: "add-login",
        brief: ".canon/changes/add-login/brief.md",
        approval: "Ana",
        relay: { role: "planner", actor: "plan-1", tool: "ask" },
      },
    ],
  });
  const panel = within(drawn).getByRole("region", { name: "Approved under a delegation" });
  expect(text(panel)).toContain("add-cart");
  expect(text(panel)).toContain("after plan review 5ad569a6");
  expect(text(panel)).not.toContain("add-login");
  expect(within(drawn).getByRole("region", { name: "Approved through an agent" })).toBeDefined();
});

/** A delegated approval of `changeId` whose plan review has the id `reviewId` and the short number `reviewNumber`. */
function delegated(changeId: string, reviewId: string, reviewNumber: string): DelegatedBrief {
  return {
    changeId,
    brief: `.canon/changes/${changeId}/brief.md`,
    approval: "Ana 2026-12-01T00:00:00Z",
    delegation: {
      approver: "Ana",
      role: "orchestrator",
      actor: "orch-1",
      policyDigest: "sha256:" + "a".repeat(64),
      reviewId,
    },
    reviewNumber,
  };
}

test("report.dashboard.40 a delegated approval names its plan review in eight digits, not by its id", () => {
  const id = "01MAHRTKSYFPGMJBTW981AQCCK";
  const one = delegated("add-cart", id, "5ad569a6" + "1".repeat(56));
  const panel = draw(createElement(DelegatedPanel, { delegated: [one] }));
  expect(text(panel)).toMatch(/after plan review 5ad569a6$/);
  expect(text(panel)).not.toContain(id);
  // What the page was given is not rewritten.
  expect(one.delegation.reviewId).toBe(id);
});

test("report.dashboard.41 two plan reviews whose numbers begin alike are both shown longer, until they differ", () => {
  const panel = draw(
    createElement(DelegatedPanel, {
      delegated: [
        delegated("add-cart", "01MAHRTKSYFPGMJBTW981AQCCK", "5ad569a6b1" + "0".repeat(54)),
        delegated("add-login", "01MAHRTKSYFPGMJBTW981AQCCM", "5ad569a6b2" + "0".repeat(54)),
        delegated("add-logout", "01MAHRTKSYFPGMJBTW981AQCCN", "c0ffee00" + "0".repeat(56)),
      ],
    }),
  );
  const shown = all(panel, "li").map((entry) => text(entry).split("after plan review ")[1]);
  expect(shown).toEqual(["5ad569a6b1", "5ad569a6b2", "c0ffee00"]);
});

test("a table of a brief is read as rows and cells, not as one run of text", () => {
  expect(
    parseBody(["Rights:", "", "| who | may |", "|:--|--:|", "| `owner` | a \\| b |", "after"]),
  ).toEqual([
    { kind: "paragraph", text: ["Rights:"] },
    {
      kind: "table",
      head: [["who"], ["may"]],
      rows: [[[{ mark: "code", text: "owner" }], ["a | b"]]],
    },
    { kind: "paragraph", text: ["after"] },
  ]);
});
