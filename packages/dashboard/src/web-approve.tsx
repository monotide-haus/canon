import { Button, cn, LinkButton, Spinner } from "@rhodeve/rhei-ui";
import { CircleCheck } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Failed } from "./web-api";
import { Notice, type NextStep } from "./web-notice";
import { moment, short } from "./web-view";

// The one place that records an approval, for a brief now and for any other text with a digest later: who records it,
// what it binds, and the button, or why there is none. A button that cannot be pressed is not drawn. A press is always
// answered here, and with what is known only: whether something was recorded is not said when it is not known.

/** What a press came to, when the page does not simply show the approval. */
type Answer =
  | "signed-out"
  /** No answer came back. */
  | "unknown"
  /** The text is not the one the page showed. */
  | "changed"
  | "denied"
  | "gone"
  | "refused"
  /** Recorded, and the page could not be read again. */
  | "unread";

function answerOf(error: unknown): Answer {
  if (!(error instanceof Failed)) return "unknown";
  if (error.kind === "signed-out") return "signed-out";
  if (error.kind === "unanswered") return "unknown";
  // canon's codes for a text that is not the one this page showed
  if (error.code === "BRIEF_PAGE_STALE" || error.code === "RELAY_DIGEST_STALE") return "changed";
  if (error.status === 403) return "denied";
  if (error.status === 404) return "gone";
  return "refused";
}

const RETURNING = "canon.back-to-approval";

/** Loads the page again, to come back to the approval. */
function again(): void {
  sessionStorage.setItem(RETURNING, window.location.pathname);
  // the browser's own place would be taken before the page's content is there
  history.scrollRestoration = "manual";
  window.location.reload();
}

/** Brings the approval into view when this page was loaded again from it. */
export function returnToApproval(): void {
  if (sessionStorage.getItem(RETURNING) !== window.location.pathname) return;
  sessionStorage.removeItem(RETURNING);
  document.getElementById("approval")?.scrollIntoView();
}

const names = new Intl.ListFormat("en-US", { type: "disjunction" });

export interface ApprovalBoxProps {
  /** What is approved, as the button says it: "brief". */
  what: string;
  approved?: { by?: string; at?: string };
  mayApprove: boolean;
  /** Who may approve. */
  approvers: string[];
  /** Why it cannot be approved now; empty when it can. */
  held: string;
  /** The name the approval records. */
  name: string;
  /** What the approval binds, as read by this page. */
  digest?: string;
  /** The way to what waits next. */
  list: { href: string; label: string };
  /** Records the approval of `digest`. */
  approve: (digest: string) => Promise<unknown>;
  /** The approval is recorded: the page shows it and reads itself again, and rejects when it cannot. */
  onApproved: () => Promise<void>;
}

export function ApprovalBox({
  what,
  approved,
  mayApprove,
  approvers,
  held,
  name,
  digest,
  list,
  approve,
  onApproved,
}: ApprovalBoxProps) {
  const [isBusy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Answer>();
  const outcome = useRef<HTMLDivElement>(null);
  const inFlight = useRef(false);
  const answered = useRef(false);

  // the button that had the focus is gone or idle with the press's answer: the answer takes it
  useEffect(() => {
    if (isBusy || !answered.current) return;
    answered.current = false;
    outcome.current?.focus({ preventScroll: true });
  }, [isBusy]);

  async function press(shown: string): Promise<void> {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setAnswer(undefined);
    try {
      await approve(shown);
      // the button waits until the page shows the approval
      await onApproved().catch(() => setAnswer("unread"));
    } catch (error) {
      setAnswer(answerOf(error));
    }
    answered.current = true;
    inFlight.current = false;
    setBusy(false);
  }

  function problem(): { tone: "error" | "warning"; message: string; next: NextStep } | undefined {
    const reload = { label: "Reload", onPress: again };
    const others = approvers.filter((one) => one !== name);
    switch (answer) {
      case "signed-out":
        return {
          tone: "error",
          message: "You were signed out. Nothing was approved. Sign in, then approve again.",
          next: { label: "Sign in", onPress: again },
        };
      case "unknown":
        return {
          tone: "warning",
          message: "It is not known whether your approval was recorded. Reload to see.",
          next: reload,
        };
      case "changed":
        return {
          tone: "warning",
          message: `This ${what} changed after you opened the page. Nothing was approved.`,
          next: { label: "Read the new version", onPress: again },
        };
      case "denied":
        return {
          tone: "error",
          message: `Nothing was approved: you may not approve this ${what}.${others.length ? ` Ask ${names.format(others)}.` : ""}`,
          next: reload,
        };
      case "gone":
        return {
          tone: "error",
          message: `Nothing was approved: this ${what} is no longer here.`,
          next: list,
        };
      case "refused":
        return {
          tone: "error",
          message: "Nothing was approved. Reload the page, then approve again.",
          next: reload,
        };
      default:
        return undefined;
    }
  }

  const failure = problem();
  const unread = answer === "unread";
  return (
    <section
      id="approval"
      aria-label="Approval"
      aria-busy={isBusy}
      data-approval
      className={cn(
        "flex scroll-mt-4 flex-col border-t pt-4",
        // one height for the button and for every answer to its press, three lines and a button at most
        (approved || (mayApprove && !held)) && "min-h-36",
      )}
    >
      <div ref={outcome} tabIndex={-1} className="flex flex-col items-start gap-3 outline-none">
        {/* there before the press, so that what comes into it is announced */}
        <div role="status">
          {approved ? (
            <p className="flex items-start gap-2 text-sm">
              <CircleCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-success" />
              <span>
                Approved{approved.by ? ` by ${approved.by}` : ""}
                {approved.at ? ` on ${moment(approved.at)}` : ""}.{" "}
                {unread ? "This page could not be read again." : "Work on it can start."}
              </span>
            </p>
          ) : null}
        </div>
        {approved ? (
          unread ? (
            <Button onPress={again}>Reload</Button>
          ) : (
            <LinkButton href={list.href} variant="outline" className="no-underline">
              {list.label}
            </LinkButton>
          )
        ) : failure ? (
          <Notice {...failure} />
        ) : held || !digest ? (
          <p className="text-sm text-muted-foreground">{held}</p>
        ) : !mayApprove ? (
          <p className="text-sm text-muted-foreground">
            Waiting for {approvers.length ? names.format(approvers) : "an approver"}.
          </p>
        ) : (
          <>
            <p className="text-sm">
              Approving as <strong>{name}</strong>
              <span className="text-muted-foreground"> ({short(digest)})</span>
            </p>
            <Button isDisabled={isBusy} onPress={() => void press(digest)}>
              {/* both words share one cell, so the button keeps its size while it waits */}
              <span className="grid justify-items-center *:col-start-1 *:row-start-1">
                <span className={cn(isBusy && "invisible")}>Approve {what}</span>
                <span className={cn("flex items-center gap-1", !isBusy && "invisible")}>
                  <Spinner label={null} />
                  Approving…
                </span>
              </span>
            </Button>
          </>
        )}
      </div>
    </section>
  );
}
