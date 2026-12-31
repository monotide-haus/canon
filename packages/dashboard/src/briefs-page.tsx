import { EmptyState, GlideHeight, InlineAlert, Presence } from "@rhodeve/rhei-ui";
import { useEffect, useRef, useState } from "react";
import { ApproveError, ApproveForm, RequestError } from "./briefs-approve";
import { BriefCard } from "./briefs-card";
import { BriefList } from "./briefs-list";
import { DelegatedPanel, RelayedPanel } from "./briefs-panels";
import {
  advisoryTotal,
  approvalRequest,
  approvedChanges,
  approveDisabled,
  approveFailure,
  EMPTY_MESSAGE,
  refusedIds,
  type ApproveFailure,
  type Brief,
  type DelegatedBrief,
  type RelayedBrief,
  type ServerError,
} from "./briefs-render";
import { Arrivals, IN_ONE_CELL, Leaving } from "./coming-going";

// The briefs page: the changes whose brief awaits the human, and the form
// that records the approval of every selected brief through one `POST
// /api/briefs/approve`, each bound to the contract digest of the brief this
// page rendered. The name and the answer are typed once, here and nowhere else:
// never prefilled, never stored.

export interface ApiError {
  error: ServerError;
}

/** What `GET /api/briefs` answered. */
export interface BriefsData {
  briefs: Brief[];
  relayed: RelayedBrief[];
  delegated: DelegatedBrief[];
  unreadable: { changeId: string; message: string }[];
}

interface ApprovalEntry {
  change: string;
  /** `written`, `unchanged`, `failed` or `skipped`; an entry with another string is left out of what counts as approved. */
  outcome: string;
  brief?: string;
  digest?: string;
  error?: string;
}

interface ApprovalsData {
  approvedBy: string;
  policyApproved: boolean;
  approvals: ApprovalEntry[];
}

/** The room between an answer and the edge of the window. */
const EDGE_PX = 24;

/** Why the last request approved nothing. */
type Problem = { refusal: ApproveFailure } | { reason: string };

/** Moves the focus to an answer that is still opening its room. The page goes to it, and not the box that opens: the
 * browser would scroll the words inside that one, and they would jump as it grows. */
function focusInView(answer: HTMLElement | null): void {
  if (!answer) return;
  answer.focus({ preventScroll: true });
  const { top, bottom } = answer.getBoundingClientRect();
  const past = top < 0 ? top : Math.max(0, bottom - window.innerHeight);
  if (past === 0) return;
  const isReduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  window.scrollBy({
    top: past + Math.sign(past) * EDGE_PX,
    behavior: isReduced ? "instant" : "smooth",
  });
}

