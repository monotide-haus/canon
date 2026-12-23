import { Button, LinkButton } from "@rhodeve/rhei-ui";
import { CircleAlert, TriangleAlert } from "lucide-react";

// Something that did not go as asked, where it happened: one sentence with its mark, and the next step as a button.
// It stands on the page as it is, with no frame of its own.

export type NextStep = { label: string } & ({ onPress: () => void } | { href: string });

export function Notice({
  tone,
  message,
  next,
  variant = "default",
}: {
  tone: "error" | "warning";
  message: string;
  next: NextStep;
  /** `outline` where the page's own action is another one. */
  variant?: "default" | "outline";
}) {
  const Mark = tone === "error" ? CircleAlert : TriangleAlert;
  return (
    <div className="flex flex-col items-start gap-3">
      <p role="alert" className="flex items-start gap-2 text-sm">
        <Mark
          aria-hidden="true"
          className={`mt-0.5 size-4 shrink-0 ${tone === "error" ? "text-destructive" : "text-warning"}`}
        />
        <span>{message}</span>
      </p>
      {"href" in next ? (
        <LinkButton href={next.href} variant={variant} className="no-underline">
          {next.label}
        </LinkButton>
      ) : (
        <Button variant={variant} onPress={next.onPress}>
          {next.label}
        </Button>
      )}
    </div>
  );
}
