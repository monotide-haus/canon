import {
  Badge,
  Button,
  Card,
  CardContent,
  EmptyState,
  InlineCode,
  KpiStrip,
  LinkButton,
  ScrollArea,
  SearchField,
  SplitBar,
  type KpiStripItem,
  type SplitBarPart,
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
  type BoardBurnup,
  type BoardDesign,
  type BoardDesignSection,
  type BoardWork,
  type DailyWorkCount,
  type PortfolioBoard,
  type ReferenceClassCalibration,
  type RepoBoard,
  type VaultResearchResponse,
  type WorkCalibrateReport,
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

function formatMinutes(minutes: number | undefined): string {
  if (minutes === undefined || !Number.isFinite(minutes) || minutes < 0) return "-";
  const rounded = Math.round(minutes);
  if (rounded < 60) return `${rounded}m`;
  const totalHours = Math.floor(rounded / 60);
  const mins = rounded % 60;
  if (totalHours < 24) return mins > 0 ? `${totalHours}h ${mins}m` : `${totalHours}h`;
  const days = Math.floor(totalHours / 24);
  const remHours = totalHours % 24;
  return remHours > 0 ? `${days}d ${remHours}h` : `${days}d`;
}

function formatTokens(tokens: number | undefined): string {
  if (tokens === undefined || !Number.isFinite(tokens)) return "-";
  if (tokens >= 1_000_000_000) return `${(tokens / 1_000_000_000).toFixed(2)}B`;
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  if (tokens >= 1_000) return `${Math.round(tokens / 1_000)}k`;
  return String(tokens);
}

function formatPercent(ratio: number | undefined): string {
  if (ratio === undefined || !Number.isFinite(ratio)) return "-";
  return `${Math.round(ratio * 100)}%`;
}

function calibrationStatusMeta(cls: ReferenceClassCalibration): {
  label: string;
  tone: "success" | "warning" | "neutral";
} {
  if (cls.status === "calibrated") return { label: "Calibrated", tone: "success" };
  if (cls.status === "low_confidence")
    return { label: `Low confidence (${cls.directPairedCount}/5)`, tone: "warning" };
  return { label: "Default 1/10", tone: "neutral" };
}

interface MilestoneTrackingTotals {
  total: number;
  done: number;
  late: number;
  onTime: number;
  onTimeJudged: number;
  missingTarget: number;
  retroactiveTarget: number;
}

function PlanActualOverview({
  burnup,
  milestones,
  worksOpen,
  worksBlocked,
  worksClosed,
  worksTotal,
  unestimatedOpen,
  calibration,
}: {
  burnup?: BoardBurnup;
  milestones: MilestoneTrackingTotals;
  worksOpen: number;
  worksBlocked: number;
  worksClosed: number;
  worksTotal: number;
  unestimatedOpen: number;
  calibration?: WorkCalibrateReport;
}) {
  const completedTotal = burnup ? burnup.completedBefore + burnup.completedInWindow : worksClosed;
  const scopeTotal = burnup ? burnup.totalScope : worksTotal;
  const scopePct = scopeTotal > 0 ? Math.round((completedTotal / scopeTotal) * 100) : 0;

  const onTimePct =
    milestones.onTimeJudged > 0
      ? Math.round((milestones.onTime / milestones.onTimeJudged) * 100)
      : undefined;

  const directPaired = calibration?.summary.directPairedRows ?? 0;
  const classesTotal = calibration?.summary.classesTotal ?? 0;
  const classesCalibrated = calibration?.summary.classesCalibrated ?? 0;

  const kpis: KpiStripItem[] = [
    {
      key: "scope",
      label: "Scope completed",
      value: scopeTotal > 0 ? `${completedTotal}/${scopeTotal}` : "0",
      delta: burnup ? `+${burnup.completedInWindow}` : undefined,
      trend: burnup && burnup.completedInWindow > 0 ? "up" : "flat",
      changeLabel: burnup ? `in window (${scopePct}%)` : `${scopePct}% overall`,
      bar: scopePct,
    },
    {
      key: "on-time",
      label: "Milestone on-time",
      value: onTimePct !== undefined ? `${onTimePct}%` : "No judged",
      delta:
        milestones.onTimeJudged > 0 ? `${milestones.onTime}/${milestones.onTimeJudged}` : undefined,
      trend: onTimePct === undefined ? "flat" : onTimePct >= 80 ? "up" : "down",
      changeLabel:
        milestones.missingTarget > 0
          ? `${milestones.missingTarget} open missing target`
          : `${milestones.done}/${milestones.total} done`,
      bar: onTimePct ?? 0,
    },
    {
      key: "open",
      label: "Open works",
      value: String(worksOpen),
      delta: worksBlocked > 0 ? `${worksBlocked} blocked` : "0 blocked",
      trend: worksBlocked > 0 ? "down" : "flat",
      changeLabel:
        unestimatedOpen > 0 ? `${unestimatedOpen} without raw estimate` : "all estimated",
    },
    {
      key: "calibration",
      label: "Calibration samples",
      value: directPaired > 0 ? `${directPaired} paired` : "Default 1/10",
      delta: classesTotal > 0 ? `${classesCalibrated}/${classesTotal} classes` : undefined,
      trend: classesCalibrated > 0 ? "up" : "flat",
      changeLabel:
        directPaired > 0
          ? `${calibration?.summary.directRows ?? 0} direct total`
          : "prior 0.10x active",
    },
  ];

  const burnupParts: SplitBarPart[] = burnup
    ? [
        { label: "Completed before", count: burnup.completedBefore, tone: "success" },
        { label: "Completed in window", count: burnup.completedInWindow, tone: "now" },
        { label: "Remaining", count: burnup.remaining, tone: "rest" },
      ]
    : [
        { label: "Closed", count: worksClosed, tone: "success" },
        { label: "Open", count: worksOpen, tone: "rest" },
      ];

  const missedCount = Math.max(0, milestones.onTimeJudged - milestones.onTime);
  const doneUnjudged = Math.max(0, milestones.done - milestones.onTimeJudged);
  const openWithTarget = Math.max(0, milestones.total - milestones.done - milestones.missingTarget);
  const milestoneParts: SplitBarPart[] = [
    { label: "On time", count: milestones.onTime, tone: "success" },
    {
      label: "Late or missed",
      count: missedCount + milestones.late,
      tone: "destructive",
    },
    {
      label: "No target or unjudged",
      count: doneUnjudged + milestones.missingTarget,
      tone: "quiet",
    },
    {
      label: "Open on schedule",
      count: Math.max(0, openWithTarget - milestones.late),
      tone: "rest",
    },
  ];

  return (
    <section aria-label="Plan vs actual tracking" className="flex flex-col gap-4">
      <KpiStrip items={kpis} locale="en" />
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card data-tracking-card="burnup">
          <CardContent className="flex flex-col gap-3 py-4">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <h2 className="text-sm font-semibold">Scope-separated burn-up</h2>
              {burnup ? (
                <div className="flex flex-wrap items-center gap-1.5 text-xs">
                  <Badge variant="outline" tone="neutral">
                    {`+${burnup.addedInWindow} added`}
                  </Badge>
                  <Badge variant="outline" tone="neutral">
                    {`-${burnup.droppedInWindow} dropped`}
                  </Badge>
                </div>
              ) : (
                <span className="text-xs text-muted-foreground">
                  Select a period for window delta
                </span>
              )}
            </div>
            <SplitBar parts={burnupParts} />
          </CardContent>
        </Card>

        <Card data-tracking-card="milestones">
          <CardContent className="flex flex-col gap-3 py-4">
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <h2 className="text-sm font-semibold">Milestone schedule fidelity</h2>
              <span className="text-xs text-muted-foreground tabular-nums">
                {milestones.retroactiveTarget > 0
                  ? `${milestones.retroactiveTarget} retroactive excluded`
                  : `${milestones.total} total`}
              </span>
            </div>
            <SplitBar parts={milestoneParts} />
          </CardContent>
        </Card>
      </div>
    </section>
  );
}

/** The groups of the design's list, in the order it is read, each with the number that counts it. */
const DESIGN_GROUPS = [
  {
    key: "text",
    label: "Text changed after build",
    number: "textChangedSince",
    variant: "soft",
    tone: "warning",
  },
  {
    key: "code",
    label: "Code changed after build",
    number: "codeChangedSince",
    variant: "soft",
    tone: "warning",
  },
  {
    key: "partly_built",
    label: "Partly built",
    number: "partlyBuilt",
    variant: "soft",
    tone: "neutral",
  },
  {
    key: "text_first",
    label: "Written only",
    number: "textFirst",
    variant: "outline",
    tone: "neutral",
  },
] as const;

const DESIGN_ROWS = 20;

function designGroup({ progress, textAhead }: BoardDesignSection) {
  if (progress !== "built") return progress;
  return textAhead?.length ? "text" : "code";
}

/** The line under a row's title: its document, and on a code row the first file that changed. */
function designWhere({ path, codeChanged = [] }: BoardDesignSection, group: string): string {
  const [file, ...more] = group === "code" ? codeChanged : [];
  const changed = file
    ? `${file.slice(file.lastIndexOf("/") + 1)}${more.length ? ` +${more.length}` : ""}`
    : undefined;
  return [path, changed].filter(Boolean).join(" · ");
}

function DesignSection({ design }: { design: BoardDesign }) {
  const [filter, setFilter] = useState<string>("all");
  const [query, setQuery] = useState("");
  const rows = useMemo(
    () =>
      DESIGN_GROUPS.flatMap((group) =>
        design.outOfStep
          .filter((section) => designGroup(section) === group.key)
          .map((section) => ({ section, group, where: designWhere(section, group.key) })),
      ),
    [design.outOfStep],
  );
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return rows.filter(
      ({ section, group, where }) =>
        (filter === "all" || group.key === filter) &&
        (!needle ||
          section.title.toLowerCase().includes(needle) ||
          where.toLowerCase().includes(needle)),
    );
  }, [rows, filter, query]);

  const kpis: KpiStripItem[] = [
    {
      key: "built",
      label: "Built",
      value: String(design.built),
      // the two changed since are parts of `Built`, so they stand in its card
      changeLabel: (
        <span className="flex flex-wrap gap-1">
          {DESIGN_GROUPS.slice(0, 2).map((group) => (
            <Badge
              key={group.key}
              variant={design[group.number] > 0 ? group.variant : "outline"}
              tone={design[group.number] > 0 ? group.tone : "neutral"}
            >
              {`${group.label} ${design[group.number]}`}
            </Badge>
          ))}
        </span>
      ),
    },
    { key: "partly", label: "Partly built", value: String(design.partlyBuilt) },
    { key: "in-work", label: "In progress", value: String(design.inWork) },
    { key: "written", label: "Written only", value: String(design.textFirst) },
    { key: "unchecked", label: "Not checked", value: String(design.unchecked) },
  ];

  return (
    <section aria-label="Design and build" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base/6 font-semibold">Design and build</h2>
        <span className="text-xs text-muted-foreground tabular-nums">
          {count(design.sections, "section")}
        </span>
      </div>
      {/* `Built` holds two parts and takes two columns: of six where there is room, a whole row on a phone */}
      <KpiStrip
        items={kpis}
        locale="en"
        className="@xs:[&_li:first-child]:col-span-2 @2xl:[&_ul]:grid-cols-6"
      />

      {rows.length === 0 ? (
        <Card>
          <CardContent className="py-4 text-xs text-muted-foreground">
            Design and build go together.
          </CardContent>
        </Card>
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div role="group" aria-label="Filter sections" className="flex flex-wrap gap-1.5">
              {[
                { key: "all", text: "All" },
                ...DESIGN_GROUPS.map((group) => ({
                  key: group.key,
                  text: `${group.label} ${design[group.number]}`,
                })),
              ].map((option) => (
                <Button
                  key={option.key}
                  size="sm"
                  variant={filter === option.key ? "default" : "outline"}
                  onPress={() => setFilter(option.key)}
                >
                  {option.text}
                </Button>
              ))}
            </div>
            <SearchField
              label="Filter design sections"
              value={query}
              className="w-full max-w-xs"
              onChange={setQuery}
            />
          </div>
          {filtered.length === 0 ? (
            <EmptyState
              size="fill"
              title="No matching sections"
              action={
                <Button
                  variant="outline"
                  onPress={() => {
                    setFilter("all");
                    setQuery("");
                  }}
                >
                  Show all sections
                </Button>
              }
            />
          ) : (
            <Card>
              <CardContent className="py-2">
                <ul className="@container flex flex-col divide-y">
                  {filtered.slice(0, DESIGN_ROWS).map(({ section, group, where }) => (
                    <li
                      key={section.id}
                      data-design-section={section.id}
                      className="flex flex-col items-start gap-1.5 py-2.5 first:pt-1 last:pb-1 wrap-anywhere @lg:flex-row @lg:justify-between @lg:gap-4"
                    >
                      <div className="flex min-w-0 flex-col gap-0.5">
                        <span
                          lang={langOf(section.title)}
                          className="text-sm font-medium break-keep"
                        >
                          {section.title}
                        </span>
                        {where ? (
                          <span className="text-xs text-muted-foreground">{where}</span>
                        ) : null}
                      </div>
                      <Badge variant={group.variant} tone={group.tone} className="shrink-0">
                        {group.label}
                      </Badge>
                    </li>
                  ))}
                </ul>
                {filtered.length > DESIGN_ROWS ? (
                  <p className="border-t pt-2 mt-1 text-xs text-muted-foreground tabular-nums">
                    {`Showing first ${DESIGN_ROWS} of ${filtered.length} sections. Refine the search filter to narrow results.`}
                  </p>
                ) : null}
              </CardContent>
            </Card>
          )}
        </>
      )}
    </section>
  );
}

