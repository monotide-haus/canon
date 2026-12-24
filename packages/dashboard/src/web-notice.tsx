import {
  Button,
  Collapsible,
  CollapsibleContent,
  DisclosureChevron,
  LinkButton,
} from "@rhodeve/rhei-ui";
import { CircleAlert, TriangleAlert } from "lucide-react";

// Something that did not go as asked, where it happened: one sentence with its mark, and the next step as a button.
// What the server said is under Details. It stands on the page as it is, with no frame of its own.

export type NextStep = { label: string } & ({ onPress: () => void } | { href: string });

export function Notice({
  tone,
  message,
  next,
  details,
  variant = "default",
}: {
  tone: "error" | "warning";
  message: string;
  /** Left out where nothing on the page helps. */
  next?: NextStep;
  details?: string;
  /** `outline` where the page's own action is another one. */
  variant?: "default" | "outline";
}) {
  const Mark = tone === "error" ? CircleAlert : TriangleAlert;
  const step = !next ? null : "href" in next ? (
    <LinkButton href={next.href} variant={variant} className="no-underline">
      {next.label}
    </LinkButton>
  ) : (
    <Button variant={variant} onPress={next.onPress}>
      {next.label}
    </Button>
  );
  return (
    <div className="flex flex-col items-start gap-3">
      <p role="alert" className="flex items-start gap-2 text-sm">
        <Mark
          aria-hidden="true"
          className={`mt-0.5 size-4 shrink-0 ${tone === "error" ? "text-destructive" : "text-warning"}`}
        />
        <span>{message}</span>
      </p>
      {details ? (
        // beside the step, so that what is closed takes no line of its own
        <Collapsible>
          <div className="flex flex-wrap items-center gap-2">
            {step}
            <Button slot="trigger" variant="ghost">
              Details
              <DisclosureChevron className="size-3" />
            </Button>
          </div>
          <CollapsibleContent>
            <p className="pt-2 text-xs wrap-anywhere text-muted-foreground">{details}</p>
          </CollapsibleContent>
        </Collapsible>
      ) : (
        step
      )}
    </div>
  );
}
