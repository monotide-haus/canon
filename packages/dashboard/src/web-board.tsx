import {
  Badge,
  Button,
  Card,
  CardContent,
  EmptyState,
  InlineCode,
  LinkButton,
  ScrollArea,
  SearchField,
} from "@rhodeve/rhei-ui";
import {
  BookOpen,
  ChevronRight,
  CircleAlert,
  CircleCheck,
  Clock,
  OctagonX,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { langOf } from "./briefs-render";
import {
  readPortfolioBoard,
  readRepoBoard,
  readVaultResearch,
  type BoardWork,
  type DailyWorkCount,
  type PortfolioBoard,
  type RepoBoard,
  type VaultResearchResponse,
  type WorkflowSkipSummary,
} from "./web-api";
import { repositoryHref } from "./web-list";
import { Notice } from "./web-notice";
import { TARGET } from "./web-target";
import { count, day } from "./web-view";

export const portfolioBoardHref = () => "/web/board";

export const repoBoardHref = (repository: string) => `${repositoryHref(repository)}/board`;

const HEALTH_META: Record<
  string,
  { label: string; Mark: LucideIcon; tone: "success" | "warning" | "destructive" | "neutral" }
> = {
  ok: { label: "Healthy", Mark: CircleCheck, tone: "success" },
  degraded: { label: "Degraded", Mark: CircleAlert, tone: "warning" },
  at_risk: { label: "At risk", Mark: CircleAlert, tone: "warning" },
  blocked: { label: "Blocked", Mark: OctagonX, tone: "destructive" },
};

function HealthBadge({ health }: { health: string }) {
  const meta = HEALTH_META[health] ?? {
    label: health,
    Mark: Clock,
    tone: "neutral" as const,
  };
  const { Mark, tone, label } = meta;
  return (
    <Badge variant={tone === "neutral" ? "outline" : "soft"} tone={tone} data-health={health}>
      <Mark aria-hidden="true" data-icon="inline-start" />
      {label}
    </Badge>
  );
}

const PERIOD_OPTIONS = [
  { key: "", label: "All time" },
  { key: "7d", label: "7 days" },
  { key: "14d", label: "14 days" },
  { key: "30d", label: "30 days" },
] as const;

function PeriodFilter({
  since,
  busy,
  onSelect,
}: {
  since: string;
  busy: boolean;
  onSelect: (next: string) => void;
}) {
  return (
    <div role="group" aria-label="Period filter" className="flex flex-wrap gap-1.5">
      {PERIOD_OPTIONS.map((option) => (
        <Button
          key={option.key || "all"}
          size="sm"
          variant={since === option.key ? "default" : "outline"}
          isDisabled={busy}
          onPress={() => onSelect(option.key)}
        >
          {option.label}
        </Button>
      ))}
    </div>
  );
}

function DailyActivitySection({ daily }: { daily: DailyWorkCount[] }) {
  const recent = useMemo(() => [...daily].reverse().slice(0, 14), [daily]);
  const maxVal = useMemo(
    () => Math.max(1, ...recent.map((row) => Math.max(row.opened, row.closed))),
    [recent],
  );
  if (recent.length === 0) return null;
  return (
    <section aria-label="Daily work activity" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base/6 font-semibold">Daily opened and closed</h2>
        <span className="text-xs text-muted-foreground">UTC date, most recent first</span>
      </div>
      <Card>
        <CardContent className="py-3">
          <ScrollArea axis="x">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b text-muted-foreground">
                  <th scope="col" className="py-2 pr-4 font-medium">
                    Date
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Opened
                  </th>
                  <th scope="col" className="py-2 pr-4 text-right font-medium">
                    Closed
                  </th>
                  <th scope="col" className="w-full py-2 font-medium">
                    Activity
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y">
                {recent.map((row) => {
                  const openPct = Math.round((row.opened / maxVal) * 100);
                  const closePct = Math.round((row.closed / maxVal) * 100);
                  return (
                    <tr key={row.date} data-daily-date={row.date}>
                      <td className="py-2 pr-4 font-mono whitespace-nowrap">{row.date}</td>
                      <td className="py-2 pr-4 text-right tabular-nums whitespace-nowrap">
                        {row.opened}
                      </td>
                      <td className="py-2 pr-4 text-right tabular-nums whitespace-nowrap">
                        {row.closed}
                      </td>
                      <td className="py-2">
                        <div className="flex flex-col gap-1" aria-hidden="true">
                          <div className="h-1.5 w-full rounded-full bg-muted">
                            <div
                              className="h-full rounded-full bg-primary/60"
                              style={{ width: `${openPct}%` }}
                            />
                          </div>
                          <div className="h-1.5 w-full rounded-full bg-muted">
                            <div
                              className="h-full rounded-full bg-primary"
                              style={{ width: `${closePct}%` }}
                            />
                          </div>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </ScrollArea>
        </CardContent>
      </Card>
    </section>
  );
}

function WorkflowSkipsSection({
  skips,
  showRepo,
}: {
  skips: WorkflowSkipSummary[];
  showRepo: boolean;
}) {
  if (skips.length === 0) return null;
  return (
    <section aria-label="Workflow skips" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base/6 font-semibold">Workflow skips</h2>
        <span className="text-xs text-muted-foreground tabular-nums">
          {count(skips.length, "skip")}
        </span>
      </div>
      <Card>
        <CardContent className="py-3">
          <ScrollArea axis="x">
            <table className="w-full border-collapse text-left text-xs">
              <thead>
                <tr className="border-b text-muted-foreground">
                  {showRepo ? (
                    <th scope="col" className="py-2 pr-3 font-medium">
                      Repository
                    </th>
                  ) : null}
                  <th scope="col" className="py-2 pr-3 font-medium">
                    Change / Step
                  </th>
                  <th scope="col" className="py-2 pr-3 font-medium">
                    Actor
                  </th>
                  <th scope="col" className="py-2 pr-3 font-medium">
                    Rationale
                  </th>
                  <th scope="col" className="py-2 text-right font-medium">
                    Recorded
                  </th>
                </tr>
              </thead>
              <tbody className="divide-y">
                {skips.map((skip, index) => (
                  <tr key={`${skip.repo ?? ""}-${skip.change}-${skip.step}-${index}`}>
                    {showRepo ? (
                      <td className="py-2 pr-3 whitespace-nowrap">
                        {skip.repo ? (
                          <a
                            className={`underline underline-offset-2 ${TARGET}`}
                            href={repoBoardHref(skip.repo)}
                          >
                            {skip.repo}
                          </a>
                        ) : (
                          "-"
                        )}
                      </td>
                    ) : null}
                    <td className="py-2 pr-3">
                      <div className="flex flex-col gap-0.5">
                        <InlineCode>{skip.change}</InlineCode>
                        <span className="text-muted-foreground">
                          {`${skip.workflow} · ${skip.step}`}
                        </span>
                      </div>
                    </td>
                    <td className="py-2 pr-3 whitespace-nowrap">
                      <InlineCode>{skip.actor}</InlineCode>
                    </td>
                    <td
                      lang={skip.rationale ? langOf(skip.rationale) : undefined}
                      className="py-2 pr-3 wrap-anywhere"
                    >
                      {skip.rationale ?? "No rationale recorded"}
                    </td>
                    <td className="py-2 text-right whitespace-nowrap text-muted-foreground tabular-nums">
                      {day(skip.at)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollArea>
        </CardContent>
      </Card>
    </section>
  );
}

function VaultResearchSection({ initialQuery = "" }: { initialQuery?: string }) {
  const [query, setQuery] = useState(initialQuery);
  const [state, setState] = useState<VaultResearchResponse | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    const timer = setTimeout(() => {
      void readVaultResearch(query, 15).then(
        (response) => {
          if (!cancelled) {
            setState(response);
            setLoading(false);
          }
        },
        () => {
          if (!cancelled) {
            setState({
              configured: true,
              total: 0,
              items: [],
              error: "Could not load Vault research index.",
            });
            setLoading(false);
          }
        },
      );
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query]);

  if (state && !state.configured) return null;

  return (
    <section aria-label="Vault research" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex items-center gap-2">
          <BookOpen aria-hidden="true" className="size-4 text-muted-foreground" />
          <h2 className="text-base/6 font-semibold">Vault research</h2>
          {state && !state.error ? (
            <span className="text-xs text-muted-foreground tabular-nums">
              {count(state.total, "document")}
            </span>
          ) : null}
        </div>
        <SearchField
          label="Filter vault research"
          value={query}
          className="w-full max-w-xs"
          onChange={setQuery}
        />
      </div>
      {state?.error ? (
        <Notice tone="warning" variant="outline" message={state.error} />
      ) : state && state.items.length === 0 && !loading ? (
        <Card>
          <CardContent className="py-4 text-xs text-muted-foreground">
            {query.trim()
              ? "No Vault document matches this filter."
              : "No Vault research documents returned."}
          </CardContent>
        </Card>
      ) : state ? (
        <Card>
          <CardContent className="py-2">
            <ul className="flex flex-col divide-y">
              {state.items.map((item) => (
                <li
                  key={`${item.id}-${item.path ?? item.title}`}
                  data-vault-doc={item.id}
                  className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-1 last:pb-1"
                >
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5 wrap-anywhere">
                    <span lang={langOf(item.title)} className="text-sm font-medium">
                      {item.title}
                    </span>
                    <span className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                      <InlineCode>{item.id}</InlineCode>
                      {item.kind ? <span>{item.kind}</span> : null}
                      {item.path ? <span className="truncate">{item.path}</span> : null}
                    </span>
                  </div>
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    {item.status ? (
                      <Badge variant="outline" tone="neutral">
                        {item.status}
                      </Badge>
                    ) : null}
                    {item.updatedAt ? (
                      <span className="whitespace-nowrap tabular-nums">{day(item.updatedAt)}</span>
                    ) : null}
                  </div>
                </li>
              ))}
            </ul>
          </CardContent>
        </Card>
      ) : null}
    </section>
  );
}

export function PortfolioBoardPage({ initial }: { initial: PortfolioBoard }) {
  const [board, setBoard] = useState(initial);
  const [since, setSince] = useState(initial.since ?? "");
  const [busy, setBusy] = useState(false);
  const [reloadError, setReloadError] = useState<string | null>(null);

  async function selectPeriod(next: string): Promise<void> {
    setSince(next);
    setBusy(true);
    setReloadError(null);
    try {
      const updated = await readPortfolioBoard(next || undefined);
      setBoard(updated);
    } catch (error) {
      setReloadError(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="text-xl/7 font-semibold">Portfolio board</h1>
          <p className="text-xs text-muted-foreground tabular-nums">
            {`${count(board.summary.reposTotal, "repository")} · ${board.summary.reposHealthy} healthy · ${board.summary.worksOpen} open · ${board.summary.worksBlocked} blocked · ${board.summary.waitingOnOperator} waiting · updated ${day(board.asOf)}`}
          </p>
        </div>
        <PeriodFilter since={since} busy={busy} onSelect={(next) => void selectPeriod(next)} />
      </div>

      {reloadError ? <Notice tone="warning" variant="outline" message={reloadError} /> : null}
      {board.errors.length > 0 ? (
        <Notice
          tone="warning"
          variant="outline"
          message={`${count(board.errors.length, "repository")} could not be read: ${board.errors.map((e) => e.repo).join(", ")}`}
        />
      ) : null}

      {board.repos.length === 0 ? (
        <EmptyState
          size="page"
          title="No repository board available"
          description="Readable repositories show their works, milestones, and blockers here."
          action={
            <LinkButton href="/web/" variant="outline" className="no-underline">
              All repositories
            </LinkButton>
          }
        />
      ) : (
        <section aria-label="Repositories overview" className="flex flex-col gap-2">
          <h2 className="text-base/6 font-semibold">Repositories</h2>
          <Card>
            <CardContent className="py-3">
              <ScrollArea axis="x">
                <table className="w-full border-collapse text-left text-xs">
                  <thead>
                    <tr className="border-b text-muted-foreground">
                      <th scope="col" className="py-2 pr-4 font-medium">
                        Repository
                      </th>
                      <th scope="col" className="py-2 pr-4 font-medium">
                        Health
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        Open
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        Blocked
                      </th>
                      <th scope="col" className="py-2 pr-4 text-right font-medium">
                        Milestones
                      </th>
                      <th scope="col" className="py-2 text-right font-medium">
                        Views
                      </th>
                    </tr>
                  </thead>
                  <tbody className="divide-y">
                    {board.repos.map((entry) => (
                      <tr key={entry.repo} data-board-repo={entry.repo}>
                        <td className="py-2.5 pr-4 font-medium whitespace-nowrap">
                          <a
                            className={`inline-flex items-center gap-1 underline-offset-2 hover:underline ${TARGET}`}
                            href={repoBoardHref(entry.repo)}
                          >
                            {entry.repo}
                            <ChevronRight
                              aria-hidden="true"
                              className="size-3.5 text-muted-foreground"
                            />
                          </a>
                        </td>
                        <td className="py-2.5 pr-4 whitespace-nowrap">
                          <HealthBadge health={entry.health} />
                        </td>
                        <td className="py-2.5 pr-4 text-right tabular-nums">
                          {entry.summary.worksOpen ?? 0}
                        </td>
                        <td className="py-2.5 pr-4 text-right tabular-nums">
                          {entry.summary.worksBlocked ?? 0}
                        </td>
                        <td className="py-2.5 pr-4 text-right tabular-nums whitespace-nowrap">
                          {`${entry.summary.milestonesDone ?? 0} / ${entry.summary.milestonesTotal ?? 0}`}
                        </td>
                        <td className="py-2.5 text-right whitespace-nowrap">
                          <a
                            className={`underline underline-offset-2 text-muted-foreground hover:text-foreground ${TARGET}`}
                            href={repositoryHref(entry.repo)}
                          >
                            Briefs
                          </a>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </ScrollArea>
            </CardContent>
          </Card>
        </section>
      )}

      {board.waitingOnOperator.length > 0 ? (
        <section aria-label="Waiting on operator" className="flex flex-col gap-2">
          <h2 className="text-base/6 font-semibold">Waiting on operator</h2>
          <Card>
            <CardContent className="py-2">
              <ul className="flex flex-col divide-y text-xs">
                {board.waitingOnOperator.map((item, idx) => (
                  <li
                    key={`${item.repo ?? ""}-${item.workId ?? idx}`}
                    className="flex flex-wrap items-baseline justify-between gap-2 py-2 first:pt-1 last:pb-1"
                  >
                    <span className="wrap-anywhere">
                      {item.question ?? item.summary ?? item.title ?? item.workId}
                    </span>
                    <span className="flex items-center gap-2 text-muted-foreground">
                      {item.workId ? <InlineCode>{item.workId}</InlineCode> : null}
                      {item.repo ? <span>{item.repo}</span> : null}
                    </span>
                  </li>
                ))}
              </ul>
            </CardContent>
          </Card>
        </section>
      ) : null}

      <DailyActivitySection daily={board.daily ?? []} />
      <WorkflowSkipsSection skips={board.workflowSkips ?? []} showRepo />
      <VaultResearchSection />
    </div>
  );
}

const WORK_FILTERS = [
  { key: "open", label: "Open" },
  { key: "blocked", label: "Blocked" },
  { key: "closed", label: "Closed" },
  { key: "all", label: "All" },
] as const;

function workAlerts(work: BoardWork): string[] {
  const alerts: string[] = [];
  if (work.emptyEvidenceClose) alerts.push("Empty evidence close");
  if (work.unverifiedLink) alerts.push("Unverified link");
  if (work.unknownActivity) alerts.push("Unknown activity");
  if (work.directiveBackrefMissing) alerts.push("Directive backref missing");
  return alerts;
}

export function RepoBoardPage({ repository, initial }: { repository: string; initial: RepoBoard }) {
  const [board, setBoard] = useState(initial);
  const [since, setSince] = useState("");
  const [busy, setBusy] = useState(false);
  const [reloadError, setReloadError] = useState<string | null>(null);
  const [filter, setFilter] = useState<string>("open");
  const [query, setQuery] = useState("");

  async function selectPeriod(next: string): Promise<void> {
    setSince(next);
    setBusy(true);
    setReloadError(null);
    try {
      const updated = await readRepoBoard(repository, next || undefined);
      setBoard(updated);
    } catch (error) {
      setReloadError(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }

  const filteredWorks = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return board.works.filter((work) => {
      const isBlocked =
        work.state === "open" &&
        (work.overdue.length > 0 || work.openAsks.length > 0 || work.waits.length > 0);
      if (filter === "open" && work.state !== "open") return false;
      if (filter === "blocked" && !isBlocked) return false;
      if (filter === "closed" && work.state !== "closed") return false;
      if (!needle) return true;
      return (
        work.id.toLowerCase().includes(needle) ||
        (work.title?.toLowerCase().includes(needle) ?? false) ||
        (work.holder?.actor.toLowerCase().includes(needle) ?? false) ||
        (work.receiver?.toLowerCase().includes(needle) ?? false)
      );
    });
  }, [board.works, filter, query]);

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="text-xl/7 font-semibold">Board</h1>
            <HealthBadge health={board.health} />
          </div>
          <p className="text-xs text-muted-foreground tabular-nums">
            {`${board.summary.worksOpen} open · ${board.summary.worksBlocked} blocked · ${board.summary.worksClosed} closed · milestones ${board.summary.milestonesDone}/${board.summary.milestonesTotal} · ${board.summary.openAsks} open asks · updated ${day(board.asOf)}`}
          </p>
        </div>
        <PeriodFilter since={since} busy={busy} onSelect={(next) => void selectPeriod(next)} />
      </div>

      {reloadError ? <Notice tone="warning" variant="outline" message={reloadError} /> : null}

      {board.blockers.length > 0 ? (
        <section aria-label="Blockers" className="flex flex-col gap-2">
          <h2 className="text-base/6 font-semibold">Blockers</h2>
          <Card>
            <CardContent className="py-2">
              <ul className="flex flex-col divide-y text-xs">
                {board.blockers.map((blocker, idx) => (
                  <li
                    key={`${blocker.source ?? ""}-${blocker.id ?? idx}`}
                    className="flex flex-wrap items-baseline justify-between gap-2 py-2 first:pt-1 last:pb-1"
                  >
                    <span className="wrap-anywhere">{blocker.summary ?? blocker.id}</span>
                    <span className="flex items-center gap-2 text-muted-foreground">
                      {blocker.source ? (
                        <Badge variant="outline" tone="neutral">
                          {blocker.source}
                        </Badge>
                      ) : null}
                      {blocker.id ? <InlineCode>{blocker.id}</InlineCode> : null}
                    </span>
                  </li>
                ))}
              </ul>
            </CardContent>
          </Card>
        </section>
      ) : null}

      <DailyActivitySection daily={board.daily ?? []} />

      <section aria-label="Works" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <div className="flex flex-col gap-1">
            <h2 className="text-base/6 font-semibold">Works</h2>
            <span className="text-xs text-muted-foreground tabular-nums">
              {`${filteredWorks.length} of ${count(board.works.length, "work")}`}
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <SearchField
              label="Filter works"
              value={query}
              className="w-full max-w-xs"
              onChange={setQuery}
            />
            <div role="group" aria-label="Filter by state" className="flex flex-wrap gap-1.5">
              {WORK_FILTERS.map((opt) => (
                <Button
                  key={opt.key}
                  size="sm"
                  variant={filter === opt.key ? "default" : "outline"}
                  onPress={() => setFilter(opt.key)}
                >
                  {opt.label}
                </Button>
              ))}
            </div>
          </div>
        </div>

        {filteredWorks.length === 0 ? (
          <EmptyState
            size="fill"
            title="No matching works"
            description="No work matches the selected state and search filter."
            action={
              <Button
                variant="outline"
                onPress={() => {
                  setFilter("all");
                  setQuery("");
                }}
              >
                Show all works
              </Button>
            }
          />
        ) : (
          <Card>
            <CardContent className="py-2">
              <ul className="flex flex-col divide-y">
                {filteredWorks.slice(0, 50).map((work) => {
                  const alerts = workAlerts(work);
                  const title = work.title ?? work.id;
                  return (
                    <li
                      key={work.id}
                      data-work={work.id}
                      className="flex flex-col gap-1.5 py-2.5 first:pt-1 last:pb-1 wrap-anywhere"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span lang={langOf(title)} className="text-sm font-medium">
                          {title}
                        </span>
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Badge
                            variant={work.state === "closed" ? "soft" : "outline"}
                            tone={work.state === "closed" ? "success" : "neutral"}
                          >
                            {work.state}
                          </Badge>
                          {work.kind ? (
                            <Badge variant="outline" tone="neutral">
                              {work.kind}
                            </Badge>
                          ) : null}
                          {work.overdue.length > 0 ? (
                            <Badge variant="soft" tone="destructive">
                              {`${work.overdue.length} overdue`}
                            </Badge>
                          ) : null}
                        </div>
                      </div>
                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                        <InlineCode>{work.id}</InlineCode>
                        {work.holder ? <span>{`held by ${work.holder.actor}`}</span> : null}
                        {!work.holder && work.receiver ? (
                          <span>{`to ${work.receiver}`}</span>
                        ) : null}
                        {work.closedAt ? (
                          <span className="tabular-nums">{`closed ${day(work.closedAt)}`}</span>
                        ) : work.openedAt ? (
                          <span className="tabular-nums">{`opened ${day(work.openedAt)}`}</span>
                        ) : null}
                        {alerts.map((alert) => (
                          <Badge key={alert} variant="soft" tone="warning">
                            {alert}
                          </Badge>
                        ))}
                      </div>
                    </li>
                  );
                })}
              </ul>
              {filteredWorks.length > 50 ? (
                <p className="border-t pt-2 mt-1 text-xs text-muted-foreground tabular-nums">
                  {`Showing first 50 of ${filteredWorks.length} works. Refine the search filter to narrow results.`}
                </p>
              ) : null}
            </CardContent>
          </Card>
        )}
      </section>

      <WorkflowSkipsSection skips={board.workflowSkips ?? []} showRepo={false} />
      <VaultResearchSection initialQuery={repository.split("/")[1] ?? ""} />
    </div>
  );
}
