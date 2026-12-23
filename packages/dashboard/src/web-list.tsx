import { Badge, Card, CardContent, EmptyState, InlineAlert, InlineCode } from "@rhodeve/rhei-ui";
import {
  Ban,
  CircleCheck,
  CirclePause,
  Clock,
  ClockAlert,
  OctagonX,
  type LucideIcon,
} from "lucide-react";
import type { BriefList, BriefStatus } from "./web-api";
import { count, day, listed, STATUS_WORDS } from "./web-view";

// A state is its words and a mark beside them, never the colour alone.
const STATUS_MARKS: Record<
  BriefStatus,
  { Mark: LucideIcon; tone: "success" | "warning" | "destructive" | "neutral" }
> = {
  waiting: { Mark: Clock, tone: "warning" },
  edited: { Mark: ClockAlert, tone: "warning" },
  approved: { Mark: CircleCheck, tone: "success" },
  deferred: { Mark: CirclePause, tone: "neutral" },
  dropped: { Mark: Ban, tone: "neutral" },
  unreadable: { Mark: OctagonX, tone: "destructive" },
};

export function StatusBadge({ status }: { status: BriefStatus }) {
  const { Mark, tone } = STATUS_MARKS[status];
  return (
    <Badge variant={tone === "neutral" ? "outline" : "soft"} tone={tone} data-status={status}>
      <Mark aria-hidden="true" data-icon="inline-start" />
      {STATUS_WORDS[status]}
    </Badge>
  );
}

export const repositoryHref = (repository: string) =>
  `/web/${repository.split("/").map(encodeURIComponent).join("/")}`;

export const changeHref = (repository: string, change: string) =>
  `${repositoryHref(repository)}/changes/${encodeURIComponent(change)}`;

export function Repositories({ repositories }: { repositories: string[] }) {
  return (
    <main className="flex flex-col gap-4">
      <h1 className="text-lg/7 font-semibold">Repositories</h1>
      {repositories.length === 0 ? (
        <EmptyState title="No repository yet" />
      ) : (
        <ul className="flex flex-col gap-2">
          {repositories.map((repository) => (
            <li key={repository}>
              <a className="underline underline-offset-2" href={repositoryHref(repository)}>
                {repository}
              </a>
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}

/** The briefs of one repository, one row each: what waits for an answer first. */
export function Briefs({ repository, list }: { repository: string; list: BriefList }) {
  return (
    <main className="flex flex-col gap-4">
      <h1 className="text-xl/7 font-semibold wrap-anywhere">{repository}</h1>
      {list.complete ? null : (
        <InlineAlert tone="warning" message="Some briefs cannot be read now. Reload in a moment." />
      )}
      {list.briefs.length === 0 ? (
        <EmptyState title="No brief yet" />
      ) : (
        <Card>
          <CardContent>
            <ul className="flex flex-col divide-y">
              {listed(list.briefs).map((row) => (
                <li key={row.change} data-change={row.change} className="py-1 first:pt-0 last:pb-0">
                  {/* the whole row opens the change */}
                  <a
                    className="group flex min-h-target flex-col justify-center gap-1 py-1 no-underline sm:flex-row sm:items-center sm:justify-between sm:gap-3"
                    href={changeHref(repository, row.change)}
                  >
                    <span className="flex min-w-0 flex-col wrap-anywhere">
                      <span className="text-base font-medium underline-offset-2 group-hover:underline md:text-sm">
                        {row.title ?? row.change}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        <InlineCode>{row.change}</InlineCode>
                        {row.status === "approved" && row.approver
                          ? ` approved by ${row.approver}${row.at ? `, ${day(row.at)}` : ""}`
                          : ""}
                      </span>
                    </span>
                    <span className="flex shrink-0 flex-wrap items-center gap-2">
                      {row.openFindings > 0 ? (
                        <span className="text-xs text-muted-foreground">
                          {count(row.openFindings, "open finding")}
                        </span>
                      ) : null}
                      <StatusBadge status={row.status} />
                    </span>
                  </a>
                </li>
              ))}
            </ul>
          </CardContent>
        </Card>
      )}
    </main>
  );
}
