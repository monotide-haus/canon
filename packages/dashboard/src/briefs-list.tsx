import { cn } from "@rhodeve/rhei-ui";
import { Check, Lock } from "lucide-react";
import { useId } from "react";
import { briefTitleId, RefusedBadge } from "./briefs-card";
import { approvableText, blockedText, type Brief } from "./briefs-render";

/** Which of the waiting briefs can be approved: one line each, leading to its card. One brief needs no list. */
export function BriefList({ briefs, refused }: { briefs: Brief[]; refused: ReadonlySet<string> }) {
  const titleId = useId();
  if (briefs.length < 2) return null;
  return (
    <div data-overview className="flex flex-col gap-1 text-xs/5">
      <p id={titleId} className="font-semibold">
        {approvableText(briefs)}
      </p>
      <ul aria-labelledby={titleId}>
        {briefs.map((brief) => {
          const Mark = brief.approvable ? Check : Lock;
          return (
            // The room a finger needs is between the rows, so a reason stays right under its link.
            <li
              key={brief.changeId}
              data-change={brief.changeId}
              className="flex items-start gap-2 pointer-coarse:py-2.5"
            >
              {/* The mark stands in the middle of the link's line. */}
              <span className="flex h-6 items-center">
                <Mark
                  aria-hidden="true"
                  className={cn(
                    "size-3 shrink-0",
                    brief.approvable ? "text-success" : "text-muted-foreground",
                  )}
                />
              </span>
              <div className="flex min-w-0 flex-wrap items-center gap-x-2">
                <a
                  href={`#${briefTitleId(brief.changeId)}`}
                  className="relative inline-flex min-h-6 items-center wrap-anywhere pointer-coarse:after:absolute pointer-coarse:after:inset-x-0 pointer-coarse:after:-inset-y-2.5"
                >
                  {brief.changeId}
                </a>
                {refused.has(brief.changeId) ? <RefusedBadge /> : null}
                {brief.approvable ? null : (
                  <span className="text-destructive">{blockedText(brief)}</span>
                )}
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
