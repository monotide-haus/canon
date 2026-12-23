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
  InlineCode,
} from "@rhodeve/rhei-ui";
import {
  CircleAlert,
  CircleCheck,
  CircleDashed,
  Info,
  OctagonX,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useId, useState, type ReactNode } from "react";
import { BriefSection } from "./briefs-body";
import { langOf } from "./briefs-render";
import { approveBrief, fileHref, type ChangeView, type Me, type Part } from "./web-api";
import { ApprovalBox } from "./web-approve";
import { repositoryHref, StatusBadge } from "./web-list";
import { Notice } from "./web-notice";
import { TARGET } from "./web-target";
import {
  approvalHeld,
  approvalLine,
  count,
  day,
  evidenceResult,
  evidenceSummary,
  FRESHNESS_WORDS,
  moment,
  openFindings,
  openText,
  reviewText,
  SEVERITY_WORDS,
  short,
  sizeText,
  webAddress,
  type Outcome,
} from "./web-view";

const LINK_WORDS = { pullRequest: "Pull request", branch: "Branch", commit: "Commit" } as const;

const TEXT_LINK = `underline underline-offset-2 ${TARGET}`;

const reload = () => window.location.reload();

/**
 * A part of the change under its own heading, or that it cannot be read. One that holds nothing is left out: the
 * summary at the top says what is absent.
 */
