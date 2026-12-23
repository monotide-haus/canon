import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  Checkbox,
  Collapsible,
  CollapsibleContent,
  DisclosureChevron,
  InlineCode,
} from "@rhodeve/rhei-ui";
import { CircleAlert } from "lucide-react";
import { useId } from "react";
import { BriefSection } from "./briefs-body";
import {
  advisoryText,
  groupAdvisories,
  languageText,
  relayText,
  type Brief,
  type Finding,
  type RuleGroup,
} from "./briefs-render";

/** A finding that is not an advisory: red when it stops the approval, muted when it only gates shipping. */
function FindingRow({ finding }: { finding: Finding }) {
  const gates = finding.severity === "blocker" && !finding.blocksApproval;
  return (
    <li
      data-rule={finding.rule}
      className={finding.blocksApproval ? "text-destructive" : "text-muted-foreground"}
    >
      <span className="font-semibold">{gates ? "blocker, gates shipping" : finding.severity}</span>{" "}
      <InlineCode>{finding.rule}</InlineCode>
      {` line ${finding.line}: ${finding.message}`}
      {finding.hint ? <div className="text-muted-foreground">{finding.hint}</div> : null}
    </li>
  );
}

function Advisories({ group }: { group: RuleGroup }) {
  return (
    <section data-rule-group={group.rule} className="flex flex-col gap-1">
      <h4 className="flex flex-wrap items-center gap-2 font-semibold">
        <InlineCode>{group.rule}</InlineCode>{" "}
        <Badge variant="outline" tone="neutral">
          {group.findings.length}
        </Badge>
      </h4>
      <ul className="flex flex-col gap-2 text-muted-foreground">
        {group.findings.map((finding, index) => (
          <li key={index} data-rule={finding.rule}>
            {`line ${finding.line}: ${finding.message}`}
            {finding.hint ? <div>{finding.hint}</div> : null}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The findings, blockers first, then the advisories grouped by rule. */
function Checks({ findings }: { findings: Finding[] }) {
  const others = findings
    .filter((f) => f.severity !== "advisory")
    .sort((a, b) => Number(b.blocksApproval) - Number(a.blocksApproval));
  return (
    <section className="flex flex-col gap-3 wrap-anywhere">
      <h3 className="text-sm/6 font-semibold">Checks</h3>
      {findings.length === 0 ? <p className="text-muted-foreground">No findings.</p> : null}
      {others.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {others.map((finding, index) => (
            <FindingRow key={index} finding={finding} />
          ))}
        </ul>
      ) : null}
      {groupAdvisories(findings).map((group) => (
        <Advisories key={group.rule} group={group} />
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

export interface BriefCardProps {
  brief: Brief;
  isSelected: boolean;
  /** A refused approval named this brief. */
  isRefused: boolean;
  onSelectionChange: (isSelected: boolean) => void;
}

/** One brief waiting for the human's answer. */
export function BriefCard({ brief, isSelected, isRefused, onSelectionChange }: BriefCardProps) {
  const titleId = useId();
  const { blockers, advisories } = brief.counts;
  const blocking = brief.findings.filter((f) => f.blocksApproval).length;
  return (
    <article
      aria-labelledby={titleId}
      data-change={brief.changeId}
      data-refused={isRefused || undefined}
    >
      <Card className={isRefused ? "ring-destructive dark:ring-destructive" : undefined}>
        <CardHeader>
          <h2 className="flex items-center gap-2">
            <Checkbox
              aria-label={`Select ${brief.changeId}`}
              isSelected={isSelected}
              isDisabled={!brief.approvable}
              onChange={onSelectionChange}
              className="min-w-0 text-base/6 font-semibold data-[disabled]:text-foreground"
            >
              <span id={titleId} className="min-w-0 wrap-anywhere">
                {brief.changeId}
              </span>
            </Checkbox>
            {isRefused ? (
              <CircleAlert aria-hidden="true" className="size-4 shrink-0 text-destructive" />
            ) : null}
          </h2>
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
            <p className="text-warning wrap-anywhere">
              Edited since it was approved: the approval no longer covers it.
              {brief.previousRelay ? ` (that approval was ${relayText(brief.previousRelay)})` : ""}
            </p>
          ) : null}
          {blocking > 0 ? (
            <p className="text-destructive">
              {`Not approvable yet: ${blocking} blocker${blocking === 1 ? "" : "s"} to clear in the brief.`}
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
