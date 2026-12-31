import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  Checkbox,
  cn,
  Collapsible,
  CollapsibleContent,
  DisclosureChevron,
  GlideHeight,
  InlineCode,
  Presence,
} from "@rhodeve/rhei-ui";
import { CircleAlert, ClockAlert, Lock, OctagonX, TriangleAlert } from "lucide-react";
import { useId } from "react";
import { BriefSection } from "./briefs-body";
import {
  advisoryText,
  blockedText,
  errorsOf,
  groupAdvisories,
  languageText,
  relayText,
  type Brief,
  type Finding,
  type RuleGroup,
} from "./briefs-render";

// A state is its words and a mark beside them, never the colour alone, with one mark for each meaning: OctagonX
// stops the approval, TriangleAlert only gates shipping, ClockAlert is an approval the brief was edited after,
// CircleAlert a refusal.

/** A mark at the head of a line: as wide as the selection box, so the words start where the title does. */
const MARK = "mt-1 size-3 shrink-0";

/** A finding at `error` (or a level this page does not know): red when it stops the approval, muted when it only gates shipping. */
function FindingRow({ finding }: { finding: Finding }) {
  const Mark = finding.blocksApproval ? OctagonX : TriangleAlert;
  const label =
    finding.level === "error"
      ? finding.blocksApproval
        ? "blocker"
        : "blocker, gates shipping"
      : finding.level || "blocker";
  return (
    <li
      data-rule={finding.rule}
      className={cn(
        "flex items-start gap-2",
        finding.blocksApproval ? "text-destructive" : "text-muted-foreground",
      )}
    >
      <Mark aria-hidden="true" className={MARK} />
      <div className="min-w-0">
        <span className="font-semibold">{label}</span> <InlineCode>{finding.rule}</InlineCode>
        {` line ${finding.line}: ${finding.message}`}
        {finding.hint ? <div className="text-muted-foreground">{finding.hint}</div> : null}
      </div>
    </li>
  );
}

