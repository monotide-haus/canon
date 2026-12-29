import {
  Badge,
  Button,
  Card,
  CardContent,
  Collapsible,
  CollapsibleContent,
  DisclosureChevron,
  EmptyState,
  InlineCode,
  LinkButton,
  pageCountFor,
  Pagination,
  SearchField,
  Swap,
} from "@rhodeve/rhei-ui";
import {
  CircleAlert,
  CircleCheck,
  CircleDashed,
  Clock,
  OctagonX,
  type LucideIcon,
} from "lucide-react";
import { useMemo, useState } from "react";
import { langOf } from "./briefs-render";
import type { ScenarioItem, ScenarioLedger, SubjectSummary } from "./web-api";
import { repositoryHref } from "./web-list";
import { count } from "./web-view";

export const scenariosHref = (repository: string) => `${repositoryHref(repository)}/scenarios`;

const PAGE_SIZE = 30;

const SUBJECT_STATUS_META: Record<
  string,
  { label: string; Mark: LucideIcon; tone: "success" | "warning" | "destructive" | "neutral" }
> = {
  shipped: { label: "Shipped", Mark: CircleCheck, tone: "success" },
  verifying: { label: "Verifying", Mark: Clock, tone: "warning" },
  building: { label: "In progress", Mark: Clock, tone: "warning" },
  proposed: { label: "Proposed", Mark: CircleDashed, tone: "neutral" },
  retired: { label: "Retired", Mark: CircleDashed, tone: "neutral" },
};

function SubjectStatusBadge({ subject }: { subject: SubjectSummary }) {
  if (subject.red || subject.openBlockers > 0) {
    return (
      <Badge variant="soft" tone="destructive">
        <OctagonX aria-hidden="true" data-icon="inline-start" />
        Blocked
      </Badge>
    );
  }
  const meta = SUBJECT_STATUS_META[subject.status] ?? {
    label: subject.status,
    Mark: CircleDashed,
    tone: "neutral" as const,
  };
  const { Mark, tone, label } = meta;
  return (
    <Badge variant={tone === "neutral" ? "outline" : "soft"} tone={tone}>
      <Mark aria-hidden="true" data-icon="inline-start" />
      {label}
    </Badge>
  );
}

const CASE_TONE: Record<string, { label: string; tone: "success" | "warning" | "neutral" }> = {
  happy: { label: "Happy", tone: "success" },
  failure: { label: "Failure", tone: "warning" },
  edge: { label: "Edge", tone: "neutral" },
};

function CaseBadge({ kind }: { kind: string }) {
  const meta = CASE_TONE[kind] ?? { label: kind, tone: "neutral" as const };
  return (
    <Badge variant={meta.tone === "neutral" ? "outline" : "soft"} tone={meta.tone}>
      {meta.label}
    </Badge>
  );
}

function SubjectCard({
  subject,
  selected,
  onToggle,
}: {
  subject: SubjectSummary;
  selected: boolean;
  onToggle: () => void;
}) {
  const title = subject.title ?? subject.id;
  return (
    <button
      type="button"
      aria-pressed={selected}
      data-subject={subject.id}
      onClick={onToggle}
      className={`min-h-target w-full rounded-lg text-left transition-shadow focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${
        selected ? "ring-2 ring-ring" : ""
      }`}
    >
      <Card className="h-full">
        <CardContent className="flex flex-col gap-2 py-3">
          <div className="flex items-start justify-between gap-2">
            <span lang={langOf(title)} className="text-sm font-semibold wrap-anywhere">
              {title}
            </span>
            <SubjectStatusBadge subject={subject} />
          </div>
          <span className="text-xs text-muted-foreground">
            <InlineCode>{subject.id}</InlineCode>
          </span>
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
            <span>{count(subject.scenarios, "scenario")}</span>
            <span>·</span>
            <span>{`${subject.evidenced} evidenced`}</span>
            <span>·</span>
            <span>{`${subject.reviewed} reviewed`}</span>
            {subject.divergent > 0 ? (
              <span className="inline-flex items-center gap-1 text-destructive">
                <CircleAlert aria-hidden="true" className="size-3" />
                {`${subject.divergent} divergent`}
              </span>
            ) : null}
            {subject.openBlockers > 0 ? (
              <span className="text-destructive">{count(subject.openBlockers, "blocker")}</span>
            ) : null}
          </div>
        </CardContent>
      </Card>
    </button>
  );
}

