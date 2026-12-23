import { Alert, AlertDescription, Button, Card, CardContent, TextField } from "@rhodeve/rhei-ui";
import { CircleAlert } from "lucide-react";
import type { ReactNode, Ref } from "react";
import { approveDisabled, selectionText, type ApproveFailure } from "./briefs-render";

function ErrorBox({ children }: { children: ReactNode }) {
  return (
    <Alert variant="destructive" className="wrap-anywhere">
      <CircleAlert aria-hidden="true" />
      <AlertDescription className="flex flex-col items-start gap-2 [&_p:not(:last-child)]:mb-0">
        {children}
      </AlertDescription>
    </Alert>
  );
}

/** What a refused approval shows: the server's message and hint, and each
 * refused brief by name, with how to read it again. */
export function ApproveError({ failure }: { failure: ApproveFailure }) {
  const stale = failure.refused.length > 0 || failure.code === "BRIEF_PAGE_STALE";
  return (
    <ErrorBox>
      <p>{failure.message}</p>
      {failure.refused.length > 0 ? (
        <ul className="list-disc ps-4">
          {failure.refused.map((one, index) => (
            <li key={index} data-change={one.changeId}>
              <strong>{one.changeId}</strong>
              {` ${one.code}: ${one.message}`}
            </li>
          ))}
        </ul>
      ) : null}
      {failure.hint ? <p className="text-muted-foreground">{failure.hint}</p> : null}
      {stale ? (
        <Button variant="outline" size="sm" onPress={() => window.location.reload()}>
          Reload the page
        </Button>
      ) : null}
    </ErrorBox>
  );
}

/** The request itself failed: nothing came back to read. */
export function RequestError({ reason }: { reason: string }) {
  return (
    <ErrorBox>
      <p>{`The request failed: ${reason}`}</p>
    </ErrorBox>
  );
}

export interface ApproveFormProps {
  selected: number;
  by: string;
  note: string;
  isBusy: boolean;
  onByChange: (by: string) => void;
  onNoteChange: (note: string) => void;
  onSubmit: () => void;
  /** What the last request answered, if it did not approve. */
  message: ReactNode;
  messageRef?: Ref<HTMLDivElement>;
}

/** The one form that approves every selected brief. */
export function ApproveForm({
  selected,
  by,
  note,
  isBusy,
  onByChange,
  onNoteChange,
  onSubmit,
  message,
  messageRef,
}: ApproveFormProps) {
  return (
    <form
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <Card>
        <CardContent className="@container flex flex-col gap-3">
          <p role="status" className="font-semibold">
            {selectionText(selected)}
          </p>
          <div className="grid gap-3 @lg:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
            <TextField
              label="Your name"
              name="by"
              autoComplete="off"
              maxLength={200}
              value={by}
              onChange={onByChange}
            />
            <TextField
              label="Your answer"
              name="note"
              autoComplete="off"
              maxLength={2000}
              value={note}
              onChange={onNoteChange}
            />
          </div>
          <Button
            type="submit"
            className="self-start"
            isPending={isBusy}
            // While it is pending it takes no press, and stays enabled so that it keeps the focus.
            isDisabled={!isBusy && approveDisabled(selected, by, note, isBusy)}
          >
            Approve selected
          </Button>
        </CardContent>
      </Card>
      <div ref={messageRef} role="status" tabIndex={-1} className="not-empty:mt-3">
        {message}
      </div>
    </form>
  );
}
