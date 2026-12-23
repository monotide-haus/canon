import {
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  Collapsible,
  CollapsibleContent,
  DescriptionList,
  DisclosureChevron,
  InlineAlert,
  InlineCode,
} from "@rhodeve/rhei-ui";
import { useId, type ReactNode } from "react";
import { BriefSection } from "./briefs-body";
import { approveBrief, fileHref, type ChangeView, type Me, type Part } from "./web-api";
import { ApprovalBox } from "./web-approve";
import { StatusBadge } from "./web-list";
import {
  approvalHeld,
  approvalLine,
  count,
  day,
  evidenceResult,
  evidenceSummary,
  FRESHNESS_WORDS,
  openFindings,
  reviewText,
  SEVERITY_WORDS,
  short,
  sizeText,
  webAddress,
} from "./web-view";

const LINK_WORDS = { pullRequest: "Pull request", branch: "Branch", commit: "Commit" } as const;

/**
 * A part of the change under its own heading, or that it cannot be read. One that holds nothing is left out: the
 * summary at the top says what is absent.
 */
function Block({
  title,
  part,
  children,
}: {
  title: string;
  part: Part<unknown>;
  children: ReactNode;
}) {
  const id = useId();
  if (part.state !== "unreadable" && part.items.length === 0) return null;
  return (
    <section aria-labelledby={id} data-part={title}>
      <Card>
        <CardHeader>
          <CardTitle className="font-semibold">
            <h2 id={id}>{title}</h2>
          </CardTitle>
        </CardHeader>
        <CardContent className="wrap-anywhere">
          {part.state === "unreadable" ? (
            <p className="text-destructive">These cannot be read now. Reload in a moment.</p>
          ) : (
            children
          )}
        </CardContent>
      </Card>
    </section>
  );
}

/** A long list kept closed under the one line that sums it up. */
function Folded({ summary, children }: { summary: string; children: ReactNode }) {
  return (
    <Collapsible>
      <Button slot="trigger" variant="ghost" size="sm" className="-ms-2">
        {summary}
        <DisclosureChevron className="size-3" />
      </Button>
      <CollapsibleContent>
        <div className="pt-2">{children}</div>
      </CollapsibleContent>
    </Collapsible>
  );
}

function Brief({ change }: { change: ChangeView }) {
  const { brief } = change;
  if (brief.state !== "present")
    return (
      <p className="text-muted-foreground">
        {brief.state === "missing" ? "This change has no brief." : "The brief cannot be read now."}
      </p>
    );
  // canon's own approval line is what the approval box says; only the raw brief keeps it
  const record = approvalLine(brief.body ?? "");
  const written = (line: string) => line.trim() !== record;
  return (
    <div data-part="Brief" className="flex flex-col gap-4 wrap-anywhere">
      {brief.sections.length > 0 ? (
        brief.sections.map((section, index) => (
          <BriefSection
            key={index}
            section={{ ...section, body: section.body.filter(written) }}
            lang=""
            isDocument
          />
        ))
      ) : (
        <pre className="font-mono text-xs/5 whitespace-pre-wrap">
          {brief.body?.split("\n").filter(written).join("\n").trimEnd()}
        </pre>
      )}
      {(brief.sections.length > 0 || record !== undefined) && brief.body ? (
        <Folded summary="Raw brief">
          <pre className="rounded-md bg-muted p-3 font-mono text-xs/5 whitespace-pre-wrap">
            {brief.body}
          </pre>
        </Folded>
      ) : null}
    </div>
  );
}

function OpenProblems({ change }: { change: ChangeView }) {
  const open = openFindings(change.findings.items);
  const { blockers } = change.brief;
  return (
    <Block
      title="Open findings"
      part={{ state: change.findings.state, items: [...blockers, ...open] }}
    >
      <ul className="flex flex-col gap-3">
        {blockers.map((blocker, index) => (
          <li key={`brief-${index}`} data-finding className="flex flex-col items-start gap-1">
            <Badge variant="soft" tone="destructive">
              Fix before approval
            </Badge>
            <span>{`Brief line ${blocker.line}: ${blocker.message}`}</span>
          </li>
        ))}
        {open.map(({ id, record }) => (
          <li key={id} data-finding className="flex flex-col items-start gap-1">
            <Badge
              variant={record.severity === "blocker" ? "soft" : "outline"}
              tone={record.severity === "blocker" ? "destructive" : "neutral"}
            >
              {SEVERITY_WORDS[record.severity] ?? "Finding"}
            </Badge>
            <span>{record.summary}</span>
            <span className="text-xs text-muted-foreground">
              {[short(id), `by ${record.reviewer}`, record.file_ref].filter(Boolean).join(" · ")}
            </span>
          </li>
        ))}
      </ul>
    </Block>
  );
}