function ScenarioRow({ scenario }: { scenario: ScenarioItem }) {
  const steps = scenario.steps ?? [];
  return (
    <li
      data-scenario={scenario.scenario_id}
      className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0 wrap-anywhere"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span lang={langOf(scenario.title)} className="text-base font-medium md:text-sm">
            {scenario.title}
          </span>
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <InlineCode>{scenario.scenario_id}</InlineCode>
            {scenario.subject_id ? (
              <Badge variant="outline" tone="neutral">
                {scenario.subject_id}
              </Badge>
            ) : null}
            {scenario.case ? <CaseBadge kind={scenario.case} /> : null}
            {scenario.lane ? (
              <Badge variant="outline" tone="neutral">
                {scenario.lane}
              </Badge>
            ) : null}
          </div>
        </div>
      </div>
      {scenario.description ? (
        <p lang={langOf(scenario.description)} className="text-xs text-muted-foreground">
          {scenario.description}
        </p>
      ) : null}
      {steps.length > 0 ? (
        <Collapsible>
          <Button slot="trigger" variant="ghost" size="sm" className="-ms-2">
            {count(steps.length, "step")}
            <DisclosureChevron className="size-3" />
          </Button>
          <CollapsibleContent>
            <ol className="flex flex-col gap-1 rounded-md bg-muted/50 px-3 py-2 font-mono text-xs/5">
              {steps.map((step, index) => (
                <li key={index} className="wrap-anywhere">
                  <span className="font-semibold text-foreground">{step.keyword}</span>{" "}
                  <span lang={langOf(step.text)}>{step.text}</span>
                  {step.inherited ? (
                    <span className="ms-1.5 text-muted-foreground">{`(${step.inherited})`}</span>
                  ) : null}
                </li>
              ))}
            </ol>
          </CollapsibleContent>
        </Collapsible>
      ) : null}
    </li>
  );
}

const CASE_FILTERS = [
  { key: "all", label: "All cases" },
  { key: "happy", label: "Happy" },
  { key: "failure", label: "Failure" },
  { key: "edge", label: "Edge" },
] as const;

