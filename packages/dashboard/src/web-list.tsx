import {
  Badge,
  Button,
  Card,
  CardContent,
  EmptyState,
  InlineCode,
  LinkButton,
  pageCountFor,
  Pagination,
  Swap,
} from "@rhodeve/rhei-ui";
import {
  Ban,
  ChevronRight,
  CircleCheck,
  CirclePause,
  Clock,
  ClockAlert,
  OctagonX,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";
import { langOf } from "./briefs-render";
import { openAgain, type BriefList, type BriefRow, type BriefStatus, type Me } from "./web-api";
import { Notice } from "./web-notice";
import { TARGET } from "./web-target";
import { count, day, findingsText, listed, STATUS_WORDS } from "./web-view";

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
  if (repositories.length === 0)
    return (
      <EmptyState
        size="page"
        title="No repository yet"
        description="Repositories of this server show up here. Ask whoever runs it to add one."
        action={<Button onPress={openAgain}>Reload</Button>}
      />
    );
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-xl/7 font-semibold">Repositories</h1>
        <LinkButton href="/web/board" variant="outline" size="sm" className="no-underline">
          Portfolio board
        </LinkButton>
      </div>
      <ul className="flex flex-col gap-2">
        {repositories.map((repository) => (
          <li key={repository}>
            <a
              className={`underline underline-offset-2 ${TARGET}`}
              href={repositoryHref(repository)}
            >
              {repository}
            </a>
          </li>
        ))}
      </ul>
    </div>
  );
}

const PAGE_SIZE = 20;

/** The groups of the list, in the order [`listed`] puts their rows. */
const GROUPS: { key: string; heading?: string; holds: (status: BriefStatus) => boolean }[] = [
  // the page's own heading is over what waits
  { key: "waiting", holds: waits },
  { key: "approved", heading: "Approved", holds: (status) => status === "approved" },
  {
    key: "other",
    heading: "Other briefs",
    holds: (status) => !waits(status) && status !== "approved",
  },
];

function waits(status: BriefStatus): boolean {
  return status === "waiting" || status === "edited";
}

/** The page of the list the address names. */
function addressedPage(): number {
  return Number(new URLSearchParams(window.location.search).get("page")) || 1;
}

function Row({ repository, row }: { repository: string; row: BriefRow }) {
  const title = row.title ?? row.change;
  // the heading over what waits already says it
  const badge = row.status !== "waiting";
  const findings =
    row.openFindings > 0
      ? findingsText(row.openFindings, row.openBlockers, row.openShouldFix)
      : undefined;
  const approval =
    row.status === "approved" && row.approver
      ? `Approved by ${row.approver}${row.at ? `, ${day(row.at)}` : ""}`
      : undefined;
  return (
    <li data-change={row.change} className="@container py-1 first:pt-0 last:pb-0">
      {/* the whole row opens the change */}
      <a
        className="group flex min-h-target items-center gap-3 py-1 no-underline"
        href={changeHref(repository, row.change)}
      >
        {/* in a wide row what stands about the brief goes beside its name, in the free width */}
        <span className="flex min-w-0 flex-1 flex-col gap-1 wrap-anywhere @xl:flex-row @xl:items-center @xl:justify-between @xl:gap-4">
          <span className="flex min-w-0 flex-col gap-1">
            <span
              lang={langOf(title)}
              className="text-base font-medium underline-offset-2 group-hover:underline @3xl:text-sm"
            >
              {title}
            </span>
            <span className="text-xs text-muted-foreground">
              <InlineCode>{row.change}</InlineCode>
            </span>
          </span>
          {badge || findings || approval ? (
            <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground @xl:justify-end">
              {badge ? <StatusBadge status={row.status} /> : null}
              {findings ? <span>{findings}</span> : null}
              {approval ? <span>{approval}</span> : null}
            </span>
          ) : null}
        </span>
        <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
      </a>
    </li>
  );
}

/** The briefs of one repository, one row each: what waits for an answer first, then page by page. */
export function Briefs({ repository, me, list }: { repository: string; me: Me; list: BriefList }) {
  const [asked, setAsked] = useState(addressedPage);
  const rows = listed(list.briefs);
  const page = Math.min(Math.max(1, asked), pageCountFor(rows.length, PAGE_SIZE));
  const shown = rows.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);
  const waiting = rows.filter((row) => waits(row.status)).length;
  const incomplete = list.complete ? null : (
    <Notice
      tone="warning"
      message="Some briefs cannot be read now."
      next={{ label: "Reload", onPress: openAgain }}
      variant="outline"
    />
  );

  function turn(next: number): void {
    history.replaceState(null, "", next === 1 ? window.location.pathname : `?page=${next}`);
    setAsked(next);
    window.scrollTo(0, 0);
  }

  if (rows.length === 0)
    return (
      <>
        {incomplete}
        <EmptyState
          size="page"
          title="No brief yet"
          description="A brief written for this repository shows up here to be read and approved."
          action={
            <LinkButton href="/web/" variant="outline" className="no-underline">
              All repositories
            </LinkButton>
          }
        />
      </>
    );
  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl/7 font-semibold wrap-anywhere">
        {waiting > 0
          ? `${count(waiting, "brief")} waiting for ${me.mayApprove ? "you" : "approval"}`
          : "Nothing waiting for approval"}
      </h1>
      {incomplete}
      {/* a turned page crosses the rows of the one before */}
      <Swap view={String(page)}>
        <div className="flex flex-col gap-4">
          {GROUPS.map(({ key, heading, holds }) => {
            const group = shown.filter((row) => holds(row.status));
            if (group.length === 0) return null;
            return (
              <section key={key} data-group={key} className="flex flex-col gap-2">
                {heading ? <h2 className="text-base/6 font-semibold">{heading}</h2> : null}
                <Card>
                  <CardContent>
                    <ul className="flex flex-col divide-y">
                      {group.map((row) => (
                        <Row key={row.change} repository={repository} row={row} />
                      ))}
                    </ul>
                  </CardContent>
                </Card>
              </section>
            );
          })}
        </div>
      </Swap>
      {rows.length > PAGE_SIZE ? (
        <Pagination page={page} pageSize={PAGE_SIZE} total={rows.length} onPageChange={turn} />
      ) : null}
    </div>
  );
}
