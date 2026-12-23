import { Alert, AlertDescription, Button, Presence, TextField } from "@rhodeve/rhei-ui";
import { CircleAlert } from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";
import {
  approveDisabled,
  selectionText,
  stillNeededText,
  type ApproveFailure,
} from "./briefs-render";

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

/**
 * What arrives one after another while the page is open: each opens its own room, and one that goes leaves with its
 * own words. The place of the next one is there before it, which is what makes it an arrival.
 */
export function Arrivals({
  count,
  kind = "rise",
  children,
}: {
  count: number;
  /** `fade` around a part that rises by itself, such as `Alert`. */
  kind?: "rise" | "fade";
  children: (index: number) => { isVisible: boolean; content: ReactNode };
}) {
  return Array.from({ length: count + 1 }, (_, index) => {
    const one = index < count ? children(index) : null;
    return (
      <Presence key={index} kind={kind} isVisible={one?.isVisible ?? false}>
        {one?.content}
      </Presence>
    );
  });
}

/** What a refused approval shows: what happened, each refused brief by name in the server's words, its hint, and
 * how to read the briefs again. */
export function ApproveError({ failure }: { failure: ApproveFailure }) {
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
      {failure.refused.length > 0 ? (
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
  /** What each request that did not approve answered, in order. */
  messages: ReactNode[];
  /** The last of them still stands. */
  isMessageShown: boolean;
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
  messages,
  isMessageShown,
  messageRef,
}: ApproveFormProps) {
  const neededId = useId();
  const needed = stillNeededText(selected, by, note);
  return (
    <form
      autoComplete="off"
      className="@container p-2"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <div className="flex flex-col gap-3">
        <p role="status" className="text-xs font-semibold">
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
            // Read-only, not disabled: a field that sent the form keeps the focus.
            isReadOnly={isBusy}
          />
          <TextField
            label="Your answer"
            name="note"
            autoComplete="off"
            maxLength={2000}
            value={note}
            onChange={onNoteChange}
            isReadOnly={isBusy}
          />
        </div>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <Button
            type="submit"
            aria-describedby={needed ? neededId : undefined}
            isPending={isBusy}
            // While it is pending it takes no press, and stays enabled so that it keeps the focus.
            isDisabled={!isBusy && approveDisabled(selected, by, note, isBusy)}
          >
            Approve selected
          </Button>
          <p className="grid min-w-0 grow basis-48 text-xs/5 text-muted-foreground">
            {/* Holds the room of the longest line, so that nothing moves while the reader types. */}
            <span aria-hidden="true" className="invisible col-start-1 row-start-1">
              {stillNeededText(1, "", "")}
            </span>
            <Presence
              as="span"
              kind="fade"
              collapse={false}
              isVisible={needed !== ""}
              className="col-start-1 row-start-1"
            >
              <span id={neededId}>{needed}</span>
            </Presence>
          </p>
        </div>
      </div>
      {/* What comes here is an alert and announces itself. */}
      <Arrivals count={messages.length} kind="fade">
        {(index) => {
          const isLast = index === messages.length - 1;
          return {
            isVisible: isLast && isMessageShown,
            content: (
              <div className="pt-3">
                <div ref={isLast ? messageRef : undefined} tabIndex={-1} className="rounded-lg">
                  {messages[index]}
                </div>
              </div>
            ),
          };
        }}
      </Arrivals>
    </form>
  );
}