function CalibrationSection({
  calibration,
  showRepo,
}: {
  calibration?: WorkCalibrateReport;
  showRepo: boolean;
}) {
  if (!calibration) return null;
  const classes = calibration.classes;
  const hasPaired = calibration.summary.directPairedRows > 0;
  return (
    <section aria-label="Estimation calibration" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-base/6 font-semibold">Estimation calibration</h2>
        <span className="text-xs text-muted-foreground tabular-nums">
          {hasPaired
            ? `${calibration.summary.directPairedRows} paired direct · prior ${calibration.summary.priorRatio}x`
            : `No paired direct samples yet. Prior ${calibration.summary.priorRatio}x (default 1/10).`}
        </span>
      </div>
      <Card>
        <CardContent className="py-3">
          {classes.length === 0 ? (
            <p className="py-2 text-xs text-muted-foreground">
              {
                "No closed works yet. New works apply the default 1/10 prior until closed works carry both raw estimates and direct measured actuals."
              }
            </p>
          ) : (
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
                      Work kind
                    </th>
                    <th scope="col" className="py-2 pr-3 font-medium">
                      Status
                    </th>
                    <th scope="col" className="py-2 pr-3 text-right font-medium">
                      Scale
                    </th>
                    <th scope="col" className="py-2 pr-3 text-right font-medium">
                      Paired / Direct
                    </th>
                    <th scope="col" className="py-2 pr-3 text-right font-medium">
                      Active p50
                    </th>
                    <th scope="col" className="py-2 pr-3 text-right font-medium">
                      Flow eff.
                    </th>
                    <th scope="col" className="py-2 text-right font-medium">
                      Tokens p50
                    </th>
                  </tr>
                </thead>
                <tbody className="divide-y">
                  {classes.map((cls) => {
                    const meta = calibrationStatusMeta(cls);
                    return (
                      <tr
                        key={`${cls.repository}-${cls.workKind}`}
                        data-calibration-class={`${cls.repository}:${cls.workKind}`}
                      >
                        {showRepo ? (
                          <td className="py-2 pr-3 whitespace-nowrap font-medium">
                            {cls.repository}
                          </td>
                        ) : null}
                        <td className="py-2 pr-3 whitespace-nowrap">
                          <InlineCode>{cls.workKind}</InlineCode>
                        </td>
                        <td className="py-2 pr-3 whitespace-nowrap">
                          <Badge
                            variant={meta.tone === "neutral" ? "outline" : "soft"}
                            tone={meta.tone}
                          >
                            {meta.label}
                          </Badge>
                        </td>
                        <td className="py-2 pr-3 text-right tabular-nums whitespace-nowrap">
                          {`${cls.scaleFactor.toFixed(2)}x`}
                        </td>
                        <td className="py-2 pr-3 text-right tabular-nums whitespace-nowrap">
                          {`${cls.directPairedCount} / ${cls.directCount}`}
                        </td>
                        <td className="py-2 pr-3 text-right tabular-nums whitespace-nowrap">
                          {formatMinutes(cls.activeMin?.p50)}
                        </td>
                        <td className="py-2 pr-3 text-right tabular-nums whitespace-nowrap">
                          {formatPercent(cls.flowEfficiencyP50)}
                        </td>
                        <td className="py-2 text-right tabular-nums whitespace-nowrap">
                          {formatTokens(cls.tokensTotalP50)}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </ScrollArea>
          )}
        </CardContent>
      </Card>
    </section>
  );
}

function aggregatePortfolioBurnup(board: PortfolioBoard): BoardBurnup | undefined {
  const present = board.repos.map((r) => r.burnup).filter((b): b is BoardBurnup => b !== undefined);
  if (present.length === 0) return undefined;
  return {
    since: present[0]!.since,
    totalScope: present.reduce((sum, b) => sum + b.totalScope, 0),
    completedBefore: present.reduce((sum, b) => sum + b.completedBefore, 0),
    completedInWindow: present.reduce((sum, b) => sum + b.completedInWindow, 0),
    addedInWindow: present.reduce((sum, b) => sum + b.addedInWindow, 0),
    droppedInWindow: present.reduce((sum, b) => sum + b.droppedInWindow, 0),
    remaining: present.reduce((sum, b) => sum + b.remaining, 0),
  };
}

function aggregatePortfolioCalibration(board: PortfolioBoard): WorkCalibrateReport | undefined {
  const reports = board.repos
    .map((r) => r.calibration)
    .filter((c): c is WorkCalibrateReport => c !== undefined);
  if (reports.length === 0) return undefined;
  const classes = reports.flatMap((r) => r.classes);
  return {
    summary: {
      source: "works",
      priorRatio: reports[0]!.summary.priorRatio,
      totalRows: reports.reduce((s, r) => s + r.summary.totalRows, 0),
      directRows: reports.reduce((s, r) => s + r.summary.directRows, 0),
      directPairedRows: reports.reduce((s, r) => s + r.summary.directPairedRows, 0),
      prorataRows: reports.reduce((s, r) => s + r.summary.prorataRows, 0),
      noneRows: reports.reduce((s, r) => s + r.summary.noneRows, 0),
      classesTotal: classes.length,
      classesCalibrated: classes.filter((c) => !c.insufficientData).length,
      classesInsufficient: classes.filter((c) => c.insufficientData).length,
    },
    classes,
  };
}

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

  const portfolioBurnup = useMemo(() => aggregatePortfolioBurnup(board), [board]);
  const portfolioCalibration = useMemo(() => aggregatePortfolioCalibration(board), [board]);
  const worksClosed = useMemo(
    () => board.repos.reduce((sum, r) => sum + (r.summary.worksClosed ?? 0), 0),
    [board.repos],
  );
  const worksTotal = useMemo(
    () =>
      board.repos.reduce((sum, r) => sum + (r.summary.worksTotal ?? 0), 0) ||
      board.summary.worksOpen + worksClosed,
    [board.repos, board.summary.worksOpen, worksClosed],
  );
  const unestimatedOpen = useMemo(
    () => board.repos.reduce((sum, r) => sum + (r.summary.alerts?.unestimatedOpen ?? 0), 0),
    [board.repos],
  );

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

      {board.repos.length > 0 ? (
        <PlanActualOverview
          burnup={portfolioBurnup}
          milestones={{
            total: board.summary.milestonesTotal,
            done: board.summary.milestonesDone,
            late: board.summary.milestonesLate,
            onTime: board.summary.milestonesOnTime ?? 0,
            onTimeJudged: board.summary.milestonesOnTimeJudged ?? 0,
            missingTarget: board.summary.milestonesMissingTarget ?? 0,
            retroactiveTarget: board.summary.milestonesRetroactiveTarget ?? 0,
          }}
          worksOpen={board.summary.worksOpen}
          worksBlocked={board.summary.worksBlocked}
          worksClosed={worksClosed}
          worksTotal={worksTotal}
          unestimatedOpen={unestimatedOpen}
          calibration={portfolioCalibration}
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

      <CalibrationSection calibration={portfolioCalibration} showRepo />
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
  const [since, setSince] = useState(initial.burnup ? "7d" : "");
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

      <PlanActualOverview
        burnup={board.burnup}
        milestones={{
          total: board.summary.milestonesTotal,
          done: board.summary.milestonesDone,
          late: board.summary.milestonesLate,
          onTime: board.summary.milestonesOnTime ?? 0,
          onTimeJudged: board.summary.milestonesOnTimeJudged ?? 0,
          missingTarget: board.summary.milestonesMissingTarget ?? 0,
          retroactiveTarget: board.summary.milestonesRetroactiveTarget ?? 0,
        }}
        worksOpen={board.summary.worksOpen}
        worksBlocked={board.summary.worksBlocked}
        worksClosed={board.summary.worksClosed}
        worksTotal={board.summary.worksTotal}
        unestimatedOpen={board.summary.alerts?.unestimatedOpen ?? 0}
        calibration={board.calibration}
      />

      {board.design ? <DesignSection design={board.design} /> : null}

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

      <CalibrationSection calibration={board.calibration} showRepo={false} />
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
