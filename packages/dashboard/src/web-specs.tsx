import {
  Badge,
  Button,
  Card,
  CardContent,
  CopyButton,
  EmptyState,
  InlineCode,
  LinkButton,
  pageCountFor,
  Pagination,
  SearchField,
  Swap,
} from "@rhodeve/rhei-ui";
import { ChevronRight, FileText, OctagonX } from "lucide-react";
import { useMemo, useState } from "react";
import { langOf } from "./briefs-render";
import { openAgain, type SpecDetail, type SpecEntry, type SpecList } from "./web-api";
import { repositoryHref } from "./web-list";
import { Notice } from "./web-notice";
import { TARGET } from "./web-target";
import { count, short, sizeText } from "./web-view";

export const specsHref = (repository: string) => `${repositoryHref(repository)}/specs`;

export const specHref = (repository: string, id: string) =>
  `${specsHref(repository)}/${encodeURIComponent(id)}`;

const PAGE_SIZE = 30;

function folderOf(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash === -1 ? "Root" : path.slice(0, slash);
}

function fileNameOf(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash === -1 ? path : path.slice(slash + 1);
}

function SpecRow({ repository, entry }: { repository: string; entry: SpecEntry }) {
  const name = fileNameOf(entry.path);
  const digest = entry.sha256 ? short(entry.sha256) : undefined;
  const size = sizeText(entry.bytes);
  const readable = entry.state === "present" && entry.id !== undefined;
  const inner = (
    <>
      <span className="flex min-w-0 flex-1 flex-col gap-1 wrap-anywhere @xl:flex-row @xl:items-center @xl:justify-between @xl:gap-4">
        <span className="flex min-w-0 flex-col gap-1">
          <span className="inline-flex items-center gap-1.5 text-base font-medium underline-offset-2 group-hover:underline @3xl:text-sm">
            <FileText aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
            <span>{name}</span>
          </span>
          <span className="text-xs text-muted-foreground">
            <InlineCode>{entry.path}</InlineCode>
          </span>
        </span>
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground @xl:justify-end">
          {!readable ? (
            <Badge variant="soft" tone="destructive">
              <OctagonX aria-hidden="true" data-icon="inline-start" />
              Cannot be read
            </Badge>
          ) : null}
          {digest ? <InlineCode>{digest}</InlineCode> : null}
          {size ? <span>{size}</span> : null}
        </span>
      </span>
      {readable ? (
        <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
      ) : null}
    </>
  );
  return (
    <li data-spec={entry.path} className="@container py-1 first:pt-0 last:pb-0">
      {readable ? (
        <a
          className="group flex min-h-target items-center gap-3 py-1 no-underline"
          href={specHref(repository, entry.id!)}
        >
          {inner}
        </a>
      ) : (
        <div className="flex min-h-target items-center gap-3 py-1">{inner}</div>
      )}
    </li>
  );
}

