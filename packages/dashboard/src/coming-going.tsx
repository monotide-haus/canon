import { GlideHeight, Presence } from "@rhodeve/rhei-ui";
import type { ReactNode } from "react";

/** For parts that share the one cell of a grid, where one that goes and the next one cross. */
export const IN_ONE_CELL = "col-start-1 row-start-1 min-w-0";

/**
 * What arrives one after another while the page is open: each opens its own room, and one that goes leaves with its
 * own words. The place of the next one is there before it, which is what makes it an arrival.
 */
export function Arrivals({
  count,
  isCrossing = false,
  children,
}: {
  count: number;
  /** All stand in the one cell of a grid, so one that goes and the next cross there. The box around them glides, and
   * they only fade: what stands in it rises by itself, as `Alert` does. */
  isCrossing?: boolean;
  children: (index: number) => { isVisible: boolean; content: ReactNode };
}) {
  return Array.from({ length: count + 1 }, (_, index) => {
    const one = index < count ? children(index) : null;
    return (
      <Presence
        key={index}
        isVisible={one?.isVisible ?? false}
        {...(isCrossing ? { kind: "fade", shouldCollapse: false, className: IN_ONE_CELL } : {})}
      >
        {one?.content}
      </Presence>
    );
  });
}

/**
 * What is there from the start and can leave: it fades out where it stands, and only when it is gone does what follows
 * glide up. A `Presence` that gives up its own room does so while it still shows (rhodeve/rhei-ui#781).
 */
export function Leaving({ hasLeft, children }: { hasLeft: boolean; children: ReactNode }) {
  return (
    // Off until then: what changes its height inside glides by itself, and this box would only follow late.
    <GlideHeight isDisabled={!hasLeft}>
      <Presence shouldCollapse={false} isVisible={!hasLeft}>
        {children}
      </Presence>
    </GlideHeight>
  );
}
