import { InlineCode, Prose } from "@rhodeve/rhei-ui";
import { inline, langOf, leadIn, parseBody, type Inline, type Section } from "./briefs-render";

/** Runs of brief text as text nodes, with the bold and code marks the brief subset has. */
function Runs({ text }: { text: Inline[] }) {
  return text.map((run, index) => {
    if (typeof run === "string") return run;
    if (run.mark === "strong") return <strong key={index}>{run.text}</strong>;
    return <InlineCode key={index}>{run.text}</InlineCode>;
  });
}

function Body({ lines }: { lines: string[] }) {
  return parseBody(lines).map((block, index) => {
    if (block.kind === "paragraph")
      return (
        <p key={index}>
          <Runs text={block.text} />
        </p>
      );
    if (block.kind === "heading")
      return (
        <h4 key={index}>
          <Runs text={block.text} />
        </h4>
      );
    if (block.kind === "table")
      return (
        // a table wider than a phone scrolls in its own frame
        <div key={index} className="overflow-x-auto">
          <table>
            <thead>
              <tr>
                {block.head.map((cell, at) => (
                  <th key={at}>
                    <Runs text={cell} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {block.rows.map((row, at) => (
                <tr key={at}>
                  {row.map((cell, column) => (
                    <td key={column}>
                      <Runs text={cell} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    const List = block.ordered ? "ol" : "ul";
    return (
      <List key={index}>
        {block.items.map((item, at) => (
          <li key={at}>
            <Runs text={item} />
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
}: {
  section: Section;
  lang: string;
  isDocument?: boolean;
}) {
  const heading = section.heading ?? section.key;
  return (
    <section data-section={section.key} className="flex flex-col gap-2">
      {/* A heading may be in another language than what stands under it. */}
      <h3
        lang={isDocument ? langOf(heading) : lang}
        className={isDocument ? "text-lg/7 font-semibold" : "text-sm/6 font-semibold"}
      >
        {heading}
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
            <Body lines={leadIn(section)} />
            <ol>
              {section.steps.map((step, index) => (
                <li key={index} data-step={step.id}>
                  <strong>{step.id}</strong>{" "}
                  <Runs
                    text={inline(
                      step.text.startsWith(step.id)
                        ? step.text.slice(step.id.length).trimStart()
                        : step.text,
                    )}
                  />
                </li>
              ))}
            </ol>
          </>
        ) : (
          <Body lines={section.body} />
        )}
      </Prose>
    </section>
  );
}
