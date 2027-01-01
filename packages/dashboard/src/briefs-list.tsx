import { cn, GlideHeight, Presence } from "@rhodeve/rhei-ui";
import { Check, Lock } from "lucide-react";
import { useId } from "react";
import { briefTitleId, RefusedBadge } from "./briefs-card";
import { approvableText, blockedText, type Brief } from "./briefs-render";
import { Leaving } from "./coming-going";

const CAN_BE_APPROVED = " can be approved";

/**
 * Which of the waiting briefs can be approved: one line each, leading to its card. A refused brief is not one of them
 * until the page is loaded again. The line of an approved brief leaves with its card.
 */
export function BriefList({
  briefs,
  approved,
  refused,
}: {
  /** Every brief the page was loaded with. */
  briefs: Brief[];
  approved: ReadonlySet<string>;
  refused: ReadonlySet<string>;
}) {
  const titleId = useId();
  const waiting = briefs.filter((brief) => !approved.has(brief.changeId));
  const isReady = (brief: Brief) => brief.approvable && !refused.has(brief.changeId);
  return (
    <div data-overview className="flex flex-col gap-1 text-xs/5">
      <p id={titleId} className="font-semibold">
        {approvableText(waiting.filter(isReady).length, waiting.length)}
      </p>
      <ul aria-labelledby={titleId}>
        {briefs.map((brief) => {
          const ready = isReady(brief);
          const Mark = brief.approvable ? Check : Lock;
          return (
            // Its place stays in the list, empty: nobody is told of it.
            <li key={brief.changeId} aria-hidden={approved.has(brief.changeId) || undefined}>
              <Leaving hasLeft={approved.has(brief.changeId)}>
                {/* A badge that takes a line of its own opens it. */}
                <GlideHeight>
                  {/* The room a finger needs is between the rows, so a reason stays right under its link. */}
                  <div
                    data-change={brief.changeId}
                    className="flex items-start gap-2 pointer-coarse:py-2.5"
                  >
                    {/* The mark stands in the middle of the link's line; a refused brief has its badge instead. */}
                    <span className="flex h-6 w-3 items-center">
                      <Presence
                        as="span"
                        kind="fade"
                        shouldCollapse={false}
                        isVisible={ready || !brief.approvable}
                      >
                        <Mark
                          aria-hidden="true"
                          className={cn(
                            "size-3 shrink-0",
                            brief.approvable ? "text-success" : "text-muted-foreground",
                          )}
                        />
                      </Presence>
                    </span>
                    <div className="flex min-w-0 flex-wrap items-center gap-x-2">
                      <a
                        href={`#${briefTitleId(brief.changeId)}`}
                        className="relative inline-flex min-h-6 items-center wrap-anywhere pointer-coarse:after:absolute pointer-coarse:after:inset-x-0 pointer-coarse:after:-inset-y-2.5"
                      >
                        {brief.changeId}
                      </a>
                      {ready ? <span className="sr-only">{CAN_BE_APPROVED}</span> : null}
                      <RefusedBadge isVisible={refused.has(brief.changeId)} />
                      {brief.approvable ? null : (
                        <span className="text-destructive">{blockedText(brief)}</span>
                      )}
                    </div>
                  </div>
                </GlideHeight>
              </Leaving>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
