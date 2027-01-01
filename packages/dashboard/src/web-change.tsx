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
  Presence,
  Swap,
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
import { useEffect, useId, useRef, useState, type ReactNode, type RefObject } from "react";
import { BriefSection } from "./briefs-body";
import { langOf, type Section } from "./briefs-render";
import { approveBrief, fileHref, openAgain, type ChangeView, type Me, type Part } from "./web-api";
import { ApprovalBox } from "./web-approve";
import { repositoryHref, StatusBadge } from "./web-list";
import { Gallery } from "./web-media";
import { Notice } from "./web-notice";
import { TARGET } from "./web-target";
import {
  approvalHeld,
  approvalLine,
  count,
  day,
  evidenceMedia,
  evidenceResult,
  evidenceSummary,
  fileMedia,
  FRESHNESS_WORDS,
  mediaText,
  moment,
  openFindings,
  openText,
  reviewMedia,
  reviewText,
  SEVERITY_WORDS,
  short,
  sizeText,
  webAddress,
  type Outcome,
} from "./web-view";

const LINK_WORDS = { pullRequest: "Pull request", branch: "Branch", commit: "Commit" } as const;

const TEXT_LINK = `underline underline-offset-2 ${TARGET}`;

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
              next={{ label: "Reload", onPress: openAgain }}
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

