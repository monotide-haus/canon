import { Badge, InlineCode, MarkerHighlight, Prose, ScrollArea } from "@rhodeve/rhei-ui";
import {
  langOf,
  leadIn,
  parseBody,
  sectionUnits,
  stepRuns,
  type Inline,
  type Section,
} from "./briefs-render";

/** Runs of brief text as text nodes, with the bold and code marks the brief subset has. */
function Runs({ text }: { text: Inline[] }) {
  return text.map((run, index) => {
    if (typeof run === "string") return run;
    if (run.mark === "strong") return <strong key={index}>{run.text}</strong>;
    return <InlineCode key={index}>{run.text}</InlineCode>;
  });
}

/** Runs that are not in the version read before are marked. */
type IsNew = (text: unknown) => boolean;

function Unit({ text, isNew }: { text: Inline[]; isNew: IsNew }) {
  return isNew(text) ? (
    <MarkerHighlight>
      <Runs text={text} />
    </MarkerHighlight>
  ) : (
    <Runs text={text} />
  );
}

function Body({ lines, isNew }: { lines: string[]; isNew: IsNew }) {
  return parseBody(lines).map((block, index) => {
    if (block.kind === "paragraph")
      return (
        <p key={index}>
          <Unit text={block.text} isNew={isNew} />
        </p>
      );
    if (block.kind === "heading")
      return (
        <h4 key={index}>
          <Unit text={block.text} isNew={isNew} />
        </h4>
      );
    if (block.kind === "table")
      return (
        // a table wider than a phone scrolls in its own frame
        <ScrollArea key={index} axis="x">
          <table>
            <thead>
              <tr>
                {block.head.map((cell, at) => (
                  <th key={at}>
                    <Unit text={cell} isNew={() => isNew(block.head)} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, at) => (
                <tr key={at}>
                  {row.map((cell, column) => (
                    <td key={column}>
                      <Unit text={cell} isNew={() => isNew(row)} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollArea>
      );
    const List = block.ordered ? "ol" : "ul";
    return (
      <List key={index}>
        {block.items.map((item, at) => (
          <li key={at}>
            <Unit text={item} isNew={isNew} />
          </li>
        ))}
      </List>
    );
  });
}

/**
 * One section of a brief under its own heading; the flow section lists its steps by id. Where the brief is the page
 * (`isDocument`), its headings step down from section to step to text; in a card they stay at the card's size.
 */
export function BriefSection({
  section,
  lang,
  isDocument = false,
  before,
}: {
  section: Section;
  lang: string;
  isDocument?: boolean;
  /** The section as read before, `null` for one that is new; left out where there is nothing to compare with. */
  before?: Section | null;
}) {
  const heading = section.heading ?? section.key;
  const known =
    before === undefined
      ? undefined
      : (before ? sectionUnits(before) : []).map((unit) => JSON.stringify(unit));
  const units = known && sectionUnits(section).map((unit) => JSON.stringify(unit));
  // something was added, altered or taken out: the heading says so, as what was taken out cannot be marked
  const isChanged =
    known !== undefined &&
    (known.length !== units!.length || units!.some((unit, at) => unit !== known[at]));
  const isNew: IsNew = (text) => known !== undefined && !known.includes(JSON.stringify(text));
  return (
    <section data-section={section.key} className="flex flex-col gap-2">
      {/* A heading may be in another language than what stands under it. */}
      <h3
        lang={isDocument ? langOf(heading) : lang}
        className={isDocument ? "text-lg/7 font-semibold" : "text-sm/6 font-semibold"}
      >
        {heading}
        {isChanged ? (
          <Badge variant="soft" tone="warning" data-changed className="ms-2 align-middle">
            Changed
          </Badge>
        ) : null}
      </h3>
      {/* A sub-heading of the brief reads under its section's heading. */}
      <Prose
        lang={lang}
        className={
          isDocument
            ? // a step sits with its own lines, apart from the step above
              "[&_h4]:text-base [&_h4+*]:mt-2 [&_h4:not(:first-child)]:mt-6"
            : "[&_h4]:text-muted-foreground"
        }
      >
        {section.key === "flow" && section.steps.length > 0 ? (
          <>
            {/* What the section says before its first step belongs to no step. */}
            <Body lines={leadIn(section)} isNew={isNew} />
            <ol>
              {section.steps.map((step, index) => (
                <li key={index} data-step={step.id}>
                  <strong>{step.id}</strong> <Unit text={stepRuns(step)} isNew={isNew} />
                </li>
              ))}
            </ol>
          </>
        ) : (
          <Body lines={section.body} isNew={isNew} />
        )}
      </Prose>
    </section>
  );
}
