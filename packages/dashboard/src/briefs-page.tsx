import { EmptyState, InlineAlert } from "@rhodeve/rhei-ui";
import { useLayoutEffect, useRef, useState } from "react";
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

/** Why the last request approved nothing. */
type Problem = { refusal: ApproveFailure } | { reason: string };

export function BriefsPage({ data }: { data: BriefsData }) {
  const [briefs, setBriefs] = useState(data.briefs);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [by, setBy] = useState("");
  const [note, setNote] = useState("");
  const [isBusy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [refused, setRefused] = useState<ReadonlySet<string>>(new Set());
  const [approved, setApproved] = useState<string[]>([]);
  const page = useRef<HTMLDivElement>(null);
  const message = useRef<HTMLDivElement>(null);
  const notice = useRef<HTMLDivElement>(null);
  const inFlight = useRef(false);
  /** The focus was on the page when the answer came. */
  const heldFocus = useRef(false);

  // What held the focus may be gone or disabled once the answer is drawn: it moves to what the answer says.
  useLayoutEffect(() => {
    if (!heldFocus.current) return;
    heldFocus.current = false;
    const active = document.activeElement;
    if (!active || active === document.body || active.matches(":disabled"))
      (problem ? message : notice).current?.focus();
  }, [isBusy, problem]);

  const picked = briefs.filter((b) => selected.has(b.changeId));

  function select(changeId: string, isSelected: boolean): void {
    setSelected((before) => {
      const next = new Set(before);
      if (isSelected) next.add(changeId);
      else next.delete(changeId);
      return next;
    });
  }

  function afterApproval(answer: ApprovalsData): void {
    const done = new Set(approvedChanges(answer));
    setBriefs((before) => before.filter((b) => !done.has(b.changeId)));
    setSelected((before) => new Set([...before].filter((id) => !done.has(id))));
    setApproved((before) => [
      ...before,
      `Approved ${[...done].join(", ")} by ${answer.approvedBy}${answer.policyApproved ? "; the policy approval is recorded too." : "."}`,
    ]);
  }

  async function approve(): Promise<void> {
    if (inFlight.current || approveDisabled(picked.length, by, note, false)) return;
    inFlight.current = true;
    setBusy(true);
    setProblem(null);
    let answered: () => void;
    try {
      const response = await fetch("/api/briefs/approve", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(approvalRequest(picked, by, note)),
      });
      const json = (await response.json()) as {
        data?: ApprovalsData;
      } & Partial<ApiError>;
      const answer = json.data;
      if (response.ok && answer?.approvals) {
        answered = () => afterApproval(answer);
      } else {
        const refusal = approveFailure(
          json,
          response.status,
          picked.map((b) => b.changeId),
        );
        answered = () => {
          setRefused((before) => new Set([...before, ...refusedIds(refusal)]));
          setProblem({ refusal });
        };
      }
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      answered = () => setProblem({ reason });
    }
    heldFocus.current = page.current?.contains(document.activeElement) ?? false;
    answered();
    inFlight.current = false;
    setBusy(false);
  }

  return (
    <div ref={page} className="flex flex-col gap-4">
      {data.unreadable.map((skipped) => (
        <InlineAlert
          key={skipped.changeId}
          tone="warning"
          message={`${skipped.changeId}: ${skipped.message}`}
          className="wrap-anywhere"
        />
      ))}
      {approved.map((text, index) => (
        <div
          key={index}
          ref={index === approved.length - 1 ? notice : undefined}
          tabIndex={-1}
          className="rounded-lg"
        >
          <InlineAlert tone="success" message={text} className="wrap-anywhere" />
        </div>
      ))}
      {briefs.length === 0 ? (
        <EmptyState title={EMPTY_MESSAGE} />
      ) : (
        <>
          <BriefList briefs={briefs} refused={refused} />
          <p className="text-xs text-muted-foreground">{advisoryTotal(briefs)}</p>
          <ApproveForm
            selected={picked.length}
            by={by}
            note={note}
            isBusy={isBusy}
            onByChange={setBy}
            onNoteChange={setNote}
            onSubmit={() => void approve()}
            messageRef={message}
            message={
              !problem ? null : "refusal" in problem ? (
                <ApproveError failure={problem.refusal} />
              ) : (
                <RequestError reason={problem.reason} />
              )
            }
          />
          {briefs.map((brief) => (
            <BriefCard
              key={brief.changeId}
              brief={brief}
              isSelected={selected.has(brief.changeId)}
              isBusy={isBusy}
              isRefused={refused.has(brief.changeId)}
              onSelectionChange={(isSelected) => select(brief.changeId, isSelected)}
            />
          ))}
        </>
      )}
      <RelayedPanel relayed={data.relayed} />
      <DelegatedPanel delegated={data.delegated} />
    </div>
  );
}
