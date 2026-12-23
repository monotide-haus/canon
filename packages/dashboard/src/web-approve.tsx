import { Button, Card, CardContent, InlineAlert } from "@rhodeve/rhei-ui";
import { CircleCheck } from "lucide-react";
import { useRef, useState } from "react";
import { Refused } from "./web-api";
import { day, short } from "./web-view";

// The one box that records an approval, for a brief now and for any other text with a digest later: what it binds,
// who records it, and the button, or why there is none. A button that cannot be pressed is not drawn.

export interface ApprovalBoxProps {
  /** What is approved, as the button says it: "brief". */
  what: string;
  approved?: { by?: string; at?: string };
  mayApprove: boolean;
  /** Why it cannot be approved now; empty when it can. */
  held: string;
  /** The name the approval records. */
  name: string;
  /** What the approval binds, as read by this page. */
  digest?: string;
  /** Records the approval of `digest`. */
  approve: (digest: string) => Promise<unknown>;
  /** Reads the page's content again. */
  onApproved: () => Promise<void>;
}

export function ApprovalBox({
  what,
  approved,
  mayApprove,
  held,
  name,
  digest,
  approve,
  onApproved,
}: ApprovalBoxProps) {
  const [isBusy, setBusy] = useState(false);
  const [moved, setMoved] = useState(false);
  const [signedOut, setSignedOut] = useState(false);
  const [failure, setFailure] = useState("");
  // the box's height when the button was pressed: what takes the button's place needs no less, so nothing moves
  const [room, setRoom] = useState<number>();
  const box = useRef<HTMLElement>(null);
  const inFlight = useRef(false);

  async function press(shown: string): Promise<void> {
    if (inFlight.current) return;
    inFlight.current = true;
    setRoom(box.current?.offsetHeight);
    setBusy(true);
    setFailure("");
    try {
      await approve(shown);
      // the button waits until the page shows the approval
      await onApproved();
    } catch (error) {
      const refused = error instanceof Refused ? error : undefined;
      // canon's codes for a text that is not the one this page showed
      if (refused?.code === "BRIEF_PAGE_STALE" || refused?.code === "RELAY_DIGEST_STALE")
        setMoved(true);
      else if (refused?.status === 401) setSignedOut(true);
      else setFailure(error instanceof Error ? error.message : String(error));
    }
    inFlight.current = false;
    setBusy(false);
  }

  return (
    <section
      ref={box}
      id="approval"
      aria-label="Approval"
      data-approval
      className="flex scroll-mt-4 flex-col gap-2"
      style={{ minHeight: room }}
    >
      <Card className="grow">
        <CardContent className="flex flex-col items-start gap-3">
          {approved ? (
            <p className="flex items-start gap-2">
              <CircleCheck aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-success" />
              <span>
                Approved{approved.by ? ` by ${approved.by}` : ""}
                {approved.at ? ` on ${day(approved.at)}` : ""}.
              </span>
            </p>
          ) : signedOut ? (
            <InlineAlert
              tone="error"
              message="Sign in again to go on."
              actionLabel="Sign in"
              onAction={() => window.location.reload()}
              className="w-full"
            />
          ) : moved ? (
            <InlineAlert
              tone="warning"
              message={`This ${what} changed after you opened the page. Nothing was approved.`}
              actionLabel="Reload"
              onAction={() => window.location.reload()}
              className="w-full"
            />
          ) : held || !digest ? (
            <p className="text-muted-foreground">{held}</p>
          ) : !mayApprove ? (
            <p className="text-muted-foreground">Waiting for an approver.</p>
          ) : (
            <>
              <p>
                Approving as <strong>{name}</strong>
                <span className="text-muted-foreground"> ({short(digest)})</span>
              </p>
              <Button isPending={isBusy} onPress={() => void press(digest)}>
                Approve {what}
              </Button>
            </>
          )}
          {failure ? (
            <InlineAlert tone="error" message={failure} className="w-full wrap-anywhere" />
          ) : null}
        </CardContent>
      </Card>
    </section>
  );
}