function Block({
  id,
  title,
  part,
  children,
}: {
  id?: string;
  title: string;
  part: Part<unknown>;
  children: ReactNode;
}) {
  const heading = useId();
  if (part.state !== "unreadable" && part.items.length === 0) return null;
  return (
    <section id={id} aria-labelledby={heading} data-part={title} className="scroll-mt-4">
      <Card>
        <CardHeader>
          <CardTitle className="font-semibold">
            <h2 id={heading}>{title}</h2>
          </CardTitle>
        </CardHeader>
        <CardContent className="wrap-anywhere">
          {part.state === "unreadable" ? (
            <Notice
              tone="error"
              message="These cannot be read now."
              next={{ label: "Reload", onPress: reload }}
              variant="outline"
            />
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
  if (brief.state === "missing")
    return <p className="text-muted-foreground">There is no brief here yet.</p>;
  if (brief.state !== "present")
    return (
      <Notice
        tone="error"
        message="The brief cannot be read now."
        next={{ label: "Reload", onPress: reload }}
        variant="outline"
      />
    );
  // canon's own approval line is what the approval box says; only the raw brief keeps it
  const record = approvalLine(brief.body ?? "");
  const written = (line: string) => line.trim() !== record;
  return (
    <div data-part="Brief" className="flex flex-col gap-4 wrap-anywhere">
      {brief.sections.length > 0 ? (
        brief.sections.map((section, index) => {
          const body = section.body.filter(written);
          return (
            <BriefSection
              key={index}
              section={{ ...section, body }}
              lang={langOf(body.join("\n"))}
              isDocument
            />
          );
        })
      ) : (
        <pre lang={langOf(brief.body ?? "")} className="font-mono text-xs/5 whitespace-pre-wrap">
          {brief.body?.split("\n").filter(written).join("\n").trimEnd()}
        </pre>
      )}
      {(brief.sections.length > 0 || record !== undefined) && brief.body ? (
        <Folded summary="Raw brief">
          <pre
            lang={langOf(brief.body)}
            className="rounded-md bg-muted p-3 font-mono text-xs/5 whitespace-pre-wrap"
          >
            {brief.body}
          </pre>
        </Folded>
      ) : null}
    </div>
  );
}

const SEVERITY_MARKS: Record<string, { Mark: LucideIcon; tone: "destructive" | "warning" }> = {
  blocker: { Mark: OctagonX, tone: "destructive" },
  should_fix: { Mark: TriangleAlert, tone: "warning" },
};

function Severity({ severity }: { severity: string }) {
  const grave = SEVERITY_MARKS[severity];
  const Mark = grave?.Mark ?? Info;
  return (
    <Badge variant={grave ? "soft" : "outline"} tone={grave?.tone ?? "neutral"}>
      <Mark aria-hidden="true" data-icon="inline-start" />
      {SEVERITY_WORDS[severity] ?? "Finding"}
    </Badge>
  );
}

const OUTCOME_MARKS: Record<Outcome, { Mark: LucideIcon; color: string }> = {
  good: { Mark: CircleCheck, color: "text-success" },
  bad: { Mark: CircleAlert, color: "text-destructive" },
  open: { Mark: CircleDashed, color: "text-muted-foreground" },
};

/** A word with its mark. */
function Marked({ outcome, word }: { outcome: Outcome; word: string }) {
  const { Mark, color } = OUTCOME_MARKS[outcome];
  return (
    <span className="inline-flex items-center gap-1 align-bottom font-medium">
      <Mark aria-hidden="true" className={`size-3.5 shrink-0 ${color}`} />
      {word}
    </span>
  );
}

/** What in the brief stands in the way of its approval. */
function Blockers({ change }: { change: ChangeView }) {
  const { blockers } = change.brief;
  return (
    <Block id="to-fix" title="To fix in the brief" part={{ state: "present", items: blockers }}>
      <ul className="flex flex-col gap-3">
        {blockers.map((blocker, index) => (
          <li key={index} className="flex flex-col items-start gap-1">
            <Severity severity="blocker" />
            <span className="text-base md:text-sm">{`Line ${blocker.line}: ${blocker.message}`}</span>
          </li>
        ))}
      </ul>
    </Block>
  );
}

function Findings({ change }: { change: ChangeView }) {
  const open = openFindings(change.findings.items);
  return (
    <Block id="findings" title="Open findings" part={{ state: change.findings.state, items: open }}>
      <ul className="flex flex-col gap-3">
        {open.map(({ id, record }) => (
          <li key={id} data-finding className="flex flex-col items-start gap-1">
            <Severity severity={record.severity} />
            {/* what the decision hangs on reads at the brief's size */}
            <span lang={langOf(record.summary)} className="text-base md:text-sm">
              {record.summary}
            </span>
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
          const { subject, answer, outcome } = reviewText(record);
          return (
            <li key={id} data-review>
              <Marked outcome={outcome} word={answer} />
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
          {change.evidence.items.map(({ id, commit, freshness, record }) => {
            const { word, outcome } = evidenceResult(record);
            return (
              <li key={id}>
                <Marked outcome={outcome} word={word} />
                {record.scenario_id ? ` · ${record.scenario_id}` : ""}
                <div className="text-xs text-muted-foreground">
                  {[short(id), FRESHNESS_WORDS[freshness ?? "unknown"], commit && short(commit)]
                    .filter(Boolean)
                    .join(" · ")}
                </div>
              </li>
            );
          })}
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
              <a className={TEXT_LINK} href={fileHref(repository, change.change, file.id)}>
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
              className={TEXT_LINK}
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
 * What stands beside the brief: who approved it, there from the start so that nothing moves when it is filled in, and
 * what else holds something and is not said elsewhere.
 */
function Summary({ change }: { change: ChangeView }) {
  const { approval, brief } = change;
  const by = [approval.approver, approval.at && moment(approval.at)].filter(Boolean).join(", ");
  const items: { label: string; value: ReactNode }[] = [
    { label: "Approval", value: change.status === "approved" ? by : "Not approved" },
  ];
  if (brief.blockers.length > 0)
    items.push({
      label: "To fix",
      value: (
        <a className={TEXT_LINK} href="#to-fix">
          {count(brief.blockers.length, "problem")} in the brief
        </a>
      ),
    });
  if (change.evidence.items.length > 0)
    items.push({ label: "Evidence", value: evidenceSummary(change.evidence.items) });
  if (change.links.items.length > 0)
    items.push({ label: "Links", value: count(change.links.items.length, "link") });
  return (
    <aside aria-label="Summary" className="lg:order-2">
      <DescriptionList density="compact" items={items} />
    </aside>
  );
}

/** On a phone, the way to the approval, held at the foot of the screen until the approval box is on it. */
function ApprovalBar() {
  const [isAhead, setAhead] = useState(false);
  useEffect(() => {
    const box = document.getElementById("approval");
    if (!box) return;
    const watch = new IntersectionObserver(([entry]) =>
      setAhead(!entry!.isIntersecting && entry!.boundingClientRect.top > 0),
    );
    watch.observe(box);
    return () => watch.disconnect();
  }, []);
  if (!isAhead) return null;
  return (
    <div
      data-approval-bar
      className="fixed inset-x-0 bottom-0 z-10 border-t bg-background md:hidden"
    >
      <a
        href="#approval"
        className="flex min-h-target items-center justify-center text-sm font-semibold underline underline-offset-2"
      >
        Go to approval
      </a>
    </div>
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
  const open = openFindings(change.findings.items);
  const approved = change.status === "approved";
  const held = approvalHeld(change);
  const title = change.title ?? change.change;
  const canApprove = me.mayApprove && !approved && !held;
  return (
    <div className="flex flex-col gap-4" data-change={change.change}>
      <header className="flex flex-col items-start gap-2">
        <h1 lang={langOf(title)} className="text-xl/7 font-semibold wrap-anywhere">
          {title}
        </h1>
        {/* the slug first: a status that changes its width moves nothing before it. A wide window has no bar at the
            screen's foot, so the way to the approval is here, in a row that keeps its height without it. */}
        <div className="flex flex-wrap items-center gap-2 md:pointer-coarse:min-h-target">
          <InlineCode>{change.change}</InlineCode>
          <StatusBadge status={change.status} />
          {canApprove ? (
            <a
              className="hidden text-xs underline underline-offset-2 md:inline-flex md:items-center md:pointer-coarse:min-h-target"
              href="#approval"
            >
              Go to approval
            </a>
          ) : null}
        </div>
        {/* a line of its own, there before and after the approval */}
        {open.length > 0 ? (
          <a className={`text-xs ${TEXT_LINK}`} href="#findings">
            {approved ? "Approved with " : ""}
            {openText(open)}
          </a>
        ) : null}
      </header>
      {change.complete ? null : (
        <Notice
          tone="warning"
          message="Some records cannot be read now."
          next={{ label: "Reload", onPress: reload }}
          variant="outline"
        />
      )}
      <div className="@container">
        <div className="grid gap-gutter lg:grid-cols-[minmax(0,1fr)_16rem] lg:items-start">
          <Summary change={change} />
          <div className="flex min-w-0 flex-col gap-4 lg:order-1">
            <Brief change={change} />
            <Blockers change={change} />
            <Findings change={change} />
            <ApprovalBox
              key={change.brief.approvalDigest}
              what="brief"
              approved={
                approved ? { by: change.approval.approver, at: change.approval.at } : undefined
              }
              mayApprove={me.mayApprove}
              approvers={me.approvers}
              held={held}
              open={open.length > 0 ? openText(open) : undefined}
              name={me.name}
              digest={change.brief.approvalDigest}
              list={{ href: repositoryHref(repository), label: "All briefs" }}
              approve={(digest) => approveBrief(repository, change.change, digest)}
              onApproved={onApproved}
            />
            <Reviews change={change} />
            <Evidence change={change} />
            <Files repository={repository} change={change} />
            <Links change={change} />
          </div>
        </div>
      </div>
      {canApprove ? <ApprovalBar /> : null}
    </div>
  );
}