function Brief({ change, before }: { change: ChangeView; before?: Section[] }) {
  const { brief } = change;
  if (brief.state === "missing")
    return <p className="text-muted-foreground">There is no brief here yet.</p>;
  if (brief.state !== "present")
    return (
      <Notice
        tone="error"
        message="The brief cannot be read now."
        next={{ label: "Reload", onPress: openAgain }}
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
              before={before ? (before.find((one) => one.key === section.key) ?? null) : undefined}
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
            <span className="text-base @3xl:text-sm">{`Line ${blocker.line}: ${blocker.message}`}</span>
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
            <span lang={langOf(record.summary)} className="text-base @3xl:text-sm">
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

function Reviews({ repository, change }: { repository: string; change: ChangeView }) {
  const items = [...change.reviews.items].sort((a, b) => b.record.at.localeCompare(a.record.at));
  return (
    <Block id="reviews" title="Reviews" part={change.reviews}>
      <Gallery media={reviewMedia(repository, change)} />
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

function Evidence({ repository, change }: { repository: string; change: ChangeView }) {
  return (
    <Block id="evidence" title="Evidence" part={change.evidence}>
      <Gallery media={evidenceMedia(repository, change)} />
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
  const media = fileMedia(repository, change);
  const shown = new Set(media.map((medium) => medium.name));
  const others = change.files.items.filter((file) => !shown.has(file.name));
  return (
    <Block id="files" title="Files" part={change.files}>
      <Gallery media={media} />
      <ul className="flex flex-col gap-2">
        {others.map((file) => (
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
function Summary({ repository, change }: { repository: string; change: ChangeView }) {
  const { approval, brief } = change;
  const media = [
    { href: "#reviews", items: reviewMedia(repository, change) },
    { href: "#evidence", items: evidenceMedia(repository, change) },
    { href: "#files", items: fileMedia(repository, change) },
  ].filter(({ items }) => items.length > 0);
  const by = [approval.approver, approval.at && moment(approval.at)].filter(Boolean).join(", ");
  const items: { label: string; value: ReactNode }[] = [
    {
      label: "Approval",
      value: <Swap view={change.status}>{change.status === "approved" ? by : "Not approved"}</Swap>,
    },
  ];
  if (brief.blockers.length > 0)
    items.push({
      label: "To fix",
      value: (
        <a className={TEXT_LINK} href="#to-fix">
          {`${count(brief.blockers.length, "problem")} in the brief`}
        </a>
      ),
    });
  if (change.evidence.items.length > 0)
    items.push({ label: "Evidence", value: evidenceSummary(change.evidence.items) });
  if (media.length > 0)
    items.push({
      label: "To look at",
      value: (
        <a className={TEXT_LINK} href={media[0]!.href}>
          {mediaText(media.flatMap((part) => part.items))}
        </a>
      ),
    });
  if (change.links.items.length > 0)
    items.push({ label: "Links", value: count(change.links.items.length, "link") });
  return (
    <aside aria-label="Summary" className="lg:order-2">
      <DescriptionList density="compact" items={items} />
    </aside>
  );
}

/** On a phone, the way to the approval, held at the foot of the screen until the approval box is on it. */
function ApprovalBar({
  isNeeded,
  page,
}: {
  isNeeded: boolean;
  /** The page the box is in: the one it gives way to has a box of its own while the two cross. */
  page: RefObject<HTMLDivElement | null>;
}) {
  const [isAhead, setAhead] = useState(false);
  useEffect(() => {
    const box = page.current?.querySelector("#approval");
    if (!box) return;
    const watch = new IntersectionObserver(([entry]) =>
      setAhead(!entry!.isIntersecting && entry!.boundingClientRect.top > 0),
    );
    watch.observe(box);
    return () => watch.disconnect();
  }, [page]);
  return (
    <Presence
      kind="fade"
      shouldCollapse={false}
      isVisible={isNeeded && isAhead}
      className="fixed inset-x-0 bottom-0 z-10 @3xl:hidden"
    >
      <div data-approval-bar className="border-t bg-background">
        <a
          href="#approval"
          className="flex min-h-target items-center justify-center text-sm font-semibold underline underline-offset-2"
        >
          Go to approval
        </a>
      </div>
    </Presence>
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
  before,
  onApproved,
  onRead,
}: {
  repository: string;
  me: Me;
  change: ChangeView;
  /** The brief's sections as last read, when this page shows a newer version: what differs is marked. */
  before?: Section[];
  onApproved: () => Promise<void>;
  onRead: () => Promise<void>;
}) {
  const open = openFindings(change.findings.items);
  const approved = change.status === "approved";
  const held = approvalHeld(change);
  const title = change.title ?? change.change;
  const canApprove = me.mayApprove && !approved && !held;
  const page = useRef<HTMLDivElement>(null);
  // the new version was asked for from the page it replaced: the focus is in it, and the view at what differs
  useEffect(() => {
    if (!before) return;
    const heading = page.current?.querySelector("h1");
    heading?.focus({ preventScroll: true });
    (page.current?.querySelector("[data-changed]") ?? heading)?.scrollIntoView({ block: "center" });
  }, [before]);
  return (
    <div ref={page} className="@container flex flex-col gap-4" data-change={change.change}>
      <header className="flex flex-col items-start gap-2">
        <h1
          lang={langOf(title)}
          tabIndex={-1}
          className="text-xl/7 font-semibold wrap-anywhere outline-none"
        >
          {title}
        </h1>
        {/* the slug first: a status that changes its width moves nothing before it. A wide window has no bar at the
            screen's foot, so the way to the approval is here, in a row that keeps its height without it. */}
        <div className="flex flex-wrap items-center gap-2 @3xl:pointer-coarse:min-h-target">
          <InlineCode>{change.change}</InlineCode>
          <Swap view={change.status}>
            <StatusBadge status={change.status} />
          </Swap>
          <Presence as="span" kind="fade" shouldCollapse={false} isVisible={canApprove}>
            <a
              className="hidden text-xs underline underline-offset-2 @3xl:inline-flex @3xl:items-center @3xl:pointer-coarse:min-h-target"
              href="#approval"
            >
              Go to approval
            </a>
          </Presence>
        </div>
        {/* a line of its own, there before and after the approval */}
        {open.length > 0 ? (
          <Swap view={approved ? "approved" : "open"}>
            <a className={`text-xs ${TEXT_LINK}`} href="#findings">
              {approved ? "Approved with " : ""}
              {openText(open)}
            </a>
          </Swap>
        ) : null}
      </header>
      {change.complete ? null : (
        <Notice
          tone="warning"
          message="Some records cannot be read now."
          next={{ label: "Reload", onPress: openAgain }}
          variant="outline"
        />
      )}
      <div className="@container">
        <div className="grid gap-gutter lg:grid-cols-[minmax(0,1fr)_16rem] lg:items-start">
          <Summary repository={repository} change={change} />
          <div className="flex min-w-0 flex-col gap-4 lg:order-1">
            <Brief change={change} before={before} />
            <Blockers change={change} />
            <Findings change={change} />
            <ApprovalBox
              what="brief"
              approved={
                approved
                  ? { by: change.approval.approver, at: change.approval.at, policy: change.policy }
                  : undefined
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
              onRead={onRead}
            />
            <Reviews repository={repository} change={change} />
            <Evidence repository={repository} change={change} />
            <Files repository={repository} change={change} />
            <Links change={change} />
          </div>
        </div>
      </div>
      <ApprovalBar isNeeded={canApprove} page={page} />
    </div>
  );
}