/** Subjects and active scenarios of one repository, filterable by subject, case and text. */
export function ScenariosPage({
  repository,
  ledger,
}: {
  repository: string;
  ledger: ScenarioLedger;
}) {
  const [selectedSubject, setSelectedSubject] = useState<string | null>(null);
  const [caseFilter, setCaseFilter] = useState<string>("all");
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);

  const active = useMemo(
    () =>
      ledger.scenarios
        .filter((item) => !item.removed)
        .sort(
          (a, b) =>
            (a.subject_id ?? "").localeCompare(b.subject_id ?? "") ||
            a.scenario_id.localeCompare(b.scenario_id),
        ),
    [ledger.scenarios],
  );

  const subjects = useMemo(
    () => [...ledger.subjects].sort((a, b) => a.id.localeCompare(b.id)),
    [ledger.subjects],
  );

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return active.filter((item) => {
      if (selectedSubject !== null && item.subject_id !== selectedSubject) return false;
      if (caseFilter !== "all" && item.case !== caseFilter) return false;
      if (!needle) return true;
      if (item.scenario_id.toLowerCase().includes(needle)) return true;
      if (item.title.toLowerCase().includes(needle)) return true;
      if (item.subject_id?.toLowerCase().includes(needle)) return true;
      if (item.description?.toLowerCase().includes(needle)) return true;
      return (item.steps ?? []).some(
        (step) =>
          step.text.toLowerCase().includes(needle) || step.keyword.toLowerCase().includes(needle),
      );
    });
  }, [active, selectedSubject, caseFilter, query]);

  const currentPage = Math.min(Math.max(1, page), pageCountFor(filtered.length, PAGE_SIZE));
  const shown = filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE);
  const hasFilters = selectedSubject !== null || caseFilter !== "all" || query.trim().length > 0;

  function resetFilters(): void {
    setSelectedSubject(null);
    setCaseFilter("all");
    setQuery("");
    setPage(1);
  }

  if (subjects.length === 0 && active.length === 0)
    return (
      <EmptyState
        size="page"
        title="No scenarios yet"
        description="Subjects and scenarios recorded for this repository show up here."
        action={
          <LinkButton href={repositoryHref(repository)} variant="outline" className="no-underline">
            View briefs
          </LinkButton>
        }
      />
    );

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-xl/7 font-semibold wrap-anywhere">Scenarios</h1>
        <span className="text-xs text-muted-foreground">
          {`${count(subjects.length, "subject")} · ${count(active.length, "scenario")}`}
        </span>
      </div>

      {subjects.length > 0 ? (
        <section aria-label="Subjects" className="flex flex-col gap-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-base/6 font-semibold">Subjects</h2>
            {selectedSubject !== null ? (
              <Button
                variant="ghost"
                size="sm"
                onPress={() => {
                  setSelectedSubject(null);
                  setPage(1);
                }}
              >
                Show all subjects
              </Button>
            ) : null}
          </div>
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {subjects.map((subject) => (
              <SubjectCard
                key={subject.id}
                subject={subject}
                selected={selectedSubject === subject.id}
                onToggle={() => {
                  setSelectedSubject((prev) => (prev === subject.id ? null : subject.id));
                  setPage(1);
                }}
              />
            ))}
          </div>
        </section>
      ) : null}

      <section aria-label="Scenario list" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-end justify-between gap-3">
          <SearchField
            label="Filter scenarios"
            value={query}
            className="w-full max-w-sm"
            onChange={(value) => {
              setQuery(value);
              setPage(1);
            }}
          />
          <div role="group" aria-label="Filter by case" className="flex flex-wrap gap-1.5">
            {CASE_FILTERS.map(({ key, label }) => (
              <Button
                key={key}
                size="sm"
                variant={caseFilter === key ? "default" : "outline"}
                onPress={() => {
                  setCaseFilter(key);
                  setPage(1);
                }}
              >
                {label}
              </Button>
            ))}
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
          <span>
            {hasFilters
              ? `${filtered.length} of ${count(active.length, "scenario")}`
              : count(active.length, "scenario")}
          </span>
          {hasFilters ? (
            <Button variant="ghost" size="sm" onPress={resetFilters}>
              Reset filters
            </Button>
          ) : null}
        </div>

        {filtered.length === 0 ? (
          <EmptyState
            size="fill"
            title="No matching scenario"
            description="No scenario matches the active filters."
            action={
              <Button variant="outline" onPress={resetFilters}>
                Reset filters
              </Button>
            }
          />
        ) : (
          <Swap view={`${currentPage}-${selectedSubject ?? ""}-${caseFilter}-${query}`}>
            <Card>
              <CardContent>
                <ul className="flex flex-col divide-y">
                  {shown.map((scenario) => (
                    <ScenarioRow
                      key={`${scenario.project_id}:${scenario.scenario_id}`}
                      scenario={scenario}
                    />
                  ))}
                </ul>
              </CardContent>
            </Card>
          </Swap>
        )}

        {filtered.length > PAGE_SIZE ? (
          <Pagination
            page={currentPage}
            pageSize={PAGE_SIZE}
            total={filtered.length}
            onPageChange={(next) => {
              setPage(next);
              window.scrollTo(0, 0);
            }}
          />
        ) : null}
      </section>
    </div>
  );
}