export function BriefsPage({ data }: { data: BriefsData }) {
  const [approved, setApproved] = useState<ReadonlySet<string>>(new Set());
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [by, setBy] = useState("");
  const [note, setNote] = useState("");
  const [isBusy, setBusy] = useState(false);
  /** Every request that approved nothing, in order; the last one's message stands until the next try. */
  const [problems, setProblems] = useState<Problem[]>([]);
  const [isProblemShown, setProblemShown] = useState(false);
  const [refused, setRefused] = useState<ReadonlySet<string>>(new Set());
  const [notices, setNotices] = useState<string[]>([]);
  const page = useRef<HTMLDivElement>(null);
  const message = useRef<HTMLDivElement>(null);
  const notice = useRef<HTMLDivElement>(null);
  const inFlight = useRef(false);
  /** The focus was on the page when the answer came. */
  const heldFocus = useRef(false);

  // What held the focus may be leaving, gone or disabled once the answer is drawn: it moves to what the answer says.
  // An effect, not a layout effect: what leaves is `inert` only after the effects of the parts inside.
  useEffect(() => {
    if (!heldFocus.current) return;
    heldFocus.current = false;
    const active = document.activeElement;
    if (!active || active === document.body || active.matches(":disabled, [inert] *"))
      focusInView((isProblemShown ? message : notice).current);
  }, [isBusy, isProblemShown]);

  const { briefs } = data;
  const waiting = briefs.filter((b) => !approved.has(b.changeId));
  const picked = waiting.filter((b) => selected.has(b.changeId));

  function select(changeId: string, isSelected: boolean): void {
    setSelected((before) => {
      const next = new Set(before);
      if (isSelected) next.add(changeId);
      else next.delete(changeId);
      return next;
    });
  }

  function afterApproval(answer: ApprovalsData, policyWaits: boolean): void {
    const done = new Set(approvedChanges(answer));
    setApproved((before) => new Set([...before, ...done]));
    setSelected((before) => new Set([...before].filter((id) => !done.has(id))));
    setNotices((before) => [
      ...before,
      `Approved ${[...done].join(", ")} by ${answer.approvedBy}${answer.policyApproved ? "; the policy approval is recorded too." : "."}${policyWaits ? " The policy needs its own approval: run canon policy approve." : ""}`,
    ]);
  }

  function afterFailure(problem: Problem): void {
    setProblems((before) => [...before, problem]);
    setProblemShown(true);
  }

  async function approve(): Promise<void> {
    if (inFlight.current || approveDisabled(picked.length, by, note, false)) return;
    inFlight.current = true;
    setBusy(true);
    setProblemShown(false);
    let answered: () => void;
    try {
      const response = await fetch("/api/briefs/approve", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(approvalRequest(picked, by, note)),
      });
      const json = (await response.json()) as {
        data?: ApprovalsData;
        meta?: { warnings?: { code: string }[] };
      } & Partial<ApiError>;
      const answer = json.data;
      if (response.ok && answer?.approvals) {
        const policyWaits =
          json.meta?.warnings?.some(({ code }) => code === "POLICY_CHANGED_SINCE_APPROVAL") ??
          false;
        answered = () => afterApproval(answer, policyWaits);
      } else {
        const refusal = approveFailure(
          json,
          response.status,
          picked.map((b) => b.changeId),
        );
        answered = () => {
          setRefused((before) => new Set([...before, ...refusedIds(refusal)]));
          afterFailure({ refusal });
        };
      }
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      answered = () => afterFailure({ reason });
    }
    heldFocus.current = page.current?.contains(document.activeElement) ?? false;
    answered();
    inFlight.current = false;
    setBusy(false);
  }

  // Each part has its room around it, inside the box that opens and closes with it.
  return (
    <div ref={page} className="-m-2 flex flex-col">
      {data.unreadable.map((skipped) => (
        <div key={skipped.changeId} className="p-2">
          <InlineAlert
            tone="warning"
            message={`${skipped.changeId}: ${skipped.message}`}
            className="wrap-anywhere"
          />
        </div>
      ))}
      <Arrivals count={notices.length}>
        {(index) => ({
          isVisible: true,
          content: (
            <div className="p-2">
              <div
                ref={index === notices.length - 1 ? notice : undefined}
                tabIndex={-1}
                className="rounded-lg"
              >
                <InlineAlert tone="success" message={notices[index]!} className="wrap-anywhere" />
              </div>
            </div>
          ),
        })}
      </Arrivals>
      {/* The last briefs leave whole, and the box glides when they are gone. Until then it is off: what is in it glides
       * by itself. */}
      <GlideHeight isDisabled={waiting.length > 0}>
        <div className="grid">
          <Presence
            kind="fade"
            shouldCollapse={false}
            isVisible={waiting.length === 0}
            className={IN_ONE_CELL}
          >
            <div className="p-2">
              <EmptyState title={EMPTY_MESSAGE} />
            </div>
          </Presence>
          <Presence shouldCollapse={false} isVisible={waiting.length > 0} className={IN_ONE_CELL}>
            {/* One brief needs no list. */}
            <Leaving hasLeft={waiting.length < 2}>
              <div className="p-2">
                <BriefList briefs={briefs} approved={approved} refused={refused} />
              </div>
            </Leaving>
            <p className="p-2 text-xs text-muted-foreground">{advisoryTotal(waiting)}</p>
            <ApproveForm
              selected={picked.length}
              by={by}
              note={note}
              isBusy={isBusy}
              onByChange={setBy}
              onNoteChange={setNote}
              onSubmit={() => void approve()}
              messageRef={message}
              messages={problems.map((problem) =>
                "refusal" in problem ? (
                  <ApproveError failure={problem.refusal} />
                ) : (
                  <RequestError reason={problem.reason} />
                ),
              )}
              isMessageShown={isProblemShown}
            />
            {briefs.map((brief) => (
              <Leaving key={brief.changeId} hasLeft={approved.has(brief.changeId)}>
                <div className="p-2">
                  <BriefCard
                    brief={brief}
                    isSelected={selected.has(brief.changeId)}
                    isBusy={isBusy}
                    isRefused={refused.has(brief.changeId)}
                    onSelectionChange={(isSelected) => select(brief.changeId, isSelected)}
                  />
                </div>
              </Leaving>
            ))}
          </Presence>
        </div>
      </GlideHeight>
      <RelayedPanel relayed={data.relayed} />
      <DelegatedPanel delegated={data.delegated} />
    </div>
  );
}