function Reviews({ change }: { change: ChangeView }) {
  const items = [...change.reviews.items].sort((a, b) => b.record.at.localeCompare(a.record.at));
  return (
    <Block title="Reviews" part={change.reviews}>
      <ul className="flex flex-col gap-2">
        {items.map(({ id, record }) => {
          const { subject, answer } = reviewText(record);
          return (
            <li key={id} data-review>
              <span className="font-medium">{answer}</span>
              {` · ${subject}`}
              <div className="text-xs text-muted-foreground">
                {`${short(id)} · by ${record.reviewer} · ${day(record.at)}`}
              </div>
            </li>
          );
        })}
      </ul>
    </Block>
  );
}

function Evidence({ change }: { change: ChangeView }) {
  return (
    <Block title="Evidence" part={change.evidence}>
      <Folded summary={evidenceSummary(change.evidence.items)}>
        <ul className="flex flex-col gap-2">
          {change.evidence.items.map(({ id, commit, freshness, record }) => (
            <li key={id}>
              <span className="font-medium">{evidenceResult(record)}</span>
              {record.scenario_id ? ` · ${record.scenario_id}` : ""}
              <div className="text-xs text-muted-foreground">
                {[short(id), FRESHNESS_WORDS[freshness ?? "unknown"], commit && short(commit)]
                  .filter(Boolean)
                  .join(" · ")}
              </div>
            </li>
          ))}
        </ul>
      </Folded>
    </Block>
  );
}

function Files({ repository, change }: { repository: string; change: ChangeView }) {
  return (
    <Block title="Files" part={change.files}>
      <ul className="flex flex-col gap-2">
        {change.files.items.map((file) => (
          <li key={file.name} className="flex flex-wrap items-baseline justify-between gap-x-3">
            {file.state === "present" ? (
              <a
                className="underline underline-offset-2"
                href={fileHref(repository, change.change, file.id)}
              >
                {file.name}
              </a>
            ) : (
              <span>{`${file.name} (cannot be read)`}</span>
            )}
            <span className="text-xs text-muted-foreground">{sizeText(file.bytes)}</span>
          </li>
        ))}
      </ul>
    </Block>
  );
}

function Links({ change }: { change: ChangeView }) {
  return (
    <Block title="Links" part={change.links}>
      <ul className="flex flex-col gap-2">
        {change.links.items.map((link) => (
          <li key={link.url}>
            <span className="text-muted-foreground">{LINK_WORDS[link.kind]} </span>
            <a
              className="underline underline-offset-2"
              href={webAddress(link.url)}
              target="_blank"
              rel="noreferrer noopener"
            >
              {link.url}
            </a>
          </li>
        ))}
      </ul>
    </Block>
  );
}

/**
 * One change: the brief and what is open on it, the approval, then what was reviewed and run. The figures stand beside
 * the text on a wide window and above it on a phone.
 */
export function ChangePage({
  repository,
  me,
  change,
  onApproved,
}: {
  repository: string;
  me: Me;
  change: ChangeView;
  onApproved: () => Promise<void>;
}) {
  const open = openFindings(change.findings.items).length + change.brief.blockers.length;
  const approved = change.status === "approved";
  const held = approvalHeld(change);
  return (
    <main className="flex flex-col gap-4" data-change={change.change}>
      <header className="flex flex-col items-start gap-2">
        <h1 className="text-xl/7 font-semibold wrap-anywhere">{change.title ?? change.change}</h1>
        <div className="flex flex-wrap items-center gap-2">
          <StatusBadge status={change.status} />
          <InlineCode>{change.change}</InlineCode>
          {me.mayApprove && !approved && !held ? (
            <a className="text-xs underline underline-offset-2" href="#approval">
              Go to approval
            </a>
          ) : null}
        </div>
      </header>
      {change.complete ? null : (
        <InlineAlert
          tone="warning"
          message="Some records cannot be read now. Reload in a moment."
        />
      )}
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_16rem] lg:items-start">
        <aside aria-label="Summary" className="lg:order-2">
          <DescriptionList
            density="compact"
            items={[
              {
                label: "Approval",
                value: approved
                  ? [change.approval.approver, change.approval.at && day(change.approval.at)]
                      .filter(Boolean)
                      .join(", ")
                  : "Not approved",
              },
              {
                label: "Brief",
                value: change.brief.approvalDigest ? short(change.brief.approvalDigest) : undefined,
                mono: true,
              },
              { label: "Open", value: count(open, "finding") },
              { label: "Evidence", value: evidenceSummary(change.evidence.items) },
              { label: "Links", value: count(change.links.items.length, "link") },
            ]}
          />
        </aside>
        <div className="flex min-w-0 flex-col gap-4 lg:order-1">
          <Brief change={change} />
          <OpenProblems change={change} />
          <ApprovalBox
            key={change.brief.approvalDigest}
            what="brief"
            approved={
              approved ? { by: change.approval.approver, at: change.approval.at } : undefined
            }
            mayApprove={me.mayApprove}
            held={held}
            name={me.name}
            digest={change.brief.approvalDigest}
            approve={(digest) => approveBrief(repository, change.change, digest)}
            onApproved={onApproved}
          />
          <Reviews change={change} />
          <Evidence change={change} />
          <Files repository={repository} change={change} />
          <Links change={change} />
        </div>
      </div>
    </main>
  );
}