/** The findings of one rule: how many, and each of them unless they are only counted. */
function Advisories({ group, isCounted = false }: { group: RuleGroup; isCounted?: boolean }) {
  return (
    <section data-rule-group={group.rule} className="flex flex-col gap-1">
      <h4 className="flex flex-wrap items-center gap-2 font-semibold">
        <InlineCode>{group.rule}</InlineCode>{" "}
        <Badge variant="outline" tone="neutral">
          {group.findings.length}
        </Badge>
      </h4>
      {isCounted ? null : (
        <ul className="flex flex-col gap-2 text-muted-foreground">
          {group.findings.map((finding, index) => (
            <li key={index} data-rule={finding.rule}>
              {`line ${finding.line}: ${finding.message}`}
              {finding.hint ? <div>{finding.hint}</div> : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The findings, blockers first, then the advisories grouped by rule, then the count of each rule at `info`. */
function Checks({ findings }: { findings: Finding[] }) {
  const errors = errorsOf(findings).sort(
    (a, b) => Number(b.blocksApproval) - Number(a.blocksApproval),
  );
  const advisories = groupAdvisories(findings);
  const counted = groupAdvisories(findings, "info");
  const isClean = errors.length + advisories.length + counted.length === 0;
  return (
    <section className="flex flex-col gap-3 wrap-anywhere">
      <h3 className="text-sm/6 font-semibold">Checks</h3>
      {isClean ? <p className="text-muted-foreground">No findings.</p> : null}
      {errors.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {errors.map((finding, index) => (
            <FindingRow key={index} finding={finding} />
          ))}
        </ul>
      ) : null}
      {advisories.map((group) => (
        <Advisories key={group.rule} group={group} />
      ))}
      {counted.map((group) => (
        <Advisories key={group.rule} group={group} isCounted />
      ))}
    </section>
  );
}

function RawBrief({ text, lang }: { text: string; lang: string }) {
  return (
    <pre
      lang={lang}
      className="rounded-md bg-muted p-3 font-mono text-xs/5 wrap-anywhere whitespace-pre-wrap"
    >
      {text}
    </pre>
  );
}

/** The id of a card's title, where the list at the top leads. */
export function briefTitleId(changeId: string): string {
  return `brief-${changeId}`;
}

/** The mark of a brief that a refused approval named: it fades in beside the name. */
export function RefusedBadge({ isVisible }: { isVisible: boolean }) {
  return (
    <Presence as="span" kind="fade" shouldCollapse={false} isVisible={isVisible} className="flex">
      <Badge variant="soft" tone="destructive">
        <CircleAlert aria-hidden="true" data-icon="inline-start" />
        Refused
      </Badge>
    </Presence>
  );
}

export interface BriefCardProps {
  brief: Brief;
  isSelected: boolean;
  /** An approval is being sent: what is selected cannot be changed. */
  isBusy: boolean;
  /** A refused approval named this brief. */
  isRefused: boolean;
  onSelectionChange: (isSelected: boolean) => void;
}

/** One brief waiting for the human's answer. */
export function BriefCard({
  brief,
  isSelected,
  isBusy,
  isRefused,
  onSelectionChange,
}: BriefCardProps) {
  const titleId = useId();
  const reasonId = useId();
  const { blockers, advisories } = brief.counts;
  const blocked = blockedText(brief);
  const BlockerMark = blocked ? OctagonX : TriangleAlert;
  return (
    <article
      aria-labelledby={titleId}
      data-change={brief.changeId}
      data-refused={isRefused || undefined}
    >
      <Card
        className={cn(
          "transition-shadow duration-(--motion-enter) ease-out-expo motion-reduce:duration-(--motion-fade)",
          isRefused && "ring-destructive dark:ring-destructive",
        )}
      >
        <CardHeader>
          <GlideHeight>
            {/* The margin keeps the card's top in view when the list leads here. */}
            <h2
              id={briefTitleId(brief.changeId)}
              tabIndex={-1}
              className="flex scroll-mt-6 items-center gap-2 rounded-md"
            >
              <Checkbox
                aria-label={`Select ${brief.changeId}`}
                aria-describedby={blocked ? reasonId : undefined}
                isSelected={isSelected}
                isDisabled={!brief.approvable || isBusy}
                onChange={onSelectionChange}
                className={cn(
                  "min-w-0 text-base/6 font-semibold data-[disabled]:text-foreground",
                  // The part's disabled box is a fainter box, read as a free one: a lock stands in its place.
                  !brief.approvable && "[&_[data-slot=checkbox]]:hidden",
                )}
              >
                {brief.approvable ? null : (
                  <Lock aria-hidden="true" className="size-3 shrink-0 text-muted-foreground" />
                )}
                <span id={titleId} className="min-w-0 wrap-anywhere">
                  {brief.changeId}
                </span>
              </Checkbox>
              <RefusedBadge isVisible={isRefused} />
            </h2>
          </GlideHeight>
          {blocked ? (
            <p id={reasonId} className="flex items-start gap-2 text-destructive">
              <OctagonX aria-hidden="true" className={MARK} />
              <span>{blocked}</span>
            </p>
          ) : null}
          <CardDescription className="wrap-anywhere">
            {brief.brief}
            {brief.subjects.length
              ? ` · subjects: ${brief.subjects.join(", ")}`
              : " · no subject adopts it"}
          </CardDescription>
          {blockers > 0 || advisories > 0 ? (
            <p data-counts className="flex flex-wrap gap-1">
              {blockers > 0 ? (
                <Badge variant="soft" tone="destructive">
                  <BlockerMark aria-hidden="true" data-icon="inline-start" />
                  {`${blockers} blocker${blockers === 1 ? "" : "s"}`}
                </Badge>
              ) : null}
              {advisories > 0 ? (
                <Badge variant="outline" tone="neutral">
                  {advisoryText(advisories)}
                </Badge>
              ) : null}
            </p>
          ) : null}
          <p className="text-muted-foreground wrap-anywhere">{languageText(brief)}</p>
          {brief.changedSinceApproval ? (
            <p className="flex items-start gap-2 text-warning wrap-anywhere">
              <ClockAlert aria-hidden="true" className={MARK} />
              <span>
                Edited since it was approved: the approval no longer covers it.
                {brief.previousRelay
                  ? ` (that approval was ${relayText(brief.previousRelay)})`
                  : ""}
              </span>
            </p>
          ) : null}
        </CardHeader>
        <CardContent className="flex flex-col gap-4">
          {brief.sections.length > 0 ? (
            brief.sections.map((section, index) => (
              <BriefSection key={index} section={section} lang={brief.language} />
            ))
          ) : (
            <RawBrief text={brief.text} lang={brief.language} />
          )}
          <Checks findings={brief.findings} />
          {brief.sections.length > 0 ? (
            <Collapsible>
              <Button slot="trigger" variant="ghost" size="sm" className="-ms-2">
                Raw brief
                <DisclosureChevron className="size-3" />
              </Button>
              <CollapsibleContent>
                <div className="pt-2">
                  <RawBrief text={brief.text} lang={brief.language} />
                </div>
              </CollapsibleContent>
            </Collapsible>
          ) : null}
        </CardContent>
      </Card>
    </article>
  );
}