/** The feature specification files of one repository, grouped by folder and filterable by path. */
export function SpecsList({ repository, list }: { repository: string; list: SpecList }) {
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);

  const sorted = useMemo(
    () => [...list.specs].sort((a, b) => a.path.localeCompare(b.path)),
    [list.specs],
  );

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return sorted;
    return sorted.filter((entry) => entry.path.toLowerCase().includes(needle));
  }, [sorted, query]);

  const currentPage = Math.min(Math.max(1, page), pageCountFor(filtered.length, PAGE_SIZE));
  const shown = filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE);

  const groups = useMemo(() => {
    const map = new Map<string, SpecEntry[]>();
    for (const entry of shown) {
      const folder = folderOf(entry.path);
      const bucket = map.get(folder);
      if (bucket) bucket.push(entry);
      else map.set(folder, [entry]);
    }
    return [...map.entries()];
  }, [shown]);

  const incomplete = list.complete ? null : (
    <Notice
      tone="warning"
      message="Some specification files cannot be read now."
      next={{ label: "Reload", onPress: openAgain }}
      variant="outline"
    />
  );

  if (sorted.length === 0)
    return (
      <>
        {incomplete}
        <EmptyState
          size="page"
          title="No specification yet"
          description="Feature specifications stored in this repository show up here."
          action={
            <LinkButton
              href={repositoryHref(repository)}
              variant="outline"
              className="no-underline"
            >
              View briefs
            </LinkButton>
          }
        />
      </>
    );

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h1 className="text-xl/7 font-semibold wrap-anywhere">Specs</h1>
        <span className="text-xs text-muted-foreground">
          {query.trim()
            ? `${filtered.length} of ${count(sorted.length, "file")}`
            : count(sorted.length, "file")}
        </span>
      </div>
      {incomplete}
      <SearchField
        label="Filter specs"
        value={query}
        className="w-full max-w-sm"
        onChange={(value) => {
          setQuery(value);
          setPage(1);
        }}
      />
      {filtered.length === 0 ? (
        <EmptyState
          size="fill"
          title="No matching spec"
          description="No specification path matches your search."
          action={
            <Button
              variant="outline"
              onPress={() => {
                setQuery("");
                setPage(1);
              }}
            >
              Clear filter
            </Button>
          }
        />
      ) : (
        <Swap view={`${currentPage}-${query}`}>
          <div className="flex flex-col gap-4">
            {groups.map(([folder, entries]) => (
              <section key={folder} data-folder={folder} className="flex flex-col gap-2">
                <h2 className="text-xs font-semibold text-muted-foreground wrap-anywhere">
                  {folder}
                </h2>
                <Card>
                  <CardContent>
                    <ul className="flex flex-col divide-y">
                      {entries.map((entry) => (
                        <SpecRow key={entry.path} repository={repository} entry={entry} />
                      ))}
                    </ul>
                  </CardContent>
                </Card>
              </section>
            ))}
          </div>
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
    </div>
  );
}

const HEADING_LINE = /^\s*(Feature|Rule|Background|Scenario Outline|Scenario):/;
const TAG_LINE = /^\s*@/;

/** A read-only view of one `.feature` specification file, rendered strictly as plain text. */
export function SpecReader({ repository, spec }: { repository: string; spec: SpecDetail }) {
  const lines = useMemo(() => {
    const raw = spec.body.replace(/\r\n/g, "\n");
    const split = raw.endsWith("\n") ? raw.slice(0, -1).split("\n") : raw.split("\n");
    return split;
  }, [spec.body]);

  const fileName = fileNameOf(spec.path);

  return (
    <div className="flex flex-col gap-4" data-spec-path={spec.path}>
      <header className="flex flex-col items-start gap-2">
        <a
          className={`text-xs underline underline-offset-2 ${TARGET}`}
          href={specsHref(repository)}
        >
          All specs
        </a>
        <h1 className="text-xl/7 font-semibold wrap-anywhere">{fileName}</h1>
        <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <InlineCode>{spec.path}</InlineCode>
          <span>·</span>
          <InlineCode>{short(spec.sha256)}</InlineCode>
          <span>·</span>
          <span>{sizeText(spec.bytes)}</span>
          <span>·</span>
          <span>{count(lines.length, "line")}</span>
          <CopyButton text={spec.body} label="Copy spec" size="sm" />
        </div>
      </header>
      <Card>
        <CardContent className="p-0">
          <ol
            lang={langOf(spec.body)}
            className="flex flex-col py-3 font-mono text-xs/5 wrap-anywhere"
          >
            {lines.map((line, index) => {
              const isHeading = HEADING_LINE.test(line);
              const isTag = TAG_LINE.test(line);
              return (
                <li
                  key={index}
                  className="grid grid-cols-[3rem_minmax(0,1fr)] gap-3 px-4 py-0.5 hover:bg-muted/50"
                >
                  <span
                    aria-hidden="true"
                    className="select-none text-right text-muted-foreground tabular-nums"
                  >
                    {index + 1}
                  </span>
                  <span
                    className={
                      isHeading
                        ? "font-semibold text-foreground whitespace-pre-wrap"
                        : isTag
                          ? "text-muted-foreground whitespace-pre-wrap"
                          : "text-foreground whitespace-pre-wrap"
                    }
                  >
                    {line.length > 0 ? line : " "}
                  </span>
                </li>
              );
            })}
          </ol>
        </CardContent>
      </Card>
    </div>
  );
}
